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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    MessageUpserted(Message),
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
            Event::MessageRemoved { id } => self.messages.retain(|m| &m.id != id),
            Event::ChiefBusy(b) => self.chief_busy = *b,
        }
    }
}
