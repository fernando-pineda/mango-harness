use serde::{Deserialize, Serialize};

use crate::AgentId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Controller {
    Agent,
    Owner,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub agent: AgentId,
    pub url: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub controller: Controller,
    pub stream_path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Navigation {
    Back,
    Forward,
    Reload,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub sessions: Vec<Session>,
    pub mcp: Option<String>,
}

impl State {
    pub fn mcp_path(&self, agent: &str) -> Option<String> {
        self.mcp.as_ref().map(|path| path.replace("{agent}", agent))
    }

    pub fn session(&self, agent: &str) -> Option<&Session> {
        self.sessions.iter().find(|s| s.agent == agent)
    }

    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::SessionUpserted(s) => {
                match self.sessions.iter_mut().find(|x| x.agent == s.agent) {
                    Some(x) => *x = s.clone(),
                    None => self.sessions.push(s.clone()),
                }
            }
            Event::SessionClosed { agent } => self.sessions.retain(|s| &s.agent != agent),
            Event::McpPublished { path } => self.mcp.clone_from(path),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    TakeControl { agent: AgentId },
    ReleaseControl { agent: AgentId },
    Navigate { agent: AgentId, action: Navigation },
    Close { agent: AgentId },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    SessionUpserted(Session),
    SessionClosed { agent: AgentId },
    McpPublished { path: Option<String> },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_keeps_its_wire_form() {
        let commands = [Navigation::Back, Navigation::Forward, Navigation::Reload].map(|action| {
            let agent = "nico".into();
            serde_json::to_string(&Command::Navigate { agent, action }).unwrap()
        });
        assert_eq!(
            commands,
            [
                r#"{"type":"navigate","data":{"agent":"nico","action":"back"}}"#,
                r#"{"type":"navigate","data":{"agent":"nico","action":"forward"}}"#,
                r#"{"type":"navigate","data":{"agent":"nico","action":"reload"}}"#,
            ]
        );
    }

    #[test]
    fn mcp_path_exists_only_while_published() {
        let mut state = State::default();
        assert_eq!(state.mcp_path("nico"), None);
        state.apply(&Event::McpPublished {
            path: Some("/v1/browser/{agent}/mcp".into()),
        });
        assert_eq!(
            state.mcp_path("nico").as_deref(),
            Some("/v1/browser/nico/mcp")
        );
        state.apply(&Event::McpPublished { path: None });
        assert_eq!(state.mcp_path("nico"), None);
    }

    #[test]
    fn sessions_are_replaced_by_agent_and_removed_on_close() {
        let mut state = State::default();
        let session = Session {
            agent: "nico".into(),
            url: "about:blank".into(),
            title: String::new(),
            width: 1440,
            height: 848,
            controller: Controller::Agent,
            stream_path: "/v1/browser/nico/stream".into(),
        };
        state.apply(&Event::SessionUpserted(session.clone()));
        state.apply(&Event::SessionUpserted(Session {
            controller: Controller::Owner,
            ..session
        }));
        assert_eq!(state.sessions.len(), 1);
        assert_eq!(state.session("nico").unwrap().controller, Controller::Owner);
        state.apply(&Event::SessionClosed {
            agent: "nico".into(),
        });
        assert!(state.sessions.is_empty());
    }
}
