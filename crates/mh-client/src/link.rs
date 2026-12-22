use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Duration;

use futures_util::future::BoxFuture;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{FutureExt, SinkExt, StreamExt};
use mh_protocol::envelope::MAX_MESSAGE_BYTES;
use mh_protocol::{ClientMsg, Command, PROTOCOL_VERSION, ServerMsg, UnixMs};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::time::{Instant, sleep, sleep_until, timeout};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{self, Message, protocol::WebSocketConfig};
use tokio_tungstenite::{WebSocketStream, client_async_with_config};
use tokio_util::io::InspectReader;

use crate::outbox::{Outbox, Saved, Shelf, now_ms, waits_forever};
use crate::texts::Problem;
use crate::update::{Outdated, UpdateProblem, updated_to};
use crate::{Config, Failure, Pairing, Update, Waker};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const SILENCE_LIMIT: Duration = Duration::from_secs(30);
const LINK_PATIENCE: Duration = Duration::from_secs(30);
const FAREWELL_TIMEOUT: Duration = Duration::from_secs(1);
const FIRST_RETRY: Duration = Duration::from_millis(250);
const LAST_RETRY: Duration = Duration::from_secs(10);
const MAX_ATTEMPTS: u32 = 5;
const MAX_INCOMING: usize = 256 << 20;

trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

type Socket = WebSocketStream<Box<dyn Stream>>;
type Clock = Arc<dyn Fn() -> UnixMs + Send + Sync>;
type Dial =
    Arc<dyn Fn(String, u16) -> BoxFuture<'static, io::Result<Box<dyn Stream>>> + Send + Sync>;

#[derive(Debug, thiserror::Error)]
enum LinkError {
    #[error("no answer from the daemon")]
    Silent,
    #[error("cannot reach the daemon: {0}")]
    Unreachable(#[from] io::Error),
    #[error(transparent)]
    Socket(#[from] tungstenite::Error),
    #[error("unreadable message: {0}")]
    Json(#[from] serde_json::Error),
    #[error("this client only speaks http")]
    Encrypted,
    #[error("the daemon closed the connection")]
    Closed,
    #[error("this build is out of date, the daemon runs {0}")]
    UpdateRequired(String),
}

struct Dropped;

#[derive(Clone)]
struct World {
    dial: Dial,
    now: Clock,
    updated_to: Option<String>,
}

#[derive(Clone)]
struct Activity {
    last: Arc<Mutex<(Instant, UnixMs)>>,
    now: Clock,
}

impl Activity {
    fn new(now: Clock) -> Self {
        Self {
            last: Arc::new(Mutex::new((Instant::now(), now()))),
            now,
        }
    }

    fn touch(&self) {
        *self.last() = (Instant::now(), (self.now)());
    }

    fn last(&self) -> MutexGuard<'_, (Instant, UnixMs)> {
        self.last.lock().expect("no code panics with the activity")
    }

    async fn stops(&self) {
        loop {
            let last = self.last().0;
            if last.elapsed() >= SILENCE_LIMIT {
                return;
            }
            sleep_until(last + SILENCE_LIMIT).await;
        }
    }
}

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

pub(crate) fn spawn(
    config: Config,
    outbox: Outbox,
    outgoing: UnboundedReceiver<ClientMsg>,
    outlet: Outlet,
) {
    std::thread::Builder::new()
        .name("mh-sync".into())
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("the sync runtime starts")
                .block_on(async {
                    let world = World {
                        dial: Arc::new(|host, port| dial_tcp(host, port).boxed()),
                        now: Arc::new(now_ms),
                        updated_to: updated_to(),
                    };
                    Link::new(config, world, outbox, outgoing, outlet)
                        .run()
                        .await;
                });
        })
        .expect("the sync thread starts");
}

struct Request {
    message: ClientMsg,
    issued_at: UnixMs,
    attempts: u32,
}

struct Link {
    config: Config,
    world: World,
    client_id: String,
    shelf: Shelf,
    outgoing: UnboundedReceiver<ClientMsg>,
    outlet: Outlet,
    last_seq: Option<u64>,
    online: bool,
    outdated: Option<Outdated>,
    failed_updates: u32,
    active: bool,
    in_flight: BTreeMap<u64, Request>,
    linked_until: UnixMs,
    retry: Duration,
    max_message: usize,
}

impl Link {
    fn new(
        config: Config,
        world: World,
        outbox: Outbox,
        outgoing: UnboundedReceiver<ClientMsg>,
        outlet: Outlet,
    ) -> Self {
        let restore = |(id, saved): (u64, Saved)| {
            let request = Request {
                message: ClientMsg::Command {
                    id,
                    command: saved.command,
                },
                issued_at: saved.issued_at,
                attempts: 0,
            };
            (id, request)
        };
        Self {
            config,
            world,
            client_id: outbox.client_id,
            shelf: outbox.shelf,
            outgoing,
            outlet,
            last_seq: None,
            online: false,
            outdated: None,
            failed_updates: 0,
            active: false,
            in_flight: outbox.saved.into_iter().map(restore).collect(),
            linked_until: 0,
            retry: FIRST_RETRY,
            max_message: MAX_MESSAGE_BYTES,
        }
    }

    async fn run(mut self) {
        loop {
            let hello = ClientMsg::Hello {
                protocol: PROTOCOL_VERSION,
                build: self.config.build.clone(),
                client: self.config.kind.clone(),
                client_id: self.client_id.clone(),
                last_seq: self.last_seq,
            };
            let connecting = connect(self.world.clone(), self.config.endpoint.ws("/v1/ws"), hello);
            let ended = match self.while_offline(connecting).await {
                Err(Dropped) => return,
                Ok(Err(error)) => Err(error),
                Ok(Ok((socket, activity))) => {
                    self.failed_updates = 0;
                    self.set_outdated(None);
                    let ended = self.session(socket, &activity).await;
                    self.linked_until = activity.last().1;
                    if ended.is_err() {
                        self.count_attempt();
                    }
                    ended
                }
            };
            self.set_online(false);
            match ended {
                Ok(Dropped) => return,
                Err(LinkError::UpdateRequired(build)) => {
                    if let Err(problem) = self.update(&build).await {
                        tracing::warn!(build, ?problem, "cannot update this program");
                        self.failed_updates += 1;
                        if problem.lasts() || self.failed_updates > 1 {
                            self.set_outdated(Some(Outdated {
                                app: self.config.build.clone(),
                                daemon: build,
                                problem,
                            }));
                        }
                    }
                }
                Err(error) => {
                    tracing::debug!(%error, "sync link lost");
                    self.set_outdated(None);
                }
            }
            if self.while_offline(sleep(self.retry)).await.is_err() {
                return;
            }
            self.retry = (self.retry * 2).min(LAST_RETRY);
        }
    }

    async fn while_offline<T>(&mut self, work: impl Future<Output = T>) -> Result<T, Dropped> {
        tokio::pin!(work);
        loop {
            self.fail_expired();
            let now = (self.world.now)();
            let requests = self.in_flight.values();
            let deadline = requests.filter_map(|r| self.deadline(r)).min();
            let left = deadline.map_or(0, |at| (at - now).max(0) as u64);
            tokio::select! {
                output = &mut work => return Ok(output),
                message = self.outgoing.recv() => self.remember(&message.ok_or(Dropped)?),
                () = sleep(Duration::from_millis(left)), if deadline.is_some() => {}
            }
        }
    }

    fn deadline(&self, request: &Request) -> Option<UnixMs> {
        if matches!(&request.message, ClientMsg::Command { command, .. } if waits_forever(command))
        {
            return None;
        }
        Some(request.issued_at.max(self.linked_until) + LINK_PATIENCE.as_millis() as UnixMs)
    }

    fn fail_expired(&mut self) {
        let now = (self.world.now)();
        let expired: Vec<u64> = self
            .in_flight
            .iter()
            .filter(|(_, request)| self.deadline(request).is_some_and(|at| at <= now))
            .map(|(id, _)| *id)
            .collect();
        for id in expired {
            self.settle(id, Some(Problem::Offline));
        }
    }

    fn count_attempt(&mut self) {
        let Some((&id, oldest)) = self.in_flight.iter_mut().next() else {
            return;
        };
        oldest.attempts += 1;
        if oldest.attempts >= MAX_ATTEMPTS {
            let times = oldest.attempts;
            self.settle(id, Some(Problem::Dropped { times }));
        }
    }

    async fn update(&mut self, build: &str) -> Result<(), UpdateProblem> {
        let updater = self.config.updater.clone();
        let updater = updater.ok_or(UpdateProblem::NoUpdater)?;
        if self.world.updated_to.as_deref() == Some(build) {
            return Err(UpdateProblem::Unchanged);
        }
        let endpoint = self.config.endpoint.clone();
        let installer = updater.clone();
        let wanted = build.to_string();
        let installing = tokio::task::spawn_blocking(move || installer.install(&endpoint, &wanted));
        self.outlet.push(Update::Installing(true));
        let installed = self.while_offline(installing).await;
        self.outlet.push(Update::Installing(false));
        let Ok(installed) = installed else {
            return Ok(());
        };
        installed.map_err(|error| UpdateProblem::Failed(error.to_string()))??;
        while let Ok(message) = self.outgoing.try_recv() {
            self.remember(&message);
        }
        self.save_all();
        let error = (updater.relaunch)(&updater.exe, build, self.active);
        Err(UpdateProblem::NotRestarted(error.to_string()))
    }

    fn save_all(&self) {
        for (&id, request) in &self.in_flight {
            if let ClientMsg::Command { command, .. } = &request.message
                && !matches!(command, Command::Connectors(c) if c.may_hold_secrets())
            {
                let saved = Saved {
                    command: command.clone(),
                    issued_at: request.issued_at.max(self.linked_until),
                };
                self.shelf.save(id, &saved);
            }
        }
    }

    async fn session(&mut self, socket: Socket, activity: &Activity) -> Result<Dropped, LinkError> {
        self.fail_expired();
        let (sink, mut incoming) = socket.split();
        let (writes, queue) = unbounded_channel();
        let writer = write_all(sink, queue);
        tokio::pin!(writer);

        self.retry = FIRST_RETRY;
        if self.last_seq.is_some() {
            self.set_online(true);
        }
        let mut unsent = Vec::new();
        if self.active {
            unsent.push(ClientMsg::SetActive { active: true });
        }
        unsent.extend(
            self.in_flight
                .values()
                .map(|request| request.message.clone()),
        );
        loop {
            for message in unsent.drain(..) {
                if let Some(text) = self.encode(&message)? {
                    let _ = writes.send(text);
                }
            }
            tokio::select! {
                ended = &mut writer => return Err(ended.err().unwrap_or(LinkError::Closed)),
                () = activity.stops() => return Err(LinkError::Silent),
                message = receive(&mut incoming) => {
                    if let Some(message) = message? {
                        self.accept(message)?;
                    }
                }
                message = self.outgoing.recv() => {
                    let Some(message) = message else {
                        drop(writes);
                        let _ = timeout(FAREWELL_TIMEOUT, writer).await;
                        return Ok(Dropped);
                    };
                    self.remember(&message);
                    unsent.push(message);
                }
            }
        }
    }

    fn encode(&mut self, message: &ClientMsg) -> Result<Option<String>, LinkError> {
        let text = serde_json::to_string(message)?;
        if text.len() <= self.max_message {
            return Ok(Some(text));
        }
        if let ClientMsg::Command { id, .. } = message {
            self.settle(*id, Some(Problem::TooLarge));
        }
        Ok(None)
    }

    fn remember(&mut self, message: &ClientMsg) {
        let id = match message {
            ClientMsg::Command { id, .. } | ClientMsg::RequestPairing { id } => *id,
            ClientMsg::SetActive { active } => {
                self.active = *active;
                return;
            }
            ClientMsg::Hello { .. } => return,
        };
        let request = Request {
            message: message.clone(),
            issued_at: (self.world.now)(),
            attempts: 0,
        };
        self.in_flight.insert(id, request);
    }

    fn accept(&mut self, message: ServerMsg) -> Result<(), LinkError> {
        match message {
            ServerMsg::Snapshot { seq, state } => {
                self.last_seq = Some(seq);
                self.outlet.push(Update::Snapshot(state));
                self.set_online(true);
            }
            ServerMsg::Event { seq, event } => {
                self.last_seq = Some(seq);
                self.outlet.push(Update::Event(Box::new(event)));
            }
            ServerMsg::Reply { id, error } => self.settle(id, error.map(Problem::Refused)),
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

    fn settle(&mut self, id: u64, problem: Option<Problem>) {
        match self.in_flight.remove(&id).map(|request| request.message) {
            Some(ClientMsg::Command { command, .. }) => {
                self.shelf.remove(id);
                let failure = problem.map(|problem| Box::new(Failure { command, problem }));
                self.outlet.push(Update::Settled { id, failure });
            }
            Some(ClientMsg::RequestPairing { .. }) => {
                let problem = problem.unwrap_or(Problem::Refused(String::new()));
                self.outlet.push(Update::Pairing(Pairing::Failed(problem)));
            }
            _ => {}
        }
    }

    fn set_outdated(&mut self, outdated: Option<Outdated>) {
        if self.outdated != outdated {
            self.outdated.clone_from(&outdated);
            self.outlet.push(Update::Outdated(outdated));
        }
    }

    fn set_online(&mut self, online: bool) {
        if self.online != online {
            self.online = online;
            self.outlet.push(Update::Online(online));
        }
    }
}

async fn dial_tcp(host: String, port: u16) -> io::Result<Box<dyn Stream>> {
    let tcp = TcpStream::connect((host, port)).await?;
    tcp.set_nodelay(true)?;
    Ok(Box::new(tcp))
}

async fn connect(
    world: World,
    url: String,
    hello: ClientMsg,
) -> Result<(Socket, Activity), LinkError> {
    let activity = Activity::new(world.now);
    let opening = async {
        let request = url.into_client_request()?;
        if request.uri().scheme_str() != Some("ws") {
            return Err(LinkError::Encrypted);
        }
        let host = request.uri().host().unwrap_or_default();
        let port = request.uri().port_u16().unwrap_or(80);
        let stream = (world.dial)(host.trim_matches(['[', ']']).into(), port).await?;
        let heard = activity.clone();
        let stream: Box<dyn Stream> = Box::new(InspectReader::new(stream, move |bytes| {
            if !bytes.is_empty() {
                heard.touch();
            }
        }));
        let limits = WebSocketConfig::default()
            .max_message_size(Some(MAX_INCOMING))
            .max_frame_size(Some(MAX_INCOMING));
        let (mut socket, _) = client_async_with_config(request, stream, Some(limits)).await?;
        let hello = serde_json::to_string(&hello)?;
        socket.send(Message::text(hello)).await?;
        loop {
            match socket.next().await.ok_or(LinkError::Closed)?? {
                Message::Text(text) => match serde_json::from_str(&text)? {
                    ServerMsg::Welcome { .. } => return Ok(socket),
                    ServerMsg::UpdateRequired { build } => {
                        return Err(LinkError::UpdateRequired(build));
                    }
                    _ => {}
                },
                Message::Close(_) => return Err(LinkError::Closed),
                _ => {}
            }
        }
    };
    let socket = timeout(CONNECT_TIMEOUT, opening)
        .await
        .map_err(|_| LinkError::Silent)??;
    Ok((socket, activity))
}

async fn write_all(
    mut sink: SplitSink<Socket, Message>,
    mut queue: UnboundedReceiver<String>,
) -> Result<(), LinkError> {
    while let Some(text) = queue.recv().await {
        sink.send(Message::text(text)).await?;
    }
    Ok(sink.close().await?)
}

async fn receive(incoming: &mut SplitStream<Socket>) -> Result<Option<ServerMsg>, LinkError> {
    match incoming.next().await.ok_or(LinkError::Closed)?? {
        Message::Text(text) => Ok(Some(serde_json::from_str(&text)?)),
        Message::Close(_) => Err(LinkError::Closed),
        _ => Ok(None),
    }
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
