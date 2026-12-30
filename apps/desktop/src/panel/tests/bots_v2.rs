use mh_i18n::Lang;
use mh_protocol::Command;
use mh_protocol::agents::{Command as AgentCommand, Group, Status, TaskTarget};
use mh_protocol::connectors::{Command as ConnectorCommand, WatcherRouting};
use mh_protocol::providers::Command as ProviderCommand;
use mh_protocol::settings::Command as SettingsCommand;
use rune::{Env, Runtime, TextEdit};

use crate::app::{self, AppState, SettingsSection};
use crate::panel::bots::{BotModalSection, JoinedSelection, texts as bots_texts};
use crate::settings;

const WINDOW: (f32, f32) = (1440.0, 900.0);

fn v2_runtime(prepare: impl FnOnce(&mut AppState)) -> Runtime<AppState> {
    v2_runtime_in(Lang::En, prepare)
}

fn v2_runtime_in(lang: Lang, prepare: impl FnOnce(&mut AppState)) -> Runtime<AppState> {
    let mut state = AppState::demo_in(lang);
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
        let expected_mem_wiki = match lang {
            Lang::En => "Memories & wiki",
            Lang::Es => "Memorias y wiki",
        };
        let opt_learning = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("bots-v2-opt-learning"))
            .expect("bots-v2-opt-learning");
        assert_eq!(opt_learning.label.as_deref(), Some(expected_mem_wiki));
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

        // Switch to Memories & wiki (no per-bot self-learning toggle; Memories + Wiki tabs intact)
        rt.click("bot-modal-nav-learning");
        rt.frame(1.0);
        assert!(shows(&rt, "bot-modal-learning-page"));
        assert!(!shows(&rt, "bot-modal-self-learning"));
        let nav_learning = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("bot-modal-nav-learning"))
            .expect("bot-modal-nav-learning");
        assert_eq!(nav_learning.label.as_deref(), Some(expected_mem_wiki));
        assert!(shows(&rt, "bot-modal-tab-memories"));
        assert!(shows(&rt, "bot-modal-tab-wiki"));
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
        assert!(!shows(&rt, "bot-modal-id-pin"));
        assert!(shows(&rt, "bot-modal-id-save"));
        assert!(shows(&rt, "bot-modal-id-delete"));
        for el in rt.elements() {
            for s in [el.text, el.label, el.help].into_iter().flatten() {
                assert!(
                    !s.contains("Pin to top 3") && !s.contains("Fijar en el top 3"),
                    "unexpected pin-to-top-3 copy in {lang:?}: {s}"
                );
            }
        }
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

    // Add bot memory & wiki entry (per-bot self-learning toggle is global-only)
    rt.click("bot-modal-nav-learning");
    rt.frame(1.0);
    assert!(!shows(&rt, "bot-modal-self-learning"));
    rt.update(|s, _| {
        s.panel.bots.memory_input = TextEdit::new("Check trial conversions first.");
    });
    rt.frame(1.0);
    rt.click("bot-modal-mem-add");
    rt.frame(1.0);
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::UpsertBotMemory { bot, text, .. })
            if bot == "bot-sol" && text == "Check trial conversions first."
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
fn left_sidebar_list_fills_height_above_footer_in_en_and_es() {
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
        assert!(shows(&rt, "bots-v2-sidebar-footer"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-profile-footer"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-footer-settings"), "{lang:?}");
        assert!(!shows(&rt, "command-palette-trigger"), "{lang:?}");
        assert!(shows(&rt, "topbar-journeys"), "{lang:?}");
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
        let footer = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("bots-v2-sidebar-footer"))
            .expect("bots-v2-sidebar-footer present");
        let sidebar_bottom = sidebar.rect[1] + sidebar.rect[3];
        let list_bottom = list.rect[1] + list.rect[3];
        let footer_bottom = footer.rect[1] + footer.rect[3];
        assert!(
            (footer.rect[1] - list_bottom).abs() <= 1.0,
            "expected list to reach footer top without a gap in {lang:?}: footer_top={}, list_bottom={list_bottom}",
            footer.rect[1]
        );
        assert!(
            (sidebar_bottom - footer_bottom).abs() <= 2.0,
            "expected footer to reach sidebar bottom in {lang:?}: sidebar_bottom={sidebar_bottom}, footer_bottom={footer_bottom}"
        );
    }
}

#[test]
fn settings_provider_registry_and_general_compaction_emit_commands() {
    let mut rt = v2_runtime(|s| settings::open(s, SettingsSection::Providers));
    assert!(shows(&rt, "providers-tab-installed"));
    assert!(shows(&rt, "providers-tab-registry"));
    assert!(!shows(&rt, "settings-nav-rules"));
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

    rt.click("settings-nav-general");
    rt.frame(1.0);
    assert!(shows(&rt, "compact-toggle"));
    assert!(shows(&rt, "compact-85"));
    rt.click("compact-85");
    rt.frame(1.0);
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Settings(SettingsCommand::SetRules(r)) if r.compact_threshold_pct == 85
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

#[test]
fn bot_chats_and_bot_groups_never_show_subagents_or_steps_left_composer_pills() {
    use crate::panel::{ProgressPopover, SubagentsPopover};
    use mh_protocol::agents::{Agent, AgentAvatar, PlanStep, PlanStepStatus, Status};
    use mh_protocol::chat::{ActivityKind, ChiefActivity};

    for lang in Lang::ALL {
        let mut rt = v2_runtime(|s| {
            s.panel.subagents_popover = Some(SubagentsPopover::Drawer("bot-sol".into()));
            s.panel.progress_popover = Some(ProgressPopover::Drawer("bot-sol".into()));
            s.edit_offline(|w| {
                w.settings.general.language = lang.code().into();
                if let Some(sol) = w.agents.agents.iter_mut().find(|a| a.id == "bot-sol") {
                    sol.status = Status::Running;
                    sol.activity = Some(ChiefActivity {
                        kind: ActivityKind::Thinking,
                        target: Some("Coordinating launch tasks".into()),
                    });
                    sol.plan = vec![
                        PlanStep {
                            title: "Audit metrics".into(),
                            status: PlanStepStatus::Completed,
                        },
                        PlanStep {
                            title: "Draft update".into(),
                            status: PlanStepStatus::InProgress,
                        },
                        PlanStep {
                            title: "Verify QA".into(),
                            status: PlanStepStatus::Pending,
                        },
                        PlanStep {
                            title: "Open PR".into(),
                            status: PlanStepStatus::Pending,
                        },
                    ];
                }
                for i in 0..13 {
                    w.agents.agents.push(Agent {
                        id: format!("sub-sol-{i}"),
                        name: format!("Subagent {i}"),
                        folder: "mango-harness".into(),
                        provider: "google".into(),
                        model: None,
                        effort: None,
                        task: format!("Task {i}/13: verify work"),
                        status: Status::Running,
                        started_at: 1000 + i as i64,
                        finished_at: None,
                        progress: None,
                        output: String::new(),
                        answer: String::new(),
                        approved: false,
                        parent: Some("bot-sol".into()),
                        avatar: AgentAvatar {
                            shape: "duna".into(),
                            color: "#7dd3fc".into(),

                            expression: None,
                        },
                        inspector: None,
                        profile_id: None,
                        group: None,
                        activity: Some(ChiefActivity {
                            kind: ActivityKind::Searching,
                            target: Some("drawer.rs".into()),
                        }),
                        plan: Vec::new(),
                        archived: false,
                        recovered: false,
                        messages: Vec::new(),
                        total_messages: 0,
                        has_more_messages: false,
                        bot: None,

                        activity_rev: 0,
                        thinking_count: 0,
                        tool_count: 0,
                    });
                }
            });
        });

        // Working bot chat keeps the working indicator and top-right deployed-agents pill,
        // while omitting both composer pills and their popovers.
        assert!(shows(&rt, "drawer-status-row"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-floating-agents"), "{lang:?}");
        assert!(!shows(&rt, "agent-composer-subagents"), "{lang:?}");
        assert!(!shows(&rt, "agent-subagents-popover"), "{lang:?}");
        assert!(!shows(&rt, "agent-composer-progress"), "{lang:?}");
        assert!(!shows(&rt, "agent-progress-popover"), "{lang:?}");
        let visible_text: String = rt
            .elements()
            .iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            !visible_text.contains("subagents") && !visible_text.contains("subagentes"),
            "subagents text leaked in {lang:?}: {visible_text}"
        );
        assert!(
            !visible_text.contains("steps left")
                && !visible_text.contains("Falta 1 paso")
                && !visible_text.contains("Faltan "),
            "steps-left text leaked in {lang:?}: {visible_text}"
        );

        // When the bot is idle, no empty status row or pills appear even with plan/subagents in state.
        rt.update(|s, _| {
            s.edit_offline(|w| {
                if let Some(sol) = w.agents.agents.iter_mut().find(|a| a.id == "bot-sol") {
                    sol.status = Status::Done;
                }
            });
        });
        rt.frame(1.0);
        assert!(!shows(&rt, "drawer-status-row"), "{lang:?}");
        assert!(!shows(&rt, "agent-composer-subagents"), "{lang:?}");
        assert!(!shows(&rt, "agent-composer-progress"), "{lang:?}");

        // Switch to bot group chat with Sol working -> working row stays, pills stay hidden.
        rt.update(|s, _| {
            s.panel.subagents_popover = Some(SubagentsPopover::Group(
                "bot-group-growth".into(),
                "bot-sol".into(),
            ));
            s.panel.progress_popover = Some(ProgressPopover::Group(
                "bot-group-growth".into(),
                "bot-sol".into(),
            ));
            s.edit_offline(|w| {
                if let Some(sol) = w.agents.agents.iter_mut().find(|a| a.id == "bot-sol") {
                    sol.status = Status::Running;
                }
            });
            s.panel.bots.open_group("bot-group-growth".into());
        });
        rt.frame(1.0);
        assert!(shows(&rt, "group-status-row-bot-sol"), "{lang:?}");
        assert!(!shows(&rt, "group-composer-subagents-bot-sol"), "{lang:?}");
        assert!(!shows(&rt, "group-subagents-popover-bot-sol"), "{lang:?}");
        assert!(!shows(&rt, "group-composer-progress-bot-sol"), "{lang:?}");
        assert!(!shows(&rt, "group-progress-popover-bot-sol"), "{lang:?}");
        let group_visible_text: String = rt
            .elements()
            .iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            !group_visible_text.contains("subagents") && !group_visible_text.contains("subagentes"),
            "subagents text leaked in group {lang:?}: {group_visible_text}"
        );
        assert!(
            !group_visible_text.contains("steps left")
                && !group_visible_text.contains("Falta 1 paso")
                && !group_visible_text.contains("Faltan "),
            "steps-left text leaked in group {lang:?}: {group_visible_text}"
        );
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // Idle bot group member hides the status row too.
        rt.update(|s, _| {
            s.edit_offline(|w| {
                if let Some(sol) = w.agents.agents.iter_mut().find(|a| a.id == "bot-sol") {
                    sol.status = Status::Done;
                }
            });
        });
        rt.frame(1.0);
        assert!(!shows(&rt, "group-status-row-bot-sol"), "{lang:?}");
        assert!(!shows(&rt, "group-composer-subagents-bot-sol"), "{lang:?}");
        assert!(!shows(&rt, "group-composer-progress-bot-sol"), "{lang:?}");
    }
}

fn right_click(rt: &mut Runtime<AppState>, key: &str) {
    let rect = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing element {key}"))
        .rect;
    let cx = rect[0] + rect[2] * 0.5;
    let cy = rect[1] + rect[3] * 0.5;
    rt.secondary_down(cx, cy);
    rt.secondary_up(cx, cy);
    rt.frame(1.0);
}

fn find_ctx_key(rt: &Runtime<AppState>, prefix: &str, id: &str) -> Option<String> {
    let suffix = format!("-{id}");
    rt.elements().into_iter().find_map(|e| {
        if e.exiting {
            return None;
        }
        let key = e.key?;
        if key.starts_with(prefix) && key.ends_with(&suffix) {
            Some(key)
        } else {
            None
        }
    })
}

fn click_ctx_item(rt: &mut Runtime<AppState>, id: &str) {
    if rune::popup_menu_supported() {
        rt.resolve_popup(Some(id)).unwrap();
        rt.frame(1.0);
    } else {
        let key = find_ctx_key(rt, "ctx-item-", id)
            .unwrap_or_else(|| panic!("missing context menu item {id}"));
        rt.click(&key);
        rt.frame(1.0);
    }
}

fn click_ctx_subitem(rt: &mut Runtime<AppState>, parent_id: &str, child_id: &str) {
    if rune::popup_menu_supported() {
        rt.resolve_popup(Some(child_id)).unwrap();
        rt.frame(1.0);
    } else {
        let parent_key = find_ctx_key(rt, "ctx-item-", parent_id)
            .unwrap_or_else(|| panic!("missing submenu item {parent_id}"));
        rt.click(&parent_key);
        rt.frame(1.0);
        assert!(shows(rt, "context-submenu"));
        let child_key = find_ctx_key(rt, "ctx-subitem-", child_id)
            .unwrap_or_else(|| panic!("missing submenu child {child_id}"));
        rt.click(&child_key);
        rt.frame(1.0);
    }
}

#[test]
fn sidebar_bot_row_context_menu_supports_pin_move_pause_edit_and_confirmed_delete() {
    let mut rt = v2_runtime(|_| ());
    assert!(shows(&rt, "bots-v2-row-bot-kira"));

    // Pin unpinned loose bot (no Remove from group item for loose bots)
    right_click(&mut rt, "bots-v2-row-bot-kira");
    if !rune::popup_menu_supported() {
        assert!(shows(&rt, "context-menu"));
        assert!(find_ctx_key(&rt, "ctx-item-", "leave-group").is_none());
        assert!(
            !rt.elements().iter().any(|e| {
                !e.exiting
                    && e.key
                        .as_deref()
                        .is_some_and(|k| k.contains("-leave-group:"))
            }),
            "loose bot should not show Remove from group"
        );
    }
    click_ctx_item(&mut rt, "pin");
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SetBotPinned { id, pinned: true }) if id == "bot-kira"
    )));

    // Add to group via submenu
    right_click(&mut rt, "bots-v2-row-bot-kira");
    click_ctx_subitem(&mut rt, "move-group", "move-group:bot-group-growth");
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::AssignBotToGroup { bot, group, position: None })
            if bot == "bot-kira" && group == "bot-group-growth"
    )));

    // Kira starts paused in demo fixtures -> Resume, then Pause
    right_click(&mut rt, "bots-v2-row-bot-kira");
    click_ctx_item(&mut rt, "pause");
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SetBotPaused { id, paused: false }) if id == "bot-kira"
    )));
    rt.update(|s, _| {
        s.edit_offline(|w| {
            if let Some(b) = w.agents.agents.iter_mut().find(|a| a.id == "bot-kira")
                && let Some(cfg) = &mut b.bot
            {
                cfg.paused = false;
            }
        });
    });
    rt.frame(1.0);
    right_click(&mut rt, "bots-v2-row-bot-kira");
    click_ctx_item(&mut rt, "pause");
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SetBotPaused { id, paused: true }) if id == "bot-kira"
    )));

    // Edit opens BotModalSection::Identity for that bot
    right_click(&mut rt, "bots-v2-row-bot-kira");
    click_ctx_item(&mut rt, "edit");
    assert_eq!(
        rt.state.panel.bots.bot_modal,
        Some(BotModalSection::Identity)
    );
    assert!(shows(&rt, "bot-modal-identity-page"));
    assert_eq!(
        rt.state.panel.bots.bot_editor.editing_id.as_deref(),
        Some("bot-kira")
    );
    rt.click("bot-modal-close");
    rt.frame(1.0);

    // Delete requires confirmation modal before sending RemoveBot
    right_click(&mut rt, "bots-v2-row-bot-kira");
    click_ctx_item(&mut rt, "delete");
    assert!(shows(&rt, "bot-delete-confirm-modal"));
    assert!(
        !rt.state
            .client
            .sent()
            .iter()
            .any(|cmd| matches!(cmd, Command::Agents(AgentCommand::RemoveBot { .. })))
    );
    rt.click("bot-delete-cancel");
    rt.frame(1.0);
    assert!(!shows(&rt, "bot-delete-confirm-modal"));
    assert!(
        !rt.state
            .client
            .sent()
            .iter()
            .any(|cmd| matches!(cmd, Command::Agents(AgentCommand::RemoveBot { .. })))
    );

    right_click(&mut rt, "bots-v2-row-bot-kira");
    click_ctx_item(&mut rt, "delete");
    assert!(shows(&rt, "bot-delete-confirm-modal"));
    rt.click("bot-delete-confirm");
    rt.frame(1.0);
    assert!(!shows(&rt, "bot-delete-confirm-modal"));
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::RemoveBot { id }) if id == "bot-kira"
    )));
}

#[test]
fn pinned_bot_tile_context_menu_supports_unpin_move_and_remove_from_group() {
    let mut rt = v2_runtime(|_| ());
    assert!(shows(&rt, "bots-v2-pin-bot-vera"));
    assert!(shows(&rt, "bots-v2-pin-bot-sol"));

    // Unpin pinned tile
    right_click(&mut rt, "bots-v2-pin-bot-vera");
    click_ctx_item(&mut rt, "pin");
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::SetBotPinned { id, pinned: false }) if id == "bot-vera"
    )));

    // Vera is in Growth with an assigned group task -> Move to group -> Product confirms via dialog
    right_click(&mut rt, "bots-v2-pin-bot-vera");
    click_ctx_subitem(&mut rt, "move-group", "move-group:bot-group-product");
    assert!(shows(&rt, "bot-leave-confirm-modal"));
    rt.click("bot-leave-confirm");
    rt.frame(1.0);
    assert!(!shows(&rt, "bot-leave-confirm-modal"));
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::RemoveBotFromGroup { bot, group })
            if bot == "bot-vera" && group == "bot-group-growth"
    )));
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::AssignBotToGroup { bot, group, position: None })
            if bot == "bot-vera" && group == "bot-group-product"
    )));

    // Direct Remove from group for single-group bot Vera confirms and removes
    let before = rt.state.client.sent().len();
    right_click(&mut rt, "bots-v2-pin-bot-vera");
    click_ctx_item(&mut rt, "leave-group:bot-group-growth");
    assert!(shows(&rt, "bot-leave-confirm-modal"));
    rt.click("bot-leave-confirm");
    rt.frame(1.0);
    assert!(!shows(&rt, "bot-leave-confirm-modal"));
    assert!(rt.state.client.sent()[before..].iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::RemoveBotFromGroup { bot, group })
            if bot == "bot-vera" && group == "bot-group-growth"
    )));

    // Multi-group bot Sol (Supervisor in Growth, plain member in Product)
    // Removing from Growth opens leave confirmation dialog first
    let before_sol = rt.state.client.sent().len();
    right_click(&mut rt, "bots-v2-pin-bot-sol");
    click_ctx_subitem(&mut rt, "leave-group", "leave-group:bot-group-growth");
    assert!(shows(&rt, "bot-leave-confirm-modal"));
    assert!(
        !rt.state.client.sent()[before_sol..]
            .iter()
            .any(|cmd| matches!(
                cmd,
                Command::Agents(AgentCommand::RemoveBotFromGroup { bot, group })
                    if bot == "bot-sol" && group == "bot-group-growth"
            ))
    );
    rt.click("bot-leave-confirm");
    rt.frame(1.0);
    assert!(!shows(&rt, "bot-leave-confirm-modal"));
    assert!(
        rt.state.client.sent()[before_sol..]
            .iter()
            .any(|cmd| matches!(
                cmd,
                Command::Agents(AgentCommand::RemoveBotFromGroup { bot, group })
                    if bot == "bot-sol" && group == "bot-group-growth"
            ))
    );

    // Removing Sol from Product (no active role) executes immediately without modal
    right_click(&mut rt, "bots-v2-pin-bot-sol");
    click_ctx_subitem(&mut rt, "leave-group", "leave-group:bot-group-product");
    assert!(!shows(&rt, "bot-leave-confirm-modal"));
    assert!(rt.state.client.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Agents(AgentCommand::RemoveBotFromGroup { bot, group })
            if bot == "bot-sol" && group == "bot-group-product"
    )));
}

#[test]
fn bot_sidebar_context_menu_and_delete_modal_render_cleanly_in_en_and_es() {
    for lang in Lang::ALL {
        let mut rt = v2_runtime(|s| {
            s.edit_offline(|w| w.settings.general.language = lang.code().into());
        });

        right_click(&mut rt, "bots-v2-row-bot-kira");
        if !rune::popup_menu_supported() {
            assert!(shows(&rt, "context-menu"), "{lang:?}");
            let sub_key = find_ctx_key(&rt, "ctx-item-", "move-group").unwrap();
            rt.click(&sub_key);
            rt.frame(1.0);
            assert!(shows(&rt, "context-submenu"), "{lang:?}");
            assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

            for key in ["context-menu", "context-submenu"] {
                let rect = rt
                    .elements()
                    .into_iter()
                    .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                    .unwrap()
                    .rect;
                assert!(
                    rect[0] >= 0.0 && rect[1] >= 0.0,
                    "{key} clipped top/left: {rect:?}"
                );
                assert!(
                    rect[0] + rect[2] <= WINDOW.0 && rect[1] + rect[3] <= WINDOW.1,
                    "{key} clipped bottom/right: {rect:?}"
                );
            }

            for el in rt.elements() {
                for s in [el.text, el.label, el.help].into_iter().flatten() {
                    assert_ne!(s.trim(), "Live", "unexpected Live badge in {lang:?}");
                    assert!(
                        !s.to_lowercase().contains("acp"),
                        "protocol name leaked in {lang:?}: {s}"
                    );
                }
            }
        }

        click_ctx_item(&mut rt, "delete");
        assert!(shows(&rt, "bot-delete-confirm-modal"), "{lang:?}");
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");
        let rect = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("bot-delete-confirm-modal") && !e.exiting)
            .unwrap()
            .rect;
        assert!(
            rect[0] >= 0.0
                && rect[1] >= 0.0
                && rect[0] + rect[2] <= WINDOW.0
                && rect[1] + rect[3] <= WINDOW.1
        );
        for el in rt.elements() {
            for s in [el.text, el.label, el.help].into_iter().flatten() {
                assert_ne!(s.trim(), "Live", "unexpected Live badge in {lang:?}");
                assert!(
                    !s.to_lowercase().contains("acp"),
                    "protocol name leaked in {lang:?}: {s}"
                );
            }
        }
        rt.click("bot-delete-cancel");
        rt.frame(1.0);
        assert!(!shows(&rt, "bot-delete-confirm-modal"), "{lang:?}");
    }
}

#[test]
fn sidebar_nests_group_bots_without_flat_duplicates_or_bot_count() {
    for lang in Lang::ALL {
        let mut rt = v2_runtime_in(lang, |s| {
            s.edit_offline(|w| {
                // Make Sol (member of two groups) actively running to verify unique ring keys.
                if let Some(sol) = w.agents.agents.iter_mut().find(|a| a.id == "bot-sol") {
                    sol.status = Status::Running;
                }
                // Add an empty group to verify 0-member groups render cleanly without toggle or count.
                w.agents.groups.push(Group {
                    id: "bot-group-empty".into(),
                    name: "Empty Ops".into(),
                    members: Vec::new(),
                    chief: None,
                    rules: String::new(),
                    project: None,
                    is_bot_group: true,
                    notifications: true,
                    pinned: false,
                    created_at: 0,
                    updated_at: 0,
                    messages: Vec::new(),
                    total_messages: 0,
                    has_more_messages: false,
                });
            });
        });

        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // Grouped bots must NEVER appear as standalone top-level flat rows.
        assert!(!shows(&rt, "bots-v2-row-bot-sol"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-row-bot-vera"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-row-bot-mateo"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-row-bot-luma"), "{lang:?}");

        // Loose bot (not in any group) appears as a standalone flat row.
        assert!(shows(&rt, "bots-v2-row-bot-kira"), "{lang:?}");

        // Groups render with nested member rows expanded by default.
        assert!(shows(&rt, "bots-v2-group-bot-group-growth"), "{lang:?}");
        assert!(
            shows(&rt, "bots-v2-group-toggle-bot-group-growth"),
            "{lang:?}"
        );
        assert!(
            shows(&rt, "bots-v2-group-members-bot-group-growth"),
            "{lang:?}"
        );
        assert!(
            shows(&rt, "bots-v2-group-bot-bot-group-growth-bot-sol"),
            "{lang:?}"
        );
        assert!(
            shows(&rt, "bots-v2-group-bot-bot-group-growth-bot-vera"),
            "{lang:?}"
        );
        assert!(
            shows(&rt, "bots-v2-group-bot-bot-group-growth-bot-mateo"),
            "{lang:?}"
        );

        assert!(shows(&rt, "bots-v2-group-bot-group-product"), "{lang:?}");
        assert!(
            shows(&rt, "bots-v2-group-toggle-bot-group-product"),
            "{lang:?}"
        );
        assert!(
            shows(&rt, "bots-v2-group-bot-bot-group-product-bot-luma"),
            "{lang:?}"
        );
        assert!(
            shows(&rt, "bots-v2-group-bot-bot-group-product-bot-sol"),
            "{lang:?}"
        );

        // Both scoped status-dot keys render for Sol across Growth and Product without collision.
        assert!(
            shows(&rt, "bot-status-dot-bot-group-growth-bot-sol"),
            "{lang:?}"
        );
        assert!(
            shows(&rt, "bot-status-dot-bot-group-product-bot-sol"),
            "{lang:?}"
        );

        // Empty group has no toggle button and no nested container.
        assert!(shows(&rt, "bots-v2-group-bot-group-empty"), "{lang:?}");
        assert!(
            !shows(&rt, "bots-v2-group-toggle-bot-group-empty"),
            "{lang:?}"
        );
        assert!(
            !shows(&rt, "bots-v2-group-members-bot-group-empty"),
            "{lang:?}"
        );

        // Group rows must NOT display bot counts ("0 bots", "1 bot", "2 bots", "3 bots", ...).
        let forbidden_counts: Vec<String> = (0..=5)
            .map(|n| bots_texts::bots_count(lang, n).to_lowercase())
            .collect();
        for el in rt.elements() {
            for s in [el.text, el.label, el.help].into_iter().flatten() {
                let lower = s.trim().to_lowercase();
                assert!(
                    !forbidden_counts.contains(&lower),
                    "unexpected bot count in {lang:?}: {s}"
                );
            }
        }

        // Collapse Growth group -> hides nested bots, shows members subtitle, flips toggle state.
        let before_joined = rt.state.panel.bots.joined.clone();
        rt.click("bots-v2-group-toggle-bot-group-growth");
        rt.frame(1.0);
        assert_eq!(rt.state.panel.bots.joined, before_joined);
        assert!(
            rt.state
                .panel
                .bots
                .collapsed_bot_groups
                .contains("bot-group-growth")
        );
        assert!(!shows(&rt, "bots-v2-group-members-bot-group-growth"));
        assert!(!shows(&rt, "bots-v2-group-bot-bot-group-growth-bot-sol"));
        assert!(!shows(&rt, "bots-v2-group-bot-bot-group-growth-bot-vera"));
        // Collapsed group shows member names subtitle & includes them in its a11y label.
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("Sol · Vera · Mateo")),
            "collapsed group should show member names subtitle in {lang:?}"
        );
        let growth_el = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("bots-v2-group-bot-group-growth"))
            .unwrap();
        assert!(
            growth_el
                .label
                .as_deref()
                .is_some_and(|l| l.contains("Sol · Vera · Mateo")),
            "collapsed group a11y label should include member names in {lang:?}"
        );
        let toggle_el = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("bots-v2-group-toggle-bot-group-growth"))
            .unwrap();
        assert_eq!(toggle_el.expanded, Some(false));
        assert_eq!(
            toggle_el.label.as_deref(),
            Some(bots_texts::SHOW_GROUP_BOTS.get(lang))
        );
        // Product group stays expanded.
        assert!(shows(&rt, "bots-v2-group-bot-bot-group-product-bot-luma"));

        // Expand Growth group -> restores nested bots and toggle expanded state.
        rt.click("bots-v2-group-toggle-bot-group-growth");
        rt.frame(1.0);
        assert!(
            !rt.state
                .panel
                .bots
                .collapsed_bot_groups
                .contains("bot-group-growth")
        );
        assert!(shows(&rt, "bots-v2-group-bot-bot-group-growth-bot-sol"));
        assert!(shows(&rt, "bots-v2-group-bot-bot-group-growth-bot-vera"));
        let toggle_el = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("bots-v2-group-toggle-bot-group-growth"))
            .unwrap();
        assert_eq!(toggle_el.expanded, Some(true));
        assert_eq!(
            toggle_el.label.as_deref(),
            Some(bots_texts::HIDE_GROUP_BOTS.get(lang))
        );

        // Clicking Sol inside Growth highlights ONLY Growth's Sol row (not pinned tile or Product's Sol).
        rt.click("bots-v2-group-bot-bot-group-growth-bot-sol");
        rt.frame(1.0);
        assert_eq!(
            rt.state.panel.bots.joined_source_group.as_deref(),
            Some("bot-group-growth")
        );
        let selected_fill = rt.state.tokens().selected;
        let fill_of = |rt: &Runtime<AppState>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .and_then(|e| e.effective_fill)
        };
        assert_ne!(fill_of(&rt, "bots-v2-pin-bot-sol"), Some(selected_fill));
        assert_eq!(
            fill_of(&rt, "bots-v2-group-bot-bot-group-growth-bot-sol"),
            Some(selected_fill)
        );
        assert_ne!(
            fill_of(&rt, "bots-v2-group-bot-bot-group-product-bot-sol"),
            Some(selected_fill)
        );

        // Clicking a nested bot selects that bot and tracks its source group.
        rt.click("bots-v2-group-bot-bot-group-product-bot-luma");
        rt.frame(1.0);
        assert_eq!(
            rt.state.panel.bots.joined,
            Some(JoinedSelection::Bot("bot-luma".into()))
        );
        assert_eq!(
            rt.state.panel.bots.joined_source_group.as_deref(),
            Some("bot-group-product")
        );
        assert_eq!(
            fill_of(&rt, "bots-v2-group-bot-bot-group-product-bot-luma"),
            Some(selected_fill)
        );

        // Clicking a group row opens that group.
        rt.click("bots-v2-group-bot-group-growth");
        rt.frame(1.0);
        assert_eq!(
            rt.state.panel.bots.joined,
            Some(JoinedSelection::BotGroup("bot-group-growth".into()))
        );
        assert!(rt.state.panel.bots.joined_source_group.is_none());
    }
}

#[test]
fn sidebar_search_filters_nested_groups_and_loose_bots_without_duplicates() {
    for lang in Lang::ALL {
        let mut rt = v2_runtime_in(lang, |s| {
            s.edit_offline(|w| {
                // Pin loose bot Kira to verify pinned loose bots still match search when pinned grid hides.
                if let Some(kira) = w.agents.agents.iter_mut().find(|a| a.id == "bot-kira")
                    && let Some(cfg) = &mut kira.bot
                {
                    cfg.pinned = true;
                }
            });
            // Collapse Growth beforehand to verify search reveals matching member bots without mutating state.
            s.panel
                .bots
                .collapsed_bot_groups
                .insert("bot-group-growth".into());
        });

        rt.click("bots-v2-search-btn");
        rt.frame(1.0);

        // Search for a grouped bot ("Vera") -> shows its group forced open (toggle hidden), no flat duplicate.
        rt.update(|s, _| s.panel.bots.sidebar_search = TextEdit::new("Vera"));
        rt.frame(1.0);
        assert!(shows(&rt, "bots-v2-group-bot-group-growth"), "{lang:?}");
        assert!(
            !shows(&rt, "bots-v2-group-toggle-bot-group-growth"),
            "forced search expansion must hide toggle to avoid mutating persisted collapse state ({lang:?})"
        );
        assert!(
            shows(&rt, "bots-v2-group-bot-bot-group-growth-bot-vera"),
            "{lang:?}"
        );
        assert!(
            !shows(&rt, "bots-v2-group-bot-bot-group-growth-bot-mateo"),
            "{lang:?}"
        );
        assert!(!shows(&rt, "bots-v2-row-bot-vera"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-group-bot-group-product"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-row-bot-kira"), "{lang:?}");
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // Search matching both group project and member folder ("sonata") when collapsed -> forced open, toggle hidden.
        rt.update(|s, _| s.panel.bots.sidebar_search = TextEdit::new("sonata"));
        rt.frame(1.0);
        assert!(shows(&rt, "bots-v2-group-bot-group-growth"), "{lang:?}");
        assert!(
            !shows(&rt, "bots-v2-group-toggle-bot-group-growth"),
            "{lang:?}"
        );
        assert!(
            shows(&rt, "bots-v2-group-bot-bot-group-growth-bot-sol"),
            "{lang:?}"
        );
        assert!(
            shows(&rt, "bots-v2-group-bot-bot-group-growth-bot-vera"),
            "{lang:?}"
        );
        assert!(
            shows(&rt, "bots-v2-group-bot-bot-group-growth-bot-mateo"),
            "{lang:?}"
        );
        assert!(!shows(&rt, "bots-v2-row-bot-sol"), "{lang:?}");

        // Search by role ("Media buyer") -> matches Vera nested under Growth.
        rt.update(|s, _| s.panel.bots.sidebar_search = TextEdit::new("Media buyer"));
        rt.frame(1.0);
        assert!(shows(&rt, "bots-v2-group-bot-group-growth"), "{lang:?}");
        assert!(
            shows(&rt, "bots-v2-group-bot-bot-group-growth-bot-vera"),
            "{lang:?}"
        );
        assert!(!shows(&rt, "bots-v2-row-bot-vera"), "{lang:?}");

        // Search for a bot in two groups ("Sol") -> nested under both groups, no flat duplicate.
        rt.update(|s, _| s.panel.bots.sidebar_search = TextEdit::new("Sol"));
        rt.frame(1.0);
        assert!(shows(&rt, "bots-v2-group-bot-group-growth"), "{lang:?}");
        assert!(
            shows(&rt, "bots-v2-group-bot-bot-group-growth-bot-sol"),
            "{lang:?}"
        );
        assert!(shows(&rt, "bots-v2-group-bot-group-product"), "{lang:?}");
        assert!(
            shows(&rt, "bots-v2-group-bot-bot-group-product-bot-sol"),
            "{lang:?}"
        );
        assert!(!shows(&rt, "bots-v2-row-bot-sol"), "{lang:?}");
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // Search for a loose bot by folder ("lyddia") -> shows flat loose row even when pinned, hides groups.
        rt.update(|s, _| s.panel.bots.sidebar_search = TextEdit::new("lyddia"));
        rt.frame(1.0);
        assert!(shows(&rt, "bots-v2-row-bot-kira"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-group-bot-group-growth"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-group-bot-group-product"), "{lang:?}");

        // Search for a group by localized name that also matches a member's role ("Product" / "Producto") ->
        // shows Product/Producto with members, no flat duplicates, and hides toggle because member also matches.
        let product_query = if lang == Lang::Es {
            "Producto"
        } else {
            "Product"
        };
        rt.update(|s, _| s.panel.bots.sidebar_search = TextEdit::new(product_query));
        rt.frame(1.0);
        assert!(shows(&rt, "bots-v2-group-bot-group-product"), "{lang:?}");
        assert!(
            !shows(&rt, "bots-v2-group-toggle-bot-group-product"),
            "dual group+member match hides toggle ({lang:?})"
        );
        assert!(
            shows(&rt, "bots-v2-group-bot-bot-group-product-bot-luma"),
            "{lang:?}"
        );
        assert!(!shows(&rt, "bots-v2-row-bot-luma"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-group-bot-group-growth"), "{lang:?}");
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // Search matching expanded group + member ("sonata" with Growth expanded) also hides toggle.
        rt.update(|s, _| {
            s.panel.bots.collapsed_bot_groups.remove("bot-group-growth");
            s.panel.bots.sidebar_search = TextEdit::new("sonata");
        });
        rt.frame(1.0);
        assert!(shows(&rt, "bots-v2-group-bot-group-growth"), "{lang:?}");
        assert!(
            !shows(&rt, "bots-v2-group-toggle-bot-group-growth"),
            "expanded dual group+member match must hide toggle ({lang:?})"
        );

        // Pure group-name match (no member matches "Revenue") shows a working toggle during search.
        rt.update(|s, _| {
            s.edit_offline(|w| {
                w.agents.groups.push(Group {
                    id: "bot-group-revenue".into(),
                    name: "Revenue".into(),
                    members: vec!["bot-vera".into()],
                    chief: None,
                    rules: String::new(),
                    project: None,
                    is_bot_group: true,
                    notifications: true,
                    pinned: false,
                    created_at: 0,
                    updated_at: 0,
                    messages: Vec::new(),
                    total_messages: 0,
                    has_more_messages: false,
                });
            });
            s.panel.bots.sidebar_search = TextEdit::new("Revenue");
        });
        rt.frame(1.0);
        assert!(shows(&rt, "bots-v2-group-bot-group-revenue"), "{lang:?}");
        assert!(
            shows(&rt, "bots-v2-group-toggle-bot-group-revenue"),
            "pure group-name match should keep working toggle ({lang:?})"
        );
        assert!(
            shows(&rt, "bots-v2-group-bot-bot-group-revenue-bot-vera"),
            "{lang:?}"
        );
        rt.click("bots-v2-group-toggle-bot-group-revenue");
        rt.frame(1.0);
        assert!(
            !shows(&rt, "bots-v2-group-bot-bot-group-revenue-bot-vera"),
            "toggle during pure group-name search must collapse ({lang:?})"
        );
        rt.click("bots-v2-group-toggle-bot-group-revenue");
        rt.frame(1.0);
        assert!(
            shows(&rt, "bots-v2-group-bot-bot-group-revenue-bot-vera"),
            "toggle during pure group-name search must re-expand ({lang:?})"
        );

        // Restore Growth collapsed state before closing search.
        rt.update(|s, _| {
            s.panel
                .bots
                .collapsed_bot_groups
                .insert("bot-group-growth".into());
        });

        // No-match query renders cleanly without groups or bots.
        rt.update(|s, _| s.panel.bots.sidebar_search = TextEdit::new("no-such-bot-xyz"));
        rt.frame(1.0);
        assert!(!shows(&rt, "bots-v2-group-bot-group-growth"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-group-bot-group-product"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-row-bot-kira"), "{lang:?}");

        // Closing search restores pinned grid and preserves original collapsed_bot_groups state.
        rt.click("bots-v2-search-btn");
        rt.frame(1.0);
        assert!(shows(&rt, "bots-v2-pinned-grid"), "{lang:?}");
        assert!(
            rt.state
                .panel
                .bots
                .collapsed_bot_groups
                .contains("bot-group-growth"),
            "{lang:?}"
        );
        assert!(
            !shows(&rt, "bots-v2-group-members-bot-group-growth"),
            "{lang:?}"
        );
        assert!(
            shows(&rt, "bots-v2-group-toggle-bot-group-growth"),
            "{lang:?}"
        );
    }
}

#[test]
fn bot_dot_state_covers_active_paused_working_and_subagents() {
    use crate::panel::bots::panel::{BotDotState, bot_dot_state};
    use crate::shell::working;
    use mh_protocol::agents::{Agent, AgentAvatar, BotConfig, State as AgentsState, Status};

    let make_bot = |id: &str, status: Status, paused: bool| Agent {
        id: id.into(),
        name: id.into(),
        folder: "sonata".into(),
        provider: "google".into(),
        model: None,
        effort: None,
        task: String::new(),
        status,
        started_at: 0,
        finished_at: None,
        progress: None,
        output: String::new(),
        answer: String::new(),
        approved: false,
        parent: None,
        avatar: AgentAvatar {
            shape: "flower".into(),
            color: "#b494f0".into(),

            expression: None,
        },
        inspector: None,
        profile_id: None,
        group: None,
        activity: None,
        plan: Vec::new(),
        archived: false,
        recovered: false,
        messages: Vec::new(),
        total_messages: 0,
        has_more_messages: false,
        bot: Some(BotConfig {
            paused,
            ..BotConfig::default()
        }),

        activity_rev: 0,
        thinking_count: 0,
        tool_count: 0,
    };
    let make_child = |id: &str, parent: &str, status: Status, archived: bool| Agent {
        id: id.into(),
        name: id.into(),
        folder: "sonata".into(),
        provider: "google".into(),
        model: None,
        effort: None,
        task: "Subtask".into(),
        status,
        started_at: 0,
        finished_at: None,
        progress: None,
        output: String::new(),
        answer: String::new(),
        approved: false,
        parent: Some(parent.into()),
        avatar: AgentAvatar {
            shape: "tito".into(),
            color: "#86c6e8".into(),

            expression: None,
        },
        inspector: None,
        profile_id: None,
        group: None,
        activity: None,
        plan: Vec::new(),
        archived,
        recovered: false,
        messages: Vec::new(),
        total_messages: 0,
        has_more_messages: false,
        bot: None,

        activity_rev: 0,
        thinking_count: 0,
        tool_count: 0,
    };

    let active_bot = make_bot("bot-active", Status::Done, false);
    let paused_bot = make_bot("bot-paused", Status::Done, true);
    let running_bot = make_bot("bot-running", Status::Running, false);
    let planning_bot = make_bot("bot-planning", Status::Planning, false);
    let parent_with_running_sub = make_bot("bot-sub-run", Status::Done, false);
    let parent_with_planning_sub = make_bot("bot-sub-plan", Status::Done, false);
    let parent_with_nested_sub = make_bot("bot-sub-nested", Status::Done, false);
    let parent_with_done_subs = make_bot("bot-sub-done", Status::Done, false);
    let paused_with_running_sub = make_bot("bot-paused-sub", Status::Done, true);
    let parent_with_recovered_sub = make_bot("bot-sub-recovered", Status::Done, false);

    let mut recovered_child =
        make_child("sub-recovered", "bot-sub-recovered", Status::Running, true);
    recovered_child.recovered = true;

    let state = AgentsState {
        agents: vec![
            active_bot.clone(),
            paused_bot.clone(),
            running_bot.clone(),
            planning_bot.clone(),
            parent_with_running_sub.clone(),
            parent_with_planning_sub.clone(),
            parent_with_nested_sub.clone(),
            parent_with_done_subs.clone(),
            paused_with_running_sub.clone(),
            parent_with_recovered_sub.clone(),
            make_child("sub-1", "bot-sub-run", Status::Running, false),
            make_child("sub-2", "bot-sub-plan", Status::Planning, false),
            make_child("sub-mid", "bot-sub-nested", Status::Gate, false),
            make_child("sub-leaf", "sub-mid", Status::Running, false),
            make_child("sub-done", "bot-sub-done", Status::Done, false),
            make_child("sub-failed", "bot-sub-done", Status::Failed, false),
            make_child("sub-gate", "bot-sub-done", Status::Gate, false),
            make_child("sub-archived", "bot-sub-done", Status::Running, true),
            make_child("sub-paused-child", "bot-paused-sub", Status::Running, false),
            recovered_child,
            // Cyclic orphan agents must never hang traversal
            make_child("cycle-a", "cycle-b", Status::Running, false),
            make_child("cycle-b", "cycle-a", Status::Running, false),
        ],
        ..AgentsState::default()
    };

    let t = crate::theme::tokens(true);
    assert_eq!(bot_dot_state(&state, &active_bot), BotDotState::Active);
    assert_eq!(BotDotState::Active.color(&t), t.green);

    assert_eq!(bot_dot_state(&state, &paused_bot), BotDotState::Inactive);
    assert_eq!(BotDotState::Inactive.color(&t), t.text_3);

    assert_eq!(bot_dot_state(&state, &running_bot), BotDotState::Working);
    assert_eq!(bot_dot_state(&state, &planning_bot), BotDotState::Working);
    assert_eq!(BotDotState::Working.color(&t), t.orange_spinner);

    assert_eq!(
        bot_dot_state(&state, &parent_with_running_sub),
        BotDotState::Working
    );
    assert_eq!(
        bot_dot_state(&state, &parent_with_planning_sub),
        BotDotState::Working
    );
    assert_eq!(
        bot_dot_state(&state, &parent_with_nested_sub),
        BotDotState::Working
    );
    assert!(working::is_bot_working(&state, &parent_with_running_sub));
    assert!(working::is_bot_working(&state, &parent_with_nested_sub));

    assert_eq!(
        bot_dot_state(&state, &parent_with_done_subs),
        BotDotState::Active
    );
    assert!(!working::is_bot_working(&state, &parent_with_done_subs));
    assert_eq!(
        bot_dot_state(&state, &paused_with_running_sub),
        BotDotState::Working
    );
    assert_eq!(
        bot_dot_state(&state, &parent_with_recovered_sub),
        BotDotState::Working
    );
}

#[test]
fn sidebar_bot_avatars_render_status_dots_without_spinner_ring_in_en_and_es() {
    use crate::shell::working;
    use mh_protocol::agents::Status;

    for lang in Lang::ALL {
        let rt = v2_runtime(|s| {
            s.edit_offline(|w| w.settings.general.language = lang.code().into());
        });
        let t = rt.state.tokens();
        let elements = rt.elements();

        assert!(
            !elements.iter().any(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("bot-status-ring-"))
            }),
            "orange spinner halo ring must be removed in {lang:?}"
        );
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        let working_label = crate::panel::bots::texts::BOT_STATUS_WORKING.get(lang);
        let active_label = crate::panel::bots::texts::BOT_STATUS_ACTIVE.get(lang);
        let inactive_label = crate::panel::bots::texts::BOT_STATUS_INACTIVE.get(lang);

        let working_dots: Vec<_> = elements
            .iter()
            .filter(|e| e.role == "status" && e.label.as_deref() == Some(working_label))
            .collect();
        let active_dots: Vec<_> = elements
            .iter()
            .filter(|e| e.role == "status" && e.label.as_deref() == Some(active_label))
            .collect();
        let inactive_dots: Vec<_> = elements
            .iter()
            .filter(|e| e.role == "status" && e.label.as_deref() == Some(inactive_label))
            .collect();

        // Demo bots render in the pinned grid, header, grouped rows and loose row:
        // Sol (working: pinned + header + growth + product = 4) and Mateo (pinned + growth = 2),
        // Vera (active: pinned + growth = 2), Luma (active: product = 1), Kira (inactive = 1).
        assert_eq!(working_dots.len(), 6, "expected 6 working dots in {lang:?}");
        assert_eq!(active_dots.len(), 3, "expected 3 active dots in {lang:?}");
        assert_eq!(
            inactive_dots.len(),
            1,
            "expected 1 inactive dot in {lang:?}"
        );
        assert!(working_dots.iter().all(|e| e.fill == t.orange_spinner));
        assert!(active_dots.iter().all(|e| e.fill == t.green));
        assert!(inactive_dots.iter().all(|e| e.fill == t.text_3));
    }

    // Idle bot with active deployed subagent advances avatar_live in v2 via app::poll,
    // and stops ticking completely once all subagents finish or are archived.
    let mut state = AppState::demo();
    state.frozen_now = None;
    state.visible = true;
    state.ready = true;
    state.edit_offline(|w| {
        w.chat.chief_busy = false;
        w.learning.active_tasks.clear();
        for a in &mut w.agents.agents {
            if a.id == "sol-koda" {
                a.status = Status::Running;
                a.archived = false;
            } else {
                a.status = Status::Done;
            }
        }
    });
    let mut rt = crate::app_with(state).headless_runtime(WINDOW, Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(working::has_visible_working_agent(&rt.state));
    let clock_start = rt.state.avatar_live.clock();
    rt.frame(0.1);
    assert!(rt.state.avatar_live.clock() > clock_start);

    rt.state.edit_offline(|w| {
        if let Some(koda) = w.agents.agents.iter_mut().find(|a| a.id == "sol-koda") {
            koda.archived = true;
        }
    });
    assert!(!working::has_visible_working_agent(&rt.state));
    let clock_after = rt.state.avatar_live.clock();
    rt.frame(1.0);
    assert_eq!(rt.state.avatar_live.clock(), clock_after);
}

#[test]
fn format_message_preview_strips_markdown_and_handles_edge_cases() {
    use crate::panel::bots::workspace::{bot_sidebar_preview, format_message_preview};
    use mh_protocol::agents::{
        Agent, AgentAvatar, AgentMessage, AgentMessageSender, BotConfig, RunStatus,
        ScheduledRunNotice, Status,
    };
    use mh_protocol::chat::{Attachment, AttachmentKind};

    // Headings (preserving tags/issue numbers like #sonata and #162)
    assert_eq!(
        format_message_preview(
            "## Daily Recap ###\n\nChecked #sonata and #162.",
            "Attachment"
        ),
        "Daily Recap Checked #sonata and #162."
    );

    // Bold, italic, strikethrough while preserving intraword underscores & math
    assert_eq!(
        format_message_preview(
            "Spent **$217.87** on *4 signups*, __note__ _here_, ***both***, ~~old~~, act_1852365662292955 and 2 * 3.",
            "Attachment"
        ),
        "Spent $217.87 on 4 signups, note here, both, old, act_1852365662292955 and 2 * 3."
    );

    // Links (nested formatting, balanced parens in URL, non-link brackets preserved)
    assert_eq!(
        format_message_preview(
            "See [**PR #482**](https://github.com/org/repo/pull/482) and [Rust](https://en.wikipedia.org/wiki/Rust_(programming_language)) [NO_REPLY]",
            "Attachment"
        ),
        "See PR #482 and Rust [NO_REPLY]"
    );

    // Images -> alt text or localized attachment hint
    assert_eq!(
        format_message_preview(
            "Chart: ![CPA trend](https://cdn.example.com/cpa.png) and ![](https://cdn.example.com/raw.png)",
            "Attachment"
        ),
        "Chart: CPA trend and Attachment"
    );
    assert_eq!(
        format_message_preview("![](https://cdn.example.com/raw.png)", "Archivo adjunto"),
        "Archivo adjunto"
    );

    // Inline code & fenced code blocks
    assert_eq!(
        format_message_preview(
            "Run `cargo test` or ``a `b` c``:\n```rust\nlet total = a * b;\n```\n~~~sh\nnpm test\n~~~",
            "Attachment"
        ),
        "Run cargo test or a `b` c: let total = a * b; npm test"
    );

    // Blockquotes, list markers, task checkboxes, newlines & repeated whitespace
    assert_eq!(
        format_message_preview(
            "> **Note:**\r\n> - [x] First item\r\n> - [ ] Second item\n\n1. Step one\n2)   Step   two\t!",
            "Attachment"
        ),
        "Note: First item Second item Step one Step two !"
    );

    // Raw file:// URLs -> basename (with fragment, query, percent-encoding, punctuation)
    assert_eq!(
        format_message_preview(
            "Updated file:///Users/dev/app/src/workspace.rs#L10-L24. Opened file://localhost/tmp/Q4%20Report.pdf?v=2!",
            "Attachment"
        ),
        "Updated workspace.rs. Opened Q4 Report.pdf!"
    );

    // Empty / whitespace-only / syntax-only messages -> empty string
    assert_eq!(format_message_preview("", "Attachment"), "");
    assert_eq!(format_message_preview("   \n\t\r\n  ", "Attachment"), "");
    assert_eq!(format_message_preview("```\n\n```\n---", "Attachment"), "");

    // Multi-byte UTF-8 words straddling byte 7 / byte 10 must never panic
    assert_eq!(
        format_message_preview(
            "No faltará `enviará` ni `correrá`, fooba€, y file://localhosté/informe.pdf",
            "Attachment"
        ),
        "No faltará enviará ni correrá, fooba€, y informe.pdf"
    );

    // Bounded output for huge & adversarial inputs (no trailing space at cap, O(1) bounded)
    let huge = "word ".repeat(1_000);
    let preview = format_message_preview(&huge, "Attachment");
    assert!(preview.chars().count() <= 240);
    assert!(!preview.is_empty());
    assert!(!preview.ends_with(' '));

    let many_brackets = "[".repeat(50_000);
    let bracket_preview = format_message_preview(&many_brackets, "Attachment");
    assert_eq!(bracket_preview.chars().count(), 240);

    let many_ticks = "`".repeat(50_000);
    assert_eq!(format_message_preview(&many_ticks, "Attachment"), "");

    // Fallback chain: formatted last message -> attachment -> role -> folder
    let make_bot = |messages: Vec<AgentMessage>, role: &str, folder: &str| Agent {
        id: "bot-test".into(),
        name: "Test".into(),
        folder: folder.into(),
        provider: "google".into(),
        model: None,
        effort: None,
        task: String::new(),
        status: Status::Done,
        started_at: 0,
        finished_at: None,
        progress: None,
        output: String::new(),
        answer: String::new(),
        approved: false,
        parent: None,
        avatar: AgentAvatar {
            shape: "flower".into(),
            color: "#b494f0".into(),

            expression: None,
        },
        inspector: None,
        profile_id: None,
        group: None,
        activity: None,
        plan: Vec::new(),
        archived: false,
        recovered: false,
        messages,
        total_messages: 0,
        has_more_messages: false,
        bot: Some(BotConfig {
            role: role.into(),
            ..BotConfig::default()
        }),

        activity_rev: 0,
        thinking_count: 0,
        tool_count: 0,
    };

    // Skips trailing empty scheduled-run notice and formats prior message
    let bot_with_md = make_bot(
        vec![
            AgentMessage {
                id: "m1".into(),
                sender: AgentMessageSender::Agent,
                text: "## Recap\n**CPA** down 13%".into(),
                at: 1,
                attachments: Vec::new(),
                error: None,
                reply_to: None,
                scheduled_run: None,

                agent_completion: None,
            },
            AgentMessage {
                id: "m2".into(),
                sender: AgentMessageSender::Chief,
                text: String::new(),
                at: 2,
                attachments: Vec::new(),
                error: None,
                reply_to: None,
                scheduled_run: Some(ScheduledRunNotice {
                    task_id: "t1".into(),
                    task_name: "Recap".into(),
                    run_id: "r1".into(),
                    at: 2,
                    status: RunStatus::Running,
                }),

                agent_completion: None,
            },
        ],
        "Growth analyst",
        "sonata",
    );
    assert_eq!(
        bot_sidebar_preview(&bot_with_md, Lang::En),
        "Recap CPA down 13%"
    );

    // Attachment-only message shows attachment filename or localized fallback
    let bot_with_att = make_bot(
        vec![AgentMessage {
            id: "m1".into(),
            sender: AgentMessageSender::Agent,
            text: "   ".into(),
            at: 1,
            attachments: vec![Attachment {
                id: "a1".into(),
                kind: AttachmentKind::Image,
                name: "funnel.png".into(),
                mime: "image/png".into(),
                size: 123,
                path: "/v1/chat/attachments/a1".into(),
            }],
            error: None,
            reply_to: None,
            scheduled_run: None,

            agent_completion: None,
        }],
        "Growth analyst",
        "sonata",
    );
    assert_eq!(bot_sidebar_preview(&bot_with_att, Lang::En), "funnel.png");

    // Empty messages fall back to role, then folder
    let bot_empty_msg = make_bot(
        vec![AgentMessage {
            id: "m1".into(),
            sender: AgentMessageSender::Agent,
            text: "   \n  ".into(),
            at: 1,
            attachments: Vec::new(),
            error: None,
            reply_to: None,
            scheduled_run: None,

            agent_completion: None,
        }],
        "Growth analyst",
        "sonata",
    );
    assert_eq!(
        bot_sidebar_preview(&bot_empty_msg, Lang::En),
        "Growth analyst"
    );

    let bot_no_role = make_bot(Vec::new(), "   ", "sonata");
    assert_eq!(bot_sidebar_preview(&bot_no_role, Lang::En), "sonata");
}

#[test]
fn sidebar_bot_rows_render_clean_preview_and_next_scheduled_task_in_en_and_es() {
    use mh_protocol::agents::{AgentMessage, AgentMessageSender};

    for lang in Lang::ALL {
        let rt = v2_runtime(|s| {
            s.edit_offline(|w| {
                w.settings.general.language = lang.code().into();
                // Unpin Sol and detach it from groups so it renders as a loose sidebar row.
                for group in &mut w.agents.groups {
                    group.members.retain(|member| member != "bot-sol");
                    if group.chief.as_deref() == Some("bot-sol") {
                        group.chief = None;
                    }
                }
                if let Some(sol) = w.agents.agents.iter_mut().find(|a| a.id == "bot-sol") {
                    if let Some(cfg) = &mut sol.bot {
                        cfg.pinned = false;
                    }
                    sol.messages.push(AgentMessage {
                        id: "sol-md-preview".into(),
                        sender: AgentMessageSender::Agent,
                        text: "## Weekly Report\n- Spent **$217.87** on [Meta Ads](https://ads.example.com)\n- File: file:///tmp/cpa_report.csv#L4".into(),
                        at: 100,
                        attachments: Vec::new(),
                        error: None,
                        reply_to: None,
                        scheduled_run: None,

                        agent_completion: None,
                    });
                }
                // Luma stays nested under Product and has a group scheduled task.
                if let Some(luma) = w.agents.agents.iter_mut().find(|a| a.id == "bot-luma") {
                    luma.messages.push(AgentMessage {
                        id: "luma-md-preview".into(),
                        sender: AgentMessageSender::Agent,
                        text: "## Product Update\n- Shipped **v2**".into(),
                        at: 100,
                        attachments: Vec::new(),
                        error: None,
                        reply_to: None,
                        scheduled_run: None,

                        agent_completion: None,
                    });
                }
            });
        });

        assert!(shows(&rt, "bots-v2-row-bot-sol"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-row-preview-bot-sol"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-row-next-task-bot-sol"), "{lang:?}");
        // Luma is nested under Product: its preview and next task use scoped keys.
        assert!(
            shows(&rt, "bots-v2-group-preview-bot-group-product-bot-luma"),
            "{lang:?}"
        );
        assert!(
            shows(&rt, "bots-v2-group-next-task-bot-group-product-bot-luma"),
            "{lang:?}"
        );
        // Kira has no scheduled tasks -> next task line omitted
        assert!(!shows(&rt, "bots-v2-row-next-task-bot-kira"), "{lang:?}");
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        let sol_preview = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("bots-v2-row-preview-bot-sol"))
            .and_then(|e| e.text)
            .expect("Sol preview element text");
        assert_eq!(
            sol_preview, "Weekly Report Spent $217.87 on Meta Ads File: cpa_report.csv",
            "{lang:?}"
        );
        assert!(!sol_preview.contains("**"));
        assert!(!sol_preview.contains("##"));
        assert!(!sol_preview.contains("file://"));
        assert!(!sol_preview.contains('\n'));
    }
}

#[test]
fn bot_presence_dots_and_bounded_working_vs_sleeping_animations() {
    use crate::panel::bots::panel::{BotPresence, bot_presence};

    let mut state = AppState::demo();
    state.frozen_now = None;
    let mut rt = crate::app_with(state).headless_runtime(WINDOW, Env::new(true, 1.0));
    rt.frame(0.0);

    // Demo bots cover all three sidebar dot states without orange spinner halos.
    let agents = &rt.state.client.state().agents;
    let sol = agents.bots().find(|b| b.id == "bot-sol").unwrap();
    let vera = agents.bots().find(|b| b.id == "bot-vera").unwrap();
    let mateo = agents.bots().find(|b| b.id == "bot-mateo").unwrap();
    let luma = agents.bots().find(|b| b.id == "bot-luma").unwrap();
    let kira = agents.bots().find(|b| b.id == "bot-kira").unwrap();

    // Sol is idle itself but has active subagents -> Working (amber/orange dot).
    assert!(!crate::shell::working::is_agent_working(sol));
    assert_eq!(bot_presence(agents, sol), BotPresence::Working);
    // Mateo is working directly -> Working (amber/orange dot + animated avatar).
    assert!(crate::shell::working::is_agent_working(mateo));
    assert_eq!(bot_presence(agents, mateo), BotPresence::Working);
    // Vera & Luma are idle and not paused -> Active (green dot + sleeping avatar).
    assert_eq!(bot_presence(agents, vera), BotPresence::Active);
    assert_eq!(bot_presence(agents, luma), BotPresence::Active);
    // Kira is paused -> Paused (gray dot + sleeping avatar).
    assert_eq!(bot_presence(agents, kira), BotPresence::Paused);

    for key in [
        "bot-status-dot-bot-sol".to_owned(),
        "bot-status-dot-bot-vera".to_owned(),
        "bot-status-dot-bot-mateo".to_owned(),
        "bot-status-dot-bot-group-product-bot-luma".to_owned(),
        "bot-status-dot-bot-kira".to_owned(),
    ] {
        assert!(shows(&rt, &key), "missing dot {key}");
    }
    for id in ["bot-sol", "bot-vera", "bot-mateo", "bot-kira"] {
        assert!(
            !shows(&rt, &format!("bot-status-ring-{id}")),
            "unexpected orange spinner ring for {id}"
        );
    }
    assert!(rt.duplicate_keys().is_empty());

    // While a bot (bot-mateo) is working in Bots v2, avatar_live ticks smoothly.
    let clock_before = rt.state.avatar_live.clock();
    rt.frame(0.1);
    assert!(rt.state.avatar_live.clock() > clock_before);

    // When all bots are idle (and Chief/learning are idle), a selected bot with
    // active child deployed agents (bot-sol) still animates its floating pill,
    // while switching to a bot without working subagents (bot-vera) schedules zero ticks.
    rt.update(|s, _| {
        s.edit_offline(|w| {
            w.chat.chief_busy = false;
            w.learning.active_tasks.clear();
            for a in &mut w.agents.agents {
                if a.is_bot() {
                    a.status = mh_protocol::agents::Status::Done;
                }
            }
        });
    });
    rt.frame(0.1);
    let sol_subagent_clock = rt.state.avatar_live.clock();
    rt.frame(0.1);
    assert!(rt.state.avatar_live.clock() > sol_subagent_clock);

    rt.click("bots-v2-pin-bot-vera");
    rt.frame(0.1);
    let vera_idle_clock = rt.state.avatar_live.clock();
    rt.frame(1.0);
    assert_eq!(
        rt.state.avatar_live.clock(),
        vera_idle_clock,
        "switching to an idle bot with no active subagents must schedule zero avatar ticks"
    );

    // Once all subagents finish too, even bot-sol becomes Active and schedules zero ticks.
    rt.click("bots-v2-pin-bot-sol");
    rt.update(|s, _| {
        s.edit_offline(|w| {
            for a in &mut w.agents.agents {
                a.status = mh_protocol::agents::Status::Done;
                if !a.is_bot() {
                    a.archived = true;
                }
            }
        });
    });
    rt.frame(0.1);
    let idle_clock = rt.state.avatar_live.clock();
    rt.frame(1.0);
    assert_eq!(
        rt.state.avatar_live.clock(),
        idle_clock,
        "idle sleeping bots must schedule zero avatar animation ticks"
    );

    let agents_after = &rt.state.client.state().agents;
    let sol_after = agents_after.bots().find(|b| b.id == "bot-sol").unwrap();
    let mateo_after = agents_after.bots().find(|b| b.id == "bot-mateo").unwrap();
    assert_eq!(bot_presence(agents_after, sol_after), BotPresence::Active);
    assert_eq!(bot_presence(agents_after, mateo_after), BotPresence::Active);
}

struct DeployedChild<'a> {
    id: &'a str,
    name: &'a str,
    parent: &'a str,
    task: &'a str,
    status: mh_protocol::agents::Status,
    shape: &'a str,
    color: &'a str,
    started_secs_ago: i64,
    finished: bool,
    output: &'a str,
}

fn make_deployed_child(spec: DeployedChild<'_>) -> mh_protocol::agents::Agent {
    let now = mh_fixtures::NOW_MS;
    mh_protocol::agents::Agent {
        id: spec.id.into(),
        name: spec.name.into(),
        folder: "sonata".into(),
        provider: "anthropic".into(),
        model: None,
        effort: None,
        task: spec.task.into(),
        status: spec.status,
        started_at: now - spec.started_secs_ago * 1000,
        finished_at: spec.finished.then_some(now),
        progress: None,
        output: spec.output.into(),
        answer: String::new(),
        approved: false,
        parent: Some(spec.parent.into()),
        avatar: mh_protocol::agents::AgentAvatar {
            shape: spec.shape.into(),
            color: spec.color.into(),

            expression: None,
        },
        inspector: None,
        profile_id: None,
        group: None,
        activity: None,
        plan: Vec::new(),
        archived: false,
        recovered: false,
        messages: Vec::new(),
        total_messages: 0,
        has_more_messages: false,
        bot: None,

        activity_rev: 0,
        thinking_count: 0,
        tool_count: 0,
    }
}

fn collect_texts(rt: &Runtime<AppState>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

#[test]
fn floating_agents_completed_pill_and_popover_match_reference_in_en_and_es() {
    use mh_protocol::agents::Status;
    for (lang, pill_word, row_status) in [
        (Lang::En, "Completed", "Completed"),
        (Lang::Es, "Completados", "Completado"),
    ] {
        let mut rt = v2_runtime(|s| {
            s.edit_offline(|w| {
                w.settings.general.language = lang.code().into();
                w.agents
                    .agents
                    .retain(|a| a.parent.as_deref() != Some("bot-sol"));
                w.agents.agents.push(make_deployed_child(DeployedChild {
                    id: "done-1",
                    name: "Koda",
                    parent: "bot-sol",
                    task: "Map snake game index.html",
                    status: Status::Done,
                    shape: "pocket",
                    color: "#6dc2a3",
                    started_secs_ago: 140,
                    finished: true,
                    output: "",
                }));
                w.agents.agents.push(make_deployed_child(DeployedChild {
                    id: "done-2",
                    name: "Rina",
                    parent: "bot-sol",
                    task: "Cross-check README and package.json",
                    status: Status::Done,
                    shape: "pocket",
                    color: "#4a90e2",
                    started_secs_ago: 53,
                    finished: true,
                    output: "",
                }));
                // Dismissed agent must NOT appear
                let mut dismissed = make_deployed_child(DeployedChild {
                    id: "done-dismissed",
                    name: "Old",
                    parent: "bot-sol",
                    task: "Already dismissed task",
                    status: Status::Done,
                    shape: "pocket",
                    color: "#b494f0",
                    started_secs_ago: 300,
                    finished: true,
                    output: "",
                });
                dismissed.archived = true;
                w.agents.agents.push(dismissed);
            });
        });

        assert!(shows(&rt, "bots-v2-floating-agents"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-floating-agents-popover"), "{lang:?}");
        let texts = collect_texts(&rt);
        assert!(texts.iter().any(|t| t == pill_word), "{lang:?}: {texts:?}");
        assert!(texts.iter().any(|t| t == "2"), "{lang:?}: {texts:?}");
        assert!(
            !texts
                .iter()
                .any(|t| t.contains("running") || t.contains("en curso"))
        );

        // Open popover
        rt.click("bots-v2-floating-agents");
        rt.frame(1.0);
        assert!(shows(&rt, "bots-v2-floating-agents-popover"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-floating-agent-done-1"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-floating-agent-done-2"), "{lang:?}");
        assert!(
            !shows(&rt, "bots-v2-floating-agent-done-dismissed"),
            "{lang:?}"
        );
        let open_texts = collect_texts(&rt);
        assert!(open_texts.iter().any(|t| t == "Map snake game index.html"));
        assert!(
            open_texts
                .iter()
                .any(|t| t == "Cross-check README and package.json")
        );
        assert!(open_texts.iter().any(|t| t == row_status));
        assert!(open_texts.iter().any(|t| t == "2m 20s"));
        assert!(open_texts.iter().any(|t| t == "53s"));
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // Close/dismiss button dispatches AgentCommand::Dismiss without opening chat
        rt.click("bots-v2-floating-agent-close-done-2");
        rt.frame(1.0);
        assert!(rt.state.client.sent().iter().any(|cmd| matches!(
            cmd,
            Command::Agents(AgentCommand::Dismiss { agent }) if agent == "done-2"
        )));
        assert_eq!(rt.state.nav.drawer, None);

        // Clicking row opens that deployed agent's chat and closes the popover
        rt.click("bots-v2-floating-agent-done-1");
        rt.frame(1.0);
        assert!(!shows(&rt, "bots-v2-floating-agents-popover"));
        assert_eq!(
            rt.state.nav.drawer,
            Some(crate::app::Drawer::Inspector("done-1".into()))
        );
    }
}

#[test]
fn floating_agents_mixed_states_summarize_active_and_list_all_with_stop_and_close() {
    use mh_protocol::agents::Status;
    for (lang, pill_word, running_word, planning_word, failed_word, stopped_word, done_word) in [
        (
            Lang::En,
            "Running",
            "Running",
            "Planning",
            "Failed",
            "Stopped",
            "Completed",
        ),
        (
            Lang::Es,
            "Corriendo",
            "Corriendo",
            "Planeando",
            "Falló",
            "Detenido",
            "Completado",
        ),
    ] {
        let mut rt = v2_runtime(|s| {
            s.edit_offline(|w| {
                w.settings.general.language = lang.code().into();
                w.agents
                    .agents
                    .retain(|a| a.parent.as_deref() != Some("bot-sol"));
                w.agents.agents.push(make_deployed_child(DeployedChild {
                    id: "run-1",
                    name: "Koda",
                    parent: "bot-sol",
                    task: "Build multi-region checkout reconciliation pipeline with retries and idempotency checks",
                    status: Status::Running,
                    shape: "pocket",
                    color: "#6dc2a3",
                    started_secs_ago: 125,
                    finished: false,
                    output: "",
                }));
                w.agents.agents.push(make_deployed_child(DeployedChild {
                    id: "plan-1",
                    name: "Beto",
                    parent: "bot-sol",
                    task: "Draft migration rollout steps",
                    status: Status::Planning,
                    shape: "slender",
                    color: "#f8c48d",
                    started_secs_ago: 18,
                    finished: false,
                    output: "",
                }));
                w.agents.agents.push(make_deployed_child(DeployedChild {
                    id: "done-1",
                    name: "Rina",
                    parent: "bot-sol",
                    task: "Verify webhook signatures",
                    status: Status::Done,
                    shape: "flower",
                    color: "#8fb3f5",
                    started_secs_ago: 45,
                    finished: true,
                    output: "",
                }));
                w.agents.agents.push(make_deployed_child(DeployedChild {
                    id: "fail-1",
                    name: "Sora",
                    parent: "bot-sol",
                    task: "Sync Stripe catalog prices",
                    status: Status::Failed,
                    shape: "petal",
                    color: "#f29191",
                    started_secs_ago: 90,
                    finished: true,
                    output: "HTTP 500",
                }));
                w.agents.agents.push(make_deployed_child(DeployedChild {
                    id: "stop-1",
                    name: "Milo",
                    parent: "bot-sol",
                    task: "Backfill analytics events",
                    status: Status::Failed,
                    shape: "diamond",
                    color: "#b494f0",
                    started_secs_ago: 64,
                    finished: true,
                    output: "Stopped",
                }));
            });
        });

        // Pill summarizes active count (Running + Planning = 2)
        assert!(shows(&rt, "bots-v2-floating-agents"), "{lang:?}");
        let texts = collect_texts(&rt);
        assert!(texts.iter().any(|t| t == pill_word), "{lang:?}");
        assert!(texts.iter().any(|t| t == "2"), "{lang:?}");

        // Popover lists ALL 5 un-dismissed agents
        rt.click("bots-v2-floating-agents");
        rt.frame(1.0);
        assert!(shows(&rt, "bots-v2-floating-agents-popover"), "{lang:?}");
        for id in ["run-1", "plan-1", "done-1", "fail-1", "stop-1"] {
            assert!(shows(&rt, &format!("bots-v2-floating-agent-{id}")), "{id}");
        }
        assert!(shows(&rt, "bots-v2-floating-agent-stop-run-1"));
        assert!(shows(&rt, "bots-v2-floating-agent-stop-plan-1"));
        assert!(shows(&rt, "bots-v2-floating-agent-close-done-1"));
        assert!(shows(&rt, "bots-v2-floating-agent-close-fail-1"));
        assert!(shows(&rt, "bots-v2-floating-agent-close-stop-1"));

        let open_texts = collect_texts(&rt);
        for word in [
            running_word,
            planning_word,
            failed_word,
            stopped_word,
            done_word,
        ] {
            assert!(
                open_texts.iter().any(|t| t == word),
                "{lang:?} missing {word} in {open_texts:?}"
            );
        }
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // No "Live" labels or "ACP" anywhere
        for el in rt.elements() {
            for s in [el.text, el.label, el.help].into_iter().flatten() {
                assert_ne!(s.trim(), "Live", "unexpected Live badge in {lang:?}");
                assert!(!s.to_lowercase().contains("acp"), "leaked protocol: {s}");
            }
        }

        // Stop button dispatches AgentCommand::Stop
        rt.click("bots-v2-floating-agent-stop-run-1");
        rt.frame(1.0);
        assert!(rt.state.client.sent().iter().any(|cmd| matches!(
            cmd,
            Command::Agents(AgentCommand::Stop { agent }) if agent == "run-1"
        )));
    }
}

#[test]
fn floating_agents_supports_many_agents_and_group_chat_header() {
    use mh_protocol::agents::Status;
    let mut rt = v2_runtime(|s| {
        s.edit_offline(|w| {
            w.agents
                .agents
                .retain(|a| a.parent.as_deref() != Some("bot-sol"));
            for i in 0..8 {
                let id = format!("many-run-{i}");
                let name = format!("Agent {i}");
                let task = format!("Process shard {i} for warehouse metrics");
                w.agents.agents.push(make_deployed_child(DeployedChild {
                    id: &id,
                    name: &name,
                    parent: "bot-sol",
                    task: &task,
                    status: Status::Running,
                    shape: "pocket",
                    color: "#6dc2a3",
                    started_secs_ago: 20 + i as i64 * 11,
                    finished: false,
                    output: "",
                }));
            }
            for i in 0..4 {
                let id = format!("many-done-{i}");
                let name = format!("Done {i}");
                let task = format!("Audit report {i}");
                w.agents.agents.push(make_deployed_child(DeployedChild {
                    id: &id,
                    name: &name,
                    parent: "bot-sol",
                    task: &task,
                    status: Status::Done,
                    shape: "flower",
                    color: "#8fb3f5",
                    started_secs_ago: 45 + i as i64 * 15,
                    finished: true,
                    output: "",
                }));
            }
        });
    });

    let texts = collect_texts(&rt);
    assert!(texts.iter().any(|t| t == "Running"));
    assert!(texts.iter().any(|t| t == "8"));
    rt.click("bots-v2-floating-agents");
    rt.frame(1.0);
    assert!(shows(&rt, "bots-v2-floating-agent-many-run-0"));
    assert!(shows(&rt, "bots-v2-floating-agent-many-run-7"));
    assert!(shows(&rt, "bots-v2-floating-agent-many-done-3"));
    assert!(rt.duplicate_keys().is_empty());

    // Switch to a bot group that includes bot-sol as member -> pill also renders in group header
    let group_id = rt
        .state
        .client
        .state()
        .agents
        .bot_groups()
        .find(|g| g.members.iter().any(|m| m == "bot-sol"))
        .map(|g| g.id.clone());
    assert!(
        group_id.is_some(),
        "demo fixture must include a bot group with bot-sol"
    );
    let gid = group_id.unwrap();
    rt.update(|s, _| {
        s.panel.bots.floating_agents_open = false;
        s.panel.bots.joined = Some(crate::panel::bots::JoinedSelection::BotGroup(gid));
    });
    rt.frame(1.0);
    assert!(shows(&rt, "bots-v2-floating-agents"));
    rt.click("bots-v2-floating-agents");
    rt.frame(1.0);
    assert!(shows(&rt, "bots-v2-floating-agents-popover"));
    assert!(rt.duplicate_keys().is_empty());
}

#[test]
fn floating_agents_gate_stopped_failed_singular_spanish_and_drawer_isolation() {
    use mh_protocol::agents::Status;

    // 1. Gate summary (EN + ES)
    for (lang, expected) in [(Lang::En, "Needs review"), (Lang::Es, "Por revisar")] {
        let rt = v2_runtime(|s| {
            s.edit_offline(|w| {
                w.settings.general.language = lang.code().into();
                w.agents
                    .agents
                    .retain(|a| a.parent.as_deref() != Some("bot-sol"));
                w.agents.agents.push(make_deployed_child(DeployedChild {
                    id: "gate-1",
                    name: "Nori",
                    parent: "bot-sol",
                    task: "Approve RLS policy SQL",
                    status: Status::Gate,
                    shape: "shield",
                    color: "#78c4bc",
                    started_secs_ago: 95,
                    finished: false,
                    output: "",
                }));
            });
        });
        let texts = collect_texts(&rt);
        assert!(texts.iter().any(|t| t == expected), "{lang:?}: {texts:?}");
        assert!(texts.iter().any(|t| t == "1"), "{lang:?}");
    }

    // 2. Spanish singular for 1 completed, 1 failed, and 1 stopped ("Detenido")
    for (status, output, expected_es) in [
        (Status::Done, "", "Completado"),
        (Status::Failed, "HTTP 500", "Fallido"),
        (Status::Failed, "Detenido", "Detenido"),
    ] {
        let rt = v2_runtime(|s| {
            s.edit_offline(|w| {
                w.settings.general.language = "es".into();
                w.agents
                    .agents
                    .retain(|a| a.parent.as_deref() != Some("bot-sol"));
                w.agents.agents.push(make_deployed_child(DeployedChild {
                    id: "single-1",
                    name: "Koda",
                    parent: "bot-sol",
                    task: "Single agent task",
                    status,
                    shape: "pocket",
                    color: "#6dc2a3",
                    started_secs_ago: 30,
                    finished: true,
                    output,
                }));
            });
        });
        let texts = collect_texts(&rt);
        assert!(
            texts.iter().any(|t| t == expected_es),
            "{status:?}/{output}: {texts:?}"
        );
    }

    // 3. Dismissing a finished agent does NOT close an unrelated inspector drawer,
    //    and dismissing the last agent clears floating_agents_open.
    let mut rt = v2_runtime(|s| {
        s.edit_offline(|w| {
            w.agents
                .agents
                .retain(|a| a.parent.as_deref() != Some("bot-sol"));
            w.agents.agents.push(make_deployed_child(DeployedChild {
                id: "done-only",
                name: "Rina",
                parent: "bot-sol",
                task: "Last remaining task",
                status: Status::Done,
                shape: "pocket",
                color: "#4a90e2",
                started_secs_ago: 53,
                finished: true,
                output: "",
            }));
        });
    });
    rt.click("bots-v2-floating-agents");
    rt.frame(1.0);
    assert!(rt.state.panel.bots.floating_agents_open);
    rt.update(|s, _| {
        s.nav.drawer = Some(crate::app::Drawer::Inspector("milo".into()));
    });
    rt.frame(1.0);
    rt.click("bots-v2-floating-agent-close-done-only");
    rt.frame(1.0);
    // Unrelated drawer stays open, and stale popover state is cleared
    assert_eq!(
        rt.state.nav.drawer,
        Some(crate::app::Drawer::Inspector("milo".into()))
    );
    assert!(!rt.state.panel.bots.floating_agents_open);

    // 4. Escape dismisses an open popover
    let mut rt_esc = v2_runtime(|_| ());
    rt_esc.click("bots-v2-floating-agents");
    rt_esc.frame(1.0);
    assert!(shows(&rt_esc, "bots-v2-floating-agents-popover"));
    rt_esc.key(rune::Key::Escape.into());
    rt_esc.frame(1.0);
    assert!(!shows(&rt_esc, "bots-v2-floating-agents-popover"));
    assert!(!rt_esc.state.panel.bots.floating_agents_open);

    // 5. Working animation flag reflects bots_v2 deployed agents and stays false when idle
    let mut rt_anim = v2_runtime(|s| {
        s.frozen_now = None;
    });
    assert!(crate::shell::working::has_visible_working_agent(
        &rt_anim.state
    ));
    rt_anim.update(|s, _| {
        s.edit_offline(|w| {
            for a in &mut w.agents.agents {
                a.status = Status::Done;
                if !a.is_bot() {
                    a.finished_at = Some(mh_fixtures::NOW_MS);
                }
            }
        });
    });
    rt_anim.frame(1.0);
    assert!(!crate::shell::working::has_visible_working_agent(
        &rt_anim.state
    ));
}

#[test]
fn auto_archived_finished_deployed_agents_leave_floating_pill_and_keep_open_drawer_readable() {
    let mut rt = v2_runtime(|s| {
        s.edit_offline(|w| {
            w.agents.agents.retain(|a| a.is_bot());
            w.agents.agents.push(make_deployed_child(DeployedChild {
                id: "run-1",
                name: "Koda",
                parent: "bot-sol",
                task: "Audit SQL cohorts",
                status: Status::Running,
                shape: "pocket",
                color: "#86c6e8",
                started_secs_ago: 60,
                finished: false,
                output: "40%",
            }));
            w.agents.agents.push(make_deployed_child(DeployedChild {
                id: "gate-1",
                name: "Nori",
                parent: "bot-sol",
                task: "Review schema gate",
                status: Status::Gate,
                shape: "spark",
                color: "#78c4bc",
                started_secs_ago: 90,
                finished: false,
                output: "SQL review",
            }));
        });
    });

    // Open popover and verify both active agents appear.
    rt.click("bots-v2-floating-agents");
    rt.frame(1.0);
    assert!(shows(&rt, "bots-v2-floating-agents-popover"));
    assert!(shows(&rt, "bots-v2-floating-agent-run-1"));
    assert!(shows(&rt, "bots-v2-floating-agent-gate-1"));

    // Open run-1 drawer, then simulate runtime auto-archiving run-1 on Status::Done.
    rt.click("bots-v2-floating-agent-run-1");
    rt.frame(1.0);
    assert_eq!(
        rt.state.nav.drawer,
        Some(crate::app::Drawer::Inspector("run-1".into()))
    );
    rt.update(|s, _| {
        s.edit_offline(|w| {
            let run = w
                .agents
                .agents
                .iter_mut()
                .find(|a| a.id == "run-1")
                .unwrap();
            run.status = Status::Done;
            run.finished_at = Some(mh_fixtures::NOW_MS);
            run.archived = true;
            run.recovered = false;
        });
    });
    rt.frame(1.0);

    // Drawer for run-1 stays open and readable, while floating pill now lists only gate-1.
    assert_eq!(
        rt.state.nav.drawer,
        Some(crate::app::Drawer::Inspector("run-1".into()))
    );
    assert!(shows(&rt, "bots-v2-floating-agents"));
    // Dismiss drawer first so the top-right floating pill isn't behind the drawer scrim.
    rt.update(|s, _| s.nav.drawer = None);
    rt.frame(1.0);
    rt.click("bots-v2-floating-agents");
    rt.frame(1.0);
    assert!(!shows(&rt, "bots-v2-floating-agent-run-1"));
    assert!(shows(&rt, "bots-v2-floating-agent-gate-1"));

    // Once gate-1 finishes and auto-archives too, the floating pill hides and popover closes.
    rt.update(|s, tx| {
        s.edit_offline(|w| {
            let gate = w
                .agents
                .agents
                .iter_mut()
                .find(|a| a.id == "gate-1")
                .unwrap();
            gate.status = Status::Done;
            gate.finished_at = Some(mh_fixtures::NOW_MS);
            gate.archived = true;
            gate.recovered = false;
        });
        crate::panel::poll(s, tx);
    });
    rt.frame(1.0);
    assert!(!shows(&rt, "bots-v2-floating-agents"));
    assert!(!shows(&rt, "bots-v2-floating-agents-popover"));
    assert!(!rt.state.panel.bots.floating_agents_open);
}

#[test]
fn per_bot_learning_indicator_uses_bot_avatar_copy_hides_model_and_opens_memories() {
    use mh_protocol::learning::{Event as LearningEvent, bot_chat_task_id};

    for lang in Lang::ALL {
        let mut rt = v2_runtime(|s| {
            s.edit_offline(|w| {
                w.settings.general.language = lang.code().into();
                w.learning.model = "secret-learning-model-xyz".into();
            });
        });

        // Hidden when Sol is not actively learning.
        assert!(!shows(&rt, "bot-learning-indicator"), "{lang:?}");

        // Trigger learning via Sol's persistent conversation task id (`bot:bot-sol`).
        rt.update(|s, _| {
            s.edit_offline(|w| {
                w.learning.apply(&LearningEvent::ReviewStarted {
                    agent: bot_chat_task_id("bot-sol"),
                    provider: "google".into(),
                    model: "secret-learning-model-xyz".into(),
                });
            });
        });
        rt.frame(1.0);
        assert!(shows(&rt, "bot-learning-indicator"), "{lang:?}");
        assert!(
            !crate::shell::learning::visible(&rt.state),
            "bot learning task must not leak into Chief learning indicator ({lang:?})"
        );

        let expected_copy = match lang {
            Lang::En => "Sol is learning",
            Lang::Es => "Sol está aprendiendo",
        };
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some(expected_copy)),
            "missing '{expected_copy}' in {lang:?}"
        );

        // Model name must never appear in text, label, or help.
        for el in rt.elements() {
            for s in [el.text, el.label, el.help].into_iter().flatten() {
                assert!(
                    !s.contains("secret-learning-model-xyz"),
                    "model leaked in {lang:?}: {s}"
                );
                assert!(
                    !s.to_lowercase().contains("acp"),
                    "protocol name leaked in {lang:?}: {s}"
                );
            }
        }

        // Switching to Vera hides Sol's learning indicator (strict per-bot scoping).
        rt.click("bots-v2-pin-bot-vera");
        rt.frame(1.0);
        assert!(!shows(&rt, "bot-learning-indicator"), "{lang:?}");

        // Switch back to Sol, stop bot chat review, and trigger via Sol's deployed child agent.
        rt.click("bots-v2-pin-bot-sol");
        rt.frame(1.0);
        let child_id = rt
            .state
            .client
            .state()
            .agents
            .agents
            .iter()
            .find(|a| !a.is_bot() && a.parent.as_deref() == Some("bot-sol"))
            .expect("demo fixture has a child deployed agent for Sol")
            .id
            .clone();
        rt.update(|s, _| {
            s.edit_offline(|w| {
                w.learning.apply(&LearningEvent::ReviewFinished {
                    agent: bot_chat_task_id("bot-sol"),
                });
                w.learning.apply(&LearningEvent::ReviewStarted {
                    agent: child_id.clone(),
                    provider: "google".into(),
                    model: "secret-learning-model-xyz".into(),
                });
            });
        });
        rt.frame(1.0);
        assert!(shows(&rt, "bot-learning-indicator"), "{lang:?}");
        assert!(
            !crate::shell::learning::visible(&rt.state),
            "bot learning task must not leak into Chief learning indicator ({lang:?})"
        );

        // Clicking indicator opens the per-bot Memories & wiki popover.
        rt.click("bot-learning-indicator");
        rt.frame(1.0);
        assert!(shows(&rt, "bot-learning-popover"), "{lang:?}");
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // Switching popover tabs works.
        rt.click("bot-learning-wiki");
        rt.frame(1.0);
        assert!(shows(&rt, "bot-learning-popover"), "{lang:?}");

        // Indicator stays visible while popover is open even after ReviewFinished.
        rt.update(|s, _| {
            s.edit_offline(|w| {
                w.learning.apply(&LearningEvent::ReviewFinished {
                    agent: child_id.clone(),
                });
            });
        });
        rt.frame(1.0);
        assert!(shows(&rt, "bot-learning-indicator"), "{lang:?}");
        assert!(
            !crate::shell::learning::visible(&rt.state),
            "bot learning task must not leak into Chief learning indicator ({lang:?})"
        );
        assert!(shows(&rt, "bot-learning-popover"), "{lang:?}");

        // Clicking "Open all" closes popover and opens Sol's Memories & wiki modal.
        rt.click("bot-learning-open-all");
        rt.frame(1.0);
        assert!(!shows(&rt, "bot-learning-popover"), "{lang:?}");
        assert!(!shows(&rt, "bot-learning-indicator"), "{lang:?}");
        assert_eq!(
            rt.state.panel.bots.bot_modal,
            Some(BotModalSection::Learning)
        );
        assert!(shows(&rt, "bot-modal-learning-page"), "{lang:?}");
    }
}

#[test]
fn group_chat_header_has_sidebar_toggle_and_collapsible_right_sidebar_in_en_and_es() {
    for lang in Lang::ALL {
        let mut rt = v2_runtime(|s| {
            s.edit_offline(|w| w.settings.general.language = lang.code().into());
        });

        // Select a bot group from the left sidebar
        rt.click("bots-v2-group-bot-group-growth");
        rt.frame(1.0);

        // Old loose Tasks / Edit group header buttons must be removed
        assert!(!shows(&rt, "bots-v2-group-tasks-btn"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-group-edit-btn"), "{lang:?}");

        // Header shows group pill + collapsible sidebar toggle
        assert!(shows(&rt, "bots-v2-header"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-group-head-pill"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-sidebar-toggle"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-right-sidebar"), "{lang:?}");
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // Open collapsible right group sidebar
        rt.click("bots-v2-sidebar-toggle");
        rt.frame(1.0);
        assert!(shows(&rt, "bots-v2-right-sidebar"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-group-options"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-group-opt-tasks"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-group-opt-edit"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-group-members"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-group-members-edit"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-group-member-bot-sol"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-group-member-bot-vera"), "{lang:?}");
        assert!(shows(&rt, "bots-v2-group-member-bot-mateo"), "{lang:?}");
        assert!(!shows(&rt, "bots-v2-sidebar-pause"), "{lang:?}");
        assert!(!shows(&rt, "bot-status-ring-bot-sol"), "{lang:?}");
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("Supervisor")),
            "expected Supervisor badge in {lang:?}"
        );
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

        // Open Settings-style group tasks modal from sidebar
        rt.click("bots-v2-group-opt-tasks");
        rt.frame(1.0);
        assert!(rt.state.panel.bots.group_tasks_modal, "{lang:?}");
        assert!(shows(&rt, "group-tasks-modal"), "{lang:?}");
        assert!(shows(&rt, "group-modal-tasks-page"), "{lang:?}");
        assert!(shows(&rt, "group-modal-new-task"), "{lang:?}");
        assert!(shows(&rt, "task-row-task-grp-pulse"), "{lang:?}");
        assert!(shows(&rt, "task-run-task-grp-pulse"), "{lang:?}");
        assert!(shows(&rt, "task-edit-task-grp-pulse"), "{lang:?}");
        assert!(shows(&rt, "task-switch-task-grp-pulse"), "{lang:?}");
        assert!(rt.duplicate_keys().is_empty(), "{lang:?}");

        // Run now, pause, edit, history, and new task actions all work
        rt.click("task-run-task-grp-pulse");
        rt.frame(1.0);
        assert_eq!(rt.state.panel.bots.task_history, None);
        assert!(rt.state.client.sent().iter().any(|cmd| matches!(
            cmd,
            Command::Agents(AgentCommand::RunScheduledTaskNow { id }) if id == "task-grp-pulse"
        )));

        rt.click("task-switch-task-grp-pulse");
        rt.frame(1.0);
        assert_eq!(rt.state.panel.bots.task_history, None);
        assert!(rt.state.client.sent().iter().any(|cmd| matches!(
            cmd,
            Command::Agents(AgentCommand::SetScheduledTaskEnabled { id, enabled: false })
                if id == "task-grp-pulse"
        )));

        rt.click("task-edit-task-grp-pulse");
        rt.frame(1.0);
        assert_eq!(rt.state.panel.bots.task_history, None);
        assert!(rt.state.panel.bots.task_editor.open);
        assert_eq!(
            rt.state.panel.bots.task_editor.editing_id.as_deref(),
            Some("task-grp-pulse")
        );
        rt.update(|s, _| {
            s.panel.bots.task_editor.close();
        });
        rt.frame(1.0);

        rt.click("task-row-task-grp-pulse");
        rt.frame(1.0);
        assert_eq!(
            rt.state.panel.bots.task_history.as_deref(),
            Some("task-grp-pulse")
        );
        rt.update(|s, _| {
            s.panel.bots.task_history = None;
        });
        rt.frame(1.0);

        rt.click("group-modal-new-task");
        rt.frame(1.0);
        assert!(rt.state.panel.bots.task_editor.open);
        assert_eq!(rt.state.panel.bots.task_editor.editing_id, None);
        assert!(matches!(
            rt.state.panel.bots.task_editor.target,
            Some(TaskTarget::Group { ref group_id, .. }) if group_id == "bot-group-growth"
        ));
        rt.update(|s, _| {
            s.panel.bots.task_editor.close();
        });
        rt.frame(1.0);

        // Close group tasks modal and dismiss transient run toast
        rt.click("group-modal-close");
        rt.update(|s, _| {
            s.toasts = Default::default();
        });
        rt.frame(1.0);
        assert!(!rt.state.panel.bots.group_tasks_modal);
        assert!(!shows(&rt, "group-tasks-modal"));

        // Open Edit group modal from sidebar option and from Members edit icon
        rt.click("bots-v2-group-opt-edit");
        rt.frame(1.0);
        assert!(rt.state.panel.bots.group_editor.open);
        assert_eq!(
            rt.state.panel.bots.group_editor.editing_id.as_deref(),
            Some("bot-group-growth")
        );
        rt.update(|s, _| {
            s.panel.bots.group_editor.close();
        });
        rt.frame(1.0);

        rt.click("bots-v2-group-members-edit");
        rt.frame(1.0);
        assert!(rt.state.panel.bots.group_editor.open);
        rt.update(|s, _| {
            s.panel.bots.group_editor.close();
        });
        rt.frame(1.0);

        // Clicking a member jumps directly to that bot
        rt.click("bots-v2-group-member-bot-vera");
        rt.frame(1.0);
        assert_eq!(
            rt.state.panel.bots.joined,
            Some(JoinedSelection::Bot("bot-vera".into()))
        );
        assert!(shows(&rt, "bots-v2-browser-section"));

        // Return to group and collapse right sidebar
        rt.click("bots-v2-group-bot-group-growth");
        rt.frame(1.0);
        assert!(shows(&rt, "bots-v2-group-options"));
        rt.click("bots-v2-sidebar-toggle");
        rt.frame(1.0);
        assert!(!shows(&rt, "bots-v2-right-sidebar"));
    }
}

#[test]
fn group_right_sidebar_handles_member_status_states_and_empty_states() {
    // Exercise working, paused, failed, and idle members simultaneously
    let rt = v2_runtime(|s| {
        s.panel.bots.joined = Some(JoinedSelection::BotGroup("bot-group-growth".into()));
        s.panel.bots.right_sidebar_open = true;
        s.edit_offline(|w| {
            for a in &mut w.agents.agents {
                if a.id == "bot-sol" {
                    a.status = Status::Running;
                } else if a.id == "bot-vera" {
                    if let Some(cfg) = &mut a.bot {
                        cfg.paused = true;
                    }
                } else if a.id == "bot-mateo" {
                    a.status = Status::Failed;
                }
            }
        });
    });
    assert!(shows(&rt, "bots-v2-right-sidebar"));
    assert!(shows(&rt, "bots-v2-group-member-bot-sol"));
    assert!(shows(&rt, "bots-v2-group-member-bot-vera"));
    assert!(shows(&rt, "bots-v2-group-member-bot-mateo"));
    assert!(rt.duplicate_keys().is_empty());

    // Empty members and zero scheduled tasks
    let empty_group = v2_runtime(|s| {
        s.panel.bots.joined = Some(JoinedSelection::BotGroup("bot-group-growth".into()));
        s.panel.bots.right_sidebar_open = true;
        s.panel.bots.group_tasks_modal = true;
        s.edit_offline(|w| {
            if let Some(g) = w
                .agents
                .groups
                .iter_mut()
                .find(|g| g.id == "bot-group-growth")
            {
                g.members.clear();
                g.chief = None;
            }
            w.agents.scheduled_tasks.clear();
        });
    });
    assert!(shows(&empty_group, "bots-v2-right-sidebar"));
    assert!(shows(&empty_group, "group-tasks-modal"));
    assert!(empty_group.duplicate_keys().is_empty());
}

#[test]
fn logo_and_controls_live_in_left_sidebar_with_boardui_card_surfaces() {
    use crate::keep_awake::{Controller, KeepAwakeIssue, KeepAwakeStatus};

    let mut rt = v2_runtime(|s| {
        s.demo_fullscreen = Some(false);
        s.panel.bots.right_sidebar_open = true;
    });
    let find = |rt: &Runtime<AppState>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("{key} not found"))
    };

    // Logo sits inside the left sidebar header, immediately to the left of "Bots".
    let logo = find(&rt, "topbar-app-icon");
    let title = find(&rt, "bots-v2-title");
    assert!(logo.path.contains("/bots-v2-sidebar/"), "{}", logo.path);
    assert!(!logo.path.contains("/topbar/"), "{}", logo.path);
    assert!(
        logo.rect[0] + logo.rect[2] <= title.rect[0] + 0.5,
        "logo {:?} should be left of title {:?}",
        logo.rect,
        title.rect
    );
    assert!(
        (logo.rect[1] + logo.rect[3] * 0.5 - (title.rect[1] + title.rect[3] * 0.5)).abs() <= 2.0
    );

    // Topbar holds no old action buttons or panel toggle in bots-v2.
    assert!(!shows(&rt, "topbar-panel"));
    for key in [
        "usage-halos",
        "topbar-keep-awake",
        "topbar-journeys",
        "topbar-settings",
    ] {
        let el = find(&rt, key);
        assert!(
            el.path.contains("/bots-v2-sidebar-footer/"),
            "{key} path: {}",
            el.path
        );
        assert!(!el.path.contains("/topbar/"), "{key} path: {}", el.path);
    }

    // Three distinct BoardUI cards with outer margins and inter-card gaps (no flush dividers).
    let left = find(&rt, "bots-v2-sidebar").rect;
    let main = find(&rt, "bots-v2-main").rect;
    let right = find(&rt, "bots-v2-right-sidebar").rect;
    assert!((left[0] - 12.0).abs() <= 1.0, "left card x: {left:?}");
    assert!(
        (main[0] - (left[0] + left[2]) - 12.0).abs() <= 1.0,
        "gap left->main: {left:?} -> {main:?}"
    );
    assert!(
        (right[0] - (main[0] + main[2]) - 12.0).abs() <= 1.0,
        "gap main->right: {main:?} -> {right:?}"
    );
    assert!(
        ((right[0] + right[2]) - (WINDOW.0 - 12.0)).abs() <= 1.0,
        "right margin: {right:?}"
    );
    assert!((left[1] - main[1]).abs() <= 0.5 && (main[1] - right[1]).abs() <= 0.5);

    // Usage popover opens cleanly beside the left sidebar without overlapping Keep awake.
    rt.click("usage-anthropic");
    rt.frame(1.0);
    let pop = find(&rt, "usage-popover").rect;
    assert!(
        pop[0] >= left[0] + left[2],
        "popover {pop:?} overlaps sidebar {left:?}"
    );
    assert!(pop[1] >= 0.0 && pop[0] + pop[2] <= WINDOW.0 && pop[1] + pop[3] <= WINDOW.1);
    rt.click("usage-anthropic");
    rt.frame(1.0);
    assert!(!shows(&rt, "usage-popover"));

    // Keep awake hides when unsupported and shows localized error tooltips when supported.
    rt.update(|s, _| {
        s.keep_awake = Controller::for_test(KeepAwakeStatus {
            supported: false,
            active: false,
            issue: None,
        });
    });
    rt.frame(1.0);
    assert!(!shows(&rt, "topbar-keep-awake"));

    rt.update(|s, _| {
        s.edit_offline(|w| w.settings.general.language = Lang::Es.code().into());
        s.keep_awake = Controller::for_test(KeepAwakeStatus {
            supported: true,
            active: true,
            issue: Some(KeepAwakeIssue::Cancelled),
        });
    });
    rt.frame(1.0);
    let awake = find(&rt, "topbar-keep-awake");
    assert_eq!(
        awake.help.as_deref(),
        Some("Mantener despierto (autorización cancelada)")
    );
    assert!(shows(&rt, "keep-awake-on"));

    // Journeys opens from sidebar and closes cleanly via back button.
    rt.click("topbar-journeys");
    rt.frame(1.0);
    assert!(rt.state.nav.journeys.is_some());
    assert!(shows(&rt, "journeys-close"));
    rt.click("journeys-close");
    rt.frame(1.0);
    assert!(rt.state.nav.journeys.is_none());

    // Settings opens from sidebar.
    rt.click("topbar-settings");
    rt.frame(1.0);
    assert!(rt.state.nav.settings.is_some());
}

#[test]
fn group_chat_column_padding_and_centering_match_bot_chat_exactly() {
    use mh_protocol::agents::{GroupMessage, GroupSender, RunStatus, ScheduledRunNotice, Status};
    use mh_protocol::chat::{ActivityKind, ChiefActivity};

    let find_rect = |rt: &Runtime<AppState>, key: &str| -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("missing element {key}"))
            .rect
    };

    let configs = [
        ((1440.0, 900.0), false),
        ((1440.0, 900.0), true),
        ((1920.0, 900.0), true),
    ];

    for lang in Lang::ALL {
        for (window, sidebar_open) in configs {
            let mut state = AppState::demo_in(lang);
            state.panel.bots.right_sidebar_open = sidebar_open;
            state.edit_offline(|w| {
                w.settings.general.language = lang.code().into();
                if let Some(sol) = w.agents.agents.iter_mut().find(|a| a.id == "bot-sol") {
                    sol.status = Status::Running;
                    sol.activity = Some(ChiefActivity {
                        kind: ActivityKind::Thinking,
                        target: Some("Aligning group chat".into()),
                    });
                }
                if let Some(group) = w
                    .agents
                    .groups
                    .iter_mut()
                    .find(|g| g.id == "bot-group-growth")
                {
                    let now_ts = group.messages.last().map_or(1_700_000_000_000, |m| m.at);
                    group.messages.push(GroupMessage {
                        id: "align-test-notice".into(),
                        sender: GroupSender::Chief,
                        text: String::new(),
                        at: now_ts + 1_000,
                        attachments: Vec::new(),
                        error: None,
                        scheduled_run: Some(ScheduledRunNotice {
                            task_id: "task-align".into(),
                            task_name: "Weekly pulse".into(),
                            run_id: "run-align".into(),
                            status: RunStatus::Done,
                            at: now_ts + 1_000,
                        }),
                        reply_to: None,
                    });
                    group.messages.push(GroupMessage {
                        id: "align-test-msg".into(),
                        sender: GroupSender::Owner,
                        text: "Checking exact horizontal alignment with main bot chat.".into(),
                        at: now_ts + 2_000,
                        attachments: Vec::new(),
                        error: None,
                        scheduled_run: None,
                        reply_to: None,
                    });
                }
            });

            let mut rt = Runtime::new(state, app::view, window, Env::new(true, 1.0));
            rt.frame(0.0);

            let bot_main = find_rect(&rt, "bots-v2-main");
            let bot_scroll = find_rect(&rt, "drawer-body");
            let bot_msgs = find_rect(&rt, "agent-chat-messages-bot-sol");
            let bot_dock = find_rect(&rt, "drawer-composer");
            let bot_composer = find_rect(&rt, "agent-composer-card-bot-sol");
            let bot_status = find_rect(&rt, "drawer-status-row");
            let bot_msg = rt
                .elements()
                .into_iter()
                .find(|e| {
                    !e.exiting
                        && e.key
                            .as_deref()
                            .is_some_and(|k| k.starts_with("agent-msg-"))
                })
                .expect("visible bot message")
                .rect;
            assert!(rt.duplicate_keys().is_empty(), "{lang:?} {window:?}");

            // Switch to bot group chat in the same viewport & sidebar state.
            rt.update(|s, _| s.panel.bots.open_group("bot-group-growth".into()));
            rt.frame(1.0);

            let grp_main = find_rect(&rt, "bots-v2-main");
            let grp_scroll = find_rect(&rt, "group-chat-scroll");
            let grp_msgs = find_rect(&rt, "group-chat-messages");
            let grp_dock = find_rect(&rt, "group-composer-dock");
            let grp_composer = find_rect(&rt, "group-composer");
            let grp_status = find_rect(&rt, "group-status-row-bot-sol");
            let grp_msg = find_rect(&rt, "group-msg-align-test-msg");
            let grp_notice = find_rect(&rt, "group-msg-align-test-notice");

            let ctx = format!("{lang:?} win={window:?} sidebar={sidebar_open}");
            assert!(rt.duplicate_keys().is_empty(), "{ctx}");

            // Main pane and centered 860px column match bot chat pixel-for-pixel.
            assert!((grp_main[0] - bot_main[0]).abs() <= 0.5, "{ctx}: main x");
            assert!((grp_main[2] - bot_main[2]).abs() <= 0.5, "{ctx}: main w");
            assert!(
                (grp_scroll[0] - bot_scroll[0]).abs() <= 0.5
                    && (grp_scroll[2] - bot_scroll[2]).abs() <= 0.5,
                "{ctx}: scroll mismatch group={grp_scroll:?} vs bot={bot_scroll:?}"
            );
            assert!(
                (grp_msgs[0] - bot_msgs[0]).abs() <= 0.5
                    && (grp_msgs[2] - bot_msgs[2]).abs() <= 0.5,
                "{ctx}: messages col mismatch group={grp_msgs:?} vs bot={bot_msgs:?}"
            );
            assert!(
                (grp_dock[0] - bot_dock[0]).abs() <= 0.5
                    && (grp_dock[2] - bot_dock[2]).abs() <= 0.5,
                "{ctx}: dock mismatch group={grp_dock:?} vs bot={bot_dock:?}"
            );
            assert!(
                (grp_composer[0] - bot_composer[0]).abs() <= 0.5
                    && (grp_composer[2] - bot_composer[2]).abs() <= 0.5,
                "{ctx}: composer mismatch group={grp_composer:?} vs bot={bot_composer:?}"
            );
            assert!(
                (grp_status[0] - bot_status[0]).abs() <= 0.5
                    && (grp_status[2] - bot_status[2]).abs() <= 0.5,
                "{ctx}: status row mismatch group={grp_status:?} vs bot={bot_status:?}"
            );
            assert!(
                (grp_msg[0] - bot_msg[0]).abs() <= 0.5 && (grp_msg[2] - bot_msg[2]).abs() <= 0.5,
                "{ctx}: message row mismatch group={grp_msg:?} vs bot={bot_msg:?}"
            );
            assert!(
                (grp_notice[0] - bot_msg[0]).abs() <= 0.5
                    && (grp_notice[2] - bot_msg[2]).abs() <= 0.5,
                "{ctx}: run notice row mismatch group={grp_notice:?} vs bot={bot_msg:?}"
            );

            // Verify symmetric horizontal centering inside bots-v2-main and exact 36px padding.
            let main_center_x = grp_main[0] + grp_main[2] * 0.5;
            let composer_center_x = grp_composer[0] + grp_composer[2] * 0.5;
            assert!(
                (composer_center_x - main_center_x).abs() <= 1.0,
                "{ctx}: composer not centered in main pane (composer={grp_composer:?}, main={grp_main:?})"
            );
            assert!(
                (grp_composer[0] - grp_dock[0] - 36.0).abs() <= 0.5,
                "{ctx}: expected 36px left padding, got {}",
                grp_composer[0] - grp_dock[0]
            );
            assert!(
                ((grp_dock[0] + grp_dock[2]) - (grp_composer[0] + grp_composer[2]) - 36.0).abs()
                    <= 0.5,
                "{ctx}: expected 36px right padding"
            );

            // Verify scheduled-run notice pill content and header pill share the same centerline.
            let header_pill = find_rect(&rt, "bots-v2-group-head-pill");
            let header_center_x = header_pill[0] + header_pill[2] * 0.5;
            assert!(
                (header_center_x - main_center_x).abs() <= 1.5,
                "{ctx}: header pill center {header_center_x} vs main {main_center_x}"
            );
            assert!(
                ((grp_notice[0] + grp_notice[2] * 0.5) - main_center_x).abs() <= 1.0,
                "{ctx}: notice row not centered"
            );

            // Opening the @ mention picker anchors to the centered composer card within main pane.
            rt.click("group-composer-input");
            rt.frame(1.0);
            rt.key(rune::KeyEvent {
                key: rune::Key::Text("@".into()),
                mods: rune::Mods::default(),
            });
            rt.frame(1.0);
            assert!(shows(&rt, "picker"), "{ctx}: @ picker should open");
            let picker_rect = find_rect(&rt, "picker");
            assert!(
                (picker_rect[0] - grp_composer[0]).abs() <= 2.0,
                "{ctx}: picker {picker_rect:?} should align with composer {grp_composer:?}"
            );
            assert!(
                picker_rect[0] >= grp_main[0] - 0.5
                    && picker_rect[0] + picker_rect[2] <= grp_main[0] + grp_main[2] + 0.5,
                "{ctx}: picker {picker_rect:?} overflows main pane {grp_main:?}"
            );
        }
    }
}

#[test]
fn deployed_agent_drawer_renders_as_rounded_floating_card_matching_home_panels() {
    use mh_protocol::agents::{AgentMessage, AgentMessageSender};
    use mh_protocol::settings::Theme;

    const { assert!(crate::ui::DRAWER_FLOATS) };
    assert_eq!(crate::ui::DRAWER_INSET, 12.0);
    assert_eq!(crate::ui::DRAWER_RADIUS, 24.0);

    let find = |rt: &Runtime<AppState>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("{key} not found"))
    };
    let click_at = |rt: &mut Runtime<AppState>, x: f32, y: f32| {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0);
    };

    // 1. Windowed dark & light: rounded 24px floating card inset 12px from topbar/right/bottom
    //    with home-card BoardUI surface fill and full-workspace scrim starting at CHROME_H.
    for theme in [Theme::Dark, Theme::Light] {
        let mut rt = v2_runtime(|s| {
            s.edit_offline(|w| {
                w.settings.general.theme = theme;
                if let Some(milo) = w.agents.agents.iter_mut().find(|a| a.id == "milo") {
                    milo.messages = (0..20)
                        .map(|i| AgentMessage {
                            id: format!("dm-{i}"),
                            sender: if i % 2 == 0 {
                                AgentMessageSender::Owner
                            } else {
                                AgentMessageSender::Agent
                            },
                            text: format!("Message {i} with enough detail to scroll cleanly."),
                            at: mh_fixtures::NOW_MS - (20 - i) * 1000,
                            attachments: Vec::new(),
                            error: None,
                            scheduled_run: None,
                            agent_completion: None,
                            reply_to: None,
                        })
                        .collect();
                }
            });
            s.nav.drawer = Some(crate::app::Drawer::Inspector("milo".into()));
        });
        rt.frame(1.0);

        let layer = find(&rt, "drawer-layer");
        let drawer = find(&rt, "drawer");
        let scrim = find(&rt, "drawer-scrim");
        let tokens = rt.state.tokens();

        assert!(
            (layer.rect[1] - crate::theme::CHROME_H).abs() <= 0.5,
            "{theme:?}: drawer-layer must start at CHROME_H, got {:?}",
            layer.rect
        );
        assert!(
            (scrim.rect[1] - crate::theme::CHROME_H).abs() <= 0.5,
            "{theme:?}: drawer-scrim must start at CHROME_H, got {:?}",
            scrim.rect
        );
        assert_eq!(drawer.radius, crate::ui::DRAWER_RADIUS, "{theme:?}");
        assert_eq!(
            drawer.effective_fill,
            Some(tokens.board.background_secondary_default),
            "{theme:?}: drawer fill must match home card surface"
        );
        assert!(
            (drawer.rect[1] - (crate::theme::CHROME_H + crate::ui::DRAWER_INSET)).abs() <= 0.5,
            "{theme:?}: drawer top inset {:?}",
            drawer.rect
        );
        assert!(
            ((drawer.rect[0] + drawer.rect[2]) - (WINDOW.0 - crate::ui::DRAWER_INSET)).abs() <= 0.5,
            "{theme:?}: drawer right inset {:?}",
            drawer.rect
        );
        assert!(
            ((drawer.rect[1] + drawer.rect[3]) - (WINDOW.1 - crate::ui::DRAWER_INSET)).abs() <= 0.5,
            "{theme:?}: drawer bottom inset {:?}",
            drawer.rect
        );

        // Composer sits inside the drawer, and scrolling inside the drawer works without closing it.
        let find_in_drawer = |rt: &Runtime<AppState>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| {
                    e.key.as_deref() == Some(key) && !e.exiting && e.path.contains("/drawer/")
                })
                .unwrap_or_else(|| panic!("{key} inside drawer not found"))
        };
        let composer = find_in_drawer(&rt, "drawer-composer");
        assert!(
            composer.rect[0] >= drawer.rect[0] - 0.5
                && composer.rect[1] + composer.rect[3] <= drawer.rect[1] + drawer.rect[3] + 1.0,
            "{theme:?}: composer {:?} must stay inside drawer {:?}",
            composer.rect,
            drawer.rect
        );
        let body_rect = find_in_drawer(&rt, "drawer-body").rect;
        let mid_before = find_in_drawer(&rt, "agent-msg-dm-14").rect[1];
        let (bx, by) = (
            body_rect[0] + body_rect[2] * 0.5,
            body_rect[1] + body_rect[3] * 0.5,
        );
        rt.pointer_move(bx, by);
        rt.frame(1.0 / 60.0);
        rt.wheel(bx, by, 150.0);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        let mid_after = find_in_drawer(&rt, "agent-msg-dm-14").rect[1];
        assert!(
            mid_after > mid_before + 10.0,
            "{theme:?}: drawer-body should scroll messages down on wheel up (before={mid_before}, after={mid_after})"
        );
        assert_eq!(
            rt.state.nav.drawer,
            Some(crate::app::Drawer::Inspector("milo".into()))
        );

        // Clicking empty space inside the drawer keeps it open; typing in composer works.
        click_at(
            &mut rt,
            drawer.rect[0] + drawer.rect[2] * 0.5,
            drawer.rect[1] + 24.0,
        );
        assert_eq!(
            rt.state.nav.drawer,
            Some(crate::app::Drawer::Inspector("milo".into()))
        );
        let input_rect = find_in_drawer(&rt, crate::panel::drawer::COMPOSER_KEY).rect;
        click_at(
            &mut rt,
            input_rect[0] + input_rect[2] * 0.5,
            input_rect[1] + input_rect[3] * 0.5,
        );
        rt.key(rune::Key::Text("Check rounded panel".into()).into());
        rt.frame(1.0);
        assert_eq!(
            rt.state.panel.agent_composer("milo").text,
            "Check rounded panel"
        );

        // Clicking the scrim closes the drawer.
        click_at(&mut rt, 40.0, crate::theme::CHROME_H + 80.0);
        assert_eq!(rt.state.nav.drawer, None);

        // Reopen, Escape closes it; reopen again, close button closes it.
        rt.update(|s, _| s.nav.drawer = Some(crate::app::Drawer::Inspector("milo".into())));
        rt.frame(1.0);
        assert!(shows(&rt, "drawer"));
        rt.key(rune::Key::Escape.into());
        rt.frame(1.0);
        assert_eq!(rt.state.nav.drawer, None);

        rt.update(|s, _| s.nav.drawer = Some(crate::app::Drawer::Inspector("milo".into())));
        rt.frame(1.0);
        rt.click(crate::panel::drawer::CLOSE_KEY);
        rt.frame(1.0);
        assert_eq!(rt.state.nav.drawer, None);
    }

    // 2. Fullscreen mode: drawer aligns on top, right, and bottom with home cards (12px inset).
    let mut fs_rt = v2_runtime(|s| {
        s.demo_fullscreen = Some(true);
        s.nav.panel_open = true; // stale legacy flag must not shift drawer in bots_v2
        s.nav.drawer = Some(crate::app::Drawer::Inspector("milo".into()));
    });
    fs_rt.frame(1.0);
    let fs_layer = find(&fs_rt, "drawer-layer");
    let fs_drawer = find(&fs_rt, "drawer");
    let fs_main = find(&fs_rt, "bots-v2-main");
    assert!(
        fs_layer.rect[1].abs() <= 0.5,
        "fullscreen layer top {:?}",
        fs_layer.rect
    );
    assert_eq!(fs_drawer.radius, crate::ui::DRAWER_RADIUS);
    assert!(
        (fs_drawer.rect[1] - fs_main.rect[1]).abs() <= 0.5,
        "fullscreen drawer top {:?} should match home card top {:?}",
        fs_drawer.rect,
        fs_main.rect
    );
    assert!(
        ((fs_drawer.rect[0] + fs_drawer.rect[2]) - (fs_main.rect[0] + fs_main.rect[2])).abs()
            <= 0.5,
        "fullscreen drawer right {:?} should match home card right {:?}",
        fs_drawer.rect,
        fs_main.rect
    );
    assert!(
        ((fs_drawer.rect[1] + fs_drawer.rect[3]) - (fs_main.rect[1] + fs_main.rect[3])).abs()
            <= 0.5,
        "fullscreen drawer bottom {:?} should match home card bottom {:?}",
        fs_drawer.rect,
        fs_main.rect
    );

    // 3. Narrow window: drawer width clamps to room with 12px inset on both left and right.
    let mut narrow_state = AppState::demo();
    narrow_state.nav.bots_v2 = true;
    narrow_state.nav.drawer = Some(crate::app::Drawer::Inspector("milo".into()));
    let mut narrow_rt = Runtime::new(narrow_state, app::view, (600.0, 700.0), Env::new(true, 1.0));
    narrow_rt.frame(0.0);
    narrow_rt.frame(1.0);
    let narrow_drawer = find(&narrow_rt, "drawer");
    assert_eq!(narrow_drawer.radius, crate::ui::DRAWER_RADIUS);
    assert!(
        (narrow_drawer.rect[0] - 12.0).abs() <= 0.5,
        "{:?}",
        narrow_drawer.rect
    );
    assert!(
        (narrow_drawer.rect[2] - (600.0 - 24.0)).abs() <= 0.5,
        "{:?}",
        narrow_drawer.rect
    );
}

#[test]
fn sidebar_auto_sorts_pinned_unpinned_and_nested_group_bots_by_activity() {
    use mh_protocol::agents::{AgentMessage, AgentMessageSender};

    let rt = v2_runtime(|s| {
        s.edit_offline(|w| {
            // Make bot-mateo (pinned, member of bot-group-growth) the most recently active bot.
            if let Some(mateo) = w.agents.agents.iter_mut().find(|a| a.id == "bot-mateo") {
                mateo.messages.push(AgentMessage {
                    id: "m-mateo-hot".into(),
                    sender: AgentMessageSender::Agent,
                    text: "Just shipped".into(),
                    at: mh_fixtures::NOW_MS + 10_000,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: None,
                    agent_completion: None,
                    reply_to: None,
                });
            }
            // Detach bot-kira (unpinned loose) and give it fresher activity than bot-group-product.
            if let Some(kira) = w.agents.agents.iter_mut().find(|a| a.id == "bot-kira") {
                kira.messages.push(AgentMessage {
                    id: "m-kira-hot".into(),
                    sender: AgentMessageSender::Owner,
                    text: "Ping".into(),
                    at: mh_fixtures::NOW_MS + 20_000,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: None,
                    agent_completion: None,
                    reply_to: None,
                });
            }
            // Make bot-group-product's only member bot-luma (removing bot-sol so product is older than kira).
            if let Some(product) = w
                .agents
                .groups
                .iter_mut()
                .find(|g| g.id == "bot-group-product")
            {
                product.members = vec!["bot-luma".into()];
                product.chief = Some("bot-luma".into());
            }
        });
    });

    let rect_of = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("{key} not found"))
            .rect
    };

    // Pinned top-3 grid: Mateo (most active) sits left of Sol, which sits left of Vera.
    let pin_mateo = rect_of("bots-v2-pin-bot-mateo");
    let pin_sol = rect_of("bots-v2-pin-bot-sol");
    let pin_vera = rect_of("bots-v2-pin-bot-vera");
    assert!(pin_mateo[0] < pin_sol[0], "{pin_mateo:?} vs {pin_sol:?}");
    assert!(pin_sol[0] < pin_vera[0], "{pin_sol:?} vs {pin_vera:?}");

    // Sidebar list: pinned group (bot-group-growth) stays above unpinned Kira (+20s),
    // which stays above unpinned Product (-2h).
    let row_growth = rect_of("bots-v2-group-bot-group-growth");
    let row_kira = rect_of("bots-v2-row-bot-kira");
    let row_product = rect_of("bots-v2-group-bot-group-product");
    assert!(
        row_growth[1] < row_kira[1],
        "{row_growth:?} vs {row_kira:?}"
    );
    assert!(
        row_kira[1] < row_product[1],
        "{row_kira:?} vs {row_product:?}"
    );

    // Nested group bots in Growth: supervisor Sol stays first, then newly active Mateo above Vera.
    let nested_sol = rect_of("bots-v2-group-bot-bot-group-growth-bot-sol");
    let nested_mateo = rect_of("bots-v2-group-bot-bot-group-growth-bot-mateo");
    let nested_vera = rect_of("bots-v2-group-bot-bot-group-growth-bot-vera");
    assert!(
        nested_sol[1] < nested_mateo[1],
        "{nested_sol:?} vs {nested_mateo:?}"
    );
    assert!(
        nested_mateo[1] < nested_vera[1],
        "{nested_mateo:?} vs {nested_vera:?}"
    );
}

#[test]
fn sidebar_order_cache_skips_recompute_on_streaming_deltas_and_scales_to_thirty_items() {
    use mh_protocol::Event;
    use mh_protocol::agents::{
        Agent, AgentAvatar, AgentMessage, AgentMessageSender, BotConfig, Event as AgentEvent,
        Status,
    };

    let mut rt = v2_runtime(|s| {
        s.edit_offline(|w| {
            for i in 0..30 {
                w.agents.agents.push(Agent {
                    id: format!("scale-bot-{i:02}"),
                    name: format!("Scale {i:02}"),
                    folder: "sonata".into(),
                    provider: "google".into(),
                    model: None,
                    effort: None,
                    task: String::new(),
                    status: Status::Done,
                    started_at: mh_fixtures::NOW_MS - ((30 - i) as i64) * 60_000,
                    finished_at: Some(mh_fixtures::NOW_MS - ((30 - i) as i64) * 60_000),
                    progress: None,
                    output: String::new(),
                    answer: String::new(),
                    approved: false,
                    parent: None,
                    avatar: AgentAvatar::default(),
                    inspector: None,
                    profile_id: None,
                    group: None,
                    activity: None,
                    plan: Vec::new(),
                    archived: false,
                    recovered: false,
                    messages: Vec::new(),
                    total_messages: 0,
                    has_more_messages: false,
                    tool_count: 0,
                    thinking_count: 0,
                    activity_rev: 0,
                    bot: Some(BotConfig {
                        role: "Helper".into(),
                        ..BotConfig::default()
                    }),
                });
            }
        });
    });

    let initial_recomputes = rt.state.panel.bots.sidebar_order_recomputes();
    assert!(initial_recomputes >= 1);

    // Repeated frames with no state change MUST NOT recompute order.
    for tick in 2..8 {
        rt.frame(tick as f64 * 0.05);
    }
    assert_eq!(
        rt.state.panel.bots.sidebar_order_recomputes(),
        initial_recomputes
    );

    // Simulate streaming token deltas (non-order events) with a bumped client revision:
    // sidebar order cache must stay hot with zero recomputes.
    let next_rev = rt.state.client.revision() + 1;
    rt.state.panel.bots.note_poll_events(
        &[Event::Agents(AgentEvent::AgentTextAppended {
            agent: "scale-bot-00".into(),
            id: "m-stream".into(),
            text: "token".into(),
        })],
        next_rev,
        false,
    );
    let _ = rt
        .state
        .panel
        .bots
        .sidebar_order(&rt.state.client.state().agents, next_rev);
    assert_eq!(
        rt.state.panel.bots.sidebar_order_recomputes(),
        initial_recomputes
    );

    // A Snapshot batched with a non-order streaming delta MUST still invalidate the cache.
    rt.state.panel.bots.note_poll_events(
        &[Event::Agents(AgentEvent::AgentTextAppended {
            agent: "scale-bot-00".into(),
            id: "m-stream".into(),
            text: "token-after-snapshot".into(),
        })],
        next_rev + 1,
        true,
    );
    let _ = rt
        .state
        .panel
        .bots
        .sidebar_order(&rt.state.client.state().agents, next_rev + 1);
    assert_eq!(
        rt.state.panel.bots.sidebar_order_recomputes(),
        initial_recomputes + 1
    );

    // A new message event DOES invalidate the cache and bubbles scale-bot-00 to the top.
    rt.state.edit_offline(|w| {
        if let Some(bot) = w.agents.agents.iter_mut().find(|a| a.id == "scale-bot-00") {
            bot.messages.push(AgentMessage {
                id: "m-fresh".into(),
                sender: AgentMessageSender::Agent,
                text: "Done".into(),
                at: mh_fixtures::NOW_MS + 50_000,
                attachments: Vec::new(),
                error: None,
                scheduled_run: None,
                agent_completion: None,
                reply_to: None,
            });
        }
    });
    let after_rev = rt.state.client.revision();
    let first_unpinned = rt
        .state
        .panel
        .bots
        .sidebar_order(&rt.state.client.state().agents, after_rev)
        .unpinned_items[0]
        .clone();
    assert_eq!(
        rt.state.panel.bots.sidebar_order_recomputes(),
        initial_recomputes + 2
    );
    assert_eq!(
        first_unpinned,
        mh_protocol::agents::BotListItem::Bot {
            id: "scale-bot-00".into()
        }
    );
}
