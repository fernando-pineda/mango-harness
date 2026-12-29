use rune::{Cx, ElementInfo, Env, Key, KeyEvent, Mods, Runtime, SecretInput, TextEdit, col};

use super::*;
use crate::app::AppState;
use crate::theme::tokens;

fn gallery() -> Runtime<AppState> {
    let mut state = AppState::demo();
    gallery::fields_scene(&mut state);
    let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn element<S: 'static>(rt: &Runtime<S>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not on screen"))
}

fn around(rt: &Runtime<AppState>, key: &str, levels: usize) -> ElementInfo {
    let mut path = element(rt, key).path;
    for _ in 0..levels {
        path.truncate(path.rfind('/').unwrap());
    }
    rt.elements().into_iter().find(|e| e.path == path).unwrap()
}

fn press(rt: &mut Runtime<AppState>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.1);
}

fn query(rt: &Runtime<AppState>, key: &'static str) -> String {
    rt.state.gallery.edits[key].text.clone()
}

#[test]
fn fields_and_chips_measure_the_same_as_in_a_browser() {
    let rt = gallery();
    for (element, name, size, radius) in [
        (element(&rt, "field-empty"), "input", [320.0, 32.0], 10.0),
        (
            around(&rt, "area-scroll", 1),
            "textarea",
            [320.0, 96.0],
            10.0,
        ),
        (
            around(&rt, "search-medium-empty", 2),
            "search",
            [320.0, 36.0],
            18.0,
        ),
        (
            around(&rt, "search-small-empty", 2),
            "small search",
            [320.0, 32.0],
            16.0,
        ),
        (element(&rt, "chip-lime"), "chip", [75.17, 24.0], 6.0),
        (element(&rt, "composer-card"), "card", [320.0, 64.0], 24.0),
        (element(&rt, "composer-add"), "add", [36.0, 36.0], 18.0),
        (element(&rt, "composer-mic"), "mic", [36.0, 36.0], 18.0),
        (element(&rt, "composer-send"), "send", [36.0, 36.0], 18.0),
        (element(&rt, "ring-md-google"), "ring", [24.0, 24.0], 0.0),
        (
            element(&rt, "ring-lg-google"),
            "large ring",
            [32.0, 32.0],
            0.0,
        ),
    ] {
        let near = |axis: usize| (element.rect[axis + 2] - size[axis]).abs() < 0.1;
        assert!(
            near(0) && near(1),
            "{name} measures {:?}",
            &element.rect[2..]
        );
        assert_eq!(element.radius, radius, "{name}");
    }
}

#[test]
fn the_clear_button_empties_the_search_and_keeps_the_focus() {
    let mut rt = gallery();
    assert!(rt.find("search-medium-empty-clear").is_none());
    rt.click("search-medium-filled-clear");
    rt.frame(0.1);
    assert_eq!(query(&rt, "search-medium-filled"), "");
    assert!(rt.find("search-medium-filled-clear").is_none());
    press(&mut rt, Key::Text("mango".into()));
    assert_eq!(query(&rt, "search-medium-filled"), "mango");
}

#[test]
fn escape_empties_a_search_and_the_keyboard_skips_its_clear_button() {
    let mut rt = gallery();
    rt.click("search-small-filled");
    press(&mut rt, Key::Tab);
    assert!(!element(&rt, "search-small-filled-clear").focused);
    rt.click("search-small-filled");
    press(&mut rt, Key::Escape);
    assert_eq!(query(&rt, "search-small-filled"), "");
}

#[test]
fn a_secret_field_has_the_box_and_the_text_of_a_text_field() {
    struct Form {
        plain: TextEdit,
        secret: SecretInput,
    }
    let form = Form {
        plain: TextEdit::new("clave"),
        secret: SecretInput::new("clave"),
    };
    let view = |s: &Form, _: &mut Cx<Form>| {
        let t = tokens(true);
        let plain = text_field(&t, "plain", &s.plain, "", "", true, |s: &mut Form| {
            &mut s.plain
        });
        let secret = secret_field(&t, "secret", &s.secret, "", |s: &mut Form| &mut s.secret);
        col().child(plain).child(secret)
    };
    let mut rt = Runtime::new(form, view, (320.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let look = |key: &str| {
        let e = element(&rt, key);
        let size = [e.rect[2], e.rect[3]];
        (size, e.radius, e.effective_fill, e.text_color, e.text_style)
    };
    assert_eq!(look("secret").0, [320.0, 32.0]);
    assert_eq!(look("secret"), look("plain"));
}

#[test]
fn chips_use_the_status_colors() {
    let b = tokens(true).board;
    let rt = gallery();
    let fill = |key: &str| element(&rt, key).effective_fill;
    assert_eq!(fill("chip-neutral"), Some(b.background_tertiary_default));
    assert_eq!(fill("chip-lime"), Some(b.status_lime_background));
    assert_eq!(fill("chip-rose"), Some(b.status_rose_background));
    assert_eq!(fill("chip-button"), Some(b.background_tertiary_default));
}

#[test]
fn scrolled_multiline_composer_click_lands_on_the_clicked_line_in_live_mode() {
    let mut state = AppState::demo();
    state.nav.bots_v2 = false;
    state.frozen_now = None;
    let lines: Vec<String> = (1..=16)
        .map(|i| format!("Line {i:02} with content"))
        .collect();
    state.shell.composer = TextEdit::new(lines.join("\n"));
    let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let box_rect = around(&rt, "composer-input", 1).rect;
    let (cx, cy) = (box_rect[0] + 40.0, box_rect[1] + box_rect[3] / 2.0);
    rt.pointer_move(cx, cy);
    for _ in 0..10 {
        rt.wheel(cx, cy, -120.0);
        rt.frame(1.0 / 60.0);
    }
    let input_after_scroll = element(&rt, "composer-input").rect;
    assert!(
        input_after_scroll[1] < box_rect[1] - 60.0,
        "expected scrolled composer, got box={box_rect:?} input={input_after_scroll:?}"
    );

    // Advance live frames while unfocused, then click/focus a specific visible line
    for _ in 0..5 {
        rt.frame(1.0 / 30.0);
    }

    let click_y = box_rect[1] + box_rect[3] - 12.0;
    rt.pointer_move(cx, click_y);
    rt.pointer_down(cx, click_y);
    rt.pointer_up(cx, click_y);
    rt.frame(1.0 / 60.0);

    let caret = rt.state.shell.composer.focus;
    let line_idx = rt.state.shell.composer.text[..caret]
        .chars()
        .filter(|&c| c == '\n')
        .count();
    assert!(
        line_idx >= 14,
        "clicked near bottom of 16-line scrolled composer, expected line >= 14, got line {line_idx} (caret={caret})"
    );
}
