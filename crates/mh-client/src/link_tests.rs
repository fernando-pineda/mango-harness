use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};

use mh_protocol::envelope::ClientKind;
use mh_protocol::{Command, Event, WorkspaceState, agents, chat};
use mh_update::{SecretKey, bundle};
use tempfile::TempDir;
use tokio::io::{DuplexStream, duplex};
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;
use tokio_tungstenite::accept_async;

use super::*;
use crate::Endpoint;
use crate::update::Updater;

const PIPE: usize = 64 << 10;
const MAX_MESSAGE: usize = 1 << 20;

struct Network {
    up: Arc<AtomicBool>,
    asleep: Arc<AtomicI64>,
    world: World,
    accepted: UnboundedReceiver<DuplexStream>,
}

impl Network {
    fn new(up: bool) -> Self {
        let up = Arc::new(AtomicBool::new(up));
        let (sender, accepted) = unbounded_channel();
        let reachable = up.clone();
        let dial: Dial = Arc::new(move |_, _| {
            let (ours, theirs) = duplex(PIPE);
            let reachable = reachable.load(Ordering::Relaxed) && sender.send(theirs).is_ok();
            async move {
                if !reachable {
                    return Err(io::ErrorKind::ConnectionRefused.into());
                }
                let stream: Box<dyn Stream> = Box::new(ours);
                Ok(stream)
            }
            .boxed()
        });
        let asleep = Arc::new(AtomicI64::new(0));
        let (suspended, started) = (asleep.clone(), Instant::now());
        let now: Clock = Arc::new(move || {
            started.elapsed().as_millis() as UnixMs + suspended.load(Ordering::Relaxed)
        });
        Self {
            up,
            asleep,
            world: World {
                dial,
                now,
                updated_to: None,
            },
            accepted,
        }
    }

    fn suspend(&self, time: Duration) {
        let time = time.as_millis() as UnixMs;
        self.asleep.fetch_add(time, Ordering::Relaxed);
    }

    fn turn(&self, up: bool) {
        self.up.store(up, Ordering::Relaxed);
    }
}

struct Side {
    outgoing: UnboundedSender<ClientMsg>,
    shelf: Shelf,
    updates: mpsc::Receiver<Update>,
    wakes: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

impl Side {
    fn start(network: &Network, outbox: Outbox) -> Self {
        Self::start_at("http://mango:4870", network, outbox)
    }

    fn start_at(url: &str, network: &Network, outbox: Outbox) -> Self {
        let endpoint = Endpoint {
            url: url.into(),
            token: "token".into(),
        };
        let config = Config::new(endpoint, ClientKind::Desktop);
        Self::start_with(config, network, outbox)
    }

    fn start_with(config: Config, network: &Network, outbox: Outbox) -> Self {
        let shelf = outbox.shelf.clone();
        let (outgoing, inbox) = unbounded_channel();
        let (sender, updates) = mpsc::channel();
        let wakes = Arc::new(AtomicUsize::new(0));
        let counter = wakes.clone();
        let waker: Waker = Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        });
        let mut link = Link::new(
            config,
            network.world.clone(),
            outbox,
            inbox,
            Outlet::new(sender, waker),
        );
        link.max_message = MAX_MESSAGE;
        Self {
            outgoing,
            shelf,
            updates,
            wakes,
            task: tokio::spawn(link.run()),
        }
    }

    fn send(&self, id: u64, command: Command) {
        self.shelf.keep(id, &command);
        self.outgoing
            .send(ClientMsg::Command { id, command })
            .unwrap();
    }

    fn reasons(&self) -> Vec<Option<UpdateProblem>> {
        self.updates
            .try_iter()
            .filter_map(|update| match update {
                Update::Outdated(outdated) => Some(outdated.map(|it| it.problem)),
                _ => None,
            })
            .collect()
    }

    fn failures(&self) -> Vec<(u64, Command)> {
        self.updates
            .try_iter()
            .filter_map(|update| match update {
                Update::Settled { id, failure } => Some((id, failure?.command)),
                _ => None,
            })
            .collect()
    }
}

struct Peer(WebSocketStream<DuplexStream>);

impl Peer {
    async fn accept(network: &mut Network) -> (Self, String) {
        let stream = network.accepted.recv().await.unwrap();
        let mut peer = Self(accept_async(stream).await.unwrap());
        let Some(ClientMsg::Hello {
            build, client_id, ..
        }) = peer.next().await
        else {
            panic!("expected hello");
        };
        let protocol = PROTOCOL_VERSION;
        peer.send(ServerMsg::Welcome { protocol, build }).await;
        let state = Box::new(WorkspaceState::default());
        peer.send(ServerMsg::Snapshot { seq: 1, state }).await;
        (peer, client_id)
    }

    async fn refuse(network: &mut Network, build: &str) {
        let stream = network.accepted.recv().await.unwrap();
        let mut peer = Self(accept_async(stream).await.unwrap());
        assert!(matches!(peer.next().await, Some(ClientMsg::Hello { .. })));
        let build = build.into();
        peer.send(ServerMsg::UpdateRequired { build }).await;
    }

    async fn send(&mut self, message: ServerMsg) {
        let text = serde_json::to_string(&message).unwrap();
        self.0.send(Message::text(text)).await.unwrap();
    }

    async fn event(&mut self, seq: u64) {
        let event = Event::Chat(chat::Event::ChiefBusy(true));
        self.send(ServerMsg::Event { seq, event }).await;
    }

    async fn next(&mut self) -> Option<ClientMsg> {
        loop {
            match self.0.next().await? {
                Ok(Message::Text(text)) => return Some(serde_json::from_str(&text).unwrap()),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
    }

    async fn command(&mut self) -> (u64, Command) {
        match self.next().await {
            Some(ClientMsg::Command { id, command }) => (id, command),
            other => panic!("expected a command, got {other:?}"),
        }
    }

    async fn reply(&mut self, id: u64) {
        self.send(ServerMsg::Reply { id, error: None }).await;
    }
}

fn say(text: &str) -> Command {
    Command::Chat(chat::Command::Send {
        text: text.into(),
        reply_to: None,
        attachments: Vec::new(),
    })
}

fn voice(bytes: usize) -> Command {
    Command::Chat(chat::Command::SendAudio {
        mime: "audio/ogg".into(),
        data_b64: "A".repeat(bytes),
        duration_ms: 1,
        reply_to: None,
    })
}

fn stop_agent() -> Command {
    Command::Agents(agents::Command::Stop {
        agent: "nico".into(),
    })
}

fn open(folder: &Path) -> Outbox {
    Outbox::open(folder).unwrap()
}

#[tokio::test(start_paused = true)]
async fn retrying_does_not_wake_the_window() {
    let side = Side::start(&Network::new(false), Outbox::in_memory());
    sleep(Duration::from_secs(600)).await;
    assert_eq!(side.wakes.load(Ordering::Relaxed), 0);

    let mut network = Network::new(true);
    let side = Side::start(&network, Outbox::in_memory());
    let (peer, _) = Peer::accept(&mut network).await;
    network.turn(false);
    drop(peer);
    sleep(Duration::from_secs(600)).await;
    let changes: Vec<bool> = side
        .updates
        .try_iter()
        .filter_map(|update| match update {
            Update::Online(online) => Some(online),
            _ => None,
        })
        .collect();
    assert_eq!(changes, [true, false]);
}

#[tokio::test(start_paused = true)]
async fn only_chat_messages_outwait_a_missing_link() {
    let side = Side::start(&Network::new(false), Outbox::in_memory());
    side.send(1, say("hola"));
    side.send(2, stop_agent());
    sleep(LINK_PATIENCE - Duration::from_secs(1)).await;
    assert_eq!(side.failures(), []);
    side.send(3, stop_agent());
    sleep(Duration::from_secs(2)).await;
    assert_eq!(side.failures(), [(2, stop_agent())]);
    sleep(LINK_PATIENCE).await;
    assert_eq!(side.failures(), [(3, stop_agent())]);
    sleep(Duration::from_secs(60 * 60)).await;
    assert_eq!(side.failures(), []);
}

#[tokio::test(start_paused = true)]
async fn a_command_cut_off_by_a_dropped_link_gets_thirty_more_seconds() {
    let mut network = Network::new(true);
    let side = Side::start(&network, Outbox::in_memory());
    let (mut peer, _) = Peer::accept(&mut network).await;
    side.send(1, stop_agent());
    assert_eq!(peer.command().await, (1, stop_agent()));
    sleep(Duration::from_secs(20)).await;
    peer.event(2).await;
    sleep(Duration::from_millis(1)).await;
    network.turn(false);
    drop(peer);
    sleep(LINK_PATIENCE - Duration::from_secs(1)).await;
    assert_eq!(side.failures(), []);
    sleep(Duration::from_secs(2)).await;
    assert_eq!(side.failures(), [(1, stop_agent())]);
}

#[tokio::test(start_paused = true)]
async fn an_old_command_is_not_sent_when_the_computer_wakes_up() {
    let night = Duration::from_secs(8 * 60 * 60);
    let mut network = Network::new(false);
    let side = Side::start(&network, Outbox::in_memory());
    side.send(1, stop_agent());
    side.send(2, say("hola"));
    sleep(Duration::from_secs(1)).await;
    network.suspend(night);
    network.turn(true);
    let (mut peer, _) = Peer::accept(&mut network).await;
    assert_eq!(peer.command().await, (2, say("hola")));
    assert_eq!(side.failures(), [(1, stop_agent())]);
    peer.reply(2).await;

    side.send(3, stop_agent());
    assert_eq!(peer.command().await, (3, stop_agent()));
    network.suspend(night);
    drop(peer);
    let (mut peer, _) = Peer::accept(&mut network).await;
    side.send(4, stop_agent());
    assert_eq!(peer.command().await, (4, stop_agent()));
    assert_eq!(side.failures(), [(3, stop_agent())]);
}

#[tokio::test(start_paused = true)]
async fn quitting_keeps_a_waiting_message() {
    let dir = tempfile::tempdir().unwrap();
    let mut network = Network::new(true);
    let side = Side::start(&network, open(dir.path()));
    side.send(1, say("hola"));
    for _ in 1..MAX_ATTEMPTS {
        let (mut peer, _) = Peer::accept(&mut network).await;
        assert_eq!(peer.command().await.0, 1);
    }
    let (mut peer, _) = Peer::accept(&mut network).await;
    assert_eq!(peer.command().await.0, 1);
    let Side { outgoing, task, .. } = side;
    drop(outgoing);
    task.await.unwrap();
    assert_eq!(open(dir.path()).saved.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_token_never_travels_to_an_https_address() {
    let mut network = Network::new(true);
    let _side = Side::start_at("https://mango", &network, Outbox::in_memory());
    sleep(Duration::from_secs(60)).await;
    assert!(network.accepted.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn messages_survive_a_restart_and_go_out_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let outbox = open(dir.path());
    let (client_id, first_id) = (outbox.client_id.clone(), outbox.next_id);
    let side = Side::start(&Network::new(false), outbox);
    side.send(first_id, say("uno"));
    side.send(first_id + 1, voice(10));
    side.send(first_id + 2, stop_agent());
    sleep(Duration::from_secs(1)).await;
    side.task.abort();

    let mut network = Network::new(true);
    let outbox = open(dir.path());
    let next = outbox.next_id;
    assert!(next > first_id + 2);
    let side = Side::start(&network, outbox);
    side.send(next, say("dos"));
    let (mut peer, name) = Peer::accept(&mut network).await;
    assert_eq!(name, client_id);
    for expected in [
        (first_id, say("uno")),
        (first_id + 1, voice(10)),
        (next, say("dos")),
    ] {
        let (id, command) = peer.command().await;
        assert_eq!((id, command), expected);
        peer.reply(id).await;
    }
    sleep(Duration::from_secs(1)).await;
    assert!(open(dir.path()).saved.is_empty());
    assert_eq!(side.failures(), []);
}

#[tokio::test(start_paused = true)]
async fn a_message_that_never_gets_through_lets_the_next_one_pass() {
    let dir = tempfile::tempdir().unwrap();
    let mut network = Network::new(true);
    let side = Side::start(&network, open(dir.path()));
    side.send(1, voice(10));
    side.send(2, say("hola"));
    for _ in 0..MAX_ATTEMPTS {
        let (mut peer, _) = Peer::accept(&mut network).await;
        assert_eq!(peer.command().await.0, 1);
    }
    let (mut peer, _) = Peer::accept(&mut network).await;
    assert_eq!(peer.command().await, (2, say("hola")));
    assert_eq!(side.failures(), [(1, voice(10))]);
    assert_eq!(open(dir.path()).saved.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_message_over_the_limit_comes_back_at_once() {
    let mut network = Network::new(true);
    let side = Side::start(&network, Outbox::in_memory());
    side.send(1, voice(MAX_MESSAGE));
    side.send(2, say("hola"));
    let (mut peer, _) = Peer::accept(&mut network).await;
    assert_eq!(peer.command().await, (2, say("hola")));
    let failures = side.failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].0, 1);
}

#[tokio::test(start_paused = true)]
async fn events_arrive_while_a_long_message_uploads() {
    let mut network = Network::new(true);
    let side = Side::start(&network, Outbox::in_memory());
    let (mut peer, _) = Peer::accept(&mut network).await;
    let note = voice(4 * PIPE);
    side.send(1, note.clone());
    for seq in 2..12 {
        peer.event(seq).await;
        sleep(SILENCE_LIMIT / 3).await;
    }
    let events = side
        .updates
        .try_iter()
        .filter(|update| matches!(update, Update::Event(_)))
        .count();
    assert_eq!(events, 10);
    assert_eq!(peer.command().await, (1, note));
}

#[tokio::test(start_paused = true)]
async fn a_silent_daemon_is_left_after_thirty_seconds() {
    let mut network = Network::new(true);
    let _side = Side::start(&network, Outbox::in_memory());
    let (_silent, _) = Peer::accept(&mut network).await;
    let started = Instant::now();
    Peer::accept(&mut network).await;
    let waited = started.elapsed();
    assert!(
        waited >= SILENCE_LIMIT && waited < SILENCE_LIMIT * 2,
        "{waited:?}"
    );
}

struct Feed {
    dir: TempDir,
    key: SecretKey,
}

impl Feed {
    fn new(build: &str, platform: &str) -> Self {
        let feed = Self {
            dir: tempfile::tempdir().unwrap(),
            key: SecretKey::generate().unwrap(),
        };
        let [tree, app] = [feed.path("tree/bin"), feed.path("app")];
        for folder in [&tree, &app] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(tree.join("mango-harness"), "new").unwrap();
        fs::write(app.join("mango-harness"), "old").unwrap();
        let trees = [(platform.to_string(), feed.path("tree"))];
        bundle::write(&feed.path("feed"), build, 2, &trees, &feed.key).unwrap();
        feed
    }

    fn ready() -> Self {
        Self::new("b2", &mh_update::platform())
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn program(&self) -> PathBuf {
        fs::read_dir(self.path("feed"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| !path.ends_with("bundle.json"))
            .unwrap()
    }

    fn config(&self) -> Config {
        let endpoint = Endpoint {
            url: serve(self.path("feed")),
            token: "token".into(),
        };
        let updater = Updater {
            key: self.key.public(),
            exe: self.path("app/mango-harness"),
            relaunch: |_, _, _| io::ErrorKind::Unsupported.into(),
        };
        Config {
            build: "b1".into(),
            updater: Some(updater),
            ..Config::new(endpoint, ClientKind::Desktop)
        }
    }
}

fn serve(folder: PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let lines = BufReader::new(&stream).lines().map(Result::unwrap);
            let head: Vec<String> = lines.take_while(|line| !line.is_empty()).collect();
            let path = head[0].split(' ').nth(1).unwrap();
            let name = path.strip_prefix("/v1/update/").unwrap();
            let (status, body) = match fs::read(folder.join(name)) {
                Ok(body) => ("200 OK", body),
                Err(_) => ("404 Not Found", Vec::new()),
            };
            let cut = folder.join("cut").exists() && name != "bundle.json";
            let size = body.len() + usize::from(cut);
            let head = format!("HTTP/1.1 {status}\r\ncontent-length: {size}\r\n");
            let head = format!("{head}connection: close\r\n\r\n");
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    url
}

struct Refused {
    network: Network,
    side: Side,
}

impl Refused {
    async fn once(config: Config, updated_to: Option<&str>) -> Self {
        let mut network = Network::new(true);
        network.world.updated_to = updated_to.map(Into::into);
        let side = Side::start_with(config, &network, Outbox::in_memory());
        Peer::refuse(&mut network, "b2").await;
        Self { network, side }
    }

    async fn again(&mut self) -> Vec<Option<UpdateProblem>> {
        Peer::refuse(&mut self.network, "b2").await;
        self.side.reasons()
    }

    async fn let_in(&mut self) -> Vec<Option<UpdateProblem>> {
        let (mut peer, _) = Peer::accept(&mut self.network).await;
        self.side.send(1, say("hola"));
        peer.command().await;
        self.side.reasons()
    }
}

#[tokio::test(start_paused = true)]
async fn a_cause_that_lasts_is_told_at_once_and_leaves_with_a_good_try() {
    let mut without = Feed::ready().config();
    without.updater = None;
    let elsewhere = Feed::new("b2", "plan9-mips");
    let replaced = Feed::ready();
    let mut distrusted = replaced.config();
    distrusted.updater.as_mut().unwrap().key = SecretKey::generate().unwrap().public();
    let locked = Feed::ready();
    let folder = locked.path("app");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).unwrap();

    let readonly = UpdateProblem::ReadOnly(folder.clone());
    for (config, updated_to, problem) in [
        (without, None, UpdateProblem::NoUpdater),
        (
            elsewhere.config(),
            None,
            UpdateProblem::NotForPlatform(mh_update::platform()),
        ),
        (distrusted, None, UpdateProblem::WrongKey),
        (locked.config(), None, readonly),
        (replaced.config(), Some("b2"), UpdateProblem::Unchanged),
    ] {
        let mut refused = Refused::once(config, updated_to).await;
        assert_eq!(refused.again().await, [Some(problem.clone())]);
        assert_eq!(refused.again().await, [], "{problem:?}");
        assert_eq!(refused.let_in().await, [None], "{problem:?}");
    }
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_lost_link_takes_the_reason_away() {
    let mut config = Feed::ready().config();
    config.updater = None;
    let mut refused = Refused::once(config, None).await;
    assert_eq!(refused.again().await, [Some(UpdateProblem::NoUpdater)]);
    refused.network.turn(false);
    sleep(Duration::from_secs(600)).await;
    assert_eq!(refused.side.reasons(), [None]);
}

#[tokio::test(start_paused = true)]
async fn a_cause_that_can_pass_is_told_after_two_failed_tries() {
    let empty = Feed::ready();
    fs::remove_file(empty.path("feed/bundle.json")).unwrap();
    let newer = Feed::new("b3", &mh_update::platform());
    let missing = Feed::ready();
    fs::remove_file(missing.program()).unwrap();
    let damaged = Feed::ready();
    fs::write(damaged.program(), "bad").unwrap();
    let cut = Feed::ready();
    fs::write(cut.path("feed/cut"), "").unwrap();
    let gone = Feed::ready();
    fs::remove_dir_all(gone.path("app")).unwrap();
    let ready = Feed::ready();
    let mut renamed = ready.config();
    renamed.updater.as_mut().unwrap().exe = ready.path("app/mango");

    type Check = fn(&UpdateProblem) -> bool;
    let not_offered: Check = |it| matches!(it, UpdateProblem::NotOffered(_));
    let download: Check = |it| matches!(it, UpdateProblem::Download(_));
    for (name, config, expected) in [
        ("no release", empty.config(), not_offered),
        ("another release", newer.config(), not_offered),
        ("no file", missing.config(), not_offered),
        ("another name", renamed, not_offered),
        ("damaged file", damaged.config(), download),
        ("connection lost", cut.config(), download),
        ("no folder", gone.config(), |it| {
            matches!(it, UpdateProblem::Failed(_))
        }),
        ("no restart", ready.config(), |it| {
            matches!(it, UpdateProblem::NotRestarted(_))
        }),
    ] {
        let mut refused = Refused::once(config.clone(), None).await;
        assert_eq!(refused.again().await, [], "{name}");
        let told = refused.again().await;
        let [Some(problem)] = &told[..] else {
            panic!("{name}: {told:?}");
        };
        assert!(expected(problem), "{name}: {problem:?}");
        assert_eq!(refused.let_in().await, [None], "{name}");

        let mut passing = Refused::once(config, None).await;
        assert_eq!(passing.let_in().await, [], "{name}");
    }
    let program = fs::read_to_string(ready.path("app/mango-harness"));
    assert_eq!(program.unwrap(), "new");
}

#[tokio::test(start_paused = true)]
async fn a_good_try_starts_the_count_again() {
    let empty = Feed::ready();
    fs::remove_file(empty.path("feed/bundle.json")).unwrap();
    let mut refused = Refused::once(empty.config(), None).await;
    refused.let_in().await;
    Peer::refuse(&mut refused.network, "b2").await;
    assert_eq!(refused.let_in().await, []);
}
