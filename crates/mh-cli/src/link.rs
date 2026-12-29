use std::time::Duration;

use anyhow::{Context, anyhow};
use futures_util::{SinkExt, StreamExt};
use mh_client::Config;
use mh_protocol::envelope::ClientKind;
use mh_protocol::{ClientMsg, Command, PROTOCOL_VERSION, ServerMsg, WorkspaceState};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async_with_config};

use crate::retry::{Budget, is_transient_ws};

const CONNECT_LIMIT: Duration = Duration::from_secs(10);
const REPLY_LIMIT: Duration = Duration::from_secs(120);
const MAX_INCOMING: usize = 256 << 20;

pub struct Link {
    config: Config,
    client_id: String,
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
    next_id: u64,
    last_seq: Option<u64>,
    pub state: WorkspaceState,
}

enum RecvError {
    Transient(anyhow::Error),
    Fatal(anyhow::Error),
}

fn client_id() -> anyhow::Result<String> {
    let id = getrandom::u64().map_err(|error| anyhow!("no randomness: {error}"))?;
    Ok(format!("mh-{id:016x}"))
}

impl Link {
    pub async fn open() -> anyhow::Result<Self> {
        let config = Config::load(ClientKind::Cli)?;
        Self::open_with_config(config).await
    }

    pub async fn open_with_config(config: Config) -> anyhow::Result<Self> {
        let client_id = client_id()?;
        let mut budget = Budget::start();
        loop {
            match connect_once(&config, &client_id).await {
                Ok((socket, state, last_seq)) => {
                    return Ok(Self {
                        config,
                        client_id,
                        socket,
                        next_id: 1,
                        last_seq,
                        state,
                    });
                }
                Err(RecvError::Fatal(error)) => return Err(error),
                Err(RecvError::Transient(error)) => match budget.next_delay() {
                    Some(delay) => sleep(delay).await,
                    None => return Err(error),
                },
            }
        }
    }

    pub fn endpoint(&self) -> &mh_client::Endpoint {
        &self.config.endpoint
    }

    pub fn upload_file(
        &self,
        path: &std::path::Path,
    ) -> anyhow::Result<mh_protocol::chat::Attachment> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or("attachment");
        let bytes = std::fs::read(path)
            .with_context(|| format!("cannot read attachment {}", path.display()))?;
        mh_client::upload_attachment(&self.config.endpoint, name, "", &bytes)
    }

    pub async fn run(&mut self, command: Command) -> anyhow::Result<()> {
        let id = self.next_id;
        self.next_id += 1;
        let mut budget = Budget::start();
        loop {
            match self
                .send(&ClientMsg::Command {
                    id,
                    command: command.clone(),
                })
                .await
            {
                Ok(()) => {}
                Err(RecvError::Fatal(error)) => return Err(error),
                Err(RecvError::Transient(error)) => {
                    self.reconnect(&mut budget, error).await?;
                    continue;
                }
            }
            loop {
                match self.receive_step().await {
                    Ok(ServerMsg::Reply {
                        id: reply_id,
                        error,
                    }) if reply_id == id => {
                        return error.map_or(Ok(()), |error| Err(anyhow::Error::msg(error)));
                    }
                    Ok(_) => {}
                    Err(RecvError::Fatal(error)) => return Err(error),
                    Err(RecvError::Transient(error)) => {
                        self.reconnect(&mut budget, error).await?;
                        break;
                    }
                }
            }
        }
    }

    pub async fn next(&mut self) -> anyhow::Result<ServerMsg> {
        let mut budget = Budget::start();
        match self.receive_step().await {
            Ok(message) => Ok(message),
            Err(RecvError::Fatal(error)) => Err(error),
            Err(RecvError::Transient(error)) => {
                self.reconnect(&mut budget, error).await?;
                Ok(ServerMsg::Snapshot {
                    seq: self.last_seq.unwrap_or(0),
                    state: Box::new(self.state.clone()),
                })
            }
        }
    }

    async fn reconnect(
        &mut self,
        budget: &mut Budget,
        first_error: anyhow::Error,
    ) -> anyhow::Result<()> {
        let mut last_error = first_error;
        loop {
            let Some(delay) = budget.next_delay() else {
                return Err(last_error);
            };
            sleep(delay).await;
            match connect_once(&self.config, &self.client_id).await {
                Ok((socket, state, last_seq)) => {
                    self.socket = socket;
                    self.state = state;
                    self.last_seq = last_seq;
                    return Ok(());
                }
                Err(RecvError::Fatal(error)) => return Err(error),
                Err(RecvError::Transient(error)) => last_error = error,
            }
        }
    }

    async fn send(&mut self, message: &ClientMsg) -> Result<(), RecvError> {
        let text = serde_json::to_string(message).map_err(|e| RecvError::Fatal(e.into()))?;
        self.socket
            .send(Message::text(text))
            .await
            .map_err(classify_ws)
    }

    async fn receive_step(&mut self) -> Result<ServerMsg, RecvError> {
        let message = timeout(REPLY_LIMIT, receive_from(&mut self.socket))
            .await
            .map_err(|_| RecvError::Fatal(anyhow!("the daemon did not answer")))??;
        match &message {
            ServerMsg::Event { seq, event } => {
                self.last_seq = Some(*seq);
                self.state.apply(event);
            }
            ServerMsg::Snapshot { seq, state } => {
                self.last_seq = Some(*seq);
                self.state = (**state).clone();
            }
            _ => {}
        }
        Ok(message)
    }
}

async fn connect_once(
    config: &Config,
    client_id: &str,
) -> Result<
    (
        WebSocketStream<MaybeTlsStream<TcpStream>>,
        WorkspaceState,
        Option<u64>,
    ),
    RecvError,
> {
    let url = &config.endpoint.url;
    let limits = WebSocketConfig::default()
        .max_message_size(Some(MAX_INCOMING))
        .max_frame_size(Some(MAX_INCOMING));
    let connect = connect_async_with_config(config.endpoint.ws("/v1/ws"), Some(limits), false);
    let (mut socket, _) = timeout(CONNECT_LIMIT, connect)
        .await
        .map_err(|_| RecvError::Transient(anyhow!("{url} did not answer")))?
        .map_err(|error| {
            let transient = is_transient_ws(&error);
            let wrapped = anyhow::Error::from(error).context(format!("cannot connect to {url}"));
            if transient {
                RecvError::Transient(wrapped)
            } else {
                RecvError::Fatal(wrapped)
            }
        })?;
    let hello = ClientMsg::Hello {
        protocol: PROTOCOL_VERSION,
        build: config.build.clone(),
        client: config.kind.clone(),
        client_id: client_id.to_owned(),
        last_seq: None,
    };
    let text = serde_json::to_string(&hello).map_err(|e| RecvError::Fatal(e.into()))?;
    socket
        .send(Message::text(text))
        .await
        .map_err(classify_ws)?;
    loop {
        match timeout(CONNECT_LIMIT, receive_from(&mut socket))
            .await
            .map_err(|_| RecvError::Transient(anyhow!("{url} did not answer")))??
        {
            ServerMsg::Snapshot { seq, state } => return Ok((socket, *state, Some(seq))),
            ServerMsg::UpdateRequired { build } => {
                return Err(RecvError::Fatal(anyhow!(
                    "this mh does not match the daemon {build}"
                )));
            }
            _ => {}
        }
    }
}

async fn receive_from(
    socket: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
) -> Result<ServerMsg, RecvError> {
    loop {
        match socket.next().await {
            Some(Ok(Message::Text(text))) => {
                return serde_json::from_str(&text)
                    .context("unreadable message from the daemon")
                    .map_err(RecvError::Fatal);
            }
            Some(Ok(Message::Close(frame))) => {
                let restarting = frame
                    .as_ref()
                    .is_some_and(|f| f.reason.as_str() == "restarting");
                let err = anyhow!("the daemon closed the connection");
                if restarting || frame.is_none() {
                    return Err(RecvError::Transient(err));
                }
                return Err(RecvError::Fatal(err));
            }
            Some(Ok(_)) => {}
            Some(Err(error)) => return Err(classify_ws(error)),
            None => {
                return Err(RecvError::Transient(anyhow!(
                    "the daemon closed the connection"
                )));
            }
        }
    }
}

fn classify_ws(error: tokio_tungstenite::tungstenite::Error) -> RecvError {
    if is_transient_ws(&error) {
        RecvError::Transient(error.into())
    } else {
        RecvError::Fatal(error.into())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use futures_util::{SinkExt, StreamExt};
    use mh_client::Endpoint;
    use mh_protocol::chat;
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_async;
    use tokio_tungstenite::tungstenite::protocol::CloseFrame;
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

    use super::*;

    #[tokio::test]
    async fn link_retries_restarting_close_and_keeps_same_client_and_command_id() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let attempts = Arc::new(AtomicUsize::new(0));
        let seen_ids = Arc::new(std::sync::Mutex::new(Vec::<(String, u64)>::new()));
        let attempts_bg = attempts.clone();
        let seen_bg = seen_ids.clone();

        let server = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let n = attempts_bg.fetch_add(1, Ordering::SeqCst);
                let mut ws = accept_async(stream).await.unwrap();
                let Some(Ok(Message::Text(hello_text))) = ws.next().await else {
                    continue;
                };
                let ClientMsg::Hello { client_id, .. } = serde_json::from_str(&hello_text).unwrap()
                else {
                    panic!("expected hello");
                };
                let snap = serde_json::to_string(&ServerMsg::Snapshot {
                    seq: 1,
                    state: Box::new(WorkspaceState::default()),
                })
                .unwrap();
                ws.send(Message::text(snap)).await.unwrap();
                let Some(Ok(Message::Text(cmd_text))) = ws.next().await else {
                    continue;
                };
                let ClientMsg::Command { id, .. } = serde_json::from_str(&cmd_text).unwrap() else {
                    panic!("expected command");
                };
                seen_bg.lock().unwrap().push((client_id, id));
                if n == 0 {
                    // Simulate daemon restarting right after receiving the command.
                    ws.send(Message::Close(Some(CloseFrame {
                        code: CloseCode::Normal,
                        reason: "restarting".into(),
                    })))
                    .await
                    .unwrap();
                    continue;
                }
                let reply = serde_json::to_string(&ServerMsg::Reply { id, error: None }).unwrap();
                ws.send(Message::text(reply)).await.unwrap();
                break;
            }
        });

        let config = Config {
            endpoint: Endpoint {
                url: format!("http://{addr}"),
                token: "tok".into(),
            },
            kind: ClientKind::Cli,
            build: "0.0.13".into(),
            updater: None,
            outbox: None,
        };
        let mut link = Link::open_with_config(config).await.unwrap();
        link.run(Command::Chat(chat::Command::Stop)).await.unwrap();
        server.await.unwrap();

        let recorded = seen_ids.lock().unwrap();
        assert_eq!(recorded.len(), 2);
        assert_eq!(
            recorded[0], recorded[1],
            "client_id and command id must match across retry"
        );
    }

    #[tokio::test]
    async fn link_does_not_retry_update_required() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_bg = attempts.clone();

        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            attempts_bg.fetch_add(1, Ordering::SeqCst);
            let mut ws = accept_async(stream).await.unwrap();
            let _ = ws.next().await;
            let msg = serde_json::to_string(&ServerMsg::UpdateRequired {
                build: "9.9.9".into(),
            })
            .unwrap();
            ws.send(Message::text(msg)).await.unwrap();
        });

        let config = Config {
            endpoint: Endpoint {
                url: format!("http://{addr}"),
                token: "tok".into(),
            },
            kind: ClientKind::Cli,
            build: "0.0.13".into(),
            updater: None,
            outbox: None,
        };
        let err = Link::open_with_config(config)
            .await
            .err()
            .expect("expected update required failure");
        server.await.unwrap();
        assert!(err.to_string().contains("9.9.9"), "{err}");
        assert_eq!(attempts.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn link_opens_a_snapshot_larger_than_the_websocket_default() {
        const LARGE: usize = 17 << 20;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = accept_async(stream).await.unwrap();
            let _ = ws.next().await;
            let mut snapshot = serde_json::to_string(&ServerMsg::Snapshot {
                seq: 7,
                state: Box::new(WorkspaceState::default()),
            })
            .unwrap();
            snapshot.push_str(&" ".repeat(LARGE));
            let _ = ws.send(Message::text(snapshot)).await;
        });

        let config = Config {
            endpoint: Endpoint {
                url: format!("http://{addr}"),
                token: "tok".into(),
            },
            kind: ClientKind::Cli,
            build: "0.0.13".into(),
            updater: None,
            outbox: None,
        };
        let link = Link::open_with_config(config).await.unwrap();
        server.await.unwrap();
        assert_eq!(link.last_seq, Some(7));
    }
}
