use rune::{Cx, El, ElementInfo, Env, Key, KeyEvent, Runtime, Side, col};

use super::*;
use crate::app::{self, AppState, SettingsSection};
use crate::theme::tokens;

const FRAME: f64 = 0.05;

#[derive(Default)]
struct App {
    on: bool,
    open: bool,
    tab: usize,
    choice: usize,
    segment: Option<usize>,
}

const MODELS: [&str; 9] = ["a", "maker/b", "c", "d", "e", "f", "g", "h", "i"];

fn view(s: &App, cx: &mut Cx<App>) -> El {
    cx.press_on_return();
    let t = tokens(true);
    let models = MODELS.map(|id| (id.to_string(), id.to_string()));
    let select = Select::new(
        "model",
        "Model",
        MODELS[s.choice],
        models,
        |s: &mut App, _| s.open = !s.open,
        |s: &mut App, id, _| {
            s.choice = MODELS.iter().position(|x| *x == id).unwrap();
            s.open = false;
        },
    )
    .open(s.open)
    .menu_width(230.0);
    let tabs = ["First", "Second"]
        .into_iter()
        .enumerate()
        .map(|(at, name)| {
            underline_tab(&t, name, name, s.tab == at).on_press(move |s: &mut App| s.tab = at)
        });
    let segments = ["70%", "80%"].into_iter().enumerate().map(|(at, name)| {
        segment(&t, name, name, None, s.segment == Some(at))
            .on_press(move |s: &mut App| s.segment = Some(at))
    });
    let segments = segments.collect();
    col()
        .size(400.0, 600.0)
        .overlay_target(POPOVERS)
        .items_start()
        .child(switch(&t, "switch", "Switch", s.on).on_press(|s: &mut App| s.on = !s.on))
        .child(locked_switch(&t, "locked", "Locked", true).on_press(|s: &mut App| s.on = true))
        .child(select.build(&t))
        .child(tab_list(&t, "tabs", "Tabs", s.tab, tabs.collect()))
        .child(segmented_control(
            &t, "segments", "Segments", s.segment, segments,
        ))
}

fn runtime() -> Runtime<App> {
    let mut rt = Runtime::new(App::default(), view, (400.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn sheet() -> Runtime<AppState> {
    let mut state = AppState::demo();
    gallery::settings_scene(&mut state);
    let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn run<S>(rt: &mut Runtime<S>) {
    for _ in 0..12 {
        rt.frame(FRAME);
    }
}

fn element<S>(rt: &Runtime<S>, key: &str) -> ElementInfo {
    let mut shown = rt.elements().into_iter();
    shown
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not on screen"))
}

fn press_key<S>(rt: &mut Runtime<S>, key: Key) {
    rt.key(KeyEvent::from(key));
    rt.frame(FRAME);
}

#[test]
fn the_family_measures_the_same_as_in_a_browser() {
    let rt = sheet();
    let [left, top, ..] = element(&rt, "modal").rect;
    for (key, x, y) in [
        ("rail-selected", 10.0, 40.0),
        ("rail-rest", 10.0, 80.0),
        ("modal-title", 272.0, 32.0),
        ("modal-close", 584.0, 33.0),
    ] {
        let rect = element(&rt, key).rect;
        assert_eq!([rect[0] - left, rect[1] - top], [x, y], "{key}");
    }
    for (key, width, height, radius) in [
        ("switch-off", 42.0, 24.0, 12.0),
        ("select", 190.0, 32.0, 8.0),
        ("select-open-menu", 190.0, 114.0, 14.0),
        ("tabs", 320.0, 37.0, 0.0),
        ("tab-selected", 58.91, 36.0, 4.0),
        ("tabs-underline", 58.91, 2.0, 0.0),
        ("crumb", 74.22, 20.0, 6.0),
        ("kbd-enter", 38.98, 20.0, 10.0),
        ("kbd-hash", 14.63, 20.0, 10.0),
        ("rail", 240.0, 480.0, 0.0),
        ("rail-selected", 219.0, 36.0, 10.0),
        ("modal", 640.0, 480.0, 24.0),
    ] {
        let e = element(&rt, key);
        let near = (e.rect[2] - width).abs() < 0.1 && (e.rect[3] - height).abs() < 0.1;
        assert!(near, "{key} measures {:?}", &e.rect[2..]);
        assert_eq!(e.radius, radius, "{key}");
    }
}

#[test]
fn a_switch_slides_its_thumb_and_a_locked_one_stays() {
    let mut rt = runtime();
    let thumb = |rt: &Runtime<App>| element(rt, "thumb").rect[0] - element(rt, "switch").rect[0];
    assert_eq!(thumb(&rt), 3.0);
    rt.click("switch");
    run(&mut rt);
    assert!(rt.state.on);
    assert_eq!(thumb(&rt), 21.0);
    rt.update(|_, tx| tx.focus("switch", true));
    rt.frame(FRAME);
    press_key(&mut rt, Key::Enter);
    assert!(!rt.state.on);
    let locked = element(&rt, "locked");
    assert!(!locked.focusable && locked.opacity == 0.5);
    let (x, y) = rt.find("locked").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(FRAME);
    assert!(!rt.state.on);
}

#[test]
fn a_select_opens_on_the_press_as_wide_as_asked_and_scrolls_a_long_list() {
    let mut rt = runtime();
    let (x, y) = rt.find("model").unwrap();
    rt.pointer_down(x, y);
    run(&mut rt);
    assert!(rt.state.open);
    rt.pointer_up(x, y);
    run(&mut rt);
    assert!(rt.state.open);
    let menu = element(&rt, "model-menu").rect;
    assert_eq!(&menu[2..], [230.0, 242.0]);
    for _ in 0..8 {
        press_key(&mut rt, Key::Down);
    }
    run(&mut rt);
    let last = element(&rt, "model-i").rect;
    assert!(last[1] + last[3] <= menu[1] + menu[3]);
    press_key(&mut rt, Key::Enter);
    assert!(!rt.state.open);
    assert_eq!(MODELS[rt.state.choice], "i");
}

#[test]
fn the_arrows_light_an_option_whose_id_has_a_slash() {
    let mut rt = runtime();
    rt.update(|_, tx| tx.focus("model", true));
    rt.frame(FRAME);
    press_key(&mut rt, Key::Enter);
    run(&mut rt);
    press_key(&mut rt, Key::Down);
    run(&mut rt);
    let row = element(&rt, "model-maker-b");
    let mut inside = rt.elements().into_iter();
    let face = inside.find(|e| e.path != row.path && e.rect == row.rect);
    assert!(
        face.unwrap()
            .effective_fill
            .is_some_and(|fill| fill.a > 0.0)
    );
}

#[test]
fn the_underline_follows_the_tab_chosen_with_the_mouse_or_the_arrows() {
    let mut rt = runtime();
    let under = |rt: &Runtime<App>, key: &str| {
        let (line, tab) = (element(rt, "tabs-underline").rect, element(rt, key).rect);
        [line[0], line[2]] == [tab[0], tab[2]] && line[1] + 1.0 == tab[1] + tab[3]
    };
    assert!(under(&rt, "First"));
    rt.click("Second");
    run(&mut rt);
    assert_eq!(rt.state.tab, 1);
    assert!(under(&rt, "Second"));
    rt.update(|_, tx| tx.focus("Second", true));
    rt.frame(FRAME);
    press_key(&mut rt, Key::Left);
    run(&mut rt);
    assert_eq!(rt.state.tab, 0);
    assert!(under(&rt, "First"));
}

#[test]
fn a_group_without_a_choice_marks_nothing_and_takes_the_keyboard() {
    let mut rt = runtime();
    let marked = |rt: &Runtime<App>| {
        let mut shown = rt.elements().into_iter();
        let thumb = shown.any(|e| e.key.as_deref() == Some("segments-thumb"));
        let radios = rt.accessibility_json().to_string();
        let radios = radios.split("{\"").filter(|x| x.contains("radio-button"));
        [thumb, radios.clone().any(|x| x.contains(r#""checked""#))]
    };
    assert_eq!(marked(&rt), [false, false]);
    rt.update(|_, tx| tx.focus("First", true));
    rt.frame(FRAME);
    press_key(&mut rt, Key::Tab);
    assert!(element(&rt, "70%").focused);
    press_key(&mut rt, Key::Right);
    assert!(element(&rt, "80%").focused);
    assert_eq!(rt.state.segment, None);
    press_key(&mut rt, Key::Enter);
    assert_eq!(rt.state.segment, Some(1));
    assert_eq!(marked(&rt), [true, true]);
}

#[test]
fn tooltips_open_at_once_over_their_control() {
    let mut rt = sheet();
    let (x, y) = rt.find("tooltip").unwrap();
    rt.pointer_move(x, y);
    run(&mut rt);
    let (_, shown) = rt.help_tooltip().unwrap();
    let control = element(&rt, "tooltip").rect;
    assert_eq!(shown[1] + shown[3] + 10.0, control[1]);
    assert_eq!(shown[3], 30.0);
    for dark in [true, false] {
        let t = tokens(dark);
        let b = t.board;
        let look = tooltip_look(&t, dark);
        assert_eq!(
            look,
            look.fill(b.background_primary_default)
                .ink(b.text_primary)
                .ring(1.0, b.border_button_default)
                .radius(8.0)
                .padding(11.0, 7.0)
                .font(caption_1_medium())
                .max_width(Some(240.0))
                .side(Side::Top)
                .delay(0.0)
        );
    }
}

#[test]
fn every_section_opens_at_its_top() {
    let opened = |section| {
        let mut state = AppState::demo();
        state.nav.settings = Some(section);
        let mut rt = Runtime::new(state, app::view, (1440.0, 640.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    };
    let top = |rt: &Runtime<AppState>, key| element(rt, key).rect[1];
    let first = top(&opened(SettingsSection::General), "theme-dark");
    let mut rt = opened(SettingsSection::Connectors);
    let search = top(&rt, "connector-search");
    rt.wheel(800.0, 500.0, -60.0);
    run(&mut rt);
    assert!(top(&rt, "connector-search") < search);
    rt.click("settings-nav-general");
    run(&mut rt);
    assert_eq!(top(&rt, "theme-dark"), first);
}
