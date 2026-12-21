use serde::{Deserialize, Serialize};

use crate::{AgentId, ProjectId, UnixMs};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Store {
    Memorias,
    Wiki,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryStatus {
    Saved,
    Reviewing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub store: Store,
    pub folder: ProjectId,
    pub category: String,
    pub text: String,
    pub agent: Option<AgentId>,
    pub at: UnixMs,
    pub status: EntryStatus,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub active_tasks: Vec<AgentId>,
    pub provider: String,
    pub model: String,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    Forget { id: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    ReviewStarted {
        agent: AgentId,
        provider: String,
        model: String,
    },
    ReviewFinished {
        agent: AgentId,
    },
    EntryUpserted(Entry),
    EntryRemoved {
        id: String,
    },
}

impl State {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::ReviewStarted {
                agent,
                provider,
                model,
            } => {
                if !self.active_tasks.contains(agent) {
                    self.active_tasks.push(agent.clone());
                }
                self.provider = provider.clone();
                self.model = model.clone();
            }
            Event::ReviewFinished { agent } => self.active_tasks.retain(|a| a != agent),
            Event::EntryUpserted(e) => match self.entries.iter_mut().find(|x| x.id == e.id) {
                Some(x) => *x = e.clone(),
                None => self.entries.push(e.clone()),
            },
            Event::EntryRemoved { id } => self.entries.retain(|e| &e.id != id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started(agent: &str) -> Event {
        Event::ReviewStarted {
            agent: agent.to_owned(),
            provider: "google".to_owned(),
            model: "gemini-3-flash".to_owned(),
        }
    }

    #[test]
    fn the_indicator_counts_each_reviewed_task_once() {
        let mut state = State::default();
        for event in [started("tito"), started("brisa"), started("tito")] {
            state.apply(&event);
        }
        assert_eq!(state.active_tasks, ["tito", "brisa"]);
        assert_eq!(state.model, "gemini-3-flash");
        state.apply(&Event::ReviewFinished {
            agent: "tito".to_owned(),
        });
        assert_eq!(state.active_tasks, ["brisa"]);
    }
}
