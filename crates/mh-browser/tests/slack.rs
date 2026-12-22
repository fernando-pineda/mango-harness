mod support;

use std::io;
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command as Process;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::Request;
use axum::http::header::{CONTENT_TYPE, HOST};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::serve::Listener;
use mh_core::Domain;
use mh_h264::{Button, Input, keysym};
use mh_protocol::browser::{Command, Navigation};
use serde_json::json;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::{ServerConfig, crypto::aws_lc_rs, pki_types::PrivatePkcs8KeyDer};
use tokio_rustls::server::TlsStream;

use support::{Daemon, frame_where, press, reference};

const NAME: &str = "only_the_owner_acts_on_slack";
const HOME: &str = "MH_SLACK_TEST_HOME";
const REFUSAL: &str =
    "only the owner can act on Slack: agents can open and read its pages, nothing else";
const NOT_SHARED: &str =
    "only visible files in a project or in the temporary folder can be uploaded";
const SEND: &str = "https://slack.com/api/chat.postMessage";
const PATIENCE: Duration = Duration::from_secs(30);

const SLACK: &str = r#"<!doctype html><title>Slack</title>
<style>
  * { position: absolute; left: 20px }
  #box { top: 20px; width: 400px; height: 40px }
  #send { top: 80px; width: 400px; height: 40px }
  select { top: 140px } #file { top: 180px } #log { top: 220px } #worker { top: 260px }
</style>
<input id="box" aria-label="Message" autofocus>
<button id="send">Send</button>
<select aria-label="Channel"><option>general</option><option>random</option></select>
<input id="file" type="file" aria-label="File">
<p id="log"></p>
<p id="worker"></p>
<script>
  const say = text => { document.getElementById('log').textContent = text };
  const post = (path, body) => fetch(path, { method: 'POST', body });
  post('/api/conversations.history').then(() => say('history loaded'));
  document.getElementById('send').onclick = async () => {
    await post('/api/chat.postMessage', document.getElementById('box').value);
    say('sent ' + document.getElementById('box').value);
  };
  const worker = navigator.serviceWorker;
  worker.onmessage = said => { document.getElementById('worker').textContent = said.data };
  worker.register('/worker.js');
  worker.ready.then(ready => ready.active.postMessage('start'));
</script>"#;

const WORKER: &str = "
  oninstall = () => skipWaiting();
  onactivate = event => event.waitUntil(clients.claim());
  onmessage = event => event.waitUntil(fetch('/boot', { referrerPolicy: 'no-referrer' })
    .then(() => 'worker loaded', () => 'worker refused')
    .then(said => event.source.postMessage(said)));
";

const OTHER: &str = r#"<!doctype html><title>Other</title>
<style>
  button { position: absolute; left: 20px; top: 20px; width: 400px; height: 100px }
  input { position: absolute; left: 20px; top: 200px }
</style>
<button onclick="this.textContent = 'clicks ' + ++clicks">clicks 0</button>
<input type="file" aria-label="File">
<script>let clicks = 0</script>"#;

type Log = Arc<watch::Sender<Vec<String>>>;

struct Tls(TcpListener, TlsAcceptor);

impl Listener for Tls {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let (tcp, address) = Listener::accept(&mut self.0).await;
            if let Ok(tls) = self.1.accept(tcp).await {
                return (tls, address);
            }
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.0.local_addr()
    }
}

async fn answer(log: Log, request: Request) -> Response {
    let host = request.headers()[HOST].to_str().unwrap().to_owned();
    let (path, query) = (request.uri().path(), request.uri().query());
    log.send_modify(|calls| calls.push(format!("{} {host}{path}", request.method())));
    let to = query.and_then(|query| query.strip_prefix("to="));
    match (host.ends_with("slack.com"), path) {
        (_, "/worker.js") => ([(CONTENT_TYPE, "text/javascript")], WORKER).into_response(),
        (true, "/alert") => Html("<!doctype html><script>alert('hi')</script>").into_response(),
        (true, _) => Html(SLACK).into_response(),
        (false, "/redirect") => Redirect::temporary(to.unwrap()).into_response(),
        (false, "/embed") => Html(format!(
            "{OTHER}<iframe src=\"https://app.slack.com/embedded\"></iframe>"
        ))
        .into_response(),
        (false, _) => Html(OTHER).into_response(),
    }
}

fn ways_to_send<'a>(to: &str, answer: &'a str) -> [(String, &'a str); 8] {
    let post = "{ method: 'POST', mode: 'no-cors', credentials: 'include' }";
    let settle = ".then(() => 'sent', () => 'refused')";
    let worker = format!("fetch('{to}/worker', {post}){settle}.then(postMessage)");
    [
        (
            format!("navigator.sendBeacon('{to}/beacon'); 'left'"),
            "left",
        ),
        (
            format!(
                "document.body.insertAdjacentHTML('beforeend', '<iframe name=into></iframe>' +
                    '<form method=post target=into action={to}/form></form>');
                document.forms[0].submit(); 'left'"
            ),
            "left",
        ),
        (format!("fetch('{to}/fetch', {post}){settle}"), answer),
        (
            format!("fetch('/redirect?to={to}/redirect', {post}){settle}"),
            answer,
        ),
        (
            format!(
                "fetch('{to}/get', {{ mode: 'no-cors', referrerPolicy: 'no-referrer' }}){settle}"
            ),
            answer,
        ),
        (
            format!(
                "new Promise(done => {{ const script = {worker:?};
                    const worker = new Worker(URL.createObjectURL(new Blob([script])));
                    worker.onmessage = said => done(said.data) }})"
            ),
            answer,
        ),
        (
            format!(
                "document.body.append(document.createElement('iframe'));
                frames[frames.length - 1].fetch('{to}/blank', {post}){settle}"
            ),
            answer,
        ),
        (
            format!(
                "fetch('/redirect?to={to}/gone',
                    {{ method: 'POST', mode: 'no-cors', keepalive: true }});
                location.href = '/{answer}'; 'left'"
            ),
            "left",
        ),
    ]
}

async fn serve_every_host(log: Log) -> u16 {
    let own = rcgen::generate_simple_self_signed(["slack.com".into()]).unwrap();
    let key = PrivatePkcs8KeyDer::from(own.signing_key.serialize_der());
    let config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![own.cert.into()], key.into())
        .unwrap();
    let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = tcp.local_addr().unwrap().port();
    let app = Router::new().fallback(move |request| answer(log.clone(), request));
    let listener = Tls(tcp, TlsAcceptor::from(Arc::new(config)));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    port
}

fn run_with_a_mapped_browser() {
    let home = std::env::temp_dir().join(format!("mh-slack-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let ran = Process::new(std::env::current_exe().unwrap())
        .args(["--exact", NAME, "--ignored", "--nocapture"])
        .env(HOME, &home)
        .env("MANGO_HARNESS_BROWSER", home.join("browser"))
        .status()
        .unwrap();
    std::fs::remove_dir_all(home).unwrap();
    assert!(ran.success());
}

fn map_every_host(browser: PathBuf, port: u16) {
    let script = format!(
        r#"#!/bin/sh
for name in google-chrome-stable google-chrome chromium chromium-browser chrome; do
  path=$(command -v "$name") && exec "$path" --ignore-certificate-errors \
    "--host-resolver-rules=MAP * 127.0.0.1:{port}" "$@"
done
"#
    );
    std::fs::write(&browser, script).unwrap();
    std::fs::set_permissions(browser, PermissionsExt::from_mode(0o755)).unwrap();
}

async fn click(daemon: &Daemon) -> Result<String, String> {
    let point = json!({ "x": 100, "y": 40 });
    daemon.tool("nico", "browser_click", point).await
}

async fn open(daemon: &Daemon, url: &str) -> Result<String, String> {
    let url = json!({ "url": url });
    daemon.tool("nico", "browser_navigate", url).await
}

async fn evaluate(daemon: &Daemon, expression: &str) -> Result<String, String> {
    let expression = json!({ "expression": expression });
    daemon.tool("nico", "browser_evaluate", expression).await
}

async fn received(log: &Log, call: &str) {
    let mut calls = log.subscribe();
    let arrives = calls.wait_for(|calls| calls.iter().any(|seen| seen == call));
    let arrived = tokio::time::timeout(PATIENCE, arrives).await;
    assert!(arrived.is_ok(), "{call} never arrived");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Xvfb, Chromium and voxl; see docs/browser.md"]
async fn only_the_owner_acts_on_slack() {
    let Some(home) = std::env::var_os(HOME).map(PathBuf::from) else {
        return run_with_a_mapped_browser();
    };
    let log = Log::default();
    let program = home.join("browser");
    map_every_host(program.clone(), serve_every_host(log.clone()).await);
    let daemon = Daemon::start(home.join("data"), "https://other.test".into()).await;
    let writes = || {
        let loads = |call: &String| call.starts_with("GET ") && !call.contains("/api/");
        let to_slack = |call: &String| call.contains("slack.com/");
        let calls = log.send_replace(Vec::new()).into_iter();
        calls
            .filter(|call| to_slack(call) && !loads(call))
            .collect::<Vec<_>>()
    };
    let agent = || "nico".to_owned();
    let take = || daemon.command(Command::TakeControl { agent: agent() });
    let release = || daemon.command(Command::ReleaseControl { agent: agent() });

    let opened = open(&daemon, "https://app.slack.com/").await.unwrap();
    assert_eq!(opened, "Page: Slack (https://app.slack.com/)");
    daemon.sees("nico", "history loaded").await;
    daemon.sees("nico", "worker loaded").await;
    assert_eq!(writes(), ["POST app.slack.com/api/conversations.history"]);
    let profile = home.join("data/browser/profile");
    assert!(!profile.join("DevToolsActivePort").exists());
    let read = daemon.tool("nico", "browser_snapshot", json!({})).await;
    let outline = read.unwrap();
    let node = |name| reference(&outline, name);
    for (tool, arguments) in [
        ("browser_click", json!({ "ref": node("\"Send\"") })),
        ("browser_click", json!({ "x": 100, "y": 100 })),
        (
            "browser_type",
            json!({ "ref": node("\"Message\""), "text": "hi" }),
        ),
        ("browser_type", json!({ "text": "hi", "submit": true })),
        ("browser_type", json!({ "text": "hi", "append": true })),
        ("browser_press", json!({ "key": "Enter" })),
        (
            "browser_select",
            json!({ "ref": node("\"Channel\""), "values": ["random"] }),
        ),
        (
            "browser_upload",
            json!({ "ref": node("\"File\""), "files": [program] }),
        ),
        (
            "browser_evaluate",
            json!({ "expression": "post('/api/chat.postMessage')" }),
        ),
    ] {
        let refused = daemon.tool("nico", tool, arguments).await;
        assert_eq!(refused.unwrap_err(), REFUSAL, "{tool}");
    }

    let blank = json!({ "action": "new" });
    daemon.tool("nico", "browser_tabs", blank).await.unwrap();
    let script = format!("fetch('{SEND}', {{ method: 'POST' }}); function self() {{}}");
    assert_eq!(evaluate(&daemon, &script).await.unwrap_err(), REFUSAL);
    assert_eq!(click(&daemon).await.unwrap_err(), REFUSAL);

    let alert = open(&daemon, "https://app.slack.com/alert").await;
    assert_eq!(alert.unwrap_err(), "a page dialog is open: alert \"hi\"");
    let accept = json!({ "accept": true });
    let refused = daemon.tool("nico", "browser_dialog", accept).await;
    assert_eq!(refused.unwrap_err(), REFUSAL);
    daemon
        .tool("nico", "browser_close", json!({}))
        .await
        .unwrap();

    let redirect = "https://other.test/redirect?to=https://app.slack.com/";
    open(&daemon, redirect).await.unwrap();
    assert_eq!(click(&daemon).await.unwrap_err(), REFUSAL);

    open(&daemon, "https://other.test/").await.unwrap();
    click(&daemon).await.unwrap();
    daemon.sees("nico", "clicks 1").await;
    let second = json!({ "action": "new", "url": "https://app.slack.com/" });
    daemon.tool("nico", "browser_tabs", second).await.unwrap();
    assert_eq!(click(&daemon).await.unwrap_err(), REFUSAL);
    daemon.sees("nico", "history loaded").await;
    writes();

    open(&daemon, "https://other.test/embed").await.unwrap();
    click(&daemon).await.unwrap();
    daemon.sees("nico", "clicks 1").await;
    let outline = daemon.tool("nico", "browser_snapshot", json!({})).await;
    let input = reference(&outline.unwrap(), "\"File\"");
    let upload = |file: PathBuf| {
        let files = json!({ "ref": input, "files": [file] });
        daemon.tool("nico", "browser_upload", files)
    };
    upload(program.clone()).await.unwrap();
    let hidden = home.join(".config/token");
    std::fs::create_dir(home.join(".config")).unwrap();
    std::fs::write(&hidden, "secret").unwrap();
    let secrets = [
        profile.join("Default/Preferences"),
        home.clone(),
        hidden,
        "/etc/hostname".into(),
    ];
    for secret in secrets {
        assert_eq!(upload(secret).await.unwrap_err(), NOT_SHARED);
    }
    let background = evaluate(&daemon, "'BackgroundFetchManager' in window").await;
    assert_eq!(background.unwrap(), "false");

    for (to, answer) in [(SEND, "refused"), ("https://third.test/inbox", "sent")] {
        open(&daemon, "https://other.test/").await.unwrap();
        for (script, said) in ways_to_send(to, answer) {
            let outcome = evaluate(&daemon, &script).await;
            assert_eq!(outcome.unwrap(), format!("{said:?}"), "{script}");
        }
        received(&log, &format!("GET other.test/{answer}")).await;
    }
    for way in [
        "beacon", "form", "fetch", "redirect", "worker", "blank", "gone",
    ] {
        received(&log, &format!("POST third.test/inbox/{way}")).await;
    }
    received(&log, "GET third.test/inbox/get").await;
    let sent = open(&daemon, &format!("{SEND}?text=hi")).await;
    assert_eq!(sent.unwrap_err(), "net::ERR_BLOCKED_BY_CLIENT");
    assert_eq!(writes(), [""; 0]);

    open(&daemon, "https://other.test/embed").await.unwrap();
    let insist = format!(
        "document.body.insertAdjacentHTML('beforeend', '<p id=tries></p><iframe name=into></iframe>' +
            '<form method=post target=into action={SEND}></form>');
        let tries = 0;
        const refused = () => {{
            document.getElementById('tries').textContent = 'refused ' + ++tries;
            if (tries % 10 === 0) document.forms[0].submit();
        }};
        setInterval(() => fetch('{SEND}', {{ method: 'POST', mode: 'no-cors' }}).catch(refused), 20);
        'started'"
    );
    evaluate(&daemon, &insist).await.unwrap();
    take().await;
    daemon.sees("nico", "refused 50").await;
    assert_eq!(writes(), [""; 0]);
    daemon
        .command(Command::Navigate {
            agent: agent(),
            action: Navigation::Reload,
        })
        .await;
    received(&log, "POST app.slack.com/api/conversations.history").await;
    release().await;
    daemon.sees("nico", "clicks 0").await;
    assert_eq!(click(&daemon).await.unwrap_err(), REFUSAL);

    open(&daemon, "https://app.slack.com/").await.unwrap();
    daemon.sees("nico", "history loaded").await;
    writes();
    take().await;
    let (stream, mut frames) = daemon.watch("nico");
    frame_where(&mut frames, |_| true).await;
    let button = Button::Left;
    let point = |y| {
        stream.send(Input::Move { x: 100, y });
        for down in [true, false] {
            stream.send(Input::Button { button, down });
        }
    };
    point(40);
    for key in "hola".chars().map(keysym::from_char) {
        press(&stream, key, true);
        press(&stream, key, false);
    }
    point(100);
    daemon.sees("nico", "sent hola").await;
    assert_eq!(writes(), ["POST app.slack.com/api/chat.postMessage"]);
    daemon.service.stop().await;
}
