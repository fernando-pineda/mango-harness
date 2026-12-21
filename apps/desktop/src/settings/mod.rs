use rune::{Cx, El, el};

use crate::app::AppState;

#[derive(Default)]
pub struct SettingsState {}

pub fn view(_s: &AppState, _cx: &mut Cx<AppState>) -> El {
    el()
}

pub mod scenes {
    use crate::app::AppState;

    pub fn settings_general(_s: &mut AppState) {}
    pub fn settings_chief(_s: &mut AppState) {}
    pub fn settings_projects(_s: &mut AppState) {}
    pub fn settings_rules_skill(_s: &mut AppState) {}
    pub fn settings_providers(_s: &mut AppState) {}
    pub fn settings_connectors(_s: &mut AppState) {}
    pub fn settings_connector_tools(_s: &mut AppState) {}
    pub fn settings_browser_session(_s: &mut AppState) {}
    pub fn settings_shortcuts(_s: &mut AppState) {}
}
