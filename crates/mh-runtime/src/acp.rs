use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use rustix::process::{Pid, Signal, kill_process, kill_process_group};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::lock;
use crate::rules::{Guard, Rules, Verdict};
use crate::slack::tool_name;

const PROTOCOL_VERSION: u64 = 1;
const METHOD_NOT_FOUND: i64 = -32601;
const AUTH_REQUIRED: i64 = -32000;
const STDERR_TAIL: usize = 16 * 1024;
pub(crate) const ASK: &str = "session/request_permission";

#[derive(Clone, Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("no se pudo iniciar el proveedor {0}")]
    Spawn(String),
    #[error("el proveedor se detuvo antes de terminar")]
    Stopped,
    #[error("el proveedor pide iniciar sesión en su propia CLI")]
    SignIn,
    #[error("el proveedor rechazó la petición: {message}")]
    Refused { code: i64, message: String },
    #[error("el proveedor terminó antes de tiempo: {0}")]
    EndedEarly(&'static str),
    #[error("the turn ended when the Slack safety rules rejected {0}")]
    Rejected(String),
    #[error("{0}")]
    Setup(String),
}

impl ProviderError {
    pub fn visible(&self) -> String {
        let text = self.to_string();
        if text.to_ascii_lowercase().contains("acp") {
            tracing::warn!(error = %text, "provider error with internal wording");
            return "el proveedor devolvió un error".to_owned();
        }
        text
    }
}

pub(crate) struct Launch {
    pub provider: String,
    pub command: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
    pub rules: Rules,
}

pub(crate) struct Notice {
    pub method: String,
    pub params: Value,
}

impl Notice {
    fn new(method: &str, params: &Value) -> Self {
        Self {
            method: method.to_owned(),
            params: params.clone(),
        }
    }
}

type Reply = oneshot::Sender<Result<Value, ProviderError>>;
pub(crate) type Response = oneshot::Receiver<Result<Value, ProviderError>>;

type Pending = Mutex<HashMap<u64, Reply>>;

pub(crate) struct Connection {
    outgoing: mpsc::UnboundedSender<Value>,
    pending: Arc<Pending>,
    closed: CancellationToken,
    next_id: AtomicU64,
    group: Option<Pid>,
    _child: Child,
}

impl Connection {
    pub(crate) fn spawn(
        launch: &Launch,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Notice>), ProviderError> {
        let program = launch.command.first().cloned().unwrap_or_default();
        let failed = |reason: String| {
            tracing::error!(%program, %reason, "provider did not start");
            ProviderError::Spawn(launch.provider.clone())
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
                outgoing,
                pending,
                closed,
                next_id: AtomicU64::new(1),
                group,
                _child: child,
            },
            received,
        ))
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

    pub(crate) async fn request(
        &self,
        method: &str,
        params: Value,
    ) -> Result<Value, ProviderError> {
        let response = self.start(method, params)?;
        response.await.unwrap_or(Err(ProviderError::Stopped))
    }

    pub(crate) fn start(&self, method: &str, params: Value) -> Result<Response, ProviderError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (reply, response) = oneshot::channel();
        {
            let mut pending = lock(&self.pending);
            if self.is_stopped() {
                return Err(ProviderError::Stopped);
            }
            pending.insert(id, reply);
        }
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        if self.outgoing.send(message).is_err() {
            return Err(ProviderError::Stopped);
        }
        Ok(response)
    }

    pub(crate) fn notify(&self, method: &str, params: Value) {
        let message = json!({ "jsonrpc": "2.0", "method": method, "params": params });
        if self.outgoing.send(message).is_err() {
            tracing::warn!(method, "provider stopped before a notification");
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let Some(group) = self.group else {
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
    }
}

fn running_processes() -> std::io::Result<String> {
    let listed = std::process::Command::new("ps")
        .args(["-A", "-o", "pid=,ppid="])
        .output()?;
    Ok(String::from_utf8_lossy(&listed.stdout).into_owned())
}

fn descendants(root: Pid, listed: &str) -> Vec<Pid> {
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
    let mut tools = HashMap::new();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let method = message["method"].as_str();
        match (message.get("id"), method) {
            (Some(id), Some(method)) => {
                let params = &message["params"];
                let verdict = judge(&guard, &params["toolCall"], &tools);
                let reply = answer(id, method, params, verdict == Verdict::Allowed);
                if outgoing.send(reply).is_err() {
                    break;
                }
                let refused = method == ASK && verdict == Verdict::BreaksSlackRules;
                if refused && notices.send(Notice::new(method, params)).is_err() {
                    break;
                }
            }
            (None, Some(method)) => {
                track_tool(&mut tools, &message["params"]["update"]);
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
    if code == AUTH_REQUIRED {
        return ProviderError::SignIn;
    }
    let message = error["message"].as_str().unwrap_or("error interno");
    let detail = error["data"]
        .as_str()
        .or_else(|| error["data"]["details"].as_str());
    ProviderError::Refused {
        code,
        message: match detail {
            Some(detail) => format!("{message}: {detail}"),
            None => message.to_owned(),
        },
    }
}

fn track_tool(tools: &mut HashMap<String, String>, update: &Value) {
    let Some(id) = update["toolCallId"].as_str() else {
        return;
    };
    if matches!(update["status"].as_str(), Some("completed" | "failed")) {
        tools.remove(id);
    } else if let Some(name) = tool_name(update) {
        tools.entry(id.to_owned()).or_insert(name);
    }
}

fn judge(guard: &Guard, call: &Value, tools: &HashMap<String, String>) -> Verdict {
    let announced = call["toolCallId"].as_str().and_then(|id| tools.get(id));
    guard.judge(call, announced.map(String::as_str))
}

fn answer(id: &Value, method: &str, params: &Value, allowed: bool) -> Value {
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
    use super::*;
    use crate::rules::Permissions;
    use crate::slack::Slack;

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
    fn a_slack_send_is_recognized_from_the_earlier_tool_call() {
        let mut tools = HashMap::new();
        track_tool(
            &mut tools,
            &json!({ "toolCallId": "t", "name": "slack_send_message", "status": "pending" }),
        );
        track_tool(
            &mut tools,
            &json!({ "toolCallId": "t", "title": "Reads", "kind": "other" }),
        );
        let guard = Guard {
            permissions: Permissions::Allow,
            slack: Slack::default(),
        };
        let call = json!({ "toolCallId": "t" });
        assert_eq!(judge(&guard, &call, &tools), Verdict::BreaksSlackRules);
    }

    #[test]
    fn internal_protocol_wording_never_reaches_the_owner() {
        let error = ProviderError::Refused {
            code: 1,
            message: "ACP adapter crashed".to_owned(),
        };
        assert_eq!(error.visible(), "el proveedor devolvió un error");
        assert_eq!(
            ProviderError::Stopped.visible(),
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
            "el proveedor rechazó la petición: Internal error: 502"
        );
    }
}
