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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    Thinking,
    Reading,
    Editing,
    Searching,
    Running,
    Browsing,
    Delegating,
    Replying,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChiefActivity {
    pub kind: ActivityKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub messages: Vec<Message>,
    pub chief_busy: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chief_activity: Option<ChiefActivity>,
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
            Event::ChiefBusy(b) => {
                self.chief_busy = *b;
                if !*b {
                    self.chief_activity = None;
                }
            }
            Event::ChiefActivity(activity) => self.chief_activity = activity.clone(),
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
        assert!(old.chief_busy && old.chief_activity.is_none());
    }
}
