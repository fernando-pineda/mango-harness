use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::acp::{ASK, Connection, Launch, Notice, ProviderError, Response};
use crate::context::truncate;
use crate::host::{Server, kind};
use crate::slack::tool_name;

const CANCEL_GRACE: Duration = Duration::from_secs(10);
const QUOTA_LIMIT: Duration = Duration::from_secs(45);
const DELETE_LIMIT: Duration = Duration::from_secs(10);
const FAILURE_CHARS: usize = 400;
const LIGHT: &[&str] = &["nano", "lite", "mini", "haiku", "flash", "small", "low"];

pub(crate) struct Setup<'a> {
    pub launch: Launch,
    pub system: &'a str,
    pub model: Wish<'a>,
    pub servers: Vec<Server>,
    pub resume: Option<&'a str>,
    pub limit: Duration,
}

pub(crate) struct Session {
    connection: Connection,
    notices: mpsc::UnboundedReceiver<Notice>,
    pub id: String,
    pub resumed: bool,
    pub system_delivered: bool,
    pub model: Option<String>,
    pub models: Vec<String>,
    pub audio: bool,
    pub quota: bool,
    pub context: Option<(u64, u64)>,
    delete: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wish<'a> {
    Model(&'a str),
    Light(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    Done,
    Cancelled,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Step<'a> {
    Text {
        message: Option<&'a str>,
        text: &'a str,
    },
    Tool {
        kind: &'a str,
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
    Stopping,
    Quota(&'a Value),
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
        let late = format!(
            "el proveedor {} no abrió la sesión a tiempo; revisa que su CLI tenga la sesión iniciada",
            setup.launch.provider
        );
        tokio::time::timeout(setup.limit, Self::negotiate(setup))
            .await
            .unwrap_or(Err(ProviderError::Setup(late)))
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
            return Err(ProviderError::Setup(format!(
                "la CLI del proveedor {0} no ofrece modelos de {0}; agrega su clave en esa CLI",
                setup.launch.provider
            )));
        }
        let mut opened = Self {
            connection,
            notices,
            id,
            resumed: is_resumed,
            system_delivered: system_prompt != SystemPrompt::FirstPrompt,
            model: choice.current.clone(),
            models: choice.names(),
            audio: capabilities["promptCapabilities"]["audio"] == true,
            quota: capabilities["quota"].is_object(),
            context: None,
            delete: capabilities["sessionCapabilities"]["delete"].is_object(),
        };
        opened.choose_model(&choice, setup.model).await?;
        while opened.notices.try_recv().is_ok() {}
        Ok(opened)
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

    pub(crate) async fn closed(&self) {
        self.connection.closed().await;
    }

    pub(crate) async fn quota(&self) -> Result<Value, ProviderError> {
        let request = self.connection.request("quota/status", json!({}));
        tokio::time::timeout(QUOTA_LIMIT, request)
            .await
            .unwrap_or(Err(ProviderError::EndedEarly("dejó de responder")))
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

    pub(crate) fn send(&self, blocks: Value) -> Result<Response, ProviderError> {
        let params = json!({ "sessionId": self.id, "prompt": blocks });
        self.connection.start("session/prompt", params)
    }

    pub(crate) async fn finish(
        &mut self,
        mut response: Response,
        idle: Duration,
        stop: &mut watch::Receiver<u64>,
        on: &mut (dyn FnMut(Step<'_>) + Send),
    ) -> Result<End, ProviderError> {
        let mut deadline = Instant::now() + idle;
        let mut cancelled = false;
        let result = loop {
            tokio::select! {
                biased;
                () = stopped(stop), if !cancelled => {
                    cancelled = true;
                    deadline = Instant::now() + CANCEL_GRACE;
                    self.connection.notify("session/cancel", json!({ "sessionId": self.id }));
                    on(Step::Stopping);
                }
                Some(notice) = self.notices.recv() => {
                    if !cancelled {
                        deadline = Instant::now() + idle;
                    }
                    take(&self.id, &mut self.context, &notice, on);
                }
                result = &mut response => break result.unwrap_or(Err(ProviderError::Stopped)),
                () = tokio::time::sleep_until(deadline) => {
                    if cancelled {
                        return Ok(End::Cancelled);
                    }
                    return Err(ProviderError::EndedEarly("dejó de responder"));
                }
            }
        };
        while let Ok(notice) = self.notices.try_recv() {
            take(&self.id, &mut self.context, &notice, on);
        }
        match (result, cancelled) {
            (_, true) => Ok(End::Cancelled),
            (Ok(reply), false) => match reply["stopReason"].as_str() {
                Some("refusal") => Err(ProviderError::EndedEarly("el modelo no quiso continuar")),
                Some("max_turn_requests") => Err(ProviderError::EndedEarly(
                    "llegó al límite de peticiones de un turno",
                )),
                Some("cancelled") => {
                    Err(ProviderError::EndedEarly("canceló el turno por su cuenta"))
                }
                _ => Ok(End::Done),
            },
            (Err(error), false) => Err(error),
        }
    }
}

fn take(
    root: &str,
    context: &mut Option<(u64, u64)>,
    notice: &Notice,
    on: &mut (dyn FnMut(Step<'_>) + Send),
) {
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
    if notice.params["sessionId"] == root
        && update["sessionUpdate"] == "usage_update"
        && let (Some(used), Some(size)) = (update["used"].as_u64(), update["size"].as_u64())
    {
        *context = Some((used, size));
    }
    if let Some(step) = step(root, &notice.params) {
        on(step);
    }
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
        }),
        "tool_call_update" if update["status"] == "failed" => Some(Step::ToolFailed {
            text: failure(update),
        }),
        "tool_call" => Some(Step::Tool {
            kind: update["kind"].as_str().unwrap_or("other"),
        }),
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
        params["_meta"]["claudeCode"]["options"] = options.clone();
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

pub(crate) fn text_blocks(text: &str) -> Value {
    json!([{ "type": "text", "text": text }])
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
                text: "hola"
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
}
