use rune::ElementInfo;

use super::*;
use crate::panel::enlarged::CLOSE_KEY;

const AFTER: &str = "enlarge-after-demo:checkout-after";

fn element(ui: &Harness, key: &str) -> ElementInfo {
    let mut every = ui.0.elements().into_iter();
    every.find(|e| e.key.as_deref() == Some(key)).unwrap()
}

fn enlarged() -> Harness {
    let mut ui = opened("tito");
    ui.click(AFTER);
    ui
}

#[test]
fn an_evidence_image_opens_over_the_window_at_its_real_size() {
    let ui = enlarged();
    assert_eq!(
        element(&ui, "enlarged").rect,
        [0.0, 0.0, WINDOW.0, WINDOW.1]
    );
    let [x, y, w, h] = element(&ui, "enlarged-image").rect;
    assert_eq!((w, h), (780.0, 1688.0));
    assert_eq!((x, y), ((WINDOW.0 - w) / 2.0, TOPBAR_H));
    assert_eq!(ui.focused().as_deref(), Some(CLOSE_KEY));
}

#[test]
fn escape_the_button_and_a_press_beside_the_image_close_only_the_image() {
    let closings: [fn(&mut Harness); 4] = [
        Harness::escape,
        |ui| ui.click_at(100.0, 20.0),
        |ui| ui.click(CLOSE_KEY),
        |ui| ui.click_at(100.0, 600.0),
    ];
    for close in closings {
        let mut ui = enlarged();
        ui.click_at(700.0, 600.0);
        ui.0.pointer_down(200.0, 600.0);
        for y in [500.0, 400.0, 300.0] {
            ui.0.pointer_move(200.0, y);
        }
        ui.0.pointer_up(200.0, 300.0);
        ui.0.frame(1.0);
        assert!(element(&ui, "enlarged-image").rect[1] < TOPBAR_H - 200.0);
        assert!(ui.shows("enlarged"));
        close(&mut ui);
        assert!(!ui.shows("enlarged"));
        assert_eq!(inspected(&ui), Some("tito"));
        assert_eq!(ui.focused().as_deref(), Some(AFTER));
    }
}

#[test]
fn the_keyboard_opens_an_image_and_stays_inside() {
    let mut ui = opened("tito");
    ui.0.update(|_, tx| tx.focus(AFTER, true));
    ui.press(Key::Enter);
    assert!(ui.shows("enlarged"));
    for _ in 0..4 {
        ui.press(Key::Tab);
        assert!(
            element(&ui, ui.focused().as_deref().unwrap())
                .path
                .contains("enlarged")
        );
    }
}

#[test]
fn an_image_larger_than_the_window_scrolls_to_its_end() {
    let mut ui = enlarged();
    ui.0.wheel(700.0, 600.0, -5000.0);
    ui.0.frame(1.0);
    let [_, y, _, h] = element(&ui, "enlarged-image").rect;
    assert!((y + h - WINDOW.1).abs() < 1.0, "{}", y + h);
}

#[test]
fn an_image_that_went_away_does_not_open_again_by_itself() {
    let mut ui = enlarged();
    let evidence = ui.state().client.state().agents.agents[0].inspector.clone();
    let show = |ui: &mut Harness, inspector: Option<Inspector>| {
        ui.update(|s| {
            s.edit_offline(|state| agent(&mut state.agents, "tito").inspector = inspector);
        });
    };
    show(&mut ui, None);
    assert!(!ui.shows("enlarged"));
    show(&mut ui, evidence);
    assert!(ui.shows(AFTER) && !ui.shows("enlarged"));
}

#[test]
fn enlarging_an_image_stops_the_microphone_and_keeps_only_what_was_said() {
    for seconds in [0, 1] {
        let mut ui = Harness::new(|s| {
            s.edit_offline(|state| {
                let shots = agent(&mut state.agents, "tito").inspector.clone();
                agent(&mut state.agents, "nori").inspector = shots;
            });
        });
        open_note(&mut ui);
        ui.record(seconds);
        assert!(crate::panel::is_recording(ui.state()));
        ui.click(AFTER);
        assert!(!crate::panel::is_recording(ui.state()));
        let kept = ui.state().panel.drafts["nori"].voice.is_some();
        assert_eq!(kept, seconds > 0);
    }
}
