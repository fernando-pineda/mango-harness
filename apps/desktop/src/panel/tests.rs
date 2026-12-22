mod answer;
mod confirm;
mod enlarged;
mod options;

use std::collections::BTreeSet;
use std::path::Path;

use mh_i18n::Lang;
use mh_protocol::agents::{
    Agent, Command as AgentCommand, Event as AgentEvent, Inspector, State, Status,
};
use mh_protocol::browser::{
    Command as BrowserCommand, Controller, Event as BrowserEvent, Navigation,
};
use mh_protocol::{Command, Event};
use rune::{Env, Key};

use super::filter::StatusFilter;
use super::testing::{Harness, WINDOW};
use super::{diff, drawer, forget_confirmed, list, request, scenes};
use crate::app::{self, AppState, Drawer, JourneysView};
use crate::shell;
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
fn filter_menu_applies_a_status_and_the_footer_clears_it() {
    let mut ui = Harness::new(|_| ());
    assert_eq!(rows(&ui).len(), 10);
    ui.click(list::FILTER_KEY);
    ui.click("filter-active");
    assert!(!ui.state().panel.menu_open);
    assert_eq!(rows(&ui), ["milo", "sora", "beto", "nico"]);
    assert_eq!(ui.focused().as_deref(), Some(list::FILTER_KEY));
    ui.click("agents-clear");
    assert_eq!(rows(&ui).len(), 10);
}

#[test]
fn filter_menu_combines_status_and_provider() {
    let mut ui = Harness::new(|s| s.panel.filter.status = StatusFilter::Done);
    ui.click(list::FILTER_KEY);
    ui.click("filter-fireworks");
    assert_eq!(rows(&ui), ["paco", "kira"]);
}

#[test]
fn filter_menu_closes_with_escape_and_outside_press() {
    let mut ui = Harness::new(|_| ());
    ui.click(list::FILTER_KEY);
    ui.escape();
    assert!(!ui.state().panel.menu_open);
    ui.click(list::FILTER_KEY);
    assert!(ui.state().panel.menu_open);
    ui.click_at(200.0, 500.0);
    assert!(!ui.state().panel.menu_open);
}

#[test]
fn search_narrows_the_list_and_offers_a_way_back() {
    let mut ui = Harness::new(|_| ());
    ui.click("agents-search");
    ui.type_text("medstone");
    assert_eq!(rows(&ui), ["tito", "sora"]);
    ui.type_text("-nada");
    assert!(rows(&ui).is_empty());
    assert!(ui.labels().contains("No matches"));
    ui.click("agents-clear");
    assert_eq!(rows(&ui).len(), 10);
}

#[test]
fn subagents_expand_and_collapse_without_opening_the_drawer() {
    let mut ui = Harness::new(|_| ());
    assert!(!ui.shows(&list::row_key("duna")));
    ui.click("agent-subs-milo");
    assert!(ui.shows(&list::row_key("duna")) && ui.shows(&list::row_key("rolo")));
    assert!(!ui.shows(&list::row_key("vera")));
    assert_eq!(ui.state().nav.drawer, None);
    ui.click("agent-subs-milo");
    assert!(!ui.shows(&list::row_key("duna")));
}

#[test]
fn a_subagent_at_a_gate_is_found_and_opened() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            agent(&mut state.agents, "duna").status = Status::Gate;
        });
    });
    ui.click(list::FILTER_KEY);
    ui.click("filter-gate");
    assert!(ui.labels().contains("Gate (2)"));
    assert_eq!(rows(&ui), ["nori", "milo"]);
    ui.click(&list::row_key("duna"));
    assert_eq!(inspected(&ui), Some("duna"));
}

#[test]
fn the_search_field_keeps_the_focus_that_closed_the_menu() {
    let mut ui = Harness::new(|_| ());
    ui.click(list::FILTER_KEY);
    ui.click_at(960.0, 115.0);
    assert!(!ui.state().panel.menu_open);
    assert_eq!(ui.focused().as_deref(), Some("agents-search"));
}

#[test]
fn an_empty_workspace_explains_the_panel_and_locks_the_filter() {
    let mut ui = Harness::new(dismiss_everyone);
    assert!(ui.labels().contains("No agents deployed"));
    ui.click(list::FILTER_KEY);
    assert!(!ui.state().panel.menu_open);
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
    let inset = crate::ui::DRAWER_INSET;
    let ui = opened("brisa");
    let rect = |key: &str| {
        let mut every = ui.0.elements().into_iter();
        every.find(|e| e.key.as_deref() == Some(key)).unwrap().rect
    };
    let [x, y, w, h] = rect("drawer-layer");
    let [left, top, width, height] = rect("drawer");
    assert!((left + width - (x + w - inset)).abs() < 0.01);
    assert_eq!((top, height), (y + inset, h - 2.0 * inset));
}

#[test]
fn subagents_of_subagents_step_in_under_their_parent() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| agent(&mut state.agents, "vera").parent = Some("duna".into()));
    });
    ui.click("agent-subs-milo");
    let avatar = |id: &str| {
        let row = list::row_key(id);
        let elements = ui.0.elements();
        let row = elements.iter().find(|e| e.key.as_deref() == Some(&row));
        let inside = format!("{}/", row.unwrap().path);
        let first = elements.iter().find(|e| e.path.starts_with(&inside));
        first.unwrap().rect[0]
    };
    assert_eq!(avatar("vera") - avatar("duna"), 28.0);
    assert_eq!(avatar("rolo"), avatar("duna"));
}

#[test]
fn the_drawer_closes_with_escape_its_button_and_the_scrim() {
    let row = list::row_key("brisa");
    let mut ui = opened("brisa");
    assert_eq!(inspected(&ui), Some("brisa"));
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
    ui.click_at(600.0, 700.0);
    assert_eq!(inspected(&ui), Some("nori"));
}

#[test]
fn the_list_stays_usable_beside_an_open_drawer() {
    let mut ui = opened("brisa");
    ui.click(&list::row_key("nori"));
    assert_eq!(inspected(&ui), Some("nori"));
}

#[test]
fn the_drawer_leaves_when_its_agent_does() {
    let mut ui = opened("brisa");
    ui.receive(&Event::Agents(AgentEvent::AgentRemoved {
        id: "brisa".into(),
    }));
    assert!(!ui.shows("drawer"));
}

#[test]
fn open_pr_hands_the_url_to_the_system_browser() {
    let mut ui = opened("brisa");
    ui.click("drawer-open-pr");
    assert_eq!(
        ui.0.take_url_requests(),
        ["https://github.com/aspire/aspire-api/pull/219"]
    );
    assert_eq!(
        ui.state().toasts.last().map(|t| t.text.as_str()),
        Some("PR #219 opened in the browser")
    );
}

#[test]
fn approving_a_gate_sends_the_command_and_closes() {
    let mut ui = opened("nori");
    ui.click("drawer-approve");
    assert_eq!(
        ui.sent(),
        [Command::Agents(AgentCommand::ApproveGate {
            agent: "nori".into(),
            gate: Some("gate-rls-audit".into()),
        })]
    );
    assert_eq!(ui.state().nav.drawer, None);
    assert_eq!(
        ui.state().toasts.last().map(|t| t.text.as_str()),
        Some("Migration approved. Nori will apply the gate.")
    );
}

#[test]
fn requesting_changes_sends_the_note_to_the_agent() {
    let mut ui = opened("tito");
    ui.click(drawer::REQUEST_KEY);
    assert!(ui.shows("drawer-body") && ui.shows("request-float"));
    assert_eq!(ui.focused().as_deref(), Some(request::NOTE_KEY));
    ui.type_text("Añade una prueba para 390px");
    ui.click(request::SEND_KEY);
    assert_eq!(
        ui.sent(),
        [Command::Agents(AgentCommand::RequestChanges {
            agent: "tito".into(),
            gate: None,
            note: "Añade una prueba para 390px".into(),
        })]
    );
    assert_eq!(ui.state().nav.drawer, None);
    ui.update(forget_confirmed);
    assert!(ui.state().panel.drafts.is_empty());
}

#[test]
fn an_empty_change_request_is_not_sent() {
    let mut ui = opened("nori");
    ui.click(drawer::REQUEST_KEY);
    ui.type_text("   ");
    ui.click(request::SEND_KEY);
    assert!(ui.sent().is_empty());
    assert!(ui.shows("request-float"));
}

fn replace_gate(ui: &mut Harness, id: &str) {
    let mut nori = ui.state().client.state().agents.agents[2].clone();
    if let Some(Inspector::Gate(gate)) = &mut nori.inspector {
        gate.id = id.into();
    }
    ui.receive(&Event::Agents(AgentEvent::AgentUpserted(Box::new(nori))));
}

#[test]
fn a_note_never_answers_a_gate_that_opened_later() {
    let mut ui = opened("nori");
    ui.click(drawer::REQUEST_KEY);
    ui.type_text("Falta DELETE");
    replace_gate(&mut ui, "gate-2");
    assert!(ui.labels().contains("The gate changed"));
    ui.press(Key::Enter);
    assert!(ui.sent().is_empty());
    ui.click("request-cancel");
    ui.click(drawer::REQUEST_KEY);
    ui.click(request::SEND_KEY);
    assert_eq!(
        ui.sent(),
        [Command::Agents(AgentCommand::RequestChanges {
            agent: "nori".into(),
            gate: Some("gate-2".into()),
            note: "Falta DELETE".into(),
        })]
    );
}

fn kept_in(folder: &Path) -> Harness {
    let mut rt = crate::app_with(AppState::demo()).headless_runtime(WINDOW, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, tx| shell::open(s, folder, tx));
    rt.frame(1.0);
    Harness(rt)
}

fn write_to_nori(folder: &Path, note: &str) -> Harness {
    let mut ui = kept_in(folder);
    ui.click(&list::row_key("nori"));
    ui.click(drawer::REQUEST_KEY);
    ui.type_text(note);
    ui
}

fn open_note(ui: &mut Harness) {
    ui.click(&list::row_key("nori"));
    ui.click(drawer::REQUEST_KEY);
}

#[test]
fn a_change_request_comes_back_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    drop(write_to_nori(dir.path(), "Falta DELETE"));

    let mut ui = kept_in(dir.path());
    open_note(&mut ui);
    ui.type_text(" y pruebas");
    ui.0.click(request::SEND_KEY);
    ui.0.frame(0.0);
    assert!(!dir.path().join("draft.json").exists());
    assert_eq!(
        ui.sent(),
        [Command::Agents(AgentCommand::RequestChanges {
            agent: "nori".into(),
            gate: Some("gate-rls-audit".into()),
            note: "Falta DELETE y pruebas".into(),
        })]
    );
}

#[test]
fn a_restored_note_warns_that_its_gate_changed() {
    let dir = tempfile::tempdir().unwrap();
    drop(write_to_nori(dir.path(), "Falta DELETE"));

    let mut ui = kept_in(dir.path());
    replace_gate(&mut ui, "gate-2");
    open_note(&mut ui);
    assert!(ui.labels().contains("The gate changed"));
    ui.press(Key::Enter);
    assert!(ui.sent().is_empty());
    ui.click("request-cancel");
    ui.click(drawer::REQUEST_KEY);
    assert!(!ui.labels().contains("The gate changed"));
    ui.press(Key::Enter);
    assert_eq!(ui.sent().len(), 1);
}

#[test]
fn only_written_notes_of_existing_agents_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("draft.json");
    let mut ui = write_to_nori(dir.path(), "  ");
    assert!(!file.exists());
    ui.type_text("Falta DELETE");
    assert!(file.exists());
    ui.update(dismiss_everyone);
    assert!(!file.exists());
}

#[test]
fn a_note_waits_for_the_first_snapshot_to_look_for_its_agent() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("draft.json");
    let mut ui = write_to_nori(dir.path(), "Falta DELETE");
    ui.update(|s| {
        s.ready = false;
        dismiss_everyone(s);
    });
    assert!(file.exists());
}

#[test]
fn a_long_warning_of_a_gate_is_read_whole() {
    let ui = opened("nori");
    let elements = ui.0.elements();
    let warning = elements.iter().find(|e| {
        let text = e.text.as_deref();
        text.is_some_and(|text| text.starts_with("audit_exports no tiene"))
    });
    let [x, _, w, h] = warning.unwrap().rect;
    let drawer = elements.iter().find(|e| e.key.as_deref() == Some("drawer"));
    let [left, _, width, _] = drawer.unwrap().rect;
    assert!(x + w <= left + width - 28.0, "{x} + {w}");
    assert!(h >= 32.0, "{h}");
}

#[test]
fn a_gate_without_files_is_not_called_a_migration() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            if let Some(Inspector::Gate(gate)) = &mut agent(&mut state.agents, "nori").inspector {
                gate.files.clear();
            }
        });
    });
    ui.click(&list::row_key("nori"));
    assert!(ui.labels().contains("0 files"));
    ui.click("drawer-approve");
    assert_eq!(
        ui.state().toasts.last().map(|t| t.text.as_str()),
        Some("Gate approved. Nori can continue.")
    );
}

#[test]
fn dragging_a_diff_shows_the_rest_of_its_long_lines() {
    let mut path = String::new();
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            if let Some(Inspector::Gate(gate)) = &mut agent(&mut state.agents, "nori").inspector {
                gate.files[0].lines[0].text = "a long line ".repeat(20);
                path.clone_from(&gate.files[0].path);
            }
        });
    });
    ui.click(&list::row_key("nori"));
    let lines = diff::lines_key(&path);
    assert_eq!(ui.scrolled(&lines), 0.0);
    ui.drag_left(700.0, 320.0, 200.0);
    assert!(ui.scrolled(&lines) > 150.0);
    assert_eq!(inspected(&ui), Some("nori"));
}

#[test]
fn a_cut_gate_diff_says_so() {
    let mut ui = opened("nori");
    assert!(!ui.labels().contains("Truncated diff"));
    ui.receive(&Event::Agents(AgentEvent::AgentUpserted(Box::new({
        let mut nori = ui.state().client.state().agents.agents[2].clone();
        if let Some(Inspector::Gate(gate)) = &mut nori.inspector {
            gate.files[0].lines.truncate(5);
        }
        nori
    }))));
    assert!(ui.labels().contains("Truncated diff"));
}

#[test]
fn evidence_without_a_pr_keeps_its_notes() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            if let Some(Inspector::Visual(shots)) = &mut agent(&mut state.agents, "tito").inspector
            {
                shots.pr = None;
                shots.files_changed = 0;
                shots.checks_passed = 0;
                shots.checks_total = 0;
            }
        });
    });
    ui.click(&list::row_key("tito"));
    let labels = ui.labels();
    assert!(labels.contains("sin overflow horizontal"));
    assert!(!labels.contains("0 files") && !labels.contains("checks"));
}

#[test]
fn tab_never_reaches_what_journeys_cover() {
    const REACHABLE: [&str; 3] = ["topbar-", "usage-", "journey"];
    for behind in [scenes::filtered_active, scenes::agent_gate_drawer] {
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
fn return_sends_the_change_request() {
    let mut ui = opened("nori");
    ui.click(drawer::REQUEST_KEY);
    ui.type_text("Falta DELETE");
    ui.press(Key::Enter);
    assert_eq!(ui.sent().len(), 1);
}

#[test]
fn escape_leaves_the_composer_first_and_keeps_the_draft() {
    let mut ui = opened("nori");
    ui.click(drawer::REQUEST_KEY);
    ui.type_text("Falta DELETE");
    ui.escape();
    assert_eq!(inspected(&ui), Some("nori"));
    assert_eq!(ui.focused().as_deref(), Some(drawer::REQUEST_KEY));
    ui.click(drawer::REQUEST_KEY);
    assert_eq!(ui.state().panel.drafts["nori"].note.text, "Falta DELETE");
    ui.click("request-cancel");
    ui.escape();
    assert_eq!(ui.state().nav.drawer, None);
}

#[test]
fn the_thumbnail_opens_the_browser_and_escape_closes_it() {
    let mut ui = Harness::new(|_| ());
    ui.click(&list::browser_key("nico"));
    assert_eq!(ui.state().nav.browser.as_deref(), Some("nico"));
    assert_eq!(ui.state().nav.drawer, None);
    assert!(ui.labels().contains("Nico is using the browser"));
    ui.escape();
    assert_eq!(ui.state().nav.browser, None);
    assert!(ui.sent().is_empty());
}

#[test]
fn the_thumbnail_follows_the_open_session() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| agent(&mut state.agents, "nico").browser_active = false);
    });
    let thumbnail = list::browser_key("nico");
    ui.click(&thumbnail);
    assert_eq!(ui.state().nav.browser.as_deref(), Some("nico"));
    ui.escape();
    assert!(ui.shows(&thumbnail));
    ui.receive(&Event::Browser(BrowserEvent::SessionClosed {
        agent: "nico".into(),
    }));
    assert!(!ui.shows(&thumbnail));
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
    let mut ui = Harness::new(scenes::filter_open);
    assert!(ui.labels().contains("Clear filters"));
    ui.update(|s| {
        s.edit_offline(|state| state.settings.general.language = Lang::Es.code().into());
    });
    assert!(ui.labels().contains("Limpiar filtros"));
}
