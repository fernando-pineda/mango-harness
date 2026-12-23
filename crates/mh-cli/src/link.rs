use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use mh_client::Config;
use mh_protocol::envelope::ClientKind;
use mh_protocol::{ClientMsg, Command, PROTOCOL_VERSION, ServerMsg, WorkspaceState};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

const CONNECT_LIMIT: Duration = Duration::from_secs(10);
const REPLY_LIMIT: Duration = Duration::from_secs(120);

pub struct Link {
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
    next_id: u64,
    pub state: WorkspaceState,
}

fn client_id() -> anyhow::Result<String> {
    let id = getrandom::u64().map_err(|error| anyhow!("no randomness: {error}"))?;
    Ok(format!("mh-{id:016x}"))
}

impl Link {
    pub async fn open() -> anyhow::Result<Self> {
        let config = Config::load(ClientKind::Cli)?;
        let url = &config.endpoint.url;
        let connect = connect_async(config.endpoint.ws("/v1/ws"));
        let (socket, _) = timeout(CONNECT_LIMIT, connect)
            .await
            .with_context(|| format!("{url} did not answer"))?
            .with_context(|| format!("cannot connect to {url}"))?;
        let mut link = Self {
            socket,
            next_id: 1,
            state: WorkspaceState::default(),
        };
        link.send(&ClientMsg::Hello {
            protocol: PROTOCOL_VERSION,
            build: config.build.clone(),
            client: config.kind.clone(),
            client_id: client_id()?,
            last_seq: None,
        })
        .await?;
        loop {
            match link.receive().await? {
                ServerMsg::Snapshot { state, .. } => {
                    link.state = *state;
                    return Ok(link);
                }
                ServerMsg::UpdateRequired { build } => {
                    bail!("this mh does not match the daemon {build}")
                }
                _ => {}
            }
        }
    }

    pub async fn run(&mut self, command: Command) -> anyhow::Result<()> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&ClientMsg::Command { id, command }).await?;
        loop {
            if let ServerMsg::Reply {
                id: reply_id,
                error,
            } = self.next().await?
                && reply_id == id
            {
                return error.map_or(Ok(()), |error| Err(anyhow::Error::msg(error)));
            }
        }
    }

    pub async fn next(&mut self) -> anyhow::Result<ServerMsg> {
        let message = timeout(REPLY_LIMIT, self.receive())
            .await
            .context("the daemon did not answer")??;
        if let ServerMsg::Event { event, .. } = &message {
            self.state.apply(event);
        }
        Ok(message)
    }

    async fn send(&mut self, message: &ClientMsg) -> anyhow::Result<()> {
        let text = serde_json::to_string(message)?;
        Ok(self.socket.send(Message::text(text)).await?)
    }

    async fn receive(&mut self) -> anyhow::Result<ServerMsg> {
        loop {
            let message = self.socket.next().await;
            match message.context("the daemon closed the connection")?? {
                Message::Text(text) => return Ok(serde_json::from_str(&text)?),
                Message::Close(_) => bail!("the daemon closed the connection"),
                _ => {}
            }
        }
    }
}
