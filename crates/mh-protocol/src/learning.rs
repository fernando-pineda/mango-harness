use serde::{Deserialize, Serialize};

use crate::{AgentId, ProjectId, UnixMs};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Store {
    Memorias,
    Wiki,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Option<String>", into = "&'static str")]
pub enum Category {
    Decision,
    AvoidedMistake,
    #[default]
    Lesson,
}

impl Category {
    pub const ALL: [Self; 3] = [Self::Decision, Self::AvoidedMistake, Self::Lesson];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Decision => "decision",
            Self::AvoidedMistake => "avoided_mistake",
            Self::Lesson => "lesson",
        }
    }
}

impl From<Category> for &'static str {
    fn from(category: Category) -> Self {
        category.id()
    }
}

impl From<Option<String>> for Category {
    fn from(text: Option<String>) -> Self {
        let text = text.unwrap_or_default();
        match text.trim() {
            "Error evitado" => Self::AvoidedMistake,
            "Decisión" => Self::Decision,
            id => {
                let known = Self::ALL.into_iter().find(|category| category.id() == id);
                known.unwrap_or_default()
            }
        }
    }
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
    #[serde(default)]
    pub category: Category,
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
    Add {
        store: Store,
        folder: ProjectId,
        #[serde(default)]
        category: Category,
        text: String,
    },
    Forget {
        id: String,
    },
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

    #[test]
    fn an_unknown_category_is_a_lesson_and_never_loses_the_entry() {
        for category in Category::ALL {
            let json = serde_json::to_value(category).unwrap();
            assert_eq!(json, category.id());
            assert_eq!(serde_json::from_value::<Category>(json).unwrap(), category);
        }
        let stored = serde_json::json!({
            "id": "e", "store": "wiki", "folder": "shield", "text": "t",
            "agent": null, "at": 0, "status": "saved",
        });
        let read = |entry| serde_json::from_value::<Entry>(entry).unwrap().category;
        assert_eq!(read(stored.clone()), Category::Lesson);
        let add_default: Command = serde_json::from_value(serde_json::json!({
            "type": "add",
            "data": { "store": "wiki", "folder": "shield", "text": "Use RLS" }
        }))
        .unwrap();
        assert_eq!(
            add_default,
            Command::Add {
                store: Store::Wiki,
                folder: "shield".into(),
                category: Category::Lesson,
                text: "Use RLS".into(),
            }
        );
        for (written, category) in [
            (serde_json::json!("Error evitado"), Category::AvoidedMistake),
            (serde_json::json!("Decisión"), Category::Decision),
            (serde_json::json!("Lección"), Category::Lesson),
            (serde_json::json!("Gotcha"), Category::Lesson),
            (serde_json::Value::Null, Category::Lesson),
        ] {
            let mut entry = stored.clone();
            entry["category"] = written;
            assert_eq!(read(entry), category);
        }
    }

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
