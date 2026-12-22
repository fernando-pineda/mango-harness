use mh_protocol::WorkspaceState;
use rune::{Env, Mods, Runtime, col};

use super::*;

const SIZE: (f32, f32) = (1440.0, 900.0);

fn session(controller: Controller) -> Session {
    Session {
        agent: "nico".into(),
        url: "https://app.kinal.mx/onboarding".into(),
        title: "Kinal".into(),
        width: 1440,
        height: 848,
        controller,
        stream_path: "/v1/browser/nico/stream".into(),
    }
}

fn screen(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let mut screen = col();
    if s.nav.panel_open {
        screen = screen.child(view(s, "nico", 120.0, 60.0, cx));
    }
    if s.nav.browser.is_some() {
        screen = screen.child(view(s, "nico", 960.0, 565.0, cx));
    }
    screen
}

fn runtime(controller: Controller, full: bool) -> Runtime<AppState> {
    let mut workspace = WorkspaceState::default();
    workspace.browser.sessions = vec![session(controller)];
    let mut state = AppState::with(workspace);
    state.nav.panel_open = true;
    state.nav.browser = full.then(|| "nico".into());
    let mut rt = Runtime::new(state, screen, SIZE, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.1);
    rt
}

fn control_key(rt: &mut Runtime<AppState>) -> Keyboard {
    let control = Mods {
        cmd: true,
        ctrl: true,
        ..Mods::NONE
    };
    rt.physical_input(PhysicalInput::Modifiers(control));
    rt.frame(0.2);
    std::mem::take(&mut rt.state.live.viewers.get_mut("nico").unwrap().keyboard)
}

fn held() -> Keyboard {
    let mut keyboard = Keyboard::default();
    keyboard.translate(&PhysicalInput::Modifiers(Mods {
        cmd: true,
        ctrl: true,
        ..Mods::NONE
    }));
    keyboard
}

#[test]
fn keys_reach_the_page_only_in_the_full_view_of_an_owner_in_control() {
    for (controller, full, expected) in [
        (Controller::Owner, true, held()),
        (Controller::Owner, false, Keyboard::default()),
        (Controller::Agent, true, Keyboard::default()),
    ] {
        let mut rt = runtime(controller, full);
        assert_eq!(control_key(&mut rt), expected, "{controller:?} {full}");
    }
}

#[test]
fn a_viewer_lives_while_any_of_its_views_does() {
    let mut rt = runtime(Controller::Agent, true);
    rt.update(|s: &mut AppState, _| s.nav.browser = None);
    rt.frame(0.2);
    assert_eq!(
        rt.state.live.viewers["nico"].mounted,
        [Place::Thumbnail],
        "the thumbnail stays"
    );
    rt.update(|s: &mut AppState, _| s.nav.panel_open = false);
    rt.frame(0.3);
    assert!(rt.state.live.viewers.is_empty());
}

#[test]
fn a_point_of_the_view_maps_to_the_page_behind_it() {
    let session = session(Controller::Owner);
    for ((x, y), page) in [
        ((720.0, 450.0), (720, 424)),
        ((0.0, 26.0), (0, 0)),
        ((0.0, 0.0), (0, 0)),
        ((1440.0, 900.0), (1439, 847)),
    ] {
        let point = page_point(&session, x, y, 1440.0, 900.0);
        assert_eq!(
            point,
            Input::Move {
                x: page.0,
                y: page.1
            }
        );
    }
    assert_eq!(
        page_point(&session, 360.0, 212.0, 720.0, 424.0),
        Input::Move { x: 720, y: 424 }
    );
}
