use rune::{Color, Cursor, Cx, El, ElementInfo, Env, Key, KeyEvent, Mods, Runtime, row};

use super::*;
use crate::app::AppState;
use crate::theme::tokens;

const FRAME: f64 = 0.1;

fn controls(_: &u32, cx: &mut Cx<u32>) -> El {
    cx.press_on_return();
    let t = tokens(true);
    let count = |presses: &mut u32| *presses += 1;
    row()
        .gap(8.0)
        .padding(8.0)
        .child(
            Button::new("disabled", "Guardar")
                .disabled(true)
                .build(&t)
                .on_press(count),
        )
        .child(
            Button::new("button", "Guardar")
                .kind(ButtonKind::Secondary)
                .build(&t)
                .on_press(count),
        )
        .child(
            LinkButton::new("disabled-link", "Ver más")
                .disabled(true)
                .build(&t)
                .on_press(count),
        )
        .child(LinkButton::new("link", "Ver más").build(&t).on_press(count))
        .child(Button::new("primary", "Guardar").build(&t).on_press(count))
        .child(close_button(&t, "close", "Cerrar", CloseSize::Xs).on_press(count))
}

fn runtime() -> Runtime<u32> {
    let mut rt = Runtime::new(0, controls, (400.0, 60.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<u32>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not on screen"))
}

fn faces(rt: &Runtime<u32>, key: &str) -> Vec<ElementInfo> {
    let button = format!("{}/", element(rt, key).path);
    rt.elements()
        .into_iter()
        .filter(|e| e.path.starts_with(&button))
        .collect()
}

fn face_fill(rt: &Runtime<u32>, key: &str) -> Color {
    faces(rt, key)[0].effective_fill.unwrap()
}

fn run(rt: &mut Runtime<u32>) {
    for _ in 0..8 {
        rt.frame(FRAME);
    }
}

fn point_at(rt: &mut Runtime<u32>, key: &str) -> (f32, f32) {
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_move(x, y);
    run(rt);
    (x, y)
}

fn press_key(rt: &mut Runtime<u32>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(FRAME);
}

#[test]
fn controls_measure_the_same_as_in_a_browser() {
    let mut state = AppState::demo();
    gallery::buttons_scene(&mut state);
    let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let elements = rt.elements();
    for (key, width, height, radius) in [
        ("primary-medium-default", 76.78, 36.0, 10.0),
        ("primary-medium-icons", 120.78, 36.0, 10.0),
        ("primary-medium-only", 36.0, 36.0, 10.0),
        ("primary-small-default", 72.78, 32.0, 8.0),
        ("primary-small-icons", 112.78, 32.0, 8.0),
        ("primary-small-only", 32.0, 32.0, 8.0),
        ("primary-xs-default", 67.47, 24.0, 4.0),
        ("primary-xs-icons", 99.47, 24.0, 4.0),
        ("primary-xs-only", 24.0, 24.0, 4.0),
        ("secondary-medium-default", 78.78, 36.0, 10.0),
        ("secondary-medium-only", 36.0, 36.0, 10.0),
        ("secondary-xs-icons", 101.47, 24.0, 4.0),
        ("link-primary-medium-default", 53.44, 20.0, 4.0),
        ("link-primary-small-icons", 75.44, 20.0, 4.0),
        ("link-secondary-xs-icons", 65.77, 16.0, 4.0),
        ("close-2xs", 16.0, 16.0, 8.0),
        ("close-xs", 20.0, 20.0, 10.0),
        ("close-sm", 24.0, 24.0, 12.0),
        ("close-md", 32.0, 32.0, 16.0),
    ] {
        let e = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap();
        let near = (e.rect[2] - width).abs() < 0.1 && (e.rect[3] - height).abs() < 0.1;
        assert!(near, "{key} measures {:?}", &e.rect[2..]);
        assert_eq!(e.radius, radius, "{key}");
    }
}

#[test]
fn a_button_changes_color_and_shrinks_while_pressed() {
    let b = tokens(true).board;
    let mut rt = runtime();
    assert_eq!(face_fill(&rt, "button"), b.background_primary_default);
    let (x, y) = point_at(&mut rt, "button");
    assert_eq!(face_fill(&rt, "button"), b.background_primary_hover);
    rt.pointer_down(x, y);
    run(&mut rt);
    assert_eq!(face_fill(&rt, "button"), b.background_primary_active);
    assert!((element(&rt, "button").scale - 0.98).abs() < 0.001);
    rt.pointer_up(x, y);
    run(&mut rt);
    assert_eq!(face_fill(&rt, "button"), b.background_primary_hover);
    assert!((element(&rt, "button").scale - 1.0).abs() < 0.001);
    assert_eq!(rt.state, 1);
}

#[test]
fn a_link_is_underlined_only_while_the_pointer_is_on_it() {
    let mut rt = runtime();
    rt.update(|_, tx| tx.focus("link", true));
    run(&mut rt);
    assert!(element(&rt, "link").focus_visible);
    assert_eq!(element(&rt, "underline").opacity, 0.0);
    point_at(&mut rt, "link");
    assert_eq!(element(&rt, "underline").opacity, 1.0);
    point_at(&mut rt, "close");
    assert_eq!(element(&rt, "underline").opacity, 0.0);
}

#[test]
fn a_held_primary_button_shows_its_active_face_at_full_size() {
    for reduced in [false, true] {
        let mut rt = runtime();
        rt.set_system_reduced_motion(reduced);
        let (x, y) = point_at(&mut rt, "primary");
        assert_eq!(faces(&rt, "primary")[2].opacity, 1.0);
        rt.pointer_down(x, y);
        run(&mut rt);
        let button = element(&rt, "primary");
        assert!((button.scale - if reduced { 1.0 } else { 0.98 }).abs() < 0.001);
        let faces = faces(&rt, "primary");
        let [active, default, hover] = &faces[..3] else {
            unreachable!()
        };
        let shown = active.rect[2] - button.rect[2];
        assert!(
            shown.abs() < 0.1,
            "off by {shown}, reduced motion {reduced}"
        );
        assert_eq!(default.effective_fill, None);
        assert_eq!(hover.effective_fill, None);
    }
}

#[test]
fn space_holds_the_button_down_until_it_is_released() {
    let space = KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    };
    let mut rt = runtime();
    rt.update(|_, tx| tx.focus("button", true));
    rt.frame(0.0);
    rt.key(space.clone());
    run(&mut rt);
    let active = tokens(true).board.background_primary_active;
    assert_eq!((rt.state, face_fill(&rt, "button")), (0, active));
    rt.key_up(space);
    run(&mut rt);
    assert_eq!(rt.state, 1);
}

#[test]
fn disabled_controls_ignore_presses_and_show_it_with_the_cursor() {
    let mut rt = runtime();
    for key in ["disabled", "disabled-link"] {
        rt.click(key);
        point_at(&mut rt, key);
        assert_eq!(rt.cursor(), Cursor::NotAllowed, "{key}");
    }
    assert_eq!(rt.state, 0);
}

#[test]
fn the_keyboard_reaches_enabled_controls_and_presses_them() {
    let mut rt = runtime();
    for (at, key) in ["button", "link", "primary", "close"]
        .into_iter()
        .enumerate()
    {
        press_key(&mut rt, Key::Tab);
        assert!(element(&rt, key).focus_visible, "{key}");
        press_key(&mut rt, Key::Enter);
        assert_eq!(rt.state as usize, at + 1);
    }
}
