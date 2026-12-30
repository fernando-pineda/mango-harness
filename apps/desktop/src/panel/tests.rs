mod bots;
mod bots_v2;
mod chat;
mod groups;
mod options;
mod perf;

use std::collections::BTreeSet;

use mh_i18n::Lang;
use mh_protocol::agents::{Agent, Command as AgentCommand, Event as AgentEvent, State, Status};
use mh_protocol::browser::{
    Command as BrowserCommand, Controller, Event as BrowserEvent, Navigation,
};
use mh_protocol::{Command, Event};
use rune::Key;

use super::testing::{Harness, WINDOW};
use super::{drawer, list, scenes};
use crate::app::{AppState, Drawer, JourneysView};
use crate::theme::TOPBAR_H;

fn opened(agent: &str) -> Harness {
    let mut ui = Harness::new(|_| ());
    ui.click(&list::row_key(agent));
    ui
}

fn inspected(ui: &Harness) -> Option<&str> {
    match &ui.state().nav.drawer {
        Some(Drawer::Inspector(agent)) => Some(agent),
        _ => None,
    }
}

fn rows(ui: &Harness) -> Vec<&str> {
    [
        "tito", "brisa", "nori", "milo", "sora", "paco", "kira", "beto", "luma", "nico",
    ]
    .into_iter()
    .filter(|agent| ui.shows(&list::row_key(agent)))
    .collect()
}

fn agent<'a>(state: &'a mut State, id: &str) -> &'a mut Agent {
    state.agents.iter_mut().find(|a| a.id == id).unwrap()
}

fn dismiss_everyone(s: &mut AppState) {
    s.edit_offline(|state| state.agents = State::default());
}

#[test]
fn finished_agents_stay_in_the_active_panel_and_archived_ones_can_be_recovered() {
    let mut ui = Harness::new(|_| ());
    assert_eq!(rows(&ui), ["nori", "milo", "sora", "beto", "nico"]);
    assert!(!ui.shows("agents-filter"));
    assert!(!ui.shows("agents-new-group"));
    assert!(ui.shows("agents-search"));

    ui.update(|s| {
        s.edit_offline(|state| {
            let paco = agent(&mut state.agents, "paco");
            paco.archived = false;
            paco.recovered = false;
            let tito = agent(&mut state.agents, "tito");
            tito.archived = true;
            tito.recovered = true;
        });
    });
    assert!(ui.shows(&list::row_key("paco")));
    assert!(ui.shows(&list::row_key("tito")));

    ui.click("agents-search");
    ui.type_text("android");
    assert_eq!(rows(&ui), ["milo"]);
    ui.click("agents-search-clear");
    assert!(ui.shows(&list::row_key("nori")));

    ui.click("agents-search");
    ui.type_text("no-matching-agent-xyz");
    assert!(ui.shows("agents-no-matches"));
    ui.click("agents-search-clear-empty");
    assert!(ui.shows(&list::row_key("milo")));
}

#[test]
fn root_agents_show_status_ring_and_provider_without_activity_row_or_folder() {
    use mh_protocol::chat::{ActivityKind, ChiefActivity};

    let ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let milo = agent(&mut state.agents, "milo");
            milo.status = Status::Running;
            milo.activity = Some(ChiefActivity {
                kind: ActivityKind::Editing,
                target: Some("auth.rs".into()),
            });

            let sora = agent(&mut state.agents, "sora");
            sora.status = Status::Planning;
            sora.activity = None;

            let nori = agent(&mut state.agents, "nori");
            nori.status = Status::Gate;
            nori.activity = Some(ChiefActivity {
                kind: ActivityKind::Running,
                target: Some("cargo test".into()),
            });

            let tito = agent(&mut state.agents, "tito");
            tito.archived = false;
            tito.status = Status::Done;
        });
    });

    assert!(!ui.shows("agent-activity-milo"));
    assert!(!ui.shows("agent-activity-sora"));
    assert!(!ui.shows("agent-activity-nori"));
    assert!(ui.shows("agent-status-ring-milo"));
    assert!(ui.shows("agent-status-ring-sora"));
    assert!(ui.shows("agent-status-ring-nori"));
    assert!(ui.shows("agent-status-ring-tito"));

    let heading_texts: Vec<String> =
        ui.0.elements()
            .into_iter()
            .filter(|e| e.path.contains("/agents-title-row/"))
            .filter_map(|e| e.text)
            .collect();
    assert!(
        heading_texts.iter().any(|t| t == "Agents"),
        "{heading_texts:?}"
    );

    let milo_texts: Vec<String> =
        ui.0.elements()
            .into_iter()
            .filter(|e| e.path.contains("/agent-row-milo/"))
            .filter_map(|e| e.text)
            .collect();
    let milo_provider = ui
        .state()
        .client
        .state()
        .agents
        .agents
        .iter()
        .find(|a| a.id == "milo")
        .unwrap();
    let expected_provider = crate::ui::provider_label(&milo_provider.provider);
    assert!(
        milo_texts.iter().any(|t| t == &expected_provider),
        "{expected_provider}: {milo_texts:?}"
    );
    assert!(
        !milo_texts.iter().any(|t| t == &milo_provider.folder),
        "folder should not show in agents list row: {milo_texts:?}"
    );
}

#[test]
fn subagents_never_appear_in_the_sidebar_even_when_spawned_dynamically() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let duna = agent(&mut state.agents, "duna");
            duna.status = Status::Running;
            duna.activity = Some(mh_protocol::chat::ChiefActivity {
                kind: mh_protocol::chat::ActivityKind::Reading,
                target: Some("build.gradle".into()),
            });
            agent(&mut state.agents, "vera").parent = Some("duna".into());
        });
    });

    for sub in ["duna", "rolo", "vera"] {
        assert!(!ui.shows(&list::row_key(sub)), "{sub} should not render");
    }
    assert!(!ui.shows("agent-subs-milo"));
    assert!(!ui.shows("agent-subs-sora"));
    assert!(!ui.shows("agent-children-milo"));
    assert!(!ui.shows("agent-children-sora"));

    let mut spawned = ui
        .state()
        .client
        .state()
        .agents
        .agents
        .iter()
        .find(|a| a.id == "duna")
        .unwrap()
        .clone();
    spawned.id = "pipo-reviewer".into();
    spawned.name = "Pipo · Code Reviewer".into();
    spawned.task = "Review sidebar diff".into();
    spawned.parent = Some("milo".into());
    spawned.status = Status::Running;
    ui.receive(&Event::Agents(AgentEvent::AgentUpserted(Box::new(spawned))));

    assert!(
        ui.state()
            .client
            .state()
            .agents
            .agents
            .iter()
            .any(|a| a.id == "pipo-reviewer")
    );
    assert!(!ui.shows(&list::row_key("pipo-reviewer")));
    assert!(!ui.shows("agent-subs-milo"));
    assert!(!ui.shows("agent-children-milo"));

    let pane_texts: Vec<String> =
        ui.0.elements()
            .into_iter()
            .filter(|e| e.path.contains("/agents-pane/"))
            .flat_map(|e| [e.text, e.label])
            .flatten()
            .collect();
    assert!(
        !pane_texts.iter().any(|t| {
            t.contains(" sub")
                || t.contains("Pipo")
                || t.contains("Duna")
                || t.contains("Rolo")
                || t.contains("Vera")
        }),
        "unexpected subagent text in sidebar: {pane_texts:?}"
    );

    // Searching by a subagent name does not pull its parent into results.
    ui.click("agents-search");
    ui.type_text("pipo-reviewer");
    assert!(ui.shows("agents-no-matches"));
    ui.click("agents-search-clear-empty");

    // Even an orphaned subagent whose parent is absent stays out of the sidebar.
    ui.update(|s| {
        s.edit_offline(|state| {
            state.agents.agents.retain(|a| a.id != "milo");
        });
    });
    assert!(!ui.shows(&list::row_key("duna")));
    assert!(!ui.shows(&list::row_key("pipo-reviewer")));
}

#[test]
fn inline_stop_and_close_buttons_act_without_opening_the_drawer() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let tito = agent(&mut state.agents, "tito");
            tito.archived = false;
            let beto = agent(&mut state.agents, "beto");
            beto.status = Status::Failed;
            beto.archived = false;
        });
    });
    assert!(ui.shows("agent-stop-milo"));
    assert!(!ui.shows("agent-close-milo"));
    assert!(ui.shows("agent-close-tito"));
    assert!(!ui.shows("agent-stop-tito"));
    assert!(ui.shows("agent-close-beto"));
    assert!(!ui.shows("agent-stop-nori"));
    assert!(!ui.shows("agent-close-nori"));

    ui.click("agent-stop-milo");
    assert_eq!(inspected(&ui), None);
    assert_eq!(
        ui.sent(),
        [Command::Agents(AgentCommand::Stop {
            agent: "milo".into()
        })]
    );

    ui.click("agent-close-tito");
    assert_eq!(inspected(&ui), None);
    assert_eq!(
        ui.sent(),
        [
            Command::Agents(AgentCommand::Stop {
                agent: "milo".into()
            }),
            Command::Agents(AgentCommand::Dismiss {
                agent: "tito".into()
            }),
        ]
    );
    assert_eq!(
        ui.state().toasts.last().map(|t| t.text.as_str()),
        Some("Removing Tito. Its branch stays.")
    );

    ui.update(|s| {
        s.edit_offline(|state| state.settings.general.language = Lang::Es.code().into());
    });
    assert!(ui.labels().contains("Detener a Milo"));
    assert!(ui.labels().contains("Cerrar a Tito"));
}

#[test]
fn an_empty_workspace_explains_the_panel() {
    let ui = Harness::new(dismiss_everyone);
    assert!(ui.labels().contains("No agents deployed"));
}

#[test]
fn an_empty_panel_stays_quiet_until_the_workspace_arrives() {
    let mut ui = Harness::new(|s| {
        dismiss_everyone(s);
        s.ready = false;
    });
    assert!(!ui.labels().contains("No agents deployed"));
    assert!(ui.shows("agents-loading"));
    ui.update(|s| s.startup_notice = Some("Connecting".into()));
    assert!(!ui.shows("agents-loading"));
    ui.update(|s| s.ready = true);
    assert!(ui.labels().contains("No agents deployed"));
}

#[test]
fn the_drawer_keeps_its_inset_on_every_side() {
    let ui = opened("milo");
    let rect = |key: &str| {
        let mut every = ui.0.elements().into_iter();
        every.find(|e| e.key.as_deref() == Some(key)).unwrap().rect
    };
    let [sx, sy, sw, sh] = rect("joined-surface");
    let [left, top, width, height] = rect("drawer");
    let [px, _, pw, _] = rect("agents-pane");
    assert!((sx + sw - (WINDOW.0 - 12.0)).abs() < 0.5);
    assert!((sy + sh - (WINDOW.1 - 12.0)).abs() < 0.5);
    assert!((left - sx).abs() < 0.5);
    assert!((left + width - px).abs() < 0.5);
    assert!((px + pw - (sx + sw)).abs() < 0.5);
    assert!((top - sy).abs() < 0.5 && (height - sh).abs() < 0.5);
}

#[test]
fn the_drawer_closes_with_escape_its_button_and_the_scrim() {
    let row = list::row_key("milo");
    let mut ui = opened("milo");
    assert_eq!(inspected(&ui), Some("milo"));
    assert_eq!(ui.focused().as_deref(), Some(drawer::CLOSE_KEY));
    ui.escape();
    assert_eq!(ui.state().nav.drawer, None);
    assert_eq!(ui.focused(), Some(row.clone()));

    ui.click(&row);
    ui.click(drawer::CLOSE_KEY);
    assert_eq!(ui.state().nav.drawer, None);

    ui.click(&row);
    ui.click_at(100.0, TOPBAR_H + 300.0);
    assert_eq!(ui.state().nav.drawer, None);
}

#[test]
fn a_press_on_empty_drawer_space_keeps_it_open() {
    let mut ui = opened("nori");
    let [dx, dy, dw, dh] =
        ui.0.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("drawer"))
            .unwrap()
            .rect;
    ui.click_at(dx + dw * 0.5, dy + dh * 0.5);
    assert_eq!(inspected(&ui), Some("nori"));
}

#[test]
fn pressing_or_focusing_chief_composer_keeps_deployed_agent_chat_open() {
    use crate::shell::composer;
    use mh_protocol::chat::Command as ChatCommand;

    let mut ui = opened("nori");
    assert_eq!(inspected(&ui), Some("nori"));
    assert!(ui.shows("drawer"));

    // The Chief composer wrapper keeps a non-button group role for accessibility.
    let area =
        ui.0.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(composer::COMPOSER_AREA))
            .expect("chief-composer-area");
    assert_eq!(area.role, "group");

    // Programmatic focus on the Chief composer keeps the agent drawer open.
    ui.0.update(|_, tx| tx.focus(composer::COMPOSER, false));
    ui.0.frame(1.0);
    assert_eq!(inspected(&ui), Some("nori"));
    assert_eq!(ui.focused().as_deref(), Some(composer::COMPOSER));

    // Clicking the Chief composer input keeps the agent drawer open and focuses the input.
    ui.click(composer::COMPOSER);
    assert_eq!(inspected(&ui), Some("nori"));
    assert!(ui.shows("drawer"));
    assert_eq!(ui.focused().as_deref(), Some(composer::COMPOSER));

    // Typing and sending from the Chief composer keeps the agent drawer open.
    ui.type_text("Keep Nori open");
    ui.click(composer::COMPOSER_SEND);
    assert_eq!(inspected(&ui), Some("nori"));
    assert!(ui.shows("drawer"));
    assert_eq!(ui.focused().as_deref(), Some(composer::COMPOSER));
    assert!(ui.sent().iter().any(|cmd| matches!(
        cmd,
        Command::Chat(ChatCommand::Send { text, .. }) if text == "Keep Nori open"
    )));

    // Clicking non-interactive padding inside the Chief composer card keeps both drawer and focus.
    let [cx, cy, cw, ch] =
        ui.0.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(composer::COMPOSER_BOX))
            .unwrap()
            .rect;
    ui.click_at(cx + cw * 0.5, cy + ch - 4.0);
    assert_eq!(inspected(&ui), Some("nori"));
    assert!(ui.shows("drawer"));
    assert_eq!(ui.focused().as_deref(), Some(composer::COMPOSER));

    // Opening, interacting with, and closing the Chief provider picker keeps the drawer open.
    ui.click(composer::PROVIDER_TRIGGER);
    assert!(ui.shows(composer::PROVIDER_MENU));
    assert_eq!(inspected(&ui), Some("nori"));
    ui.click(composer::MODEL_SEARCH);
    assert!(ui.shows(composer::PROVIDER_MENU));
    assert_eq!(inspected(&ui), Some("nori"));
    ui.click(composer::PROVIDER_TRIGGER);
    assert!(!ui.shows(composer::PROVIDER_MENU));
    assert_eq!(inspected(&ui), Some("nori"));
    ui.click(composer::COMPOSER);
    assert_eq!(inspected(&ui), Some("nori"));
    assert_eq!(ui.focused().as_deref(), Some(composer::COMPOSER));

    // Clicking a Chief message's Reply action focuses Chief's composer without closing the drawer.
    let (mx, my) = ui.0.find("msg-m5").expect("msg-m5");
    ui.0.pointer_move(mx, my);
    ui.0.frame(1.0);
    assert!(ui.shows("msg-m5-reply"));
    ui.click("msg-m5-reply");
    assert_eq!(inspected(&ui), Some("nori"));
    assert!(ui.shows("reply-strip"));
    assert_eq!(ui.focused().as_deref(), Some(composer::COMPOSER));
    ui.click("reply-close");
    assert_eq!(inspected(&ui), Some("nori"));

    // Clicking a routed agent chip in Chief chat switches smoothly to that agent.
    assert!(ui.shows("route-m4-milo"));
    ui.click("route-m4-milo");
    assert_eq!(inspected(&ui), Some("milo"));

    // Clicking the Chief chat backdrop outside the composer still dismisses the drawer.
    ui.click_at(100.0, TOPBAR_H + 300.0);
    assert_eq!(inspected(&ui), None);
}

#[test]
fn the_list_stays_usable_beside_an_open_drawer() {
    let mut ui = opened("milo");
    ui.click(&list::row_key("nori"));
    assert_eq!(inspected(&ui), Some("nori"));
}

#[test]
fn the_drawer_leaves_when_its_agent_does() {
    let mut ui = opened("milo");
    ui.receive(&Event::Agents(AgentEvent::AgentRemoved {
        id: "milo".into(),
    }));
    assert!(!ui.shows("drawer"));
}

#[test]
fn bot_groups_live_in_the_bots_tab_and_open_a_bot_group_chat() {
    let mut ui = Harness::new(|s| {
        s.nav.panel_open = true;
        s.panel.bots.tab = crate::panel::bots::PanelTab::Bots;
    });
    assert!(!ui.shows("group-row-release-crew"));
    assert!(ui.shows("bot-group-row-bot-group-growth"));
    ui.click("bot-group-row-bot-group-growth");
    assert!(ui.shows("group-composer-input"));
    ui.click("group-composer-input");
    ui.type_text("Deploy listo");
    ui.click("group-composer-send");
    assert_eq!(
        ui.sent(),
        [Command::Agents(AgentCommand::SendGroupMessage {
            group: "bot-group-growth".into(),
            text: "Deploy listo".into(),
            attachments: Vec::new(),
            reply_to: None,
        })]
    );
}

#[test]
fn tab_never_reaches_what_journeys_cover() {
    const REACHABLE: [&str; 3] = ["topbar-", "usage-", "journey"];
    for behind in [scenes::bot_group_chat, scenes::agent_gate_drawer] {
        let mut ui = Harness::new(|s| {
            behind(s);
            s.nav.journeys = Some(JourneysView::List);
        });
        let mut reached = BTreeSet::new();
        for _ in 0..40 {
            ui.press(Key::Tab);
            reached.extend(ui.focused());
        }
        assert!(reached.contains("journeys-search"));
        reached.retain(|key| !REACHABLE.iter().any(|prefix| key.starts_with(prefix)));
        assert!(reached.is_empty(), "{reached:?}");
    }
}

#[test]
fn the_browser_button_lives_inside_the_agent_chat_header() {
    let mut ui = Harness::new(|_| ());
    let browser_btn = list::browser_key("nico");
    assert!(!ui.shows(&browser_btn));
    ui.click(&list::row_key("nico"));
    assert!(ui.shows(&browser_btn));
    ui.click(&browser_btn);
    assert_eq!(ui.state().nav.browser.as_deref(), Some("nico"));
    assert_eq!(ui.state().nav.drawer, None);
    assert!(ui.labels().contains("Nico is using the browser"));
    ui.escape();
    assert_eq!(ui.state().nav.browser, None);
    assert!(ui.sent().is_empty());
}

#[test]
fn the_browser_button_follows_the_open_session() {
    let mut ui = Harness::new(|_| ());
    let browser_btn = list::browser_key("nico");
    ui.click(&list::row_key("nico"));
    ui.click(&browser_btn);
    assert_eq!(ui.state().nav.browser.as_deref(), Some("nico"));
    ui.escape();
    ui.click(&list::row_key("nico"));
    assert!(ui.shows(&browser_btn));
    ui.receive(&Event::Browser(BrowserEvent::SessionClosed {
        agent: "nico".into(),
    }));
    assert!(!ui.shows(&browser_btn));
}

fn take() -> Command {
    Command::Browser(BrowserCommand::TakeControl {
        agent: "nico".into(),
    })
}

fn release() -> Command {
    Command::Browser(BrowserCommand::ReleaseControl {
        agent: "nico".into(),
    })
}

fn owner_controls(ui: &mut Harness) {
    let mut session = ui.state().client.state().browser.sessions[0].clone();
    session.controller = Controller::Owner;
    ui.receive(&Event::Browser(BrowserEvent::SessionUpserted(session)));
}

#[test]
fn the_control_button_follows_the_session() {
    let mut ui = Harness::new(scenes::browser_fullscreen);
    ui.click("browser-control");
    assert_eq!(ui.sent(), [take()]);
    assert!(ui.labels().contains("Take control"));
    owner_controls(&mut ui);
    assert!(ui.labels().contains("You have control"));
    ui.click("browser-control");
    assert_eq!(ui.sent(), [release()]);
    ui.click("browser-close");
    assert_eq!(ui.sent(), [release()]);
}

#[test]
fn closing_the_browser_returns_the_control_this_window_took() {
    let mut ui = Harness::new(scenes::browser_fullscreen);
    ui.click("browser-control");
    ui.escape();
    assert_eq!(ui.sent(), [take(), release()]);
}

#[test]
fn closing_the_browser_leaves_control_held_on_another_device() {
    let mut ui = Harness::new(scenes::browser_fullscreen);
    owner_controls(&mut ui);
    ui.escape();
    assert!(ui.sent().is_empty());
}

#[test]
fn only_the_owner_in_control_navigates() {
    const BUTTONS: [&str; 3] = ["browser-back", "browser-forward", "browser-reload"];
    let mut ui = Harness::new(scenes::browser_fullscreen);
    for key in BUTTONS {
        ui.click(key);
    }
    assert!(ui.sent().is_empty());
    owner_controls(&mut ui);
    for key in BUTTONS {
        ui.click(key);
    }
    let sent = [Navigation::Back, Navigation::Forward, Navigation::Reload].map(|action| {
        Command::Browser(BrowserCommand::Navigate {
            agent: "nico".into(),
            action,
        })
    });
    assert_eq!(ui.sent(), sent);
}

#[test]
fn only_a_secure_page_shows_the_padlock() {
    let mut ui = Harness::new(scenes::browser_fullscreen);
    assert!(ui.shows("browser-secure"));
    let mut session = ui.state().client.state().browser.sessions[0].clone();
    session.url = "http://127.0.0.1:5173/".into();
    ui.receive(&Event::Browser(BrowserEvent::SessionUpserted(session)));
    assert!(!ui.shows("browser-secure"));
}

#[test]
fn a_closed_session_cannot_be_controlled() {
    let mut ui = Harness::new(scenes::browser_fullscreen);
    ui.receive(&Event::Browser(BrowserEvent::SessionClosed {
        agent: "nico".into(),
    }));
    ui.click("browser-control");
    assert!(ui.sent().is_empty());
    assert!(ui.labels().contains("browser is closed"));
}

#[test]
fn the_browser_covers_the_whole_window() {
    let ui = Harness::new(scenes::browser_fullscreen);
    let (x, y) = ui.0.find("browser-screen").unwrap();
    assert_eq!((x, y), (WINDOW.0 / 2.0, WINDOW.1 / 2.0));
}

#[test]
fn a_new_language_applies_at_once() {
    let mut ui = Harness::new(|s| {
        s.nav.panel_open = true;
        s.panel.bots.tab = crate::panel::bots::PanelTab::Bots;
        crate::panel::bots::open_new_group_modal(s);
    });
    assert!(ui.labels().contains("Group rules"));
    ui.update(|s| {
        s.edit_offline(|state| state.settings.general.language = Lang::Es.code().into());
    });
    assert!(ui.labels().contains("Reglas del grupo"));
}

#[test]
fn seamless_agent_chat_hides_header_effort_and_floats_progress_popover() {
    let mut ui = Harness::new(scenes::seamless_agent_chat);
    let progress_key = drawer::progress_trigger_key("nori");
    assert!(!ui.shows("drawer-effort"));
    assert!(ui.shows("agent-composer-provider"));
    assert!(ui.shows(&progress_key));
    assert!(!ui.shows("agent-progress-popover"));
    let messages_before =
        ui.0.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("drawer-body"))
            .unwrap()
            .rect;

    ui.click(&progress_key);
    assert!(ui.shows("agent-progress-popover"));
    let messages_after =
        ui.0.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("drawer-body"))
            .unwrap()
            .rect;
    assert_eq!(messages_before, messages_after);
}

#[test]
fn sidebar_progress_popover_opens_and_minimizes() {
    let mut ui = Harness::new(scenes::seamless_home_fullscreen);
    assert!(!ui.shows("sidebar-progress-popover"));
    ui.click("agent-progress-milo");
    assert!(ui.shows("sidebar-progress-popover"));
    ui.click("progress-popover-minimize");
    assert!(!ui.shows("sidebar-progress-popover"));
}

#[test]
fn chief_no_task_list_shows_stop_and_steer_send_together() {
    let ui = Harness::new(scenes::seamless_chief_no_task_list);
    assert!(ui.shows("composer-stop"));
    assert!(ui.shows("composer-send"));
    assert!(ui.shows("chief-working"));
}

#[test]
fn agent_progress_hides_without_plan_steps_and_shows_only_real_plan() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let milo = agent(&mut state.agents, "milo");
            milo.plan.clear();
            milo.activity = Some(mh_protocol::chat::ChiefActivity {
                kind: mh_protocol::chat::ActivityKind::Reading,
                target: Some("progress.rs".into()),
            });
        });
    });
    // Milo has subagents and live activity, but no real plan steps -> no progress pill.
    assert!(!ui.shows("agent-progress-milo"));
    assert!(!ui.shows("agent-activity-milo"));
    assert!(ui.shows("agent-status-ring-milo"));

    ui.update(|s| {
        s.edit_offline(|state| {
            let milo = agent(&mut state.agents, "milo");
            milo.plan = vec![
                mh_protocol::agents::PlanStep {
                    title: "Inspect ACP parser".into(),
                    status: mh_protocol::agents::PlanStepStatus::Completed,
                },
                mh_protocol::agents::PlanStep {
                    title: "Fix progress pill".into(),
                    status: mh_protocol::agents::PlanStepStatus::InProgress,
                },
            ];
        });
    });
    assert!(ui.shows("agent-progress-milo"));
    ui.click("agent-progress-milo");
    assert!(ui.shows("sidebar-progress-popover"));
    let popover_texts: Vec<String> =
        ui.0.elements()
            .into_iter()
            .filter(|e| e.path.contains("/sidebar-progress-popover/"))
            .filter_map(|e| e.text)
            .collect();
    assert!(popover_texts.iter().any(|t| t == "Inspect ACP parser"));
    assert!(popover_texts.iter().any(|t| t == "Fix progress pill"));
    assert!(!popover_texts.iter().any(|t| t.contains("Duna")));
    assert!(!popover_texts.iter().any(|t| t.contains("reading")));
}
