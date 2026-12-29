use mh_i18n::Lang;
use mh_protocol::Command;
use mh_protocol::agents::Command as AgentCommand;
use mh_protocol::connectors::{Command as ConnectorCommand, WatcherRouting};
use mh_protocol::providers::Command as ProviderCommand;
use mh_protocol::settings::Command as SettingsCommand;
use rune::{Env, Runtime, TextEdit};

use crate::app::{self, AppState, SettingsSection};
use crate::panel::bots::BotModalSection;
use crate::settings;

const WINDOW: (f32, f32) = (1440.0, 900.0);

fn v2_runtime(prepare: impl FnOnce(&mut AppState)) -> Runtime<AppState> {
    let mut state = AppState::demo();
    prepare(&mut state);
    let mut rt = Runtime::new(state, app::view, WINDOW, Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn shows(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

#[test]
fn bots_v2_is_default_layout_with_pinned_grid_minimal_header_and_native_chat() {
    let mut rt = v2_runtime(|_| ());
    assert!(rt.state.nav.bots_v2);
    assert!(shows(&rt, "bots-v2-workspace"));
    assert!(shows(&rt, "bots-v2-sidebar"));
    assert!(shows(&rt, "bots-v2-pinned-grid"));
    assert!(shows(&rt, "bots-v2-pin-bot-sol"));
    assert!(shows(&rt, "bots-v2-pin-bot-vera"));
    assert!(shows(&rt, "bots-v2-pin-bot-mateo"));
    assert!(shows(&rt, "bots-v2-header"));
    assert!(shows(&rt, "bots-v2-head-pill"));
    assert!(shows(&rt, "bots-v2-sidebar-toggle"));
    assert!(!shows(&rt, "topbar-panel"));
    assert!(shows(&rt, "agent-chat-composer"));
    assert!(shows(&rt, "agent-composer-provider"));
    assert!(shows(&rt, "topbar-settings"));
    assert!(!shows(&rt, "bots-v2-profile-footer"));
    assert!(!shows(&rt, "bots-v2-footer-settings"));
    assert!(!shows(&rt, "command-palette-trigger"));
    assert!(!shows(&rt, "bots-v2-right-sidebar"));
    assert!(!shows(&rt, "keep-awake-dot"));
    assert!(rt.duplicate_keys().is_empty());

    // Global Settings remains accessible from the topbar without the sidebar footer.
    rt.click("topbar-settings");
    rt.frame(1.0);
    assert!(rt.state.nav.settings.is_some());
    rt.click("topbar-settings");
    rt.frame(1.0);
    assert!(rt.state.nav.settings.is_none());

    // Search filters bots in sidebar
    rt.click("bots-v2-search-btn");
    rt.frame(1.0);
    assert!(shows(&rt, "bots-v2-search-input"));
    rt.update(|s, _| s.panel.bots.sidebar_search = TextEdit::new("Kira"));
    rt.frame(1.0);
    assert!(shows(&rt, "bots-v2-row-bot-kira"));
    assert!(!shows(&rt, "bots-v2-pinned-grid"));
}

#[test]
fn right_sidebar_and_settings_style_bot_modals_work_in_en_and_es() {
    for lang in Lang::ALL {
        let mut rt = v2_runtime(|s| {
            s.edit_offline(|w| w.settings.general.language = lang.code().into());
        });

        // Topbar omits duplicate panel toggle; chat header button toggles right sidebar
        assert!(!shows(&rt, "topbar-panel"));
        rt.click("bots-v2-sidebar-toggle");
        rt.frame(1.0);
        assert!(shows(&rt, "bots-v2-right-sidebar"));
        assert!(shows(&rt, "bots-v2-browser-section"));
        assert!(shows(&rt, "bots-v2-opt-tasks"));
        assert!(shows(&rt, "bots-v2-opt-watchers"));
        assert!(shows(&rt, "bots-v2-opt-learning"));
        assert!(shows(&rt, "bots-v2-opt-rules"));
        assert!(shows(&rt, "bots-v2-opt-identity"));
        assert!(!shows(&rt, "bots-v2-sidebar-pause"));
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // Ensure zero "Live" labels or "ACP" text anywhere
        for el in rt.elements() {
            for s in [el.text, el.label, el.help].into_iter().flatten() {
                assert_ne!(s.trim(), "Live", "unexpected Live badge in {lang:?}");
                assert!(
                    !s.to_lowercase().contains("acp"),
                    "protocol name leaked in {lang:?}: {s}"
                );
            }
        }

        // Open Scheduled tasks modal
        rt.click("bots-v2-opt-tasks");
        rt.frame(1.0);
        assert_eq!(rt.state.panel.bots.bot_modal, Some(BotModalSection::Tasks));
        assert!(shows(&rt, "bot-modal-tasks-page"));
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // Switch to Watchers and configure a bot-scoped watcher
        rt.click("bot-modal-nav-watchers");
        rt.frame(1.0);
        assert!(shows(&rt, "bot-modal-watchers-page"));
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // Switch to Learning (Memories + Wiki + Self-learning toggle)
        rt.click("bot-modal-nav-learning");
        rt.frame(1.0);
        assert!(shows(&rt, "bot-modal-learning-page"));
        rt.click("bot-modal-tab-wiki");
        rt.frame(1.0);
        assert!(shows(&rt, "bot-modal-wiki-title"));
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // Switch to Rules & source of truth
        rt.click("bot-modal-nav-rules");
        rt.frame(1.0);
        assert!(shows(&rt, "bot-modal-rules-page"));
        assert!(shows(&rt, "bot-modal-override-local"));
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // Switch to Identity & model
        rt.click("bot-modal-nav-identity");
        rt.frame(1.0);
        assert!(shows(&rt, "bot-modal-identity-page"));
        assert!(shows(&rt, "bot-modal-id-pin"));
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // Close modal and toggle right sidebar closed via the chat header button
        rt.click("bot-modal-close");
        rt.frame(1.0);
        assert_eq!(rt.state.panel.bots.bot_modal, None);
        rt.click("bots-v2-sidebar-toggle");
        rt.frame(1.0);
        assert!(!shows(&rt, "bots-v2-right-sidebar"));
    }
}

#[test]
fn bot_modal_actions_dispatch_v2_protocol_commands() {
    let mut rt = v2_runtime(|s| {
        s.panel.bots.right_sidebar_open = true;
    });

    // Save bot-scoped watcher
    rt.click("bots-v2-opt-watchers");
    rt.frame(1.0);
    rt.click("bot-modal-add-watcher");
    rt.frame(1.0);
    rt.update(|s, _| {
        s.panel.bots.watcher_editor.name = TextEdit::new("Stripe Alerts");
        s.panel.bots.watcher_editor.instructions = TextEdit::new("Escalate failed renewals");
    });
    rt.frame(1.0);
    rt.click("bot-watcher-save");
    rt.frame(1.0);
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Connectors(ConnectorCommand::UpsertWatcher(cfg))
            if cfg.name == "Stripe Alerts"
                && cfg.bot_id.as_deref() == Some("bot-sol")
                && cfg.routing == WatcherRouting::NotifyBot
    )));

    // Add bot wiki entry & toggle self-learning
    rt.click("bot-modal-nav-learning");
    rt.frame(1.0);
    rt.click("bot-modal-self-learning");
    rt.frame(1.0);
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SetBotSelfLearning { id, enabled: false }) if id == "bot-sol"
    )));
    rt.click("bot-modal-tab-wiki");
    rt.frame(1.0);
    rt.update(|s, _| {
        s.panel.bots.wiki_title_input = TextEdit::new("Playbook");
        s.panel.bots.wiki_content_input = TextEdit::new("Verify cohorts weekly.");
    });
    rt.frame(1.0);
    rt.click("bot-modal-wiki-add");
    rt.frame(1.0);
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::UpsertBotWiki { bot, title, .. })
            if bot == "bot-sol" && title == "Playbook"
    )));

    // Save bot rules
    rt.click("bot-modal-nav-rules");
    rt.frame(1.0);
    rt.update(|s, _| {
        s.panel.bots.bot_rules_draft = Some(("bot-sol".into(), TextEdit::new("Use real SQL.")));
    });
    rt.frame(1.0);
    rt.click("bot-modal-rules-save");
    rt.frame(1.0);
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SetBotRules { id, rules, .. })
            if id == "bot-sol" && rules == "Use real SQL."
    )));
}

#[test]
fn paused_empty_bot_and_empty_workspace_states_render_cleanly() {
    let mut rt = v2_runtime(|s| {
        s.panel.bots.right_sidebar_open = true;
        s.edit_offline(|w| {
            for a in &mut w.agents.agents {
                if !a.is_bot() {
                    a.archived = true;
                }
            }
            if let Some(sol) = w.agents.agents.iter_mut().find(|a| a.id == "bot-sol") {
                if let Some(cfg) = &mut sol.bot {
                    cfg.paused = true;
                }
                sol.messages.clear();
            }
        });
    });
    assert!(shows(&rt, "bots-v2-paused-empty"));
    assert!(shows(&rt, "bots-v2-right-sidebar"));
    assert!(!shows(&rt, "bots-v2-sidebar-pause"));
    assert!(!shows(&rt, "bots-v2-floating-agents"));
    rt.click("bots-v2-resume-btn");
    rt.frame(1.0);
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SetBotPaused { id, paused: false }) if id == "bot-sol"
    )));

    // Paused bot with existing messages still shows the inline resume banner, not a sidebar pause footer.
    let mut paused_with_history = v2_runtime(|s| {
        s.panel.bots.right_sidebar_open = true;
        s.edit_offline(|w| {
            if let Some(sol) = w.agents.agents.iter_mut().find(|a| a.id == "bot-sol")
                && let Some(cfg) = &mut sol.bot
            {
                cfg.paused = true;
            }
        });
    });
    assert!(shows(&paused_with_history, "bots-v2-paused-banner"));
    assert!(shows(&paused_with_history, "bots-v2-right-sidebar"));
    assert!(!shows(&paused_with_history, "bots-v2-sidebar-pause"));
    paused_with_history.click("bots-v2-paused-banner-resume");
    paused_with_history.frame(1.0);
    assert!(
        paused_with_history
            .state
            .client
            .sent()
            .iter()
            .any(|cmd| matches!(
                cmd,
                Command::Agents(AgentCommand::SetBotPaused { id, paused: false }) if id == "bot-sol"
            ))
    );

    let empty = v2_runtime(|s| {
        s.edit_offline(|w| {
            w.agents.agents.clear();
            w.agents.groups.clear();
        });
    });
    assert!(shows(&empty, "bots-v2-empty"));
    assert!(shows(&empty, "bots-v2-empty-new"));
    assert!(!shows(&empty, "bots-v2-profile-footer"));
    assert!(!shows(&empty, "bots-v2-footer-settings"));
}

#[test]
fn left_sidebar_list_fills_full_height_without_footer_in_en_and_es() {
    for lang in Lang::ALL {
        let rt = v2_runtime(|s| {
            s.edit_offline(|w| {
                w.settings.general.language = lang.code().into();
                if let Some(template) = w.agents.agents.iter().find(|a| a.is_bot()).cloned() {
                    for i in 0..14 {
                        let mut extra = template.clone();
                        extra.id = format!("bot-overflow-{i}");
                        extra.name = format!(
                            "Extra Bot {i} With A Long Realistic Name For Truncation Check"
                        );
                        if let Some(cfg) = &mut extra.bot {
                            cfg.pinned = false;
                        }
                        w.agents.agents.push(extra);
                    }
                }
            });
        });

        assert!(shows(&rt, "bots-v2-sidebar"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-list"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-profile-footer"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-footer-settings"), "{lang:?}");
        assert!(!shows(&rt, "command-palette-trigger"), "{lang:?}");
        assert!(shows(&rt, "topbar-settings"), "{lang:?}");
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        let sidebar = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("bots-v2-sidebar"))
            .expect("bots-v2-sidebar present");
        let list = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("bots-v2-list"))
            .expect("bots-v2-list present");
        let sidebar_bottom = sidebar.rect[1] + sidebar.rect[3];
        let list_bottom = list.rect[1] + list.rect[3];
        assert!(
            (sidebar_bottom - list_bottom).abs() <= 1.0,
            "expected list to reach sidebar bottom without footer gap in {lang:?}: sidebar_bottom={sidebar_bottom}, list_bottom={list_bottom}"
        );
    }
}

#[test]
fn settings_provider_registry_and_override_local_setup_emit_commands() {
    let mut rt = v2_runtime(|s| settings::open(s, SettingsSection::Providers));
    assert!(shows(&rt, "providers-tab-installed"));
    assert!(shows(&rt, "providers-tab-registry"));
    rt.click("providers-tab-registry");
    rt.frame(1.0);
    assert!(shows(&rt, "registry-sync"));
    assert!(shows(&rt, "registry-auto-update"));
    rt.click("registry-sync");
    rt.frame(1.0);
    assert!(
        rt.state
            .client
            .sent()
            .contains(&Command::Providers(ProviderCommand::SyncRegistry))
    );
    rt.click("registry-auto-update");
    rt.frame(1.0);
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Settings(SettingsCommand::SetRules(r)) if !r.auto_update_providers
    )));

    rt.click("settings-nav-rules");
    rt.frame(1.0);
    assert!(shows(&rt, "rules-override-local-toggle"));
    rt.click("rules-override-local-toggle");
    rt.frame(1.0);
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Settings(SettingsCommand::SetRules(r)) if !r.override_local_setup
    )));
}

#[test]
fn per_bot_scoping_and_v2_ux_safeguards_work() {
    let mut rt = v2_runtime(|s| {
        s.panel.bots.right_sidebar_open = true;
    });
    // Sol owns its own browser session and child deployed agents.
    assert!(shows(&rt, "bots-v2-floating-agents"));
    assert!(shows(&rt, "bots-v2-browser-viewport"));

    // Switching to Vera must NOT leak Sol's browser or Sol's deployed agents.
    rt.click("bots-v2-pin-bot-vera");
    rt.frame(1.0);
    assert!(!shows(&rt, "bots-v2-floating-agents"));
    assert!(shows(&rt, "bots-v2-browser-idle"));
    assert!(!shows(&rt, "bots-v2-browser-viewport"));

    // Delete bot in Identity modal requires two-step confirmation.
    rt.click("bots-v2-opt-identity");
    rt.frame(1.0);
    rt.click("bot-modal-id-delete");
    rt.frame(1.0);
    assert!(shows(&rt, "bot-modal-id-delete-confirm"));
    assert!(
        !rt.state
            .client
            .sent()
            .iter()
            .any(|cmd| matches!(cmd, Command::Agents(AgentCommand::RemoveBot { .. })))
    );
    rt.click("bot-modal-id-delete-confirm");
    rt.frame(1.0);
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::RemoveBot { id }) if id == "bot-vera"
    )));
}

#[test]
fn bot_sidebar_and_options_use_geist_sans_only() {
    let desktop_sources = [
        ("mod.rs", include_str!("../bots/mod.rs")),
        ("texts.rs", include_str!("../bots/texts.rs")),
        ("workspace.rs", include_str!("../bots/workspace.rs")),
        ("panel.rs", include_str!("../bots/panel.rs")),
        ("pane.rs", include_str!("../bots/pane.rs")),
        ("modals.rs", include_str!("../bots/modals.rs")),
    ];
    for (name, src) in desktop_sources {
        assert!(
            !src.contains("mono(") && !src.contains(".mono()"),
            "{name} must use Geist sans only without monospace font calls"
        );
    }

    assert!(
        desktop_sources[2].1.contains("fn right_bot_sidebar("),
        "right_bot_sidebar must remain covered by Geist-only check"
    );

    let ios_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../ios/MangoHarness/Agents/BotsViews.swift");
    let ios_src = std::fs::read_to_string(&ios_path).expect("read iOS BotsViews.swift");
    for forbidden in [
        ".mono(",
        "Font.mono(",
        "isCode: true",
        "isMono: true",
        "mono: true",
    ] {
        assert!(
            !ios_src.contains(forbidden),
            "BotsViews.swift must use Geist sans helpers without {forbidden}"
        );
    }
}
