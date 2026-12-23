use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Duration;

use mh_protocol::chat::{ActivityKind, ChiefActivity};
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc, watch};
use tokio::time::{Instant, sleep_until};

use crate::acp::{ASK, Connection, Launch, Notice, Response};
use crate::context::truncate;
use crate::error::{Early, ProviderError};
use crate::host::{Options, Server, kind};
use crate::slack::tool_name;

const CANCEL_GRACE: Duration = Duration::from_secs(10);
const QUOTA_LIMIT: Duration = Duration::from_secs(45);
const DELETE_LIMIT: Duration = Duration::from_secs(10);
const FAILURE_CHARS: usize = 400;
const SUBAGENT_TITLE_CHARS: usize = 60;
const OWN_MESSAGE: &str = "_claude/sdkMessage";
const NOTICE: &str = "\n\n> ";
const LIGHT: &[&str] = &["nano", "lite", "mini", "haiku", "flash", "small", "low"];

pub(crate) struct Setup<'a> {
    pub launch: Launch,
    pub system: &'a str,
    pub model: Wish<'a>,
    pub effort: &'a str,
    pub servers: Vec<Server>,
    pub resume: Option<&'a str>,
    pub limit: Duration,
}

pub(crate) struct Session {
    connection: Connection,
    notices: mpsc::UnboundedReceiver<Notice>,
    held: VecDeque<Notice>,
    activity: Activity,
    subagents: Subagents,
    pub id: String,
    pub resumed: bool,
    pub system_delivered: bool,
    pub model: Option<String>,
    pub models: Vec<String>,
    pub effort: Option<String>,
    pub efforts: Vec<String>,
    pub audio: bool,
    pub image: bool,
    pub quota: bool,
    pub context: Option<(u64, u64)>,
    pub compacted: bool,
    delete: bool,
}

#[derive(Debug, Default)]
struct Subagents {
    real: HashSet<String>,
    real_active: Vec<RealSubagent>,
    aliases: HashMap<String, String>,
    synthetic: Vec<(String, Option<String>)>,
}

#[derive(Debug)]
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

    fn take_synthetic(&mut self, id: &str) -> bool {
        let Some(pos) = self.synthetic.iter().position(|(key, _)| key == id) else {
            return false;
        };
        self.synthetic.remove(pos);
        true
    }

    fn take_matching_synthetic(&mut self, title: &str) -> Option<String> {
        let norm = normalized_title(title)?;
        let pos = self
            .synthetic
            .iter()
            .position(|(_, saved)| saved.as_deref() == Some(norm.as_str()))?;
        Some(self.synthetic.remove(pos).0)
    }

    fn observe_real(&mut self, update: &Value, on: &mut (dyn FnMut(Step<'_>) + Send)) {
        let Some(session_id) = update["sessionId"].as_str() else {
            return;
        };
        let title = update["title"].as_str();
        let state = subagent_state(&update["state"]);
        let linked_tool = ["toolCallId", "parentToolCallId"]
            .iter()
            .find_map(|key| update[key].as_str())
            .filter(|id| !id.is_empty());

        let (id, mut paired) = if let Some(existing) = self.aliases.get(session_id) {
            (existing.clone(), true)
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
        let tracked = self.synthetic.iter().any(|(key, _)| key == id);
        if !tracked && !is_subagent_tool(update) {
            return;
        }
        let title = subagent_title(update, SUBAGENT_TITLE_CHARS);
        let norm = title.as_deref().and_then(normalized_title);
        if !tracked
            && let Some(norm) = norm.as_deref()
            && let Some(real) = self
                .real_active
                .iter_mut()
                .find(|entry| !entry.paired && entry.title.as_deref() == Some(norm))
        {
            real.paired = true;
            self.real.insert(id.to_owned());
            return;
        }
        let state = tool_subagent_state(kind, update["status"].as_str());
        match state {
            SubagentState::Done | SubagentState::Failed => {
                self.take_synthetic(id);
            }
            SubagentState::Running | SubagentState::Unchanged => {
                if let Some((_, saved)) = self.synthetic.iter_mut().find(|(key, _)| key == id) {
                    if norm.is_some() {
                        *saved = norm;
                    }
                } else {
                    self.synthetic.push((id.to_owned(), norm));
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
    tasks: Vec<Task>,
    left: Option<Instant>,
    failure: Option<String>,
    refused: bool,
}

#[derive(Debug)]
struct Task {
    id: String,
    command: bool,
    set_aside: bool,
}

impl Activity {
    fn is_over(&self) -> bool {
        !self.working && !self.waits() && self.left.is_none()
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
}

#[derive(Debug, PartialEq)]
pub(crate) enum Step<'a> {
    Text {
        message: Option<&'a str>,
        text: &'a str,
        notice: bool,
    },
    Thinking,
    Acted,
    Tool {
        kind: &'a str,
        activity: Option<ChiefActivity>,
    },
    ToolFailed {
        text: String,
    },
    Rejected {
        tool: String,
    },
    Plan {
        done: usize,
        active: bool,
        total: usize,
    },
    Subagent {
        id: &'a str,
        title: Option<&'a str>,
        state: SubagentState,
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
        matches!(self, Self::Text { .. } | Self::Tool { .. })
    }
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

impl Session {
    pub(crate) async fn open(setup: Setup<'_>) -> Result<Self, ProviderError> {
        let late = ProviderError::SlowToOpen(setup.launch.label);
        tokio::time::timeout(setup.limit, Self::negotiate(setup))
            .await
            .unwrap_or(Err(late))
    }

    async fn negotiate(setup: Setup<'_>) -> Result<Self, ProviderError> {
        let (connection, notices) = Connection::spawn(&setup.launch)?;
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
        let efforts = Efforts::of(&session);
        let mut opened = Self {
            connection,
            notices,
            held: VecDeque::new(),
            activity: Activity::default(),
            subagents: Subagents::default(),
            id,
            resumed: is_resumed,
            system_delivered: system_prompt != SystemPrompt::FirstPrompt,
            model: choice.current.clone(),
            models: choice.names(),
            effort: efforts.current.clone(),
            efforts: efforts.offered.clone(),
            audio: capabilities["promptCapabilities"]["audio"] == true,
            image: capabilities["promptCapabilities"]["image"] == true,
            quota: capabilities["quota"].is_object(),
            context: None,
            compacted: false,
            delete: capabilities["sessionCapabilities"]["delete"].is_object(),
        };
        opened.choose_model(&choice, setup.model).await?;
        opened.choose_effort(&efforts, setup.effort).await?;
        while let Ok(notice) = opened.notices.try_recv() {
            if notice.method == OWN_MESSAGE {
                opened.take(&notice, &mut |_| {});
            }
        }
        Ok(opened)
    }

    async fn choose_effort(
        &mut self,
        efforts: &Efforts,
        wanted: &str,
    ) -> Result<(), ProviderError> {
        let Some(value) = efforts.pick(wanted) else {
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

    async fn choose_model(
        &mut self,
        models: &Models,
        wanted: Wish<'_>,
    ) -> Result<(), ProviderError> {
        let Some(pick) = models.pick(wanted) else {
            return Ok(());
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
        self.connection.request(method, params).await?;
        self.model = Some(pick.value().to_owned());
        Ok(())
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

    pub(crate) fn send(&self, blocks: Vec<Value>) -> Result<Response, ProviderError> {
        let params = json!({ "sessionId": self.id, "prompt": blocks });
        self.connection.start("session/prompt", params)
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

    pub(crate) async fn wakes(&mut self) -> bool {
        let kept = self.keeps_commands();
        while let Some(notice) = self.notices.recv().await {
            if notice.method == OWN_MESSAGE {
                self.take(&notice, &mut |_| {});
                if kept && !self.keeps_commands() {
                    return true;
                }
                continue;
            }
            let speaks = step(&self.id, &notice.params).is_some_and(|step| step.is_own_work());
            self.held.push_back(notice);
            if speaks && self.activity.working {
                return true;
            }
        }
        false
    }

    pub(crate) async fn finish(
        &mut self,
        prompt: Option<Response>,
        options: &Options,
        stop: &mut watch::Receiver<u64>,
        news: &Notify,
        on: &mut (dyn FnMut(Step<'_>) + Send),
    ) -> Result<End, ProviderError> {
        let result = self.finish_turn(prompt, options, stop, news, on).await;
        if !matches!(&result, Ok(End::Open)) {
            self.subagents.clear_turn();
        }
        result
    }

    async fn finish_turn(
        &mut self,
        mut prompt: Option<Response>,
        options: &Options,
        stop: &mut watch::Receiver<u64>,
        news: &Notify,
        on: &mut (dyn FnMut(Step<'_>) + Send),
    ) -> Result<End, ProviderError> {
        let mut last_sign = Instant::now();
        let mut cancelled = false;
        for notice in std::mem::take(&mut self.held) {
            self.take(&notice, on);
        }
        loop {
            if prompt.is_none() && self.activity.is_over() {
                return match self.activity.failure.take() {
                    Some(message) => Err(ProviderError::Refused { code: 0, message }),
                    None => Ok(End::Done),
                };
            }
            let only_commands = prompt.is_none() && self.activity.waits_only_for_commands();
            let (limit, early) = match self.activity.waits() {
                _ if cancelled => (CANCEL_GRACE, Early::Cancelled),
                _ if only_commands => (options.command_wait, Early::Background),
                true => (options.background_timeout, Early::Background),
                false => (options.turn_idle_timeout, Early::Silent),
            };
            let deadline = last_sign + limit;
            let follow_up = self.activity.left.map(|left| left + options.follow_up_wait);
            tokio::select! {
                biased;
                () = stopped(stop), if !cancelled => {
                    cancelled = true;
                    last_sign = Instant::now();
                    self.connection.notify("session/cancel", json!({ "sessionId": self.id }));
                    on(Step::Stopping);
                    if prompt.is_none() {
                        return Ok(End::Cancelled);
                    }
                }
                Some(notice) = self.notices.recv() => {
                    if !cancelled {
                        last_sign = Instant::now();
                    }
                    self.take(&notice, on);
                }
                reply = answer(&mut prompt) => {
                    while let Ok(notice) = self.notices.try_recv() {
                        self.take(&notice, on);
                    }
                    if cancelled {
                        return Ok(End::Cancelled);
                    }
                    check_reason(&reply?)?;
                    prompt = None;
                    self.activity.refused = false;
                    if std::mem::take(&mut self.activity.speaking) && self.at_work() {
                        on(Step::Answered);
                    }
                }
                () = self.connection.closed(), if prompt.is_none() => {
                    if !only_commands {
                        return Err(ProviderError::Stopped);
                    }
                    self.activity.set_aside();
                }
                () = news.notified(), if prompt.is_none() && !self.activity.speaking => {
                    return Ok(End::Open);
                }
                () = sleep_until(follow_up.unwrap_or(deadline)), if follow_up.is_some() => {
                    self.activity.left = None;
                }
                () = sleep_until(deadline) => {
                    if cancelled {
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
        if notice.method == OWN_MESSAGE {
            if let Some(step) = self.activity.take(&notice.params["message"]) {
                on(step);
            }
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
        if is_root
            && update["sessionUpdate"] == "usage_update"
            && let (Some(used), Some(size)) = (update["used"].as_u64(), update["size"].as_u64())
        {
            self.context = Some((used, size));
        }
        if let Some(step) = step(&self.id, &notice.params) {
            self.activity.speaking |= step.is_own_work();
            self.compacted |= step == Step::Compacted;
            on(step);
        }
        if is_root {
            self.subagents.observe_tool(update, on);
        }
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
            title: update["title"].as_str(),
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
        "agent_thought_chunk" => Some(Step::Thinking),
        "tool_call_update" if update["status"] == "failed" => Some(Step::ToolFailed {
            text: failure(update),
        }),
        "tool_call" => Some(Step::Tool {
            kind: update["kind"].as_str().unwrap_or("other"),
            activity: describe_tool(update),
        }),
        "tool_call_update"
            if !matches!(update["status"].as_str(), Some("completed" | "failed")) =>
        {
            let activity = describe_tool(update)?;
            Some(Step::Tool {
                kind: update["kind"].as_str().unwrap_or("other"),
                activity: Some(activity),
            })
        }
        "plan" => {
            let entries = update["entries"].as_array()?;
            let count = |status: &str| entries.iter().filter(|e| e["status"] == status).count();
            Some(Step::Plan {
                done: count("completed"),
                active: count("in_progress") > 0,
                total: entries.len(),
            })
        }
        "compaction_update" if update["status"] == "completed" => Some(Step::Compacted),
        _ => None,
    }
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

fn subagent_title(update: &Value, max_chars: usize) -> Option<String> {
    let raw = &update["rawInput"];
    ["Role", "role", "description", "project"]
        .iter()
        .find_map(|key| raw[key].as_str().and_then(|s| short_target(s, max_chars)))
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
    if let Some(options) = &setup.launch.rules.options {
        params["_meta"]["claudeCode"] = json!({
            "options": options,
            "emitRawSDKMessages": [
                { "type": "system", "subtype": "session_state_changed" },
                { "type": "system", "subtype": "background_tasks_changed" },
                { "type": "result" },
            ],
        });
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

struct Models {
    current: Option<String>,
    listed: Vec<String>,
    config: String,
    offered: Vec<String>,
    prefix: Option<&'static str>,
}

impl Models {
    fn of(session: &Value, provider: &str) -> Self {
        let prefix = kind(provider).and_then(|kind| kind.model_prefix);
        let own = |id: &str| prefix.is_none_or(|prefix| id.starts_with(prefix));
        let listed = &session["models"];
        let option = session["configOptions"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|option| option["category"] == "model");
        let mut offered = Vec::new();
        if let Some(option) = option {
            collect_values(&option["options"], &mut offered);
        }
        offered.retain(|id| own(id));
        Self {
            current: listed["currentModelId"]
                .as_str()
                .or_else(|| option.and_then(|option| option["currentValue"].as_str()))
                .map(str::to_owned),
            listed: listed["availableModels"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|model| model["modelId"].as_str())
                .filter(|id| own(id))
                .map(str::to_owned)
                .collect(),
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

    fn names(&self) -> Vec<String> {
        let ids = if self.listed.is_empty() {
            &self.offered
        } else {
            &self.listed
        };
        let short = |id: &String| match self.prefix {
            Some(_) => id.rsplit('/').next().unwrap_or(id).to_owned(),
            None => id.clone(),
        };
        ids.iter().map(short).collect()
    }

    fn pick(&self, wish: Wish<'_>) -> Option<Pick> {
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
                return self.pick(Wish::Model(&lightest));
            }
        };
        let find = |ids: &[String]| {
            ids.iter()
                .find(|id| *id == wanted)
                .or_else(|| ids.iter().find(|id| id.rsplit('/').next() == Some(wanted)))
                .cloned()
        };
        let option = |value| Pick::Option {
            config: self.config.clone(),
            value,
        };
        let current = self.current.as_deref().unwrap_or("");
        if !wanted.is_empty() {
            let found = find(&self.listed)
                .map(Pick::Model)
                .or_else(|| find(&self.offered).map(option));
            match found {
                Some(pick) if pick.value() == current => return None,
                Some(pick) => return Some(pick),
                None => tracing::warn!(wanted, current, "the provider does not offer that model"),
            }
        }
        if self.prefix.is_none_or(|prefix| current.starts_with(prefix)) {
            return None;
        }
        self.offered.first().cloned().map(option)
    }
}

const EFFORT_KEYS: &[&str] = &["thought_level", "thinking", "reasoning_effort", "effort"];

struct Efforts {
    config: String,
    current: Option<String>,
    offered: Vec<String>,
}

impl Efforts {
    fn of(session: &Value) -> Self {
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
        Self {
            config: option
                .and_then(|opt| opt["id"].as_str())
                .unwrap_or("thought_level")
                .to_owned(),
            current: option
                .and_then(|opt| opt["currentValue"].as_str())
                .map(str::to_owned),
            offered,
        }
    }

    fn pick(&self, wanted: &str) -> Option<&str> {
        let wanted = wanted.trim();
        if wanted.is_empty() || self.current.as_deref() == Some(wanted) {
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
                { "status": "completed" }, { "status": "completed" },
                { "status": "in_progress" }, { "status": "pending" },
            ],
        });
        assert_eq!(
            step("r", &update("r", plan)),
            Some(Step::Plan {
                done: 2,
                active: true,
                total: 4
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
                text: "Bash: exit 1".to_owned()
            })
        );
    }

    fn models(provider: &str) -> Models {
        Models::of(
            &json!({
                "models": {
                    "currentModelId": "neon-high",
                    "availableModels": [{ "modelId": "neon-high" }, { "modelId": "neon-low" }],
                },
                "configOptions": [{
                    "id": "model",
                    "category": "model",
                    "currentValue": "neon",
                    "options": [
                        { "value": "neon" },
                        { "group": "more", "options": [{ "value": "carbon" }] },
                    ],
                }],
            }),
            provider,
        )
    }

    #[test]
    fn a_model_is_set_where_the_provider_offers_it() {
        let models = models("google");
        assert_eq!(
            models.pick(Wish::Model("neon-low")),
            Some(Pick::Model("neon-low".to_owned()))
        );
        assert_eq!(
            models.pick(Wish::Model("carbon")),
            Some(Pick::Option {
                config: "model".to_owned(),
                value: "carbon".to_owned()
            })
        );
        assert_eq!(models.pick(Wish::Model("neon-high")), None);
        assert_eq!(models.pick(Wish::Model("not-offered")), None);
        assert_eq!(models.pick(Wish::Model("")), None);
        assert_eq!(models.names(), ["neon-high", "neon-low"]);
    }

    #[test]
    fn a_light_model_comes_from_what_the_provider_reports() {
        let models = models("google");
        let light = |wanted| {
            models
                .pick(Wish::Light(wanted))
                .map(|pick| pick.value().to_owned())
        };
        assert_eq!(light("gemini-3-flash").as_deref(), Some("neon-low"));
        assert_eq!(light("").as_deref(), Some("neon-low"));
        assert_eq!(light("neon-high"), None);
        let names = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            lightest(&names(&["opus", "claude-haiku-5-5"])).as_deref(),
            Some("claude-haiku-5-5")
        );
        assert_eq!(lightest(&names(&["flashy", "lower"])), None);
    }

    #[test]
    fn fireworks_never_runs_a_model_of_another_provider() {
        let models = Models::of(
            &json!({
                "configOptions": [{
                    "id": "model",
                    "category": "model",
                    "currentValue": "amazon-bedrock/x",
                    "options": [
                        { "value": "amazon-bedrock/x" },
                        { "value": "fireworks-ai/accounts/fireworks/models/deepseek" },
                        { "value": "fireworks-ai/accounts/fireworks/models/glm" },
                    ],
                }],
            }),
            "fireworks",
        );
        assert_eq!(models.names(), ["deepseek", "glm"]);
        for (wanted, expected) in [
            ("glm", "glm"),
            ("", "deepseek"),
            ("amazon-bedrock/x", "deepseek"),
        ] {
            let pick = models.pick(Wish::Model(wanted)).unwrap();
            assert!(pick.value().ends_with(expected), "{wanted}: {pick:?}");
        }
        assert!(!models.only_foreign());
        let foreign = json!({ "configOptions": [{
            "category": "model",
            "currentValue": "amazon-bedrock/x",
            "options": [{ "value": "amazon-bedrock/x" }],
        }]});
        assert!(Models::of(&foreign, "fireworks").only_foreign());
        assert!(!Models::of(&foreign, "google").only_foreign());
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
                    { "value": "low" },
                    { "value": "medium" },
                    { "value": "high" },
                    { "value": "max" },
                ],
            }],
        });
        let efforts = Efforts::of(&session);
        assert_eq!(efforts.config, "thought_level");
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
                Some(Step::Thinking) => Some(ChiefActivity {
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
                    Some("Codebase Researcher".to_owned()),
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
    fn synthetic_subagent_titles_follow_field_priority_and_cleanup() {
        assert_eq!(
            subagent_title(
                &json!({ "rawInput": { "Role": "  Lead  \nignored", "description": "Other" } }),
                SUBAGENT_TITLE_CHARS,
            ),
            Some("Lead".to_owned())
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
}
