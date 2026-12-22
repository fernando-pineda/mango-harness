use mh_client::{Failure, Problem};
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::app::{self, AppState};

const FRAME: f64 = 1.0 / 60.0;

fn runtime(change: impl FnOnce(&mut AppState)) -> Runtime<AppState> {
    sized((1440.0, 900.0), change)
}

fn sized(size: (f32, f32), change: impl FnOnce(&mut AppState)) -> Runtime<AppState> {
    let mut state = AppState::demo();
    state.nav.panel_open = true;
    change(&mut state);
    let mut rt = crate::app_with(state).headless_runtime(size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn find(rt: &Runtime<AppState>, key: &str) -> Option<ElementInfo> {
    let mut every = rt.elements().into_iter();
    every.find(|e| e.key.as_deref() == Some(key))
}

fn element(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
    find(rt, key).unwrap_or_else(|| panic!("{key} is not on screen"))
}

fn focused(rt: &Runtime<AppState>) -> Option<String> {
    let mut every = rt.elements().into_iter();
    every.find(|e| e.focused)?.key
}

fn lit_rows(rt: &Runtime<AppState>) -> Vec<String> {
    let every = rt.elements();
    let rows = every.iter().filter(|e| e.role.starts_with("menuitem"));
    rows.filter(|row| {
        let inside = format!("{}/", row.path);
        let mut parts = every
            .iter()
            .filter(|e| e.path == row.path || e.path.starts_with(&inside));
        parts.any(|e| e.rect == row.rect && e.effective_fill.is_some_and(|fill| fill.a > 0.0))
    })
    .filter_map(|row| row.key.clone())
    .collect()
}

fn is_in_menu(rt: &Runtime<AppState>) -> bool {
    let menu = element(rt, "agents-menu").path;
    let mut every = rt.elements().into_iter();
    every.any(|e| e.focused && e.path.starts_with(&menu))
}

fn run(rt: &mut Runtime<AppState>, seconds: f64) {
    let mut left = seconds;
    while left > 0.0 {
        rt.frame(left.min(0.1));
        left -= 0.1;
    }
}

fn press(rt: &mut Runtime<AppState>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(FRAME);
}

fn press_at(rt: &mut Runtime<AppState>, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(FRAME);
}

fn say(rt: &mut Runtime<AppState>, text: &str) {
    rt.update(|s, tx| s.notify(text, tx));
    rt.frame(FRAME);
}

fn said(rt: &Runtime<AppState>) -> Vec<String> {
    let cards = rt.elements().into_iter();
    cards
        .filter(|e| matches!(e.role, "status" | "alert"))
        .filter_map(|e| {
            let card = format!("{}/", e.path);
            let mut inside = rt.elements().into_iter();
            inside.find_map(|e| e.text.filter(|_| e.path.starts_with(&card)))
        })
        .collect()
}

#[test]
fn overlays_measure_the_same_as_in_a_browser() {
    let rt = runtime(gallery::overlays_scene);
    let measured = [
        ("menu", 266.0, 147.0),
        ("menu-default", 256.0, 32.0),
        ("menu-checked", 256.0, 32.0),
        ("popover", 320.0, 74.0),
        ("Copiado", 400.0, 74.0),
        ("segmented", 175.08, 36.0),
        ("segment-dark", 89.2, 28.0),
        ("segment-light", 75.88, 28.0),
        ("dot-green", 6.0, 6.0),
        ("skeleton-circle", 40.0, 40.0),
        ("tree-root", 260.0, 36.0),
        ("tree", 260.0, 152.0),
    ];
    for (key, w, h) in measured {
        let [_, _, width, height] = element(&rt, key).rect;
        assert!(
            (width - w).abs() < 0.05 && (height - h).abs() < 0.05,
            "{key} is {width} x {height}, not {w} x {h}"
        );
    }
    let radii = [
        ("menu", 14.0),
        ("menu-default", 10.0),
        ("popover", 20.0),
        ("Copiado", 16.0),
        ("segmented", 10.0),
        ("segment-dark", 6.0),
        ("skeleton-text", 6.0),
        ("skeleton-rect", 12.0),
    ];
    for (key, radius) in radii {
        assert_eq!(element(&rt, key).radius, radius, "{key}");
    }
}

#[test]
fn a_toast_leaves_after_five_seconds() {
    let mut rt = runtime(|_| ());
    say(&mut rt, "one");
    run(&mut rt, 4.8);
    assert_eq!(said(&rt), ["one"]);
    run(&mut rt, 0.6);
    assert!(rt.state.toasts.last().is_none());
}

#[test]
fn only_the_last_three_toasts_stay_and_an_equal_one_starts_again() {
    let mut rt = runtime(|_| ());
    for text in ["one", "two", "three", "four"] {
        say(&mut rt, text);
    }
    run(&mut rt, 3.0);
    assert_eq!(said(&rt), ["two", "three", "four"]);
    say(&mut rt, "three");
    assert_eq!(said(&rt), ["two", "three", "four"]);
    run(&mut rt, 2.6);
    assert_eq!(said(&rt), ["three"]);
    run(&mut rt, 2.6);
    assert!(rt.state.toasts.last().is_none());
}

#[test]
fn a_toast_that_started_again_is_not_the_first_to_go() {
    let mut rt = runtime(|_| ());
    for text in ["one", "two", "three", "one", "four"] {
        say(&mut rt, text);
    }
    run(&mut rt, 0.4);
    assert_eq!(said(&rt), ["one", "three", "four"]);
}

#[test]
fn the_time_of_a_toast_stops_under_the_pointer() {
    let mut rt = runtime(|_| ());
    say(&mut rt, "one");
    run(&mut rt, 1.0);
    let (x, y) = rt.find("toasts").unwrap();
    rt.pointer_move(x, y);
    run(&mut rt, 20.0);
    assert_eq!(said(&rt), ["one"]);
    rt.pointer_move(5.0, 895.0);
    run(&mut rt, 3.6);
    assert_eq!(said(&rt), ["one"]);
    run(&mut rt, 0.8);
    assert!(rt.state.toasts.last().is_none());
}

#[test]
fn closing_the_hovered_toast_does_not_stop_the_next_one() {
    let mut rt = runtime(|_| ());
    say(&mut rt, "one");
    run(&mut rt, 0.5);
    rt.click("toast-close-1");
    run(&mut rt, 0.5);
    assert!(rt.state.toasts.last().is_none());
    rt.pointer_move(5.0, 895.0);
    say(&mut rt, "two");
    run(&mut rt, 5.6);
    assert!(rt.state.toasts.last().is_none());
}

#[test]
fn closing_one_toast_keeps_the_focus_and_the_time_of_the_others() {
    let mut rt = runtime(|_| ());
    rt.update(|_, tx| tx.focus("composer-input", true));
    say(&mut rt, "one");
    say(&mut rt, "two");
    run(&mut rt, 0.5);
    let writing = focused(&rt);
    assert!(writing.is_some());
    rt.click("toast-close-1");
    rt.pointer_move(5.0, 895.0);
    run(&mut rt, 0.5);
    assert_eq!(said(&rt), ["two"]);
    assert_eq!(focused(&rt), writing);
    run(&mut rt, 5.0);
    assert!(rt.state.toasts.last().is_none());
}

#[test]
fn a_toast_can_be_closed_over_settings() {
    let mut rt = sized((1440.0, 1080.0), |s| {
        s.nav.settings = Some(Default::default())
    });
    say(&mut rt, "one");
    run(&mut rt, 0.5);
    let close = rt.find("toast-close-1").unwrap();
    press_at(&mut rt, close);
    assert!(rt.state.toasts.last().is_none());
    assert!(rt.state.nav.settings.is_some());
}

#[test]
fn a_press_on_a_toast_does_not_reach_what_it_covers() {
    let mut rt = runtime(|_| ());
    rt.click("agent-row-brisa");
    say(&mut rt, "one");
    run(&mut rt, 0.5);
    let covered = rt.find("drawer-close").unwrap();
    let [x, y, w, h] = element(&rt, "toast-1").rect;
    assert!((x..x + w).contains(&covered.0) && (y..y + h).contains(&covered.1));
    let beside_close = (element(&rt, "toast-close-1").rect[0] - 4.0, covered.1);
    press_at(&mut rt, beside_close);
    assert!(rt.state.nav.drawer.is_some());
}

#[test]
fn closing_a_toast_with_the_keyboard_does_not_stop_the_next_one() {
    let mut rt = runtime(|_| ());
    say(&mut rt, "one");
    rt.update(|_, tx| tx.focus("toast-close-1", true));
    run(&mut rt, 6.0);
    assert_eq!(said(&rt), ["one"]);
    press(&mut rt, Key::Enter);
    say(&mut rt, "two");
    run(&mut rt, 5.6);
    assert!(rt.state.toasts.last().is_none());
}

#[test]
fn the_last_toast_shrinks_as_it_leaves() {
    let mut rt = runtime(|_| ());
    say(&mut rt, "one");
    run(&mut rt, 0.5);
    assert_eq!(element(&rt, "toast-1").scale, 1.0);
    rt.click("toast-close-1");
    rt.frame(0.05);
    assert!(element(&rt, "toast-1").scale < 1.0);
    run(&mut rt, 0.4);
    assert!(find(&rt, "toast-1").is_none());
}

fn fail(rt: &mut Runtime<AppState>, text: &str) {
    rt.update(|s, tx| s.notify_error(text, tx));
    rt.frame(FRAME);
}

#[test]
fn an_error_takes_the_place_of_the_neutral_toasts() {
    let mut rt = runtime(|_| ());
    for text in ["one", "two"] {
        say(&mut rt, text);
    }
    run(&mut rt, 0.5);
    let (x, y) = rt.find("toast-2").unwrap();
    rt.pointer_move(x, y);
    run(&mut rt, 0.5);
    fail(&mut rt, "no");
    run(&mut rt, 0.5);
    assert_eq!(said(&rt), ["no"]);
    fail(&mut rt, "not this either");
    say(&mut rt, "three");
    run(&mut rt, 0.5);
    assert_eq!(said(&rt), ["no", "not this either", "three"]);
}

#[test]
fn an_error_under_a_still_pointer_leaves_in_time() {
    let mut rt = runtime(|_| ());
    for text in ["one", "two"] {
        say(&mut rt, text);
    }
    run(&mut rt, 0.5);
    let (x, y) = rt.find("toast-2").unwrap();
    rt.pointer_move(x, y);
    run(&mut rt, 0.5);
    fail(&mut rt, "no");
    run(&mut rt, 6.0);
    assert!(rt.state.toasts.last().is_none());
}

#[test]
fn a_rejected_approval_does_not_stay_approved() {
    let mut rt = runtime(|_| ());
    rt.click("agent-row-nori");
    run(&mut rt, 0.5);
    rt.click("drawer-approve");
    run(&mut rt, 0.5);
    assert_eq!(said(&rt), ["Migration approved. Nori will apply the gate."]);
    let failure = Failure {
        command: rt.state.client.sent()[0].clone(),
        problem: Problem::Refused("ese gate ya no está abierto".into()),
    };
    rt.update(|s, tx| app::report_failure(s, failure, tx));
    run(&mut rt, 0.5);
    let left = said(&rt);
    assert!(left.len() == 1 && left[0].contains("ese gate ya no está abierto"));
}

#[test]
fn an_error_is_announced_as_an_alert() {
    let mut rt = runtime(|_| ());
    fail(&mut rt, "no");
    let every = rt.elements();
    assert!(every.iter().any(|e| e.role == "alert"));
    assert!(rt.find_by_role("button", "Dismiss notification").is_ok());
}

#[test]
fn arrows_walk_a_menu_and_return_picks_a_row() {
    let mut rt = runtime(|_| ());
    rt.update(|_, tx| tx.focus("agents-filter", true));
    rt.frame(FRAME);
    press(&mut rt, Key::Enter);
    run(&mut rt, 0.4);
    assert_eq!(focused(&rt).as_deref(), Some("filter-all"));
    assert!(rt.find_by_role("menuitemradio", "Active 4").is_ok());
    press(&mut rt, Key::Down);
    run(&mut rt, 0.4);
    assert_eq!(focused(&rt).as_deref(), Some("filter-active"));
    assert_eq!(lit_rows(&rt), ["filter-active"]);
    press(&mut rt, Key::Enter);
    run(&mut rt, 0.4);
    assert!(find(&rt, "agents-menu").is_none());
    assert_eq!(focused(&rt).as_deref(), Some("agents-filter"));
}

#[test]
fn only_one_row_of_a_menu_is_lit() {
    let mut rt = runtime(|_| ());
    rt.click("agents-filter");
    run(&mut rt, 0.4);
    assert!(lit_rows(&rt).is_empty());
    let (x, y) = rt.find("filter-done").unwrap();
    rt.pointer_move(x, y);
    run(&mut rt, 0.4);
    assert_eq!(lit_rows(&rt), ["filter-done"]);
    press(&mut rt, Key::Home);
    run(&mut rt, 0.4);
    assert_eq!(lit_rows(&rt), ["filter-all"]);
    rt.pointer_move(x + 1.0, y);
    run(&mut rt, 0.4);
    assert_eq!(lit_rows(&rt), ["filter-done"]);
    rt.pointer_down(x + 1.0, y);
    run(&mut rt, 0.4);
    assert_eq!(lit_rows(&rt), ["filter-done"]);
    rt.pointer_up(x + 1.0, y);
    run(&mut rt, 0.4);
    rt.update(|_, tx| assert!(!tx.focus_visible()));
}

#[test]
fn a_menu_opened_with_the_keyboard_ignores_a_resting_pointer() {
    let mut rt = runtime(|_| ());
    rt.click("agents-filter");
    run(&mut rt, 0.4);
    let (x, y) = rt.find("filter-done").unwrap();
    press(&mut rt, Key::Escape);
    run(&mut rt, 0.4);
    rt.pointer_move(x, y);
    run(&mut rt, 0.4);
    press(&mut rt, Key::Enter);
    run(&mut rt, 0.4);
    assert_eq!(lit_rows(&rt), ["filter-all"]);
}

#[test]
fn tab_stays_inside_an_open_menu() {
    let mut rt = runtime(|_| ());
    rt.update(|_, tx| tx.focus("agents-filter", true));
    rt.frame(FRAME);
    press(&mut rt, Key::Enter);
    run(&mut rt, 0.4);
    for _ in 0..3 {
        press(&mut rt, Key::Tab);
        assert!(is_in_menu(&rt), "{:?}", focused(&rt));
    }
    let [x, y, ..] = element(&rt, "agents-menu").rect;
    press_at(&mut rt, (x + 3.0, y + 3.0));
    press(&mut rt, Key::Tab);
    assert!(is_in_menu(&rt), "{:?}", focused(&rt));
}

#[test]
fn the_keyboard_opens_a_connector_menu_on_a_lit_row_and_return_picks_it() {
    let mut rt = runtime(crate::settings::scenes::settings_connectors);
    rt.update(|_, tx| tx.focus("server-menu-github", true));
    rt.frame(FRAME);
    press(&mut rt, Key::Enter);
    run(&mut rt, 0.4);
    assert_eq!(lit_rows(&rt), ["server-change"]);
    press(&mut rt, Key::Enter);
    run(&mut rt, 0.4);
    assert!(find(&rt, "server-menu").is_none());
}

#[test]
fn a_menu_fades_out_before_it_goes() {
    let mut rt = runtime(|_| ());
    rt.click("agents-filter");
    rt.frame(0.03);
    assert!(element(&rt, "agents-menu").scale < 1.0);
    run(&mut rt, 0.4);
    assert_eq!(element(&rt, "agents-menu").scale, 1.0);
    press(&mut rt, Key::Escape);
    rt.frame(0.03);
    assert!(find(&rt, "agents-menu").is_some_and(|e| e.blur > 0.0));
    run(&mut rt, 0.4);
    assert!(find(&rt, "agents-menu").is_none());
}

#[test]
fn a_drawer_slides_out_before_it_goes() {
    let mut rt = runtime(|_| ());
    rt.click("agent-row-nori");
    run(&mut rt, 0.5);
    let open = element(&rt, "drawer").rect[0];
    press(&mut rt, Key::Escape);
    rt.frame(0.05);
    let leaving = element(&rt, "drawer");
    assert!(leaving.rect[0] > open + 10.0);
    assert_eq!(leaving.opacity * leaving.layer_opacity, 1.0);
    run(&mut rt, 0.5);
    assert!(find(&rt, "drawer").is_none());
}

#[test]
fn a_drawer_can_float_or_touch_its_edges() {
    let rt = runtime(gallery::overlays_scene);
    let floating = element(&rt, "drawer-floating");
    let attached = element(&rt, "drawer-attached");
    assert_eq!(floating.rect[2..], [320.0, 176.0]);
    assert_eq!(attached.rect[2..], [320.0, 200.0]);
    assert_eq!(attached.rect[0] - floating.rect[0], 12.0);
    assert_eq!((floating.radius, attached.radius), (24.0, 0.0));
}

#[test]
fn a_drawer_fits_in_the_smallest_window() {
    let mut rt = sized((980.0, 700.0), |_| ());
    rt.click("agent-row-nori");
    run(&mut rt, 0.5);
    let [left, _, width, _] = element(&rt, "drawer").rect;
    let panel = element(&rt, "agents-pane").rect[0];
    assert!((left - DRAWER_INSET).abs() < 0.5);
    assert!((left + width + DRAWER_INSET - panel).abs() < 0.5);
}
