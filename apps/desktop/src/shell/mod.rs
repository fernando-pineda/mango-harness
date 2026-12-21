use rune::{Cx, El, el};

use crate::app::AppState;

#[derive(Default)]
pub struct ShellState {}

pub fn topbar(_s: &AppState, _cx: &mut Cx<AppState>) -> El {
    el()
}

pub fn chat_column(_s: &AppState, _cx: &mut Cx<AppState>) -> El {
    el()
}

pub mod scenes {
    use crate::app::AppState;

    pub fn main_chat(_s: &mut AppState) {}
    pub fn composer_dispatch(_s: &mut AppState) {}
    pub fn empty_idle(s: &mut AppState) {
        *s = AppState::with(mh_fixtures::empty());
    }
    pub fn voice_recording(_s: &mut AppState) {}
    pub fn usage_popover(_s: &mut AppState) {}
    pub fn chief_learning_bg(_s: &mut AppState) {}
    pub fn chief_memory_wiki(_s: &mut AppState) {}
}
