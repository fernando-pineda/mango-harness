use mh_protocol::settings::Theme;

use crate::app::AppState;
use crate::{journeys, panel, settings, shell, ui};

type Scene = (&'static str, fn(&mut AppState));

macro_rules! scenes {
    ($($name:literal => $apply:path,)*) => {
        &[$(
            ($name, |s| show(s, Theme::Dark, $apply)),
            (concat!($name, "-light"), |s| show(s, Theme::Light, $apply)),
        )*]
    };
}

fn show(s: &mut AppState, theme: Theme, apply: fn(&mut AppState)) {
    let lang = s.lang();
    *s = AppState::demo_in(lang);
    apply(s);
    s.edit_offline(|state| {
        state.settings.general.theme = theme;
        state.settings.general.language = lang.code().into();
    });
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
    "ui-gallery" => ui::gallery::scene,
};

#[cfg(test)]
mod tests {
    use mh_i18n::Lang;

    use super::*;

    #[test]
    fn every_scene_keeps_the_language() {
        for (name, apply) in SCENES {
            let mut state = AppState::demo();
            state.edit_offline(|state| state.settings.general.language = "es".into());
            apply(&mut state);
            assert_eq!(state.lang(), Lang::Es, "{name}");
        }
    }

    #[test]
    fn a_scene_shows_the_conversation_in_its_language() {
        let (_, main_chat) = SCENES[0];
        let mut state = AppState::demo_in(Lang::Es);
        main_chat(&mut state);
        let spanish = mh_fixtures::demo_in(Lang::Es);
        assert_eq!(state.client.state().chat, spanish.chat);
    }
}
