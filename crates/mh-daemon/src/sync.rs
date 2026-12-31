use std::collections::{HashMap, VecDeque};
use std::mem::{Discriminant, discriminant};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail};
use axum::Extension;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, header};
use axum::response::Response;
use mh_core::{DomainError, Hub, Presence, Sender};
use mh_i18n::Text;
use mh_protocol::envelope::{ClientKind, MAX_MESSAGE_BYTES};
use mh_protocol::{ClientMsg, Command, PROTOCOL_VERSION, ServerMsg, agents, chat};
use mh_store::{Claim, Follower, INTERRUPTED, StoreError, Update};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::{MissedTickBehavior, timeout};

use crate::auth::Caller;
use crate::hub::Seat;
use crate::sockets::Connection;
use crate::tailscale::TailscaleError;
use crate::{App, pairing, partial, permissions, texts};

const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
const FAREWELL_TIMEOUT: Duration = Duration::from_millis(500);
const PING_EVERY: Duration = Duration::from_secs(10);
const MAX_SILENT_PINGS: u32 = 3;
const MAX_LOGGED_KIND: usize = 64;
const AGENT_REVOKED: &str = "this agent's token was revoked";

type Reply = (u64, Option<String>);

pub async fn upgrade(
    State(app): State<Arc<App>>,
    Extension(caller): Extension<Caller>,
    ConnectInfo(connection): ConnectInfo<Connection>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
    let host = host.map(str::to_string);
    ws.max_message_size(MAX_MESSAGE_BYTES)
        .max_frame_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| {
            let tasks = app.tasks.clone();
            let peer = Peer { socket, connection };
            tasks.track_future(async move {
                if let Err(error) = serve(app, caller, host, peer).await {
                    tracing::debug!(%error, "client disconnected");
                }
            })
        })
}

async fn serve(
    app: Arc<App>,
    caller: Caller,
    host: Option<String>,
    mut peer: Peer,
) -> anyhow::Result<()> {
    let hello = tokio::select! {
        biased;
        () = app.stop.cancelled() => return peer.close("restarting").await,
        hello = timeout(HELLO_TIMEOUT, peer.socket.recv()) => {
            hello.context("no hello")?.context("closed before hello")??
        }
    };
    let Incoming::Message(ClientMsg::Hello {
        protocol,
        build,
        client,
        client_id,
        last_seq,
    }) = parse(&hello)?
    else {
        return peer.close("expected hello").await;
    };
    let is_mobile = matches!(client, ClientKind::Mobile);
    let client_build = build;
    let same_build =
        client_build == app.build || matches!(client, ClientKind::Mobile | ClientKind::Cli);
    if protocol != PROTOCOL_VERSION || !same_build {
        tracing::info!(?client, client_build, "client must update");
        let build = app.build.clone();
        peer.send(&ServerMsg::UpdateRequired { build }).await?;
        return peer.close("update required").await;
    }
    let build = app.build.clone();
    let protocol = PROTOCOL_VERSION;
    peer.send(&ServerMsg::Welcome { protocol, build }).await?;

    let follower = app.store.follow(last_seq)?;
    if is_mobile {
        tracing::info!(?client, client_build, ?last_seq, "mobile client connected");
    } else {
        tracing::debug!(?client, ?last_seq, "client connected");
    }
    let device = match &caller {
        Caller::Device(id) => Some(id.clone()),
        Caller::Owner | Caller::Agent { .. } => None,
    };
    let seat = (caller.sender() == Sender::Owner).then(|| {
        app.hub.join(Presence {
            client_id: client_id.clone(),
            client,
            device,
            active: false,
        })
    });
    let session = Session {
        app,
        peer,
        follower,
        client_id: client_id.into(),
        caller,
        host,
        seat,
    };
    let result = session.run().await;
    if is_mobile {
        match &result {
            Ok(()) => tracing::info!(client_build, "mobile client disconnected"),
            Err(error) => tracing::info!(client_build, %error, "mobile client disconnected"),
        }
    }
    result
}

struct Session {
    app: Arc<App>,
    peer: Peer,
    follower: Follower,
    client_id: Arc<str>,
    caller: Caller,
    host: Option<String>,
    seat: Option<Seat>,
}

impl Session {
    async fn run(mut self) -> anyhow::Result<()> {
        let (replies_tx, mut replies) = mpsc::unbounded_channel();
        let mut lanes = Lanes::new(
            self.app.clone(),
            self.caller.clone(),
            self.client_id.clone(),
            replies_tx,
        );
        let mut ping = tokio::time::interval(PING_EVERY);
        ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut silent_pings = 0;
        let stop = self.app.stop.clone();
        loop {
            tokio::select! {
                message = self.peer.socket.recv() => {
                    let Some(message) = message else { return Ok(()) };
                    match parse(&message?) {
                        Ok(Incoming::Request(request)) => lanes.push(request),
                        Ok(Incoming::Message(ClientMsg::RequestPairing { id })) => {
                            self.send_pairing_link(id).await?;
                        }
                        Ok(Incoming::Message(ClientMsg::SetActive { active })) => {
                            if let Some(seat) = &self.seat {
                                seat.set_active(active);
                            }
                        }
                        Ok(Incoming::Message(_)) => {
                            return self.peer.close("already connected").await;
                        }
                        Ok(Incoming::Unknown { id: Some(id) }) => {
                            let lang = self.app.lang(&self.caller.sender());
                            let error = Some(texts::UNKNOWN_REQUEST.get(lang).into());
                            self.peer.send(&ServerMsg::Reply { id, error }).await?;
                        }
                        Ok(Incoming::Unknown { id: None } | Incoming::Control) => {}
                        Err(error) => {
                            tracing::warn!(%error, "a client sent invalid json");
                            return self.peer.close("invalid json").await;
                        }
                    }
                }
                update = self.follower.next() => self.forward(update?).await?,
                Some(reply) = replies.recv() => self.reply(reply).await?,
                _ = ping.tick() => {
                    silent_pings = if self.peer.connection.was_heard() { 0 } else { silent_pings + 1 };
                    if silent_pings >= MAX_SILENT_PINGS {
                        bail!("client went silent");
                    }
                    self.peer.deliver(Message::Ping(Default::default())).await?;
                }
                () = stop.cancelled() => break,
            }
        }
        drop(lanes);
        while let Some(reply) = replies.recv().await {
            self.reply(reply).await?;
        }
        self.flush().await?;
        self.peer.close("restarting").await
    }

    async fn reply(&mut self, (id, error): Reply) -> anyhow::Result<()> {
        self.flush().await?;
        self.peer.send(&ServerMsg::Reply { id, error }).await
    }

    async fn send_pairing_link(&mut self, id: u64) -> anyhow::Result<()> {
        let app = &self.app;
        let lang = app.hub.lang();
        if matches!(self.caller, Caller::Device(_)) {
            return self
                .peer
                .send(&ServerMsg::Reply {
                    id,
                    error: Some(texts::PHONE_CANNOT_PAIR.get(lang).into()),
                })
                .await;
        }
        let base_url = match pairing::reachable_url(
            app.public_url.as_deref(),
            self.host.as_deref(),
            app.listeners.static_addrs(),
        ) {
            Some(url) => Ok(url),
            None => app.ensure_tailscale_reachable().await,
        };
        let message = match base_url {
            Ok(base_url) => {
                let link = app.codes.issue(&base_url)?;
                ServerMsg::PairingLink {
                    id,
                    link: link.url,
                    expires_at: link.expires_at,
                }
            }
            Err(error) => {
                let reason = match error {
                    TailscaleError::NotDetected => texts::NO_ADDRESS,
                    TailscaleError::NotConnected => texts::TAILSCALE_NOT_CONNECTED,
                    TailscaleError::BindFailed => texts::TAILSCALE_BIND_FAILED,
                };
                ServerMsg::Reply {
                    id,
                    error: Some(reason.get(lang).into()),
                }
            }
        };
        self.peer.send(&message).await
    }

    async fn flush(&mut self) -> anyhow::Result<()> {
        while let Some(update) = self.follower.try_next()? {
            self.forward(update).await?;
        }
        Ok(())
    }

    async fn forward(&mut self, update: Update) -> anyhow::Result<()> {
        let mut message = match update {
            Update::Snapshot { seq, mut state } => {
                mh_protocol::history::bound_state_for_wire(&mut state);
                ServerMsg::Snapshot { seq, state }
            }
            Update::Event(event) => ServerMsg::Event {
                seq: event.0,
                event: mh_protocol::history::bound_event_for_wire(event.1.clone()),
            },
        };
        if matches!(self.caller, Caller::Agent { .. }) {
            permissions::hide_logins(&mut message);
        }
        self.peer.send(&message).await
    }
}

struct Lanes {
    app: Arc<App>,
    caller: Caller,
    client_id: Arc<str>,
    replies: mpsc::UnboundedSender<Reply>,
    open: HashMap<(Discriminant<Command>, bool), mpsc::UnboundedSender<Request>>,
}

impl Lanes {
    fn new(
        app: Arc<App>,
        caller: Caller,
        client_id: Arc<str>,
        replies: mpsc::UnboundedSender<Reply>,
    ) -> Self {
        Self {
            app,
            caller,
            client_id,
            replies,
            open: HashMap::new(),
        }
    }

    fn push(&mut self, request: Request) {
        let lane = self
            .open
            .entry((discriminant(&request.command), request.is_heard()))
            .or_insert_with(|| {
                let (tx, rx) = mpsc::unbounded_channel();
                self.app.tasks.spawn(run_lane(
                    self.app.clone(),
                    self.caller.clone(),
                    self.client_id.clone(),
                    rx,
                    self.replies.clone(),
                ));
                tx
            });
        let _ = lane.send(request);
    }
}

async fn run_lane(
    app: Arc<App>,
    caller: Caller,
    client_id: Arc<str>,
    mut requests: mpsc::UnboundedReceiver<Request>,
    replies: mpsc::UnboundedSender<Reply>,
) {
    let mut later = VecDeque::new();
    loop {
        let request = match later.pop_front() {
            Some(request) => Some(request),
            None => requests.recv().await,
        };
        let Some(request) = request else { return };
        let is_note = request.is_note();
        let running = answer(&app, &caller, &client_id, request);
        tokio::pin!(running);
        let reply = loop {
            let next: Request = tokio::select! {
                biased;
                reply = &mut running => break reply,
                Some(next) = requests.recv(), if is_note => next,
            };
            if next.is_stop() && later.is_empty() {
                if let Some(reply) = answer(&app, &caller, &client_id, next).await {
                    let _ = replies.send(reply);
                }
                continue;
            }
            if next.is_stop() && matches!(refusal(&app, &caller, &next.command), Ok(None)) {
                let _ = app
                    .domains
                    .handle(caller.sender(), next.command.clone())
                    .await;
            }
            later.push_back(next);
        };
        let Some(reply) = reply else { return };
        let _ = replies.send(reply);
    }
}

fn refusal(app: &App, caller: &Caller, command: &Command) -> Result<Option<String>, StoreError> {
    let sender = caller.sender();
    Ok(if app.allows(caller)? {
        permissions::refusal(&sender, command).map(Into::into)
    } else {
        Some(match sender {
            Sender::Owner => texts::REVOKED.get(app.hub.lang()).into(),
            Sender::Agent(_) => AGENT_REVOKED.into(),
        })
    })
}

async fn answer(
    app: &Arc<App>,
    caller: &Caller,
    client_id: &str,
    request: Request,
) -> Option<Reply> {
    let (id, sender) = (request.id, caller.sender());
    let outcome = match refusal(app, caller, &request.command) {
        Ok(None) => run_once(app, client_id, sender.clone(), request).await,
        refused => refused.map(Ran::Ended),
    };
    match outcome {
        Ok(Ran::Ended(error)) => Some((id, error)),
        Ok(Ran::Cut) => None,
        Err(error) => {
            tracing::error!(%error, "cannot record a command");
            Some((id, Some(texts::NOT_SAVED.get(app.lang(&sender)).into())))
        }
    }
}

enum Ran {
    Ended(Option<String>),
    Cut,
}

async fn run_once(
    app: &Arc<App>,
    client_id: &str,
    sender: Sender,
    request: Request,
) -> Result<Ran, StoreError> {
    let id = request.id;
    loop {
        let settled = app.settled.notified();
        tokio::pin!(settled);
        settled.as_mut().enable();
        match app.store.claim(client_id, id)? {
            Claim::New => break,
            Claim::Running => tokio::select! {
                () = settled => {}
                () = app.stop.cancelled(), if request.is_note() => return Ok(Ran::Cut),
            },
            Claim::Settled(outcome) => return Ok(Ran::Ended(outcome)),
        }
    }
    let (is_heard, is_note) = (request.is_heard(), request.is_note());
    let (handler, from) = (app.clone(), sender.clone());
    let mut handled = tokio::spawn(async move { request.run(&handler, from).await });
    let handled = tokio::select! {
        handled = &mut handled => handled,
        () = app.stop.cancelled(), if is_heard || is_note => {
            handled.abort();
            handled.await
        }
    };
    let say = |text: Text| text.get(app.lang(&sender)).into();
    let outcome = match handled {
        Ok(Ok(())) => app.store.failure().map(|_| say(texts::NOT_SAVED)),
        Ok(Err(error)) => Some(error.to_string()),
        Err(stopped) if stopped.is_cancelled() && is_note => return Ok(Ran::Cut),
        Err(stopped) if stopped.is_cancelled() => Some(say(INTERRUPTED)),
        Err(panic) => {
            tracing::error!(%panic, "a command handler panicked");
            Some(say(texts::INTERNAL))
        }
    };
    app.store.settle(client_id, id, outcome.as_deref())?;
    app.settled.notify_waiters();
    Ok(Ran::Ended(outcome))
}

struct Request {
    id: u64,
    command: Command,
    sent_settings: Option<Value>,
}

impl Request {
    fn is_heard(&self) -> bool {
        matches!(
            self.command,
            Command::Agents(
                agents::Command::RequestChangesAudio { .. }
                    | agents::Command::SendGroupAudio { .. }
            )
        )
    }

    fn is_note(&self) -> bool {
        matches!(self.command, Command::Chat(chat::Command::SendAudio { .. }))
    }

    fn is_stop(&self) -> bool {
        matches!(self.command, Command::Chat(chat::Command::Stop))
    }

    async fn run(self, app: &App, sender: Sender) -> Result<(), DomainError> {
        let Some(sent) = self.sent_settings else {
            return app.domains.handle(sender, self.command).await;
        };
        let _turn = app.settings_turn.lock().await;
        let command = partial::complete(sent, &app.hub.snapshot().settings).map_err(|error| {
            tracing::warn!(kind = ?error.classify(), "cannot complete a settings command");
            DomainError::Invalid(texts::UNKNOWN_REQUEST.get(app.lang(&sender)).into())
        })?;
        app.domains.handle(sender, Command::Settings(command)).await
    }
}

enum Incoming {
    Request(Request),
    Message(ClientMsg),
    Unknown { id: Option<u64> },
    Control,
}

fn parse(message: &Message) -> serde_json::Result<Incoming> {
    let Message::Text(text) = message else {
        return Ok(Incoming::Control);
    };
    match serde_json::from_str(text) {
        Ok(ClientMsg::Command { id, command }) => {
            let sent_settings = match command {
                Command::Settings(_) => {
                    let mut message: Value = serde_json::from_str(text)?;
                    Some(message["command"]["command"].take())
                }
                _ => None,
            };
            return Ok(Incoming::Request(Request {
                id,
                command,
                sent_settings,
            }));
        }
        Ok(message) => return Ok(Incoming::Message(message)),
        Err(_) => {}
    }
    let message: Value = serde_json::from_str(text)?;
    let id = message["id"].as_u64();
    let kind: Option<String> = message["type"]
        .as_str()
        .map(|kind| kind.chars().take(MAX_LOGGED_KIND).collect());
    tracing::warn!(
        ?kind,
        id,
        "a client sent something this build does not know"
    );
    Ok(Incoming::Unknown { id })
}

struct Peer {
    socket: WebSocket,
    connection: Connection,
}

impl Peer {
    async fn send(&mut self, message: &ServerMsg) -> anyhow::Result<()> {
        self.deliver(Message::text(serde_json::to_string(message)?))
            .await
    }

    async fn deliver(&mut self, message: Message) -> anyhow::Result<()> {
        self.connection
            .while_it_moves(SEND_TIMEOUT, self.socket.send(message))
            .await
            .context("client stopped reading")??;
        Ok(())
    }

    async fn close(&mut self, reason: &'static str) -> anyhow::Result<()> {
        let frame = CloseFrame {
            code: close_code::NORMAL,
            reason: reason.into(),
        };
        self.deliver(Message::Close(Some(frame))).await?;
        let farewell = async { while let Some(Ok(_)) = self.socket.recv().await {} };
        let _ = timeout(FAREWELL_TIMEOUT, farewell).await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use mh_i18n::Lang;
    use mh_protocol::{Event, learning, settings};

    use super::*;

    async fn answers(app: &Arc<App>, caller: Caller) -> Vec<Reply> {
        let (replies, mut answered) = mpsc::unbounded_channel();
        let (queue, requests) = mpsc::unbounded_channel();
        for id in 1..=2 {
            let forget = learning::Command::Forget { id: "note".into() };
            let request = Request {
                id,
                command: Command::Learning(forget),
                sent_settings: None,
            };
            assert!(queue.send(request).is_ok());
        }
        drop(queue);
        run_lane(app.clone(), caller, "nico".into(), requests, replies).await;
        let mut all = Vec::new();
        while let Ok(reply) = answered.try_recv() {
            all.push(reply);
        }
        all
    }

    #[tokio::test]
    async fn the_owner_reads_refusals_in_the_app_language_and_agents_in_english() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::for_test(dir.path());
        for lang in Lang::ALL {
            let mut general = app.hub.snapshot().settings.general;
            general.language = lang.code().into();
            let changed = settings::Command::SetGeneral(general).event();
            app.hub.emit(Event::Settings(changed));

            let unpaired = Caller::Device("iphone".into());
            for (_, error) in answers(&app, unpaired).await {
                assert_eq!(error.as_deref(), Some(texts::REVOKED.get(lang)));
            }
            assert_eq!(app.lang(&Sender::Owner), lang);
            assert_eq!(app.lang(&Sender::Agent("nico".into())), Lang::En);
        }
    }

    #[tokio::test]
    async fn commands_queued_before_a_revocation_never_run() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::for_test(dir.path());
        let token = app.hub.issue_agent_token("nico").unwrap();
        let caller = app.hub.agent_with_token(&token).unwrap();
        let revoked = |id| (id, Some(AGENT_REVOKED.to_string()));

        app.hub.revoke_agent_token("nico");
        assert_eq!(
            answers(&app, caller.clone()).await,
            [revoked(1), revoked(2)]
        );
        let again = app.hub.issue_agent_token("nico").unwrap();
        assert_eq!(answers(&app, caller).await, [revoked(1), revoked(2)]);

        let caller = app.hub.agent_with_token(&again).unwrap();
        for (_, error) in answers(&app, caller).await {
            assert_ne!(error.as_deref(), Some(AGENT_REVOKED));
        }
    }
}
