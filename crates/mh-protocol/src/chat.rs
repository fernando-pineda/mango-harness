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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachmentKind {
    Image,
    Video,
    File,
}

impl AttachmentKind {
    pub fn of(mime: &str) -> Self {
        let essence = mime.split(';').next().unwrap_or_default().trim();
        match essence.to_ascii_lowercase().as_str() {
            "image/png" | "image/jpeg" | "image/jpg" | "image/webp" | "image/gif"
            | "image/heic" | "image/heif" | "image/avif" | "image/svg+xml" => Self::Image,
            "video/mp4" | "video/quicktime" | "video/webm" | "video/x-m4v" | "video/x-matroska"
            | "video/matroska" | "video/x-msvideo" | "video/vnd.avi" | "video/avi" => Self::Video,
            _ => Self::File,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub id: String,
    pub kind: AttachmentKind,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub path: String,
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
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    #[default]
    Thinking,
    Reading,
    Editing,
    Searching,
    Running,
    Browsing,
    Delegating,
    Replying,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChiefActivity {
    pub kind: ActivityKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubagentRunStatus {
    #[default]
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct ChiefSubagent {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub task: String,
    pub status: SubagentRunStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<ChiefActivity>,
    #[serde(default)]
    pub started_at: UnixMs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<UnixMs>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub messages: Vec<Message>,
    pub chief_busy: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chief_activity: Option<ChiefActivity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chief_subagents: Vec<ChiefSubagent>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub total_messages: u32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub has_more_messages: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    Send {
        text: String,
        reply_to: Option<MessageId>,
        #[serde(default)]
        attachments: Vec<Attachment>,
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
    ChiefActivity(Option<ChiefActivity>),
    ChiefSubagents(Vec<ChiefSubagent>),
}

impl State {
    pub fn effective_total_messages(&self) -> usize {
        (self.total_messages as usize).max(self.messages.len())
    }

    pub fn prepend_history(&mut self, older: Vec<Message>, has_more: bool, total: u32) {
        if !older.is_empty() {
            let existing: std::collections::HashSet<&str> =
                self.messages.iter().map(|m| m.id.as_str()).collect();
            let mut prefix: Vec<Message> = older
                .into_iter()
                .filter(|m| !existing.contains(m.id.as_str()))
                .collect();
            if !prefix.is_empty() {
                prefix.append(&mut self.messages);
                self.messages = prefix;
            }
        }
        let next_total = (total as usize).max(self.messages.len());
        self.has_more_messages = has_more && next_total > self.messages.len();
        self.total_messages = if self.has_more_messages {
            next_total.min(u32::MAX as usize) as u32
        } else {
            0
        };
    }

    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::MessageUpserted(m) => {
                match self.messages.iter_mut().rev().find(|x| x.id == m.id) {
                    Some(x) => *x = m.clone(),
                    None => {
                        self.messages.push(m.clone());
                        if self.has_more_messages || self.total_messages > 0 {
                            self.total_messages = self
                                .total_messages
                                .saturating_add(1)
                                .max(self.messages.len() as u32);
                        }
                    }
                }
            }
            Event::TextAppended { id, text } => {
                if let Some(m) = self.messages.iter_mut().rev().find(|m| &m.id == id) {
                    m.text.push_str(text);
                }
            }
            Event::MessageRemoved { id } => {
                let before = self.messages.len();
                self.messages.retain(|m| &m.id != id);
                if self.messages.len() < before && self.total_messages > 0 {
                    self.total_messages = self
                        .total_messages
                        .saturating_sub((before - self.messages.len()) as u32)
                        .max(self.messages.len() as u32);
                    if (self.total_messages as usize) <= self.messages.len() {
                        self.has_more_messages = false;
                        self.total_messages = 0;
                    }
                }
            }
            Event::ChiefBusy(b) => {
                self.chief_busy = *b;
                if !*b {
                    self.chief_activity = None;
                    self.chief_subagents.clear();
                }
            }
            Event::ChiefActivity(activity) => self.chief_activity = activity.clone(),
            Event::ChiefSubagents(subagents) => self.chief_subagents = subagents.clone(),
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
            attachments: Vec::new(),
        }
    }

    #[test]
    fn chat_from_before_attachments_still_opens() {
        let saved = serde_json::json!({
            "id": "a", "role": "chief", "text": "hola", "at": 1,
            "routed": [], "reply_to": null, "audio": null, "error": null,
        });
        let opened: Message = serde_json::from_value(saved).unwrap();
        assert_eq!(opened, message("a", "hola"));
        let sent =
            serde_json::json!({ "type": "send", "data": { "text": "hola", "reply_to": null } });
        let Command::Send { attachments, .. } = serde_json::from_value(sent).unwrap() else {
            panic!("expected a message");
        };
        assert!(attachments.is_empty());
    }

    #[test]
    fn an_attachment_is_an_image_a_video_or_a_file() {
        for (mime, kind) in [
            ("image/png", AttachmentKind::Image),
            ("Image/SVG+xml; charset=utf-8", AttachmentKind::Image),
            ("video/quicktime", AttachmentKind::Video),
            ("video/x-matroska", AttachmentKind::Video),
            ("image/tiff", AttachmentKind::File),
            ("application/pdf", AttachmentKind::File),
            ("", AttachmentKind::File),
        ] {
            assert_eq!(AttachmentKind::of(mime), kind, "{mime}");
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

    #[test]
    fn chief_activity_updates_and_clears_when_idle() {
        let mut state = State::default();
        state.apply(&Event::ChiefBusy(true));
        let editing = ChiefActivity {
            kind: ActivityKind::Editing,
            target: Some("instructions.md".into()),
        };
        state.apply(&Event::ChiefActivity(Some(editing.clone())));
        assert_eq!(state.chief_activity, Some(editing));
        state.apply(&Event::ChiefBusy(false));
        assert!(state.chief_activity.is_none());

        let old: State = serde_json::from_value(serde_json::json!({
            "messages": [],
            "chief_busy": true,
        }))
        .unwrap();
        assert!(old.chief_busy && old.chief_activity.is_none() && old.chief_subagents.is_empty());
    }

    #[test]
    fn chief_subagents_update_and_clear_when_idle() {
        let mut state = State::default();
        state.apply(&Event::ChiefBusy(true));
        let sub = ChiefSubagent {
            id: "sub-1".into(),
            name: "Research".into(),
            task: "Inspect routes".into(),
            status: SubagentRunStatus::Running,
            activity: Some(ChiefActivity {
                kind: ActivityKind::Reading,
                target: Some("router.rs".into()),
            }),
            started_at: 10,
            finished_at: None,
        };
        state.apply(&Event::ChiefSubagents(vec![sub.clone()]));
        assert_eq!(state.chief_subagents, vec![sub]);
        state.apply(&Event::ChiefBusy(false));
        assert!(state.chief_subagents.is_empty());
    }
}
