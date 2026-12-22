use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use mh_client::{Client, Endpoint};
use mh_daemon::{Config, Daemon};
use mh_protocol::envelope::ClientKind;
use mh_protocol::journeys::{Command, Journey};
use serde_json::{Value, json};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";
const BUILD: &str = "test-build";
const PATIENCE: Duration = Duration::from_secs(20);
const JOURNEY: &str = "/v1/journeys/kinal";

async fn boot(dir: &Path) -> Daemon {
    let config = Config {
        bind: vec![(Ipv4Addr::LOCALHOST, 0).into()],
        public_url: None,
        data_dir: dir.join("data"),
        token: TOKEN.into(),
        build: BUILD.into(),
        connectors: mh_connectors::Options {
            listen: (Ipv4Addr::LOCALHOST, 0).into(),
            binary: dir.join("no-gateway"),
            login_timeout: PATIENCE,
        },
        update: None,
        runtime: mh_runtime::Options {
            env: Some(Vec::new()),
            gateway_wait: Duration::ZERO,
            ..mh_runtime::Options::default()
        },
    };
    Daemon::start(config).await.unwrap()
}

struct Device {
    client: Client,
    woken: mpsc::Receiver<()>,
}

impl Device {
    fn connect(addr: SocketAddr, kind: ClientKind) -> Self {
        let endpoint = Endpoint {
            url: format!("http://{addr}"),
            token: TOKEN.into(),
        };
        let mut config = mh_client::Config::new(endpoint, kind);
        config.build = BUILD.into();
        let (wake, woken) = mpsc::channel();
        let waker = Arc::new(move || {
            let _ = wake.send(());
        });
        Self {
            client: Client::connect(config, waker),
            woken,
        }
    }

    fn wait<T>(&mut self, what: &str, ready: impl Fn(&mut Client) -> Option<T>) -> T {
        loop {
            self.client.poll();
            if let Some(found) = ready(&mut self.client) {
                return found;
            }
            let woken = self.woken.recv_timeout(PATIENCE);
            woken.unwrap_or_else(|_| panic!("timed out waiting for {what}"));
        }
    }

    fn sees(&mut self, what: &str, ready: impl Fn(&Journey) -> bool) -> Journey {
        self.wait(what, |client| {
            let journeys = &client.state().journeys.journeys;
            journeys.first().filter(|j| ready(j)).cloned()
        })
    }

    fn sees_none(&mut self) {
        self.wait("no journeys", |client| {
            let none = client.state().journeys.journeys.is_empty();
            (client.online() && none).then_some(())
        });
    }

    fn send(&mut self, command: Command) {
        self.client.send(mh_protocol::Command::Journeys(command));
    }

    fn refusal(&mut self, command: Command) -> String {
        self.send(command);
        self.wait("the refusal", |client| {
            client.take_failures().pop().map(|failure| failure.error)
        })
    }
}

fn png(pixels: &str) -> Vec<u8> {
    let chunk = |kind: &[u8], data: &[u8]| {
        let signed = [kind, data].concat();
        let length = (data.len() as u32).to_be_bytes();
        let checksum = crc32fast::hash(&signed).to_be_bytes();
        [&length[..], &signed, &checksum].concat()
    };
    let header = [0, 0, 0, 2, 0, 0, 0, 2, 8, 6, 0, 0, 0];
    [
        b"\x89PNG\r\n\x1a\n".to_vec(),
        chunk(b"IHDR", &header),
        chunk(b"IDAT", pixels.as_bytes()),
        chunk(b"IEND", b""),
    ]
    .concat()
}

fn manifest() -> Vec<u8> {
    json!({
        "title": "Kinal",
        "platform": "desktop-web",
        "nodes": [{ "id": "chat", "title": "Chat", "screen": "chat" }],
        "screens": { "chat": { "dark": "/me/chat-dark.png", "light": "/me/chat-light.png" } },
    })
    .to_string()
    .into_bytes()
}

fn call(addr: SocketAddr, method: &str, path: &str, token: &str, body: Vec<u8>) -> (u16, Vec<u8>) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(PATIENCE))
        .build()
        .into();
    let request = ureq::http::Request::builder()
        .method(method)
        .uri(format!("http://{addr}{path}"))
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "multipart/form-data; boundary=edge")
        .body(body)
        .unwrap();
    let mut response = agent.run(request).unwrap();
    let body = response.body_mut().read_to_vec().unwrap();
    (response.status().as_u16(), body)
}

fn publish(addr: SocketAddr, path: &str, parts: &[(&str, Vec<u8>)]) -> (u16, String) {
    let mut body = Vec::new();
    for (name, bytes) in parts {
        let head = format!("--edge\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n");
        body.extend([head.as_bytes(), bytes, b"\r\n"].concat());
    }
    body.extend(b"--edge--\r\n");
    let (status, answer) = call(addr, "PUT", path, TOKEN, body);
    (status, String::from_utf8(answer).unwrap())
}

fn version(pixels: &str) -> [(&'static str, Vec<u8>); 3] {
    [
        ("journey", manifest()),
        ("/me/chat-dark.png", png(pixels)),
        ("/me/chat-light.png", png("light")),
    ]
}

fn get(addr: SocketAddr, path: &str) -> (u16, Vec<u8>) {
    call(addr, "GET", path, TOKEN, Vec::new())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_journey_lives_the_same_on_every_device() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let addr = daemon.addr();
    let mut desktop = Device::connect(addr, ClientKind::Desktop);
    let mut phone = Device::connect(addr, ClientKind::Mobile);
    desktop.sees_none();

    let (status, answer) = publish(addr, JOURNEY, &version("one"));
    assert_eq!(status, 201, "{answer}");
    let first = desktop.sees("the journey", |_| true);
    assert_eq!(
        serde_json::to_value(&first).unwrap(),
        answer.parse::<Value>().unwrap()
    );
    let dark = first.screens[0].dark.clone().unwrap();
    assert_eq!(get(addr, &dark), (200, png("one")));
    assert_eq!(call(addr, "GET", &dark, "guess", Vec::new()).0, 401);

    desktop.send(Command::AddComment {
        journey: "kinal".into(),
        screen: "chat".into(),
        pin_x: 0.25,
        pin_y: 0.75,
        body: "Sobra un paso".into(),
    });
    let comment = phone
        .sees("the comment", |j| !j.comments.is_empty())
        .comments[0]
        .clone();
    assert!(comment.author.is_empty() && !comment.by_agent);
    let reply = |body: &str| Command::Reply {
        journey: "kinal".into(),
        comment: comment.id.clone(),
        body: body.into(),
    };
    phone.send(reply("De acuerdo"));
    let replied = desktop.sees("the reply", |j| {
        j.comments.iter().any(|c| !c.replies.is_empty())
    });
    assert_eq!(phone.refusal(reply(" ")), "the text is empty");

    let (status, reason) = publish(addr, JOURNEY, &version("two")[..2]);
    assert_eq!(
        (status, reason.as_str()),
        (400, "the capture /me/chat-light.png was not sent")
    );
    assert_eq!(get(addr, &dark), (200, png("one")));

    assert_eq!(publish(addr, JOURNEY, &version("two")).0, 200);
    let second = desktop.sees("the new version", |j| j.screens != first.screens);
    assert_eq!(second.comments, replied.comments);
    assert_eq!(get(addr, &dark), (200, png("one")));
    drop((desktop, phone));
    daemon.stop().await.unwrap();

    let daemon = boot(dir.path()).await;
    let addr = daemon.addr();
    let mut phone = Device::connect(addr, ClientKind::Mobile);
    assert_eq!(phone.sees("the stored journey", |_| true), second);
    assert_eq!(get(addr, &dark).0, 404);
    let dark = second.screens[0].dark.clone().unwrap();
    assert_eq!(get(addr, &dark), (200, png("two")));
    phone.send(Command::Remove {
        journey: "kinal".into(),
    });
    phone.sees_none();
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_upload_says_what_is_wrong_and_stores_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let addr = daemon.addr();
    let large = vec![0; (12 << 20) + 1];
    let extra = [version("one").to_vec(), vec![("/me/otra.png", png("x"))]].concat();
    let twice = [
        version("one").to_vec(),
        vec![("/me/chat-dark.png", png("x"))],
    ]
    .concat();
    let [json, dark, light] = version("one");
    for (path, parts, status, reason) in [
        (
            "/v1/journeys/Kinal",
            version("one").to_vec(),
            400,
            "lowercase",
        ),
        (
            "/v1/journeys/..%2Fkinal",
            version("one").to_vec(),
            400,
            "lowercase",
        ),
        (
            JOURNEY,
            vec![dark.clone(), light.clone()],
            400,
            "the `journey` part",
        ),
        (
            JOURNEY,
            vec![("journey", b"{".to_vec())],
            400,
            "JSON is not valid",
        ),
        (
            JOURNEY,
            vec![("/me/chat-dark.png", b"<svg/>".to_vec()), json, light],
            400,
            "is not a whole PNG image",
        ),
        (
            JOURNEY,
            vec![("/me/chat-dark.png", large)],
            413,
            "is over 12 MB",
        ),
        (
            JOURNEY,
            extra,
            400,
            "does not name the capture /me/otra.png",
        ),
        (
            JOURNEY,
            twice,
            400,
            "the part /me/chat-dark.png is repeated",
        ),
    ] {
        let (got, answer) = publish(addr, path, &parts);
        assert_eq!(got, status, "{answer}");
        assert!(answer.contains(reason), "{answer}");
    }
    assert!(daemon.hub().snapshot().journeys.journeys.is_empty());
    let left = std::fs::read_dir(dir.path().join("data/journeys")).unwrap();
    assert_eq!(left.count(), 0);
    daemon.stop().await.unwrap();
}
