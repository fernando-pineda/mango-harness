use std::collections::HashMap;
use std::mem::{Discriminant, discriminant};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail};
use axum::extract::State;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::response::Response;
use mh_protocol::envelope::ClientKind;
use mh_protocol::{ClientMsg, Command, PROTOCOL_VERSION, ServerMsg};
use mh_store::{Claim, Follower, StoreError, Update};
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout};

use crate::App;

const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
const PING_EVERY: Duration = Duration::from_secs(10);
const SILENCE_LIMIT: Duration = Duration::from_secs(30);
const MAX_MESSAGE: usize = 64 << 20;

type Reply = (u64, Option<String>);

pub async fn upgrade(State(app): State<Arc<App>>, ws: WebSocketUpgrade) -> Response {
    ws.max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        .on_upgrade(move |socket| {
            let tasks = app.tasks.clone();
            tasks.track_future(async move {
                if let Err(error) = serve(app, socket).await {
                    tracing::debug!(%error, "client disconnected");
                }
            })
        })
}

async fn serve(app: Arc<App>, mut socket: WebSocket) -> anyhow::Result<()> {
    let hello = tokio::select! {
        biased;
        () = app.stop.cancelled() => return close(&mut socket, "restarting").await,
        hello = timeout(HELLO_TIMEOUT, socket.recv()) => {
            hello.context("no hello")?.context("closed before hello")??
        }
    };
    let Some(ClientMsg::Hello {
        protocol,
        build,
        client,
        client_id,
        last_seq,
    }) = parse(&hello)?
    else {
        return close(&mut socket, "expected hello").await;
    };
    let same_build = build == app.build || client == ClientKind::Mobile;
    if protocol != PROTOCOL_VERSION || !same_build {
        tracing::info!(?client, client_build = build, "client must update");
        let build = app.build.clone();
        send(&mut socket, &ServerMsg::UpdateRequired { build }).await?;
        return close(&mut socket, "update required").await;
    }
    let build = app.build.clone();
    let protocol = PROTOCOL_VERSION;
    send(&mut socket, &ServerMsg::Welcome { protocol, build }).await?;
    tracing::debug!(?client, ?last_seq, "client connected");

    let follower = app.store.follow(last_seq)?;
    let session = Session {
        app,
        socket,
        follower,
        client_id: client_id.into(),
    };
    session.run().await
}

struct Session {
    app: Arc<App>,
    socket: WebSocket,
    follower: Follower,
    client_id: Arc<str>,
}

impl Session {
    async fn run(mut self) -> anyhow::Result<()> {
        let (replies_tx, mut replies) = mpsc::unbounded_channel();
        let mut lanes = Lanes::new(self.app.clone(), self.client_id.clone(), replies_tx);
        let mut ping = tokio::time::interval(PING_EVERY);
        let mut heard = Instant::now();
        let stop = self.app.stop.clone();
        loop {
            tokio::select! {
                message = self.socket.recv() => {
                    let Some(message) = message else { return Ok(()) };
                    heard = Instant::now();
                    match parse(&message?) {
                        Ok(Some(ClientMsg::Command { id, command })) => lanes.push(id, command),
                        Ok(Some(ClientMsg::Hello { .. })) => {
                            return close(&mut self.socket, "already connected").await;
                        }
                        Ok(None) => {}
                        Err(error) => {
                            tracing::warn!(%error, "client sent an unreadable message");
                            return close(&mut self.socket, "unreadable message").await;
                        }
                    }
                }
                update = self.follower.next() => self.forward(update?).await?,
                Some(reply) = replies.recv() => self.reply(reply).await?,
                _ = ping.tick() => {
                    if heard.elapsed() > SILENCE_LIMIT {
                        bail!("client went silent");
                    }
                    deliver(&mut self.socket, Message::Ping(Default::default())).await?;
                }
                () = stop.cancelled() => break,
            }
        }
        drop(lanes);
        while let Some(reply) = replies.recv().await {
            self.reply(reply).await?;
        }
        self.flush().await?;
        close(&mut self.socket, "restarting").await
    }

    async fn reply(&mut self, (id, error): Reply) -> anyhow::Result<()> {
        self.flush().await?;
        send(&mut self.socket, &ServerMsg::Reply { id, error }).await
    }

    async fn flush(&mut self) -> anyhow::Result<()> {
        while let Some(update) = self.follower.try_next()? {
            self.forward(update).await?;
        }
        Ok(())
    }

    async fn forward(&mut self, update: Update) -> anyhow::Result<()> {
        let message = match update {
            Update::Snapshot { seq, state } => ServerMsg::Snapshot { seq, state },
            Update::Event(event) => ServerMsg::Event {
                seq: event.0,
                event: event.1.clone(),
            },
        };
        send(&mut self.socket, &message).await
    }
}

struct Lanes {
    app: Arc<App>,
    client_id: Arc<str>,
    replies: mpsc::UnboundedSender<Reply>,
    open: HashMap<Discriminant<Command>, mpsc::UnboundedSender<(u64, Command)>>,
}

impl Lanes {
    fn new(app: Arc<App>, client_id: Arc<str>, replies: mpsc::UnboundedSender<Reply>) -> Self {
        Self {
            app,
            client_id,
            replies,
            open: HashMap::new(),
        }
    }

    fn push(&mut self, id: u64, command: Command) {
        let lane = self.open.entry(discriminant(&command)).or_insert_with(|| {
            let (tx, rx) = mpsc::unbounded_channel();
            self.app.tasks.spawn(run_lane(
                self.app.clone(),
                self.client_id.clone(),
                rx,
                self.replies.clone(),
            ));
            tx
        });
        lane.send((id, command))
            .expect("a lane outlives its session");
    }
}

async fn run_lane(
    app: Arc<App>,
    client_id: Arc<str>,
    mut commands: mpsc::UnboundedReceiver<(u64, Command)>,
    replies: mpsc::UnboundedSender<Reply>,
) {
    while let Some((id, command)) = commands.recv().await {
        let error = match run_once(&app, &client_id, id, command).await {
            Ok(outcome) => outcome,
            Err(error) => Some(error.to_string()),
        };
        let _ = replies.send((id, error));
    }
}

async fn run_once(
    app: &Arc<App>,
    client_id: &str,
    id: u64,
    command: Command,
) -> Result<Option<String>, StoreError> {
    loop {
        let settled = app.settled.notified();
        tokio::pin!(settled);
        settled.as_mut().enable();
        match app.store.claim(client_id, id)? {
            Claim::New => break,
            Claim::Running => settled.await,
            Claim::Settled(outcome) => return Ok(outcome),
        }
    }
    let handler = app.clone();
    let handled = tokio::spawn(async move { handler.domains.handle(command).await }).await;
    let outcome = match handled {
        Ok(Ok(())) => app.store.failure(),
        Ok(Err(error)) => Some(error.to_string()),
        Err(panic) => {
            tracing::error!(%panic, "a command handler panicked");
            Some("internal error".into())
        }
    };
    app.store.settle(client_id, id, outcome.as_deref())?;
    app.settled.notify_waiters();
    Ok(outcome)
}

fn parse(message: &Message) -> serde_json::Result<Option<ClientMsg>> {
    match message {
        Message::Text(text) => serde_json::from_str(text).map(Some),
        _ => Ok(None),
    }
}

async fn send(socket: &mut WebSocket, message: &ServerMsg) -> anyhow::Result<()> {
    deliver(socket, Message::text(serde_json::to_string(message)?)).await
}

async fn deliver(socket: &mut WebSocket, message: Message) -> anyhow::Result<()> {
    timeout(SEND_TIMEOUT, socket.send(message))
        .await
        .context("client stopped reading")??;
    Ok(())
}

async fn close(socket: &mut WebSocket, reason: &'static str) -> anyhow::Result<()> {
    let frame = CloseFrame {
        code: close_code::NORMAL,
        reason: reason.into(),
    };
    deliver(socket, Message::Close(Some(frame))).await
}
