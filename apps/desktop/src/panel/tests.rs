mod chat;
mod groups;
mod options;

use std::collections::BTreeSet;

use mh_i18n::Lang;
use mh_protocol::agents::{Agent, Command as AgentCommand, Event as AgentEvent, State, Status};
use mh_protocol::browser::{
    Command as BrowserCommand, Controller, Event as BrowserEvent, Navigation,
};
use mh_protocol::{Command, Event};
use rune::Key;

use super::filter::StatusFilter;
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
fn groups_live_in_the_same_list_and_open_a_group_chat() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            state.agents.agents.clear();
        });
    });
    assert!(ui.shows("group-row-release-crew"));
    ui.click("group-row-release-crew");
    assert!(ui.shows("group-composer-input"));
    ui.click("group-composer-input");
    ui.type_text("Deploy listo");
    ui.click("group-composer-send");
    assert_eq!(
        ui.sent(),
        [Command::Agents(AgentCommand::SendGroupMessage {
            group: "release-crew".into(),
            text: "Deploy listo".into(),
            attachments: Vec::new(),
        })]
    );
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
    let mut ui = Harness::new(|_| ());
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
