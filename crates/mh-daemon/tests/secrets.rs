mod common;

use std::fs;
use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::path::Path;
use std::process::{Child, Command as Process, Stdio};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use common::*;
use mh_protocol::connectors::{self, Credentials};
use mh_protocol::{Command, ServerMsg};

const MARKER: &str = "marker-secret";
const PATIENCE: Duration = Duration::from_secs(20);

struct Running {
    process: Child,
    addr: SocketAddr,
    log: Option<JoinHandle<String>>,
}

impl Running {
    fn start(home: &Path) -> Self {
        let config = home.join("daemon.toml");
        let data = home.join("data");
        let settings = format!("bind = [\"127.0.0.1:0\"]\ndata_dir = {data:?}");
        fs::write(&config, settings).unwrap();
        let mut process = Process::new(env!("CARGO_BIN_EXE_mango-harnessd"))
            .arg("--config")
            .arg(&config)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", home)
            .env("MANGO_HARNESS_GATEWAY_ADDR", "127.0.0.1:0")
            .env("MANGO_HARNESS_MCPJUNGLE", home.join("no-gateway"))
            .env("RUST_LOG", "trace")
            .env("NO_COLOR", "1")
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = BufReader::new(process.stderr.take().unwrap()).lines();
        let (sender, listening) = mpsc::channel();
        let log = thread::spawn(move || {
            let mut log = String::new();
            for line in lines {
                let line = line.unwrap();
                if let Some((_, rest)) = line.split_once("listening addr=") {
                    let addr = rest.split_whitespace().next().unwrap();
                    let _ = sender.send(addr.parse().unwrap());
                }
                log += &line;
                log.push('\n');
            }
            log
        });
        let mut running = Self {
            process,
            addr: SocketAddr::from(([127, 0, 0, 1], 0)),
            log: Some(log),
        };
        running.addr = listening.recv_timeout(PATIENCE).unwrap();
        running
    }

    fn stop(mut self) -> String {
        let pid = self.process.id().to_string();
        assert!(Process::new("kill").arg(pid).status().unwrap().success());
        self.process.wait().unwrap();
        self.log.take().unwrap().join().unwrap()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn files_with(folder: &Path, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files_with(&path, text));
        } else if path.is_file() {
            let content = fs::read(&path).unwrap();
            if content.windows(text.len()).any(|w| w == text.as_bytes()) {
                found.push(path.display().to_string());
            }
        }
    }
    found
}

fn credentials() -> Credentials {
    let secret = |name: &str| format!("{MARKER}-{name}").as_str().into();
    Credentials {
        client_id: Some("app".into()),
        client_secret: Some(secret("client")),
        token: Some(secret("token")),
        headers: [("X-Api-Key".to_owned(), secret("header"))].into(),
        variables: [("DATABASE_URI".to_owned(), secret("variable"))].into(),
        scopes: Some(vec!["read".into()]),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn credentials_stay_in_their_store() {
    let home = tempfile::tempdir().unwrap();
    let daemon = Running::start(home.path());
    let token = fs::read_to_string(home.path().join(".config/mango-harness/token")).unwrap();
    let mut phone = Wire::phone("phone", token.trim(), daemon.addr).await;
    let commands = [
        add_project("visible-project"),
        Command::Connectors(connectors::Command::AddServer {
            name: Some("Vendor".into()),
            target: "http://127.0.0.1:1/mcp".into(),
            credentials: credentials(),
        }),
        Command::Connectors(connectors::Command::Connect {
            server: "github".into(),
            credentials: credentials(),
        }),
    ];
    let mut received = String::new();
    for (id, command) in (1..).zip(commands) {
        phone.command(id, command).await;
        loop {
            let message = phone.next().await.expect("the daemon hung up");
            received += &serde_json::to_string(&message).unwrap();
            if matches!(message, ServerMsg::Reply { id: replied, .. } if replied == id) {
                break;
            }
        }
    }
    phone.close().await;
    let store = home.path().join("data/connectors/credentials/github.json");
    let store = [store.display().to_string()];
    assert_eq!(files_with(home.path(), MARKER), store);
    let log = daemon.stop();

    assert!(!files_with(home.path(), "visible-project").is_empty());
    assert_eq!(files_with(home.path(), MARKER), store);
    assert!(!received.contains(MARKER), "{received}");
    let leaked: Vec<&str> = log.lines().filter(|line| line.contains(MARKER)).collect();
    assert!(leaked.is_empty(), "{leaked:#?}");
}
