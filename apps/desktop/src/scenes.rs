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
    s.nav.bots_v2 = false;
    apply(s);
    s.edit_offline(|state| {
        state.settings.general.theme = theme;
        state.settings.general.language = lang.code().into();
    });
}

fn bots_v2_home(s: &mut AppState) {
    s.nav.bots_v2 = true;
    s.panel.bots.right_sidebar_open = false;
    s.panel.bots.bot_modal = None;
    s.panel.bots.group_tasks_modal = false;
}

fn bots_v2_sidebar(s: &mut AppState) {
    bots_v2_home(s);
    s.panel.bots.right_sidebar_open = true;
}

fn bots_v2_group_chat(s: &mut AppState) {
    bots_v2_home(s);
    let gid = s
        .client
        .state()
        .agents
        .bot_groups()
        .next()
        .map(|g| g.id.clone());
    if let Some(gid) = gid {
        s.panel.bots.joined = Some(panel::bots::JoinedSelection::BotGroup(gid));
    }
}

fn bots_v2_group_sidebar(s: &mut AppState) {
    bots_v2_group_chat(s);
    s.panel.bots.right_sidebar_open = true;
}

fn bots_v2_group_tasks(s: &mut AppState) {
    bots_v2_group_sidebar(s);
    let gid = s
        .client
        .state()
        .agents
        .bot_groups()
        .next()
        .map(|g| g.id.clone());
    if let Some(gid) = gid {
        panel::bots::workspace::open_group_tasks_modal(s, &gid);
    }
}

fn bots_v2_usage_popover(s: &mut AppState) {
    bots_v2_sidebar(s);
    shell::scenes::usage_popover(s);
}

fn bots_v2_keep_awake(s: &mut AppState) {
    bots_v2_sidebar(s);
    s.keep_awake.set_demo_active(true);
}

fn bots_v2_fullscreen(s: &mut AppState) {
    bots_v2_sidebar(s);
    s.demo_fullscreen = Some(true);
}

fn bots_v2_settings(s: &mut AppState) {
    bots_v2_sidebar(s);
    settings::scenes::settings_general(s);
}

fn bots_v2_journeys(s: &mut AppState) {
    bots_v2_home(s);
    journeys::scenes::journeys_list(s);
}

fn bots_v2_modal(s: &mut AppState, section: panel::bots::BotModalSection) {
    bots_v2_sidebar(s);
    let first_id = s.client.state().agents.bots().next().map(|b| b.id.clone());
    if let Some(bot_id) = first_id {
        panel::bots::workspace::open_bot_modal(s, &bot_id, section);
    }
}

fn bots_v2_modal_tasks(s: &mut AppState) {
    bots_v2_modal(s, panel::bots::BotModalSection::Tasks);
}

fn bots_v2_modal_watchers(s: &mut AppState) {
    bots_v2_modal(s, panel::bots::BotModalSection::Watchers);
}

fn bots_v2_modal_learning(s: &mut AppState) {
    bots_v2_modal(s, panel::bots::BotModalSection::Learning);
}

fn bots_v2_modal_rules(s: &mut AppState) {
    bots_v2_modal(s, panel::bots::BotModalSection::Rules);
}

fn bots_v2_modal_identity(s: &mut AppState) {
    bots_v2_modal(s, panel::bots::BotModalSection::Identity);
}

fn settings_provider_registry(s: &mut AppState) {
    bots_v2_home(s);
    settings::scenes::settings_providers(s);
    s.settings.providers_tab = 1;
}

fn settings_providers_unavailable(s: &mut AppState) {
    use mh_protocol::providers::{UnavailableCode, UnavailableReason};
    bots_v2_home(s);
    settings::scenes::settings_providers(s);
    s.settings.providers_tab = 0;
    s.edit_offline(|state| {
        for p in &mut state.providers.providers {
            match p.id.as_str() {
                "openai" => {
                    p.available = false;
                    p.models.clear();
                    p.usage = None;
                    p.unavailable_reason = Some(Box::new(UnavailableReason::new(
                        UnavailableCode::NotSupported,
                    )));
                }
                "opencode" => {
                    p.available = false;
                    p.models.clear();
                    p.usage = None;
                    p.unavailable_reason = Some(Box::new(UnavailableReason::new(
                        UnavailableCode::NotInstalled,
                    )));
                }
                "zcode" => {
                    p.available = false;
                    p.models.clear();
                    p.usage = None;
                    p.unavailable_reason =
                        Some(Box::new(UnavailableReason::old_cli("0.115.0", "0.118.5")));
                }
                _ => {}
            }
        }
    });
}

fn bots_v2_paused(s: &mut AppState) {
    bots_v2_home(s);
    s.edit_offline(|state| {
        for a in &mut state.agents.agents {
            if !a.is_bot() {
                a.archived = true;
            }
        }
        if let Some(sol) = state.agents.agents.iter_mut().find(|a| a.id == "bot-sol") {
            if let Some(cfg) = &mut sol.bot {
                cfg.paused = true;
            }
            sol.messages.clear();
        }
    });
}

fn bots_v2_context_menu(s: &mut AppState) {
    bots_v2_home(s);
    panel::bots::workspace::preview_bot_context_menu(s, "bot-vera", 168.0, 170.0, Some(1));
}

fn bots_v2_delete_bot(s: &mut AppState) {
    bots_v2_home(s);
    s.panel.bots.pending_delete_bot = Some("bot-kira".into());
}

fn bots_v2_model_picker(s: &mut AppState) {
    bots_v2_home(s);
    let pairs = mh_fixtures::opencode_composite_models();
    let models: Vec<String> = pairs.iter().map(|(id, _)| id.clone()).collect();
    let model_names = pairs.into_iter().collect();
    let chosen = models.first().cloned();
    s.edit_offline(|state| {
        if let Some(p) = state
            .providers
            .providers
            .iter_mut()
            .find(|p| p.id == "opencode")
        {
            p.models = models;
            p.model_names = model_names;
            p.model_efforts = mh_fixtures::opencode_composite_model_efforts();
        }
        if let Some(cfg) = state
            .settings
            .providers
            .iter_mut()
            .find(|p| p.id == "opencode")
        {
            cfg.enabled = true;
        }
        if let Some(bot) = state.agents.agents.iter_mut().find(|a| a.is_bot()) {
            bot.provider = "opencode".into();
            bot.model = chosen;
            bot.effort = Some("high".into());
        }
    });
    s.panel.open_provider_picker();
}

fn bots_v2_sidebar_previews(s: &mut AppState) {
    use mh_protocol::agents::{AgentMessage, AgentMessageSender};
    bots_v2_home(s);
    let es = s.lang() == mh_i18n::Lang::Es;
    s.edit_offline(|state| {
        for a in &mut state.agents.agents {
            if let Some(cfg) = &mut a.bot {
                cfg.pinned = false;
            }
        }
        if let Some(sol) = state.agents.agents.iter_mut().find(|a| a.id == "bot-sol") {
            sol.messages.push(AgentMessage {
                id: "sol-preview-md".into(),
                sender: AgentMessageSender::Agent,
                text: if es {
                    "## Resumen semanal\n- Gasto **$217.87 MXN** en [Meta Ads](https://ads.example.com)\n- Archivo: file:///tmp/reporte_cpa.csv#L12"
                } else {
                    "## Weekly Summary\n- Spent **$217.87 MXN** on [Meta Ads](https://ads.example.com)\n- File: file:///tmp/cpa_report.csv#L12"
                }
                .into(),
                at: 100,
                attachments: Vec::new(),
                error: None,
                reply_to: None,
                scheduled_run: None,

                agent_completion: None,
            });
        }
        if let Some(vera) = state.agents.agents.iter_mut().find(|a| a.id == "bot-vera") {
            vera.messages.push(AgentMessage {
                id: "vera-preview-md".into(),
                sender: AgentMessageSender::Agent,
                text: if es {
                    "> Revisa ![](https://cdn.example.com/cpa.png) y ejecuta `SELECT * FROM ads`"
                } else {
                    "> Check ![](https://cdn.example.com/cpa.png) and run `SELECT * FROM ads`"
                }
                .into(),
                at: 101,
                attachments: Vec::new(),
                error: None,
                reply_to: None,
                scheduled_run: None,

                agent_completion: None,
            });
        }
        if let Some(mateo) = state.agents.agents.iter_mut().find(|a| a.id == "bot-mateo") {
            mateo.messages.push(AgentMessage {
                id: "mateo-preview-md".into(),
                sender: AgentMessageSender::Agent,
                text: if es {
                    "![Tendencia de hooks](https://cdn.example.com/hooks.png)\n```txt\n3 hooks listos para probar hoy\n```"
                } else {
                    "![Hook trend](https://cdn.example.com/hooks.png)\n```txt\n3 hooks ready to test today\n```"
                }
                .into(),
                at: 102,
                attachments: Vec::new(),
                error: None,
                reply_to: None,
                scheduled_run: None,

                agent_completion: None,
            });
        }
    });
}

fn bots_v2_learning(s: &mut AppState) {
    bots_v2_home(s);
    s.edit_offline(|state| {
        let provider = state.settings.chief.self_learning.provider.clone();
        let model = state.settings.chief.self_learning.model.clone();
        state
            .learning
            .apply(&mh_protocol::learning::Event::ReviewStarted {
                agent: mh_protocol::learning::bot_chat_task_id("bot-sol"),
                provider,
                model,
            });
    });
}

fn bots_v2_learning_popover(s: &mut AppState) {
    bots_v2_learning(s);
    s.panel.bots.learning_popover = Some("bot-sol".into());
}

fn bots_v2_agent_drawer(s: &mut AppState) {
    panel::scenes::deployed_agent_activity(s);
    s.nav.bots_v2 = true;
    s.nav.panel_open = false;
    s.demo_fullscreen = None;
    s.panel.bots.right_sidebar_open = false;
    s.panel.bots.bot_modal = None;
    s.panel.bots.group_tasks_modal = false;
}

fn bots_v2_zoom_80(s: &mut AppState) {
    bots_v2_home(s);
    s.zoom.set_pct(80);
}

fn bots_v2_zoom_130(s: &mut AppState) {
    bots_v2_home(s);
    s.zoom.set_pct(130);
}

fn bots_v2_zoom_150(s: &mut AppState) {
    bots_v2_home(s);
    s.zoom.set_pct(150);
}

pub const SCENES: &[Scene] = scenes! {
    "main-chat" => shell::scenes::main_chat,
    "chat-file-links" => shell::scenes::chat_file_links,
    "file-viewer" => shell::scenes::file_viewer,
    "chat-attachments" => shell::scenes::chat_attachments,
    "chat-inline-media" => shell::scenes::chat_inline_media,
    "media-lightbox-image" => shell::scenes::media_lightbox_image,
    "media-lightbox-image-zoomed" => shell::scenes::media_lightbox_image_zoomed,
    "media-lightbox-pdf" => shell::scenes::media_lightbox_pdf,
    "media-lightbox-video" => shell::scenes::media_lightbox_video,
    "bot-chat-video" => shell::scenes::bot_chat_video,
    "composer-dispatch" => shell::scenes::composer_dispatch,
    "composer-commands" => shell::scenes::composer_commands,
    "composer-command-token" => shell::scenes::composer_command_token,
    "composer-provider" => shell::scenes::composer_provider,
    "composer-provider-opencode" => shell::scenes::composer_provider_opencode,
    "composer-provider-opencode-hy4" => shell::scenes::composer_provider_opencode_hy4,
    "composer-provider-opencode-deepseek" => shell::scenes::composer_provider_opencode_deepseek,
    "composer-provider-opencode-no-effort" => shell::scenes::composer_provider_opencode_no_effort,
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
    "settings-phone-code" => settings::scenes::settings_phone_code,
    "settings-phone-error" => settings::scenes::settings_phone_error,
    "settings-projects" => settings::scenes::settings_projects,
    "settings-providers" => settings::scenes::settings_providers,
    "settings-providers-unavailable" => settings_providers_unavailable,
    "settings-connectors" => settings::scenes::settings_connectors,
    "settings-connector-tools" => settings::scenes::settings_connector_tools,
    "settings-connector-asks" => settings::scenes::settings_connector_asks,
    "settings-connector-refused" => settings::scenes::settings_connector_refused,
    "settings-add-connector" => settings::scenes::settings_add_connector,
    "settings-machines" => settings::scenes::settings_machines,
    "settings-projects-folder" => settings::scenes::settings_projects_folder,
    "ui-gallery" => ui::gallery::buttons_scene,
    "ui-gallery-fields" => ui::gallery::fields_scene,
    "ui-gallery-overlays" => ui::gallery::overlays_scene,
    "ui-gallery-settings" => ui::gallery::settings_scene,
    "seamless-home-windowed" => panel::scenes::seamless_home_windowed,
    "seamless-home-fullscreen" => panel::scenes::seamless_home_fullscreen,
    "seamless-home-collapsed" => panel::scenes::seamless_home_collapsed,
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
    "agent-subagents" => panel::scenes::agent_subagents,
    "bot-group-working" => panel::scenes::bot_group_working,
    "chief-subagents" => shell::scenes::chief_subagents,
    "deployed-agent-activity" => panel::scenes::deployed_agent_activity,
    "bots-v2-home" => bots_v2_home,
    "bots-v2-sidebar" => bots_v2_sidebar,
    "bots-v2-group-chat" => bots_v2_group_chat,
    "bots-v2-group-sidebar" => bots_v2_group_sidebar,
    "bots-v2-group-tasks" => bots_v2_group_tasks,
    "bots-v2-usage-popover" => bots_v2_usage_popover,
    "bots-v2-keep-awake" => bots_v2_keep_awake,
    "bots-v2-fullscreen" => bots_v2_fullscreen,
    "bots-v2-settings" => bots_v2_settings,
    "bots-v2-journeys" => bots_v2_journeys,
    "bots-v2-modal-tasks" => bots_v2_modal_tasks,
    "bots-v2-modal-watchers" => bots_v2_modal_watchers,
    "bots-v2-modal-learning" => bots_v2_modal_learning,
    "bots-v2-modal-rules" => bots_v2_modal_rules,
    "bots-v2-modal-identity" => bots_v2_modal_identity,
    "bots-v2-paused" => bots_v2_paused,
    "bots-v2-context-menu" => bots_v2_context_menu,
    "bots-v2-delete-bot" => bots_v2_delete_bot,
    "bots-v2-sidebar-previews" => bots_v2_sidebar_previews,
    "bots-v2-learning" => bots_v2_learning,
    "bots-v2-learning-popover" => bots_v2_learning_popover,
    "bots-v2-model-picker" => bots_v2_model_picker,
    "bots-v2-agent-drawer" => bots_v2_agent_drawer,
    "bots-v2-zoom-80" => bots_v2_zoom_80,
    "bots-v2-zoom-130" => bots_v2_zoom_130,
    "bots-v2-zoom-150" => bots_v2_zoom_150,
    "settings-provider-registry" => settings_provider_registry,
    "task-identity-agents" => panel::scenes::task_identity_agents,
    "task-identity-floating" => panel::scenes::task_identity_floating,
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
