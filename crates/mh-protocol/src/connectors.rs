use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

pub const CUSTOM_SERVER: &str = "custom";
pub const DEFAULT_WATCHER_POLL_SECS: u64 = 30;
pub const SLACK_EVENT_DM: &str = "dm";
pub const SLACK_EVENT_MENTION: &str = "mention";
pub const SLACK_EVENT_CHANNEL_MESSAGES: &str = "channel_messages";
pub const SLACK_EVENTS: &[&str] = &[
    SLACK_EVENT_DM,
    SLACK_EVENT_MENTION,
    SLACK_EVENT_CHANNEL_MESSAGES,
];
pub const GITHUB_EVENTS: &[&str] = &["pull_request", "issues", "check_run", "push", "release"];
pub const SENTRY_EVENTS: &[&str] = &["error", "issue", "metric_alert"];

fn default_poll_secs() -> u64 {
    DEFAULT_WATCHER_POLL_SECS
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    Remote,
    Stdio,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub enabled: bool,
    #[serde(default)]
    pub blocked: bool,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<&str> for Secret {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Credentials {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<Secret>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<Secret>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, Secret>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub variables: BTreeMap<String, Secret>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scopes: Option<Vec<String>>,
}

impl Credentials {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn merge(&mut self, given: Self) {
        fn replace<T>(stored: &mut Option<T>, given: Option<T>, is_empty: impl Fn(&T) -> bool) {
            if given.is_some() {
                *stored = given.filter(|value| !is_empty(value));
            }
        }
        fn replace_each(stored: &mut BTreeMap<String, Secret>, given: BTreeMap<String, Secret>) {
            stored.extend(given);
            stored.retain(|_, value| !value.is_empty());
        }
        replace(&mut self.client_id, given.client_id, String::is_empty);
        replace(
            &mut self.client_secret,
            given.client_secret,
            Secret::is_empty,
        );
        replace(&mut self.token, given.token, Secret::is_empty);
        replace(&mut self.scopes, given.scopes, Vec::is_empty);
        replace_each(&mut self.headers, given.headers);
        replace_each(&mut self.variables, given.variables);
    }

    pub fn names(&self) -> Vec<Credential> {
        let mut names = Vec::new();
        self.update(&mut names);
        names
    }

    pub fn update(&self, stored: &mut Vec<Credential>) {
        let secret = |value: &Option<Secret>| value.as_ref().map(|v| !v.is_empty());
        let named = |values: &BTreeMap<String, Secret>, credential: fn(String) -> Credential| {
            let values = values.iter();
            values
                .map(|(name, value)| (credential(name.clone()), Some(!value.is_empty())))
                .collect::<Vec<_>>()
        };
        let id = self.client_id.as_ref().map(|id| !id.is_empty());
        let scopes = self.scopes.as_ref().map(|scopes| !scopes.is_empty());
        let given = [
            (Credential::ClientId, id),
            (Credential::ClientSecret, secret(&self.client_secret)),
            (Credential::Token, secret(&self.token)),
            (Credential::Scopes, scopes),
        ]
        .into_iter()
        .chain(named(&self.headers, Credential::Header))
        .chain(named(&self.variables, Credential::Variable));
        for (credential, filled) in given.filter_map(|(c, filled)| Some((c, filled?))) {
            stored.retain(|c| *c != credential);
            if filled {
                stored.push(credential);
            }
        }
        stored.sort();
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "type", content = "name", rename_all = "snake_case")]
pub enum Credential {
    ClientId,
    ClientSecret,
    Token,
    Header(String),
    Variable(String),
    Scopes,
}

impl Credential {
    pub fn is_covered_by(&self, stored: &[Self]) -> bool {
        let signs_in = |c: &Self| matches!(c, Self::Token | Self::Header(_));
        stored.contains(self)
            || (matches!(self, Self::ClientId | Self::ClientSecret) && stored.iter().any(signs_in))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub endpoint: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub added: bool,
    pub transport: Transport,
    pub connected: bool,
    pub exposed: bool,
    pub summary: String,
    pub tools: Vec<Tool>,
    #[serde(default)]
    pub authorization_url: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub credentials: Vec<Credential>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<Credential>,
}

impl Server {
    fn with_credentials(mut self, credentials: &Credentials) -> Self {
        credentials.update(&mut self.credentials);
        let stored = &self.credentials;
        self.missing.retain(|c| !c.is_covered_by(stored));
        self.connected = self.missing.is_empty();
        self
    }

    fn with_tool(mut self, name: &str, enabled: bool) -> Option<Self> {
        let tool = self.tools.iter_mut().find(|t| t.name == name)?;
        tool.blocked = false;
        tool.enabled = enabled;
        Some(self)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GatewayStatus {
    #[default]
    Starting,
    Ready,
    Down,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatcherSource {
    #[default]
    Webhook,
    Github,
    Sentry,
    Slack,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatcherStatus {
    #[default]
    Idle,
    Debouncing,
    Evaluating,
    Dismissed,
    Escalated,
    Error,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatcherRouting {
    #[default]
    NotifyChiefIfActionable,
    AlwaysNotifyChief,
    DispatchToProject,
    NotifyBot,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WatcherDecision {
    pub id: String,
    pub source: String,
    pub passed: bool,
    pub summary: String,
    pub at: i64,
}

pub const MAX_WATCHER_DECISIONS: usize = 20;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WatcherConfig {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub source: WatcherSource,
    pub connector: String,
    pub filter: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<Vec<String>>,
    pub debounce_secs: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll_secs: Option<u64>,
    pub provider: String,
    pub model: String,
    pub effort: String,
    pub routing: WatcherRouting,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_active_agents: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluator_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summarize: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret: Option<Secret>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Watcher {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub source: WatcherSource,
    pub connector: String,
    pub filter: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channels: Vec<String>,
    pub debounce_secs: u64,
    #[serde(default = "default_poll_secs")]
    pub poll_secs: u64,
    pub provider: String,
    pub model: String,
    pub effort: String,
    pub routing: WatcherRouting,
    #[serde(default = "default_true")]
    pub update_active_agents: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluator_agent: Option<String>,
    #[serde(default = "default_true")]
    pub summarize: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instructions: String,
    pub has_secret: bool,
    pub status: WatcherStatus,
    pub grouped_events: u64,
    #[serde(default)]
    pub passed_count: u64,
    #[serde(default)]
    pub filtered_count: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_decisions: Vec<WatcherDecision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub escalated_to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routed_agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_event_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_evaluated_at: Option<i64>,
}

impl Default for Watcher {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            enabled: false,
            source: WatcherSource::default(),
            connector: String::new(),
            filter: String::new(),
            events: Vec::new(),
            channels: Vec::new(),
            debounce_secs: 0,
            poll_secs: DEFAULT_WATCHER_POLL_SECS,
            provider: String::new(),
            model: String::new(),
            effort: String::new(),
            routing: WatcherRouting::default(),
            update_active_agents: true,
            target_project: None,
            bot_id: None,
            evaluator_agent: None,
            summarize: true,
            instructions: String::new(),
            has_secret: false,
            status: WatcherStatus::default(),
            grouped_events: 0,
            passed_count: 0,
            filtered_count: 0,
            recent_decisions: Vec::new(),
            last_summary: None,
            escalated_to: None,
            routed_agent: None,
            last_event_at: None,
            last_evaluated_at: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub gateway_url: String,
    pub status: GatewayStatus,
    pub servers: Vec<Server>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub watchers: Vec<Watcher>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    Connect {
        server: String,
        #[serde(default, skip_serializing_if = "Credentials::is_empty")]
        credentials: Credentials,
    },
    CompleteAuthorization {
        callback_url: String,
    },
    Disconnect {
        server: String,
    },
    AddServer {
        name: Option<String>,
        target: String,
        #[serde(default, skip_serializing_if = "Credentials::is_empty")]
        credentials: Credentials,
    },
    SetExposed {
        server: String,
        exposed: bool,
    },
    SetToolEnabled {
        server: String,
        tool: String,
        enabled: bool,
    },
    UpsertWatcher(Box<WatcherConfig>),
    RemoveWatcher {
        id: String,
    },
    SetWatcherEnabled {
        id: String,
        enabled: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    Gateway { url: String, status: GatewayStatus },
    ServerUpserted(Server),
    ServerRemoved { id: String },
    WatcherUpserted(Box<Watcher>),
    WatcherRemoved { id: String },
}

impl Command {
    pub fn may_hold_secrets(&self) -> bool {
        match self {
            Self::Connect { credentials, .. } => !credentials.is_empty(),
            Self::AddServer { .. } | Self::CompleteAuthorization { .. } => true,
            Self::UpsertWatcher(config) => config.secret.as_ref().is_some_and(|s| !s.is_empty()),
            Self::Disconnect { .. }
            | Self::SetExposed { .. }
            | Self::SetToolEnabled { .. }
            | Self::RemoveWatcher { .. }
            | Self::SetWatcherEnabled { .. } => false,
        }
    }

    pub fn event(&self, state: &State) -> Option<Event> {
        let current = |id: &str| state.servers.iter().find(|s| s.id == id).cloned();
        let next = match self {
            Self::Connect {
                server,
                credentials,
            } if server != CUSTOM_SERVER => current(server)?.with_credentials(credentials),
            Self::Disconnect { server } => Server {
                connected: false,
                authorization_url: None,
                ..current(server)?
            },
            Self::SetExposed { server, exposed } => Server {
                exposed: *exposed,
                ..current(server)?
            },
            Self::SetToolEnabled {
                server,
                tool,
                enabled,
            } => current(server)?.with_tool(tool, *enabled)?,
            Self::SetWatcherEnabled { id, enabled } => {
                let mut watcher = state.watchers.iter().find(|w| w.id == *id)?.clone();
                watcher.enabled = *enabled;
                return Some(Event::WatcherUpserted(Box::new(watcher)));
            }
            Self::RemoveWatcher { id } => {
                return Some(Event::WatcherRemoved { id: id.clone() });
            }
            Self::Connect { .. }
            | Self::CompleteAuthorization { .. }
            | Self::AddServer { .. }
            | Self::UpsertWatcher(_) => {
                return None;
            }
        };
        Some(Event::ServerUpserted(next))
    }
}

impl State {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::Gateway { url, status } => {
                self.gateway_url = url.clone();
                self.status = *status;
            }
            Event::ServerUpserted(s) => match self.servers.iter_mut().find(|x| x.id == s.id) {
                Some(x) => *x = s.clone(),
                None => self.servers.push(s.clone()),
            },
            Event::ServerRemoved { id } => self.servers.retain(|s| &s.id != id),
            Event::WatcherUpserted(w) => match self.watchers.iter_mut().find(|x| x.id == w.id) {
                Some(x) => *x = (**w).clone(),
                None => self.watchers.push((**w).clone()),
            },
            Event::WatcherRemoved { id } => self.watchers.retain(|w| &w.id != id),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn tool(name: &str, enabled: bool, blocked: bool) -> Tool {
        Tool {
            name: name.into(),
            description: String::new(),
            enabled,
            blocked,
        }
    }

    fn state() -> State {
        let tools = vec![
            tool("slack_send_message_draft", true, false),
            tool("slack_read_channel", true, false),
            tool("slack_send_message", false, true),
            tool("slack_schedule_message", false, true),
        ];
        let slack = Server {
            id: "slack".into(),
            name: "Slack".into(),
            endpoint: "mcp.slack.com/mcp".into(),
            added: false,
            transport: Transport::Remote,
            connected: false,
            exposed: true,
            summary: String::new(),
            tools,
            authorization_url: None,
            credentials: Vec::new(),
            missing: Vec::new(),
        };
        let custom = Server {
            id: CUSTOM_SERVER.into(),
            ..slack.clone()
        };
        State {
            servers: vec![slack, custom],
            ..State::default()
        }
    }

    fn set_tool(tool: &str, enabled: bool) -> Command {
        Command::SetToolEnabled {
            server: "slack".into(),
            tool: tool.into(),
            enabled,
        }
    }

    fn slack_after(command: &Command) -> Server {
        let mut state = state();
        let event = command.event(&state).unwrap();
        state.apply(&event);
        state.servers.swap_remove(0)
    }

    #[test]
    fn legacy_blocked_tools_can_be_enabled_and_cleared() {
        for tool in ["slack_send_message", "slack_schedule_message"] {
            let slack = slack_after(&set_tool(tool, true));
            let updated = slack.tools.iter().find(|t| t.name == tool).unwrap();
            assert!(updated.enabled && !updated.blocked, "{tool}");
        }
    }

    #[test]
    fn toggling_a_tool_is_predicted() {
        let slack = slack_after(&set_tool("slack_read_channel", false));
        assert!(!slack.tools[1].enabled);
    }

    #[test]
    fn connection_and_exposure_are_predicted() {
        let server = || "slack".to_owned();
        let connect = Command::Connect {
            server: server(),
            credentials: Credentials::default(),
        };
        assert!(slack_after(&connect).connected);
        assert!(!slack_after(&Command::Disconnect { server: server() }).connected);
        let hide = Command::SetExposed {
            server: server(),
            exposed: false,
        };
        assert!(!slack_after(&hide).exposed);
    }

    #[test]
    fn commands_only_the_daemon_can_answer_predict_nothing() {
        for command in [
            Command::Connect {
                server: CUSTOM_SERVER.into(),
                credentials: Credentials::default(),
            },
            Command::Connect {
                server: "missing".into(),
                credentials: Credentials::default(),
            },
            Command::AddServer {
                name: None,
                target: "https://mcp.example.com/mcp".into(),
                credentials: Credentials::default(),
            },
            Command::CompleteAuthorization {
                callback_url: "http://localhost:8080/oauth/callback".into(),
            },
            set_tool("missing", true),
        ] {
            assert_eq!(command.event(&state()), None, "{command:?}");
        }
    }

    fn filled() -> Credentials {
        Credentials {
            client_id: Some("app".into()),
            client_secret: Some("hidden-1".into()),
            token: Some("".into()),
            headers: [("X-Key".to_owned(), "hidden-2".into())].into(),
            variables: [("DATABASE_URI".to_owned(), "hidden-3".into())].into(),
            scopes: Some(vec!["read".into()]),
        }
    }

    #[test]
    fn a_server_shows_the_names_of_its_credentials_but_never_the_values() {
        let connect = Command::Connect {
            server: "slack".into(),
            credentials: filled(),
        };
        let slack = slack_after(&connect);
        let names = json!([
            { "type": "client_id" },
            { "type": "client_secret" },
            { "type": "header", "name": "X-Key" },
            { "type": "variable", "name": "DATABASE_URI" },
            { "type": "scopes" }
        ]);
        assert_eq!(json!(slack.credentials), names);
        for text in [json!(slack).to_string(), format!("{connect:?}")] {
            assert!(!text.contains("hidden"), "{text}");
        }
        let sent: Command = serde_json::from_value(json!(connect)).unwrap();
        assert_eq!(sent, connect);
    }

    #[test]
    fn an_empty_value_deletes_a_credential() {
        let header = |name: &str| Credential::Header(name.into());
        let mut stored = vec![Credential::Token, header("X-Key"), header("X-Other")];
        filled().update(&mut stored);
        assert!(!stored.contains(&Credential::Token));
        assert_eq!(stored.iter().filter(|c| **c == header("X-Key")).count(), 1);
        assert!(stored.contains(&header("X-Other")));
        Credentials::default().update(&mut stored);
        assert_eq!(stored.len(), 6);

        let mut values = Credentials {
            token: Some("old".into()),
            headers: [("X-Other".to_owned(), "kept".into())].into(),
            ..Credentials::default()
        };
        values.merge(filled());
        assert_eq!(values.names(), stored);
        assert_eq!(values.client_secret, filled().client_secret);
        values.merge(Credentials::default());
        assert_eq!(values.names(), stored);
    }

    #[test]
    fn a_server_connects_once_nothing_is_missing() {
        let mut state = state();
        state.servers[0].missing = vec![Credential::ClientId, Credential::ClientSecret];
        let after = |credentials| {
            let server = "slack".into();
            let connect = Command::Connect {
                server,
                credentials,
            };
            let Some(Event::ServerUpserted(slack)) = connect.event(&state) else {
                panic!("a known server is predicted");
            };
            (slack.connected, slack.missing)
        };
        let id = Credentials {
            client_id: Some("app".into()),
            ..Credentials::default()
        };
        let token = Credentials {
            token: Some("t".into()),
            ..Credentials::default()
        };
        assert_eq!(after(id), (false, vec![Credential::ClientSecret]));
        assert_eq!(after(token), (true, vec![]));
        assert_eq!(after(filled()), (true, vec![]));
    }

    #[test]
    fn commands_without_credentials_keep_their_old_form() {
        let connect = json!({ "type": "connect", "data": { "server": "linear" } });
        let add = json!({ "type": "add_server", "data": { "name": null, "target": "npx x" } });
        for old in [connect, add] {
            let command: Command = serde_json::from_value(old.clone()).unwrap();
            assert_eq!(json!(command), old);
        }
    }

    #[test]
    fn state_saved_before_the_policy_fields_still_loads() {
        let tool: Tool =
            serde_json::from_str(r#"{"name":"a","description":"","enabled":true}"#).unwrap();
        assert!(!tool.blocked);
    }

    #[test]
    fn state_saved_before_watchers_still_loads_006_compat() {
        let state: State = serde_json::from_str(
            r#"{"gateway_url":"http://127.0.0.1:8080/mcp","status":"ready","servers":[]}"#,
        )
        .unwrap();
        assert!(state.watchers.is_empty());
        let minimal_watcher: Watcher = serde_json::from_str(r#"{"id":"w1"}"#).unwrap();
        assert_eq!(minimal_watcher.id, "w1");
        assert_eq!(minimal_watcher.source, WatcherSource::Webhook);
        assert_eq!(minimal_watcher.status, WatcherStatus::Idle);
        assert_eq!(
            minimal_watcher.routing,
            WatcherRouting::NotifyChiefIfActionable
        );
        assert!(!minimal_watcher.has_secret);
        assert_eq!(minimal_watcher.grouped_events, 0);
        assert_eq!(minimal_watcher.poll_secs, DEFAULT_WATCHER_POLL_SECS);
        assert!(minimal_watcher.update_active_agents);
        assert_eq!(minimal_watcher.routed_agent, None);
        assert!(minimal_watcher.events.is_empty());
        assert!(minimal_watcher.channels.is_empty());
        let poll_off: Watcher = serde_json::from_str(
            r#"{"id":"w2","poll_secs":0,"update_active_agents":false,"routed_agent":"brisa-1"}"#,
        )
        .unwrap();
        assert_eq!(poll_off.poll_secs, 0);
        assert!(!poll_off.update_active_agents);
        assert_eq!(poll_off.routed_agent.as_deref(), Some("brisa-1"));

        let old_cfg: WatcherConfig =
            serde_json::from_str(r#"{"id":"w1","name":"Sentry","enabled":true}"#).unwrap();
        assert_eq!(old_cfg.update_active_agents, None);
        assert!(
            !json!(old_cfg)
                .as_object()
                .unwrap()
                .contains_key("update_active_agents")
        );
        let explicit_off: WatcherConfig = serde_json::from_str(
            r#"{"id":"w1","name":"Sentry","enabled":true,"update_active_agents":false}"#,
        )
        .unwrap();
        assert_eq!(explicit_off.update_active_agents, Some(false));

        let slack_watcher: Watcher = serde_json::from_str(
            r##"{"id":"w3","source":"slack","events":["dm","mention","channel_messages"],"channels":["#comsec-shield"]}"##,
        )
        .unwrap();
        assert_eq!(
            slack_watcher.events,
            vec!["dm", "mention", "channel_messages"]
        );
        assert_eq!(slack_watcher.channels, vec!["#comsec-shield"]);
    }

    #[test]
    fn watcher_secret_is_never_printed_in_debug() {
        let cmd = Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "w1".into(),
            name: "Sentry".into(),
            enabled: true,
            source: WatcherSource::Sentry,
            secret: Some("super-secret-value".into()),
            ..WatcherConfig::default()
        }));
        assert!(cmd.may_hold_secrets());
        assert!(!format!("{cmd:?}").contains("super-secret-value"));
    }

    #[test]
    fn watcher_toggle_and_remove_are_predicted() {
        let mut s = state();
        let watcher = Watcher {
            id: "sentry".into(),
            name: "Sentry".into(),
            enabled: true,
            source: WatcherSource::Sentry,
            ..Watcher::default()
        };
        s.apply(&Event::WatcherUpserted(Box::new(watcher)));
        assert_eq!(s.watchers.len(), 1);
        assert!(s.watchers[0].enabled);

        let off = Command::SetWatcherEnabled {
            id: "sentry".into(),
            enabled: false,
        };
        let ev = off.event(&s).unwrap();
        s.apply(&ev);
        assert!(!s.watchers[0].enabled);

        let rm = Command::RemoveWatcher {
            id: "sentry".into(),
        };
        let ev = rm.event(&s).unwrap();
        s.apply(&ev);
        assert!(s.watchers.is_empty());
    }
}
