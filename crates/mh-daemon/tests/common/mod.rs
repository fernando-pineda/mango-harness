#![allow(dead_code)]

use std::net::{Ipv4Addr, SocketAddr};
use std::ops::Deref;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use mh_client::{Client, Endpoint};
use mh_daemon::{Config, Daemon, TailscaleMode};
use mh_protocol::connectors::GatewayStatus;
use mh_protocol::envelope::ClientKind;
use mh_protocol::{
    ClientMsg, Command, Event, PROTOCOL_VERSION, ServerMsg, WorkspaceState, chat, settings,
};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

pub const BUILD: &str = "test-build";
const PATIENCE: Duration = Duration::from_secs(20);

pub fn token(dir: &Path) -> String {
    format!("only-for-{}", dir.file_name().unwrap().display())
}

pub fn config(dir: &Path) -> Config {
    Config {
        bind: vec![(Ipv4Addr::LOCALHOST, 0).into()],
        public_url: Some("http://100.64.0.7:4870".into()),
        tailscale: TailscaleMode::Disabled,
        data_dir: dir.join("data"),
        token: token(dir),
        build: BUILD.into(),
        connectors: mh_connectors::Options {
            listen: (Ipv4Addr::LOCALHOST, 0).into(),
            binary: "mcpjungle".into(),
            login_timeout: PATIENCE,
        },
        update: None,
        runtime: mh_runtime::Options {
            env: Some(Vec::new()),
            gateway_wait: Duration::ZERO,
            ..mh_runtime::Options::default()
        },
        push: None,
    }
}

pub struct TestDaemon {
    daemon: Daemon,
    pub token: String,
}

impl TestDaemon {
    pub async fn start(config: Config) -> Self {
        let token = config.token.clone();
        let daemon = Daemon::start(config).await.unwrap();
        let started = tokio::time::timeout(PATIENCE, daemon.started()).await;
        started.expect("every domain starts");
        Self { daemon, token }
    }

    pub fn endpoint(&self) -> Endpoint {
        endpoint(self.daemon.addr(), &self.token)
    }

    pub async fn stop(self) -> anyhow::Result<()> {
        self.daemon.stop().await
    }

    #[allow(dead_code)]
    pub async fn detach(self) -> anyhow::Result<()> {
        self.daemon.detach().await
    }
}

impl Deref for TestDaemon {
    type Target = Daemon;

    fn deref(&self) -> &Daemon {
        &self.daemon
    }
}

pub async fn boot(dir: &Path) -> TestDaemon {
    let daemon = TestDaemon::start(config(dir)).await;
    let hub = daemon.hub();
    let mut events = hub.subscribe();
    while hub.snapshot().connectors.status != GatewayStatus::Ready {
        let event = tokio::time::timeout(PATIENCE, events.recv()).await;
        event.expect("the gateway endpoint opens").unwrap();
    }
    daemon
}

pub fn assert_same_after_restart(stored: WorkspaceState, seen: &WorkspaceState) {
    let connectors = seen.connectors.clone();
    assert_eq!(
        &WorkspaceState {
            connectors,
            ..stored
        },
        seen
    );
}

pub struct Door {
    pub addr: SocketAddr,
    target: watch::Sender<SocketAddr>,
}

impl Door {
    pub async fn to(target: SocketAddr) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (sender, target) = watch::channel(target);
        tokio::spawn(async move {
            while let Ok((mut outside, _)) = listener.accept().await {
                let target = *target.borrow();
                tokio::spawn(async move {
                    if let Ok(mut inside) = TcpStream::connect(target).await {
                        let _ = tokio::io::copy_bidirectional(&mut outside, &mut inside).await;
                    }
                });
            }
        });
        Self {
            addr,
            target: sender,
        }
    }

    pub fn lead_to(&self, target: SocketAddr) {
        self.target.send_replace(target);
    }
}

pub fn endpoint(addr: SocketAddr, token: &str) -> Endpoint {
    Endpoint {
        url: format!("http://{addr}"),
        token: token.into(),
    }
}

pub fn project(id: &str) -> settings::Project {
    settings::Project {
        id: id.into(),
        name: id.to_uppercase(),
        path: "~/".into(),
        instructions: String::new(),
    }
}

pub fn speak(daemon: &Daemon, language: &str) {
    let hub = daemon.hub();
    let mut general = hub.snapshot().settings.general;
    general.language = language.into();
    let changed = settings::Command::SetGeneral(general).event();
    hub.emit(Event::Settings(changed));
}

pub fn say(text: &str) -> Command {
    Command::Chat(chat::Command::Send {
        text: text.into(),
        reply_to: None,
        attachments: Vec::new(),
    })
}

pub fn add_project(id: &str) -> Command {
    Command::Settings(settings::Command::UpsertProject(project(id)))
}

pub fn project_ids(state: &WorkspaceState) -> Vec<&str> {
    let projects = &state.settings.projects;
    projects.iter().map(|p| p.id.as_str()).collect()
}

pub async fn until(what: &str, done: impl Fn() -> bool) {
    let waiting = async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    };
    tokio::time::timeout(PATIENCE, waiting)
        .await
        .unwrap_or_else(|_| panic!("timed out waiting until {what}"));
}

pub struct Device {
    pub client: Client,
    confirmed: Vec<Event>,
    woken: mpsc::Receiver<()>,
}

impl Device {
    pub fn connect(endpoint: Endpoint, kind: ClientKind) -> Self {
        let mut config = mh_client::Config::new(endpoint, kind);
        config.build = BUILD.into();
        Self::with_config(config)
    }

    pub fn with_config(config: mh_client::Config) -> Self {
        let (wake, woken) = mpsc::channel();
        let waker = Arc::new(move || {
            let _ = wake.send(());
        });
        Self {
            client: Client::connect(config, waker),
            confirmed: Vec::new(),
            woken,
        }
    }

    pub fn wait_until(&mut self, what: &str, done: impl Fn(&Client) -> bool) {
        self.confirmed.extend(self.client.poll());
        while !done(&self.client) {
            self.wait(what);
        }
    }

    pub fn send_and_confirm(&mut self, command: settings::Command) {
        let event = Event::Settings(command.event());
        self.client.send(Command::Settings(command));
        self.wait_until_confirmed(&event);
    }

    pub fn wait_until_confirmed(&mut self, event: &Event) {
        while !self.confirmed.contains(event) {
            self.wait("the daemon confirms");
        }
    }

    fn wait(&mut self, what: &str) {
        self.woken
            .recv_timeout(PATIENCE)
            .unwrap_or_else(|_| panic!("timed out waiting until {what}"));
        self.confirmed.extend(self.client.poll());
    }
}

pub struct Wire(WebSocketStream<MaybeTlsStream<TcpStream>>);

impl Wire {
    pub async fn open(endpoint: Endpoint) -> Self {
        let (socket, _) = connect_async(endpoint.ws("/v1/ws")).await.unwrap();
        Self(socket)
    }

    pub async fn hello(endpoint: Endpoint, last_seq: Option<u64>) -> Self {
        static CLIENTS: AtomicU32 = AtomicU32::new(0);
        let n = CLIENTS.fetch_add(1, Ordering::Relaxed);
        Self::hello_as(&format!("wire-{n}"), endpoint, last_seq).await
    }

    pub async fn hello_as(client_id: &str, endpoint: Endpoint, last_seq: Option<u64>) -> Self {
        let mut wire = Self::open(endpoint).await;
        wire.greet(ClientKind::Cli, client_id, last_seq).await;
        wire
    }

    pub async fn phone(client_id: &str, token: &str, addr: SocketAddr) -> Self {
        Self::with_token(ClientKind::Mobile, client_id, token, addr).await
    }

    pub async fn agent(client_id: &str, token: &str, addr: SocketAddr) -> Self {
        Self::with_token(ClientKind::Cli, client_id, token, addr).await
    }

    async fn with_token(kind: ClientKind, client_id: &str, token: &str, addr: SocketAddr) -> Self {
        let url = format!("ws://{addr}/v1/ws?token={token}");
        let mut wire = Self(connect_async(url).await.unwrap().0);
        wire.greet(kind, client_id, None).await;
        wire
    }

    async fn greet(&mut self, client: ClientKind, client_id: &str, last_seq: Option<u64>) {
        self.send(&ClientMsg::Hello {
            protocol: PROTOCOL_VERSION,
            build: BUILD.into(),
            client,
            client_id: client_id.into(),
            last_seq,
        })
        .await;
        assert!(matches!(self.next().await, Some(ServerMsg::Welcome { .. })));
    }

    pub async fn commands_at_once(&mut self, commands: &[Command]) {
        for (id, command) in (1..).zip(commands.iter().cloned()) {
            let text = serde_json::to_string(&ClientMsg::Command { id, command }).unwrap();
            self.0.feed(Message::text(text)).await.unwrap();
        }
        self.0.flush().await.unwrap();
    }

    pub async fn send(&mut self, message: &ClientMsg) {
        let text = serde_json::to_string(message).unwrap();
        self.0.send(Message::text(text)).await.unwrap();
    }

    pub async fn command(&mut self, id: u64, command: Command) {
        self.send(&ClientMsg::Command { id, command }).await;
    }

    pub async fn next(&mut self) -> Option<ServerMsg> {
        loop {
            let message = tokio::time::timeout(PATIENCE, self.0.next()).await;
            match message.expect("the daemon went quiet") {
                Some(Ok(Message::Text(text))) => return Some(serde_json::from_str(&text).unwrap()),
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                Some(Ok(Message::Close(_))) => while self.0.next().await.is_some() {},
                None => return None,
                other => panic!("unexpected frame {other:?}"),
            }
        }
    }

    pub async fn reply(&mut self, state: &mut WorkspaceState) -> Option<u64> {
        loop {
            match self.next().await? {
                ServerMsg::Event { event, .. } => state.apply(&event),
                ServerMsg::Reply { id, error: None } => return Some(id),
                other => panic!("unexpected {other:?}"),
            }
        }
    }

    pub async fn until_idle(&mut self, state: &mut WorkspaceState) {
        while state.chat.chief_busy {
            match self.next().await {
                Some(ServerMsg::Event { event, .. }) => state.apply(&event),
                other => panic!("unexpected {other:?}"),
            }
        }
    }

    pub async fn close(mut self) {
        self.0.close(None).await.unwrap();
        while self.0.next().await.is_some() {}
    }

    pub async fn until_cut(&mut self) {
        let cut = async { while let Some(Ok(_)) = self.0.next().await {} };
        tokio::time::timeout(PATIENCE, cut)
            .await
            .expect("the socket stays open");
    }

    pub async fn send_text(&mut self, text: &str) {
        self.0.send(Message::text(text)).await.unwrap();
    }

    pub async fn send_slowly(&mut self, message: &ClientMsg, parts: usize, pause: Duration) {
        let text = serde_json::to_string(message).unwrap();
        let length = u16::try_from(text.len()).unwrap().to_be_bytes();
        let mut frame = vec![0x81, 0x80 | 126, length[0], length[1], 0, 0, 0, 0];
        frame.extend(text.into_bytes());
        for part in frame.chunks(frame.len().div_ceil(parts)) {
            self.0.get_mut().write_all(part).await.unwrap();
            tokio::time::sleep(pause).await;
        }
    }

    pub async fn until_dropped(&mut self) {
        while let Some(Ok(message)) = self.0.next().await {
            assert!(!matches!(message, Message::Close(_)), "closed politely");
        }
    }

    pub async fn snapshot(&mut self) -> (u64, WorkspaceState) {
        match self.next().await {
            Some(ServerMsg::Snapshot { seq, state }) => (seq, *state),
            other => panic!("expected a snapshot, got {other:?}"),
        }
    }
}

pub async fn upgrade_status(url: &str, bearer: Option<&str>) -> u16 {
    use tungstenite::client::ClientRequestBuilder;
    let mut request = ClientRequestBuilder::new(url.parse().unwrap());
    if let Some(token) = bearer {
        request = request.with_header("Authorization", format!("Bearer {token}"));
    }
    match connect_async(request).await {
        Ok((_, response)) => response.status().as_u16(),
        Err(tungstenite::Error::Http(response)) => response.status().as_u16(),
        Err(error) => panic!("{error}"),
    }
}

pub async fn http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    bearer: Option<&str>,
    body: &str,
) -> (u16, String) {
    use tokio::io::AsyncReadExt;
    let auth = bearer.map_or(String::new(), |t| format!("Authorization: Bearer {t}\r\n"));
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: mango\r\n{auth}Connection: close\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    let status = response.split(' ').nth(1).unwrap().parse().unwrap();
    let (_, body) = response.split_once("\r\n\r\n").unwrap();
    (status, body.into())
}
