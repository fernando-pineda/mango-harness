use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use mh_protocol::{ClientMsg, PROTOCOL_VERSION, ServerMsg};
use tokio::net::TcpStream;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::{self, Message, protocol::WebSocketConfig};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async_with_config};

use crate::{Config, Failure, Pairing, Update, Waker};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const SILENCE_LIMIT: Duration = Duration::from_secs(30);
const FIRST_RETRY: Duration = Duration::from_millis(250);
const LAST_RETRY: Duration = Duration::from_secs(10);
const MAX_MESSAGE: usize = 256 << 20;

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Debug, thiserror::Error)]
enum LinkError {
    #[error("no answer from the daemon")]
    Silent(#[from] tokio::time::error::Elapsed),
    #[error(transparent)]
    Socket(#[from] tungstenite::Error),
    #[error("unreadable message: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the daemon closed the connection")]
    Closed,
    #[error("this build is out of date, the daemon runs {0}")]
    UpdateRequired(String),
}

struct Dropped;

pub(crate) struct Outlet {
    updates: mpsc::Sender<Update>,
    waker: Waker,
}

impl Outlet {
    pub(crate) fn new(updates: mpsc::Sender<Update>, waker: Waker) -> Self {
        Self { updates, waker }
    }

    fn push(&self, update: Update) {
        if self.updates.send(update).is_ok() {
            (self.waker)();
        }
    }
}

pub(crate) fn spawn(config: Config, outgoing: UnboundedReceiver<ClientMsg>, outlet: Outlet) {
    let link = Link {
        client_id: new_client_id(),
        config,
        outgoing,
        outlet,
        last_seq: None,
        active: false,
        in_flight: BTreeMap::new(),
        retry: FIRST_RETRY,
    };
    std::thread::Builder::new()
        .name("mh-sync".into())
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("the sync runtime starts")
                .block_on(link.run());
        })
        .expect("the sync thread starts");
}

struct Link {
    client_id: String,
    config: Config,
    outgoing: UnboundedReceiver<ClientMsg>,
    outlet: Outlet,
    last_seq: Option<u64>,
    active: bool,
    in_flight: BTreeMap<u64, ClientMsg>,
    retry: Duration,
}

impl Link {
    async fn run(mut self) {
        while !self.outgoing.is_closed() {
            match self.session().await {
                Ok(Dropped) => return,
                Err(error) => tracing::debug!(%error, "sync link lost"),
            }
            self.outlet.push(Update::Online(false));
            tokio::time::sleep(self.retry).await;
            self.retry = (self.retry * 2).min(LAST_RETRY);
        }
    }

    async fn session(&mut self) -> Result<Dropped, LinkError> {
        let mut socket = self.open().await?;
        self.retry = FIRST_RETRY;
        if self.last_seq.is_some() {
            self.outlet.push(Update::Online(true));
        }
        if self.active {
            send(&mut socket, &ClientMsg::SetActive { active: true }).await?;
        }
        for request in self.in_flight.values() {
            send(&mut socket, request).await?;
        }
        loop {
            tokio::select! {
                message = timeout(SILENCE_LIMIT, receive(&mut socket)) => {
                    if let Some(message) = message?? {
                        self.accept(message)?;
                    }
                }
                message = self.outgoing.recv() => {
                    let Some(message) = message else {
                        socket.close(None).await?;
                        return Ok(Dropped);
                    };
                    self.remember(&message);
                    send(&mut socket, &message).await?;
                }
            }
        }
    }

    fn remember(&mut self, message: &ClientMsg) {
        match message {
            ClientMsg::Command { id, .. } | ClientMsg::RequestPairing { id } => {
                self.in_flight.insert(*id, message.clone());
            }
            ClientMsg::SetActive { active } => self.active = *active,
            ClientMsg::Hello { .. } => {}
        }
    }

    async fn open(&self) -> Result<Socket, LinkError> {
        let url = self.config.endpoint.ws("/v1/ws");
        let limits = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE))
            .max_frame_size(Some(MAX_MESSAGE));
        let connect = connect_async_with_config(url, Some(limits), true);
        let (mut socket, _) = timeout(CONNECT_TIMEOUT, connect).await??;
        let hello = ClientMsg::Hello {
            protocol: PROTOCOL_VERSION,
            build: self.config.build.clone(),
            client: self.config.kind.clone(),
            client_id: self.client_id.clone(),
            last_seq: self.last_seq,
        };
        send(&mut socket, &hello).await?;
        loop {
            match timeout(SILENCE_LIMIT, receive(&mut socket)).await?? {
                Some(ServerMsg::Welcome { .. }) => return Ok(socket),
                Some(ServerMsg::UpdateRequired { build }) => {
                    return Err(LinkError::UpdateRequired(build));
                }
                _ => {}
            }
        }
    }

    fn accept(&mut self, message: ServerMsg) -> Result<(), LinkError> {
        match message {
            ServerMsg::Snapshot { seq, state } => {
                self.outlet.push(Update::Snapshot(state));
                if self.last_seq.replace(seq).is_none() {
                    self.outlet.push(Update::Online(true));
                }
            }
            ServerMsg::Event { seq, event } => {
                self.last_seq = Some(seq);
                self.outlet.push(Update::Event(Box::new(event)));
            }
            ServerMsg::Reply { id, error } => match self.in_flight.remove(&id) {
                Some(ClientMsg::Command { command, .. }) => {
                    let failure = error.map(|error| Box::new(Failure { command, error }));
                    self.outlet.push(Update::Settled { id, failure });
                }
                Some(ClientMsg::RequestPairing { .. }) => {
                    let pairing = Pairing::Failed(error.unwrap_or_default());
                    self.outlet.push(Update::Pairing(pairing));
                }
                _ => {}
            },
            ServerMsg::PairingLink {
                id,
                link,
                expires_at,
            } => {
                self.in_flight.remove(&id);
                self.outlet
                    .push(Update::Pairing(Pairing::Ready { link, expires_at }));
            }
            ServerMsg::UpdateRequired { build } => return Err(LinkError::UpdateRequired(build)),
            ServerMsg::Welcome { .. } => {}
        }
        Ok(())
    }
}

fn new_client_id() -> String {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("the system has randomness");
    mh_update::hex::encode(&bytes)
}

async fn receive(socket: &mut Socket) -> Result<Option<ServerMsg>, LinkError> {
    match socket.next().await.ok_or(LinkError::Closed)?? {
        Message::Text(text) => Ok(Some(serde_json::from_str(&text)?)),
        Message::Close(_) => Err(LinkError::Closed),
        _ => Ok(None),
    }
}

async fn send(socket: &mut Socket, message: &ClientMsg) -> Result<(), LinkError> {
    let text = serde_json::to_string(message)?;
    Ok(socket.send(Message::text(text)).await?)
}
