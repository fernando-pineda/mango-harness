use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process, kill_process_group};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::error::ProviderError;
use crate::lock;
use crate::rules::{Guard, Rules, Verdict};
use crate::sidecar::{
    self, ClientFrame, MH_SESSION_PROTOCOL, READY_LINE, ServerFrame, SidecarEvent, SidecarRecord,
    SidecarSpec,
};

const PROTOCOL_VERSION: u64 = 1;
const METHOD_NOT_FOUND: i64 = -32601;
const AUTH_REQUIRED: i64 = -32000;
const SIDECAR_STOPPED: i64 = -32099;
pub(crate) const STDERR_TAIL: usize = 16 * 1024;
pub(crate) const ASK: &str = "session/request_permission";
const READY_TIMEOUT: Duration = Duration::from_secs(15);
const DETACH_TIMEOUT: Duration = Duration::from_secs(2);

pub(crate) struct Launch {
    pub provider: String,
    pub label: &'static str,
    pub command: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
    pub rules: Rules,
}

pub(crate) struct Notice {
    pub seq: u64,
    pub method: String,
    pub params: Value,
}

impl Notice {
    fn new(method: &str, params: &Value) -> Self {
        Self {
            seq: 0,
            method: method.to_owned(),
            params: params.clone(),
        }
    }

    fn sequenced(seq: u64, method: String, params: Value) -> Self {
        Self {
            seq,
            method,
            params,
        }
    }
}

type Reply = oneshot::Sender<Result<Value, ProviderError>>;
pub(crate) type Response = oneshot::Receiver<Result<Value, ProviderError>>;

type Pending = Mutex<HashMap<u64, Reply>>;

pub(crate) struct Attached {
    pub connection: Connection,
    pub notices: mpsc::UnboundedReceiver<Notice>,
    pub in_flight_prompt: Option<(u64, Response)>,
    pub session_id: Option<String>,
    pub meta: Value,
    pub alive: bool,
    pub overflowed: bool,
    pub tail_seq: u64,
}

enum Backend {
    Direct {
        outgoing: mpsc::UnboundedSender<Value>,
        group: Option<Pid>,
        child: Child,
    },
    Sidecar {
        outgoing: mpsc::UnboundedSender<ClientFrame>,
        meta_path: PathBuf,
        record: SidecarRecord,
        detached: Arc<AtomicBool>,
        host_detaching: Arc<AtomicBool>,
        detached_ack: Arc<Notify>,
        killed: Arc<AtomicBool>,
    },
}

struct SidecarSpawnGuard {
    child: Option<Child>,
    meta_path: PathBuf,
    socket_path: PathBuf,
}

impl SidecarSpawnGuard {
    fn new(child: Child, meta_path: PathBuf, socket_path: PathBuf) -> Self {
        Self {
            child: Some(child),
            meta_path,
            socket_path,
        }
    }

    fn as_mut(&mut self) -> &mut Child {
        self.child.as_mut().expect("sidecar child still owned")
    }

    fn disarm(mut self) -> Child {
        self.child.take().expect("sidecar child still owned")
    }
}

impl Drop for SidecarSpawnGuard {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        let child_pid = child.id();
        if let Some(rec) = sidecar::read_record(&self.meta_path)
            && Some(rec.pid) == child_pid
        {
            let _ = sidecar::kill_sidecar_record(Some(&self.meta_path), rec);
            let _ = child.try_wait();
            sidecar::remove_socket_and_empty_dir(&self.socket_path);
            return;
        }
        if !matches!(child.try_wait(), Ok(Some(_))) {
            if let Some(pid) = child_pid
                .and_then(|id| i32::try_from(id).ok())
                .and_then(Pid::from_raw)
            {
                // Snapshot descendants before SIGKILLing mh-session so any provider spawned
                // in its own process group before sidecar.json was written is also killed.
                let children = running_processes()
                    .map(|listed| descendants(pid, &listed))
                    .unwrap_or_default();
                let _ = kill_process_group(pid, Signal::KILL);
                let _ = kill_process(pid, Signal::KILL);
                for desc in children {
                    let _ = kill_process_group(desc, Signal::KILL);
                    let _ = kill_process(desc, Signal::KILL);
                }
                sidecar::reap_briefly(pid);
            } else {
                let _ = child.start_kill();
            }
            let _ = child.try_wait();
        }
        sidecar::remove_socket_and_empty_dir(&self.socket_path);
    }
}

pub(crate) struct Connection {
    backend: Backend,
    pending: Arc<Pending>,
    closed: CancellationToken,
    next_id: AtomicU64,
    last_response_seq: Arc<AtomicU64>,
}

impl Connection {
    pub(crate) fn spawn_direct(
        launch: &Launch,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Notice>), ProviderError> {
        let program = launch.command.first().cloned().unwrap_or_default();
        let failed = |reason: String| {
            tracing::error!(%program, %reason, "provider did not start");
            ProviderError::Spawn(launch.label)
        };
        let mut child = Command::new(&program)
            .args(launch.command.iter().skip(1))
            .env_clear()
            .envs(launch.env.iter().cloned())
            .current_dir(&launch.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| failed(error.to_string()))?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(failed("missing standard streams".to_owned()));
        };
        let group = child.id().and_then(|id| Pid::from_raw(id.cast_signed()));
        let (outgoing, to_agent) = mpsc::unbounded_channel();
        let (notices, received) = mpsc::unbounded_channel();
        let pending = Arc::new(Pending::default());
        let closed = CancellationToken::new();
        let tail = Arc::new(Mutex::new(VecDeque::new()));
        tokio::spawn(write_lines(stdin, to_agent));
        tokio::spawn(keep_tail(stderr, tail.clone()));
        tokio::spawn(read_lines(
            stdout,
            outgoing.clone(),
            notices,
            pending.clone(),
            closed.clone(),
            tail,
            launch.rules.guard.clone(),
        ));
        Ok((
            Self {
                backend: Backend::Direct {
                    outgoing,
                    group,
                    child,
                },
                pending,
                closed,
                next_id: AtomicU64::new(1),
                last_response_seq: Arc::new(AtomicU64::new(0)),
            },
            received,
        ))
    }

    pub(crate) async fn spawn_sidecar(
        launch: &Launch,
        sidecar_bin: &Path,
        data_dir: &Path,
        key: &str,
        host_detaching: Arc<AtomicBool>,
        watchdog: Option<Duration>,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Notice>), ProviderError> {
        let failed = |reason: String| {
            tracing::error!(key, %reason, "session sidecar did not start");
            ProviderError::Spawn(launch.label)
        };
        let meta_path = sidecar::meta_path(data_dir, key);
        let socket_path = sidecar::socket_path(data_dir, key);
        // Tear down any previous sidecar asynchronously without delaying the fresh spawn;
        // each instance uses a unique socket nonce and only unlinks its own sidecar.json.
        if let Some(old) = sidecar::read_record(&meta_path) {
            tokio::task::spawn_blocking(move || sidecar::kill_sidecar_record(None, old));
        }
        let spec = SidecarSpec {
            protocol: MH_SESSION_PROTOCOL,
            key: key.to_owned(),
            provider: launch.provider.clone(),
            label: launch.label.to_owned(),
            command: launch.command.clone(),
            env: launch.env.clone(),
            cwd: launch.cwd.clone(),
            guard: launch.rules.guard.clone(),
            socket_path: socket_path.clone(),
            meta_path: meta_path.clone(),
            detached_idle_secs: 3_600,
            watchdog_ms: watchdog.map_or(sidecar::DEFAULT_WATCHDOG_MS, |d| {
                d.as_millis().min(60_000) as u64
            }),
        };
        let encoded = serde_json::to_vec(&spec).map_err(|e| failed(e.to_string()))?;
        let child = Command::new(sidecar_bin)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0)
            .kill_on_drop(false)
            .spawn()
            .map_err(|e| failed(e.to_string()))?;
        let mut guard = SidecarSpawnGuard::new(child, meta_path.clone(), socket_path);
        let (Some(mut stdin), Some(stdout)) =
            (guard.as_mut().stdin.take(), guard.as_mut().stdout.take())
        else {
            return Err(failed("sidecar missing stdio pipes".to_owned()));
        };
        if let Err(e) = stdin.write_all(&encoded).await {
            drop(stdin);
            return Err(failed(format!("cannot write sidecar spec: {e}")));
        }
        drop(stdin);
        let mut lines = BufReader::new(stdout).lines();
        let ready = match tokio::time::timeout(READY_TIMEOUT, lines.next_line()).await {
            Ok(Ok(line)) => line,
            Ok(Err(e)) => {
                return Err(failed(format!("cannot read sidecar ready line: {e}")));
            }
            Err(_) => {
                return Err(failed("sidecar did not report ready in time".to_owned()));
            }
        };
        if ready.as_deref().map(str::trim) != Some(READY_LINE) {
            return Err(failed(format!("unexpected sidecar ready line: {ready:?}")));
        }
        let attached = match Self::attach(&meta_path, 0, None, host_detaching).await {
            Ok(attached) => attached,
            Err(_) => {
                return Err(failed("cannot connect to spawned sidecar".to_owned()));
            }
        };
        let mut child = guard.disarm();
        // Reap the sidecar if it exits while this daemon is still running.
        tokio::spawn(async move {
            let _ = child.wait().await;
        });
        Ok((attached.connection, attached.notices))
    }

    pub(crate) async fn attach(
        meta_path: &Path,
        last_seq: u64,
        expected_prompt_id: Option<u64>,
        host_detaching: Arc<AtomicBool>,
    ) -> Result<Attached, ProviderError> {
        let record = sidecar::read_record(meta_path).ok_or(ProviderError::Stopped)?;
        let pid = record.pid;
        let alive_sidecar = tokio::task::spawn_blocking(move || sidecar::is_mh_session_pid(pid))
            .await
            .unwrap_or(false);
        if record.protocol != MH_SESSION_PROTOCOL || !alive_sidecar {
            sidecar::remove_record_files(meta_path, Some(&record.socket_path));
            return Err(ProviderError::Stopped);
        }
        let stream = UnixStream::connect(&record.socket_path)
            .await
            .map_err(|_| ProviderError::Stopped)?;
        let (read_half, mut write_half) = stream.into_split();
        let hello = serde_json::to_string(&ClientFrame::Hello {
            protocol: MH_SESSION_PROTOCOL,
            last_seq,
        })
        .map_err(|_| ProviderError::Stopped)?;
        write_half
            .write_all(hello.as_bytes())
            .await
            .map_err(|_| ProviderError::Stopped)?;
        write_half
            .write_all(b"\n")
            .await
            .map_err(|_| ProviderError::Stopped)?;
        write_half
            .flush()
            .await
            .map_err(|_| ProviderError::Stopped)?;

        let mut lines = BufReader::new(read_half).lines();
        let first = tokio::time::timeout(Duration::from_secs(5), lines.next_line())
            .await
            .map_err(|_| ProviderError::Stopped)?
            .map_err(|_| ProviderError::Stopped)?
            .ok_or(ProviderError::Stopped)?;
        let ServerFrame::Welcome {
            protocol,
            alive,
            head_seq: _,
            tail_seq,
            overflowed,
            in_flight,
            pinned_response_ids,
            next_client_id,
            session_id,
            meta,
            ..
        } = serde_json::from_str::<ServerFrame>(&first).map_err(|_| ProviderError::Stopped)?
        else {
            return Err(ProviderError::Stopped);
        };
        if protocol != MH_SESSION_PROTOCOL {
            return Err(ProviderError::Stopped);
        }

        let (outgoing, to_sidecar) = mpsc::unbounded_channel();
        let (notices, received) = mpsc::unbounded_channel();
        let pending = Arc::new(Pending::default());
        let closed = CancellationToken::new();
        let detached = Arc::new(AtomicBool::new(false));
        let detached_ack = Arc::new(Notify::new());
        let last_response_seq = Arc::new(AtomicU64::new(last_seq));

        let in_flight_prompt = match expected_prompt_id {
            Some(pid) if in_flight.contains(&pid) || pinned_response_ids.contains(&pid) => {
                let (tx, rx) = oneshot::channel();
                lock(&pending).insert(pid, tx);
                Some((pid, rx))
            }
            _ => None,
        };

        tokio::spawn(write_sidecar_frames(write_half, to_sidecar));
        tokio::spawn(read_sidecar_frames(
            lines,
            notices,
            pending.clone(),
            closed.clone(),
            detached_ack.clone(),
            last_response_seq.clone(),
        ));

        let connection = Self {
            backend: Backend::Sidecar {
                outgoing,
                meta_path: meta_path.to_path_buf(),
                record,
                detached,
                host_detaching,
                detached_ack,
                killed: Arc::new(AtomicBool::new(false)),
            },
            pending,
            closed,
            next_id: AtomicU64::new(next_client_id.max(1)),
            last_response_seq,
        };
        Ok(Attached {
            connection,
            notices: received,
            in_flight_prompt,
            session_id,
            meta,
            alive,
            overflowed,
            tail_seq,
        })
    }

    pub(crate) async fn initialize(&self) -> Result<Value, ProviderError> {
        self.request(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "clientCapabilities": {
                    "fs": { "readTextFile": false, "writeTextFile": false },
                    "terminal": false,
                    "session": { "compaction": {} },
                    "subagents": {},
                    "_meta": { "opencode/child-session-updates": true },
                },
                "clientInfo": { "name": "mango-harness", "version": env!("CARGO_PKG_VERSION") },
            }),
        )
        .await
    }

    pub(crate) fn is_stopped(&self) -> bool {
        self.closed.is_cancelled()
    }

    pub(crate) async fn closed(&self) {
        self.closed.cancelled().await;
    }

    pub(crate) fn last_response_seq(&self) -> u64 {
        self.last_response_seq.load(Ordering::Acquire)
    }

    pub(crate) fn set_session_meta(&self, session_id: Option<String>, meta: Value) {
        if let Backend::Sidecar { outgoing, .. } = &self.backend {
            let _ = outgoing.send(ClientFrame::SetSessionMeta { session_id, meta });
        }
    }

    pub(crate) fn ack(&self, seq: u64) {
        if seq == 0 {
            return;
        }
        if let Backend::Sidecar { outgoing, .. } = &self.backend {
            let _ = outgoing.send(ClientFrame::Ack { seq });
        }
    }

    pub(crate) async fn detach(&self) {
        if let Backend::Sidecar {
            outgoing,
            detached,
            detached_ack,
            ..
        } = &self.backend
        {
            detached.store(true, Ordering::Release);
            let notified = detached_ack.notified();
            tokio::pin!(notified);
            let _ = outgoing.send(ClientFrame::Detach);
            let _ = tokio::time::timeout(DETACH_TIMEOUT, async {
                tokio::select! {
                    () = &mut notified => {}
                    () = self.closed.cancelled() => {}
                }
            })
            .await;
        }
    }

    pub(crate) async fn request(
        &self,
        method: &str,
        params: Value,
    ) -> Result<Value, ProviderError> {
        let (_, response) = self.start_tracked(method, params)?;
        response.await.unwrap_or(Err(ProviderError::Stopped))
    }

    pub(crate) fn start_tracked(
        &self,
        method: &str,
        params: Value,
    ) -> Result<(u64, Response), ProviderError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (reply, response) = oneshot::channel();
        {
            let mut pending = lock(&self.pending);
            if self.is_stopped() {
                return Err(ProviderError::Stopped);
            }
            pending.insert(id, reply);
        }
        let sent = match &self.backend {
            Backend::Direct { outgoing, .. } => outgoing
                .send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
                .is_ok(),
            Backend::Sidecar { outgoing, .. } => outgoing
                .send(ClientFrame::Request {
                    id,
                    method: method.to_owned(),
                    params,
                })
                .is_ok(),
        };
        if !sent {
            lock(&self.pending).remove(&id);
            return Err(ProviderError::Stopped);
        }
        Ok((id, response))
    }

    pub(crate) fn notify(&self, method: &str, params: Value) {
        let sent = match &self.backend {
            Backend::Direct { outgoing, .. } => outgoing
                .send(json!({ "jsonrpc": "2.0", "method": method, "params": params }))
                .is_ok(),
            Backend::Sidecar { outgoing, .. } => outgoing
                .send(ClientFrame::Notify {
                    method: method.to_owned(),
                    params,
                })
                .is_ok(),
        };
        if !sent {
            tracing::warn!(method, "provider stopped before a notification");
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        match &mut self.backend {
            Backend::Direct { group, child, .. } => {
                let Some(group) = *group else {
                    let _ = child.start_kill();
                    let _ = child.try_wait();
                    return;
                };
                let tools = running_processes()
                    .map(|listed| descendants(group, &listed))
                    .unwrap_or_else(|error| {
                        tracing::warn!(%error, "cannot list the processes of a provider");
                        Vec::new()
                    });
                let killed = std::iter::once(kill_process_group(group, Signal::KILL))
                    .chain(tools.into_iter().map(|pid| kill_process(pid, Signal::KILL)));
                for error in killed.filter_map(Result::err) {
                    if error != rustix::io::Errno::SRCH {
                        tracing::warn!(%error, "cannot stop a provider process");
                    }
                }
                let _ = child.start_kill();
                sidecar::reap_briefly(group);
                let _ = child.try_wait();
            }
            Backend::Sidecar {
                meta_path,
                record,
                detached,
                host_detaching,
                killed,
                ..
            } => {
                if detached.load(Ordering::Acquire) || host_detaching.load(Ordering::Acquire) {
                    return;
                }
                if killed.swap(true, Ordering::AcqRel) {
                    return;
                }
                let _ = sidecar::kill_sidecar_record(Some(meta_path), record.clone());
            }
        }
    }
}

pub(crate) fn running_processes() -> std::io::Result<String> {
    let listed = std::process::Command::new("ps")
        .args(["-A", "-o", "pid=,ppid="])
        .output()?;
    Ok(String::from_utf8_lossy(&listed.stdout).into_owned())
}

pub(crate) fn descendants(root: Pid, listed: &str) -> Vec<Pid> {
    let mut children: HashMap<Pid, Vec<Pid>> = HashMap::new();
    for line in listed.lines() {
        let mut ids = line
            .split_whitespace()
            .filter_map(|id| id.parse().ok().and_then(Pid::from_raw));
        if let (Some(pid), Some(parent)) = (ids.next(), ids.next()) {
            children.entry(parent).or_default().push(pid);
        }
    }
    let mut found = Vec::new();
    let mut parents = vec![root];
    while let Some(parent) = parents.pop() {
        let own = children.remove(&parent).unwrap_or_default();
        parents.extend(&own);
        found.extend(own);
    }
    found
}

async fn write_lines(mut stdin: ChildStdin, mut to_agent: mpsc::UnboundedReceiver<Value>) {
    while let Some(message) = to_agent.recv().await {
        let mut line = message.to_string();
        line.push('\n');
        if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
            return;
        }
    }
}

async fn keep_tail(stderr: impl AsyncRead + Unpin, tail: Arc<Mutex<VecDeque<u8>>>) {
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let mut tail = lock(&tail);
        tail.extend(line.bytes().chain(*b"\n"));
        let excess = tail.len().saturating_sub(STDERR_TAIL);
        tail.drain(..excess);
    }
}

async fn read_lines(
    stdout: impl AsyncRead + Unpin,
    outgoing: mpsc::UnboundedSender<Value>,
    notices: mpsc::UnboundedSender<Notice>,
    pending: Arc<Pending>,
    closed: CancellationToken,
    tail: Arc<Mutex<VecDeque<u8>>>,
    guard: Guard,
) {
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let method = message["method"].as_str();
        match (message.get("id"), method) {
            (Some(id), Some(method)) => {
                let params = &message["params"];
                let verdict = guard.judge();
                let reply = answer(id, method, params, verdict == Verdict::Allowed);
                if outgoing.send(reply).is_err() {
                    break;
                }
            }
            (None, Some(method)) => {
                if notices
                    .send(Notice::new(method, &message["params"]))
                    .is_err()
                {
                    break;
                }
            }
            (Some(id), None) => complete(&pending, id, &message),
            (None, None) => {}
        }
    }
    let tail: Vec<u8> = lock(&tail).iter().copied().collect();
    tracing::debug!(stderr = %String::from_utf8_lossy(&tail), "provider closed its output");
    let mut pending = lock(&pending);
    closed.cancel();
    for (_, reply) in pending.drain() {
        let _ = reply.send(Err(ProviderError::Stopped));
    }
}

async fn write_sidecar_frames(
    mut writer: tokio::net::unix::OwnedWriteHalf,
    mut rx: mpsc::UnboundedReceiver<ClientFrame>,
) {
    while let Some(frame) = rx.recv().await {
        let Ok(mut line) = serde_json::to_string(&frame) else {
            continue;
        };
        line.push('\n');
        if writer.write_all(line.as_bytes()).await.is_err() || writer.flush().await.is_err() {
            return;
        }
    }
}

async fn read_sidecar_frames(
    mut lines: tokio::io::Lines<BufReader<tokio::net::unix::OwnedReadHalf>>,
    notices: mpsc::UnboundedSender<Notice>,
    pending: Arc<Pending>,
    closed: CancellationToken,
    detached_ack: Arc<Notify>,
    last_response_seq: Arc<AtomicU64>,
) {
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(frame) = serde_json::from_str::<ServerFrame>(&line) else {
            continue;
        };
        match frame {
            ServerFrame::Event { seq, event } => match event {
                SidecarEvent::Notice { method, params } => {
                    if notices
                        .send(Notice::sequenced(seq, method, params))
                        .is_err()
                    {
                        break;
                    }
                }
                SidecarEvent::Response { id, result, error } => {
                    last_response_seq.fetch_max(seq, Ordering::Release);
                    if let Some(reply) = lock(&pending).remove(&id) {
                        let outcome = match error {
                            Some(err) => Err(refusal(&err)),
                            None => Ok(result.unwrap_or(Value::Null)),
                        };
                        let _ = reply.send(outcome);
                    }
                }
                SidecarEvent::Exited { stderr_tail, .. } => {
                    tracing::debug!(stderr = %stderr_tail, "sidecar provider closed its output");
                    break;
                }
            },
            ServerFrame::Detached => {
                detached_ack.notify_waiters();
                return;
            }
            ServerFrame::Welcome { .. } | ServerFrame::Status(_) => {}
        }
    }
    let mut pending = lock(&pending);
    closed.cancel();
    for (_, reply) in pending.drain() {
        let _ = reply.send(Err(ProviderError::Stopped));
    }
}

fn complete(pending: &Pending, id: &Value, message: &Value) {
    let Some(reply) = id.as_u64().and_then(|id| lock(pending).remove(&id)) else {
        return;
    };
    let result = match message.get("error") {
        Some(error) => Err(refusal(error)),
        None => Ok(message["result"].clone()),
    };
    let _ = reply.send(result);
}

fn refusal(error: &Value) -> ProviderError {
    let code = error["code"].as_i64().unwrap_or_default();
    if code == SIDECAR_STOPPED {
        return ProviderError::Stopped;
    }
    if code == AUTH_REQUIRED {
        return ProviderError::SignIn;
    }
    let detail = error["data"]
        .as_str()
        .or_else(|| error["data"]["details"].as_str());
    let said: Vec<_> = error["message"]
        .as_str()
        .into_iter()
        .chain(detail)
        .collect();
    ProviderError::Refused {
        code,
        message: said.join(": "),
    }
}

pub(crate) fn answer(id: &Value, method: &str, params: &Value, allowed: bool) -> Value {
    if method != ASK {
        return json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": METHOD_NOT_FOUND, "message": format!("Method not found: {method}") },
        });
    }
    let wanted: &[&str] = if allowed {
        &["allow_once", "allow_always"]
    } else {
        &["reject_once", "reject_always"]
    };
    let options = params["options"].as_array().map_or(&[][..], Vec::as_slice);
    let option = wanted
        .iter()
        .find_map(|kind| options.iter().find(|option| option["kind"] == *kind));
    let outcome = match option {
        Some(option) => json!({ "outcome": "selected", "optionId": option["optionId"] }),
        None => json!({ "outcome": "cancelled" }),
    };
    json!({ "jsonrpc": "2.0", "id": id, "result": { "outcome": outcome } })
}

#[cfg(test)]
mod tests {
    use mh_i18n::Lang;

    use super::*;
    use crate::rules::Permissions;

    fn pick(allowed: bool, kinds: &[&str]) -> Value {
        let options: Vec<_> = kinds
            .iter()
            .map(|kind| json!({ "optionId": format!("id-{kind}"), "kind": kind }))
            .collect();
        answer(&json!(7), ASK, &json!({ "options": options }), allowed)["result"]["outcome"].take()
    }

    #[test]
    fn a_permission_is_given_or_rejected_for_that_one_call() {
        let kinds = ["reject_once", "allow_always", "allow_once"];
        assert_eq!(pick(true, &kinds)["optionId"], "id-allow_once");
        assert_eq!(pick(false, &kinds)["optionId"], "id-reject_once");
        assert_eq!(pick(true, &["reject_once"])["outcome"], "cancelled");
    }

    #[test]
    fn the_descendants_are_found_at_any_depth_and_nothing_else() {
        let pid = |id| Pid::from_raw(id).unwrap();
        let listed = "  1  0\n 10  1\n 11 10\n 12 11\n 13 10\n 20  1\n 21 20\n";
        let mut found = descendants(pid(10), listed);
        found.sort_by_key(|pid| pid.as_raw_nonzero());
        assert_eq!(found, [pid(11), pid(12), pid(13)]);
        assert!(descendants(pid(21), listed).is_empty());
    }

    #[test]
    fn allow_guard_permits_and_deny_guard_rejects_any_tool() {
        let allow = Guard {
            permissions: Permissions::Allow,
        };
        let deny = Guard {
            permissions: Permissions::Deny,
        };
        assert_eq!(allow.judge(), Verdict::Allowed);
        assert_eq!(deny.judge(), Verdict::Rejected);
    }

    #[test]
    fn internal_protocol_wording_never_reaches_the_owner() {
        let error = ProviderError::Refused {
            code: 1,
            message: "ACP adapter crashed".to_owned(),
        };
        assert_eq!(
            Lang::ALL.map(|lang| error.say(lang)),
            [
                "the provider returned an error",
                "el proveedor devolvió un error"
            ]
        );
        assert_eq!(
            ProviderError::Stopped.say(Lang::En),
            ProviderError::Stopped.to_string()
        );
    }

    #[test]
    fn other_client_methods_are_not_found() {
        let reply = answer(&json!(1), "fs/read_text_file", &Value::Null, true);
        assert_eq!(reply["error"]["code"], METHOD_NOT_FOUND);
    }

    #[test]
    fn a_missing_login_and_a_refusal_with_details_are_told_apart() {
        assert!(matches!(
            refusal(&json!({ "code": -32000, "message": "Authentication required" })),
            ProviderError::SignIn
        ));
        assert_eq!(
            refusal(&json!({ "code": -32603, "message": "Internal error", "data": { "details": "502" } }))
                .to_string(),
            "the provider refused the request: Internal error: 502"
        );
        assert_eq!(
            refusal(&json!({ "code": 1 })).to_string(),
            "the provider returned an error"
        );
    }
}
