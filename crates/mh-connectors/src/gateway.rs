use std::fs::{self, File};
use std::io::{self, Read};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mh_i18n::Text;
use reqwest::Client;
use rustix::process::{
    Pid, Signal, WaitOptions, getpgid, kill_process, kill_process_group, test_kill_process, waitpid,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::process::{Child, Command};
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};
use url::Url;

use crate::failed;
use crate::jungle::Jungle;
use crate::store::{create_private_dir, write_private};
use crate::texts;

const START_TIMEOUT: Duration = Duration::from_secs(20);
const START_POLL: Duration = Duration::from_millis(25);
const ADOPTED_EXIT_POLL: Duration = Duration::from_millis(250);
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

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RuntimeState {
    pid: u32,
    port: u16,
    binary_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent_client_name: Option<String>,
    #[serde(default)]
    grant: u64,
}

#[derive(Clone, Debug)]
pub struct AdoptedGrant {
    pub token: String,
    pub client_name: String,
    pub grant: u64,
}

enum Handle {
    Spawned(Child),
    Adopted(Pid),
}

#[derive(Clone, Debug)]
pub(crate) struct KillHandle {
    pid: Pid,
    is_group_leader: bool,
    database: PathBuf,
    state: PathBuf,
    pid_file: PathBuf,
    killed: Arc<Mutex<bool>>,
}

impl KillHandle {
    fn new(pid: Pid, is_group_leader: bool, files: &Files, killed: Arc<Mutex<bool>>) -> Self {
        Self {
            pid,
            is_group_leader,
            database: files.database.clone(),
            state: files.state.clone(),
            pid_file: files.pid.clone(),
            killed,
        }
    }

    pub(crate) fn kill_now(&self) {
        let mut killed = self
            .killed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *killed {
            return;
        }
        *killed = true;
        if self.is_group_leader {
            let _ = kill_process_group(self.pid, Signal::KILL);
            let _ = kill_process(self.pid, Signal::KILL);
            reap_briefly(self.pid);
        } else if is_ours_sync(self.pid, &self.database) {
            if getpgid(Some(self.pid)) == Ok(self.pid) {
                let _ = kill_process_group(self.pid, Signal::KILL);
            }
            let _ = kill_process(self.pid, Signal::KILL);
            reap_briefly(self.pid);
        }
        remove_runtime_files_for_pid(&self.state, &self.pid_file, self.pid);
    }
}

pub(crate) type ActiveGateway = Arc<Mutex<Option<KillHandle>>>;

fn set_active(slot: &ActiveGateway, handle: KillHandle) {
    *slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(handle);
}

fn clear_active(slot: &ActiveGateway, pid: Option<Pid>) {
    let mut guard = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let matches = match (guard.as_ref(), pid) {
        (Some(current), Some(expected)) => current.pid == expected,
        (Some(_), None) => true,
        (None, _) => false,
    };
    if matches {
        guard.take();
    }
}

pub struct Process {
    handle: Handle,
    http: Client,
    base: Url,
    files: Files,
    pid: Option<u32>,
    port: u16,
    binary_sha256: String,
    adopted_grant: Option<AdoptedGrant>,
    detached: bool,
    stopped: bool,
    detaching: Arc<AtomicBool>,
    killed: Arc<Mutex<bool>>,
    active: ActiveGateway,
    pub api: Jungle,
}

struct Files {
    dir: PathBuf,
    database: PathBuf,
    log: PathBuf,
    pid: PathBuf,
    state: PathBuf,
    token: PathBuf,
}

impl Files {
    fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_owned(),
            database: dir.join("mcpjungle.db"),
            log: dir.join("mcpjungle.log"),
            pid: dir.join("mcpjungle.pid"),
            state: dir.join("mcpjungle.state.json"),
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

    fn remove_runtime_files(&self) {
        let _ = fs::remove_file(&self.state);
        let _ = fs::remove_file(&self.pid);
    }
}

struct SpawnGuard {
    child: Option<Child>,
    handle: Option<KillHandle>,
    active: ActiveGateway,
}

impl SpawnGuard {
    fn new(child: Child, files: &Files, active: ActiveGateway) -> Self {
        let handle = child.id().and_then(process_id).map(|pid| {
            let handle = KillHandle::new(pid, true, files, Arc::new(Mutex::new(false)));
            set_active(&active, handle.clone());
            handle
        });
        Self {
            child: Some(child),
            handle,
            active,
        }
    }

    fn as_mut(&mut self) -> &mut Child {
        self.child.as_mut().expect("child still owned")
    }

    fn disarm(mut self) -> (Child, Arc<Mutex<bool>>) {
        let child = self.child.take().expect("child still owned");
        let killed = self
            .handle
            .take()
            .map_or_else(|| Arc::new(Mutex::new(false)), |h| h.killed);
        (child, killed)
    }
}

impl Drop for SpawnGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let pid = child.id().and_then(process_id);
            clear_active(&self.active, pid);
            if let Some(handle) = self.handle.take() {
                handle.kill_now();
            } else if !matches!(child.try_wait(), Ok(Some(_))) {
                if let Some(pid) = pid {
                    let _ = kill_process_group(pid, Signal::KILL);
                    let _ = kill_process(pid, Signal::KILL);
                    reap_briefly(pid);
                } else {
                    let _ = child.start_kill();
                }
            }
            let _ = child.try_wait();
        }
    }
}

pub fn update_grant_state(dir: &Path, token: &str, client_name: &str, grant: u64) {
    let path = Files::new(dir).state;
    let Ok(bytes) = fs::read(&path) else {
        return;
    };
    let Ok(mut state) = serde_json::from_slice::<RuntimeState>(&bytes) else {
        return;
    };
    state.agent_token = Some(token.to_owned());
    state.agent_client_name = Some(client_name.to_owned());
    state.grant = grant;
    if let Ok(encoded) = serde_json::to_vec(&state)
        && let Err(error) = write_private(&path, &encoded)
    {
        tracing::warn!(%error, "cannot update mcpjungle runtime state");
    }
}

impl Process {
    pub async fn launch(
        binary: &Path,
        dir: &Path,
        http: &Client,
        active: ActiveGateway,
        detaching: Arc<AtomicBool>,
    ) -> Result<Self, LaunchError> {
        create_private_dir(dir)?;
        let files = Files::new(dir);
        let binary_path = binary.to_path_buf();
        let binary_sha256 = tokio::task::spawn_blocking(move || sha256_file(&binary_path))
            .await
            .ok()
            .and_then(|res| {
                res.inspect_err(|error| {
                    tracing::warn!(%error, binary = %binary.display(), "cannot hash mcpjungle binary");
                })
                .ok()
            })
            .unwrap_or_default();

        if !binary_sha256.is_empty()
            && let Some(adopted) = try_adopt(
                &files,
                &binary_sha256,
                http,
                active.clone(),
                detaching.clone(),
            )
            .await
        {
            tracing::info!(pid = ?adopted.pid, port = adopted.port, "reusing running mcpjungle");
            return Ok(adopted);
        }

        stop_orphan(&files).await?;
        files.remove_runtime_files();
        let mut other_ports = 0..OTHER_PORTS;
        let (guard, port, base) = loop {
            match start(binary, http, &files, active.clone()).await {
                Err(LaunchError::Exited(reason))
                    if reason.contains(PORT_TAKEN) && other_ports.next().is_some() => {}
                started => break started?,
            }
        };
        let api = match authenticate(http, &base, &files).await {
            Err(LaunchError::LostCredential) => {
                drop(guard);
                files.remove_runtime_files();
                files.remove_database()?;
                return Err(LaunchError::LostCredential);
            }
            Err(error) => {
                drop(guard);
                files.remove_runtime_files();
                return Err(error);
            }
            Ok(api) => api,
        };
        let (child, killed) = guard.disarm();
        let pid = child.id();
        let process = Self {
            handle: Handle::Spawned(child),
            http: http.clone(),
            base,
            files,
            pid,
            port,
            binary_sha256,
            adopted_grant: None,
            detached: false,
            stopped: false,
            detaching,
            killed,
            active,
            api,
        };
        process.write_state(None, None, 0);
        Ok(process)
    }

    pub fn adopted_grant(&self) -> Option<&AdoptedGrant> {
        self.adopted_grant.as_ref()
    }

    pub fn save_grant(&self, token: &str, client_name: &str, grant: u64) {
        self.write_state(Some(token.to_owned()), Some(client_name.to_owned()), grant);
    }

    fn write_state(
        &self,
        agent_token: Option<String>,
        agent_client_name: Option<String>,
        grant: u64,
    ) {
        let Some(pid) = self.pid else {
            return;
        };
        if self.binary_sha256.is_empty() {
            return;
        }
        let state = RuntimeState {
            pid,
            port: self.port,
            binary_sha256: self.binary_sha256.clone(),
            agent_token,
            agent_client_name,
            grant,
        };
        if let Ok(bytes) = serde_json::to_vec(&state)
            && let Err(error) = write_private(&self.files.state, &bytes)
        {
            tracing::warn!(%error, "cannot write mcpjungle runtime state");
        }
    }

    pub fn detach(mut self) {
        // Intentionally leave the running mcpjungle process and runtime state file intact
        // so the restarted daemon can adopt it without interrupting active MCP clients.
        self.detached = true;
        *self
            .killed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        clear_active(&self.active, self.pid.and_then(process_id));
    }

    pub async fn stop(&mut self) -> io::Result<()> {
        if self.stopped {
            return Ok(());
        }
        // Keep `active` armed and `killed == false` during the graceful SIGTERM wait so
        // cancellation or `Service::force_stop_sync` can still escalate to SIGKILL.
        let result = match &mut self.handle {
            Handle::Spawned(child) => {
                let pid = child.id().and_then(process_id);
                if let Some(pid) = pid {
                    let _ = kill_process(pid, Signal::TERM);
                }
                match timeout(STOP_TIMEOUT, child.wait()).await {
                    Ok(status) => status.map(drop),
                    Err(_) => {
                        {
                            let mut killed = self
                                .killed
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            if !*killed {
                                *killed = true;
                                if let Some(pid) = pid {
                                    let _ = kill_process_group(pid, Signal::KILL);
                                }
                                let _ = child.start_kill();
                            }
                        }
                        child.wait().await.map(drop)
                    }
                }
            }
            Handle::Adopted(pid) => terminate_pid(*pid, &self.files.database).await,
        };
        *self
            .killed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        clear_active(&self.active, self.pid.and_then(process_id));
        self.stopped = true;
        self.files.remove_runtime_files();
        result
    }

    pub async fn until_unhealthy(&mut self) -> String {
        let mut ticks = interval(HEALTH_INTERVAL);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut misses = 0;
        loop {
            match &mut self.handle {
                Handle::Spawned(child) => {
                    tokio::select! {
                        status = child.wait() => {
                            self.stopped = true;
                            *self
                                .killed
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
                            clear_active(&self.active, self.pid.and_then(process_id));
                            self.files.remove_runtime_files();
                            return status.map_or_else(|e| e.to_string(), |s| s.to_string());
                        }
                        _ = ticks.tick() => {}
                    }
                }
                Handle::Adopted(pid) => {
                    let pid = *pid;
                    tokio::select! {
                        () = wait_adopted_exit(pid) => {
                            self.stopped = true;
                            *self
                                .killed
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
                            clear_active(&self.active, self.pid.and_then(process_id));
                            self.files.remove_runtime_files();
                            return "adopted process exited".to_owned();
                        }
                        _ = ticks.tick() => {}
                    }
                }
            }
            if Jungle::healthy(&self.http, &self.base).await {
                misses = 0;
                continue;
            }
            misses += 1;
            if misses == HEALTH_MISSES {
                let killed = self.stop().await;
                return format!("no answer to the health check ({killed:?})");
            }
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        if self.detached || self.stopped || self.detaching.load(Ordering::Acquire) {
            return;
        }
        clear_active(&self.active, self.pid.and_then(process_id));
        let mut killed = self
            .killed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *killed {
            return;
        }
        *killed = true;
        match &mut self.handle {
            Handle::Spawned(child) => {
                if !matches!(child.try_wait(), Ok(Some(_))) {
                    if let Some(pid) = child.id().and_then(process_id) {
                        let _ = kill_process_group(pid, Signal::KILL);
                        let _ = kill_process(pid, Signal::KILL);
                        reap_briefly(pid);
                    } else {
                        let _ = child.start_kill();
                    }
                    let _ = child.try_wait();
                }
            }
            Handle::Adopted(pid) => {
                if is_ours_sync(*pid, &self.files.database) {
                    if getpgid(Some(*pid)) == Ok(*pid) {
                        let _ = kill_process_group(*pid, Signal::KILL);
                    }
                    let _ = kill_process(*pid, Signal::KILL);
                    reap_briefly(*pid);
                }
            }
        }
        self.files.remove_runtime_files();
    }
}

async fn try_adopt(
    files: &Files,
    expected_sha256: &str,
    http: &Client,
    active: ActiveGateway,
    detaching: Arc<AtomicBool>,
) -> Option<Process> {
    let bytes = fs::read(&files.state).ok()?;
    let state: RuntimeState = serde_json::from_slice(&bytes).ok()?;
    if state.binary_sha256 != expected_sha256 {
        return None;
    }
    let pid = process_id(state.pid)?;
    if !is_ours(pid, files).await {
        return None;
    }
    let base = Url::parse(&format!("http://127.0.0.1:{}/", state.port)).ok()?;
    if !Jungle::healthy(http, &base).await {
        return None;
    }
    let token = fs::read_to_string(&files.token).ok()?;
    let api = Jungle::new(http.clone(), base.clone(), &token);
    if api.servers().await.is_err() {
        return None;
    }
    let adopted_grant = match (state.agent_token, state.agent_client_name) {
        (Some(token), Some(client_name)) => Some(AdoptedGrant {
            token,
            client_name,
            grant: state.grant,
        }),
        _ => None,
    };
    let killed = Arc::new(Mutex::new(false));
    set_active(&active, KillHandle::new(pid, false, files, killed.clone()));
    Some(Process {
        handle: Handle::Adopted(pid),
        http: http.clone(),
        base,
        files: Files::new(&files.dir),
        pid: Some(state.pid),
        port: state.port,
        binary_sha256: expected_sha256.to_owned(),
        adopted_grant,
        detached: false,
        stopped: false,
        detaching,
        killed,
        active,
        api,
    })
}

async fn wait_adopted_exit(pid: Pid) {
    loop {
        if !pid_alive(pid) {
            return;
        }
        sleep(ADOPTED_EXIT_POLL).await;
    }
}

async fn terminate_pid(pid: Pid, database: &Path) -> io::Result<()> {
    if !is_ours_sync(pid, database) {
        return Ok(());
    }
    let _ = kill_process(pid, Signal::TERM);
    let deadline = Instant::now() + STOP_TIMEOUT;
    while Instant::now() < deadline {
        if !pid_alive(pid) {
            return Ok(());
        }
        sleep(START_POLL).await;
    }
    if is_ours_sync(pid, database) {
        if getpgid(Some(pid)) == Ok(pid) {
            let _ = kill_process_group(pid, Signal::KILL);
        }
        let _ = kill_process(pid, Signal::KILL);
    }
    Ok(())
}

fn is_ours_sync(pid: Pid, database: &Path) -> bool {
    if !pid_alive(pid) {
        return false;
    }
    let pid_text = pid.as_raw_nonzero().to_string();
    let Ok(comm_output) = std::process::Command::new("ps")
        .args(["-o", "comm=", "-p", &pid_text])
        .output()
    else {
        return false;
    };
    if !comm_output.status.success() {
        return false;
    }
    let comm = String::from_utf8_lossy(&comm_output.stdout);
    let Ok(output) = std::process::Command::new("ps")
        .args(["-o", "command=", "-p", &pid_text])
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let line = String::from_utf8_lossy(&output.stdout);
    let db = database.display().to_string();
    command_matches_mcpjungle(&comm, &line, &db)
}

fn pid_alive(pid: Pid) -> bool {
    match waitpid(Some(pid), WaitOptions::NOHANG) {
        Ok(Some(_)) => return false,
        Ok(None) => return true,
        Err(rustix::io::Errno::CHILD) => {}
        Err(_) => {}
    }
    match test_kill_process(pid) {
        Ok(()) => true,
        Err(rustix::io::Errno::PERM) => true,
        Err(_) => false,
    }
}

async fn is_ours(pid: Pid, files: &Files) -> bool {
    if !pid_alive(pid) {
        return false;
    }
    let pid_text = pid.as_raw_nonzero().to_string();
    let Ok(comm_output) = Command::new("ps")
        .args(["-o", "comm=", "-p", &pid_text])
        .output()
        .await
    else {
        return false;
    };
    if !comm_output.status.success() {
        return false;
    }
    let comm = String::from_utf8_lossy(&comm_output.stdout);
    let Ok(output) = Command::new("ps")
        .args(["-o", "command=", "-p", &pid_text])
        .output()
        .await
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let line = String::from_utf8_lossy(&output.stdout);
    let db = files.database.display().to_string();
    command_matches_mcpjungle(&comm, &line, &db)
}

fn command_matches_mcpjungle(comm: &str, command_line: &str, db: &str) -> bool {
    let comm_matches = Path::new(comm.trim())
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "mcpjungle");
    let line_matches = command_line
        .split_whitespace()
        .next()
        .is_some_and(|arg| arg.ends_with("/mcpjungle") || arg == "mcpjungle");
    let has_bin = comm_matches || line_matches;
    let has_db = matches_flag_value(command_line, "--sqlite-db-path ", db)
        || matches_flag_value(command_line, "--sqlite-db-path=", db);
    has_bin && has_db
}

fn matches_flag_value(command_line: &str, prefix: &str, value: &str) -> bool {
    let needle = format!("{prefix}{value}");
    command_line.match_indices(&needle).any(|(start, _)| {
        let before_ok = start == 0 || command_line[..start].ends_with(char::is_whitespace);
        let end = start + needle.len();
        let after_ok =
            end == command_line.len() || command_line[end..].starts_with(char::is_whitespace);
        before_ok && after_ok
    })
}

pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

fn reap_briefly(pid: Pid) {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match waitpid(Some(pid), WaitOptions::NOHANG) {
            Ok(Some(_)) => return,
            Ok(None) => {}
            Err(rustix::io::Errno::CHILD) => {
                if !pid_alive(pid) {
                    return;
                }
            }
            Err(_) => return,
        }
        if Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn remove_runtime_files_for_pid(state_path: &Path, pid_path: &Path, pid: Pid) {
    let raw = pid.as_raw_nonzero().get() as u32;
    if let Ok(bytes) = fs::read(state_path)
        && serde_json::from_slice::<RuntimeState>(&bytes).is_ok_and(|s| s.pid == raw)
    {
        let _ = fs::remove_file(state_path);
    }
    if let Ok(text) = fs::read_to_string(pid_path)
        && text.trim().parse::<u32>().ok() == Some(raw)
    {
        let _ = fs::remove_file(pid_path);
    }
}

async fn start(
    binary: &Path,
    http: &Client,
    files: &Files,
    active: ActiveGateway,
) -> Result<(SpawnGuard, u16, Url), LaunchError> {
    let port = free_port()?;
    let mut guard = SpawnGuard::new(spawn(binary, port, files)?, files, active);
    if let Some(pid) = guard.as_mut().id() {
        write_private(&files.pid, pid.to_string().as_bytes())?;
    }
    let base = Url::parse(&format!("http://127.0.0.1:{port}/")).expect("valid loopback URL");
    wait_until_healthy(guard.as_mut(), http, &base, files).await?;
    Ok((guard, port, base))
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
        .process_group(0)
        .kill_on_drop(false);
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
    let mut candidates = Vec::new();
    if let Ok(bytes) = fs::read(&files.state)
        && let Ok(state) = serde_json::from_slice::<RuntimeState>(&bytes)
        && let Some(pid) = process_id(state.pid)
    {
        candidates.push(pid);
    }
    if let Ok(raw) = fs::read_to_string(&files.pid)
        && let Some(pid) = raw.trim().parse().ok().and_then(process_id)
        && !candidates.contains(&pid)
    {
        candidates.push(pid);
    }
    for pid in candidates {
        if is_ours(pid, files).await {
            let _ = kill_process(pid, Signal::KILL);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_mcpjungle_inside_app_bundle_paths_with_spaces() {
        let db = "/Users/fernando/.local/share/mango-harness/connectors/mcpjungle.db";
        assert!(command_matches_mcpjungle(
            "/Applications/Mango Harness.app/Contents/Helpers/mcpjungle",
            &format!(
                "/Applications/Mango Harness.app/Contents/Helpers/mcpjungle start --port 1234 --sqlite-db-path {db}"
            ),
            db,
        ));
        assert!(command_matches_mcpjungle(
            "mcpjungle",
            &format!("/home/me/bin/mcpjungle start --sqlite-db-path={db}"),
            db,
        ));
        assert!(!command_matches_mcpjungle(
            "sleep",
            &format!("sleep 10 --sqlite-db-path {db}"),
            db,
        ));
        assert!(!command_matches_mcpjungle(
            "mcpjungle",
            &format!("/home/me/bin/mcpjungle start --sqlite-db-path {db}-other"),
            db,
        ));
    }
}
