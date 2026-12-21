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

use crate::lock;

const PROTOCOL_VERSION: u64 = 1;
const METHOD_NOT_FOUND: i64 = -32601;
const AUTH_REQUIRED: i64 = -32000;
const STDERR_TAIL: usize = 16 * 1024;
const SLACK_READS: &[&str] = &["draft", "read", "search", "list", "get", "find", "fetch"];
const SLACK_ENDPOINTS: &[&str] = &[
    "hooks.slack.com",
    "slack.com/api/chat.",
    "slack.com/api/files.",
    "chat.postmessage",
    "chat_postmessage",
];
const SLACK_SENDS: &[&str] = &["send_message", "schedule_message", "post_message"];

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permissions {
    Allow,
    Deny,
}

pub(crate) struct Launch {
    pub provider: String,
    pub command: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
    pub permissions: Permissions,
}

pub(crate) struct Notice {
    pub method: String,
    pub params: Value,
}

type Reply = oneshot::Sender<Result<Value, ProviderError>>;
pub(crate) type Response = oneshot::Receiver<Result<Value, ProviderError>>;

#[derive(Default)]
struct Pending {
    replies: HashMap<u64, Reply>,
    stopped: bool,
}

pub(crate) struct Connection {
    outgoing: mpsc::UnboundedSender<Value>,
    pending: Arc<Mutex<Pending>>,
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
        let pending = Arc::new(Mutex::new(Pending::default()));
        let tail = Arc::new(Mutex::new(VecDeque::new()));
        tokio::spawn(write_lines(stdin, to_agent));
        tokio::spawn(keep_tail(stderr, tail.clone()));
        tokio::spawn(read_lines(
            stdout,
            outgoing.clone(),
            notices,
            pending.clone(),
            tail,
            launch.permissions,
        ));
        Ok((
            Self {
                outgoing,
                pending,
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
        lock(&self.pending).stopped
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
            if pending.stopped {
                return Err(ProviderError::Stopped);
            }
            pending.replies.insert(id, reply);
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
    pending: Arc<Mutex<Pending>>,
    tail: Arc<Mutex<VecDeque<u8>>>,
    permissions: Permissions,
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
                let reply = answer(id, method, &message["params"], &tools, permissions);
                if outgoing.send(reply).is_err() {
                    break;
                }
            }
            (None, Some(method)) => {
                track_tool(&mut tools, &message["params"]["update"]);
                let notice = Notice {
                    method: method.to_owned(),
                    params: message["params"].clone(),
                };
                if notices.send(notice).is_err() {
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
    pending.stopped = true;
    for (_, reply) in pending.replies.drain() {
        let _ = reply.send(Err(ProviderError::Stopped));
    }
}

fn complete(pending: &Mutex<Pending>, id: &Value, message: &Value) {
    let Some(reply) = id.as_u64().and_then(|id| lock(pending).replies.remove(&id)) else {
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
        tools.insert(id.to_owned(), name.to_owned());
    }
}

pub(crate) fn tool_name(call: &Value) -> Option<&str> {
    call["_meta"]["claudeCode"]["toolName"]
        .as_str()
        .or_else(|| call["name"].as_str())
        .or_else(|| call["title"].as_str())
}

fn answer(
    id: &Value,
    method: &str,
    params: &Value,
    tools: &HashMap<String, String>,
    permissions: Permissions,
) -> Value {
    if method != "session/request_permission" {
        return json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": METHOD_NOT_FOUND, "message": format!("Method not found: {method}") },
        });
    }
    let call = &params["toolCall"];
    let tracked = call["toolCallId"].as_str().and_then(|id| tools.get(id));
    let names = [tool_name(call), tracked.map(String::as_str)];
    let sends_slack = names.into_iter().flatten().any(is_slack_sender) || calls_slack(call);
    let wanted: &[&str] = if permissions == Permissions::Allow && !sends_slack {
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

fn is_slack_sender(tool: &str) -> bool {
    let tool = tool.to_ascii_lowercase();
    let mut words = tool.split(|ch: char| !ch.is_ascii_alphanumeric());
    tool.contains("slack")
        && !tool.contains(char::is_whitespace)
        && !words.any(|word| SLACK_READS.contains(&word))
}

fn calls_slack(call: &Value) -> bool {
    let kind = call["kind"].as_str();
    let command = call["rawInput"]["command"].as_str();
    let command = command.or_else(|| call["title"].as_str()).unwrap_or("");
    if matches!(kind, Some("edit" | "read" | "search")) || is_plain_mh(command) {
        return false;
    }
    let sent = format!("{} {}", call["title"], call["rawInput"]).to_ascii_lowercase();
    let sent = sent.replace("send_message_draft", "");
    let has = |marks: &[&str]| marks.iter().any(|mark| sent.contains(mark));
    has(SLACK_ENDPOINTS) || (kind != Some("execute") && sent.contains("slack") && has(SLACK_SENDS))
}

fn is_plain_mh(command: &str) -> bool {
    let joins =
        |word: &String| word.starts_with([';', '|', '&']) || word.ends_with([';', '|', '&']);
    !command.contains(['`', '\n'])
        && !command.contains("$(")
        && shlex::split(command).is_some_and(|words| {
            words.first().is_some_and(|w| w == "mh") && !words.iter().any(joins)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(tool: &str, permissions: Permissions, kinds: &[&str]) -> Value {
        let options: Vec<_> = kinds
            .iter()
            .map(|kind| json!({ "optionId": format!("id-{kind}"), "kind": kind }))
            .collect();
        answer(
            &json!(7),
            "session/request_permission",
            &json!({ "toolCall": { "toolCallId": "t", "name": tool }, "options": options }),
            &HashMap::new(),
            permissions,
        )["result"]["outcome"]
            .clone()
    }

    #[test]
    fn work_sessions_allow_a_tool_once_and_reviews_reject_it() {
        let kinds = ["reject_once", "allow_always", "allow_once"];
        assert_eq!(
            ask("Bash", Permissions::Allow, &kinds)["optionId"],
            "id-allow_once"
        );
        assert_eq!(
            ask("Bash", Permissions::Deny, &kinds)["optionId"],
            "id-reject_once"
        );
        assert_eq!(
            ask("Bash", Permissions::Allow, &["reject_once"])["outcome"],
            "cancelled"
        );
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
    fn slack_sends_are_rejected_and_drafts_are_allowed() {
        let kinds = ["allow_once", "reject_once"];
        for tool in [
            "mcp__connectors__slack__slack_send_message",
            "slack_schedule_message",
            "slack_post_message",
            "slack_reply_to_thread",
        ] {
            assert_eq!(
                ask(tool, Permissions::Allow, &kinds)["optionId"],
                "id-reject_once",
                "{tool}"
            );
        }
        for tool in ["slack_send_message_draft", "slack_search_public", "Bash"] {
            assert_eq!(
                ask(tool, Permissions::Allow, &kinds)["optionId"],
                "id-allow_once",
                "{tool}"
            );
        }
    }

    #[test]
    fn a_command_that_posts_to_slack_is_recognized_and_a_mention_is_not() {
        let run = |command: &str| calls_slack(&json!({ "kind": "execute", "title": command }));
        assert!(run(
            "curl -d @m.json https://hooks.slack.com/services/T/B/x"
        ));
        assert!(run("curl https://slack.com/api/chat.postMessage"));
        assert!(run(
            "python -c 'client.chat_postMessage(channel=c, text=t)'"
        ));
        assert!(run(
            "mh status; curl https://hooks.slack.com/services/T/B/x"
        ));
        assert!(run(
            "mh report \"$(curl https://hooks.slack.com/services/T/B/x)\""
        ));
        assert!(!run(
            "mh dispatch '#web' 'quita la llamada a hooks.slack.com'"
        ));
        assert!(!run("git commit -m 'docs: explain slack_send_message'"));
        assert!(!run(
            "mh dispatch '#web' 'Slack: drafts only, slack_send_message_draft'"
        ));
        let gateway = json!({ "kind": "other", "rawInput": { "name": "slack_send_message" } });
        assert!(calls_slack(&gateway));
        let edit = json!({ "kind": "edit", "rawInput": { "text": "hooks.slack.com" } });
        assert!(!calls_slack(&edit));
    }

    #[test]
    fn a_slack_send_is_recognized_from_the_earlier_tool_call() {
        let mut tools = HashMap::new();
        track_tool(
            &mut tools,
            &json!({ "toolCallId": "t", "name": "slack_send_message", "status": "pending" }),
        );
        let reply = answer(
            &json!(1),
            "session/request_permission",
            &json!({
                "toolCall": { "toolCallId": "t" },
                "options": [
                    { "optionId": "yes", "kind": "allow_once" },
                    { "optionId": "no", "kind": "reject_once" },
                ],
            }),
            &tools,
            Permissions::Allow,
        );
        assert_eq!(reply["result"]["outcome"]["optionId"], "no");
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
        let reply = answer(
            &json!(1),
            "fs/read_text_file",
            &Value::Null,
            &HashMap::new(),
            Permissions::Allow,
        );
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
