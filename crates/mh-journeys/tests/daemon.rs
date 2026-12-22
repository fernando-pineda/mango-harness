use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use mh_client::{Client, Endpoint};
use mh_daemon::{Config, Daemon};
use mh_i18n::Lang;
use mh_protocol::envelope::ClientKind;
use mh_protocol::journeys::{Command, Journey, JourneyStatus};
use serde_json::{Value, json};

const BUILD: &str = "test-build";
const PATIENCE: Duration = Duration::from_secs(20);
const JOURNEY: &str = "/v1/journeys/kinal";

async fn boot(dir: &Path) -> (Daemon, Endpoint) {
    let token = format!("only-for-{}", dir.file_name().unwrap().display());
    let config = Config {
        bind: vec![(Ipv4Addr::LOCALHOST, 0).into()],
        public_url: None,
        data_dir: dir.join("data"),
        token: token.clone(),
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
        push: None,
    };
    let daemon = Daemon::start(config).await.unwrap();
    let url = format!("http://{}", daemon.addr());
    (daemon, Endpoint { url, token })
}

struct Device {
    client: Client,
    woken: mpsc::Receiver<()>,
}

impl Device {
    fn connect(site: &Endpoint, kind: ClientKind) -> Self {
        let mut config = mh_client::Config::new(site.clone(), kind);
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
            let failure = client.take_failures().pop()?;
            Some(failure.problem.text(Lang::En))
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

fn call(site: &Endpoint, method: &str, path: &str, token: &str, body: Vec<u8>) -> (u16, Vec<u8>) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(PATIENCE))
        .build()
        .into();
    let request = ureq::http::Request::builder()
        .method(method)
        .uri(format!("{}{path}", site.url))
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "multipart/form-data; boundary=edge")
        .body(body)
        .unwrap();
    let mut response = agent.run(request).unwrap();
    let body = response.body_mut().read_to_vec().unwrap();
    (response.status().as_u16(), body)
}

fn publish(site: &Endpoint, path: &str, parts: &[(&str, Vec<u8>)]) -> (u16, String) {
    publish_as(&site.token, site, path, parts)
}

fn publish_as(
    token: &str,
    site: &Endpoint,
    path: &str,
    parts: &[(&str, Vec<u8>)],
) -> (u16, String) {
    let mut body = Vec::new();
    for (name, bytes) in parts {
        let head = format!("--edge\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n");
        body.extend([head.as_bytes(), bytes, b"\r\n"].concat());
    }
    body.extend(b"--edge--\r\n");
    let (status, answer) = call(site, "PUT", path, token, body);
    (status, String::from_utf8(answer).unwrap())
}

fn version(pixels: &str) -> [(&'static str, Vec<u8>); 3] {
    [
        ("journey", manifest()),
        ("/me/chat-dark.png", png(pixels)),
        ("/me/chat-light.png", png("light")),
    ]
}

fn approved(pixels: &str) -> [(&'static str, Vec<u8>); 3] {
    let mut parts = version(pixels);
    let mut manifest: Value = serde_json::from_slice(&parts[0].1).unwrap();
    manifest["status"] = "approved".into();
    parts[0].1 = manifest.to_string().into_bytes();
    parts
}

fn get(site: &Endpoint, path: &str) -> (u16, Vec<u8>) {
    call(site, "GET", path, &site.token, Vec::new())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_journey_lives_the_same_on_every_device() {
    let dir = tempfile::tempdir().unwrap();
    let (daemon, site) = boot(dir.path()).await;
    let mut desktop = Device::connect(&site, ClientKind::Desktop);
    let mut phone = Device::connect(&site, ClientKind::Mobile);
    desktop.sees_none();

    let (status, answer) = publish(&site, JOURNEY, &version("one"));
    assert_eq!(status, 201, "{answer}");
    let first = desktop.sees("the journey", |_| true);
    assert_eq!(
        serde_json::to_value(&first).unwrap(),
        answer.parse::<Value>().unwrap()
    );
    let dark = first.screens[0].dark.clone().unwrap();
    assert_eq!(get(&site, &dark), (200, png("one")));
    assert_eq!(call(&site, "GET", &dark, "guess", Vec::new()).0, 401);

    desktop.send(Command::AddComment {
        journey: "kinal".into(),
        screen: "chat".into(),
        screens: Vec::new(),
        pin_x: 0.25,
        pin_y: 0.75,
        bulk: false,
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

    let (status, reason) = publish(&site, JOURNEY, &version("two")[..2]);
    assert_eq!(
        (status, reason.as_str()),
        (400, "the capture /me/chat-light.png was not sent")
    );
    assert_eq!(get(&site, &dark), (200, png("one")));

    assert_eq!(publish(&site, JOURNEY, &version("two")).0, 200);
    let second = desktop.sees("the new version", |j| j.screens != first.screens);
    assert_eq!(second.comments, replied.comments);
    assert_eq!(get(&site, &dark), (200, png("one")));
    drop((desktop, phone));
    daemon.stop().await.unwrap();

    let (daemon, site) = boot(dir.path()).await;
    let mut phone = Device::connect(&site, ClientKind::Mobile);
    assert_eq!(phone.sees("the stored journey", |_| true), second);
    assert_eq!(get(&site, &dark).0, 404);
    let dark = second.screens[0].dark.clone().unwrap();
    assert_eq!(get(&site, &dark), (200, png("two")));
    phone.send(Command::Remove {
        journey: "kinal".into(),
    });
    phone.sees_none();
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_upload_says_what_is_wrong_and_stores_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (daemon, site) = boot(dir.path()).await;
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
        let (got, answer) = publish(&site, path, &parts);
        assert_eq!(got, status, "{answer}");
        assert!(answer.contains(reason), "{answer}");
    }
    assert!(daemon.hub().snapshot().journeys.journeys.is_empty());
    let left = std::fs::read_dir(dir.path().join("data/journeys")).unwrap();
    assert_eq!(left.count(), 0);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_only_replaces_what_it_published() {
    let dir = tempfile::tempdir().unwrap();
    let (daemon, site) = boot(dir.path()).await;
    let hub = daemon.hub();
    let [tito, nico, chief] =
        ["tito", "nico", "chief"].map(|id| hub.issue_agent_token(id).unwrap());
    let stored = || hub.snapshot().journeys.journeys;

    assert_eq!(publish_as(&tito, &site, JOURNEY, &version("one")).0, 201);
    let first = stored();
    assert_eq!(first[0].published_by.as_deref(), Some("tito"));
    let (status, reason) = publish_as(&nico, &site, JOURNEY, &version("two"));
    assert_eq!(status, 403);
    assert_eq!(
        reason,
        "only the owner, the Chief or the agent that first published this journey may replace it"
    );
    assert_eq!(stored(), first);
    let dark = first[0].screens[0].dark.as_ref().unwrap();
    assert_eq!(get(&site, dark), (200, png("one")));
    let captures = std::fs::read_dir(dir.path().join("data/journeys/kinal"));
    assert_eq!(captures.unwrap().count(), 2);

    for (token, pixels) in [(&site.token, "two"), (&chief, "three"), (&tito, "four")] {
        let (status, answer) = publish_as(token, &site, JOURNEY, &version(pixels));
        assert_eq!(status, 200, "{answer}");
        assert_eq!(stored()[0].published_by.as_deref(), Some("tito"));
    }

    let owned = "/v1/journeys/owned";
    assert_eq!(publish(&site, owned, &version("one")).0, 201);
    assert_eq!(publish_as(&tito, &site, owned, &version("two")).0, 403);
    drop(hub);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_owner_approves_and_a_new_version_needs_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let (daemon, site) = boot(dir.path()).await;
    let hub = daemon.hub();
    let [tito, chief] = ["tito", "chief"].map(|id| hub.issue_agent_token(id).unwrap());
    for token in [&tito, &chief] {
        let (status, reason) = publish_as(token, &site, JOURNEY, &approved("one"));
        assert_eq!(status, 403);
        assert_eq!(
            reason,
            "only the owner approves a journey, publish it without that status"
        );
        assert!(hub.snapshot().journeys.journeys.is_empty());
    }
    assert_eq!(publish(&site, JOURNEY, &approved("one")).0, 201);
    let status = || hub.snapshot().journeys.journeys.remove(0).status;
    assert_eq!(status(), JourneyStatus::Approved);
    assert_eq!(publish_as(&chief, &site, JOURNEY, &version("two")).0, 200);
    assert_eq!(status(), JourneyStatus::Published);
    drop(hub);
    daemon.stop().await.unwrap();
}
