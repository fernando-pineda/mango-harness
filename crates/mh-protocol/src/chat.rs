use serde::{Deserialize, Serialize};

use crate::{AgentId, MessageId, UnixMs};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Owner,
    Chief,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Audio {
    pub duration_ms: u32,
    pub transcript: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: MessageId,
    pub role: Role,
    pub text: String,
    pub at: UnixMs,
    pub routed: Vec<AgentId>,
    pub reply_to: Option<MessageId>,
    pub audio: Option<Audio>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub messages: Vec<Message>,
    pub chief_busy: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    Send {
        text: String,
        reply_to: Option<MessageId>,
    },
    SendAudio {
        mime: String,
        data_b64: String,
        duration_ms: u32,
        reply_to: Option<MessageId>,
    },
    Edit {
        id: MessageId,
        text: String,
    },
    Regenerate {
        id: MessageId,
    },
    Stop,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    MessageUpserted(Message),
    TextAppended { id: MessageId, text: String },
    MessageRemoved { id: MessageId },
    ChiefBusy(bool),
}

impl State {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::MessageUpserted(m) => match self.messages.iter_mut().find(|x| x.id == m.id) {
                Some(x) => *x = m.clone(),
                None => self.messages.push(m.clone()),
            },
            Event::TextAppended { id, text } => {
                if let Some(m) = self.messages.iter_mut().find(|m| &m.id == id) {
                    m.text.push_str(text);
                }
            }
            Event::MessageRemoved { id } => self.messages.retain(|m| &m.id != id),
            Event::ChiefBusy(b) => self.chief_busy = *b,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: &str, text: &str) -> Message {
        Message {
            id: id.to_owned(),
            role: Role::Chief,
            text: text.to_owned(),
            at: 1,
            routed: Vec::new(),
            reply_to: None,
            audio: None,
            error: None,
        }
    }

    #[test]
    fn streamed_text_extends_only_its_message() {
        let mut state = State::default();
        state.apply(&Event::MessageUpserted(message("a", "Van")));
        state.apply(&Event::MessageUpserted(message("b", "")));
        state.apply(&Event::TextAppended {
            id: "a".to_owned(),
            text: " en marcha".to_owned(),
        });
        state.apply(&Event::TextAppended {
            id: "missing".to_owned(),
            text: "x".to_owned(),
        });
        assert_eq!(state.messages[0].text, "Van en marcha");
        assert_eq!(state.messages[1].text, "");
    }

    #[test]
    fn an_upsert_replaces_in_place_and_a_removal_keeps_the_order() {
        let mut state = State::default();
        for id in ["a", "b", "c"] {
            state.apply(&Event::MessageUpserted(message(id, id)));
        }
        state.apply(&Event::MessageUpserted(message("b", "edited")));
        state.apply(&Event::MessageRemoved { id: "a".to_owned() });
        let shown: Vec<_> = state.messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(shown, ["edited", "c"]);
    }
}
