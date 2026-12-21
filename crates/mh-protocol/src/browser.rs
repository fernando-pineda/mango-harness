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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub sessions: Vec<Session>,
}

impl State {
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
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    TakeControl { agent: AgentId },
    ReleaseControl { agent: AgentId },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    SessionUpserted(Session),
    SessionClosed { agent: AgentId },
}
