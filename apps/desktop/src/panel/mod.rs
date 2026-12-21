use rune::{Cx, El, el};

use crate::app::AppState;

#[derive(Default)]
pub struct PanelState {}

pub fn view(_s: &AppState, _cx: &mut Cx<AppState>) -> El {
    el()
}

pub fn overlays(_s: &AppState, _cx: &mut Cx<AppState>) -> El {
    el()
}

pub mod scenes {
    use crate::app::AppState;

    pub fn filter_open(_s: &mut AppState) {}
    pub fn filtered_active(_s: &mut AppState) {}
    pub fn agent_pr_drawer(_s: &mut AppState) {}
    pub fn agent_visual_drawer(_s: &mut AppState) {}
    pub fn agent_gate_drawer(_s: &mut AppState) {}
    pub fn agent_request_changes(_s: &mut AppState) {}
    pub fn browser_fullscreen(_s: &mut AppState) {}
}
