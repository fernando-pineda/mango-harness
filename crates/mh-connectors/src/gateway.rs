use std::fs::{self, File};
use std::io;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use mh_i18n::Text;
use reqwest::Client;
use rustix::process::{Pid, Signal, kill_process};
use tokio::process::{Child, Command};
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};
use url::Url;

use crate::failed;
use crate::jungle::Jungle;
use crate::store::{create_private_dir, write_private};
use crate::texts;

const START_TIMEOUT: Duration = Duration::from_secs(20);
const START_POLL: Duration = Duration::from_millis(25);
const OTHER_PORTS: u32 = 5;
const PORT_TAKEN: &str = "address already in use";
const OWN_ANSWER: &str = r#""/health""#;
const HEALTH_INTERVAL: Duration = Duration::from_secs(10);
const HEALTH_MISSES: u32 = 3;
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
const DATABASE_ENV: [&str; 8] = [
    "DATABASE_URL",
    "POSTGRES_HOST",
    "POSTGRES_PORT",
    "POSTGRES_USER",
    "POSTGRES_USER_FILE",
    "POSTGRES_PASSWORD",
    "POSTGRES_PASSWORD_FILE",
    "POSTGRES_DB",
];

#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    #[error("could not start {path}")]
    Spawn { path: String, source: io::Error },
    #[error("could not prepare the gateway's folder")]
    Io(#[from] io::Error),
    #[error("mcpjungle stopped while starting")]
    Exited(String),
    #[error("mcpjungle did not answer while starting")]
    Timeout,
    #[error("the gateway's own credential was lost")]
    LostCredential,
    #[error("mcpjungle refused the initial setup")]
    Api(#[from] crate::jungle::Error),
}

impl From<LaunchError> for Text {
    fn from(error: LaunchError) -> Self {
        let problem = match &error {
            LaunchError::Spawn { .. } => texts::GATEWAY_MISSING,
            LaunchError::Io(_) => texts::GATEWAY_FOLDER,
            LaunchError::Exited(_) => texts::GATEWAY_EXITED,
            LaunchError::Timeout => texts::GATEWAY_SILENT,
            LaunchError::LostCredential => texts::GATEWAY_LOST,
            LaunchError::Api(_) => texts::GATEWAY_REFUSED,
        };
        failed(problem, format!("{error:?}"))
    }
}

pub struct Process {
    child: Child,
    http: Client,
    base: Url,
    pub api: Jungle,
}

struct Files {
    dir: PathBuf,
    database: PathBuf,
    log: PathBuf,
    pid: PathBuf,
    token: PathBuf,
}

impl Files {
    fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_owned(),
            database: dir.join("mcpjungle.db"),
            log: dir.join("mcpjungle.log"),
            pid: dir.join("mcpjungle.pid"),
            token: dir.join("gateway-token"),
        }
    }

    fn remove_database(&self) -> io::Result<()> {
        for suffix in ["", "-wal", "-shm"] {
            let mut path = self.database.clone().into_os_string();
            path.push(suffix);
            match fs::remove_file(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }
}

impl Process {
    pub async fn launch(binary: &Path, dir: &Path, http: &Client) -> Result<Self, LaunchError> {
        create_private_dir(dir)?;
        let files = Files::new(dir);
        stop_orphan(&files).await?;
        let mut other_ports = 0..OTHER_PORTS;
        let (mut child, base) = loop {
            match start(binary, http, &files).await {
                Err(LaunchError::Exited(reason))
                    if reason.contains(PORT_TAKEN) && other_ports.next().is_some() => {}
                started => break started?,
            }
        };
        let api = match authenticate(http, &base, &files).await {
            Err(LaunchError::LostCredential) => {
                child.kill().await?;
                files.remove_database()?;
                return Err(LaunchError::LostCredential);
            }
            result => result?,
        };
        Ok(Self {
            child,
            http: http.clone(),
            base,
            api,
        })
    }

    pub async fn stop(&mut self) -> io::Result<()> {
        if let Some(pid) = self.child.id().and_then(process_id) {
            kill_process(pid, Signal::TERM)?;
        }
        match timeout(STOP_TIMEOUT, self.child.wait()).await {
            Ok(status) => status.map(drop),
            Err(_) => self.child.kill().await,
        }
    }

    pub async fn until_unhealthy(&mut self) -> String {
        let mut ticks = interval(HEALTH_INTERVAL);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut misses = 0;
        loop {
            tokio::select! {
                status = self.child.wait() => {
                    return status.map_or_else(|e| e.to_string(), |s| s.to_string());
                }
                _ = ticks.tick() => {}
            }
            if Jungle::healthy(&self.http, &self.base).await {
                misses = 0;
                continue;
            }
            misses += 1;
            if misses == HEALTH_MISSES {
                let killed = self.child.kill().await;
                return format!("no answer to the health check ({killed:?})");
            }
        }
    }
}

async fn start(binary: &Path, http: &Client, files: &Files) -> Result<(Child, Url), LaunchError> {
    let port = free_port()?;
    let mut child = spawn(binary, port, files)?;
    if let Some(pid) = child.id() {
        write_private(&files.pid, pid.to_string().as_bytes())?;
    }
    let base = Url::parse(&format!("http://127.0.0.1:{port}/")).expect("valid loopback URL");
    wait_until_healthy(&mut child, http, &base, files).await?;
    Ok((child, base))
}

fn spawn(binary: &Path, port: u16, files: &Files) -> Result<Child, LaunchError> {
    let log = File::create(&files.log)?;
    let mut command = Command::new(binary);
    command
        .args(["start", "--enterprise", "--host", "127.0.0.1", "--port"])
        .arg(port.to_string())
        .arg("--sqlite-db-path")
        .arg(&files.database)
        .current_dir(&files.dir)
        .env("OTEL_ENABLED", "false")
        .env("MCP_SERVER_INIT_REQ_TIMEOUT_SEC", "60")
        .env_remove("SERVER_MODE")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .kill_on_drop(true);
    for name in DATABASE_ENV {
        command.env_remove(name);
    }
    command.spawn().map_err(|source| LaunchError::Spawn {
        path: binary.display().to_string(),
        source,
    })
}

async fn wait_until_healthy(
    child: &mut Child,
    http: &Client,
    base: &Url,
    files: &Files,
) -> Result<(), LaunchError> {
    let deadline = Instant::now() + START_TIMEOUT;
    while Instant::now() < deadline {
        let exited = child.try_wait()?.is_some();
        let healthy = !exited && Jungle::healthy(http, base).await;
        let log = fs::read_to_string(&files.log)?;
        if exited {
            let last = log.lines().rfind(|l| !l.trim().is_empty());
            return Err(LaunchError::Exited(last.unwrap_or_default().to_owned()));
        }
        if healthy && log.contains(OWN_ANSWER) {
            return Ok(());
        }
        sleep(START_POLL).await;
    }
    Err(LaunchError::Timeout)
}

async fn authenticate(http: &Client, base: &Url, files: &Files) -> Result<Jungle, LaunchError> {
    if let Some(token) = Jungle::initialize(http, base).await? {
        write_private(&files.token, token.as_bytes())?;
        return Ok(Jungle::new(http.clone(), base.clone(), &token));
    }
    let token = match fs::read_to_string(&files.token) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(LaunchError::LostCredential),
        token => token?,
    };
    let api = Jungle::new(http.clone(), base.clone(), &token);
    match api.servers().await {
        Err(e) if e.is_unauthorized() => Err(LaunchError::LostCredential),
        Err(e) => Err(e.into()),
        Ok(_) => Ok(api),
    }
}

async fn stop_orphan(files: &Files) -> Result<(), LaunchError> {
    let pid = match fs::read_to_string(&files.pid) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        pid => pid?,
    };
    let Some(pid) = pid.parse().ok().and_then(process_id) else {
        return Ok(());
    };
    let command = Command::new("ps")
        .args(["-o", "command=", "-p", &pid.as_raw_nonzero().to_string()])
        .output()
        .await?;
    let ours =
        String::from_utf8_lossy(&command.stdout).contains(&files.database.display().to_string());
    if ours {
        kill_process(pid, Signal::KILL).map_err(io::Error::from)?;
    }
    Ok(())
}

fn process_id(id: u32) -> Option<Pid> {
    i32::try_from(id).ok().and_then(Pid::from_raw)
}

fn free_port() -> io::Result<u16> {
    let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    Ok(listener.local_addr()?.port())
}
