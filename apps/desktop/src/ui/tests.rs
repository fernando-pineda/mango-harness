use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, TextEdit, Tx, col, el};

use super::*;
use crate::theme::tokens;

#[derive(Default)]
struct App {
    on: bool,
    open: bool,
    choice: String,
    query: TextEdit,
    presses: u32,
}

fn view(s: &App, cx: &mut Cx<App>) -> El {
    cx.press_on_return();
    let t = tokens(true);
    let select = Select::new(
        "model",
        "Modelo",
        s.choice.clone(),
        ["flash", "lite"].map(|m| (m.to_string(), m.to_uppercase())),
        |s: &mut App, _: &mut Tx| s.open = !s.open,
        |s: &mut App, id: &str, _: &mut Tx| {
            s.choice = id.to_string();
            s.open = false;
        },
    )
    .open(s.open);
    col()
        .size(400.0, 300.0)
        .overlay_target(POPOVERS)
        .gap(8.0)
        .items_start()
        .child(switch(&t, "sync", "Sincronizar", s.on).on_press(|s: &mut App| s.on = !s.on))
        .child(
            Button::new("save", "Guardar")
                .disabled(s.on)
                .build(&t)
                .on_press(|s: &mut App| s.presses += 1),
        )
        .child(search_field(
            &t,
            "query",
            &s.query,
            "Buscar...",
            FieldSize::Small,
            |s: &mut App| &mut s.query,
        ))
        .child(select.build(&t))
        .child(
            el().key("elsewhere")
                .size(40.0, 40.0)
                .pin(Some(340.0), Some(240.0), None, None)
                .hit(),
        )
}

fn runtime(state: App) -> Runtime<App> {
    let mut rt = Runtime::new(state, view, (400.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn press_key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
}

#[test]
fn switch_toggles_and_reports_its_state() {
    let mut rt = runtime(App::default());
    rt.click("sync");
    assert!(rt.state.on);
    assert!(rt.find_by_role("switch", "Sincronizar").is_ok());
}

#[test]
fn disabled_button_ignores_presses() {
    let mut rt = runtime(App::default());
    rt.click("save");
    assert_eq!(rt.state.presses, 1);
    rt.click("sync");
    rt.click("save");
    assert_eq!(rt.state.presses, 1);
}

#[test]
fn search_field_edits_its_text() {
    let mut rt = runtime(App::default());
    rt.click("query");
    press_key(&mut rt, Key::Text("kinal".into()));
    assert_eq!(rt.state.query.text, "kinal");
}

#[test]
fn select_opens_chooses_and_closes() {
    let mut rt = runtime(App {
        choice: "flash".into(),
        ..App::default()
    });
    rt.click("model");
    assert!(rt.state.open);
    rt.click("model-lite");
    assert_eq!(rt.state.choice, "lite");
    assert!(!rt.state.open);
}

#[test]
fn select_closes_with_escape_outside_and_its_trigger() {
    let mut rt = runtime(App::default());
    rt.click("model");
    press_key(&mut rt, Key::Escape);
    assert!(!rt.state.open);
    rt.click("model");
    rt.click("elsewhere");
    assert!(!rt.state.open);
    rt.click("model");
    assert!(rt.state.open);
    rt.click("model");
    assert!(!rt.state.open);
}
#[test]
fn select_is_operated_with_the_keyboard() {
    let mut rt = runtime(App {
        choice: "flash".into(),
        ..App::default()
    });
    rt.update(|_, tx| tx.focus("model", true));
    rt.frame(0.0);
    press_key(&mut rt, Key::Enter);
    assert!(rt.state.open);
    rt.frame(1.0 / 60.0);
    press_key(&mut rt, Key::Down);
    press_key(&mut rt, Key::Enter);
    assert_eq!(rt.state.choice, "lite");
    assert!(!rt.state.open);
}

#[test]
fn tab_stays_inside_an_open_select() {
    let mut rt = runtime(App {
        choice: "flash".into(),
        ..App::default()
    });
    rt.update(|_, tx| tx.focus("model", true));
    rt.frame(0.0);
    press_key(&mut rt, Key::Enter);
    rt.frame(1.0 / 60.0);
    for _ in 0..3 {
        press_key(&mut rt, Key::Tab);
        let focused = rt.elements().into_iter().find(|e| e.focused).unwrap();
        assert!(focused.path.contains("model-menu"), "{}", focused.path);
    }
    assert!(rt.state.open);
}

#[test]
fn floating_surfaces_stop_presses_from_reaching_what_they_cover() {
    fn view(s: &App, _: &mut Cx<App>) -> El {
        let t = tokens(true);
        let cover = if s.on {
            scrim("cover", t.canvas)
        } else {
            popover(&t, "cover", "Popover")
                .size(100.0, 100.0)
                .absolute(0.0, 0.0)
        };
        col()
            .size(100.0, 100.0)
            .child(
                el().key("under")
                    .size(100.0, 100.0)
                    .on_press(|s: &mut App| s.presses += 1),
            )
            .child(cover)
    }
    for on in [false, true] {
        let state = App {
            on,
            ..App::default()
        };
        let mut rt = Runtime::new(state, view, (100.0, 100.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.pointer_down(50.0, 50.0);
        rt.pointer_up(50.0, 50.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.presses, 0);
    }
}
