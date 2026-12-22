#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use futures_util::{SinkExt, StreamExt};
use mh_browser::Service;
use mh_core::{Ctx, Domain, Hub};
use mh_h264::{Frame, Input, Stream};
use mh_protocol::browser::{Command, Session};
use mh_store::Store;
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

const PATIENCE: Duration = Duration::from_secs(30);

pub struct Daemon {
    pub hub: Arc<Store>,
    pub service: Service,
    pub address: String,
    pub site: String,
    pub http: reqwest::Client,
    pub data_dir: PathBuf,
}

pub async fn serve(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

impl Daemon {
    pub async fn start(data_dir: PathBuf, site: String) -> Self {
        let hub = Arc::new(Store::in_memory().unwrap());
        let service = Service::new(Ctx {
            data_dir: data_dir.clone(),
            hub: hub.clone(),
        });
        service.start().await.unwrap();
        let address = serve(service.routes()).await;
        Self {
            hub,
            service,
            address,
            site,
            http: reqwest::Client::new(),
            data_dir,
        }
    }

    pub async fn rpc(&self, agent: &str, method: &str, params: Value) -> Value {
        let path = self.hub.snapshot().browser.mcp_path(agent).unwrap();
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let answer = self
            .http
            .post(format!("http://{}{path}", self.address))
            .header("content-type", "application/json")
            .body(request.to_string())
            .send()
            .await
            .unwrap();
        let mut answer: Value = serde_json::from_slice(&answer.bytes().await.unwrap()).unwrap();
        assert_eq!(answer.get("error"), None, "{method}");
        answer["result"].take()
    }

    pub async fn tool(&self, agent: &str, name: &str, arguments: Value) -> Result<String, String> {
        let params = json!({ "name": name, "arguments": arguments });
        let result = self.rpc(agent, "tools/call", params).await;
        let said = result["content"][0]["text"].as_str().unwrap_or_default();
        if result["isError"] == true {
            Err(said.into())
        } else {
            Ok(said.into())
        }
    }

    pub async fn sees(&self, agent: &str, text: &str) {
        let waited = self
            .tool(
                agent,
                "browser_wait",
                json!({ "text": text, "timeout_ms": 10_000 }),
            )
            .await
            .unwrap();
        if !waited.ends_with("is on the page.") {
            let shown = self.tool(agent, "browser_snapshot", json!({})).await;
            panic!("{waited}\n{}", shown.unwrap_or_else(|error| error));
        }
    }

    pub async fn get(&self, agent: &str, path: &str) -> reqwest::Response {
        let url = format!("http://{}/v1/browser/{agent}/{path}", self.address);
        self.http.get(url).send().await.unwrap()
    }

    pub async fn changes_once_still(&self, agent: &str, idle_ms: u32) -> u64 {
        let answer = self.get(agent, &format!("wait?idle={idle_ms}")).await;
        let answer: Value = serde_json::from_slice(&answer.bytes().await.unwrap()).unwrap();
        answer["seq"].as_u64().unwrap()
    }

    pub fn session(&self, agent: &str) -> Option<Session> {
        self.hub.snapshot().browser.session(agent).cloned()
    }

    pub async fn command(&self, command: Command) {
        self.service.handle(command).await.unwrap();
    }

    pub async fn view(&self, agent: &str) -> Viewer {
        let path = self.session(agent).unwrap().stream_path;
        let url = format!("ws://{}{path}", self.address);
        let mut viewer = Viewer(connect_async(url).await.unwrap().0);
        viewer.send("v,1").await;
        viewer
    }

    pub async fn input_from_a_viewer(&self, agent: &str, down: &str, up: &str) {
        let mut viewer = self.view(agent).await;
        for command in ["m,100,100", down, up] {
            viewer.send(command).await;
        }
        for _ in 0..2 {
            viewer.picture(true).await;
            viewer.send("kf").await;
        }
    }

    pub fn watch(&self, agent: &str) -> (Stream, mpsc::UnboundedReceiver<Frame>) {
        let path = self.session(agent).unwrap().stream_path;
        let url = format!("ws://{}{path}", self.address);
        let (shown, frames) = mpsc::unbounded_channel();
        let stream = Stream::open(url, move |frame| {
            let _ = shown.send(frame);
        });
        (stream.unwrap(), frames)
    }
}

pub struct Viewer(WebSocketStream<MaybeTlsStream<TcpStream>>);

impl Viewer {
    pub async fn send(&mut self, command: &str) {
        self.0.send(Message::text(command)).await.unwrap();
    }

    pub async fn picture(&mut self, whole: bool) {
        let search = async {
            loop {
                let Message::Binary(video) = self.0.next().await.unwrap().unwrap() else {
                    continue;
                };
                if video[0] != 1 {
                    continue;
                }
                let frame = u32::from_be_bytes(video[2..6].try_into().unwrap());
                self.send(&format!("a,{frame}")).await;
                if (video[1] & 1 == 1) == whole {
                    return;
                }
            }
        };
        tokio::time::timeout(PATIENCE, search)
            .await
            .expect("no such picture");
    }
}

pub fn reference(outline: &str, name: &str) -> i64 {
    let line = outline
        .lines()
        .find(|line| line.contains(name))
        .unwrap_or_else(|| panic!("{name} is not in\n{outline}"));
    let (_, id) = line.rsplit_once('[').unwrap();
    id.trim_end_matches(']').parse().unwrap()
}

pub async fn frame_where(
    frames: &mut mpsc::UnboundedReceiver<Frame>,
    matches: impl Fn(&Frame) -> bool,
) -> Frame {
    let search = async {
        loop {
            let frame = frames.recv().await.expect("the stream ended");
            if matches(&frame) {
                return frame;
            }
        }
    };
    tokio::time::timeout(PATIENCE, search)
        .await
        .expect("no such frame")
}

pub fn press(stream: &Stream, keysym: u32, down: bool) {
    stream.send(Input::Key { keysym, down });
}
