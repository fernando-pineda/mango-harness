use serde::{Deserialize, Serialize};

use crate::{AgentId, ProjectId, UnixMs};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Planning,
    Running,
    Gate,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentAvatar {
    pub shape: String,
    pub color: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    Context,
    Add,
    Del,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: String,
    pub additions: u32,
    pub deletions: u32,
    pub lines: Vec<DiffLine>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    pub number: u32,
    pub title: String,
    pub url: String,
    pub branch: String,
    pub additions: u32,
    pub deletions: u32,
    pub checks_passed: u32,
    pub checks_total: u32,
    pub files: Vec<FileDiff>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shot {
    pub label: String,
    pub path: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualEvidence {
    pub title: String,
    pub before: Shot,
    pub after: Shot,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gate {
    pub title: String,
    pub summary: String,
    pub files: Vec<FileDiff>,
    pub requested_at: UnixMs,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Inspector {
    Pr(PullRequest),
    Visual(VisualEvidence),
    Gate(Gate),
    Task { note: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    pub id: AgentId,
    pub name: String,
    pub folder: ProjectId,
    pub provider: String,
    pub model: Option<String>,
    pub task: String,
    pub status: Status,
    pub started_at: UnixMs,
    pub finished_at: Option<UnixMs>,
    pub progress: Option<u8>,
    pub output: String,
    pub parent: Option<AgentId>,
    pub avatar: AgentAvatar,
    pub browser_active: bool,
    pub inspector: Option<Inspector>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub agents: Vec<Agent>,
}

impl State {
    pub fn top_level(&self) -> impl Iterator<Item = &Agent> {
        self.agents.iter().filter(|a| a.parent.is_none())
    }

    pub fn subagents<'a>(&'a self, parent: &'a str) -> impl Iterator<Item = &'a Agent> {
        self.agents
            .iter()
            .filter(move |a| a.parent.as_deref() == Some(parent))
    }

    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::AgentUpserted(a) => match self.agents.iter_mut().find(|x| x.id == a.id) {
                Some(x) => *x = (**a).clone(),
                None => self.agents.push((**a).clone()),
            },
            Event::AgentRemoved { id } => self.agents.retain(|a| &a.id != id),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    Dispatch {
        project: ProjectId,
        task: String,
        provider: Option<String>,
    },
    ApproveGate {
        agent: AgentId,
    },
    RequestChanges {
        agent: AgentId,
        note: String,
    },
    Stop {
        agent: AgentId,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    AgentUpserted(Box<Agent>),
    AgentRemoved { id: AgentId },
}
