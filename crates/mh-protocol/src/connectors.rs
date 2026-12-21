use serde::{Deserialize, Serialize};

pub const CUSTOM_SERVER: &str = "custom";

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub endpoint: String,
    pub transport: Transport,
    pub connected: bool,
    pub exposed: bool,
    pub summary: String,
    pub tools: Vec<Tool>,
    #[serde(default)]
    pub authorization_url: Option<String>,
}

impl Server {
    fn with_tool(mut self, name: &str, enabled: bool) -> Option<Self> {
        let summarizes_policy = self.summary == policy_summary(&self.tools);
        let tool = self.tools.iter_mut().find(|t| t.name == name)?;
        if enabled && tool.blocked {
            return None;
        }
        tool.enabled = enabled;
        if summarizes_policy {
            self.summary = policy_summary(&self.tools);
        }
        Some(self)
    }
}

pub fn policy_summary(tools: &[Tool]) -> String {
    let allowed = tools.iter().filter(|t| t.enabled).count();
    let count = |n: usize, noun| format!("{n} {noun}{}", if n == 1 { "" } else { "s" });
    format!(
        "{} · {}",
        count(allowed, "permitida"),
        count(tools.len() - allowed, "bloqueada")
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GatewayStatus {
    #[default]
    Starting,
    Ready,
    Down,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub gateway_url: String,
    pub status: GatewayStatus,
    pub servers: Vec<Server>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    Connect {
        server: String,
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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    Gateway { url: String, status: GatewayStatus },
    ServerUpserted(Server),
    ServerRemoved { id: String },
}

impl Command {
    pub fn event(&self, state: &State) -> Option<Event> {
        let current = |id: &str| state.servers.iter().find(|s| s.id == id).cloned();
        let next = match self {
            Self::Connect { server } if server != CUSTOM_SERVER => Server {
                connected: true,
                ..current(server)?
            },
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
            Self::Connect { .. } | Self::CompleteAuthorization { .. } | Self::AddServer { .. } => {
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
        }
    }
}

#[cfg(test)]
mod tests {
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
            transport: Transport::Remote,
            connected: false,
            exposed: true,
            summary: policy_summary(&tools),
            tools,
            authorization_url: None,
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
    fn blocked_tools_cannot_be_enabled() {
        for tool in ["slack_send_message", "slack_schedule_message"] {
            assert_eq!(set_tool(tool, true).event(&state()), None);
        }
    }

    #[test]
    fn toggling_a_tool_updates_the_policy_summary() {
        let slack = slack_after(&set_tool("slack_read_channel", false));
        assert!(!slack.tools[1].enabled);
        assert_eq!(slack.summary, "1 permitida · 3 bloqueadas");
    }

    #[test]
    fn connection_and_exposure_are_predicted() {
        let server = || "slack".to_owned();
        assert!(slack_after(&Command::Connect { server: server() }).connected);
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
            },
            Command::Connect {
                server: "missing".into(),
            },
            Command::AddServer {
                name: None,
                target: "https://mcp.example.com/mcp".into(),
            },
            Command::CompleteAuthorization {
                callback_url: "http://localhost:8080/oauth/callback".into(),
            },
            set_tool("missing", true),
        ] {
            assert_eq!(command.event(&state()), None, "{command:?}");
        }
    }

    #[test]
    fn state_saved_before_the_policy_fields_still_loads() {
        let tool: Tool =
            serde_json::from_str(r#"{"name":"a","description":"","enabled":true}"#).unwrap();
        assert!(!tool.blocked);
    }
}
