use mh_protocol::settings::Project;
use rune::{Key, Runtime};

use super::{composer, demo, press, scenes, sent, shown, type_in};
use crate::app::{AppState, SettingsSection};

const WELCOME_BUTTON: &str = "welcome-add-project";
const PICKER_ROW: &str = "picker-add-project";

fn on_projects(rt: &Runtime<AppState>) -> bool {
    rt.state.nav.settings == Some(SettingsSection::Projects)
}

fn says(rt: &Runtime<AppState>, words: &str) -> bool {
    let every = rt.elements();
    every
        .iter()
        .any(|e| e.text.as_ref().is_some_and(|text| text.contains(words)))
}

#[test]
fn the_first_screen_leads_to_the_projects() {
    let mut rt = demo(scenes::first_start);
    assert!(says(
        &rt,
        "The first step is to add the folder of a project."
    ));
    assert!(!says(&rt, "assigns directly to a folder"));
    rt.click(WELCOME_BUTTON);
    assert!(on_projects(&rt));
}

#[test]
fn the_example_is_a_project_of_the_owner() {
    let rt = demo(|s| {
        scenes::empty_idle(s);
        s.edit_offline(|w| {
            w.settings.projects = vec![Project {
                id: "tienda".into(),
                ..Project::default()
            }];
        });
    });
    assert!(says(&rt, "#tienda") && !says(&rt, "#kinal-web"));
    assert!(!shown(&rt, WELCOME_BUTTON));
}

#[test]
fn the_plus_and_the_hash_offer_the_first_project() {
    let by_plus: fn(&mut Runtime<AppState>) = |rt| rt.click("composer-add");
    let by_hash: fn(&mut Runtime<AppState>) = |rt| type_in(rt, composer::COMPOSER, "#");
    let by_mouse: fn(&mut Runtime<AppState>) = |rt| rt.click(PICKER_ROW);
    let by_return: fn(&mut Runtime<AppState>) = |rt| press(rt, Key::Enter);
    for open in [by_plus, by_hash] {
        for pick in [by_mouse, by_return] {
            let mut rt = demo(scenes::first_start);
            open(&mut rt);
            rt.settle_all();
            assert!(shown(&rt, PICKER_ROW) && says(&rt, "No projects yet"));
            pick(&mut rt);
            assert!(on_projects(&rt) && sent(&rt).is_empty());
            assert!(rt.state.shell.picker.is_none());
            assert_eq!(rt.state.shell.composer.text, "");
        }
    }
}

#[test]
fn the_offer_closes_with_escape_and_does_not_hold_a_message() {
    let mut rt = demo(scenes::first_start);
    type_in(&mut rt, composer::COMPOSER, "#");
    press(&mut rt, Key::Escape);
    assert!(rt.state.shell.picker.is_none() && rt.state.nav.settings.is_none());
    press(&mut rt, Key::Text("12 listo".into()));
    assert!(rt.state.shell.picker.is_none());
    press(&mut rt, Key::Enter);
    assert_eq!(sent(&rt).len(), 1);
}

#[test]
fn a_number_after_the_hash_is_sent_as_it_is() {
    let mut rt = demo(scenes::first_start);
    for text in ["#", "1", "2"] {
        type_in(&mut rt, composer::COMPOSER, text);
    }
    press(&mut rt, Key::Enter);
    assert!(sent(&rt).len() == 1 && rt.state.nav.settings.is_none());
}

#[test]
fn nothing_is_said_of_the_projects_before_they_are_known() {
    let mut rt = demo(|s| {
        scenes::first_start(s);
        s.ready = false;
    });
    type_in(&mut rt, composer::COMPOSER, "#");
    assert!(!shown(&rt, PICKER_ROW) && !shown(&rt, WELCOME_BUTTON));
}
