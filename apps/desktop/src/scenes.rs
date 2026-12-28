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
    "chat-file-links" => shell::scenes::chat_file_links,
    "file-viewer" => shell::scenes::file_viewer,
    "chat-attachments" => shell::scenes::chat_attachments,
    "chat-inline-media" => shell::scenes::chat_inline_media,
    "media-lightbox-pdf" => shell::scenes::media_lightbox_pdf,
    "composer-dispatch" => shell::scenes::composer_dispatch,
    "composer-commands" => shell::scenes::composer_commands,
    "composer-command-token" => shell::scenes::composer_command_token,
    "composer-provider" => shell::scenes::composer_provider,
    "empty-idle" => shell::scenes::empty_idle,
    "first-start" => shell::scenes::first_start,
    "chief-working" => shell::scenes::chief_working,
    "chief-working-learning" => shell::scenes::chief_working_learning,
    "voice-recording" => shell::scenes::voice_recording,
    "acp-usage-popover" => shell::scenes::usage_popover,
    "chief-learning-bg" => shell::scenes::chief_learning_bg,
    "chief-memory-wiki" => shell::scenes::chief_memory_wiki,
    "watcher-activity" => shell::scenes::watcher_activity,
    "watcher-activity-open" => shell::scenes::watcher_activity_open,
    "watcher-activity-empty" => shell::scenes::watcher_activity_empty,
    "agent-pr-drawer" => panel::scenes::agent_pr_drawer,
    "agent-visual-drawer" => panel::scenes::agent_visual_drawer,
    "agent-task-drawer" => panel::scenes::agent_task_drawer,
    "agent-gate-drawer" => panel::scenes::agent_gate_drawer,
    "browser-fullscreen" => panel::scenes::browser_fullscreen,
    "journeys-list" => journeys::scenes::journeys_list,
    "journey-viewer" => journeys::scenes::journey_viewer,
    "settings-general" => settings::scenes::settings_general,
    "settings-chief" => settings::scenes::settings_chief,
    "settings-projects" => settings::scenes::settings_projects,
    "settings-rules-skill" => settings::scenes::settings_rules_skill,
    "settings-providers" => settings::scenes::settings_providers,
    "settings-connectors" => settings::scenes::settings_connectors,
    "settings-watchers" => settings::scenes::settings_watchers,
    "settings-watchers-slack" => settings::scenes::settings_watchers_slack,
    "settings-agents" => settings::scenes::settings_agents,
    "settings-agents-delete" => settings::scenes::settings_agents_delete,
    "settings-connector-tools" => settings::scenes::settings_connector_tools,
    "settings-connector-asks" => settings::scenes::settings_connector_asks,
    "settings-connector-refused" => settings::scenes::settings_connector_refused,
    "settings-add-connector" => settings::scenes::settings_add_connector,
    "settings-machines" => settings::scenes::settings_machines,
    "settings-projects-folder" => settings::scenes::settings_projects_folder,
    "settings-agent-editor" => settings::scenes::settings_agent_editor,
    "ui-gallery" => ui::gallery::buttons_scene,
    "ui-gallery-fields" => ui::gallery::fields_scene,
    "ui-gallery-overlays" => ui::gallery::overlays_scene,
    "ui-gallery-settings" => ui::gallery::settings_scene,
    "seamless-home-windowed" => panel::scenes::seamless_home_windowed,
    "seamless-home-fullscreen" => panel::scenes::seamless_home_fullscreen,
    "seamless-home-collapsed" => panel::scenes::seamless_home_collapsed,
    "seamless-command-palette" => panel::scenes::seamless_command_palette,
    "seamless-agent-chat" => panel::scenes::seamless_agent_chat,
    "seamless-agent-chat-progress" => panel::scenes::seamless_agent_chat_progress,
    "seamless-sidebar-states" => panel::scenes::seamless_sidebar_states,
    "seamless-chief-no-task-list" => panel::scenes::seamless_chief_no_task_list,
    "seamless-agent-completed" => panel::scenes::seamless_agent_completed,
    "bots-home" => panel::scenes::bots_home,
    "bots-add-menu" => panel::scenes::bots_add_menu,
    "bot-chat" => panel::scenes::bot_chat,
    "bot-tasks" => panel::scenes::bot_tasks,
    "bot-task-editor" => panel::scenes::bot_task_editor,
    "bot-task-editor-monthly" => panel::scenes::bot_task_editor_monthly,
    "bot-task-history" => panel::scenes::bot_task_history,
    "bot-memory" => panel::scenes::bot_memory,
    "bot-edit" => panel::scenes::bot_edit,
    "bot-group-chat" => panel::scenes::bot_group_chat,
    "bot-group-edit" => panel::scenes::bot_group_edit,
    "bot-group-tasks" => panel::scenes::bot_group_tasks,
    "tasks-overview" => panel::scenes::tasks_overview,
    "bots-leave-confirm" => panel::scenes::bots_leave_confirm,
    "agent-tool-calls-subagents" => panel::scenes::agent_tool_calls_subagents,
    "bot-group-working" => panel::scenes::bot_group_working,
    "chief-subagents" => shell::scenes::chief_subagents,
};

#[cfg(test)]
mod tests {
    use mh_i18n::Lang;
    use rune::{Env, Runtime};

    use super::*;
    use crate::app;

    fn shown_in(lang: Lang, apply: fn(&mut AppState)) -> AppState {
        let mut state = AppState::demo();
        state.edit_offline(|state| state.settings.general.language = lang.code().into());
        apply(&mut state);
        state
    }

    #[test]
    fn every_scene_keeps_the_language() {
        for (name, apply) in SCENES {
            assert_eq!(shown_in(Lang::Es, *apply).lang(), Lang::Es, "{name}");
        }
    }

    #[test]
    fn no_screen_names_the_protocol_behind_the_providers() {
        let dark = SCENES.iter().filter(|(name, _)| !name.ends_with("-light"));
        for (scene, apply) in dark {
            for lang in Lang::ALL {
                let state = shown_in(lang, *apply);
                let mut rt = Runtime::new(state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
                rt.frame(0.0);
                let read_aloud = rt.accessibility_json().to_string().to_lowercase();
                assert!(!read_aloud.contains("acp"), "{scene}");
                for element in rt.elements() {
                    for shown in [element.text, element.label, element.help]
                        .into_iter()
                        .flatten()
                    {
                        assert!(!shown.to_lowercase().contains("acp"), "{scene}: {shown}");
                    }
                }
            }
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
