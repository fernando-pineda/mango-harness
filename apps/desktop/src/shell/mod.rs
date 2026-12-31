pub mod attachments;
mod chat;
pub(crate) mod composer;
mod draft;
pub mod file_viewer;
pub mod group_chat;
pub mod history;
pub(crate) mod learning;
mod look;
pub mod mentions;
pub(crate) mod picker;
pub mod recording;
pub mod texts;
pub mod time;
pub(crate) mod topbar;
mod watchers;
pub mod working;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::Path;

use mh_protocol::learning::Store;
use mh_protocol::{Command, GroupId, MessageId};
use rune::{Cx, El, TextEdit, Tx, col};

use crate::app::AppState;

pub use look::Look;

pub struct ShellState {
    pub(crate) composer: TextEdit,
    pub group_composers: HashMap<GroupId, TextEdit>,
    pub(crate) group_replies: HashMap<GroupId, MessageId>,
    empty_composer: TextEdit,
    pub(crate) group_hovered: Option<String>,
    pub(crate) group_focused: Option<String>,
    pub(crate) group_more: Option<String>,
    pub attachments: attachments::AttachmentsState,
    pub file_viewer: file_viewer::FileViewerState,
    pub history: history::HistoryState,
    draft: draft::DraftFile,
    pub last_look: look::LastLook,
    pub(crate) picker: Option<picker::Picker>,
    picker_search: TextEdit,
    command_cache: picker::CommandCache,
    dismissed_query: Option<usize>,
    recording: Option<recording::Recording>,
    recording_target: recording::RecordingTarget,
    returned_audio: Vec<(recording::RecordingTarget, recording::Recording)>,
    reply_to: Option<MessageId>,
    editing: Option<chat::Editing>,
    hovered_message: Option<MessageId>,
    focused_message: Option<MessageId>,
    pinned_actions: Vec<MessageId>,
    more: Option<MessageId>,
    pub(crate) usage: Option<String>,
    provider_open: bool,
    model_query: TextEdit,
    learning_open: bool,
    learning_tab: Store,
    watchers_open: bool,
    pub(crate) chief_subagents_open: bool,
    focus_composer: bool,
    pub(crate) working: working::Working,
}

impl Default for ShellState {
    fn default() -> Self {
        Self {
            composer: TextEdit::default(),
            group_composers: HashMap::new(),
            group_replies: HashMap::new(),
            empty_composer: TextEdit::default(),
            group_hovered: None,
            group_focused: None,
            group_more: None,
            attachments: attachments::AttachmentsState::default(),
            file_viewer: file_viewer::FileViewerState::default(),
            history: history::HistoryState::default(),
            draft: draft::DraftFile::default(),
            last_look: look::LastLook::default(),
            picker: None,
            picker_search: TextEdit::default(),
            command_cache: picker::CommandCache::default(),
            dismissed_query: None,
            recording: None,
            recording_target: recording::RecordingTarget::Chief,
            returned_audio: Vec::new(),
            reply_to: None,
            editing: None,
            hovered_message: None,
            focused_message: None,
            pinned_actions: Vec::new(),
            more: None,
            usage: None,
            provider_open: false,
            model_query: TextEdit::default(),
            learning_open: false,
            learning_tab: Store::Memorias,
            watchers_open: false,
            chief_subagents_open: false,
            focus_composer: false,
            working: working::Working::default(),
        }
    }
}

impl ShellState {
    pub fn group_composer(&self, id: &str) -> &TextEdit {
        self.group_composers.get(id).unwrap_or(&self.empty_composer)
    }

    pub fn group_composer_mut(&mut self, id: &str) -> &mut TextEdit {
        self.group_composers.entry(id.to_owned()).or_default()
    }

    pub(crate) fn group_reply(&self, id: &str) -> Option<&MessageId> {
        self.group_replies.get(id)
    }

    pub(crate) fn set_group_reply(&mut self, group: GroupId, message: MessageId) {
        self.group_replies.insert(group, message);
    }

    pub(crate) fn clear_group_reply(&mut self, group: &str) -> bool {
        self.group_replies.remove(group).is_some()
    }

    pub(crate) fn take_group_reply(&mut self, group: &str) -> Option<MessageId> {
        self.group_replies.remove(group)
    }

    pub(crate) fn hover_group_message(&mut self, id: &str, inside: bool) {
        if inside {
            self.group_hovered = Some(id.to_owned());
        } else if self.group_hovered.as_deref() == Some(id) {
            self.group_hovered = None;
        }
    }

    pub(crate) fn focus_group_message(&mut self, id: &str, inside: bool) {
        if inside {
            self.group_focused = Some(id.to_owned());
        } else if self.group_focused.as_deref() == Some(id) {
            self.group_focused = None;
        }
    }

    pub(crate) fn group_message_active(&self, id: &str) -> bool {
        if let Some(more) = &self.group_more {
            return more == id;
        }
        self.group_hovered.as_deref() == Some(id) || self.group_focused.as_deref() == Some(id)
    }

    pub(crate) fn close_group_more(&mut self, keep_actions: bool) {
        let closed = self.group_more.take();
        if !keep_actions {
            if self.group_hovered == closed {
                self.group_hovered = None;
            }
            if self.group_focused == closed {
                self.group_focused = None;
            }
        } else if let Some(id) = closed {
            self.group_focused = Some(id);
        }
    }

    fn hover_message(&mut self, id: &MessageId, inside: bool) {
        if inside {
            self.hovered_message = Some(id.clone());
        } else if self.hovered_message.as_ref() == Some(id) {
            self.hovered_message = None;
        }
    }

    fn focus_message(&mut self, id: &MessageId, inside: bool) {
        if inside {
            self.focused_message = Some(id.clone());
        } else if self.focused_message.as_ref() == Some(id) {
            self.focused_message = None;
        }
    }

    fn message_active(&self, id: &MessageId) -> bool {
        if let Some(more) = &self.more {
            return more == id || self.pinned_actions.contains(id);
        }
        self.hovered_message.as_ref() == Some(id)
            || self.focused_message.as_ref() == Some(id)
            || self.pinned_actions.contains(id)
    }

    fn close_more(&mut self, keep_actions: bool) {
        let closed = self.more.take();
        if !keep_actions {
            if self.hovered_message == closed {
                self.hovered_message = None;
            }
            if self.focused_message == closed {
                self.focused_message = None;
            }
        } else if let Some(id) = closed {
            self.focused_message = Some(id);
        }
    }
}

pub fn topbar(s: &AppState, cx: &mut Cx<AppState>) -> El {
    topbar::topbar(s, cx, s.now_ms(cx))
}

pub fn chat_column(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let now = s.now_ms(cx);
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .items_center()
        .on_drop_files(attachments::attach_paths)
        .on_paste_content(attachments::on_paste)
        .child(chat::stream(s, cx, now))
        .child(
            col()
                .key(composer::COMPOSER_AREA)
                .w_full()
                .max_w(chat::column_w(s.nav.panel_open))
                .pt(6.0)
                .px(chat::COLUMN_PX)
                .pb(22.0)
                .on_press(rune::TxHandler::any(|tx| tx.live_only()))
                .focusable(false)
                .preserve_focus_on_press(true)
                .role("group")
                .child(composer::area(s, now)),
        )
}

pub fn overlays(s: &AppState, cx: &mut Cx<AppState>) -> Vec<El> {
    let t = s.tokens();
    let out = attachments::lightbox(s, cx, &t)
        .into_iter()
        .chain(file_viewer::view(s, cx, &t))
        .collect();
    attachments::release_undrawn(s);
    out
}

pub fn open(s: &mut AppState, folder: &Path, tx: &mut Tx) {
    look::open(s, folder);
    draft::open(s, folder, tx);
}

pub fn keep_draft(s: &mut AppState, tx: &mut Tx) {
    draft::keep(s, tx);
}

pub fn is_recording(s: &AppState) -> bool {
    let recording = s.shell.recording.as_ref();
    recording.is_some_and(recording::Recording::is_live)
}

pub fn restore(s: &mut AppState, command: Command) {
    use mh_protocol::chat::Command as Chat;
    match command {
        Command::Chat(Chat::Send {
            text,
            reply_to,
            attachments,
        }) => {
            composer::add_above(&mut s.shell.composer, &text);
            s.shell
                .attachments
                .restore(attachments::ComposerTarget::Chief, attachments);
            s.shell.reply_to = s.shell.reply_to.take().or(reply_to);
        }
        Command::Chat(Chat::Edit { id, text }) if s.shell.editing.is_none() => {
            s.shell.editing = Some(chat::Editing::new(id, text));
        }
        Command::Chat(Chat::SendAudio {
            data_b64, reply_to, ..
        }) => {
            if let Some(rec) = recording::returned(&data_b64) {
                s.shell
                    .returned_audio
                    .push((recording::RecordingTarget::Chief, rec));
            }
            s.shell.reply_to = s.shell.reply_to.take().or(reply_to);
        }
        Command::Agents(mh_protocol::agents::Command::SendGroupMessage {
            group,
            text,
            attachments,
            reply_to,
        }) => {
            composer::add_above(s.shell.group_composer_mut(&group), &text);
            s.shell.attachments.restore(
                attachments::ComposerTarget::Group(group.clone()),
                attachments,
            );
            if let Some(reply_id) = reply_to
                && s.shell.group_reply(&group).is_none()
            {
                s.shell.set_group_reply(group, reply_id);
            }
        }
        Command::Agents(mh_protocol::agents::Command::RequestChangesAudio {
            agent,
            gate: None,
            data_b64,
            reply_to,
            ..
        }) => {
            if let Some(rec) = recording::returned(&data_b64) {
                s.shell
                    .returned_audio
                    .push((recording::RecordingTarget::Agent(agent.clone()), rec));
            }
            if let Some(reply_id) = reply_to
                && s.panel.agent_reply(&agent).is_none()
            {
                s.panel.set_agent_reply(agent, reply_id);
            }
        }
        Command::Agents(mh_protocol::agents::Command::SendGroupAudio {
            group,
            data_b64,
            reply_to,
            ..
        }) => {
            if let Some(rec) = recording::returned(&data_b64) {
                s.shell
                    .returned_audio
                    .push((recording::RecordingTarget::Group(group.clone()), rec));
            }
            if let Some(reply_id) = reply_to
                && s.shell.group_reply(&group).is_none()
            {
                s.shell.set_group_reply(group, reply_id);
            }
        }
        _ => {}
    }
}

pub fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    if std::mem::take(&mut s.shell.focus_composer) {
        tx.focus_when_shown(composer::COMPOSER, false);
    }
    look::keep(s);
    chat::forget_removed_message(s);
    draft::poll(s, tx)
        | recording::poll(s, tx)
        | working::poll(s, tx)
        | attachments::poll(s, tx)
        | file_viewer::poll(s, tx)
        | history::poll(s, tx)
}

pub mod scenes {
    use mh_protocol::learning::Event;
    use rune::TextEdit;

    use super::{picker, recording};
    use crate::app::AppState;

    pub fn main_chat(_s: &mut AppState) {}

    pub fn chat_file_links(s: &mut AppState) {
        let lang = s.lang();
        let body = super::texts::DEMO_FILE_LINKS_MSG.get(lang).to_owned();
        let sample = include_str!("../ui/file_link.rs");
        let path =
            "/home/fernando/Documents/personal/mango-harness/apps/desktop/src/ui/file_link.rs";
        s.shell.file_viewer.stage_demo(mh_client::FsReadFile {
            path: path.into(),
            name: "file_link.rs".into(),
            size: sample.len() as u64,
            shown_bytes: sample.len() as u64,
            total_lines: sample.lines().count(),
            truncated: false,
            binary: false,
            content: sample.into(),
        });
        s.edit_offline(|state| {
            if let Some(last) = state
                .chat
                .messages
                .iter_mut()
                .rfind(|m| m.role == mh_protocol::chat::Role::Chief)
            {
                last.text = body;
            }
        });
    }

    pub fn file_viewer(s: &mut AppState) {
        chat_file_links(s);
        let sample = include_str!("../ui/file_link.rs");
        let path =
            "/home/fernando/Documents/personal/mango-harness/apps/desktop/src/ui/file_link.rs";
        let target = crate::ui::FileTarget {
            path: path.into(),
            line_start: Some(44),
            line_end: Some(60),
        };
        s.shell.file_viewer.open_demo(
            target,
            Ok(mh_client::FsReadFile {
                path: path.into(),
                name: "file_link.rs".into(),
                size: sample.len() as u64,
                shown_bytes: sample.len() as u64,
                total_lines: sample.lines().count(),
                truncated: false,
                binary: false,
                content: sample.into(),
            }),
        );
    }

    pub fn composer_dispatch(s: &mut AppState) {
        let text = "#kinal-web";
        s.shell.composer = TextEdit::new(text);
        s.shell.composer.set_caret(text.len());
        s.shell.pinned_actions = vec!["m1".into(), "m2".into()];
        s.shell.focus_composer = true;
        picker::refresh(s);
    }

    pub fn composer_commands(s: &mut AppState) {
        let text = "/";
        s.shell.composer = TextEdit::new(text);
        s.shell.composer.set_caret(text.len());
        s.shell.focus_composer = true;
        picker::refresh(s);
    }

    pub fn composer_command_token(s: &mut AppState) {
        let mut edit = TextEdit::new(super::texts::DEMO_COMMAND_TOKEN.get(s.lang()));
        edit.replace_with_pill(0..8, "/compact", "/compact");
        edit.set_caret(edit.text.len());
        s.shell.composer = edit;
        s.shell.focus_composer = true;
    }

    pub fn empty_idle(s: &mut AppState) {
        *s = AppState::with(mh_fixtures::empty());
    }

    pub fn first_start(s: &mut AppState) {
        *s = AppState::with(mh_fixtures::first_start());
    }

    pub fn chief_working(s: &mut AppState) {
        s.edit_offline(|state| {
            state.chat.messages.pop();
            state.chat.chief_busy = true;
        });
        s.shell.working.since = Some(f64::NEG_INFINITY);
    }

    pub fn chief_working_learning(s: &mut AppState) {
        chief_learning_bg(s);
        chief_working(s);
    }

    pub fn voice_recording(s: &mut AppState) {
        s.shell.recording = Some(recording::Recording::still(4));
    }

    pub fn usage_popover(s: &mut AppState) {
        s.shell.usage = Some("anthropic".into());
    }

    pub fn composer_provider(s: &mut AppState) {
        s.edit_offline(|state| {
            state.settings.chief.avatar.shape = "shield".into();
            state.settings.chief.avatar.expression = "thinking".into();
            state.settings.chief.avatar.color = "#b494f0".into();
        });
        s.shell.provider_open = true;
    }

    pub fn composer_provider_opencode(s: &mut AppState) {
        composer_provider(s);
        s.edit_offline(|state| {
            state.settings.chief.provider = "opencode".into();
            if let Some(cfg) = state
                .settings
                .providers
                .iter_mut()
                .find(|p| crate::ui::canonical_provider_id(&p.id) == "opencode")
            {
                cfg.default_model = "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0".into();
            } else {
                state
                    .settings
                    .providers
                    .push(mh_protocol::settings::ProviderConfig {
                        id: "opencode".into(),
                        enabled: true,
                        command: String::new(),
                        default_model:
                            "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0".into(),
                        default_effort: "high".into(),
                    });
            }
            if let Some(p) = state
                .providers
                .providers
                .iter_mut()
                .find(|p| crate::ui::canonical_provider_id(&p.id) == "opencode")
            {
                let entries = mh_fixtures::opencode_composite_models();
                p.models = entries.iter().map(|(id, _)| id.clone()).collect();
                p.model_names = entries.into_iter().collect();
                p.model_efforts = mh_fixtures::opencode_composite_model_efforts();
            }
        });
    }

    pub(crate) fn opencode_issue_219_state(s: &mut AppState, selected_model: &str, effort: &str) {
        let entries = mh_fixtures::opencode_per_model_effort_models();
        let models: Vec<String> = entries.iter().map(|(id, _)| id.clone()).collect();
        let model_names = entries.into_iter().collect();
        let model_efforts = mh_fixtures::opencode_per_model_effort_map();

        s.edit_offline(|state| {
            state.settings.chief.provider = "opencode".into();
            state.settings.chief.effort = effort.into();
            if let Some(cfg) = state
                .settings
                .providers
                .iter_mut()
                .find(|p| crate::ui::canonical_provider_id(&p.id) == "opencode")
            {
                cfg.enabled = true;
                cfg.default_model = selected_model.into();
                cfg.default_effort = effort.into();
            } else {
                state
                    .settings
                    .providers
                    .push(mh_protocol::settings::ProviderConfig {
                        id: "opencode".into(),
                        enabled: true,
                        command: String::new(),
                        default_model: selected_model.into(),
                        default_effort: effort.into(),
                    });
            }
            if let Some(p) = state
                .providers
                .providers
                .iter_mut()
                .find(|p| crate::ui::canonical_provider_id(&p.id) == "opencode")
            {
                p.available = true;
                p.models = models;
                p.model_names = model_names;
                p.efforts = vec!["none".into(), "high".into()];
                p.model_efforts = model_efforts;
            } else {
                state
                    .providers
                    .providers
                    .push(mh_protocol::providers::Provider {
                        id: "opencode".into(),
                        label: crate::ui::provider_label("opencode").to_owned(),
                        available: true,
                        models,
                        model_names,
                        efforts: vec!["none".into(), "high".into()],
                        model_efforts,
                        commands: Vec::new(),
                        usage: None,
                        unavailable_reason: None,
                    });
            }
        });
    }

    pub(crate) fn opencode_issue_219(s: &mut AppState, selected_model: &str, effort: &str) {
        composer_provider(s);
        opencode_issue_219_state(s, selected_model, effort);
    }

    pub fn composer_provider_opencode_hy4(s: &mut AppState) {
        opencode_issue_219(s, "opencode/hy4-flash-free", "high");
    }

    pub fn composer_provider_opencode_deepseek(s: &mut AppState) {
        opencode_issue_219(s, "opencode/deepseek-v4.1-flash-free", "high");
    }

    pub fn composer_provider_opencode_no_effort(s: &mut AppState) {
        opencode_issue_219(s, "opencode/big-pickle", "");
    }

    pub fn chief_learning_bg(s: &mut AppState) {
        s.edit_offline(|state| {
            for agent in ["tito", "brisa"] {
                let (provider, model) = (
                    state.learning.provider.clone(),
                    state.learning.model.clone(),
                );
                state.learning.apply(&Event::ReviewStarted {
                    agent: agent.into(),
                    provider,
                    model,
                });
            }
        });
    }

    pub fn chief_memory_wiki(s: &mut AppState) {
        chief_learning_bg(s);
        s.shell.learning_open = true;
    }

    pub fn watcher_activity(s: &mut AppState) {
        chief_working(s);
        s.edit_offline(|state| {
            if let Some(w) = state
                .connectors
                .watchers
                .iter_mut()
                .find(|w| w.id == "sentry-prod")
            {
                w.status = mh_protocol::connectors::WatcherStatus::Evaluating;
                w.grouped_events = 3;
            }
        });
        s.shell.watchers_open = false;
    }

    pub fn watcher_activity_open(s: &mut AppState) {
        watcher_activity(s);
        s.shell.watchers_open = true;
    }

    pub fn watcher_activity_empty(s: &mut AppState) {
        chief_working(s);
        s.edit_offline(|state| {
            for w in &mut state.connectors.watchers {
                w.status = mh_protocol::connectors::WatcherStatus::Idle;
            }
        });
        s.shell.watchers_open = true;
    }

    pub fn chat_attachments(s: &mut AppState) {
        let png = include_bytes!("../panel/assets/rls.png");
        let thumb = include_bytes!("../panel/assets/checkout-thumb.png");
        let pdf_preview = include_bytes!("../panel/assets/onboarding.png");
        s.shell
            .attachments
            .stage_demo("/v1/chat/attachments/demo-shot.png", png.to_vec());
        s.shell
            .attachments
            .stage_demo("/v1/chat/attachments/demo-clip.mp4/thumb", thumb.to_vec());
        s.shell.attachments.stage_demo(
            "/v1/chat/attachments/demo-spec.pdf/thumb",
            pdf_preview.to_vec(),
        );
        s.edit_offline(|state| {
            state.chat.messages[4].attachments = vec![
                mh_protocol::chat::Attachment {
                    id: "demo-shot.png".into(),
                    kind: mh_protocol::chat::AttachmentKind::Image,
                    name: "onboarding-flow.png".into(),
                    mime: "image/png".into(),
                    size: png.len() as u64,
                    path: "/v1/chat/attachments/demo-shot.png".into(),
                },
                mh_protocol::chat::Attachment {
                    id: "demo-clip.mp4".into(),
                    kind: mh_protocol::chat::AttachmentKind::Video,
                    name: "demo-checkout.mp4".into(),
                    mime: "video/mp4".into(),
                    size: 4_820_000,
                    path: "/v1/chat/attachments/demo-clip.mp4".into(),
                },
                mh_protocol::chat::Attachment {
                    id: "demo-voice.mp3".into(),
                    kind: mh_protocol::chat::AttachmentKind::File,
                    name: "review-notes.mp3".into(),
                    mime: "audio/mpeg".into(),
                    size: 1_240_000,
                    path: "/v1/chat/attachments/demo-voice.mp3".into(),
                },
                mh_protocol::chat::Attachment {
                    id: "demo-spec.pdf".into(),
                    kind: mh_protocol::chat::AttachmentKind::File,
                    name: "brief-kinal.pdf".into(),
                    mime: "application/pdf".into(),
                    size: 248_100,
                    path: "/v1/chat/attachments/demo-spec.pdf".into(),
                },
            ];
        });
        super::attachments::stage_bytes(s, "captura.png".into(), "image/png".into(), png.to_vec());
        super::attachments::stage_bytes(
            s,
            "notas.pdf".into(),
            "application/pdf".into(),
            b"%PDF-1.7 demo".to_vec(),
        );
        super::attachments::stage_bytes(
            s,
            "schema.rs".into(),
            "text/plain".into(),
            b"pub struct Demo;".to_vec(),
        );
        s.keep_awake.set_demo_active(true);
    }

    pub fn chat_inline_media(s: &mut AppState) {
        let sheet = include_bytes!("../panel/assets/rls.png");
        let thumb = include_bytes!("../panel/assets/checkout-thumb.png");
        let pdf_page = include_bytes!("../panel/assets/onboarding.png");
        let sheet_path = "/home/demo/mockups/contact-sheet-all-8-creatives.png";
        let video_path = "/home/demo/recordings/checkout-walkthrough.mp4";
        let pdf_path = "/home/demo/specs/launch-brief.pdf";
        s.shell.attachments.stage_demo(sheet_path, sheet.to_vec());
        s.shell.attachments.stage_demo(video_path, thumb.to_vec());
        s.shell.attachments.stage_demo(pdf_path, pdf_page.to_vec());
        s.shell.attachments.stage_demo_info(mh_client::FsMediaInfo {
            path: pdf_path.into(),
            name: "launch-brief.pdf".into(),
            kind: Some("pdf".into()),
            mime: "application/pdf".into(),
            size: 642_000,
            previewable: true,
            page_count: Some(4),
        });
        let body = super::texts::DEMO_INLINE_MEDIA_MSG.get(s.lang()).to_owned();
        s.edit_offline(|state| {
            if let Some(last) = state
                .chat
                .messages
                .iter_mut()
                .rfind(|m| m.role == mh_protocol::chat::Role::Chief)
            {
                last.text = body;
            }
        });
    }

    pub fn media_lightbox_image(s: &mut AppState) {
        chat_inline_media(s);
        let img = include_bytes!("../panel/assets/rls.png");
        let img_path = "/v1/chat/attachments/architecture-overview.png";
        s.shell.attachments.stage_demo(img_path, img.to_vec());
        let item = super::attachments::MediaItem::from_attachment(&mh_protocol::chat::Attachment {
            id: "architecture-overview.png".into(),
            kind: mh_protocol::chat::AttachmentKind::Image,
            name: "architecture-overview.png".into(),
            mime: "image/png".into(),
            size: img.len() as u64,
            path: img_path.into(),
        });
        s.shell.attachments.open_lightbox_demo(item, None);
    }

    pub fn media_lightbox_image_zoomed(s: &mut AppState) {
        media_lightbox_image(s);
        s.shell
            .attachments
            .set_lightbox_demo_zoom(2.5, [-180.0, 90.0]);
    }

    pub fn media_lightbox_pdf(s: &mut AppState) {
        chat_inline_media(s);
        let pdf_path = "/home/demo/specs/launch-brief.pdf";
        let item = super::attachments::MediaItem {
            key: format!("file:{pdf_path}"),
            name: "launch-brief.pdf".into(),
            mime: "application/pdf".into(),
            size: Some(642_000),
            kind: Some(crate::ui::MediaKind::Pdf),
            source: super::attachments::MediaSource::LocalFile {
                path: pdf_path.into(),
            },
        };
        s.shell.attachments.open_lightbox_demo(item, Some(4));
    }

    pub fn media_lightbox_video(s: &mut AppState) {
        chat_inline_media(s);
        let video_path = "/home/demo/recordings/checkout-walkthrough.mp4";
        let item = super::attachments::MediaItem {
            key: format!("file:{video_path}"),
            name: "checkout-walkthrough.mp4".into(),
            mime: "video/mp4".into(),
            size: Some(4_820_000),
            kind: Some(crate::ui::MediaKind::Video),
            source: super::attachments::MediaSource::LocalFile {
                path: video_path.into(),
            },
        };
        s.shell.attachments.open_lightbox_demo(item, None);
    }

    pub fn bot_chat_video(s: &mut AppState) {
        let thumb = include_bytes!("../panel/assets/checkout-thumb.png");
        let lang = s.lang();
        s.shell.attachments.stage_demo(
            "/v1/chat/attachments/bot-walkthrough.mp4/thumb",
            thumb.to_vec(),
        );
        s.shell.attachments.stage_demo_video_error(
            "att:bot-broken-clip.mp4",
            super::texts::VIDEO_OFFLINE_ERROR.get(lang),
        );
        s.edit_offline(|state| {
            if let Some(sol) = state.agents.agents.iter_mut().find(|a| a.id == "bot-sol") {
                sol.messages.push(mh_protocol::agents::AgentMessage {
                    id: "m-demo-video-ok".into(),
                    sender: mh_protocol::agents::AgentMessageSender::Agent,
                    text: String::new(),
                    at: mh_fixtures::NOW_MS - 12_000,
                    attachments: vec![
                        mh_protocol::chat::Attachment {
                            id: "bot-walkthrough.mp4".into(),
                            kind: mh_protocol::chat::AttachmentKind::Video,
                            name: "checkout-walkthrough.mp4".into(),
                            mime: "video/mp4".into(),
                            size: 4_820_000,
                            path: "/v1/chat/attachments/bot-walkthrough.mp4".into(),
                        },
                        mh_protocol::chat::Attachment {
                            id: "bot-broken-clip.mp4".into(),
                            kind: mh_protocol::chat::AttachmentKind::Video,
                            name: "campaign-preview.mp4".into(),
                            mime: "video/mp4".into(),
                            size: 1_940_000,
                            path: "/v1/chat/attachments/bot-broken-clip.mp4".into(),
                        },
                    ],
                    error: None,
                    reply_to: None,
                    scheduled_run: None,

                    agent_completion: None,
                });
            }
        });
        s.nav.bots_v2 = true;
        s.panel.bots.tab = crate::panel::bots::PanelTab::Bots;
        s.panel.bots.open_bot("bot-sol".into());
    }

    pub fn chief_subagents(s: &mut AppState) {
        use mh_protocol::chat::{ActivityKind, ChiefActivity, ChiefSubagent, SubagentRunStatus};
        chief_working(s);
        let lang = s.lang();
        s.edit_offline(|state| {
            state.chat.chief_activity = Some(ChiefActivity {
                kind: ActivityKind::Delegating,
                target: Some(super::texts::DEMO_CHIEF_SUB_TARGET.get(lang).into()),
            });
            state.chat.chief_subagents = vec![
                ChiefSubagent {
                    id: "cs-1".into(),
                    name: super::texts::DEMO_CHIEF_SUB_1_NAME.get(lang).into(),
                    task: super::texts::DEMO_CHIEF_SUB_1_TASK.get(lang).into(),
                    status: SubagentRunStatus::Running,
                    activity: Some(ChiefActivity {
                        kind: ActivityKind::Reading,
                        target: Some("0014_policies.sql".into()),
                    }),
                    started_at: mh_fixtures::NOW_MS - 32_000,
                    finished_at: None,
                },
                ChiefSubagent {
                    id: "cs-2".into(),
                    name: super::texts::DEMO_CHIEF_SUB_2_NAME.get(lang).into(),
                    task: super::texts::DEMO_CHIEF_SUB_2_TASK.get(lang).into(),
                    status: SubagentRunStatus::Done,
                    activity: None,
                    started_at: mh_fixtures::NOW_MS - 58_000,
                    finished_at: Some(mh_fixtures::NOW_MS - 14_000),
                },
            ];
        });
        s.shell.working.shown = true;
        s.shell.working.elapsed = 12.6;
        s.shell.chief_subagents_open = true;
    }
}
