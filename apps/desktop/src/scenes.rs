use mh_client::Client;
use mh_protocol::settings::Theme;

use crate::app::AppState;
use crate::{journeys, panel, settings, shell};

type Scene = (&'static str, fn(&mut AppState));

fn set_theme(s: &mut AppState, theme: Theme) {
    let mut state = s.client.state().clone();
    state.settings.general.theme = theme;
    s.client = Client::offline(state);
}

macro_rules! scenes {
    ($($name:literal => $apply:path,)*) => {
        &[$(
            ($name, |s| {
                *s = AppState::demo();
                $apply(s);
                set_theme(s, Theme::Dark);
            }),
            (concat!($name, "-light"), |s| {
                *s = AppState::demo();
                $apply(s);
                set_theme(s, Theme::Light);
            }),
        )*]
    };
}

pub const SCENES: &[Scene] = scenes! {
    "main-chat" => shell::scenes::main_chat,
    "composer-dispatch" => shell::scenes::composer_dispatch,
    "empty-idle" => shell::scenes::empty_idle,
    "voice-recording" => shell::scenes::voice_recording,
    "acp-usage-popover" => shell::scenes::usage_popover,
    "chief-learning-bg" => shell::scenes::chief_learning_bg,
    "chief-memory-wiki" => shell::scenes::chief_memory_wiki,
    "filter-open" => panel::scenes::filter_open,
    "filtered-active" => panel::scenes::filtered_active,
    "agent-pr-drawer" => panel::scenes::agent_pr_drawer,
    "agent-visual-drawer" => panel::scenes::agent_visual_drawer,
    "agent-gate-drawer" => panel::scenes::agent_gate_drawer,
    "agent-request-changes" => panel::scenes::agent_request_changes,
    "browser-fullscreen" => panel::scenes::browser_fullscreen,
    "journeys-list" => journeys::scenes::journeys_list,
    "journey-viewer" => journeys::scenes::journey_viewer,
    "settings-general" => settings::scenes::settings_general,
    "settings-chief" => settings::scenes::settings_chief,
    "settings-projects" => settings::scenes::settings_projects,
    "settings-rules-skill" => settings::scenes::settings_rules_skill,
    "settings-providers" => settings::scenes::settings_providers,
    "settings-connectors" => settings::scenes::settings_connectors,
    "settings-connector-tools" => settings::scenes::settings_connector_tools,
    "settings-browser-session" => settings::scenes::settings_browser_session,
    "settings-shortcuts" => settings::scenes::settings_shortcuts,
};
