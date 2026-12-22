use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use reqwest::{Method, RequestBuilder};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::AUTHORIZATION;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async_with_config};

use crate::error::Result;
use crate::layout::Slot;
use crate::process::{self, Output, Process};

pub const LONGEST_RECORDING: Duration = Duration::from_secs(600);
const PORT_ATTEMPTS: usize = 3;

pub type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub struct Voxl {
    process: Mutex<Option<Process>>,
    port: u16,
    password: String,
    http: reqwest::Client,
}

impl Voxl {
    pub async fn start(
        program: &Path,
        display: &str,
        run_dir: &Path,
        slot: Slot,
        http: reqwest::Client,
    ) -> Result<Self> {
        let password = password()?;
        let mut attempt = 1;
        loop {
            let port = free_port()?;
            let mut command = process::voxl(program);
            command
                .args(["--addr=127.0.0.1", &format!("--port={port}")])
                .arg(format!("--region={}", slot.region()))
                .args([
                    "--enable-clipboard=in",
                    "--audio-enabled=false",
                    "--file-transfers=none",
                ])
                .arg(format!(
                    "--max-record-seconds={}",
                    LONGEST_RECORDING.as_secs()
                ))
                .env("DISPLAY", display)
                .env("VOXL_PASSWORD", &password)
                .env("XDG_RUNTIME_DIR", run_dir)
                .env("RUST_LOG", "info");
            let listening = |line: &str| line.contains("listening on").then_some(());
            match Process::start("voxl", &mut command, Output::Stderr, listening).await {
                Ok((process, ())) => {
                    return Ok(Self {
                        process: Mutex::new(Some(process)),
                        port,
                        password,
                        http,
                    });
                }
                Err(error) if attempt == PORT_ATTEMPTS => return Err(error),
                Err(_) => attempt += 1,
            }
        }
    }

    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http
            .request(method, format!("http://127.0.0.1:{}{path}", self.port))
            .bearer_auth(&self.password)
    }

    pub async fn connect(&self) -> Result<Socket> {
        let mut request = format!("ws://127.0.0.1:{}/ws", self.port).into_client_request()?;
        let bearer = HeaderValue::from_str(&format!("Bearer {}", self.password))
            .expect("the password is hexadecimal");
        request.headers_mut().insert(AUTHORIZATION, bearer);
        let (socket, _) = connect_async_with_config(request, None, true).await?;
        Ok(socket)
    }

    pub async fn ended(&self) {
        let ended = self.process.lock().unwrap().as_ref().map(Process::ended);
        if let Some(ended) = ended {
            ended.await;
        }
    }

    pub fn stop(&self) -> impl Future<Output = ()> + use<> {
        let process = self.process.lock().unwrap().take();
        async move {
            if let Some(process) = process {
                process.finish().await;
            }
        }
    }
}

fn free_port() -> Result<u16> {
    Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
        .local_addr()?
        .port())
}

fn password() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(std::io::Error::from)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
