use std::net::Ipv4Addr;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use mh_client::{Client, Config, Endpoint, Pairing, Problem};
use mh_protocol::envelope::ClientKind;
use mh_protocol::{
    ClientMsg, Command, Event, PROTOCOL_VERSION, ServerMsg, WorkspaceState, chat, providers,
    settings,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{WebSocketStream, accept_async};

const PATIENCE: Duration = Duration::from_secs(20);

struct FakeDaemon(TcpListener);

struct Peer {
    socket: WebSocketStream<TcpStream>,
    client_id: String,
    last_seq: Option<u64>,
}

impl FakeDaemon {
    async fn new() -> Self {
        Self(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap())
    }

    fn device(&self) -> Device {
        let endpoint = Endpoint {
            url: format!("http://{}", self.0.local_addr().unwrap()),
            token: "token".into(),
        };
        let (wake, woken) = mpsc::channel();
        let waker = Arc::new(move || {
            let _ = wake.send(());
        });
        Device {
            client: Client::connect(Config::new(endpoint, ClientKind::Desktop), waker),
            woken,
        }
    }

    async fn accept(&self) -> Peer {
        let (stream, _) = self.0.accept().await.unwrap();
        let mut socket = accept_async(stream).await.unwrap();
        let Some(ClientMsg::Hello {
            build,
            client_id,
            last_seq,
            ..
        }) = read(&mut socket).await
        else {
            panic!("expected hello");
        };
        let mut peer = Peer {
            socket,
            client_id,
            last_seq,
        };
        let protocol = PROTOCOL_VERSION;
        peer.send(ServerMsg::Welcome { protocol, build }).await;
        peer
    }
}

impl Peer {
    async fn send(&mut self, message: ServerMsg) {
        let text = serde_json::to_string(&message).unwrap();
        self.socket.send(Message::text(text)).await.unwrap();
    }

    async fn command(&mut self) -> (u64, Command) {
        match read(&mut self.socket).await {
            Some(ClientMsg::Command { id, command }) => (id, command),
            other => panic!("expected a command, got {other:?}"),
        }
    }
}

async fn read(socket: &mut WebSocketStream<TcpStream>) -> Option<ClientMsg> {
    let message = tokio::time::timeout(PATIENCE, socket.next())
        .await
        .unwrap()?;
    Some(serde_json::from_str(message.unwrap().to_text().unwrap()).unwrap())
}

struct Device {
    client: Client,
    woken: mpsc::Receiver<()>,
}

impl Device {
    fn wait_until(&mut self, what: &str, done: impl Fn(&Client) -> bool) {
        self.client.poll();
        while !done(&self.client) {
            self.woken
                .recv_timeout(PATIENCE)
                .unwrap_or_else(|_| panic!("timed out waiting until {what}"));
            self.client.poll();
        }
    }
}

fn theme(theme: settings::Theme) -> settings::General {
    settings::General {
        theme,
        ..settings::General::default()
    }
}

fn set_theme(to: settings::Theme) -> Command {
    Command::Settings(settings::Command::SetGeneral(theme(to)))
}

fn snapshot(seq: u64) -> ServerMsg {
    let state = Box::new(WorkspaceState::default());
    ServerMsg::Snapshot { seq, state }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_reply_is_asked_for_again_with_the_same_id() {
    let daemon = FakeDaemon::new().await;
    let mut device = daemon.device();
    let command = set_theme(settings::Theme::Light);
    device.client.send(command.clone());

    let mut first = daemon.accept().await;
    first.send(snapshot(10)).await;
    let (id, received) = first.command().await;
    assert_eq!(received, command);
    let client_id = first.client_id.clone();
    drop(first);

    let mut second = daemon.accept().await;
    assert_eq!(second.client_id, client_id);
    assert_eq!(second.last_seq, Some(10));
    assert_eq!(second.command().await, (id, command));
    second.send(ServerMsg::Reply { id, error: None }).await;
    device.wait_until("the command settles", |c| {
        c.online() && c.state().settings.general.theme == settings::Theme::Dark
    });
    assert!(device.client.take_failures().is_empty());
}

#[test]
fn a_message_is_on_disk_when_send_returns() {
    let dir = tempfile::tempdir().unwrap();
    let endpoint = Endpoint {
        url: "http://127.0.0.1:1".into(),
        token: "token".into(),
    };
    let connect = || {
        let mut config = Config::new(endpoint.clone(), ClientKind::Desktop);
        config.outbox = Some(dir.path().join("outbox"));
        Client::connect(config, Arc::new(|| {}))
    };
    let message = Command::Chat(chat::Command::Send {
        text: "hola".into(),
        reply_to: None,
        attachments: Vec::new(),
    });
    let mut client = connect();
    let revision = client.revision();
    client.send(Command::Providers(providers::Command::RefreshUsage));
    assert_eq!(client.revision(), revision);
    client.send(message.clone());
    assert!(client.revision() > revision);
    let restarted = connect();
    assert_eq!(restarted.queued().collect::<Vec<_>>(), [&message]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_is_online_once_it_has_the_workspace() {
    let daemon = FakeDaemon::new().await;
    let mut device = daemon.device();
    let mut peer = daemon.accept().await;
    let mut state = WorkspaceState::default();
    state.chat.chief_busy = true;
    let state = Box::new(state);
    peer.send(ServerMsg::Snapshot { seq: 10, state }).await;
    device.wait_until("something arrives", |c| c.online() || c.revision() > 0);
    assert!(device.client.state().chat.chief_busy);
    device.wait_until("the client is online", |c| c.online());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_shows_at_once_and_a_rejection_restores_the_daemon_value() {
    let daemon = FakeDaemon::new().await;
    let mut device = daemon.device();
    let mut peer = daemon.accept().await;
    peer.send(snapshot(10)).await;
    device.wait_until("the client is online", |c| c.online());

    device.client.send(set_theme(settings::Theme::Light));
    assert_eq!(
        device.client.state().settings.general.theme,
        settings::Theme::Light
    );
    let (id, command) = peer.command().await;

    let elsewhere = Event::Chat(mh_protocol::chat::Event::ChiefBusy(true));
    let event = elsewhere.clone();
    peer.send(ServerMsg::Event { seq: 11, event }).await;
    device.wait_until("another device's change arrives", |c| {
        c.state().chat.chief_busy
    });
    assert_eq!(
        device.client.state().settings.general.theme,
        settings::Theme::Light
    );

    let error = Some("invalid: no".to_string());
    peer.send(ServerMsg::Reply { id, error }).await;
    device.wait_until("the theme goes back", |c| {
        c.state().settings.general.theme == settings::Theme::Dark
    });
    let mut expected = WorkspaceState::default();
    expected.apply(&elsewhere);
    assert_eq!(device.client.state(), &expected);
    let failures = device.client.take_failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].command, command);
    assert_eq!(failures[0].problem, Problem::Refused("invalid: no".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fetcher_sends_the_token_and_honors_the_limit() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let endpoint = Endpoint {
        url: format!("http://{}", listener.local_addr().unwrap()),
        token: "token".into(),
    };
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = String::new();
            let mut reader = BufReader::new(&mut stream);
            while !request.ends_with("\r\n\r\n") {
                reader.read_line(&mut request).await.unwrap();
            }
            let known = request.starts_with("GET /v1/journeys/a.png HTTP/1.1\r\n")
                && request.contains("Bearer token\r\n");
            let status = if known { "200 OK" } else { "404 Not Found" };
            let response = format!("HTTP/1.1 {status}\r\nContent-Length: 5\r\n\r\nmango");
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    let client = Client::connect(Config::new(endpoint, ClientKind::Desktop), Arc::new(|| {}));
    let fetch = |path: &str, max_bytes| {
        let fetch = client.fetcher(path);
        tokio::task::spawn_blocking(move || fetch(max_bytes))
    };
    let whole = fetch("/v1/journeys/a.png", 5).await.unwrap();
    assert_eq!(whole.unwrap(), b"mango");
    assert!(fetch("/v1/journeys/a.png", 4).await.unwrap().is_err());
    assert!(fetch("/v1/journeys/b.png", 5).await.unwrap().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn activity_and_pairing_survive_a_reconnect() {
    let daemon = FakeDaemon::new().await;
    let mut device = daemon.device();
    device.client.set_active(true);
    device.client.request_pairing();
    assert_eq!(device.client.pairing(), &Pairing::Requested);

    let mut first = daemon.accept().await;
    let active = ClientMsg::SetActive { active: true };
    assert_eq!(read(&mut first.socket).await, Some(active.clone()));
    let request = read(&mut first.socket).await;
    let Some(ClientMsg::RequestPairing { id }) = request else {
        panic!("expected a pairing request, got {request:?}");
    };
    drop(first);

    let mut second = daemon.accept().await;
    assert_eq!(read(&mut second.socket).await, Some(active));
    assert_eq!(read(&mut second.socket).await, request);
    let ready = Pairing::Ready {
        link: "mangoharness://connect".into(),
        expires_at: 7,
    };
    second
        .send(ServerMsg::PairingLink {
            id,
            link: "mangoharness://connect".into(),
            expires_at: 7,
        })
        .await;
    device.wait_until("the link arrives", |c| c.pairing() == &ready);
}
