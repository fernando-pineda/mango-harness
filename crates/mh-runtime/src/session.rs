use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use mh_protocol::agents::{PlanStep, PlanStepStatus};
use mh_protocol::chat::{ActivityKind, ChiefActivity};
use mh_protocol::history::{MAX_TOOL_OUTPUT_CHARS, ToolCallStatus};
use mh_protocol::providers::{
    CANONICAL_EFFORT_ORDER, ProviderCommand, canonical_effort_rank, normalize_efforts,
    split_effort_suffix,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc, watch};
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;

use crate::acp::{ASK, Attached, Connection, Launch, Notice, Response};
use crate::context::truncate;
use crate::error::{Early, ProviderError};
use crate::host::{Options, Server, kind};
use crate::opencode;
use crate::slack::tool_name;

const CANCEL_GRACE: Duration = Duration::from_secs(3);
const QUOTA_LIMIT: Duration = Duration::from_secs(45);
const DELETE_LIMIT: Duration = Duration::from_secs(10);
const FAILURE_CHARS: usize = 400;
const SUBAGENT_TITLE_CHARS: usize = 96;
const COMMAND_DESC_CHARS: usize = 160;
const COMMAND_HINT_CHARS: usize = 80;
const BLOCKED_COMMANDS: &[&str] = &[
    "archive",
    "attach",
    "auth",
    "autocompact",
    "checkout",
    "clear",
    "close",
    "config",
    "connect",
    "continue",
    "delete",
    "detach",
    "disconnect",
    "effort",
    "engine",
    "exit",
    "fork",
    "hand-off",
    "handoff",
    "history",
    "kill",
    "load",
    "login",
    "logout",
    "mcp",
    "mode",
    "model",
    "new",
    "plugin",
    "quit",
    "remote-control",
    "rename",
    "reset",
    "restart",
    "restore",
    "resume",
    "rewind",
    "send-to-project",
    "session",
    "sessions",
    "stop",
    "switch",
    "teleport",
    "thought",
    "transcript",
    "update-config",
];
const BLOCKED_COMMAND_PARTS: &[&str] = &[
    "auth", "clear", "engine", "fork", "load", "login", "logout", "mode", "rename", "reset",
    "resume", "rewind", "session", "sessions", "switch", "thought",
];
const OWN_MESSAGE: &str = "_claude/sdkMessage";
const OPENCODE_CHILD_UPDATE: &str = "opencode/session/child_update";
const SPONTANEOUS_DRAIN_GRACE: Duration = Duration::from_millis(250);
const SEEN_MSG_CAP: usize = 64;
const DB_DELIVERED_CAP: usize = 128;
const NOTICE: &str = "\n\n> ";
const LIGHT: &[&str] = &["nano", "lite", "mini", "haiku", "flash", "small", "low"];

pub(crate) struct SidecarConfig<'a> {
    pub binary: &'a Path,
    pub data_dir: &'a Path,
    pub key: &'a str,
    pub host_detaching: Arc<AtomicBool>,
    pub watchdog: Option<Duration>,
}

pub(crate) struct Setup<'a> {
    pub launch: Launch,
    pub system: &'a str,
    pub model: Wish<'a>,
    pub effort: &'a str,
    pub servers: Vec<Server>,
    pub resume: Option<&'a str>,
    pub limit: Duration,
    pub sidecar: Option<SidecarConfig<'a>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct ActivitySnapshot {
    working: bool,
    speaking: bool,
    uses_sdk_state: bool,
    spontaneous_turn: bool,
    tasks: Vec<Task>,
    failure: Option<String>,
    refused: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct SessionMeta {
    session_id: Option<String>,
    is_opencode: bool,
    system_delivered: bool,
    model: Option<String>,
    #[serde(default)]
    model_key: Option<String>,
    models: Vec<String>,
    model_names: BTreeMap<String, String>,
    effort: Option<String>,
    efforts: Vec<String>,
    #[serde(default)]
    effort_known: bool,
    commands: Vec<ProviderCommand>,
    audio: bool,
    image: bool,
    quota: bool,
    context: Option<(u64, u64)>,
    compacted: bool,
    delete: bool,
    activity: ActivitySnapshot,
    subagents: Subagents,
    need: Value,
}

struct ModelProbe {
    config: String,
    use_option: bool,
    targets: Vec<(String, String)>,
}

pub(crate) struct Session {
    connection: Connection,
    notices: mpsc::UnboundedReceiver<Notice>,
    held: VecDeque<Notice>,
    activity: Activity,
    subagents: Subagents,
    seen_message_ids: Vec<String>,
    db_delivered_order: VecDeque<String>,
    db_delivered_ids: HashSet<String>,
    last_seq: u64,
    pub id: String,
    pub is_opencode: bool,
    pub resumed: bool,
    pub system_delivered: bool,
    pub model: Option<String>,
    pub model_key: Option<String>,
    pub models: Vec<String>,
    pub model_names: BTreeMap<String, String>,
    pub effort: Option<String>,
    pub efforts: Vec<String>,
    pub effort_known: bool,
    pub model_efforts: BTreeMap<String, Vec<String>>,
    probe_models: Option<ModelProbe>,
    pub commands: Vec<ProviderCommand>,
    pub audio: bool,
    pub image: bool,
    pub quota: bool,
    pub context: Option<(u64, u64)>,
    pub compacted: bool,
    delete: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Subagents {
    real: HashSet<String>,
    real_active: Vec<RealSubagent>,
    aliases: HashMap<String, String>,
    synthetic: Vec<SyntheticSubagent>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SyntheticSubagent {
    id: String,
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
    async_capable: bool,
    #[serde(default)]
    async_running: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RealSubagent {
    id: String,
    title: Option<String>,
    paired: bool,
}

impl Subagents {
    fn clear_turn(&mut self) {
        self.synthetic.clear();
        self.real_active.clear();
    }

    fn clear_finished_turn(&mut self) {
        self.synthetic.retain(|entry| entry.async_running);
    }

    fn has_active_background(&self) -> bool {
        !self.real_active.is_empty() || self.synthetic.iter().any(|entry| entry.async_running)
    }

    fn active_ids(&self) -> HashSet<String> {
        self.real_active
            .iter()
            .map(|entry| entry.id.clone())
            .chain(
                self.synthetic
                    .iter()
                    .filter(|entry| entry.async_running)
                    .map(|entry| entry.id.clone()),
            )
            .collect()
    }

    fn mark_finished(&mut self, session_id: &str) {
        let id = self
            .aliases
            .get(session_id)
            .cloned()
            .unwrap_or_else(|| session_id.to_owned());
        self.real_active
            .retain(|entry| entry.id != id && entry.id != session_id);
        self.synthetic
            .retain(|entry| entry.id != id && entry.id != session_id);
    }

    fn take_synthetic(&mut self, id: &str) -> bool {
        let Some(pos) = self.synthetic.iter().position(|entry| entry.id == id) else {
            return false;
        };
        self.synthetic.remove(pos);
        true
    }

    fn take_matching_synthetic(&mut self, title: &str) -> Option<String> {
        let norm_full = normalized_title(title);
        let norm_base = normalized_title(strip_opencode_subagent_suffix(title));
        let pos = self.synthetic.iter().position(|entry| {
            (norm_full.is_some() && entry.title == norm_full)
                || (norm_base.is_some()
                    && (entry.description == norm_base || entry.title == norm_base))
        })?;
        Some(self.synthetic.remove(pos).id)
    }

    fn observe_opencode_child(
        &mut self,
        root_session_id: &str,
        params: &Value,
        on: &mut (dyn FnMut(Step<'_>) + Send),
    ) {
        if let Some(root) = params["rootSessionId"].as_str()
            && root != root_session_id
        {
            return;
        }
        let Some(child_id) = params["childSessionId"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
        else {
            return;
        };
        match params["type"].as_str() {
            Some("status") => {
                let title = params["title"].as_str().filter(|s| !s.trim().is_empty());
                let state = opencode_child_state(params["status"].as_str());
                let (id, paired) = if let Some(existing) = self.aliases.get(child_id).cloned() {
                    self.take_synthetic(&existing);
                    (existing, true)
                } else if self.take_synthetic(child_id) {
                    (child_id.to_owned(), true)
                } else if let Some(tool_id) = title.and_then(|t| self.take_matching_synthetic(t)) {
                    self.aliases.insert(child_id.to_owned(), tool_id.clone());
                    (tool_id, true)
                } else {
                    (child_id.to_owned(), false)
                };

                self.real.insert(child_id.to_owned());
                self.real.insert(id.clone());

                let norm_title = title.and_then(normalized_title);
                match state {
                    SubagentState::Done | SubagentState::Failed => {
                        self.real_active.retain(|entry| entry.id != id);
                    }
                    SubagentState::Running | SubagentState::Unchanged => {
                        if let Some(entry) =
                            self.real_active.iter_mut().find(|entry| entry.id == id)
                        {
                            if norm_title.is_some() {
                                entry.title = norm_title;
                            }
                            entry.paired |= paired;
                        } else {
                            self.real_active.push(RealSubagent {
                                id: id.clone(),
                                title: norm_title,
                                paired,
                            });
                        }
                    }
                }

                on(Step::Subagent {
                    id: &id,
                    title,
                    state,
                });
            }
            Some("update") => {
                if !self.real.contains(child_id) && !self.aliases.contains_key(child_id) {
                    self.real.insert(child_id.to_owned());
                }
                self.observe_child_activity(child_id, &params["update"], on);
            }
            _ => {}
        }
    }

    fn observe_real(&mut self, update: &Value, on: &mut (dyn FnMut(Step<'_>) + Send)) {
        let Some(session_id) = update["sessionId"].as_str() else {
            return;
        };
        let title = update["title"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                update["description"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
            });
        let state = subagent_state(&update["state"]);
        let linked_tool = ["toolCallId", "parentToolCallId"]
            .iter()
            .find_map(|key| update[key].as_str())
            .filter(|id| !id.is_empty());

        let (id, mut paired) = if let Some(existing) = self.aliases.get(session_id).cloned() {
            self.take_synthetic(&existing);
            (existing, true)
        } else if self.take_synthetic(session_id) {
            (session_id.to_owned(), true)
        } else if let Some(tool_id) = linked_tool.filter(|id| self.take_synthetic(id)) {
            self.aliases
                .insert(session_id.to_owned(), tool_id.to_owned());
            (tool_id.to_owned(), true)
        } else if let Some(tool_id) = title.and_then(|t| self.take_matching_synthetic(t)) {
            self.aliases.insert(session_id.to_owned(), tool_id.clone());
            (tool_id, true)
        } else {
            (session_id.to_owned(), false)
        };

        self.real.insert(session_id.to_owned());
        self.real.insert(id.clone());
        if let Some(tool_id) = linked_tool {
            self.take_synthetic(tool_id);
            self.real.insert(tool_id.to_owned());
            paired = true;
        }

        let norm_title = title.and_then(normalized_title);
        match state {
            SubagentState::Done | SubagentState::Failed => {
                self.real_active.retain(|entry| entry.id != id);
            }
            SubagentState::Running | SubagentState::Unchanged => {
                if let Some(entry) = self.real_active.iter_mut().find(|entry| entry.id == id) {
                    if norm_title.is_some() {
                        entry.title = norm_title;
                    }
                    entry.paired |= paired;
                } else {
                    self.real_active.push(RealSubagent {
                        id: id.clone(),
                        title: norm_title,
                        paired,
                    });
                }
            }
        }

        on(Step::Subagent {
            id: &id,
            title,
            state,
        });
    }

    fn observe_child_activity(
        &self,
        session_id: &str,
        update: &Value,
        on: &mut (dyn FnMut(Step<'_>) + Send),
    ) {
        if !self.real.contains(session_id) {
            return;
        }
        let id = self
            .aliases
            .get(session_id)
            .map_or(session_id, String::as_str);
        let activity = match update["sessionUpdate"].as_str() {
            Some("agent_thought_chunk") => Some(ChiefActivity {
                kind: ActivityKind::Thinking,
                target: None,
            }),
            Some("tool_call") => describe_tool(update),
            Some("tool_call_update")
                if !matches!(update["status"].as_str(), Some("completed" | "failed")) =>
            {
                describe_tool(update)
            }
            _ => None,
        };
        if let Some(activity) = activity {
            on(Step::SubagentActivity { id, activity });
        }
    }

    fn observe_tool(&mut self, update: &Value, on: &mut (dyn FnMut(Step<'_>) + Send)) {
        let Some(kind) = update["sessionUpdate"].as_str() else {
            return;
        };
        if !matches!(kind, "tool_call" | "tool_call_update") {
            return;
        }
        let Some(id) = update["toolCallId"].as_str().filter(|id| !id.is_empty()) else {
            return;
        };
        if self.real.contains(id) {
            return;
        }
        let tracked =
            self.synthetic.iter().any(|entry| entry.id == id) || self.aliases.contains_key(id);
        if !tracked && !is_subagent_tool(update) {
            return;
        }
        let async_capable = self
            .synthetic
            .iter()
            .find(|entry| entry.id == id)
            .map_or_else(
                || is_subagent_tool(update),
                |entry| entry.async_capable || is_subagent_tool(update),
            );
        let session_id = if async_capable {
            extract_subagent_session_id(update)
        } else {
            None
        };
        let resolved_existing = self.aliases.get(id).cloned().or_else(|| {
            session_id
                .as_ref()
                .and_then(|sid| self.aliases.get(sid).cloned())
        });
        if let Some(existing) = resolved_existing
            && existing != id
        {
            // Resumed subagent call targeting an already-tracked child session.
            // Alias `toolCallId -> existing` so subsequent `tool_call_update` frames
            // update `existing` instead of being dropped or creating a duplicate card.
            if let Some(ref sid) = session_id {
                self.real.insert(sid.clone());
            }
            self.aliases.insert(id.to_owned(), existing.clone());
            self.take_synthetic(id);
            let async_launch = is_async_subagent_launch(update);
            let state = if async_launch {
                SubagentState::Running
            } else {
                tool_subagent_state(kind, update["status"].as_str())
            };
            match state {
                SubagentState::Running => {
                    if !self.real_active.iter().any(|entry| entry.id == existing) {
                        self.real_active.push(RealSubagent {
                            id: existing.clone(),
                            title: None,
                            paired: true,
                        });
                    }
                    on(Step::Subagent {
                        id: &existing,
                        title: None,
                        state: SubagentState::Running,
                    });
                }
                SubagentState::Done | SubagentState::Failed => {
                    self.real_active.retain(|entry| entry.id != existing);
                    self.real.insert(id.to_owned());
                    on(Step::Subagent {
                        id: &existing,
                        title: None,
                        state,
                    });
                }
                SubagentState::Unchanged => {}
            }
            return;
        }

        let title = subagent_title(update, SUBAGENT_TITLE_CHARS);
        let norm = title.as_deref().and_then(normalized_title);
        let description = subagent_description(update, SUBAGENT_TITLE_CHARS)
            .as_deref()
            .and_then(normalized_title);

        // If `child_update` already arrived first with this `session_id` as an unpaired
        // real subagent, pair into it instead of emitting a duplicate card.
        if let Some(ref sid) = session_id
            && let Some(real) = self.real_active.iter_mut().find(|entry| entry.id == *sid)
        {
            if !tracked {
                real.paired = true;
                self.real.insert(id.to_owned());
                return;
            }
            // `tool_call` already emitted `id` earlier; merge `sid` into `id` and remove duplicate.
            self.real_active.retain(|entry| entry.id != *sid);
            self.real_active.push(RealSubagent {
                id: id.to_owned(),
                title: norm.clone(),
                paired: true,
            });
            self.aliases.insert(sid.clone(), id.to_owned());
            self.real.insert(sid.clone());
            self.real.insert(id.to_owned());
            self.take_synthetic(id);
            return;
        }

        if !tracked
            && let Some(real) = self.real_active.iter_mut().find(|entry| {
                !entry.paired
                    && entry.title.as_deref().is_some_and(|raw_title| {
                        let stripped = normalized_title(strip_opencode_subagent_suffix(raw_title));
                        (norm.is_some() && (Some(raw_title) == norm.as_deref() || stripped == norm))
                            || (description.is_some() && stripped == description)
                    })
            })
        {
            real.paired = true;
            self.real.insert(id.to_owned());
            return;
        }
        let async_launch = async_capable && is_async_subagent_launch(update);
        if let Some(conv_id) = session_id {
            self.aliases.insert(conv_id.clone(), id.to_owned());
            self.real.insert(conv_id);
        }
        let state = if async_launch {
            SubagentState::Running
        } else {
            tool_subagent_state(kind, update["status"].as_str())
        };
        match state {
            SubagentState::Done | SubagentState::Failed => {
                self.take_synthetic(id);
            }
            SubagentState::Running | SubagentState::Unchanged => {
                if let Some(entry) = self.synthetic.iter_mut().find(|entry| entry.id == id) {
                    if norm.is_some() {
                        entry.title = norm;
                    }
                    if description.is_some() {
                        entry.description = description;
                    }
                    entry.async_capable |= async_capable;
                    entry.async_running |= async_launch;
                } else {
                    self.synthetic.push(SyntheticSubagent {
                        id: id.to_owned(),
                        title: norm,
                        description,
                        async_capable,
                        async_running: async_launch,
                    });
                }
            }
        }
        on(Step::Subagent {
            id,
            title: title.as_deref(),
            state,
        });
    }
}

#[derive(Debug, Default)]
struct Activity {
    working: bool,
    speaking: bool,
    uses_sdk_state: bool,
    spontaneous_turn: bool,
    active_root_tools: HashSet<String>,
    tasks: Vec<Task>,
    left: Option<Instant>,
    failure: Option<String>,
    refused: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Task {
    id: String,
    command: bool,
    set_aside: bool,
}

impl Activity {
    fn is_over(&self) -> bool {
        !self.working && !self.spontaneous_turn && !self.waits() && self.left.is_none()
    }

    fn waits(&self) -> bool {
        self.tasks.iter().any(|task| !task.set_aside)
    }

    fn waits_only_for_commands(&self) -> bool {
        let mut awaited = self.tasks.iter().filter(|task| !task.set_aside);
        !self.working && self.waits() && awaited.all(|task| task.command)
    }

    fn set_aside(&mut self) {
        for task in &mut self.tasks {
            task.set_aside = true;
        }
    }

    fn take(&mut self, message: &Value) -> Option<Step<'static>> {
        match (message["type"].as_str()?, message["subtype"].as_str()) {
            ("system", Some("session_state_changed")) => {
                self.working = message["state"] != "idle";
                if self.working {
                    self.left = None;
                    return None;
                }
                let answered = !self.refused && std::mem::take(&mut self.speaking);
                answered.then_some(Step::Answered)
            }
            ("system", Some("background_tasks_changed")) => {
                let tasks = message["tasks"].as_array()?.iter();
                let waited = self.waits();
                let before = std::mem::take(&mut self.tasks);
                let task = |task: &Value| {
                    let id = task["task_id"].as_str().unwrap_or_default().to_owned();
                    Task {
                        command: task["task_type"] == "local_bash",
                        set_aside: before.iter().any(|old| old.set_aside && old.id == id),
                        id,
                    }
                };
                self.tasks = tasks.filter(|t| t["ambient"] != true).map(task).collect();
                if waited && !self.waits() && !self.working {
                    self.left = Some(Instant::now());
                }
                let alive = !self.tasks.is_empty();
                (alive == before.is_empty()).then_some(Step::Background(alive))
            }
            ("result", _) if refuses(message) => {
                self.refused = true;
                None
            }
            ("result", _) if message["is_error"] == true => {
                self.speaking = false;
                self.failure = Some(said(message));
                None
            }
            ("result", _) if message["num_turns"] != 0 => {
                self.speaking = false;
                self.failure = None;
                Some(Step::Answered)
            }
            _ => None,
        }
    }
}

fn refuses(result: &Value) -> bool {
    let failed = result["is_error"] == true || result["stop_reason"] == "refusal";
    failed && result["origin"]["kind"] == "human"
}

fn said(result: &Value) -> String {
    let errors = result["errors"].as_array().into_iter().flatten();
    let errors: Vec<_> = result["result"]
        .as_str()
        .into_iter()
        .chain(errors.filter_map(Value::as_str))
        .collect();
    errors.join(", ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wish<'a> {
    Model(&'a str),
    Light(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    Done,
    Open,
    Cancelled,
    Steered,
    Detached { prompt_pending: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ToolCallDraft {
    pub id: String,
    pub kind: ActivityKind,
    pub title: String,
    pub target: Option<String>,
    pub targets: Vec<String>,
    pub detail: Option<String>,
    pub output: Option<String>,
    pub status: ToolCallStatus,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Step<'a> {
    Text {
        message: Option<&'a str>,
        text: &'a str,
        notice: bool,
    },
    Thinking {
        text: &'a str,
    },
    Acted,
    Tool {
        kind: &'a str,
        activity: Option<ChiefActivity>,
        call: Option<ToolCallDraft>,
    },
    ToolFailed {
        text: String,
        call: Option<ToolCallDraft>,
    },
    Rejected {
        tool: String,
    },
    Plan {
        steps: Vec<PlanStep>,
        done: usize,
        active: bool,
        total: usize,
    },
    Subagent {
        id: &'a str,
        title: Option<&'a str>,
        state: SubagentState,
    },
    SubagentActivity {
        id: &'a str,
        activity: ChiefActivity,
    },
    Compacted,
    Background(bool),
    Answered,
    Said(&'a str),
    Stopping,
    Quota(&'a Value),
}

impl Step<'_> {
    fn is_own_work(&self) -> bool {
        match self {
            Self::Text { .. } => true,
            Self::Tool {
                kind,
                activity,
                call,
            } => {
                !kind.is_empty()
                    || activity.is_some()
                    || call
                        .as_ref()
                        .is_some_and(|c| c.status == ToolCallStatus::Running)
            }
            _ => false,
        }
    }

    fn is_spontaneous_work(&self) -> bool {
        match self {
            Self::Text { .. } | Self::Thinking { .. } | Self::Plan { .. } => true,
            Self::Tool {
                kind,
                activity,
                call,
            } => {
                !kind.is_empty()
                    || activity.is_some()
                    || call
                        .as_ref()
                        .is_some_and(|c| c.status == ToolCallStatus::Running)
            }
            _ => false,
        }
    }
}

pub(crate) enum WakeEvent {
    Woke,
    Closed,
    Subagent {
        id: String,
        title: Option<String>,
        state: SubagentState,
    },
    SubagentActivity {
        id: String,
        activity: ChiefActivity,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SubagentState {
    Unchanged,
    Running,
    Done,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SystemPrompt {
    Standard,
    Antigravity,
    FirstPrompt,
}

pub(crate) async fn stopped(stop: &mut watch::Receiver<u64>) {
    if stop.changed().await.is_err() {
        std::future::pending().await
    }
}

async fn steered(steer: &mut Option<&mut watch::Receiver<u64>>) {
    match steer {
        Some(rx) => stopped(rx).await,
        None => std::future::pending().await,
    }
}

pub(crate) struct ReattachedSession {
    pub session: Session,
    pub in_flight_prompt: Option<(u64, Response)>,
    pub need: Value,
}

impl Session {
    pub(crate) async fn open(setup: Setup<'_>) -> Result<Self, ProviderError> {
        let late = ProviderError::SlowToOpen(setup.launch.label);
        tokio::time::timeout(setup.limit, Self::negotiate(setup))
            .await
            .unwrap_or(Err(late))
    }

    async fn negotiate(setup: Setup<'_>) -> Result<Self, ProviderError> {
        let (connection, notices) = match &setup.sidecar {
            Some(cfg) => {
                Connection::spawn_sidecar(
                    &setup.launch,
                    cfg.binary,
                    cfg.data_dir,
                    cfg.key,
                    cfg.host_detaching.clone(),
                    cfg.watchdog,
                )
                .await?
            }
            None => Connection::spawn_direct(&setup.launch)?,
        };
        let mut cli = connection.initialize().await?;
        setup.launch.rules.hold_in(&cli["agentInfo"])?;
        let capabilities = cli["agentCapabilities"].take();
        let system_prompt = system_prompt(&capabilities);
        let params = session_params(&setup, &capabilities, system_prompt);
        let resumed = match (setup.resume, resume_method(&capabilities)) {
            (Some(id), Some(method)) => {
                let mut params = params.clone();
                params["sessionId"] = json!(id);
                match connection.request(method, params).await {
                    Ok(session) => Some((id.to_owned(), session)),
                    Err(ProviderError::Refused { code, message }) => {
                        tracing::warn!(id, code, message, "the provider cannot resume a session");
                        None
                    }
                    Err(error) => return Err(error),
                }
            }
            _ => None,
        };
        let is_resumed = resumed.is_some();
        let (id, session) = match resumed {
            Some(resumed) => resumed,
            None => {
                let session = connection.request("session/new", params).await?;
                let id = session["sessionId"]
                    .as_str()
                    .ok_or(ProviderError::Stopped)?;
                (id.to_owned(), session)
            }
        };
        let choice = Models::of(&session, &setup.launch.provider);
        if choice.only_foreign() {
            return Err(ProviderError::NoModels(setup.launch.label));
        }
        let session_has_config_options = session["configOptions"]
            .as_array()
            .is_some_and(|arr| !arr.is_empty());
        let mut efforts = Efforts::of(&session, &choice);
        let initial_model_key = choice
            .current
            .as_deref()
            .map(|m| choice.unified_id_for(m))
            .filter(|key| !key.is_empty());
        let mut model_efforts = choice.synthesized_model_efforts();
        if session_has_config_options && let Some(ref key) = initial_model_key {
            model_efforts.insert(key.clone(), efforts.offered.clone());
        }
        let probe_models = choice.probe_models();
        let implied_effort = match setup.model {
            Wish::Model(wanted) if setup.effort.trim().is_empty() => choice.implied_effort(wanted),
            _ => None,
        };
        let wanted_effort = if setup.effort.trim().is_empty() {
            implied_effort.unwrap_or("")
        } else {
            setup.effort
        };
        let mut opened = Self {
            connection,
            notices,
            held: VecDeque::new(),
            activity: Activity::default(),
            subagents: Subagents::default(),
            seen_message_ids: Vec::new(),
            db_delivered_order: VecDeque::new(),
            db_delivered_ids: HashSet::new(),
            last_seq: 0,
            id,
            is_opencode: opencode::is_opencode_provider(&setup.launch.provider),
            resumed: is_resumed,
            system_delivered: system_prompt != SystemPrompt::FirstPrompt,
            model: choice.current.clone(),
            model_key: initial_model_key,
            models: choice.names(),
            model_names: choice.display_names(),
            effort: efforts.current.clone(),
            efforts: efforts.offered.clone(),
            effort_known: session_has_config_options,
            model_efforts,
            probe_models,
            commands: Vec::new(),
            audio: capabilities["promptCapabilities"]["audio"] == true,
            image: capabilities["promptCapabilities"]["image"] == true,
            quota: capabilities["quota"].is_object(),
            context: None,
            compacted: false,
            delete: capabilities["sessionCapabilities"]["delete"].is_object(),
        };
        if let Some(updated) = opened
            .choose_model(&choice, setup.model, wanted_effort, efforts.has_config)
            .await?
        {
            if let Some(current_model) = opened.model.as_deref() {
                let key = choice.unified_id_for(current_model);
                opened.model_key = (!key.is_empty()).then_some(key);
            }
            if updated["configOptions"]
                .as_array()
                .is_some_and(|arr| !arr.is_empty())
            {
                let refreshed = Efforts::from_config_options(&updated);
                efforts = refreshed;
                opened.effort = efforts.current.clone();
                opened.efforts = efforts.offered.clone();
                opened.effort_known = true;
                if let Some(key) = opened.model_key.clone() {
                    opened.model_efforts.insert(key, efforts.offered.clone());
                }
            } else if !opened.effort_known
                && !efforts.has_config
                && let Some(key) = opened.model_key.as_deref()
                && let Some(per_model) = opened.model_efforts.get(key)
            {
                efforts.offered = per_model.clone();
                opened.efforts = per_model.clone();
            }
        }
        opened.choose_effort(&efforts, wanted_effort).await?;
        while let Ok(notice) = opened.notices.try_recv() {
            if notice.method == OWN_MESSAGE || is_available_commands_notice(&notice) {
                opened.take(&notice, &mut |_| {});
            } else if notice.seq > opened.last_seq {
                opened.last_seq = notice.seq;
            }
        }
        opened.last_seq = opened.last_seq.max(opened.connection.last_response_seq());
        opened.connection.ack(opened.last_seq);
        Ok(opened)
    }

    pub(crate) fn reattach(attached: Attached, last_seq: u64) -> Option<ReattachedSession> {
        let meta: SessionMeta = serde_json::from_value(attached.meta).ok()?;
        let id = attached.session_id.or(meta.session_id)?;
        let session = Self {
            connection: attached.connection,
            notices: attached.notices,
            held: VecDeque::new(),
            activity: Activity {
                working: meta.activity.working,
                speaking: meta.activity.speaking,
                uses_sdk_state: meta.activity.uses_sdk_state,
                spontaneous_turn: meta.activity.spontaneous_turn,
                active_root_tools: HashSet::new(),
                tasks: meta.activity.tasks,
                left: None,
                failure: meta.activity.failure,
                refused: meta.activity.refused,
            },
            subagents: meta.subagents,
            seen_message_ids: Vec::new(),
            db_delivered_order: VecDeque::new(),
            db_delivered_ids: HashSet::new(),
            last_seq,
            id,
            is_opencode: meta.is_opencode,
            resumed: true,
            system_delivered: meta.system_delivered,
            model: meta.model,
            model_key: meta.model_key,
            models: meta.models,
            model_names: meta.model_names,
            effort: meta.effort,
            efforts: meta.efforts,
            effort_known: meta.effort_known,
            model_efforts: BTreeMap::new(),
            probe_models: None,
            commands: meta.commands,
            audio: meta.audio,
            image: meta.image,
            quota: meta.quota,
            context: meta.context,
            compacted: meta.compacted,
            delete: meta.delete,
        };
        Some(ReattachedSession {
            session,
            in_flight_prompt: attached.in_flight_prompt,
            need: meta.need,
        })
    }

    fn meta_value(&self, need: Value) -> Value {
        serde_json::to_value(SessionMeta {
            session_id: Some(self.id.clone()),
            is_opencode: self.is_opencode,
            system_delivered: self.system_delivered,
            model: self.model.clone(),
            model_key: self.model_key.clone(),
            models: self.models.clone(),
            model_names: self.model_names.clone(),
            effort: self.effort.clone(),
            efforts: self.efforts.clone(),
            effort_known: self.effort_known,
            commands: self.commands.clone(),
            audio: self.audio,
            image: self.image,
            quota: self.quota,
            context: self.context,
            compacted: self.compacted,
            delete: self.delete,
            activity: ActivitySnapshot {
                working: self.activity.working,
                speaking: self.activity.speaking,
                uses_sdk_state: self.activity.uses_sdk_state,
                spontaneous_turn: self.activity.spontaneous_turn,
                tasks: self.activity.tasks.clone(),
                failure: self.activity.failure.clone(),
                refused: self.activity.refused,
            },
            subagents: self.subagents.clone(),
            need,
        })
        .unwrap_or(Value::Null)
    }

    pub(crate) fn sync_meta(&self, need: Value) {
        self.connection
            .set_session_meta(Some(self.id.clone()), self.meta_value(need));
    }

    pub(crate) fn last_seq(&self) -> u64 {
        self.last_seq
    }

    pub(crate) async fn detach(self, need: Value) -> u64 {
        self.sync_meta(need);
        self.connection.ack(self.last_seq);
        self.connection.detach().await;
        self.last_seq
    }

    async fn choose_effort(
        &mut self,
        efforts: &Efforts,
        wanted: &str,
    ) -> Result<(), ProviderError> {
        let wanted = wanted.trim();
        if wanted.is_empty() {
            return Ok(());
        }
        if !efforts.has_config {
            tracing::warn!(
                model = ?self.model,
                wanted,
                "selected model does not support effort; ignoring requested effort"
            );
            return Ok(());
        }
        let Some(value) = efforts.pick(wanted) else {
            if !efforts
                .current
                .as_deref()
                .is_some_and(|cur| cur.eq_ignore_ascii_case(wanted))
            {
                tracing::warn!(
                    model = ?self.model,
                    wanted,
                    offered = ?efforts.offered,
                    "requested effort is not supported by selected model; using model default"
                );
            }
            return Ok(());
        };
        self.connection
            .request(
                "session/set_config_option",
                json!({ "sessionId": self.id, "configId": efforts.config, "value": value }),
            )
            .await?;
        self.effort = Some(value.to_owned());
        Ok(())
    }

    pub(crate) async fn probe_model_efforts(
        &mut self,
        priority_models: &[String],
        per_model_timeout: Duration,
        total_budget: Duration,
    ) -> BTreeMap<String, Vec<String>> {
        let mut result = self.model_efforts.clone();
        if !self.effort_known || total_budget.is_zero() || per_model_timeout.is_zero() {
            return result;
        }
        let Some(probe) = self.probe_models.take() else {
            return result;
        };
        let deadline = Instant::now() + total_budget;
        let mut ordered: Vec<(String, String)> = Vec::with_capacity(probe.targets.len());
        let mut queued: HashSet<&str> = HashSet::with_capacity(probe.targets.len());
        for wanted in priority_models {
            let wanted = wanted.trim();
            if wanted.is_empty() {
                continue;
            }
            let found = probe
                .targets
                .iter()
                .find(|(u, r)| u == wanted || r == wanted)
                .or_else(|| {
                    probe
                        .targets
                        .iter()
                        .find(|(u, _)| u.rsplit(['/', '\\']).next() == Some(wanted))
                });
            if let Some((unified, raw)) = found
                && !result.contains_key(unified)
                && queued.insert(unified.as_str())
            {
                ordered.push((unified.clone(), raw.clone()));
            }
        }
        for (unified, raw) in &probe.targets {
            if !result.contains_key(unified) && queued.insert(unified.as_str()) {
                ordered.push((unified.clone(), raw.clone()));
            }
        }
        let mut no_config_streak = 0u8;
        let mut timeout_streak = 0u8;
        for (unified_id, raw_id) in ordered {
            if self.is_stopped() {
                break;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let (method, params) = if probe.use_option {
                (
                    "session/set_config_option",
                    json!({ "sessionId": self.id, "configId": probe.config, "value": raw_id }),
                )
            } else {
                (
                    "session/set_model",
                    json!({ "sessionId": self.id, "modelId": raw_id }),
                )
            };
            let request = self.connection.request(method, params);
            match tokio::time::timeout(per_model_timeout.min(remaining), request).await {
                Ok(Ok(reply)) => {
                    timeout_streak = 0;
                    if reply["configOptions"]
                        .as_array()
                        .is_some_and(|arr| !arr.is_empty())
                    {
                        no_config_streak = 0;
                        let refreshed = Efforts::from_config_options(&reply);
                        result.insert(unified_id, refreshed.offered);
                    } else {
                        no_config_streak += 1;
                        if no_config_streak >= 2 {
                            break;
                        }
                    }
                }
                Ok(Err(ProviderError::Refused { code: -32601, .. })) => {
                    break;
                }
                Ok(Err(error)) => {
                    timeout_streak = 0;
                    tracing::debug!(%error, model = %unified_id, "skipping model during effort probe");
                }
                Err(_elapsed) => {
                    tracing::debug!(model = %unified_id, "timed out probing model effort");
                    timeout_streak += 1;
                    if timeout_streak >= 3 {
                        break;
                    }
                }
            }
        }
        self.probe_models = Some(probe);
        self.model_efforts = result.clone();
        result
    }

    async fn choose_model(
        &mut self,
        models: &Models,
        wanted: Wish<'_>,
        effort: &str,
        has_effort_option: bool,
    ) -> Result<Option<Value>, ProviderError> {
        let Some(pick) = models.pick(wanted, effort, has_effort_option) else {
            return Ok(None);
        };
        let (method, params) = match &pick {
            Pick::Model(id) => (
                "session/set_model",
                json!({ "sessionId": self.id, "modelId": id }),
            ),
            Pick::Option { config, value } => (
                "session/set_config_option",
                json!({ "sessionId": self.id, "configId": config, "value": value }),
            ),
        };
        let reply = self.connection.request(method, params).await?;
        self.model = Some(pick.value().to_owned());
        Ok(Some(reply))
    }

    pub(crate) fn is_stopped(&self) -> bool {
        self.connection.is_stopped()
    }

    pub(crate) async fn quota(&self) -> Result<Value, ProviderError> {
        let request = self.connection.request("quota/status", json!({}));
        tokio::time::timeout(QUOTA_LIMIT, request)
            .await
            .unwrap_or(Err(ProviderError::EndedEarly(Early::Silent)))
    }

    pub(crate) async fn account_usage_stats(&self) -> Result<Value, ProviderError> {
        let request = self.connection.request("account/usage_stats", json!({}));
        tokio::time::timeout(QUOTA_LIMIT, request)
            .await
            .unwrap_or(Err(ProviderError::EndedEarly(Early::Silent)))
    }

    pub(crate) async fn wait_commands(&mut self, limit: Duration) {
        if !self.commands.is_empty() {
            return;
        }
        let deadline = Instant::now() + limit;
        loop {
            tokio::select! {
                () = sleep_until(deadline) => return,
                notice = self.notices.recv() => match notice {
                    Some(notice) if is_available_commands_notice(&notice) => {
                        self.take(&notice, &mut |_| {});
                        if !self.commands.is_empty() {
                            return;
                        }
                    }
                    Some(notice) if notice.method == OWN_MESSAGE => {
                        self.take(&notice, &mut |_| {});
                    }
                    Some(notice) => self.held.push_back(notice),
                    None => return,
                },
            }
        }
    }

    pub(crate) async fn discard(self) {
        if !self.delete {
            return;
        }
        let request = self
            .connection
            .request("session/delete", json!({ "sessionId": self.id }));
        match tokio::time::timeout(DELETE_LIMIT, request).await {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => tracing::debug!(%error, "cannot delete a probe session"),
            Err(_) => tracing::debug!("a probe session was not deleted in time"),
        }
    }

    pub(crate) fn send(&self, blocks: Vec<Value>) -> Result<(u64, Response), ProviderError> {
        let params = json!({ "sessionId": self.id, "prompt": blocks });
        self.connection.start_tracked("session/prompt", params)
    }

    pub(crate) fn is_working(&self) -> bool {
        self.activity.working
    }

    pub(crate) fn at_work(&self) -> bool {
        !self.activity.is_over()
    }

    pub(crate) fn keeps_commands(&self) -> bool {
        !self.activity.tasks.is_empty()
    }

    pub(crate) fn has_background_subagents(&self) -> bool {
        self.subagents.has_active_background()
    }

    pub(crate) fn active_subagent_ids(&self) -> HashSet<String> {
        self.subagents.active_ids()
    }

    pub(crate) fn subagent_aliases(&self) -> &HashMap<String, String> {
        &self.subagents.aliases
    }

    pub(crate) fn mark_subagent_finished(&mut self, session_id: &str) {
        self.subagents.mark_finished(session_id);
    }

    pub(crate) fn mark_db_delivered(&mut self, ids: &[String]) {
        for id in ids {
            if !id.is_empty() && self.db_delivered_ids.insert(id.clone()) {
                self.db_delivered_order.push_back(id.clone());
                while self.db_delivered_order.len() > DB_DELIVERED_CAP {
                    if let Some(oldest) = self.db_delivered_order.pop_front() {
                        self.db_delivered_ids.remove(&oldest);
                    }
                }
            }
        }
    }

    pub(crate) fn take_seen_message_ids(&mut self) -> Vec<String> {
        std::mem::take(&mut self.seen_message_ids)
    }

    fn record_seen_message_id(&mut self, id: &str) {
        if id.is_empty() || self.seen_message_ids.iter().any(|seen| seen == id) {
            return;
        }
        self.seen_message_ids.push(id.to_owned());
        if self.seen_message_ids.len() > SEEN_MSG_CAP {
            let extra = self.seen_message_ids.len() - SEEN_MSG_CAP;
            self.seen_message_ids.drain(..extra);
        }
    }

    pub(crate) async fn wakes_event(&mut self) -> WakeEvent {
        let kept = self.keeps_commands();
        while let Some(notice) = self.notices.recv().await {
            if notice.seq > self.last_seq {
                self.last_seq = notice.seq;
            }
            if notice.method == OWN_MESSAGE {
                self.activity.uses_sdk_state = true;
                self.take(&notice, &mut |_| {});
                if kept && !self.keeps_commands() {
                    return WakeEvent::Woke;
                }
                continue;
            }
            if notice.method == OPENCODE_CHILD_UPDATE {
                let mut event = None;
                self.subagents
                    .observe_opencode_child(&self.id, &notice.params, &mut |step| {
                        event = step_to_wake_event(step);
                    });
                self.connection.ack(self.last_seq);
                if let Some(ev) = event {
                    return ev;
                }
                continue;
            }
            if notice.params["update"]["sessionUpdate"] == "subagent_update" {
                let mut event = None;
                self.subagents
                    .observe_real(&notice.params["update"], &mut |step| {
                        event = step_to_wake_event(step);
                    });
                self.connection.ack(self.last_seq);
                if let Some(ev) = event {
                    return ev;
                }
                continue;
            }
            if let Some(session_id) = notice.params["sessionId"].as_str()
                && session_id != self.id
            {
                let mut event = None;
                self.subagents.observe_child_activity(
                    session_id,
                    &notice.params["update"],
                    &mut |step| {
                        event = step_to_wake_event(step);
                    },
                );
                self.connection.ack(self.last_seq);
                if let Some(ev) = event {
                    return ev;
                }
                continue;
            }
            if notice.params["sessionId"] == self.id.as_str()
                && notice.params["update"]["sessionUpdate"] == "agent_message_chunk"
                && notice.params["update"]["messageId"]
                    .as_str()
                    .is_some_and(|mid| self.db_delivered_ids.contains(mid))
            {
                self.connection.ack(self.last_seq);
                continue;
            }
            let step_opt = step(&self.id, &notice.params);
            let speaks = step_opt.as_ref().is_some_and(Step::is_own_work);
            let starts_spontaneous = self.is_opencode
                && !self.activity.uses_sdk_state
                && step_opt.as_ref().is_some_and(Step::is_spontaneous_work);
            self.held.push_back(notice);
            if speaks && self.activity.working {
                return WakeEvent::Woke;
            }
            if starts_spontaneous {
                self.activity.spontaneous_turn = true;
                return WakeEvent::Woke;
            }
        }
        WakeEvent::Closed
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn finish(
        &mut self,
        prompt: Option<Response>,
        options: &Options,
        stop: &mut watch::Receiver<u64>,
        steer: Option<&mut watch::Receiver<u64>>,
        detach: &CancellationToken,
        news: &Notify,
        on: &mut (dyn FnMut(Step<'_>) + Send),
    ) -> Result<End, ProviderError> {
        let result = self
            .finish_turn(prompt, options, stop, steer, detach, news, on)
            .await;
        match &result {
            Ok(End::Open | End::Steered | End::Detached { .. }) => {}
            Ok(End::Done) => {
                self.activity.spontaneous_turn = false;
                self.activity.active_root_tools.clear();
                self.subagents.clear_finished_turn();
            }
            _ => {
                self.activity.spontaneous_turn = false;
                self.activity.active_root_tools.clear();
                self.subagents.clear_turn();
            }
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    async fn finish_turn(
        &mut self,
        mut prompt: Option<Response>,
        options: &Options,
        stop: &mut watch::Receiver<u64>,
        mut steer: Option<&mut watch::Receiver<u64>>,
        detach: &CancellationToken,
        news: &Notify,
        on: &mut (dyn FnMut(Step<'_>) + Send),
    ) -> Result<End, ProviderError> {
        let mut last_sign = Instant::now();
        let mut next_spontaneous_poll: Option<Instant> = None;
        let mut cancelled = false;
        let mut steered_turn = false;
        let mut saw_root_activity = false;
        for notice in std::mem::take(&mut self.held) {
            if notice.params["sessionId"] == self.id.as_str() {
                saw_root_activity = true;
            }
            self.take(&notice, on);
        }
        let opencode_db = self
            .is_opencode
            .then(|| opencode::resolve_db_path(options))
            .flatten();
        loop {
            if detach.is_cancelled() {
                return Ok(End::Detached {
                    prompt_pending: prompt.is_some(),
                });
            }
            if prompt.is_none() && self.activity.is_over() {
                self.connection.ack(self.last_seq);
                return match self.activity.failure.take() {
                    Some(message) => Err(ProviderError::Refused { code: 0, message }),
                    None => Ok(End::Done),
                };
            }
            let spontaneous = prompt.is_none() && self.activity.spontaneous_turn;
            let only_commands = prompt.is_none() && self.activity.waits_only_for_commands();
            let (limit, early) = match self.activity.waits() {
                _ if cancelled || steered_turn => (CANCEL_GRACE, Early::Cancelled),
                _ if only_commands => (options.command_wait, Early::Background),
                true => (options.background_timeout, Early::Background),
                false => (options.turn_idle_timeout, Early::Silent),
            };
            let deadline = last_sign + limit;
            let follow_up = self.activity.left.map(|left| left + options.follow_up_wait);
            let spontaneous_check = if spontaneous
                && !cancelled
                && !steered_turn
                && self.activity.active_root_tools.is_empty()
                && (self.activity.speaking || saw_root_activity)
            {
                let wait = if opencode_db.is_some() {
                    options.opencode_poll.min(options.follow_up_wait)
                } else {
                    options.follow_up_wait
                };
                Some(next_spontaneous_poll.unwrap_or(last_sign + wait))
            } else {
                next_spontaneous_poll = None;
                None
            };
            tokio::select! {
                biased;
                () = detach.cancelled() => {
                    return Ok(End::Detached {
                        prompt_pending: prompt.is_some(),
                    });
                }
                () = stopped(stop), if !cancelled => {
                    cancelled = true;
                    self.activity.spontaneous_turn = false;
                    last_sign = Instant::now();
                    self.connection.notify("session/cancel", json!({ "sessionId": self.id }));
                    on(Step::Stopping);
                    if prompt.is_none() {
                        return Ok(End::Cancelled);
                    }
                }
                () = steered(&mut steer), if !cancelled && !steered_turn => {
                    if prompt.is_none() {
                        return Ok(End::Open);
                    }
                    steered_turn = true;
                    last_sign = Instant::now();
                    self.connection.notify("session/cancel", json!({ "sessionId": self.id }));
                }
                Some(notice) = self.notices.recv() => {
                    if !cancelled && !steered_turn {
                        let is_root = notice.params["sessionId"] == self.id.as_str();
                        if is_root {
                            saw_root_activity = true;
                            next_spontaneous_poll = None;
                        }
                        if is_root || notice.method == OWN_MESSAGE {
                            last_sign = Instant::now();
                        }
                    }
                    self.take(&notice, on);
                }
                reply = answer(&mut prompt) => {
                    while let Ok(notice) = self.notices.try_recv() {
                        self.take(&notice, on);
                    }
                    self.last_seq = self.last_seq.max(self.connection.last_response_seq());
                    self.connection.ack(self.last_seq);
                    if cancelled {
                        return Ok(End::Cancelled);
                    }
                    if steered_turn {
                        self.activity.refused = false;
                        self.activity.speaking = false;
                        return Ok(End::Steered);
                    }
                    check_reason(&reply?)?;
                    prompt = None;
                    self.activity.refused = false;
                    if std::mem::take(&mut self.activity.speaking) && self.at_work() {
                        on(Step::Answered);
                    }
                }
                () = self.connection.closed(), if prompt.is_none() => {
                    if spontaneous {
                        self.activity.spontaneous_turn = false;
                        let confirmed_idle = match &opencode_db {
                            Some(db) => opencode::is_session_idle_after(
                                db,
                                &self.id,
                                &self.seen_message_ids,
                            ) != Some(false),
                            None => true,
                        };
                        if self.activity.speaking && confirmed_idle {
                            self.activity.speaking = false;
                            return Ok(End::Done);
                        }
                        return Err(ProviderError::Stopped);
                    }
                    if !only_commands {
                        return Err(ProviderError::Stopped);
                    }
                    self.activity.set_aside();
                }
                () = news.notified(), if prompt.is_none() && !self.activity.speaking => {
                    return Ok(End::Open);
                }
                () = sleep_until(spontaneous_check.unwrap_or(deadline)), if spontaneous_check.is_some() => {
                    let idle = match &opencode_db {
                        Some(db) => {
                            let db_path = db.clone();
                            let session_id = self.id.clone();
                            let seen = self.seen_message_ids.clone();
                            let db_idle = tokio::task::spawn_blocking(move || {
                                opencode::is_session_idle_after(&db_path, &session_id, &seen)
                            })
                            .await
                            .ok()
                            .flatten();
                            match db_idle {
                                Some(true) => {
                                    let grace = SPONTANEOUS_DRAIN_GRACE.min(options.follow_up_wait);
                                    if last_sign.elapsed() >= grace {
                                        true
                                    } else {
                                        next_spontaneous_poll = Some(last_sign + grace);
                                        false
                                    }
                                }
                                Some(false) => {
                                    // Still busy in OpenCode; schedule next poll WITHOUT extending `last_sign`
                                    // so `turn_idle_timeout` still bounds a stuck session.
                                    next_spontaneous_poll = Some(Instant::now() + options.opencode_poll);
                                    false
                                }
                                None => {
                                    if last_sign.elapsed() >= options.follow_up_wait {
                                        true
                                    } else {
                                        next_spontaneous_poll = Some(last_sign + options.follow_up_wait);
                                        false
                                    }
                                }
                            }
                        }
                        None => true,
                    };
                    if idle {
                        self.activity.spontaneous_turn = false;
                        self.activity.speaking = false;
                        self.connection.ack(self.last_seq);
                        return Ok(End::Done);
                    }
                }
                () = sleep_until(follow_up.unwrap_or(deadline)), if follow_up.is_some() => {
                    self.activity.left = None;
                }
                () = sleep_until(deadline) => {
                    if cancelled || steered_turn {
                        return Ok(End::Cancelled);
                    }
                    if !only_commands {
                        return Err(ProviderError::EndedEarly(early));
                    }
                    self.activity.set_aside();
                }
            }
        }
    }

    fn take(&mut self, notice: &Notice, on: &mut (dyn FnMut(Step<'_>) + Send)) {
        if notice.seq > self.last_seq {
            self.last_seq = notice.seq;
        }
        if notice.method == OWN_MESSAGE {
            self.activity.uses_sdk_state = true;
            if let Some(step) = self.activity.take(&notice.params["message"]) {
                on(step);
            }
            return;
        }
        if notice.method == OPENCODE_CHILD_UPDATE {
            self.subagents
                .observe_opencode_child(&self.id, &notice.params, on);
            return;
        }
        if notice.method == "quota/status_update" {
            on(Step::Quota(&notice.params));
            return;
        }
        if notice.method == ASK {
            let tool = tool_name(&notice.params["toolCall"]);
            on(Step::Rejected {
                tool: tool.unwrap_or_else(|| "a command".to_owned()),
            });
            return;
        }
        let update = &notice.params["update"];
        if update["sessionUpdate"] == "subagent_update" {
            self.subagents.observe_real(update, on);
            return;
        }
        let is_root = notice.params["sessionId"] == self.id.as_str();
        if is_root && update["sessionUpdate"] == "available_commands_update" {
            self.commands = parse_available_commands(update);
            return;
        }
        if is_root
            && update["sessionUpdate"] == "usage_update"
            && let (Some(used), Some(size)) = (update["used"].as_u64(), update["size"].as_u64())
        {
            self.context = Some((used, size));
        }
        if is_root {
            if update["sessionUpdate"] == "agent_message_chunk"
                && let Some(mid) = update["messageId"].as_str()
            {
                if self.db_delivered_ids.contains(mid) {
                    return;
                }
                self.record_seen_message_id(mid);
            }
            track_root_tool(&mut self.activity.active_root_tools, update);
        }
        if let Some(step) = step(&self.id, &notice.params) {
            self.activity.speaking |= step.is_own_work();
            self.compacted |= step == Step::Compacted;
            on(step);
        }
        if is_root {
            self.subagents.observe_tool(update, on);
        } else if let Some(session_id) = notice.params["sessionId"].as_str() {
            self.subagents
                .observe_child_activity(session_id, update, on);
        }
    }
}

fn step_to_wake_event(step: Step<'_>) -> Option<WakeEvent> {
    match step {
        Step::Subagent { id, title, state } => Some(WakeEvent::Subagent {
            id: id.to_owned(),
            title: title.map(str::to_owned),
            state,
        }),
        Step::SubagentActivity { id, activity } => Some(WakeEvent::SubagentActivity {
            id: id.to_owned(),
            activity,
        }),
        _ => None,
    }
}

async fn answer(prompt: &mut Option<Response>) -> Result<Value, ProviderError> {
    match prompt {
        Some(response) => response.await.unwrap_or(Err(ProviderError::Stopped)),
        None => std::future::pending().await,
    }
}

fn check_reason(reply: &Value) -> Result<(), ProviderError> {
    let early = match reply["stopReason"].as_str() {
        Some("refusal") => Early::Refused,
        Some("max_turn_requests") => Early::Requests,
        Some("cancelled") => Early::Cancelled,
        _ => return Ok(()),
    };
    Err(ProviderError::EndedEarly(early))
}

fn step<'a>(root: &str, params: &'a Value) -> Option<Step<'a>> {
    let update = &params["update"];
    let kind = update["sessionUpdate"].as_str()?;
    if kind == "subagent_update" {
        return Some(Step::Subagent {
            id: update["sessionId"].as_str()?,
            title: update["title"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    update["description"]
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                }),
            state: subagent_state(&update["state"]),
        });
    }
    if params["sessionId"] != root {
        return None;
    }
    match kind {
        "agent_message_chunk" => Some(Step::Text {
            message: update["messageId"].as_str(),
            text: update["content"]["text"].as_str()?,
            notice: update["messageId"].is_null()
                && update["content"]["text"].as_str()?.starts_with(NOTICE),
        }),
        "agent_thought_chunk" => Some(Step::Thinking {
            text: update["content"]["text"].as_str().unwrap_or(""),
        }),
        "tool_call_update" if update["status"] == "failed" => {
            let text = failure(update);
            let call = describe_tool_call(update, ToolCallStatus::Failed, Some(text.clone()));
            Some(Step::ToolFailed { text, call })
        }
        "tool_call" => {
            if let Some(plan) = parse_plan_tool(update) {
                return Some(plan);
            }
            let status = match update["status"].as_str() {
                Some("completed") => ToolCallStatus::Done,
                Some("failed" | "cancelled" | "error") => ToolCallStatus::Failed,
                _ => ToolCallStatus::Running,
            };
            let activity = describe_tool(update);
            let call = describe_tool_call(update, status, None);
            Some(Step::Tool {
                kind: update["kind"].as_str().unwrap_or("other"),
                activity,
                call,
            })
        }
        "tool_call_update" => {
            if let Some(plan) = parse_plan_tool(update) {
                return Some(plan);
            }
            if matches!(update["status"].as_str(), Some("completed")) {
                let call = describe_tool_call(update, ToolCallStatus::Done, None)?;
                return Some(Step::Tool {
                    kind: "",
                    activity: None,
                    call: Some(call),
                });
            }
            if matches!(
                update["status"].as_str(),
                Some("failed" | "cancelled" | "error")
            ) {
                let text = failure(update);
                let call = describe_tool_call(update, ToolCallStatus::Failed, Some(text.clone()));
                return Some(Step::ToolFailed { text, call });
            }
            let activity = describe_tool(update);
            let call = describe_tool_call(update, ToolCallStatus::Running, None);
            if activity.is_none() && call.is_none() {
                return None;
            }
            Some(Step::Tool {
                kind: update["kind"].as_str().unwrap_or(""),
                activity,
                call,
            })
        }
        "plan" => build_plan_step(update["entries"].as_array()?),
        "compaction_update" if update["status"] == "completed" => Some(Step::Compacted),
        _ => None,
    }
}

fn parse_plan_status(raw: Option<&str>) -> PlanStepStatus {
    match raw
        .map(str::trim)
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "completed" | "done" | "skipped" => PlanStepStatus::Completed,
        "in_progress" | "in-progress" | "active" | "running" => PlanStepStatus::InProgress,
        _ => PlanStepStatus::Pending,
    }
}

fn build_plan_step(entries: &[Value]) -> Option<Step<'static>> {
    if entries.is_empty() {
        return None;
    }
    let mut steps = Vec::with_capacity(entries.len());
    let mut done = 0usize;
    let mut active = false;
    for entry in entries {
        let status = parse_plan_status(entry["status"].as_str());
        match status {
            PlanStepStatus::Completed => done += 1,
            PlanStepStatus::InProgress => active = true,
            PlanStepStatus::Pending => {}
        }
        let title = ["title", "content", "step", "activeForm"]
            .iter()
            .find_map(|key| entry[key].as_str().and_then(|s| short_target(s, 140)));
        if let Some(title) = title {
            steps.push(PlanStep { title, status });
        }
    }
    Some(Step::Plan {
        steps,
        done,
        active,
        total: entries.len(),
    })
}

fn parse_plan_tool(update: &Value) -> Option<Step<'static>> {
    let name = tool_name(update)?;
    let lower = name.to_ascii_lowercase();
    let own = lower.rsplit("__").next().unwrap_or(&lower);
    let field = match own {
        "update_steps" => "steps",
        "todowrite" | "todo_write" => "todos",
        "update_plan" => "plan",
        _ => return None,
    };
    let raw = &update["rawInput"];
    let value = raw.get(field)?;
    match value {
        Value::Array(entries) => build_plan_step(entries),
        Value::String(encoded) => {
            let parsed: Vec<Value> = serde_json::from_str(encoded).ok()?;
            build_plan_step(&parsed)
        }
        _ => None,
    }
}

fn is_available_commands_notice(notice: &Notice) -> bool {
    notice.params["update"]["sessionUpdate"] == "available_commands_update"
}

fn is_allowed_command_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if BLOCKED_COMMANDS.contains(&lower.as_str()) {
        return false;
    }
    !lower
        .split(':')
        .any(|part| BLOCKED_COMMAND_PARTS.contains(&part))
}

fn collapse_short(raw: &str, max_chars: usize) -> Option<String> {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    short_target(&collapsed, max_chars)
}

fn parse_available_commands(update: &Value) -> Vec<ProviderCommand> {
    let Some(items) = update["availableCommands"].as_array() else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let Some(raw_name) = item["name"].as_str() else {
            continue;
        };
        let name = raw_name.trim().trim_start_matches('/');
        if name.is_empty() || name.chars().any(char::is_whitespace) {
            continue;
        }
        if !is_allowed_command_name(name) {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if !seen.insert(lower) {
            continue;
        }
        let description = item["description"]
            .as_str()
            .and_then(|d| collapse_short(d, COMMAND_DESC_CHARS))
            .unwrap_or_default();
        let input_hint = item["input"]["hint"]
            .as_str()
            .and_then(|h| collapse_short(h, COMMAND_HINT_CHARS));
        out.push(ProviderCommand {
            name: name.to_owned(),
            description,
            input_hint,
        });
    }
    out
}

fn failure(update: &Value) -> String {
    let output = update["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| part["content"]["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let output = match (output.is_empty(), update["rawOutput"].as_str()) {
        (true, Some(raw)) => raw.to_owned(),
        _ => output,
    };
    let tool = tool_name(update).unwrap_or_else(|| "tool".to_owned());
    truncate(&format!("{tool}: {}", output.trim()), FAILURE_CHARS)
}

pub(crate) fn sanitize_preserving_whitespace(raw: &str, max_chars: usize) -> String {
    let lower = raw.to_ascii_lowercase();
    let replaced = if lower.contains("acp") {
        let mut out = String::with_capacity(raw.len());
        let bytes = raw.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if lower.as_bytes()[i..].starts_with(b"acp:") {
                i += 4;
                while i < bytes.len() && bytes[i] == b' ' {
                    i += 1;
                }
            } else if lower.as_bytes()[i..].starts_with(b"acpx") {
                out.push_str("provider");
                i += 4;
            } else if lower.as_bytes()[i..].starts_with(b"acps") {
                out.push_str("providers");
                i += 4;
            } else if lower.as_bytes()[i..].starts_with(b"acp") {
                out.push_str("provider");
                i += 3;
            } else if let Some(ch) = raw[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        out
    } else {
        raw.to_owned()
    };
    truncate(&replaced, max_chars)
}

pub(crate) fn sanitize_visible_text(raw: &str, max_chars: usize) -> String {
    sanitize_preserving_whitespace(raw.trim(), max_chars)
}

fn sanitize_tool_text(raw: &str, max_chars: usize) -> String {
    let cleaned = sanitize_visible_text(raw, max_chars);
    short_target(&cleaned, max_chars).unwrap_or_default()
}

fn sanitize_tool_label(raw: &str) -> String {
    sanitize_tool_text(raw, 60)
}

fn extract_targets(update: &Value, raw: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |item: String| {
        if out.len() < 8 && !out.iter().any(|seen| seen == &item) {
            out.push(item);
        }
    };
    for key in [
        "path",
        "file_path",
        "filePath",
        "Path",
        "TargetFile",
        "AbsolutePath",
        "file",
    ] {
        if let Some(name) = raw[key].as_str().and_then(file_basename) {
            push(name);
        }
    }
    if let Some(paths) = raw["paths"].as_array() {
        for p in paths {
            if let Some(name) = p.as_str().and_then(file_basename) {
                push(name);
            }
        }
    }
    if let Some(locations) = update["locations"].as_array() {
        for loc in locations {
            if let Some(name) = loc["path"].as_str().and_then(file_basename) {
                push(name);
            }
        }
    }
    out
}

fn extract_tool_output(update: &Value) -> Option<String> {
    let from_parts = update["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| {
            part["content"]["text"]
                .as_str()
                .or_else(|| part["text"].as_str())
        })
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let raw = if !from_parts.is_empty() {
        from_parts
    } else if let Some(s) = update["rawOutput"].as_str() {
        s.trim().to_owned()
    } else if let Some(s) = update["rawOutput"]["stdout"].as_str() {
        s.trim().to_owned()
    } else {
        update["rawOutput"]["output"].as_str()?.trim().to_owned()
    };
    let clean = sanitize_visible_text(&raw, MAX_TOOL_OUTPUT_CHARS);
    (!clean.is_empty()).then_some(clean)
}

fn describe_tool_call(
    update: &Value,
    status: ToolCallStatus,
    failure_text: Option<String>,
) -> Option<ToolCallDraft> {
    let id = update["toolCallId"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_owned();
    let raw = &update["rawInput"];
    let activity = describe_tool(update);
    let kind = activity.as_ref().map(|a| a.kind).unwrap_or_else(|| {
        match update["kind"].as_str().unwrap_or("") {
            "edit" | "delete" | "move" => ActivityKind::Editing,
            "read" => ActivityKind::Reading,
            "search" => ActivityKind::Searching,
            "fetch" => ActivityKind::Browsing,
            "think" => ActivityKind::Thinking,
            _ => ActivityKind::Running,
        }
    });
    let raw_name = tool_name(update)
        .or_else(|| update["title"].as_str().map(str::to_owned))
        .unwrap_or_default();
    let title = sanitize_tool_label(&raw_name);
    let target = activity
        .and_then(|a| a.target)
        .map(|t| sanitize_tool_text(&t, 120))
        .filter(|t| !t.is_empty());
    let targets: Vec<String> = extract_targets(update, raw)
        .into_iter()
        .map(|t| sanitize_tool_text(&t, 80))
        .filter(|t| !t.is_empty())
        .collect();
    let detail = if let Some(err) = &failure_text {
        let clean = sanitize_tool_text(err, 220);
        (!clean.is_empty()).then_some(clean)
    } else if let Some(cmd) = ["command", "CommandLine", "Input"]
        .iter()
        .find_map(|key| raw[key].as_str())
        .and_then(|s| collapse_short(s, 180))
    {
        let clean = sanitize_tool_text(&cmd, 180);
        (!clean.is_empty()).then_some(clean)
    } else if let Some(query) = ["pattern", "query", "Query", "Pattern", "glob"]
        .iter()
        .find_map(|key| raw[key].as_str())
        .and_then(|s| collapse_short(s, 180))
    {
        let clean = sanitize_tool_text(&query, 180);
        (!clean.is_empty()).then_some(clean)
    } else if let Some(url) = ["url", "Url"]
        .iter()
        .find_map(|key| raw[key].as_str())
        .and_then(|s| collapse_short(s, 180))
    {
        let clean = sanitize_tool_text(&url, 180);
        (!clean.is_empty()).then_some(clean)
    } else {
        update["title"]
            .as_str()
            .and_then(|s| collapse_short(s, 180))
            .map(|t| sanitize_tool_text(&t, 180))
            .filter(|t| {
                !t.is_empty()
                    && !t.eq_ignore_ascii_case(&title)
                    && target.as_deref() != Some(t.as_str())
            })
    };
    let output = if status != ToolCallStatus::Running {
        extract_tool_output(update).or_else(|| {
            failure_text
                .as_deref()
                .map(|err| sanitize_visible_text(err, MAX_TOOL_OUTPUT_CHARS))
                .filter(|s| !s.is_empty())
        })
    } else {
        None
    };
    Some(ToolCallDraft {
        id,
        kind,
        title,
        target,
        targets,
        detail,
        output,
        status,
    })
}

fn describe_tool(update: &Value) -> Option<ChiefActivity> {
    let kind = update["kind"].as_str().unwrap_or("");
    let name = tool_name(update);
    let lower = name.as_deref().unwrap_or("").to_ascii_lowercase();
    let own = lower.rsplit("__").next().unwrap_or(&lower);
    let raw = &update["rawInput"];

    let file = extract_file(update, raw);
    let command = ["command", "CommandLine", "Input"]
        .iter()
        .find_map(|key| raw[key].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if kind == "edit"
        || kind == "delete"
        || kind == "move"
        || matches!(
            own,
            "edit"
                | "write"
                | "edit_file"
                | "write_file"
                | "replace_file_content"
                | "multi_replace_file_content"
                | "apply_patch"
                | "patch"
                | "notebook_edit"
                | "delete_file"
        )
    {
        return Some(ChiefActivity {
            kind: ActivityKind::Editing,
            target: file,
        });
    }

    if kind == "read"
        || matches!(
            own,
            "read" | "read_file" | "view_file" | "view_file_outline" | "list_dir" | "read_resource"
        )
    {
        return Some(ChiefActivity {
            kind: ActivityKind::Reading,
            target: file,
        });
    }

    if kind == "search"
        || matches!(
            own,
            "grep"
                | "glob"
                | "search"
                | "grep_search"
                | "find_by_name"
                | "websearch"
                | "web_search"
                | "search_web"
        )
    {
        let query = ["pattern", "query", "Query", "Pattern", "glob"]
            .iter()
            .find_map(|key| raw[key].as_str())
            .and_then(|q| short_target(q, 30));
        return Some(ChiefActivity {
            kind: ActivityKind::Searching,
            target: query,
        });
    }

    if kind == "fetch"
        || matches!(
            own,
            "webfetch" | "web_fetch" | "browser_open" | "browser_snapshot" | "browser_act"
        )
    {
        let host = raw["url"]
            .as_str()
            .or_else(|| raw["Url"].as_str())
            .and_then(url_host);
        return Some(ChiefActivity {
            kind: ActivityKind::Browsing,
            target: host,
        });
    }

    if is_subagent_tool_name(own) {
        return Some(ChiefActivity {
            kind: ActivityKind::Delegating,
            target: subagent_title(update, 30),
        });
    }

    if kind == "think" {
        return Some(ChiefActivity {
            kind: ActivityKind::Thinking,
            target: None,
        });
    }

    if kind == "execute" || matches!(own, "shell" | "bash" | "run_command" | "execute") {
        return Some(match command {
            Some(cmd) => command_activity(cmd),
            None => ChiefActivity {
                kind: ActivityKind::Running,
                target: None,
            },
        });
    }

    if own.starts_with("read")
        || own.starts_with("get")
        || own.starts_with("list")
        || own.starts_with("inspect")
    {
        return Some(ChiefActivity {
            kind: ActivityKind::Reading,
            target: file,
        });
    }

    if own.starts_with("search") || own.starts_with("find") {
        return Some(ChiefActivity {
            kind: ActivityKind::Searching,
            target: None,
        });
    }

    None
}

fn extract_file(update: &Value, raw: &Value) -> Option<String> {
    let from_raw = [
        "path",
        "file_path",
        "filePath",
        "Path",
        "TargetFile",
        "AbsolutePath",
        "file",
    ]
    .iter()
    .find_map(|key| raw[key].as_str())
    .and_then(file_basename);
    if from_raw.is_some() {
        return from_raw;
    }
    let from_locations = update["locations"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|loc| loc["path"].as_str().and_then(file_basename));
    if from_locations.is_some() {
        return from_locations;
    }
    let title = update["title"].as_str()?;
    let trimmed = title.trim();
    if trimmed.contains('/') || trimmed.contains('.') {
        let last = trimmed.split_whitespace().last()?;
        return file_basename(last);
    }
    None
}

fn file_basename(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches(|ch| matches!(ch, '"' | '\'' | '`'));
    if trimmed.is_empty() || matches!(trimmed, "." | ".." | "/" | "/tmp" | "~") {
        return None;
    }
    let path = Path::new(trimmed);
    let name = path.file_name()?.to_str()?;
    if name.is_empty() || matches!(name, "tmp" | "home" | "Users") {
        return None;
    }
    short_target(name, 34)
}

fn url_host(raw: &str) -> Option<String> {
    let rest = raw
        .trim()
        .strip_prefix("https://")
        .or_else(|| raw.trim().strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#', ':']).next()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    short_target(host, 30)
}

fn command_activity(cmd: &str) -> ChiefActivity {
    let first_line = cmd.lines().find(|l| !l.trim().is_empty()).unwrap_or(cmd);
    let first_seg = first_line
        .split([';', '|', '&'])
        .next()
        .unwrap_or(first_line)
        .trim();
    let mut words = first_seg
        .split_whitespace()
        .skip_while(|w| w.contains('=') && !w.starts_with('-'));
    let Some(program) = words.next() else {
        return ChiefActivity {
            kind: ActivityKind::Running,
            target: None,
        };
    };
    let bin = program.rsplit('/').next().unwrap_or(program);
    let args: Vec<&str> = words.collect();

    if bin == "mh" && args.first().copied() == Some("dispatch") {
        let proj = args
            .iter()
            .skip(1)
            .find(|w| !w.starts_with('-'))
            .map(|w| w.trim_matches(|c| matches!(c, '\'' | '"')))
            .and_then(|w| short_target(w, 28));
        return ChiefActivity {
            kind: ActivityKind::Delegating,
            target: proj,
        };
    }

    if matches!(bin, "cat" | "head" | "tail" | "sed" | "less" | "bat") {
        let file = args
            .iter()
            .rev()
            .find(|w| !w.starts_with('-') && !w.chars().all(|c| c.is_ascii_digit()))
            .and_then(|w| file_basename(w));
        return ChiefActivity {
            kind: ActivityKind::Reading,
            target: file,
        };
    }

    if matches!(bin, "rg" | "grep" | "ag" | "fd" | "find") {
        let query = args
            .iter()
            .find(|w| !w.starts_with('-') && **w != ".")
            .map(|w| w.trim_matches(|c| matches!(c, '\'' | '"')))
            .and_then(|w| short_target(w, 26));
        return ChiefActivity {
            kind: ActivityKind::Searching,
            target: query,
        };
    }

    if bin == "ls" {
        return ChiefActivity {
            kind: ActivityKind::Reading,
            target: None,
        };
    }

    let label = match (bin, args.first().copied()) {
        (
            "git" | "cargo" | "npm" | "pnpm" | "yarn" | "bun" | "gh" | "mh" | "docker" | "kubectl",
            Some(sub),
        ) if !sub.starts_with('-') => short_target(&format!("{bin} {sub}"), 28),
        _ => short_target(bin, 28),
    };
    ChiefActivity {
        kind: ActivityKind::Running,
        target: label,
    }
}

fn short_target(raw: &str, max_chars: usize) -> Option<String> {
    let line = raw.lines().find(|l| !l.trim().is_empty())?.trim();
    let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    let count = collapsed.chars().count();
    if count <= max_chars {
        return Some(collapsed);
    }
    let mut out: String = collapsed
        .chars()
        .take(max_chars.saturating_sub(1))
        .collect();
    out.push('…');
    Some(out)
}

fn track_root_tool(active: &mut HashSet<String>, update: &Value) {
    let Some(kind) = update["sessionUpdate"].as_str() else {
        return;
    };
    let Some(id) = update["toolCallId"].as_str().filter(|s| !s.is_empty()) else {
        return;
    };
    match (kind, update["status"].as_str()) {
        ("tool_call", Some("completed" | "failed" | "cancelled" | "error")) => {
            active.remove(id);
        }
        ("tool_call", _) => {
            active.insert(id.to_owned());
        }
        ("tool_call_update", Some("completed" | "failed" | "cancelled" | "error")) => {
            active.remove(id);
        }
        ("tool_call_update", Some("pending" | "in_progress")) => {
            active.insert(id.to_owned());
        }
        _ => {}
    }
}

pub(crate) fn describe_opencode_part_tool(part: &Value) -> Option<ChiefActivity> {
    let name = part["name"].as_str()?;
    let input = &part["state"]["input"];
    let synthetic = json!({
        "title": name,
        "rawInput": input,
    });
    describe_tool(&synthetic)
}

fn is_subagent_tool_name(own: &str) -> bool {
    matches!(own, "subagent" | "agent" | "task" | "invoke_subagent")
}

fn is_subagent_tool(update: &Value) -> bool {
    let Some(name) = tool_name(update) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    let own = lower.rsplit("__").next().unwrap_or(&lower);
    is_subagent_tool_name(own)
}

fn subagent_description(update: &Value, max_chars: usize) -> Option<String> {
    let raw = &update["rawInput"];
    ["description", "title", "Prompt", "prompt", "task", "Task"]
        .iter()
        .find_map(|key| raw[key].as_str().and_then(|s| short_target(s, max_chars)))
}

fn strip_opencode_subagent_suffix(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_suffix(" subagent)")
        && let Some(idx) = rest.rfind(" (@")
    {
        return rest[..idx].trim();
    }
    trimmed
}

fn opencode_child_state(status: Option<&str>) -> SubagentState {
    match status {
        Some("created" | "running" | "pending" | "in_progress") => SubagentState::Running,
        Some("completed") => SubagentState::Done,
        Some("failed" | "interrupted" | "cancelled" | "error") => SubagentState::Failed,
        _ => SubagentState::Unchanged,
    }
}

fn subagent_title(update: &Value, max_chars: usize) -> Option<String> {
    let raw = &update["rawInput"];
    let role = ["Role", "role", "subagent_type", "TypeName", "name", "agent"]
        .iter()
        .find_map(|key| raw[key].as_str().and_then(|s| short_target(s, max_chars)));
    let detail = subagent_description(update, max_chars);
    match (role, detail) {
        (Some(role), Some(detail)) if !detail.eq_ignore_ascii_case(&role) => {
            short_target(&format!("{role} · {detail}"), max_chars)
        }
        (Some(role), _) => Some(role),
        (None, Some(detail)) => Some(detail),
        (None, None) => raw["project"]
            .as_str()
            .and_then(|s| short_target(s, max_chars)),
    }
}

fn collect_output_strings(value: &Value, parts: &mut Vec<String>) {
    match value {
        Value::String(text) if !text.trim().is_empty() => parts.push(text.clone()),
        Value::Array(items) => {
            for item in items {
                collect_output_strings(item, parts);
            }
        }
        Value::Object(map) => {
            for v in map.values() {
                collect_output_strings(v, parts);
            }
        }
        _ => {}
    }
}

fn tool_output_text(update: &Value) -> String {
    let mut parts = Vec::new();
    collect_output_strings(&update["rawOutput"], &mut parts);
    if let Some(items) = update["content"].as_array() {
        for item in items {
            if let Some(text) = item["content"]["text"]
                .as_str()
                .or_else(|| item["text"].as_str())
                .filter(|s| !s.trim().is_empty())
            {
                parts.push(text.to_owned());
            }
        }
    }
    parts.join("\n")
}

fn is_async_subagent_launch(update: &Value) -> bool {
    if update["status"].as_str() != Some("completed") {
        return false;
    }
    if update["rawOutput"]["metadata"]["status"].as_str() == Some("running")
        || update["rawOutput"]["status"].as_str() == Some("running")
    {
        return true;
    }
    let text = tool_output_text(update);
    let trimmed = text.trim_start();
    trimmed.starts_with("Created the following subagent")
        || (update["rawOutput"]["conversationId"].is_string()
            && text.contains("will send you a message"))
        || (text.contains("working in the background")
            && (text.contains("sessionID:") || text.contains("<background-result")))
}

fn extract_subagent_session_id(update: &Value) -> Option<String> {
    for candidate in [
        update["rawOutput"]["conversationId"].as_str(),
        update["rawOutput"]["metadata"]["sessionID"].as_str(),
        update["rawOutput"]["metadata"]["sessionId"].as_str(),
        update["rawOutput"]["sessionID"].as_str(),
        update["rawOutput"]["sessionId"].as_str(),
        update["rawInput"]["session_id"].as_str(),
        update["rawInput"]["sessionID"].as_str(),
        update["rawInput"]["sessionId"].as_str(),
    ] {
        if let Some(id) = candidate.map(str::trim).filter(|s| !s.is_empty()) {
            return Some(id.to_owned());
        }
    }
    let text = tool_output_text(update);
    if let Some(start) = text.find("\"conversationId\"") {
        let rest = text[start + "\"conversationId\"".len()..].trim_start();
        if let Some(rest) = rest.strip_prefix(':').map(str::trim_start)
            && let Some(rest) = rest.strip_prefix('"')
            && let Some(end) = rest.find('"')
        {
            let id = rest[..end].trim();
            if !id.is_empty() {
                return Some(id.to_owned());
            }
        }
    }
    if let Some(start) = text.find("sessionID:") {
        let rest = text[start + "sessionID:".len()..].trim_start();
        let id: String = rest
            .chars()
            .take_while(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
            .collect();
        if !id.is_empty() {
            return Some(id);
        }
    }
    None
}

fn normalized_title(raw: &str) -> Option<String> {
    short_target(raw, SUBAGENT_TITLE_CHARS).map(|t| t.to_ascii_lowercase())
}

fn tool_subagent_state(kind: &str, status: Option<&str>) -> SubagentState {
    match status {
        Some("pending" | "in_progress") => SubagentState::Running,
        Some("completed") => SubagentState::Done,
        Some("failed" | "cancelled" | "error") => SubagentState::Failed,
        Some(_) => SubagentState::Unchanged,
        None if kind == "tool_call" => SubagentState::Running,
        None => SubagentState::Unchanged,
    }
}

fn subagent_state(state: &Value) -> SubagentState {
    match (state["state"].as_str(), state["stopReason"].as_str()) {
        (Some("idle"), Some("end_turn" | "max_tokens") | None) => SubagentState::Done,
        (Some("idle"), Some(_)) => SubagentState::Failed,
        (Some(_), _) => SubagentState::Running,
        (None, _) => SubagentState::Unchanged,
    }
}

fn resume_method(capabilities: &Value) -> Option<&'static str> {
    if capabilities["sessionCapabilities"]["resume"].is_object() {
        Some("session/resume")
    } else if capabilities["loadSession"] == true {
        Some("session/load")
    } else {
        None
    }
}

fn system_prompt(capabilities: &Value) -> SystemPrompt {
    if capabilities["sessionCapabilities"]["systemPrompt"].is_object() {
        SystemPrompt::Standard
    } else if capabilities["_meta"]["antigravity"]["systemPrompt"]["append"] == true {
        SystemPrompt::Antigravity
    } else {
        SystemPrompt::FirstPrompt
    }
}

fn session_params(setup: &Setup<'_>, capabilities: &Value, system: SystemPrompt) -> Value {
    let http = capabilities["mcpCapabilities"]["http"] == true;
    let servers: Vec<Value> = setup
        .servers
        .iter()
        .filter(|_| http)
        .map(|server| {
            let headers: Vec<_> = server
                .token
                .iter()
                .map(|token| json!({ "name": "Authorization", "value": format!("Bearer {token}") }))
                .collect();
            json!({ "type": "http", "name": server.name, "url": server.url, "headers": headers })
        })
        .collect();
    let mut params = json!({ "cwd": setup.launch.cwd, "mcpServers": servers });
    if setup.launch.rules.is_claude() {
        let mut claude = serde_json::Map::new();
        if let Some(options) = &setup.launch.rules.options {
            claude.insert("options".to_owned(), options.clone());
        }
        claude.insert(
            "emitRawSDKMessages".to_owned(),
            json!([
                { "type": "system", "subtype": "session_state_changed" },
                { "type": "system", "subtype": "background_tasks_changed" },
                { "type": "result" },
            ]),
        );
        params["_meta"]["claudeCode"] = Value::Object(claude);
    }
    if !setup.system.is_empty() {
        match system {
            SystemPrompt::Standard => {
                params["systemPrompt"] = json!({
                    "mode": "append",
                    "content": [{ "type": "text", "text": setup.system }],
                });
            }
            SystemPrompt::Antigravity => {
                params["_meta"]["antigravity"] =
                    json!({ "systemPrompt": { "append": setup.system } });
            }
            SystemPrompt::FirstPrompt => {}
        }
    }
    params
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Pick {
    Model(String),
    Option { config: String, value: String },
}

impl Pick {
    fn value(&self) -> &str {
        match self {
            Self::Model(value) | Self::Option { value, .. } => value,
        }
    }
}

fn clean_model_label(name: &str) -> String {
    let trimmed = name.trim();
    for (open, close) in [('(', ')'), ('[', ']')] {
        if let Some((head, tail)) = trimmed.rsplit_once(open)
            && let Some(inner) = tail.strip_suffix(close)
        {
            let inner = inner.trim();
            if !inner.eq_ignore_ascii_case("none")
                && canonical_effort_rank(inner) < CANONICAL_EFFORT_ORDER.len()
            {
                return head.trim().to_owned();
            }
        }
    }
    trimmed.to_owned()
}

#[derive(Clone, Debug)]
struct ModelEntry {
    id: String,
    label: String,
}

struct Models {
    current: Option<String>,
    listed: Vec<ModelEntry>,
    config: String,
    offered: Vec<ModelEntry>,
    prefix: Option<&'static str>,
}

impl Models {
    fn of(session: &Value, provider: &str) -> Self {
        let prefix = kind(provider).and_then(|kind| kind.model_prefix);
        let own = |id: &str| prefix.is_none_or(|prefix| id.starts_with(prefix));
        let listed_node = &session["models"];
        let option = session["configOptions"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|option| option["category"] == "model");
        let mut offered = Vec::new();
        if let Some(option) = option {
            collect_model_entries(&option["options"], &mut offered);
        }
        offered.retain(|entry| own(&entry.id));
        let listed: Vec<ModelEntry> = listed_node["availableModels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|model| {
                let id = model["modelId"].as_str()?;
                own(id).then(|| ModelEntry {
                    id: id.to_owned(),
                    label: model["name"]
                        .as_str()
                        .map(clean_model_label)
                        .unwrap_or_default(),
                })
            })
            .collect();
        let current = if !offered.is_empty() {
            option
                .and_then(|option| option["currentValue"].as_str())
                .or_else(|| listed_node["currentModelId"].as_str())
                .map(str::to_owned)
        } else {
            listed_node["currentModelId"]
                .as_str()
                .or_else(|| option.and_then(|option| option["currentValue"].as_str()))
                .map(str::to_owned)
        };
        Self {
            current,
            listed,
            config: option
                .and_then(|option| option["id"].as_str())
                .unwrap_or("model")
                .to_owned(),
            offered,
            prefix,
        }
    }

    fn only_foreign(&self) -> bool {
        let current = self.current.as_deref().unwrap_or("");
        self.prefix
            .is_some_and(|prefix| !current.starts_with(prefix))
            && self.listed.is_empty()
            && self.offered.is_empty()
    }

    fn short_id(&self, id: &str) -> String {
        match self.prefix {
            Some(_) => id.rsplit('/').next().unwrap_or(id).to_owned(),
            None => id.to_owned(),
        }
    }

    fn unified_entries(&self) -> Vec<ModelEntry> {
        let source = if !self.offered.is_empty() {
            &self.offered
        } else {
            &self.listed
        };
        let listed_label = |raw_id: &str, short_id: &str| -> String {
            let raw_base = split_effort_suffix(raw_id).map_or(raw_id, |(base, _)| base);
            let good_label = |item: &ModelEntry| -> Option<String> {
                let cleaned = clean_model_label(&item.label);
                let item_base = split_effort_suffix(&item.id).map_or(item.id.as_str(), |(b, _)| b);
                let item_short = self.short_id(&item.id);
                if !cleaned.is_empty()
                    && cleaned != item.id
                    && cleaned != item_base
                    && cleaned != item_short
                {
                    Some(cleaned)
                } else {
                    None
                }
            };
            self.listed
                .iter()
                .find_map(|item| (item.id == raw_id).then(|| good_label(item)).flatten())
                .or_else(|| {
                    self.listed.iter().find_map(|item| {
                        let item_base =
                            split_effort_suffix(&item.id).map_or(item.id.as_str(), |(b, _)| b);
                        (item_base == raw_base).then(|| good_label(item)).flatten()
                    })
                })
                .or_else(|| {
                    self.prefix.and_then(|_| {
                        self.listed.iter().find_map(|item| {
                            let item_base =
                                split_effort_suffix(&item.id).map_or(item.id.as_str(), |(b, _)| b);
                            (self.short_id(&item.id) == short_id
                                || self.short_id(item_base) == short_id)
                                .then(|| good_label(item))
                                .flatten()
                        })
                    })
                })
                .unwrap_or_default()
        };
        let mut variant_counts: BTreeMap<String, usize> = BTreeMap::new();
        for entry in source {
            if let Some((base, _)) = split_effort_suffix(&entry.id) {
                *variant_counts.entry(base.to_owned()).or_insert(0) += 1;
            }
        }
        let mut out: Vec<ModelEntry> = Vec::new();
        for entry in source {
            let (id, collapsed) = match split_effort_suffix(&entry.id) {
                Some((base, _))
                    if variant_counts.get(base).copied().unwrap_or(0) >= 2
                        || source.iter().any(|other| other.id == base) =>
                {
                    (self.short_id(base), true)
                }
                _ => (self.short_id(&entry.id), false),
            };
            let mut label = clean_model_label(&entry.label);
            if label.is_empty() || label == entry.id || label == id {
                let fallback = listed_label(&entry.id, &id);
                if !fallback.is_empty() {
                    label = fallback;
                }
            }
            let effective_label = if collapsed && label == entry.id {
                String::new()
            } else {
                label
            };
            if let Some(existing) = out.iter_mut().find(|item| item.id == id) {
                let existing_is_raw = existing.label.is_empty() || existing.label == existing.id;
                let next_is_better = !effective_label.is_empty() && effective_label != existing.id;
                if existing_is_raw && next_is_better {
                    existing.label = effective_label;
                }
            } else {
                out.push(ModelEntry {
                    id,
                    label: effective_label,
                });
            }
        }
        out
    }

    fn names(&self) -> Vec<String> {
        self.unified_entries()
            .into_iter()
            .map(|entry| entry.id)
            .collect()
    }

    fn display_names(&self) -> BTreeMap<String, String> {
        self.unified_entries()
            .into_iter()
            .filter(|entry| !entry.label.is_empty() && entry.label != entry.id)
            .map(|entry| (entry.id, entry.label))
            .collect()
    }

    fn unified_id_for(&self, raw: &str) -> String {
        let raw = raw.trim();
        if raw.is_empty() {
            return String::new();
        }
        let source = if !self.offered.is_empty() {
            &self.offered
        } else {
            &self.listed
        };
        let mut variant_counts: BTreeMap<&str, usize> = BTreeMap::new();
        for entry in source {
            if let Some((base, _)) = split_effort_suffix(&entry.id) {
                *variant_counts.entry(base).or_insert(0) += 1;
            }
        }
        if let Some((base, _)) = split_effort_suffix(raw)
            && (variant_counts.get(base).copied().unwrap_or(0) >= 2
                || source.iter().any(|other| other.id == base))
        {
            return self.short_id(base);
        }
        self.short_id(raw)
    }

    fn probe_models(&self) -> Option<ModelProbe> {
        let (use_option, config, source) = if !self.offered.is_empty() {
            (true, self.config.clone(), &self.offered)
        } else if !self.listed.is_empty() {
            (false, String::new(), &self.listed)
        } else {
            return None;
        };
        let mut seen: HashSet<String> = HashSet::with_capacity(source.len());
        let mut targets: Vec<(String, String)> = Vec::with_capacity(source.len());
        for entry in source {
            let unified = self.unified_id_for(&entry.id);
            if !unified.is_empty() && seen.insert(unified.clone()) {
                targets.push((unified, entry.id.clone()));
            }
        }
        (!targets.is_empty()).then_some(ModelProbe {
            config,
            use_option,
            targets,
        })
    }

    fn synthesized_efforts(&self) -> Vec<String> {
        if !self.offered.is_empty() {
            return Vec::new();
        }
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for entry in &self.listed {
            if let Some((base, _)) = split_effort_suffix(&entry.id) {
                *counts.entry(base).or_insert(0) += 1;
            }
        }
        let mut levels: Vec<String> = Vec::new();
        for entry in &self.listed {
            if let Some((base, level)) = split_effort_suffix(&entry.id)
                && counts.get(base).copied().unwrap_or(0) >= 2
            {
                levels.push(level.to_owned());
            }
        }
        normalize_efforts(levels)
    }

    fn synthesized_model_efforts(&self) -> BTreeMap<String, Vec<String>> {
        if !self.offered.is_empty() || self.listed.is_empty() {
            return BTreeMap::new();
        }
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for entry in &self.listed {
            if let Some((base, _)) = split_effort_suffix(&entry.id) {
                *counts.entry(base).or_insert(0) += 1;
            }
        }
        if !counts.values().any(|&count| count >= 2) {
            return BTreeMap::new();
        }
        let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for entry in &self.listed {
            if let Some((base, level)) = split_effort_suffix(&entry.id)
                && counts.get(base).copied().unwrap_or(0) >= 2
            {
                grouped
                    .entry(self.short_id(base))
                    .or_default()
                    .push(level.to_owned());
            }
        }
        let mut out: BTreeMap<String, Vec<String>> = grouped
            .into_iter()
            .map(|(id, levels)| (id, normalize_efforts(levels)))
            .collect();
        for unified in self.names() {
            out.entry(unified).or_default();
        }
        out
    }

    fn implied_effort(&self, wanted: &str) -> Option<&'static str> {
        let (base, level) = split_effort_suffix(wanted.trim())?;
        if self.offered.iter().any(|e| e.id == base)
            || self.listed.iter().any(|e| e.id == wanted.trim())
        {
            return Some(level);
        }
        None
    }

    fn pick(&self, wish: Wish<'_>, effort: &str, has_effort_option: bool) -> Option<Pick> {
        let wanted = match wish {
            Wish::Model(wanted) => wanted,
            Wish::Light(wanted) if self.names().iter().any(|name| name == wanted) => wanted,
            Wish::Light(wanted) => {
                let lightest = lightest(&self.names()).unwrap_or_default();
                tracing::info!(
                    wanted,
                    lightest,
                    "a light model is taken from the reported ones"
                );
                return self.pick(Wish::Model(&lightest), effort, has_effort_option);
            }
        };
        let find = |entries: &[ModelEntry], needle: &str| {
            entries
                .iter()
                .find(|entry| entry.id == needle)
                .or_else(|| {
                    entries
                        .iter()
                        .find(|entry| entry.id.rsplit(['/', '\\']).next() == Some(needle))
                })
                .map(|entry| entry.id.clone())
        };
        let option = |value| Pick::Option {
            config: self.config.clone(),
            value,
        };
        let current = self.current.as_deref().unwrap_or("");
        let wanted = wanted.trim();
        let effort = effort.trim();
        if !wanted.is_empty() {
            let found = if !self.offered.is_empty() {
                find(&self.offered, wanted)
                    .or_else(|| {
                        split_effort_suffix(wanted).and_then(|(base, _)| find(&self.offered, base))
                    })
                    .map(option)
                    .or_else(|| find(&self.listed, wanted).map(Pick::Model))
            } else {
                let hyphen = (!has_effort_option && !effort.is_empty())
                    .then(|| format!("{wanted}-{}", effort.to_ascii_lowercase()));
                let bracketed = (!has_effort_option && !effort.is_empty())
                    .then(|| format!("{wanted}[{}]", effort.to_ascii_lowercase()));
                hyphen
                    .as_deref()
                    .and_then(|full| find(&self.listed, full))
                    .or_else(|| {
                        bracketed
                            .as_deref()
                            .and_then(|full| find(&self.listed, full))
                    })
                    .or_else(|| find(&self.listed, wanted))
                    .or_else(|| {
                        self.listed
                            .iter()
                            .find(|entry| {
                                split_effort_suffix(&entry.id).is_some_and(|(base, _)| {
                                    base == wanted
                                        || base.rsplit(['/', '\\']).next() == Some(wanted)
                                })
                            })
                            .map(|entry| entry.id.clone())
                    })
                    .map(Pick::Model)
            };
            match found {
                Some(pick) if pick.value() == current => return None,
                Some(pick) => return Some(pick),
                None => tracing::warn!(wanted, current, "the provider does not offer that model"),
            }
        }
        if self.prefix.is_none_or(|prefix| current.starts_with(prefix)) {
            return None;
        }
        self.offered.first().map(|entry| option(entry.id.clone()))
    }
}

const EFFORT_KEYS: &[&str] = &["thought_level", "thinking", "reasoning_effort", "effort"];

struct Efforts {
    config: String,
    has_config: bool,
    current: Option<String>,
    offered: Vec<String>,
}

impl Efforts {
    fn from_config_options(session: &Value) -> Self {
        let options = session["configOptions"].as_array();
        let matches = |value: Option<&str>| value.is_some_and(|v| EFFORT_KEYS.contains(&v));
        let option = options.and_then(|list| {
            list.iter()
                .find(|opt| matches(opt["category"].as_str()))
                .or_else(|| list.iter().find(|opt| matches(opt["id"].as_str())))
        });
        let mut offered = Vec::new();
        if let Some(option) = option {
            collect_values(&option["options"], &mut offered);
        }
        let offered = normalize_efforts(offered);
        let has_config = option.is_some();
        let current = option
            .and_then(|opt| opt["currentValue"].as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("default"))
            .map(str::to_owned);
        Self {
            config: option
                .and_then(|opt| opt["id"].as_str())
                .unwrap_or("thought_level")
                .to_owned(),
            has_config,
            current,
            offered,
        }
    }

    fn of(session: &Value, models: &Models) -> Self {
        let has_config_options = session["configOptions"]
            .as_array()
            .is_some_and(|list| !list.is_empty());
        let mut efforts = Self::from_config_options(session);
        if !has_config_options && !efforts.has_config && efforts.offered.is_empty() {
            efforts.offered = models.synthesized_efforts();
        }
        efforts
    }

    fn pick(&self, wanted: &str) -> Option<&str> {
        let wanted = wanted.trim();
        if wanted.is_empty()
            || self
                .current
                .as_deref()
                .is_some_and(|cur| cur.eq_ignore_ascii_case(wanted))
        {
            return None;
        }
        self.offered
            .iter()
            .find(|id| id.eq_ignore_ascii_case(wanted))
            .map(String::as_str)
    }
}

fn lightest(models: &[String]) -> Option<String> {
    LIGHT.iter().find_map(|word| {
        models
            .iter()
            .find(|model| {
                model
                    .to_ascii_lowercase()
                    .split(|ch: char| !ch.is_ascii_alphanumeric())
                    .any(|part| part == *word)
            })
            .cloned()
    })
}

fn collect_values(options: &Value, into: &mut Vec<String>) {
    for option in options.as_array().into_iter().flatten() {
        match option["value"].as_str() {
            Some(value) => into.push(value.to_owned()),
            None => collect_values(&option["options"], into),
        }
    }
}

fn collect_model_entries(options: &Value, into: &mut Vec<ModelEntry>) {
    for option in options.as_array().into_iter().flatten() {
        match option["value"].as_str() {
            Some(value) => {
                let name = option["name"]
                    .as_str()
                    .map(clean_model_label)
                    .filter(|s| !s.is_empty());
                let title = option["title"]
                    .as_str()
                    .map(clean_model_label)
                    .filter(|s| !s.is_empty());
                let label = match (name, title) {
                    (Some(n), Some(t)) if n == value && t != value => t,
                    (Some(n), _) => n,
                    (None, Some(t)) => t,
                    (None, None) => String::new(),
                };
                into.push(ModelEntry {
                    id: value.to_owned(),
                    label,
                });
            }
            None => collect_model_entries(&option["options"], into),
        }
    }
}

pub(crate) fn text_block(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

pub(crate) fn scratch(data_dir: &std::path::Path, name: &str) -> std::io::Result<PathBuf> {
    let dir = data_dir.join(name);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(session: &str, update: Value) -> Value {
        json!({ "sessionId": session, "update": update })
    }

    #[test]
    fn only_the_root_session_speaks_but_every_subagent_is_seen() {
        let text = json!({
            "sessionUpdate": "agent_message_chunk",
            "messageId": "m",
            "content": { "type": "text", "text": "hola" },
        });
        assert_eq!(
            step("root", &update("root", text.clone())),
            Some(Step::Text {
                message: Some("m"),
                text: "hola",
                notice: false,
            })
        );
        assert_eq!(step("root", &update("child", text)), None);
        let nested = json!({
            "sessionUpdate": "subagent_update",
            "sessionId": "grandchild",
            "title": "Check",
            "state": { "state": "running" },
        });
        assert_eq!(
            step("root", &update("child", nested)),
            Some(Step::Subagent {
                id: "grandchild",
                title: Some("Check"),
                state: SubagentState::Running,
            })
        );
        let desc_only = json!({
            "sessionUpdate": "subagent_update",
            "sessionId": "claude-child",
            "description": "Explore codebase",
            "state": { "state": "running" },
        });
        assert_eq!(
            step("root", &update("root", desc_only)),
            Some(Step::Subagent {
                id: "claude-child",
                title: Some("Explore codebase"),
                state: SubagentState::Running,
            })
        );
    }

    #[test]
    fn real_subagent_sessions_emit_live_activity_through_aliases() {
        let mut tracker = Subagents::default();
        let mut seen = Vec::new();
        let mut on = |step: Step<'_>| seen.push(format!("{step:?}"));

        tracker.observe_tool(
            &json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "tool-1",
                "name": "task",
                "status": "pending",
                "rawInput": { "subagent_type": "researcher" },
            }),
            &mut on,
        );
        tracker.observe_real(
            &json!({
                "sessionUpdate": "subagent_update",
                "sessionId": "ses-1",
                "toolCallId": "tool-1",
                "description": "Researcher",
                "state": { "state": "running" },
            }),
            &mut on,
        );
        tracker.observe_child_activity(
            "ses-1",
            &json!({
                "sessionUpdate": "tool_call",
                "name": "read",
                "kind": "read",
                "rawInput": { "path": "/repo/src/lib.rs" },
            }),
            &mut on,
        );
        tracker.observe_child_activity(
            "unknown-ses",
            &json!({
                "sessionUpdate": "agent_thought_chunk",
                "content": { "text": "thinking" },
            }),
            &mut on,
        );
        assert!(
            seen.iter()
                .any(|s| s.contains("subagent_type") || s.contains("researcher")),
            "{seen:?}"
        );
        assert!(
            seen.iter().any(|s| s.contains("SubagentActivity")
                && s.contains("tool-1")
                && s.contains("lib.rs")),
            "{seen:?}"
        );
        assert!(!seen.iter().any(|s| s.contains("unknown-ses")), "{seen:?}");
    }

    #[test]
    fn a_subagent_ends_done_or_failed_by_its_stop_reason() {
        for (state, expected) in [
            (
                json!({ "state": "idle", "stopReason": "end_turn" }),
                SubagentState::Done,
            ),
            (
                json!({ "state": "idle", "stopReason": "cancelled" }),
                SubagentState::Failed,
            ),
            (Value::Null, SubagentState::Unchanged),
        ] {
            assert_eq!(subagent_state(&state), expected, "{state}");
        }
    }

    #[test]
    fn a_plan_counts_its_steps_and_a_failed_tool_keeps_its_output() {
        let plan = json!({
            "sessionUpdate": "plan",
            "entries": [
                { "content": "Read docs", "status": "completed" },
                { "content": "Edit code", "status": "completed" },
                { "content": "Run tests", "status": "in_progress" },
                { "content": "Open PR", "status": "pending" },
            ],
        });
        assert_eq!(
            step("r", &update("r", plan)),
            Some(Step::Plan {
                steps: vec![
                    PlanStep {
                        title: "Read docs".into(),
                        status: PlanStepStatus::Completed,
                    },
                    PlanStep {
                        title: "Edit code".into(),
                        status: PlanStepStatus::Completed,
                    },
                    PlanStep {
                        title: "Run tests".into(),
                        status: PlanStepStatus::InProgress,
                    },
                    PlanStep {
                        title: "Open PR".into(),
                        status: PlanStepStatus::Pending,
                    },
                ],
                done: 2,
                active: true,
                total: 4
            })
        );
        let update_steps_tool = json!({
            "sessionUpdate": "tool_call",
            "name": "update_steps",
            "rawInput": {
                "steps": [
                    { "title": "Inspect CLI", "status": "done" },
                    { "title": "Fix popover", "status": "in_progress" },
                    { "title": "Verify build", "status": "pending" },
                ]
            }
        });
        assert_eq!(
            step("r", &update("r", update_steps_tool)),
            Some(Step::Plan {
                steps: vec![
                    PlanStep {
                        title: "Inspect CLI".into(),
                        status: PlanStepStatus::Completed,
                    },
                    PlanStep {
                        title: "Fix popover".into(),
                        status: PlanStepStatus::InProgress,
                    },
                    PlanStep {
                        title: "Verify build".into(),
                        status: PlanStepStatus::Pending,
                    },
                ],
                done: 1,
                active: true,
                total: 3,
            })
        );
        let stringified_steps = json!({
            "sessionUpdate": "tool_call_update",
            "name": "update_steps",
            "status": "completed",
            "rawInput": {
                "steps": r#"[{"title":"Step A","status":"done"},{"title":"Step B","status":"skipped"}]"#
            }
        });
        assert_eq!(
            step("r", &update("r", stringified_steps)),
            Some(Step::Plan {
                steps: vec![
                    PlanStep {
                        title: "Step A".into(),
                        status: PlanStepStatus::Completed,
                    },
                    PlanStep {
                        title: "Step B".into(),
                        status: PlanStepStatus::Completed,
                    },
                ],
                done: 2,
                active: false,
                total: 2,
            })
        );
        let todo_write = json!({
            "sessionUpdate": "tool_call",
            "name": "TodoWrite",
            "rawInput": {
                "todos": [
                    { "content": "Audit watchers", "status": "in_progress" },
                    { "content": "Write tests", "status": "pending" },
                ]
            }
        });
        assert_eq!(
            step("r", &update("r", todo_write)),
            Some(Step::Plan {
                steps: vec![
                    PlanStep {
                        title: "Audit watchers".into(),
                        status: PlanStepStatus::InProgress,
                    },
                    PlanStep {
                        title: "Write tests".into(),
                        status: PlanStepStatus::Pending,
                    },
                ],
                done: 0,
                active: true,
                total: 2,
            })
        );
        let failed = json!({
            "sessionUpdate": "tool_call_update",
            "name": "Bash",
            "status": "failed",
            "content": [{ "type": "content", "content": { "type": "text", "text": "exit 1" } }],
        });
        assert_eq!(
            step("r", &update("r", failed)),
            Some(Step::ToolFailed {
                text: "Bash: exit 1".to_owned(),
                call: None,
            })
        );
    }

    fn models(provider: &str) -> Models {
        Models::of(
            &json!({
                "models": {
                    "currentModelId": "gemini-4-neon-high",
                    "availableModels": [
                        { "modelId": "gemini-4-neon-high", "name": "Gemini Neon (High)" },
                        { "modelId": "gemini-4-neon-medium", "name": "Gemini Neon (Medium)" },
                        { "modelId": "gemini-4-neon-low", "name": "Gemini Neon (Low)" },
                        { "modelId": "gemini-4-carbon-high", "name": "Gemini Carbon (High)" },
                    ],
                },
                "configOptions": [{
                    "id": "model",
                    "category": "model",
                    "currentValue": "gemini-4-neon",
                    "options": [
                        { "value": "gemini-4-neon", "name": "Gemini Neon" },
                        { "group": "more", "options": [
                            { "value": "gemini-4-carbon", "name": "Gemini Carbon" },
                            { "value": "gemini-3-flash", "name": "Gemini 3 Flash" },
                        ]},
                    ],
                }],
            }),
            provider,
        )
    }

    #[test]
    fn a_model_prefers_config_options_and_deduplicates_effort_variants() {
        let models = models("google");
        assert_eq!(
            models.names(),
            ["gemini-4-neon", "gemini-4-carbon", "gemini-3-flash"]
        );
        assert_eq!(
            models
                .display_names()
                .get("gemini-4-neon")
                .map(String::as_str),
            Some("Gemini Neon")
        );
        assert_eq!(
            models.pick(Wish::Model("gemini-4-carbon"), "high", true),
            Some(Pick::Option {
                config: "model".to_owned(),
                value: "gemini-4-carbon".to_owned()
            })
        );
        assert_eq!(
            models.pick(Wish::Model("gemini-4-neon"), "high", true),
            None
        );
        assert_eq!(
            models.pick(Wish::Model("gemini-4-neon-medium"), "", true),
            None
        );
        assert_eq!(
            models.implied_effort("gemini-4-neon-medium"),
            Some("medium")
        );
        assert_eq!(models.pick(Wish::Model("not-offered"), "", true), None);
        assert_eq!(models.pick(Wish::Model(""), "", true), None);
    }

    #[test]
    fn legacy_effort_suffixed_models_deduplicate_and_synthesize_efforts() {
        let session = json!({
            "models": {
                "currentModelId": "gemini-4-neon-medium",
                "availableModels": [
                    { "modelId": "gemini-4-neon-low", "name": "Gemini Neon (Low)" },
                    { "modelId": "gemini-4-neon-medium", "name": "Gemini Neon (Medium)" },
                    { "modelId": "gemini-4-neon-high", "name": "Gemini Neon (High)" },
                    { "modelId": "gemini-4-carbon", "name": "Gemini Carbon" },
                ],
            },
        });
        let models = Models::of(&session, "google");
        let efforts = Efforts::of(&session, &models);
        assert_eq!(models.names(), ["gemini-4-neon", "gemini-4-carbon"]);
        assert_eq!(
            models
                .display_names()
                .get("gemini-4-neon")
                .map(String::as_str),
            Some("Gemini Neon")
        );
        assert_eq!(efforts.offered, ["low", "medium", "high"]);
        assert!(!efforts.has_config);
        assert_eq!(
            models.pick(Wish::Model("gemini-4-neon"), "high", false),
            Some(Pick::Model("gemini-4-neon-high".to_owned()))
        );
    }

    #[test]
    fn a_light_model_comes_from_what_the_provider_reports() {
        let models = models("google");
        let light = |wanted| {
            models
                .pick(Wish::Light(wanted), "", true)
                .map(|pick| pick.value().to_owned())
        };
        assert_eq!(light("gemini-3-flash").as_deref(), Some("gemini-3-flash"));
        assert_eq!(light("").as_deref(), Some("gemini-3-flash"));
        assert_eq!(light("gemini-4-neon"), None);
        let names = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            lightest(&names(&["opus", "claude-haiku-5-5"])).as_deref(),
            Some("claude-haiku-5-5")
        );
        assert_eq!(lightest(&names(&["flashy", "lower"])), None);
    }

    #[test]
    fn opencode_exposes_models_from_all_connected_providers() {
        let session = json!({
            "configOptions": [{
                "id": "model",
                "category": "model",
                "currentValue": "amazon-bedrock/claude-sonnet",
                "options": [
                    { "value": "amazon-bedrock/claude-sonnet", "name": "Amazon Bedrock / Claude Sonnet" },
                    { "value": "fireworks-ai/accounts/fireworks/models/deepseek", "name": "Fireworks AI / DeepSeek" },
                    { "value": "opencode/big-pickle", "name": "OpenCode / Big Pickle" },
                ],
            }],
        });
        let models = Models::of(&session, "opencode");
        assert_eq!(
            models.names(),
            [
                "amazon-bedrock/claude-sonnet",
                "fireworks-ai/accounts/fireworks/models/deepseek",
                "opencode/big-pickle",
            ]
        );
        assert_eq!(
            models
                .display_names()
                .get("opencode/big-pickle")
                .map(String::as_str),
            Some("OpenCode / Big Pickle")
        );
        assert!(!models.only_foreign());
        assert_eq!(
            models.pick(Wish::Model("opencode/big-pickle"), "", true),
            Some(Pick::Option {
                config: "model".to_owned(),
                value: "opencode/big-pickle".to_owned()
            })
        );
        assert!(!Models::of(&session, "fireworks").only_foreign());
    }

    #[test]
    fn model_display_names_prefer_acp_metadata_and_fallback_to_available_models() {
        let session = json!({
            "models": {
                "currentModelId": "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0",
                "availableModels": [
                    {
                        "modelId": "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0",
                        "name": "Amazon Bedrock / Claude Fable 5 Sonnet (20250514)"
                    },
                    {
                        "modelId": "amazon-bedrock/us.anthropic.claude-fable-5-opus-20250601-v1:0",
                        "name": "Amazon Bedrock / Claude Fable 5 Opus (20250601) (High)"
                    },
                ],
            },
            "configOptions": [{
                "id": "model",
                "category": "model",
                "currentValue": "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0",
                "options": [
                    {
                        "value": "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0",
                        "name": "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0"
                    },
                    {
                        "value": "amazon-bedrock/us.anthropic.claude-fable-5-opus-20250601-v1:0"
                    },
                    {
                        "value": "amazon-bedrock/us.anthropic.claude-fable-5-haiku-20250615-v1:0",
                        "title": "Amazon Bedrock / Claude Fable 5 Haiku (20250615)"
                    },
                ],
            }],
        });
        let models = Models::of(&session, "opencode");
        let names = models.display_names();
        assert_eq!(
            names
                .get("amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0")
                .map(String::as_str),
            Some("Amazon Bedrock / Claude Fable 5 Sonnet (20250514)")
        );
        assert_eq!(
            names
                .get("amazon-bedrock/us.anthropic.claude-fable-5-opus-20250601-v1:0")
                .map(String::as_str),
            Some("Amazon Bedrock / Claude Fable 5 Opus (20250601)")
        );
        assert_eq!(
            names
                .get("amazon-bedrock/us.anthropic.claude-fable-5-haiku-20250615-v1:0")
                .map(String::as_str),
            Some("Amazon Bedrock / Claude Fable 5 Haiku (20250615)")
        );

        // Blank `name` falls back to `title`, and exact `availableModels` ID beats earlier effort variant
        let precedence = json!({
            "models": {
                "availableModels": [
                    {
                        "modelId": "amazon-bedrock/claude-fable-5-high",
                        "name": "Amazon Bedrock / Claude Fable 5 (High)"
                    },
                    {
                        "modelId": "amazon-bedrock/claude-fable-5",
                        "name": "Amazon Bedrock / Claude Fable 5 (20250514)"
                    },
                ],
            },
            "configOptions": [{
                "id": "model",
                "category": "model",
                "options": [
                    {
                        "value": "amazon-bedrock/claude-fable-5",
                        "name": "   ",
                    },
                    {
                        "value": "amazon-bedrock/claude-fable-5-mini",
                        "name": "   ",
                        "title": "Amazon Bedrock / Claude Fable 5 Mini",
                    },
                ],
            }],
        });
        let prec_names = Models::of(&precedence, "opencode").display_names();
        assert_eq!(
            prec_names
                .get("amazon-bedrock/claude-fable-5")
                .map(String::as_str),
            Some("Amazon Bedrock / Claude Fable 5 (20250514)")
        );
        assert_eq!(
            prec_names
                .get("amazon-bedrock/claude-fable-5-mini")
                .map(String::as_str),
            Some("Amazon Bedrock / Claude Fable 5 Mini")
        );
    }

    #[test]
    fn a_session_resumes_without_replay_when_it_can() {
        assert_eq!(
            resume_method(&json!({ "loadSession": true, "sessionCapabilities": { "resume": {} } })),
            Some("session/resume")
        );
        assert_eq!(
            resume_method(&json!({ "loadSession": true })),
            Some("session/load")
        );
        assert_eq!(resume_method(&json!({})), None);
    }

    #[test]
    fn effort_is_read_and_picked_from_config_options() {
        let session = json!({
            "configOptions": [{
                "id": "thought_level",
                "category": "thought_level",
                "currentValue": "medium",
                "options": [
                    { "value": "default" },
                    { "value": "max" },
                    { "value": "low" },
                    { "value": "medium" },
                    { "value": "high" },
                ],
            }],
        });
        let models = Models::of(&session, "anthropic");
        let efforts = Efforts::of(&session, &models);
        assert_eq!(efforts.config, "thought_level");
        assert!(efforts.has_config);
        assert_eq!(efforts.current.as_deref(), Some("medium"));
        assert_eq!(efforts.offered, ["low", "medium", "high", "max"]);
        assert_eq!(efforts.pick("high"), Some("high"));
        assert_eq!(efforts.pick("HIGH"), Some("high"));
        assert_eq!(efforts.pick("medium"), None);
        assert_eq!(efforts.pick(""), None);
        assert_eq!(efforts.pick("unknown"), None);
    }

    #[test]
    fn tool_updates_describe_live_chief_activity() {
        let from_update = |update: Value| {
            let params = json!({ "sessionId": "s1", "update": update });
            match step("s1", &params) {
                Some(Step::Tool { activity, .. }) => activity,
                Some(Step::Thinking { .. }) => Some(ChiefActivity {
                    kind: ActivityKind::Thinking,
                    target: None,
                }),
                other => panic!("unexpected step: {other:?}"),
            }
        };

        assert_eq!(
            from_update(
                json!({ "sessionUpdate": "agent_thought_chunk", "content": { "text": "hmm" } })
            ),
            Some(ChiefActivity {
                kind: ActivityKind::Thinking,
                target: None,
            })
        );
        assert_eq!(
            from_update(json!({
                "sessionUpdate": "tool_call",
                "name": "read",
                "kind": "read",
                "rawInput": { "path": "/home/fernando/project/instructions.md" }
            })),
            Some(ChiefActivity {
                kind: ActivityKind::Reading,
                target: Some("instructions.md".into()),
            })
        );
        assert_eq!(
            from_update(json!({
                "sessionUpdate": "tool_call",
                "name": "Edit",
                "kind": "edit",
                "locations": [{ "path": "/repo/docs/instructions.md" }],
                "rawInput": {}
            })),
            Some(ChiefActivity {
                kind: ActivityKind::Editing,
                target: Some("instructions.md".into()),
            })
        );
        assert_eq!(
            from_update(json!({
                "sessionUpdate": "tool_call_update",
                "status": "in_progress",
                "name": "shell",
                "kind": "execute",
                "rawInput": { "command": "mh dispatch '#paradigm' 'check instructions'" }
            })),
            Some(ChiefActivity {
                kind: ActivityKind::Delegating,
                target: Some("#paradigm".into()),
            })
        );
        assert_eq!(
            from_update(json!({
                "sessionUpdate": "tool_call_update",
                "status": "in_progress",
                "name": "shell",
                "kind": "execute",
                "rawInput": { "command": "rg -n 'ChiefBusy' crates/" }
            })),
            Some(ChiefActivity {
                kind: ActivityKind::Searching,
                target: Some("ChiefBusy".into()),
            })
        );
        assert_eq!(
            from_update(json!({
                "sessionUpdate": "tool_call",
                "name": "webfetch",
                "kind": "fetch",
                "rawInput": { "url": "https://www.github.com/fernando-pineda/mango-harness" }
            })),
            Some(ChiefActivity {
                kind: ActivityKind::Browsing,
                target: Some("github.com".into()),
            })
        );
    }

    #[test]
    fn invoke_subagent_tool_calls_emit_synthetic_subagent_lifecycle() {
        let mut tracker = Subagents::default();
        let mut emitted = Vec::new();
        let mut feed = |update: Value| {
            let mut on = |step: Step<'_>| {
                if let Step::Subagent { id, title, state } = step {
                    emitted.push((id.to_owned(), title.map(str::to_owned), state));
                }
            };
            tracker.observe_tool(&update, &mut on);
        };

        feed(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call_1",
            "name": "invoke_subagent",
            "kind": "other",
            "status": "pending",
            "rawInput": { "TypeName": "research", "Role": "Codebase Researcher", "Prompt": "scan" },
        }));
        feed(json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "call_1",
            "status": "in_progress",
        }));
        feed(json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "call_1",
            "status": "completed",
        }));
        feed(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call_2",
            "name": "task",
            "kind": "other",
            "status": "in_progress",
            "rawInput": {},
        }));
        feed(json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "call_2",
            "status": "in_progress",
            "rawInput": { "description": "Audit RLS policies" },
        }));
        feed(json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "call_2",
            "status": "failed",
        }));
        feed(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call_bash",
            "name": "Bash",
            "kind": "execute",
            "status": "pending",
            "rawInput": { "command": "cargo test" },
        }));
        feed(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call_p1",
            "name": "invoke_subagent",
            "status": "pending",
            "rawInput": { "Role": "Reviewer" },
        }));
        feed(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call_p2",
            "name": "invoke_subagent",
            "status": "pending",
            "rawInput": { "Role": "Reviewer" },
        }));
        feed(json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "call_p1",
            "status": "completed",
        }));

        assert_eq!(
            emitted,
            vec![
                (
                    "call_1".to_owned(),
                    Some("Codebase Researcher · scan".to_owned()),
                    SubagentState::Running,
                ),
                ("call_1".to_owned(), None, SubagentState::Running),
                ("call_1".to_owned(), None, SubagentState::Done),
                ("call_2".to_owned(), None, SubagentState::Running),
                (
                    "call_2".to_owned(),
                    Some("Audit RLS policies".to_owned()),
                    SubagentState::Running,
                ),
                ("call_2".to_owned(), None, SubagentState::Failed),
                (
                    "call_p1".to_owned(),
                    Some("Reviewer".to_owned()),
                    SubagentState::Running,
                ),
                (
                    "call_p2".to_owned(),
                    Some("Reviewer".to_owned()),
                    SubagentState::Running,
                ),
                ("call_p1".to_owned(), None, SubagentState::Done),
            ]
        );
    }

    #[test]
    fn async_invoke_subagent_launch_stays_running_and_aliases_conversation_id() {
        let mut tracker = Subagents::default();
        let mut emitted = Vec::new();
        let mut feed = |update: Value| {
            let mut on = |step: Step<'_>| {
                if let Step::Subagent { id, title, state } = step {
                    emitted.push((id.to_owned(), title.map(str::to_owned), state));
                }
            };
            if update["sessionUpdate"] == "subagent_update" {
                tracker.observe_real(&update, &mut on);
            } else {
                tracker.observe_tool(&update, &mut on);
            }
        };

        feed(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call_async",
            "name": "invoke_subagent",
            "status": "in_progress",
            "rawInput": {
                "Role": "AgentProgress Researcher",
                "Prompt": "Map AgentProgress and update_steps across crates"
            },
        }));
        feed(json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "call_async",
            "status": "completed",
            "rawOutput": "Created the following subagent:\n{\n  \"conversationId\": \"conv-42\"\n}\nThe subagent will send you a message when it has completed its task.",
        }));
        feed(json!({
            "sessionUpdate": "subagent_update",
            "sessionId": "conv-42",
            "state": { "state": "idle", "stopReason": "end_turn" },
        }));

        assert_eq!(
            emitted,
            vec![
                (
                    "call_async".to_owned(),
                    Some(
                        "AgentProgress Researcher · Map AgentProgress and update_steps across crates"
                            .to_owned()
                    ),
                    SubagentState::Running,
                ),
                ("call_async".to_owned(), None, SubagentState::Running),
                ("call_async".to_owned(), None, SubagentState::Done),
            ]
        );
    }

    #[test]
    fn synthetic_subagent_titles_follow_field_priority_and_cleanup() {
        assert_eq!(
            subagent_title(
                &json!({ "rawInput": { "Role": "  Lead  \nignored", "description": "Other" } }),
                SUBAGENT_TITLE_CHARS,
            ),
            Some("Lead · Other".to_owned())
        );
        assert_eq!(
            subagent_title(
                &json!({ "rawInput": { "Role": "  ", "role": "Debugger", "project": "#app" } }),
                SUBAGENT_TITLE_CHARS,
            ),
            Some("Debugger".to_owned())
        );
        assert_eq!(
            subagent_title(
                &json!({ "rawInput": { "description": "Check   auth   flow", "project": "#app" } }),
                SUBAGENT_TITLE_CHARS,
            ),
            Some("Check auth flow".to_owned())
        );
        assert_eq!(
            subagent_title(
                &json!({ "rawInput": { "project": "#mango-harness" } }),
                SUBAGENT_TITLE_CHARS,
            ),
            Some("#mango-harness".to_owned())
        );
        let long = "a".repeat(80);
        let shortened = subagent_title(&json!({ "rawInput": { "Role": long } }), 20).unwrap();
        assert_eq!(shortened.chars().count(), 20);
        assert!(shortened.ends_with('…'));
    }

    #[test]
    fn synthetic_subagents_deduplicate_with_real_subagent_updates() {
        let mut tracker = Subagents::default();
        let mut emitted = Vec::new();
        let feed = |tracker: &mut Subagents,
                    emitted: &mut Vec<(String, Option<String>, SubagentState)>,
                    update: Value| {
            let mut on = |step: Step<'_>| {
                if let Step::Subagent { id, title, state } = step {
                    emitted.push((id.to_owned(), title.map(str::to_owned), state));
                }
            };
            if update["sessionUpdate"] == "subagent_update" {
                tracker.observe_real(&update, &mut on);
            } else {
                tracker.observe_tool(&update, &mut on);
            }
        };

        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "subagent_update",
                "sessionId": "same_1",
                "title": "Real First",
                "state": { "state": "running" },
            }),
        );
        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "same_1",
                "name": "invoke_subagent",
                "status": "pending",
                "rawInput": { "Role": "Real First" },
            }),
        );
        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "same_1",
                "status": "completed",
            }),
        );

        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "same_2",
                "name": "agent",
                "status": "in_progress",
                "rawInput": { "description": "Tool First" },
            }),
        );
        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "subagent_update",
                "sessionId": "same_2",
                "title": "Tool First",
                "state": { "state": "idle", "stopReason": "end_turn" },
            }),
        );
        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "same_2",
                "status": "completed",
            }),
        );

        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "call_3",
                "name": "task",
                "status": "pending",
                "rawInput": { "description": "Explore Repo" },
            }),
        );
        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "subagent_update",
                "sessionId": "ses_3",
                "title": "Explore Repo",
                "state": { "state": "running" },
            }),
        );
        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "subagent_update",
                "sessionId": "ses_3",
                "state": { "state": "idle", "stopReason": "end_turn" },
            }),
        );
        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "call_3",
                "status": "completed",
            }),
        );

        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "subagent_update",
                "sessionId": "ses_4",
                "title": "Audit Auth",
                "state": { "state": "running" },
            }),
        );
        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "call_4",
                "name": "subagent",
                "status": "pending",
                "rawInput": { "role": "Audit Auth" },
            }),
        );
        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "call_4",
                "status": "completed",
            }),
        );

        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "call_5",
                "name": "invoke_subagent",
                "status": "pending",
                "rawInput": {},
            }),
        );
        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "subagent_update",
                "sessionId": "ses_5",
                "toolCallId": "call_5",
                "title": "Linked",
                "state": { "state": "idle", "stopReason": "end_turn" },
            }),
        );
        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "call_5",
                "status": "completed",
            }),
        );

        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "call_6",
                "name": "invoke_subagent",
                "status": "in_progress",
                "rawInput": { "Role": "Dangling" },
            }),
        );
        tracker.clear_turn();
        feed(
            &mut tracker,
            &mut emitted,
            json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "call_6",
                "status": "completed",
            }),
        );

        assert_eq!(
            emitted,
            vec![
                (
                    "same_1".to_owned(),
                    Some("Real First".to_owned()),
                    SubagentState::Running,
                ),
                (
                    "same_2".to_owned(),
                    Some("Tool First".to_owned()),
                    SubagentState::Running,
                ),
                (
                    "same_2".to_owned(),
                    Some("Tool First".to_owned()),
                    SubagentState::Done,
                ),
                (
                    "call_3".to_owned(),
                    Some("Explore Repo".to_owned()),
                    SubagentState::Running,
                ),
                (
                    "call_3".to_owned(),
                    Some("Explore Repo".to_owned()),
                    SubagentState::Running,
                ),
                ("call_3".to_owned(), None, SubagentState::Done),
                (
                    "ses_4".to_owned(),
                    Some("Audit Auth".to_owned()),
                    SubagentState::Running,
                ),
                ("call_5".to_owned(), None, SubagentState::Running),
                (
                    "call_5".to_owned(),
                    Some("Linked".to_owned()),
                    SubagentState::Done,
                ),
                (
                    "call_6".to_owned(),
                    Some("Dangling".to_owned()),
                    SubagentState::Running,
                ),
            ]
        );
    }

    #[test]
    fn available_commands_keep_safe_entries_and_exclude_session_switching() {
        let update = json!({
            "sessionUpdate": "available_commands_update",
            "availableCommands": [
                { "name": "compact", "description": "Compact  context\nnow", "input": { "hint": "<notes>" } },
                { "name": "/goal", "description": "Run until done", "input": null },
                { "name": "COMPACT", "description": "Duplicate ignored" },
                { "name": "resume", "description": "Resume another session" },
                { "name": "switch", "description": "Switch sessions" },
                { "name": "session:resume", "description": "Namespaced resume" },
                { "name": "clear", "description": "Clear conversation" },
                { "name": "new", "description": "New session" },
                { "name": "fork", "description": "Fork session" },
                { "name": "rename", "description": "Rename session" },
                { "name": "remote-control", "description": "Continue elsewhere" },
                { "name": "send-to-project", "description": "Move session" },
                { "name": "model", "description": "Switch model" },
                { "name": "mode", "description": "Switch permission mode" },
                { "name": "thought", "description": "Set reasoning effort" },
                { "name": "engine:agy", "description": "Switch engine to Antigravity" },
                { "name": "engine:zcode", "description": "Switch engine to ZCode" },
                { "name": "bad name", "description": "Whitespace rejected" },
                { "name": "code-review", "description": "Review current diff" },
            ],
        });
        let parsed = parse_available_commands(&update);
        let names: Vec<_> = parsed.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["compact", "goal", "code-review"]);
        assert_eq!(parsed[0].description, "Compact context now");
        assert_eq!(parsed[0].input_hint.as_deref(), Some("<notes>"));
        assert_eq!(parsed[1].input_hint, None);
    }

    #[test]
    fn zcode_backslash_qualified_models_and_thought_levels_resolve_cleanly() {
        let session = json!({
            "configOptions": [
                {
                    "id": "model",
                    "category": "model",
                    "type": "select",
                    "currentValue": "builtin:zai-coding-plan\\GLM-5.3",
                    "options": [
                        { "value": "builtin:zai-coding-plan\\GLM-5.3", "name": "GLM-5.3" },
                        { "value": "builtin:zai-coding-plan\\GLM-5-Turbo", "name": "GLM-5-Turbo" },
                    ],
                },
                {
                    "id": "thought",
                    "category": "thought_level",
                    "type": "select",
                    "currentValue": "max",
                    "options": [
                        { "value": "low", "name": "low" },
                        { "value": "high", "name": "high" },
                        { "value": "max", "name": "max" },
                    ],
                },
            ],
        });
        let models = Models::of(&session, "zcode");
        let efforts = Efforts::of(&session, &models);
        assert_eq!(
            models.pick(Wish::Model("GLM-5-Turbo"), "", efforts.has_config),
            Some(Pick::Option {
                config: "model".into(),
                value: "builtin:zai-coding-plan\\GLM-5-Turbo".into(),
            })
        );
        assert_eq!(
            models.pick(
                Wish::Model("builtin:zai-coding-plan\\GLM-5.3"),
                "",
                efforts.has_config
            ),
            None
        );
        assert!(efforts.has_config);
        assert_eq!(efforts.config, "thought");
        assert_eq!(efforts.offered, ["low", "high", "max"]);
        assert_eq!(efforts.pick("high"), Some("high"));
    }

    #[test]
    fn codex_config_options_and_bracketed_effort_models_resolve_cleanly() {
        let session = json!({
            "models": {
                "currentModelId": "gpt-6.3-astra[low]",
                "availableModels": [
                    { "modelId": "gpt-6.3-astra[low]", "name": "6.3 Astra (low)" },
                    { "modelId": "gpt-6.3-astra[high]", "name": "6.3 Astra (high)" },
                    { "modelId": "gpt-6.3-astra[ultra]", "name": "6.3 Astra (ultra)" },
                    { "modelId": "gpt-6-luna[medium]", "name": "6 Luna (medium)" },
                    { "modelId": "gpt-6-luna[high]", "name": "6 Luna (high)" },
                ],
            },
            "configOptions": [
                {
                    "id": "model",
                    "category": "model",
                    "type": "select",
                    "currentValue": "gpt-6.3-astra",
                    "options": [
                        { "value": "gpt-6.3-astra", "name": "gpt-6.3-astra" },
                        { "value": "gpt-6-luna", "name": "gpt-6-luna" },
                    ],
                },
                {
                    "id": "reasoning_effort",
                    "category": "thought_level",
                    "type": "select",
                    "currentValue": "low",
                    "options": [
                        { "value": "ultra", "name": "ultra" },
                        { "value": "low", "name": "low" },
                        { "value": "high", "name": "high" },
                        { "value": "persistent", "name": "persistent" },
                    ],
                },
            ],
        });
        let models = Models::of(&session, "openai");
        let efforts = Efforts::of(&session, &models);
        assert_eq!(models.names(), ["gpt-6.3-astra", "gpt-6-luna"]);
        assert_eq!(
            models
                .display_names()
                .get("gpt-6.3-astra")
                .map(String::as_str),
            Some("6.3 Astra")
        );
        assert_eq!(
            models.display_names().get("gpt-6-luna").map(String::as_str),
            Some("6 Luna")
        );
        assert_eq!(models.implied_effort("gpt-6-luna[medium]"), Some("medium"));
        assert_eq!(
            models.pick(Wish::Model("gpt-6-luna[medium]"), "", efforts.has_config),
            Some(Pick::Option {
                config: "model".into(),
                value: "gpt-6-luna".into(),
            })
        );
        assert!(efforts.has_config);
        assert_eq!(efforts.config, "reasoning_effort");
        assert_eq!(efforts.offered, ["low", "high", "ultra", "persistent"]);
        assert_eq!(efforts.pick("ultra"), Some("ultra"));

        // Bracketed availableModels without configOptions collapse cleanly and synthesize efforts.
        let listed_only = json!({
            "models": {
                "currentModelId": "gpt-6-luna[low]",
                "availableModels": [
                    { "modelId": "gpt-6-luna[low]", "name": "6 Luna [low]" },
                    { "modelId": "gpt-6-luna[medium]", "name": "6 Luna (medium)" },
                    { "modelId": "gpt-6-luna[high]", "name": "6 Luna (high)" },
                ],
            },
        });
        let listed_models = Models::of(&listed_only, "openai");
        let listed_efforts = Efforts::of(&listed_only, &listed_models);
        assert_eq!(listed_models.names(), ["gpt-6-luna"]);
        assert_eq!(
            listed_models
                .display_names()
                .get("gpt-6-luna")
                .map(String::as_str),
            Some("6 Luna")
        );
        assert_eq!(listed_efforts.offered, ["low", "medium", "high"]);
        assert_eq!(
            listed_models.pick(Wish::Model("gpt-6-luna"), "medium", false),
            Some(Pick::Model("gpt-6-luna[medium]".into()))
        );
    }

    #[test]
    fn opencode_background_subagent_stays_running_until_child_update_completes() {
        let mut tracker = Subagents::default();
        let mut emitted = Vec::new();
        let mut activities = Vec::new();
        let mut on = |step: Step<'_>| match step {
            Step::Subagent { id, title, state } => {
                emitted.push((id.to_owned(), title.map(str::to_owned), state));
            }
            Step::SubagentActivity { id, activity } => {
                activities.push((id.to_owned(), activity));
            }
            _ => {}
        };

        tracker.observe_tool(
            &json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "tooluse_1",
                "title": "subagent",
                "status": "in_progress",
                "rawInput": {
                    "agent": "ios-engineer",
                    "description": "Full campaign test on Mac",
                },
            }),
            &mut on,
        );
        tracker.observe_opencode_child(
            "ses_root",
            &json!({
                "rootSessionId": "ses_root",
                "childSessionId": "ses_child_1",
                "parentSessionId": "ses_root",
                "depth": 1,
                "title": "Full campaign test on Mac (@ios-engineer subagent)",
                "type": "status",
                "status": "created",
            }),
            &mut on,
        );
        // Immediate return from `subagent` tool with status=completed + metadata.status=running
        // must NOT mark the subagent Done or create a duplicate.
        tracker.observe_tool(
            &json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "tooluse_1",
                "status": "completed",
                "content": [{
                    "type": "content",
                    "content": {
                        "type": "text",
                        "text": "The subagent is working in the background (sessionID: ses_child_1). You will receive a <background-result kind=\"subagent\"> message when it goes idle.",
                    }
                }],
                "rawOutput": {
                    "metadata": { "sessionID": "ses_child_1", "status": "running" }
                },
            }),
            &mut on,
        );
        tracker.clear_finished_turn();
        assert!(tracker.has_active_background());
        assert!(tracker.active_ids().contains("tooluse_1"));

        tracker.observe_opencode_child(
            "ses_root",
            &json!({
                "rootSessionId": "ses_root",
                "childSessionId": "ses_child_1",
                "type": "update",
                "update": {
                    "sessionUpdate": "tool_call",
                    "toolCallId": "c_bash",
                    "title": "bash",
                    "kind": "execute",
                    "rawInput": { "command": "cargo test" },
                },
            }),
            &mut on,
        );
        tracker.observe_opencode_child(
            "ses_root",
            &json!({
                "rootSessionId": "ses_root",
                "childSessionId": "ses_child_1",
                "type": "status",
                "status": "completed",
            }),
            &mut on,
        );

        assert!(!tracker.has_active_background());
        assert_eq!(
            emitted,
            vec![
                (
                    "tooluse_1".to_owned(),
                    Some("ios-engineer · Full campaign test on Mac".to_owned()),
                    SubagentState::Running,
                ),
                (
                    "tooluse_1".to_owned(),
                    Some("Full campaign test on Mac (@ios-engineer subagent)".to_owned()),
                    SubagentState::Running,
                ),
                ("tooluse_1".to_owned(), None, SubagentState::Done),
            ]
        );
        assert_eq!(
            activities,
            vec![(
                "tooluse_1".to_owned(),
                ChiefActivity {
                    kind: ActivityKind::Running,
                    target: Some("cargo test".to_owned()),
                },
            )]
        );
    }

    #[test]
    fn opencode_async_subagent_without_prior_child_update_stays_running_and_resumes_cleanly() {
        let mut tracker = Subagents::default();
        let mut emitted = Vec::new();
        let mut on = |step: Step<'_>| {
            if let Step::Subagent { id, title, state } = step {
                emitted.push((id.to_owned(), title.map(str::to_owned), state));
            }
        };

        tracker.observe_tool(
            &json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "tooluse_a",
                "name": "subagent",
                "status": "in_progress",
                "rawInput": { "description": "Close-ups chapters 5 and 6" },
            }),
            &mut on,
        );
        tracker.observe_tool(
            &json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "tooluse_a",
                "status": "completed",
                "rawOutput": { "metadata": { "sessionID": "ses_c2", "status": "running" } },
            }),
            &mut on,
        );
        tracker.clear_finished_turn();
        assert!(tracker.has_active_background());
        assert!(tracker.active_ids().contains("tooluse_a"));

        tracker.observe_opencode_child(
            "ses_root",
            &json!({
                "rootSessionId": "ses_root",
                "childSessionId": "ses_c2",
                "type": "status",
                "status": "completed",
            }),
            &mut on,
        );
        assert!(!tracker.has_active_background());

        // Second round resuming the same child session must reuse `tooluse_a`.
        tracker.observe_tool(
            &json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "tooluse_b",
                "name": "subagent",
                "status": "in_progress",
                "rawInput": { "session_id": "ses_c2", "description": "Milestone 2" },
            }),
            &mut on,
        );
        assert!(tracker.has_active_background());
        assert!(tracker.active_ids().contains("tooluse_a"));
        assert!(!tracker.active_ids().contains("tooluse_b"));
        assert_eq!(
            emitted.last(),
            Some(&("tooluse_a".to_owned(), None, SubagentState::Running))
        );

        // Synchronous completion of the resumed tool call must transition `tooluse_a` back to Done.
        tracker.observe_tool(
            &json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "tooluse_b",
                "status": "completed",
            }),
            &mut |step: Step<'_>| {
                if let Step::Subagent { id, title, state } = step {
                    emitted.push((id.to_owned(), title.map(str::to_owned), state));
                }
            },
        );
        assert!(!tracker.has_active_background());
        assert_eq!(
            emitted.last(),
            Some(&("tooluse_a".to_owned(), None, SubagentState::Done))
        );
    }

    #[test]
    fn opencode_child_update_before_tool_call_never_duplicates() {
        let mut tracker = Subagents::default();
        let mut emitted = Vec::new();
        let mut on = |step: Step<'_>| {
            if let Step::Subagent { id, title, state } = step {
                emitted.push((id.to_owned(), title.map(str::to_owned), state));
            }
        };

        tracker.observe_opencode_child(
            "ses_root",
            &json!({
                "rootSessionId": "ses_root",
                "childSessionId": "ses_first",
                "title": "Full campaign test on Mac (@ios-engineer subagent)",
                "type": "status",
                "status": "created",
            }),
            &mut on,
        );
        tracker.observe_tool(
            &json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "tooluse_late",
                "name": "subagent",
                "status": "in_progress",
                "rawInput": {
                    "agent": "ios-engineer",
                    "description": "Full campaign test on Mac",
                },
            }),
            &mut on,
        );
        tracker.observe_tool(
            &json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": "tooluse_late",
                "status": "completed",
                "rawOutput": { "metadata": { "sessionID": "ses_first", "status": "running" } },
            }),
            &mut on,
        );
        tracker.observe_opencode_child(
            "ses_root",
            &json!({
                "rootSessionId": "ses_root",
                "childSessionId": "ses_first",
                "type": "status",
                "status": "completed",
            }),
            &mut on,
        );

        assert!(!tracker.has_active_background());
        assert_eq!(
            emitted,
            vec![
                (
                    "ses_first".to_owned(),
                    Some("Full campaign test on Mac (@ios-engineer subagent)".to_owned()),
                    SubagentState::Running,
                ),
                ("ses_first".to_owned(), None, SubagentState::Done),
            ]
        );
    }

    #[test]
    fn tool_call_draft_sanitizes_protocol_terms_and_extracts_output() {
        let started = json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "tc-1",
            "name": "acp:read_file",
            "kind": "read",
            "rawInput": { "path": "/repo/src/acpx_client.rs" }
        });
        let Some(Step::Tool {
            call: Some(draft), ..
        }) = step("s1", &json!({ "sessionId": "s1", "update": started }))
        else {
            panic!("expected tool call draft");
        };
        assert_eq!(draft.id, "tc-1");
        assert_eq!(draft.status, ToolCallStatus::Running);
        assert!(!draft.title.to_ascii_lowercase().contains("acp"));
        assert!(
            !draft
                .target
                .as_deref()
                .unwrap_or("")
                .to_ascii_lowercase()
                .contains("acp")
        );

        let done = json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "tc-1",
            "status": "completed",
            "content": [{ "type": "content", "content": { "type": "text", "text": "ACP check ok" } }]
        });
        let Some(Step::Tool {
            call: Some(finished),
            ..
        }) = step("s1", &json!({ "sessionId": "s1", "update": done }))
        else {
            panic!("expected completed tool call draft");
        };
        assert_eq!(finished.status, ToolCallStatus::Done);
        let out = finished.output.expect("tool output extracted");
        assert!(!out.to_ascii_lowercase().contains("acp"), "{out}");
        assert!(out.contains("provider"), "{out}");

        let thought = json!({
            "sessionUpdate": "agent_thought_chunk",
            "content": { "text": "Checking diff size" }
        });
        assert_eq!(
            step("s1", &json!({ "sessionId": "s1", "update": thought })),
            Some(Step::Thinking {
                text: "Checking diff size",
            })
        );
    }

    #[test]
    fn efforts_order_none_before_minimal_strip_default_and_match_case_insensitively() {
        let session = json!({
            "configOptions": [
                {
                    "id": "variant",
                    "category": "thought_level",
                    "currentValue": "High",
                    "options": [
                        { "value": "high" },
                        { "value": "default" },
                        { "value": "none" },
                        { "value": "minimal" },
                        { "value": "HIGH" },
                    ],
                },
            ],
        });
        let models = Models::of(&session, "opencode");
        let efforts = Efforts::of(&session, &models);
        assert!(efforts.has_config);
        assert_eq!(efforts.config, "variant");
        assert_eq!(efforts.offered, ["none", "minimal", "high"]);
        assert_eq!(efforts.current.as_deref(), Some("High"));
        assert_eq!(efforts.pick("high"), None);
        assert_eq!(efforts.pick("HIGH"), None);
        assert_eq!(efforts.pick("NONE"), Some("none"));
        assert_eq!(efforts.pick("minimal"), Some("minimal"));
        assert_eq!(efforts.pick("max"), None);
    }

    #[test]
    fn efforts_do_not_synthesize_when_config_options_are_present() {
        let session = json!({
            "models": {
                "currentModelId": "gpt-6.3-astra[low]",
                "availableModels": [
                    { "modelId": "gpt-6.3-astra[low]", "name": "6.3 Astra (low)" },
                    { "modelId": "gpt-6.3-astra[high]", "name": "6.3 Astra (high)" },
                ],
            },
            "configOptions": [
                {
                    "id": "model",
                    "category": "model",
                    "currentValue": "opencode/big-pickle",
                    "options": [{ "value": "opencode/big-pickle", "name": "Big Pickle" }],
                },
            ],
        });
        let models = Models::of(&session, "opencode");
        let efforts = Efforts::of(&session, &models);
        assert!(!efforts.has_config);
        assert!(efforts.offered.is_empty());
        assert_eq!(efforts.current, None);
    }

    #[test]
    fn synthesized_model_efforts_preserve_per_model_codex_and_gemini_variants() {
        let codex = json!({
            "models": {
                "currentModelId": "gpt-6.3-astra[low]",
                "availableModels": [
                    { "modelId": "gpt-6.3-astra[ultra]", "name": "6.3 Astra (ultra)" },
                    { "modelId": "gpt-6.3-astra[high]", "name": "6.3 Astra (high)" },
                    { "modelId": "gpt-6.3-astra[low]", "name": "6.3 Astra (low)" },
                    { "modelId": "gpt-6-luna[high]", "name": "6 Luna (high)" },
                    { "modelId": "gpt-6-luna[medium]", "name": "6 Luna (medium)" },
                    { "modelId": "gpt-6-plain", "name": "6 Plain" },
                ],
            },
        });
        let codex_models = Models::of(&codex, "openai");
        assert_eq!(
            codex_models.synthesized_model_efforts(),
            BTreeMap::from([
                (
                    "gpt-6.3-astra".to_owned(),
                    vec!["low".to_owned(), "high".to_owned(), "ultra".to_owned()],
                ),
                (
                    "gpt-6-luna".to_owned(),
                    vec!["medium".to_owned(), "high".to_owned()],
                ),
                ("gpt-6-plain".to_owned(), Vec::new()),
            ])
        );
        assert_eq!(
            codex_models.unified_id_for("gpt-6.3-astra[ultra]"),
            "gpt-6.3-astra"
        );
        assert_eq!(codex_models.unified_id_for("gpt-6-plain"), "gpt-6-plain");

        let gemini = json!({
            "models": {
                "currentModelId": "gemini-4-neon-medium",
                "availableModels": [
                    { "modelId": "gemini-4-neon-high", "name": "Gemini Neon (High)" },
                    { "modelId": "gemini-4-neon-low", "name": "Gemini Neon (Low)" },
                    { "modelId": "gemini-4-neon-medium", "name": "Gemini Neon (Medium)" },
                    { "modelId": "gemini-4-carbon", "name": "Gemini Carbon" },
                ],
            },
        });
        let gemini_models = Models::of(&gemini, "google");
        assert_eq!(
            gemini_models.synthesized_model_efforts(),
            BTreeMap::from([
                (
                    "gemini-4-neon".to_owned(),
                    vec!["low".to_owned(), "medium".to_owned(), "high".to_owned()],
                ),
                ("gemini-4-carbon".to_owned(), Vec::new()),
            ])
        );
        assert_eq!(
            gemini_models.unified_id_for("gemini-4-neon-medium"),
            "gemini-4-neon"
        );

        let no_variants = json!({
            "models": {
                "currentModelId": "fake-large",
                "availableModels": [
                    { "modelId": "fake-large", "name": "Large" },
                    { "modelId": "fake-small", "name": "Small" },
                ],
            },
        });
        assert!(
            Models::of(&no_variants, "anthropic")
                .synthesized_model_efforts()
                .is_empty()
        );
    }

    #[test]
    fn unified_id_for_handles_offered_base_when_current_model_id_is_suffixed() {
        let session = json!({
            "models": {
                "currentModelId": "gpt-6-luna[medium]",
                "availableModels": [
                    { "modelId": "gpt-6-luna[medium]", "name": "6 Luna (medium)" },
                ],
            },
            "configOptions": [
                {
                    "id": "model",
                    "category": "model",
                    "currentValue": "gpt-6-luna",
                    "options": [
                        { "value": "gpt-6-luna", "name": "gpt-6-luna" },
                        { "value": "gpt-6-single-low", "name": "gpt-6-single-low" },
                    ],
                },
            ],
        });
        let models = Models::of(&session, "openai");
        assert_eq!(models.unified_id_for("gpt-6-luna[medium]"), "gpt-6-luna");
        assert_eq!(models.unified_id_for("gpt-6-luna"), "gpt-6-luna");
        assert_eq!(
            models.unified_id_for("gpt-6-single-low"),
            "gpt-6-single-low"
        );
    }
}
