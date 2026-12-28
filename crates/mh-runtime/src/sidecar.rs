use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use rustix::process::{
    Pid, Signal, WaitOptions, kill_process, kill_process_group, test_kill_process, waitpid,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::process::{ChildStdin, Command};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::{Mutex, Notify, mpsc};

use crate::acp::{self, STDERR_TAIL};
use crate::host::Options;
use crate::rules::{Guard, Verdict};

pub const MH_SESSION_PROTOCOL: u32 = 1;
pub const READY_LINE: &str = "READY";
const MAX_RING_EVENTS: usize = 8_192;
const MAX_RING_BYTES: usize = 16 * 1024 * 1024;
const MAX_PINNED_EVENTS: usize = 256;
const MAX_SUN_PATH_BYTES: usize = 96;
const DEFAULT_DETACHED_IDLE_SECS: u64 = 3_600;
pub(crate) const DEFAULT_WATCHDOG_MS: u64 = 5_000;
const EXITED_LINGER: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SidecarSpec {
    pub protocol: u32,
    pub key: String,
    pub provider: String,
    pub label: String,
    pub command: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
    pub guard: Guard,
    pub socket_path: PathBuf,
    pub meta_path: PathBuf,
    #[serde(default = "default_detached_idle_secs")]
    pub detached_idle_secs: u64,
    #[serde(default = "default_watchdog_ms")]
    pub watchdog_ms: u64,
}

fn default_detached_idle_secs() -> u64 {
    DEFAULT_DETACHED_IDLE_SECS
}

fn default_watchdog_ms() -> u64 {
    DEFAULT_WATCHDOG_MS
}

fn default_next_client_id() -> u64 {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SidecarRecord {
    pub pid: u32,
    pub provider_pid: Option<u32>,
    pub socket_path: PathBuf,
    pub key: String,
    pub provider: String,
    pub protocol: u32,
    pub started_at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionSummary {
    pub key: String,
    pub provider: String,
    pub pid: u32,
    pub provider_pid: Option<u32>,
    pub alive: bool,
    pub attached: bool,
    pub in_flight: usize,
    pub head_seq: u64,
    pub tail_seq: u64,
    pub protocol: u32,
    pub started_at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum ClientFrame {
    Hello {
        protocol: u32,
        last_seq: u64,
    },
    Probe,
    Request {
        id: u64,
        method: String,
        params: Value,
    },
    Notify {
        method: String,
        params: Value,
    },
    SetSessionMeta {
        session_id: Option<String>,
        meta: Value,
    },
    Ack {
        seq: u64,
    },
    Detach,
    Kill,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum SidecarEvent {
    Notice {
        method: String,
        params: Value,
    },
    Response {
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<Value>,
    },
    Exited {
        exit_code: Option<i32>,
        stderr_tail: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum ServerFrame {
    Welcome {
        protocol: u32,
        pid: u32,
        provider_pid: Option<u32>,
        alive: bool,
        exit_code: Option<i32>,
        stderr_tail: String,
        head_seq: u64,
        tail_seq: u64,
        overflowed: bool,
        #[serde(default)]
        in_flight: Vec<u64>,
        #[serde(default)]
        pinned_response_ids: Vec<u64>,
        #[serde(default = "default_next_client_id")]
        next_client_id: u64,
        #[serde(default)]
        session_id: Option<String>,
        #[serde(default)]
        meta: Value,
    },
    Status(SessionSummary),
    Event {
        seq: u64,
        event: SidecarEvent,
    },
    Detached,
}

pub(crate) fn meta_path(data_dir: &Path, key: &str) -> PathBuf {
    data_dir.join("sessions").join(key).join("sidecar.json")
}

pub(crate) fn socket_path(data_dir: &Path, key: &str) -> PathBuf {
    let key_hash = short_hash(key.as_bytes(), 12);
    let nonce = getrandom::u32().unwrap_or(0);
    let name = format!("{key_hash}-{nonce:08x}.sock");
    let candidate = data_dir.join("s").join(&name);
    if candidate.as_os_str().len() <= MAX_SUN_PATH_BYTES {
        return candidate;
    }
    let dir_hash = short_hash(data_dir.as_os_str().as_encoded_bytes(), 12);
    PathBuf::from(format!("/tmp/mh-{dir_hash}/{name}"))
}

fn short_hash(bytes: &[u8], chars: usize) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex.truncate(chars);
    hex
}

pub(crate) fn binary_path(options: &Options) -> Option<PathBuf> {
    if let Some(path) = &options.session_bin
        && path.is_file()
    {
        return Some(path.clone());
    }
    if let Ok(raw) = std::env::var("MH_SESSION_BIN") {
        let path = PathBuf::from(raw);
        if path.is_file() {
            return Some(path);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let sibling = mh_update::launch_path(exe).with_file_name("mh-session");
    if sibling.is_file() {
        return Some(sibling);
    }
    let direct = std::env::current_exe().ok()?.with_file_name("mh-session");
    direct.is_file().then_some(direct)
}

pub(crate) fn read_record(path: &Path) -> Option<SidecarRecord> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub(crate) fn pid_alive(pid: u32) -> bool {
    let Some(raw) = i32::try_from(pid).ok().and_then(Pid::from_raw) else {
        return false;
    };
    match waitpid(Some(raw), WaitOptions::NOHANG) {
        Ok(Some(_)) => return false,
        Ok(None) => return true,
        Err(rustix::io::Errno::CHILD) => {}
        Err(_) => {}
    }
    matches!(
        test_kill_process(raw),
        Ok(()) | Err(rustix::io::Errno::PERM)
    )
}

pub(crate) fn reap_briefly(pid: Pid) {
    let deadline = Instant::now() + Duration::from_secs(1);
    let raw = pid.as_raw_nonzero().get() as u32;
    loop {
        match waitpid(Some(pid), WaitOptions::NOHANG) {
            Ok(Some(_)) => return,
            Ok(None) => {}
            Err(rustix::io::Errno::CHILD) => {
                if !pid_alive(raw) {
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

pub(crate) fn is_mh_session_pid(pid: u32) -> bool {
    if !pid_alive(pid) {
        return false;
    }
    let Ok(output) = std::process::Command::new("ps")
        .args(["-o", "comm=", "-p", &pid.to_string()])
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let comm = String::from_utf8_lossy(&output.stdout);
    comm_is_mh_session(&comm)
}

fn comm_is_mh_session(comm: &str) -> bool {
    let trimmed = comm.trim();
    !trimmed.is_empty()
        && Path::new(trimmed)
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == "mh-session")
}

pub(crate) fn remove_record_files(meta: &Path, socket: Option<&Path>) {
    if let Some(sock) = socket {
        let _ = fs::remove_file(sock);
    }
    let _ = fs::remove_file(meta);
}

pub(crate) fn probe_sidecar(meta: &Path) -> Option<SessionSummary> {
    let record = read_record(meta)?;
    if !is_mh_session_pid(record.pid) {
        return None;
    }
    let mut stream = std::os::unix::net::UnixStream::connect(&record.socket_path).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let probe = serde_json::to_string(&ClientFrame::Probe).ok()?;
    stream.write_all(probe.as_bytes()).ok()?;
    stream.write_all(b"\n").ok()?;
    stream.flush().ok()?;
    let mut reader = std::io::BufReader::new(stream);
    let mut line = String::new();
    std::io::BufRead::read_line(&mut reader, &mut line).ok()?;
    match serde_json::from_str::<ServerFrame>(line.trim()).ok()? {
        ServerFrame::Status(summary) => Some(summary),
        _ => None,
    }
}

pub fn list_sidecars(data_dir: &Path) -> Vec<SessionSummary> {
    let sessions_dir = data_dir.join("sessions");
    let Ok(entries) = fs::read_dir(sessions_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let meta = entry.path().join("sidecar.json");
        if meta.is_file()
            && let Some(summary) = probe_sidecar(&meta)
        {
            out.push(summary);
        }
    }
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

pub fn kill_sidecar_by_key(data_dir: &Path, key: &str) -> bool {
    kill_sidecar(&meta_path(data_dir, key))
}

pub fn kill_all_sidecars(data_dir: &Path) -> usize {
    let sessions_dir = data_dir.join("sessions");
    let Ok(entries) = fs::read_dir(sessions_dir) else {
        return 0;
    };
    let mut count = 0;
    for entry in entries.flatten() {
        let meta = entry.path().join("sidecar.json");
        if meta.is_file() && kill_sidecar(&meta) {
            count += 1;
        }
    }
    count
}

pub(crate) fn sweep_orphaned_sidecars(
    data_dir: &Path,
    keep_keys: &std::collections::HashSet<String>,
) {
    let mut live_sockets = std::collections::HashSet::new();
    let sessions_dir = data_dir.join("sessions");
    if let Ok(entries) = fs::read_dir(sessions_dir) {
        for entry in entries.flatten() {
            let meta = entry.path().join("sidecar.json");
            if !meta.is_file() {
                continue;
            }
            let Some(record) = read_record(&meta) else {
                let _ = fs::remove_file(&meta);
                continue;
            };
            if !is_mh_session_pid(record.pid) {
                remove_record_files(&meta, Some(&record.socket_path));
                continue;
            }
            if !keep_keys.contains(&record.key) {
                tracing::info!(
                    key = record.key,
                    pid = record.pid,
                    "stopping orphaned sidecar"
                );
                let _ = kill_sidecar(&meta);
            } else {
                live_sockets.insert(record.socket_path);
            }
        }
    }
    let sock_dir = data_dir.join("s");
    if let Ok(entries) = fs::read_dir(sock_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("sock")
                && !live_sockets.contains(&path)
            {
                let _ = fs::remove_file(path);
            }
        }
    }
}

pub(crate) fn kill_sidecar(meta: &Path) -> bool {
    let Some(record) = read_record(meta) else {
        return false;
    };
    kill_sidecar_record(Some(meta), record)
}

pub(crate) fn kill_sidecar_record(meta: Option<&Path>, record: SidecarRecord) -> bool {
    let mut got_eof = false;
    if let Ok(mut stream) = std::os::unix::net::UnixStream::connect(&record.socket_path) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        if let Ok(frame) = serde_json::to_string(&ClientFrame::Kill)
            && stream.write_all(frame.as_bytes()).is_ok()
            && stream.write_all(b"\n").is_ok()
            && stream.flush().is_ok()
        {
            // Wait for EOF (sidecar sends EOF only after killing & reaping its provider tree
            // and unlinking its files).
            let mut buf = [0u8; 16];
            if matches!(stream.read(&mut buf), Ok(0)) {
                got_eof = true;
            }
        }
    }
    if got_eof {
        if let Some(pid) = i32::try_from(record.pid).ok().and_then(Pid::from_raw) {
            reap_briefly(pid);
        }
        if let Some(provider_pid) = record.provider_pid
            && let Some(pid) = i32::try_from(provider_pid).ok().and_then(Pid::from_raw)
        {
            reap_briefly(pid);
        }
        if is_mh_session_pid(record.pid)
            && let Some(pid) = i32::try_from(record.pid).ok().and_then(Pid::from_raw)
        {
            let _ = kill_process(pid, Signal::KILL);
            reap_briefly(pid);
        }
        return true;
    }

    let mut killed = false;
    let sidecar_alive = is_mh_session_pid(record.pid);
    if sidecar_alive {
        if let Some(provider_pid) = record.provider_pid {
            kill_tree(provider_pid);
            if let Some(pid) = i32::try_from(provider_pid).ok().and_then(Pid::from_raw) {
                reap_briefly(pid);
            }
        }
        if let Some(pid) = i32::try_from(record.pid).ok().and_then(Pid::from_raw) {
            let _ = kill_process(pid, Signal::KILL);
            reap_briefly(pid);
            killed = true;
        }
    }
    remove_socket_and_empty_dir(&record.socket_path);
    if let Some(meta) = meta
        && read_record(meta)
            .is_some_and(|rec| rec.pid == record.pid && rec.socket_path == record.socket_path)
    {
        let _ = fs::remove_file(meta);
    }
    killed
}

pub(crate) fn remove_socket_and_empty_dir(socket_path: &Path) {
    let _ = fs::remove_file(socket_path);
    if let Some(parent) = socket_path.parent()
        && parent
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("mh-"))
    {
        let _ = fs::remove_dir(parent);
    }
}

fn is_unreachable(spec: &SidecarSpec, own_pid: u32) -> bool {
    if let Err(err) = fs::symlink_metadata(&spec.socket_path) {
        return err.kind() == std::io::ErrorKind::NotFound;
    }
    match fs::read(&spec.meta_path) {
        Ok(bytes) => serde_json::from_slice::<SidecarRecord>(&bytes)
            .is_ok_and(|rec| rec.pid != own_pid || rec.socket_path != spec.socket_path),
        Err(err) => err.kind() == std::io::ErrorKind::NotFound,
    }
}

struct ProviderGuard {
    provider_pid: Option<u32>,
    socket_path: PathBuf,
    meta_path: PathBuf,
    own_pid: u32,
}

impl Drop for ProviderGuard {
    fn drop(&mut self) {
        if let Some(pid) = self.provider_pid {
            kill_tree(pid);
            if let Some(raw) = i32::try_from(pid).ok().and_then(Pid::from_raw) {
                reap_briefly(raw);
            }
        }
        remove_socket_and_empty_dir(&self.socket_path);
        if read_record(&self.meta_path)
            .is_some_and(|rec| rec.pid == self.own_pid && rec.socket_path == self.socket_path)
        {
            let _ = fs::remove_file(&self.meta_path);
        }
    }
}

pub(crate) fn kill_tree(group_pid: u32) {
    let Some(group) = i32::try_from(group_pid).ok().and_then(Pid::from_raw) else {
        return;
    };
    let tools = acp::running_processes()
        .map(|listed| acp::descendants(group, &listed))
        .unwrap_or_default();
    let _ = kill_process_group(group, Signal::KILL);
    for pid in tools {
        let _ = kill_process(pid, Signal::KILL);
    }
}

fn ensure_private_dir(dir: &Path) -> anyhow::Result<()> {
    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                bail!("refusing non-directory or symlink path {}", dir.display());
            }
            let my_uid = rustix::process::getuid().as_raw();
            if meta.uid() != my_uid {
                bail!(
                    "refusing directory {} owned by uid {} (expected {})",
                    dir.display(),
                    meta.uid(),
                    my_uid
                );
            }
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
                .with_context(|| format!("cannot chmod {}", dir.display()))?;
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let mut builder = DirBuilder::new();
            builder.recursive(true).mode(0o700);
            builder
                .create(dir)
                .with_context(|| format!("cannot create {}", dir.display()))?;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
                .with_context(|| format!("cannot chmod {}", dir.display()))?;
        }
        Err(err) => {
            return Err(err).with_context(|| format!("cannot inspect {}", dir.display()));
        }
    }
    Ok(())
}

fn write_private_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    let suffix = getrandom::u64().unwrap_or(0);
    let tmp = path.with_extension(format!("json.tmp.{suffix:016x}"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)?;
    Ok(())
}

struct RingEntry {
    seq: u64,
    bytes: usize,
    event: SidecarEvent,
}

struct SharedState {
    key: String,
    provider: String,
    pid: u32,
    provider_pid: Option<u32>,
    started_at: i64,
    alive: bool,
    exit_code: Option<i32>,
    exited_at: Option<Instant>,
    stderr_tail: VecDeque<u8>,
    next_seq: u64,
    head_seq: u64,
    ring: VecDeque<RingEntry>,
    ring_bytes: usize,
    /// Maps provider JSON-RPC request ID -> client JSON-RPC request ID.
    in_flight: HashMap<u64, u64>,
    next_provider_id: u64,
    next_client_id: u64,
    /// Completed responses pinned until client sends Ack { seq }.
    pinned_responses: BTreeMap<u64, SidecarEvent>,
    session_id: Option<String>,
    meta: Value,
    attached_gen: Option<u64>,
    next_client_gen: u64,
    detached_since: Option<Instant>,
    kill_requested: bool,
}

impl SharedState {
    fn new(spec: &SidecarSpec, provider_pid: Option<u32>, started_at: i64) -> Self {
        Self {
            key: spec.key.clone(),
            provider: spec.provider.clone(),
            pid: std::process::id(),
            provider_pid,
            started_at,
            alive: true,
            exit_code: None,
            exited_at: None,
            stderr_tail: VecDeque::new(),
            next_seq: 1,
            head_seq: 1,
            ring: VecDeque::new(),
            ring_bytes: 0,
            in_flight: HashMap::new(),
            next_provider_id: 1,
            next_client_id: 1,
            pinned_responses: BTreeMap::new(),
            session_id: None,
            meta: Value::Null,
            attached_gen: None,
            next_client_gen: 0,
            detached_since: Some(Instant::now()),
            kill_requested: false,
        }
    }

    fn tail_seq(&self) -> u64 {
        self.next_seq.saturating_sub(1)
    }

    fn push_event(&mut self, event: SidecarEvent, pin: bool) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        let bytes = serde_json::to_vec(&event).map_or(64, |v| v.len());
        if pin {
            self.pinned_responses.insert(seq, event.clone());
            while self.pinned_responses.len() > MAX_PINNED_EVENTS {
                let _ = self.pinned_responses.pop_first();
            }
        }
        self.ring.push_back(RingEntry { seq, bytes, event });
        self.ring_bytes += bytes;
        while self.ring.len() > MAX_RING_EVENTS || self.ring_bytes > MAX_RING_BYTES {
            let Some(dropped) = self.ring.pop_front() else {
                break;
            };
            self.ring_bytes = self.ring_bytes.saturating_sub(dropped.bytes);
            self.head_seq = self.ring.front().map_or(self.next_seq, |front| front.seq);
        }
        seq
    }

    fn stderr_string(&self) -> String {
        let bytes: Vec<u8> = self.stderr_tail.iter().copied().collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn has_background(&self) -> bool {
        self.meta
            .get("activity")
            .and_then(|a| a.get("tasks"))
            .and_then(Value::as_array)
            .is_some_and(|tasks| !tasks.is_empty())
    }

    fn summary(&self) -> SessionSummary {
        SessionSummary {
            key: self.key.clone(),
            provider: self.provider.clone(),
            pid: self.pid,
            provider_pid: self.provider_pid,
            alive: self.alive,
            attached: self.attached_gen.is_some(),
            in_flight: self.in_flight.len(),
            head_seq: self.head_seq,
            tail_seq: self.tail_seq(),
            protocol: MH_SESSION_PROTOCOL,
            started_at: self.started_at,
        }
    }
}

#[doc(hidden)]
pub fn main() -> anyhow::Result<()> {
    let mut raw = String::new();
    std::io::stdin()
        .read_to_string(&mut raw)
        .context("cannot read sidecar spec from stdin")?;
    let spec: SidecarSpec = serde_json::from_str(&raw).context("invalid sidecar spec JSON")?;
    if spec.protocol != MH_SESSION_PROTOCOL {
        bail!(
            "unsupported sidecar protocol {} (expected {})",
            spec.protocol,
            MH_SESSION_PROTOCOL
        );
    }

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(run_sidecar(spec))
}

async fn run_sidecar(spec: SidecarSpec) -> anyhow::Result<()> {
    // Ignore SIGHUP so terminal/session closure never terminates the sidecar.
    let _sighup = signal(SignalKind::hangup()).ok();

    let program = spec
        .command
        .first()
        .cloned()
        .context("sidecar command is empty")?;
    let mut child = Command::new(&program)
        .args(spec.command.iter().skip(1))
        .env_clear()
        .envs(spec.env.iter().cloned())
        .current_dir(&spec.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(false)
        .spawn()
        .with_context(|| format!("cannot spawn provider {program}"))?;

    let provider_pid = child.id();
    let own_pid = std::process::id();
    let guard = ProviderGuard {
        provider_pid,
        socket_path: spec.socket_path.clone(),
        meta_path: spec.meta_path.clone(),
        own_pid,
    };
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        bail!("provider missing stdio pipes");
    };

    if let Some(parent) = spec.socket_path.parent() {
        ensure_private_dir(parent)?;
    }
    let _ = fs::remove_file(&spec.socket_path);
    let listener = UnixListener::bind(&spec.socket_path)
        .with_context(|| format!("cannot bind {}", spec.socket_path.display()))?;
    fs::set_permissions(&spec.socket_path, fs::Permissions::from_mode(0o600))
        .with_context(|| format!("cannot chmod {}", spec.socket_path.display()))?;

    let started_at = crate::now_ms();
    let record = SidecarRecord {
        pid: std::process::id(),
        provider_pid,
        socket_path: spec.socket_path.clone(),
        key: spec.key.clone(),
        provider: spec.provider.clone(),
        protocol: MH_SESSION_PROTOCOL,
        started_at,
    };
    write_private_atomic(&spec.meta_path, &serde_json::to_vec(&record)?)?;

    {
        let mut out = std::io::stdout().lock();
        writeln!(out, "{READY_LINE}")?;
        out.flush()?;
    }

    let state = Arc::new(Mutex::new(SharedState::new(
        &spec,
        provider_pid,
        started_at,
    )));
    let wake = Arc::new(Notify::new());
    let shutdown = Arc::new(Notify::new());
    let (to_provider, provider_rx) = mpsc::unbounded_channel::<Value>();

    tokio::spawn(write_provider_lines(stdin, provider_rx));
    tokio::spawn(read_provider_stderr(stderr, state.clone()));
    tokio::spawn(read_provider_stdout(
        stdout,
        to_provider.clone(),
        state.clone(),
        wake.clone(),
        spec.guard.clone(),
        child,
    ));

    let idle_limit = Duration::from_secs(spec.detached_idle_secs.max(60));
    let watchdog_every = Duration::from_millis(spec.watchdog_ms.clamp(50, 60_000));
    let mut watchdog = tokio::time::interval(watchdog_every);
    watchdog.tick().await;
    let active_client: Arc<Mutex<Option<tokio::sync::watch::Sender<bool>>>> =
        Arc::new(Mutex::new(None));
    let (shutdown_done_tx, shutdown_done_rx) = tokio::sync::watch::channel(false);
    let mut sigterm = signal(SignalKind::terminate()).ok();

    loop {
        let term = async {
            match &mut sigterm {
                Some(sig) => {
                    let _ = sig.recv().await;
                }
                None => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else {
                    break;
                };
                tokio::spawn(handle_client(
                    stream,
                    state.clone(),
                    wake.clone(),
                    shutdown.clone(),
                    shutdown_done_rx.clone(),
                    to_provider.clone(),
                    active_client.clone(),
                ));
            }
            () = term => {
                break;
            }
            () = shutdown.notified() => {
                break;
            }
            _ = watchdog.tick() => {
                let (should_exit, detached) = {
                    let guard = state.lock().await;
                    let detached = guard.attached_gen.is_none();
                    let should_exit = if guard.kill_requested {
                        true
                    } else if !guard.alive {
                        detached
                            && guard.exited_at.is_some_and(|at| at.elapsed() >= EXITED_LINGER)
                    } else {
                        detached
                            && guard.in_flight.is_empty()
                            && !guard.has_background()
                            && guard.detached_since.is_some_and(|at| at.elapsed() >= idle_limit)
                    };
                    (should_exit, detached)
                };
                if should_exit || (detached && is_unreachable(&spec, own_pid)) {
                    break;
                }
            }
        }
    }

    drop(guard);
    let _ = shutdown_done_tx.send(true);
    tokio::task::yield_now().await;
    Ok(())
}

async fn write_provider_lines(mut stdin: ChildStdin, mut rx: mpsc::UnboundedReceiver<Value>) {
    while let Some(msg) = rx.recv().await {
        let mut line = msg.to_string();
        line.push('\n');
        if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
            return;
        }
    }
}

async fn read_provider_stderr(stderr: impl AsyncRead + Unpin, state: Arc<Mutex<SharedState>>) {
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let mut guard = state.lock().await;
        guard.stderr_tail.extend(line.bytes().chain(*b"\n"));
        let excess = guard.stderr_tail.len().saturating_sub(STDERR_TAIL);
        guard.stderr_tail.drain(..excess);
    }
}

async fn read_provider_stdout(
    stdout: impl AsyncRead + Unpin,
    to_provider: mpsc::UnboundedSender<Value>,
    state: Arc<Mutex<SharedState>>,
    wake: Arc<Notify>,
    guard: Guard,
    mut child: tokio::process::Child,
) {
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let method = message["method"].as_str();
        match (message.get("id"), method) {
            (Some(id), Some(method)) => {
                // Autonomous permission guard — enforced even while daemon is detached.
                let params = &message["params"];
                let verdict = guard.judge();
                let reply = acp::answer(id, method, params, verdict == Verdict::Allowed);
                if to_provider.send(reply).is_err() {
                    break;
                }
            }
            (None, Some(method)) => {
                let mut st = state.lock().await;
                st.push_event(
                    SidecarEvent::Notice {
                        method: method.to_owned(),
                        params: message["params"].clone(),
                    },
                    false,
                );
                drop(st);
                wake.notify_waiters();
            }
            (Some(id), None) => {
                if let Some(provider_id) = id.as_u64() {
                    let mut st = state.lock().await;
                    if let Some(client_id) = st.in_flight.remove(&provider_id) {
                        let event = match message.get("error") {
                            Some(error) => SidecarEvent::Response {
                                id: client_id,
                                result: None,
                                error: Some(error.clone()),
                            },
                            None => SidecarEvent::Response {
                                id: client_id,
                                result: Some(message["result"].clone()),
                                error: None,
                            },
                        };
                        st.push_event(event, true);
                        drop(st);
                        wake.notify_waiters();
                    }
                }
            }
            (None, None) => {}
        }
    }

    let exit_code = child.wait().await.ok().and_then(|s| s.code());
    let mut st = state.lock().await;
    st.alive = false;
    st.exit_code = exit_code;
    st.exited_at = Some(Instant::now());
    let stderr_tail = st.stderr_string();
    let pending: Vec<u64> = st
        .in_flight
        .drain()
        .map(|(_, client_id)| client_id)
        .collect();
    for client_id in pending {
        st.push_event(
            SidecarEvent::Response {
                id: client_id,
                result: None,
                error: Some(json!({ "code": -32099, "message": "provider stopped" })),
            },
            true,
        );
    }
    st.push_event(
        SidecarEvent::Exited {
            exit_code,
            stderr_tail,
        },
        false,
    );
    drop(st);
    wake.notify_waiters();
}

async fn write_frame<W: AsyncWriteExt + Unpin>(writer: &mut W, frame: &ServerFrame) -> bool {
    let Ok(mut line) = serde_json::to_string(frame) else {
        return false;
    };
    line.push('\n');
    writer.write_all(line.as_bytes()).await.is_ok() && writer.flush().await.is_ok()
}

async fn handle_client(
    stream: UnixStream,
    state: Arc<Mutex<SharedState>>,
    wake: Arc<Notify>,
    shutdown: Arc<Notify>,
    mut shutdown_done: tokio::sync::watch::Receiver<bool>,
    to_provider: mpsc::UnboundedSender<Value>,
    active_client: Arc<Mutex<Option<tokio::sync::watch::Sender<bool>>>>,
) {
    let (read_half, mut write_half) = stream.into_split();
    let mut lines = BufReader::new(read_half).lines();
    let Ok(Some(first_line)) = lines.next_line().await else {
        return;
    };
    let Ok(first) = serde_json::from_str::<ClientFrame>(&first_line) else {
        return;
    };

    match first {
        ClientFrame::Probe => {
            let summary = state.lock().await.summary();
            let _ = write_frame(&mut write_half, &ServerFrame::Status(summary)).await;
        }
        ClientFrame::Kill => {
            state.lock().await.kill_requested = true;
            shutdown.notify_waiters();
            let _ =
                tokio::time::timeout(Duration::from_secs(3), shutdown_done.wait_for(|done| *done))
                    .await;
        }
        ClientFrame::Hello { protocol, last_seq } => {
            if protocol != MH_SESSION_PROTOCOL {
                return;
            }
            let (cancel_tx, mut cancel_rx) = tokio::sync::watch::channel(false);
            // Replace any previous attached client (only Hello displaces active_client).
            if let Some(prev) = active_client.lock().await.replace(cancel_tx) {
                let _ = prev.send(true);
            }
            let (my_gen, welcome, replay, mut cursor) = {
                let mut st = state.lock().await;
                st.next_client_gen += 1;
                let gen_id = st.next_client_gen;
                st.attached_gen = Some(gen_id);
                st.detached_since = None;
                let overflowed = last_seq.saturating_add(1) < st.head_seq;
                let pinned_response_ids: Vec<u64> = st
                    .pinned_responses
                    .iter()
                    .filter(|&(&seq, _)| seq > last_seq)
                    .filter_map(|(_, ev)| match ev {
                        SidecarEvent::Response { id, .. } => Some(*id),
                        _ => None,
                    })
                    .collect();
                let welcome = ServerFrame::Welcome {
                    protocol: MH_SESSION_PROTOCOL,
                    pid: st.pid,
                    provider_pid: st.provider_pid,
                    alive: st.alive,
                    exit_code: st.exit_code,
                    stderr_tail: st.stderr_string(),
                    head_seq: st.head_seq,
                    tail_seq: st.tail_seq(),
                    overflowed,
                    in_flight: st.in_flight.values().copied().collect(),
                    pinned_response_ids,
                    next_client_id: st.next_client_id,
                    session_id: st.session_id.clone(),
                    meta: st.meta.clone(),
                };
                // Collect pinned responses missed by ring buffer + all ring entries > last_seq.
                let mut replay: Vec<(u64, SidecarEvent)> = Vec::new();
                let ring_first = st.ring.front().map_or(u64::MAX, |e| e.seq);
                for (&seq, ev) in &st.pinned_responses {
                    if seq > last_seq && seq < ring_first {
                        replay.push((seq, ev.clone()));
                    }
                }
                for entry in &st.ring {
                    if entry.seq > last_seq {
                        replay.push((entry.seq, entry.event.clone()));
                    }
                }
                let cursor = replay
                    .last()
                    .map_or(last_seq.max(st.tail_seq()), |(seq, _)| *seq);
                (gen_id, welcome, replay, cursor)
            };

            if !write_frame(&mut write_half, &welcome).await {
                clear_attached(&state, my_gen).await;
                return;
            }
            for (seq, event) in replay {
                if !write_frame(&mut write_half, &ServerFrame::Event { seq, event }).await {
                    clear_attached(&state, my_gen).await;
                    return;
                }
            }

            loop {
                let notified = wake.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                let shutting_down = shutdown.notified();
                tokio::pin!(shutting_down);
                shutting_down.as_mut().enable();

                // Drain any newly arrived events AFTER registering wake/shutdown listeners.
                let (kill_now, batch) = {
                    let st = state.lock().await;
                    let batch = st
                        .ring
                        .iter()
                        .filter(|entry| entry.seq > cursor)
                        .map(|entry| (entry.seq, entry.event.clone()))
                        .collect::<Vec<_>>();
                    (st.kill_requested, batch)
                };
                if kill_now {
                    break;
                }
                if !batch.is_empty() {
                    for (seq, event) in batch {
                        cursor = seq;
                        if !write_frame(&mut write_half, &ServerFrame::Event { seq, event }).await {
                            clear_attached(&state, my_gen).await;
                            return;
                        }
                    }
                    continue;
                }

                tokio::select! {
                    biased;
                    _ = cancel_rx.changed() => {
                        if *cancel_rx.borrow() {
                            break;
                        }
                    }
                    () = &mut shutting_down => {
                        break;
                    }
                    () = &mut notified => {}
                    incoming = lines.next_line() => {
                        let Ok(Some(line)) = incoming else {
                            break;
                        };
                        let Ok(frame) = serde_json::from_str::<ClientFrame>(&line) else {
                            continue;
                        };
                        match frame {
                            ClientFrame::Request { id, method, params } => {
                                let send_id = {
                                    let mut st = state.lock().await;
                                    st.next_client_id = st.next_client_id.max(id.saturating_add(1));
                                    if !st.alive {
                                        st.push_event(
                                            SidecarEvent::Response {
                                                id,
                                                result: None,
                                                error: Some(json!({
                                                    "code": -32099,
                                                    "message": "provider stopped"
                                                })),
                                            },
                                            true,
                                        );
                                        None
                                    } else {
                                        let pid = st.next_provider_id;
                                        st.next_provider_id += 1;
                                        st.in_flight.insert(pid, id);
                                        Some(pid)
                                    }
                                };
                                if let Some(provider_id) = send_id {
                                    let msg = json!({
                                        "jsonrpc": "2.0",
                                        "id": provider_id,
                                        "method": method,
                                        "params": params,
                                    });
                                    if to_provider.send(msg).is_err() {
                                        let mut st = state.lock().await;
                                        st.in_flight.remove(&provider_id);
                                        st.push_event(
                                            SidecarEvent::Response {
                                                id,
                                                result: None,
                                                error: Some(json!({
                                                    "code": -32099,
                                                    "message": "provider stopped"
                                                })),
                                            },
                                            true,
                                        );
                                        drop(st);
                                        wake.notify_waiters();
                                    }
                                } else {
                                    wake.notify_waiters();
                                }
                            }
                            ClientFrame::Notify { method, params } => {
                                let msg = json!({
                                    "jsonrpc": "2.0",
                                    "method": method,
                                    "params": params,
                                });
                                let _ = to_provider.send(msg);
                            }
                            ClientFrame::SetSessionMeta { session_id, meta } => {
                                let mut st = state.lock().await;
                                if session_id.is_some() {
                                    st.session_id = session_id;
                                }
                                st.meta = meta;
                            }
                            ClientFrame::Ack { seq } => {
                                let mut st = state.lock().await;
                                st.pinned_responses.retain(|&s, _| s > seq);
                            }
                            ClientFrame::Detach => {
                                let _ = write_frame(&mut write_half, &ServerFrame::Detached).await;
                                break;
                            }
                            ClientFrame::Kill => {
                                state.lock().await.kill_requested = true;
                                shutdown.notify_waiters();
                                let _ = tokio::time::timeout(
                                    Duration::from_secs(3),
                                    shutdown_done.wait_for(|done| *done),
                                )
                                .await;
                                break;
                            }
                            ClientFrame::Probe => {
                                let summary = state.lock().await.summary();
                                let _ = write_frame(&mut write_half, &ServerFrame::Status(summary)).await;
                            }
                            ClientFrame::Hello { .. } => {}
                        }
                    }
                }
            }

            clear_attached(&state, my_gen).await;
        }
        _ => {}
    }
}

async fn clear_attached(state: &Arc<Mutex<SharedState>>, my_gen: u64) {
    let mut st = state.lock().await;
    if st.attached_gen == Some(my_gen) {
        st.attached_gen = None;
        st.detached_since = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_mh_session_inside_app_bundle_paths_with_spaces() {
        assert!(comm_is_mh_session("mh-session\n"));
        assert!(comm_is_mh_session(
            "/Applications/Mango Harness.app/Contents/Helpers/mh-session\n"
        ));
        assert!(!comm_is_mh_session("/bin/sh\n"));
        assert!(!comm_is_mh_session(""));
    }
}
