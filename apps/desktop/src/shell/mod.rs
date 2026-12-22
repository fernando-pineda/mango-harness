mod chat;
mod composer;
mod draft;
mod learning;
mod look;
mod picker;
pub mod recording;
pub mod texts;
mod time;
mod topbar;
mod working;

#[cfg(test)]
mod tests;

use std::path::Path;

use mh_protocol::learning::Store;
use mh_protocol::{Command, MessageId};
use rune::{Cx, El, TextEdit, Tx, col};

use crate::app::AppState;
use crate::panel;

pub use draft::{read, remove, write};
pub use look::Look;

pub struct ShellState {
    composer: TextEdit,
    draft: draft::DraftFile,
    pub last_look: look::LastLook,
    picker: Option<picker::Picker>,
    picker_search: TextEdit,
    dismissed_query: Option<usize>,
    recording: Option<recording::Recording>,
    returned_audio: Vec<recording::Recording>,
    reply_to: Option<MessageId>,
    editing: Option<chat::Editing>,
    active_message: Option<MessageId>,
    pinned_actions: Vec<MessageId>,
    more: Option<MessageId>,
    usage: Option<String>,
    provider_open: bool,
    model_query: TextEdit,
    learning_open: bool,
    learning_tab: Store,
    focus_composer: bool,
    working: working::Working,
}

impl Default for ShellState {
    fn default() -> Self {
        Self {
            composer: TextEdit::default(),
            draft: draft::DraftFile::default(),
            last_look: look::LastLook::default(),
            picker: None,
            picker_search: TextEdit::default(),
            dismissed_query: None,
            recording: None,
            returned_audio: Vec::new(),
            reply_to: None,
            editing: None,
            active_message: None,
            pinned_actions: Vec::new(),
            more: None,
            usage: None,
            provider_open: false,
            model_query: TextEdit::default(),
            learning_open: false,
            learning_tab: Store::Memorias,
            focus_composer: false,
            working: working::Working::default(),
        }
    }
}

impl ShellState {
    fn touch_message(&mut self, id: &MessageId, inside: bool) {
        if self.more.is_some() {
            return;
        }
        if inside {
            self.active_message = Some(id.clone());
        } else if self.active_message.as_ref() == Some(id) {
            self.active_message = None;
        }
    }

    fn close_more(&mut self, keep_actions: bool) {
        self.active_message = self.more.take().filter(|_| keep_actions);
    }
}

pub fn topbar(s: &AppState, cx: &mut Cx<AppState>) -> El {
    topbar::topbar(s, s.now_ms(cx))
}

pub fn chat_column(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let now = s.now_ms(cx);
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .items_center()
        .child(chat::stream(s, cx, now))
        .child(
            col()
                .w_full()
                .max_w(chat::COLUMN_W)
                .pt(6.0)
                .px(chat::COLUMN_PX)
                .pb(22.0)
                .child(composer::area(s, now)),
        )
}

pub fn open(s: &mut AppState, folder: &Path, tx: &mut Tx) {
    look::open(s, folder);
    draft::open(s, folder, tx);
    panel::open_voices(s, folder, tx);
}

pub fn keep_draft(s: &mut AppState, tx: &mut Tx) {
    draft::keep(s, tx);
    panel::keep_voices(s, tx);
}

pub fn is_recording(s: &AppState) -> bool {
    let recording = s.shell.recording.as_ref();
    recording.is_some_and(recording::Recording::is_live)
}

pub fn restore(s: &mut AppState, command: Command) {
    use mh_protocol::chat::Command as Chat;
    match command {
        Command::Chat(Chat::Send { text, reply_to }) => {
            composer::add_above(&mut s.shell.composer, &text);
            s.shell.reply_to = s.shell.reply_to.take().or(reply_to);
        }
        Command::Chat(Chat::Edit { id, text }) if s.shell.editing.is_none() => {
            s.shell.editing = Some(chat::Editing::new(id, text));
        }
        Command::Chat(Chat::SendAudio {
            data_b64, reply_to, ..
        }) => {
            s.shell
                .returned_audio
                .extend(recording::returned(&data_b64));
            s.shell.reply_to = s.shell.reply_to.take().or(reply_to);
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
    draft::poll(s, tx) | recording::poll(s, tx) | working::poll(s, tx)
}

pub mod scenes {
    use mh_protocol::learning::Event;
    use rune::TextEdit;

    use super::{picker, recording};
    use crate::app::AppState;

    pub fn main_chat(_s: &mut AppState) {}

    pub fn composer_dispatch(s: &mut AppState) {
        let text = "#kinal-web";
        s.shell.composer = TextEdit::new(text);
        s.shell.composer.set_caret(text.len());
        s.shell.pinned_actions = vec!["m1".into(), "m2".into()];
        s.shell.focus_composer = true;
        picker::refresh(s);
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
}
