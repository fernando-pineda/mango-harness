#![allow(dead_code)]

pub mod vendor;

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use mh_connectors::{Options, Service};
use mh_core::{Ctx, Domain, DomainError, Hub};
use mh_protocol::Event;
use mh_protocol::connectors::{self, Command, Credentials, GatewayStatus, Server, State};
use mh_store::Store;
use reqwest::{Client, Response, StatusCode, header};
use serde_json::{Value, json};
use tokio::time::timeout;
use url::Url;

const PATIENCE: Duration = Duration::from_secs(30);

pub struct Harness {
    pub service: Service,
    pub hub: Arc<Store>,
    pub dir: Arc<tempfile::TempDir>,
}

pub fn token(value: &str) -> Credentials {
    Credentials {
        token: Some(value.into()),
        ..Credentials::default()
    }
}

pub fn own_client() -> Credentials {
    Credentials {
        client_id: Some("owned".into()),
        client_secret: Some("client-marker".into()),
        ..Credentials::default()
    }
}

pub fn options() -> Options {
    Options {
        listen: "127.0.0.1:0".parse().unwrap(),
        binary: mcpjungle().to_owned(),
        login_timeout: Duration::from_secs(600),
    }
}

impl Harness {
    pub async fn start() -> Self {
        let dir = Arc::new(tempfile::tempdir().unwrap());
        Self::start_in(dir, options()).await
    }

    pub async fn start_in(dir: Arc<tempfile::TempDir>, options: Options) -> Self {
        let (harness, started) = Self::open(dir, options).await;
        started.unwrap();
        harness
    }

    pub async fn open(
        dir: Arc<tempfile::TempDir>,
        options: Options,
    ) -> (Self, Result<(), DomainError>) {
        let hub = Arc::new(Store::in_memory().unwrap());
        let ctx = Ctx {
            data_dir: dir.path().to_owned(),
            hub: hub.clone(),
        };
        let service = Service::new(ctx, options);
        let started = service.start().await;
        (Self { dir, hub, service }, started)
    }

    pub async fn restart(self) -> Self {
        self.service.stop().await;
        Self::start_in(self.dir, options()).await
    }

    pub async fn restart_on_the_same_port(self) -> Self {
        let address = self.ready().await.gateway_url;
        let listen = Url::parse(&address).unwrap().socket_addrs(|| None).unwrap()[0];
        self.service.stop().await;
        let options = Options {
            listen,
            ..options()
        };
        Self::start_in(self.dir, options).await
    }

    pub async fn stop_releases_the_store(self) -> bool {
        self.service.stop().await;
        drop(self.service);
        Arc::strong_count(&self.hub) == 1
    }

    pub async fn send(&self, command: Command) -> Result<(), DomainError> {
        self.service.handle(command).await
    }

    pub async fn add_messenger(&self) {
        let variables = self.messenger_variables();
        self.add("Messenger", &self.messenger(), variables)
            .await
            .unwrap();
    }

    pub fn messenger_variables(&self) -> Credentials {
        let calls = self.calls_path().to_str().unwrap().into();
        Credentials {
            variables: [("CALLS".to_owned(), calls)].into(),
            ..Credentials::default()
        }
    }

    pub fn messenger(&self) -> String {
        std::fs::copy(fixture(), self.messenger_path()).unwrap();
        format!("python3 {}", self.messenger_path().display())
    }

    pub async fn add(
        &self,
        name: &str,
        target: &str,
        credentials: Credentials,
    ) -> Result<(), DomainError> {
        self.send(Command::AddServer {
            name: Some(name.into()),
            target: target.into(),
            credentials,
        })
        .await
    }

    pub async fn connect(&self, server: &str, credentials: Credentials) -> Result<(), DomainError> {
        self.send(Command::Connect {
            server: server.into(),
            credentials,
        })
        .await
    }

    pub async fn disconnect(&self, server: &str) -> Result<(), DomainError> {
        self.send(Command::Disconnect {
            server: server.into(),
        })
        .await
    }

    pub async fn finish_login(&self, server: &str, code: &str) -> Result<(), DomainError> {
        let page = self.server(server).authorization_url.unwrap();
        self.send(Command::CompleteAuthorization {
            callback_url: callback(&page, code).into(),
        })
        .await
    }

    pub fn list_tools(&self, tools: &[&str]) {
        std::fs::write(self.dir.path().join("tools.txt"), tools.join("\n")).unwrap();
    }

    pub async fn set_tool(&self, tool: &str, enabled: bool) -> Result<(), DomainError> {
        self.send(Command::SetToolEnabled {
            server: "messenger".into(),
            tool: tool.into(),
            enabled,
        })
        .await
    }

    pub async fn set_exposed(&self, exposed: bool) {
        self.send(Command::SetExposed {
            server: "messenger".into(),
            exposed,
        })
        .await
        .unwrap();
    }

    pub fn state(&self) -> State {
        self.hub.snapshot().connectors
    }

    pub fn server(&self, id: &str) -> Server {
        let servers = self.state().servers;
        servers.into_iter().find(|s| s.id == id).unwrap()
    }

    pub async fn until(&self, reached: impl Fn(&State) -> bool) -> State {
        let mut events = self.hub.subscribe();
        let settled = async {
            loop {
                let state = self.state();
                if reached(&state) {
                    return state;
                }
                events.recv().await.unwrap();
            }
        };
        timeout(PATIENCE, settled).await.unwrap()
    }

    pub async fn rows_sent_by(
        &self,
        command: impl Future<Output = Result<(), DomainError>>,
    ) -> Vec<Server> {
        let mut events = self.hub.subscribe();
        command.await.unwrap();
        let sent = std::iter::from_fn(|| events.try_recv().ok());
        sent.filter_map(|event| match &event.1 {
            Event::Connectors(connectors::Event::ServerUpserted(row)) => Some(row.clone()),
            _ => None,
        })
        .collect()
    }

    pub async fn gateway_becomes(&self, wanted: GatewayStatus, trigger: impl FnOnce()) {
        let mut events = self.hub.subscribe();
        trigger();
        let reached = async {
            loop {
                let event = &events.recv().await.unwrap().1;
                if matches!(event, Event::Connectors(connectors::Event::Gateway { status, .. }) if *status == wanted)
                {
                    return;
                }
            }
        };
        timeout(PATIENCE, reached).await.unwrap();
    }

    pub async fn ready(&self) -> State {
        self.until(|s| s.status == GatewayStatus::Ready && !s.gateway_url.ends_with(":0/mcp"))
            .await
    }

    pub async fn agent(&self) -> Agent {
        Agent::connect(&self.ready().await.gateway_url).await
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join("connectors").join(name)
    }

    pub fn write(&self, name: &str, content: &str) {
        let path = self.file(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    pub fn calls(&self) -> Vec<String> {
        let calls = std::fs::read_to_string(self.calls_path()).unwrap_or_default();
        calls.lines().map(str::to_owned).collect()
    }

    pub fn messenger_path(&self) -> PathBuf {
        self.dir.path().join("messenger_mcp.py")
    }

    fn calls_path(&self) -> PathBuf {
        self.dir.path().join("calls")
    }
}

pub struct Agent {
    http: Client,
    url: String,
    session: String,
}

impl Agent {
    pub async fn connect(url: &str) -> Self {
        let http = Client::new();
        let response = http
            .post(url)
            .header(header::ACCEPT, "application/json, text/event-stream")
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 0,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "clientInfo": { "name": "test", "version": "1" }
                }
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let session = response.headers()["mcp-session-id"].to_str().unwrap();
        Self {
            session: session.to_owned(),
            url: url.to_owned(),
            http,
        }
    }

    pub async fn tools(&self) -> Vec<String> {
        self.list("tools").await
    }

    pub async fn sees(&self, tool: &str) -> bool {
        let response = self.post("tools/list", json!({})).await;
        response
            .text()
            .await
            .unwrap()
            .contains(&format!("{tool}\""))
    }

    pub async fn prompts(&self) -> Vec<String> {
        self.list("prompts").await
    }

    async fn list(&self, kind: &str) -> Vec<String> {
        let reply = self.request(&format!("{kind}/list"), json!({})).await;
        let items = reply["result"][kind].as_array().unwrap();
        let mut names: Vec<_> = items
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect();
        names.sort();
        names
    }

    pub async fn call(&self, tool: &str) -> Result<String, String> {
        let params = json!({ "name": tool, "arguments": {} });
        let reply = self.request("tools/call", params).await;
        match reply["result"]["content"][0]["text"].as_str() {
            Some(text) => Ok(text.to_owned()),
            None => Err(reply["error"]["message"].as_str().unwrap().to_owned()),
        }
    }

    pub async fn notifications(&self) -> Response {
        self.http
            .get(&self.url)
            .header(header::ACCEPT, "text/event-stream")
            .header("mcp-session-id", &self.session)
            .send()
            .await
            .unwrap()
    }

    async fn post(&self, method: &str, params: Value) -> Response {
        self.http
            .post(&self.url)
            .header(header::ACCEPT, "application/json, text/event-stream")
            .header("mcp-session-id", &self.session)
            .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
            .send()
            .await
            .unwrap()
    }

    async fn request(&self, method: &str, params: Value) -> Value {
        let response = self.post(method, params).await;
        let body = response.text().await.unwrap();
        body.lines()
            .map(|line| line.strip_prefix("data: ").unwrap_or(line))
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .find(|message| message["id"] == 1)
            .unwrap_or_else(|| panic!("no reply to {method}: {body}"))
    }
}

pub fn callback(authorization_url: &str, code: &str) -> Url {
    let authorize = Url::parse(authorization_url).unwrap();
    let value = |key| authorize.query_pairs().find(|(k, _)| k == key).unwrap().1;
    let mut callback = Url::parse(&value("redirect_uri")).unwrap();
    callback
        .query_pairs_mut()
        .append_pair("code", code)
        .append_pair("state", &value("state"));
    callback
}

pub async fn next_event(stream: &mut Response, wanted: &str) {
    let mut seen = String::new();
    let found = async {
        while !seen.contains(wanted) {
            let chunk = stream.chunk().await.unwrap().expect("stream stays open");
            seen.push_str(&String::from_utf8_lossy(&chunk));
        }
    };
    timeout(PATIENCE, found).await.unwrap();
}

pub fn mcpjungle() -> &'static Path {
    static BINARY: OnceLock<PathBuf> = OnceLock::new();
    BINARY.get_or_init(|| {
        let deps = std::env::current_exe().unwrap();
        let dir = deps.parent().unwrap().parent().unwrap();
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scripts/fetch-mcpjungle.sh"
        );
        let status = Process::new(script).arg(dir).status().unwrap();
        assert!(status.success(), "scripts/fetch-mcpjungle.sh failed");
        dir.join("mcpjungle")
    })
}

fn fixture() -> &'static str {
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/messenger_mcp.py"
    )
}
