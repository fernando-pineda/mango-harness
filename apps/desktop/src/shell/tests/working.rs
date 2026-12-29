use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use mh_client::{Client, Config, Endpoint};
use mh_i18n::Lang;
use mh_protocol::chat::{ActivityKind, ChiefActivity, Command};
use mh_protocol::envelope::{BUILD, ClientKind};
use mh_protocol::{PROTOCOL_VERSION, ServerMsg};
use rune::{Env, Key, Runtime};
use tungstenite::Message;

use super::{FRAME, demo, element, press, scenes, sent, shown, type_in};
use crate::app::AppState;
use crate::shell::composer;
use crate::shell::working::LINE;

const LEARNING: &str = "learning-indicator";
const OFFLINE: &str = "connection-notice";

fn set_busy(rt: &mut Runtime<AppState>, busy: bool) {
    rt.update(move |s, _| s.edit_offline(|w| w.chat.chief_busy = busy));
    rt.frame(0.0);
}

fn heard(rt: &Runtime<AppState>, label: &str) -> Vec<String> {
    let tree = rt.accessibility_tree();
    let nodes = tree.nodes.iter();
    nodes
        .filter(|(_, node)| node.label() == Some(label))
        .map(|(id, _)| format!("{id:?}"))
        .collect()
}

fn linked(prepare: impl FnOnce(&mut AppState)) -> (Runtime<AppState>, Sender<()>, Receiver<()>) {
    let mut wanted = AppState::demo();
    prepare(&mut wanted);
    let snapshot = ServerMsg::Snapshot {
        seq: 1,
        state: Box::new(wanted.client.state().clone()),
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = Endpoint {
        url: format!("http://{}", listener.local_addr().unwrap()),
        token: "token".into(),
    };
    let (open, hang_up) = channel::<()>();
    thread::spawn(move || {
        let mut socket = tungstenite::accept(listener.accept().unwrap().0).unwrap();
        socket.read().unwrap();
        let welcome = ServerMsg::Welcome {
            protocol: PROTOCOL_VERSION,
            build: BUILD.into(),
        };
        for message in [welcome, snapshot] {
            let text = serde_json::to_string(&message).unwrap();
            socket.send(Message::text(text)).unwrap();
        }
        hang_up.recv().ok();
    });
    let (wake, wakes) = channel();
    let waker = Arc::new(move || {
        wake.send(()).ok();
    });
    let mut state = AppState::demo();
    state.nav.bots_v2 = false;
    state.ready = false;
    state.client = Client::connect(Config::new(endpoint, ClientKind::Desktop), waker);
    let rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    (rt, open, wakes)
}

fn until(rt: &mut Runtime<AppState>, wakes: &Receiver<()>, done: fn(&AppState) -> bool) {
    rt.frame(0.0);
    while !done(&rt.state) {
        wakes.recv_timeout(Duration::from_secs(20)).unwrap();
        rt.frame(0.0);
    }
}

#[test]
fn the_line_waits_a_second_and_goes_as_soon_as_the_chief_ends() {
    let mut rt = demo(|s| s.edit_offline(|w| w.settings.chief.name = "Nova".into()));
    set_busy(&mut rt, true);
    rt.frame(0.9);
    assert!(!shown(&rt, LINE));
    assert!(rt.next_wake().unwrap() < Duration::from_millis(200));
    rt.frame(0.2);
    assert!(rt.find_by_role("status", "Nova is working").is_ok());
    set_busy(&mut rt, false);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some(LINE)));
}

#[test]
fn an_answer_that_comes_at_once_shows_no_line() {
    let mut rt = demo(|_| ());
    for _ in 0..3 {
        set_busy(&mut rt, true);
        rt.frame(0.9);
        assert!(!shown(&rt, LINE));
        set_busy(&mut rt, false);
        rt.frame(0.9);
        assert!(!shown(&rt, LINE));
    }
}

#[test]
fn the_line_is_in_the_language_of_the_owner() {
    let mut rt = demo(|s| {
        s.edit_offline(|w| w.settings.general.language = Lang::Es.code().into());
        scenes::chief_working(s);
    });
    rt.frame(FRAME);
    assert!(rt.find_by_role("status", "Chief está trabajando").is_ok());
}

#[test]
fn a_screen_reader_hears_the_line_once() {
    let mut rt = demo(scenes::chief_working);
    rt.frame(FRAME);
    let first = heard(&rt, "Chief is working");
    assert_eq!(first.len(), 1);
    for _ in 0..120 {
        rt.frame(FRAME);
        assert_eq!(heard(&rt, "Chief is working"), first);
    }
}

#[test]
fn the_lines_share_one_row_and_the_composer_stays() {
    let measure = |prepare: fn(&mut AppState)| {
        let mut rt = demo(prepare);
        rt.frame(FRAME);
        assert!(shown(&rt, "watchers-indicator"));
        let chat = element(&rt, "chat-scroll").rect[3];
        (chat, element(&rt, "composer").rect)
    };
    let (rest, composer) = measure(|_| ());
    let (one, still) = measure(scenes::chief_working);
    assert_eq!((rest, still), (one, composer));
    assert_eq!(measure(scenes::chief_learning_bg), (one, composer));
    assert_eq!(measure(scenes::chief_working_learning), (one, composer));
}

#[test]
fn watchers_button_stays_visible_at_rest_and_toggles_popover() {
    let mut rt = demo(|s| {
        s.edit_offline(|state| {
            state.connectors.watchers.clear();
        });
    });
    rt.frame(FRAME);
    assert!(shown(&rt, "watchers-indicator"));
    assert!(!shown(&rt, "watchers-popover"));
    rt.click("watchers-indicator");
    rt.frame(FRAME);
    assert!(shown(&rt, "watchers-popover"));
    assert!(rt.find_by_role("button", "Watchers, none running").is_ok());

    rt.update(|s, _| {
        s.edit_offline(|state| state.settings.general.language = Lang::Es.code().into());
    });
    rt.frame(FRAME);
    assert!(
        rt.find_by_role("button", "Watchers, ninguno en ejecución")
            .is_ok()
    );
    rt.click("watchers-close");
    rt.frame(FRAME);
    assert!(!shown(&rt, "watchers-popover"));
}

#[test]
fn a_lost_link_takes_the_place_of_the_line() {
    let (mut rt, open, wakes) = linked(scenes::chief_working_learning);
    until(&mut rt, &wakes, |s| s.ready);
    rt.frame(1.1);
    rt.frame(FRAME);
    assert!(shown(&rt, LINE) && shown(&rt, LEARNING) && !shown(&rt, OFFLINE));
    let chat = element(&rt, "chat-scroll").rect[3];
    let learning = element(&rt, LEARNING).rect;

    drop(open);
    until(&mut rt, &wakes, AppState::disconnected);
    for _ in 0..4 {
        assert!(!rt.state.link_lost && !shown(&rt, LINE) && !shown(&rt, OFFLINE));
        rt.frame(1.0);
    }
    rt.frame(2.0);
    assert!(rt.state.link_lost && !shown(&rt, LINE) && shown(&rt, OFFLINE));
    assert_eq!(element(&rt, "chat-scroll").rect[3], chat);
    assert_eq!(element(&rt, LEARNING).rect, learning);
}

#[test]
fn the_line_describes_live_chief_activity_in_both_languages() {
    let mut rt = demo(scenes::chief_working);
    rt.frame(FRAME);
    assert!(rt.find_by_role("status", "Chief is working").is_ok());

    let set_activity = |rt: &mut Runtime<AppState>, kind: ActivityKind, target: Option<&str>| {
        let target = target.map(str::to_owned);
        rt.update(move |s, _| {
            s.edit_offline(|w| {
                w.chat.chief_activity = Some(ChiefActivity { kind, target });
            });
        });
        rt.frame(FRAME);
    };

    set_activity(&mut rt, ActivityKind::Reading, None);
    assert!(rt.find_by_role("status", "Chief is reading files").is_ok());

    set_activity(&mut rt, ActivityKind::Editing, Some("instructions.md"));
    assert!(
        rt.find_by_role("status", "Chief is editing instructions.md")
            .is_ok()
    );

    set_activity(&mut rt, ActivityKind::Running, Some("cargo test"));
    assert!(
        rt.find_by_role("status", "Chief is running cargo test")
            .is_ok()
    );

    rt.update(|s, _| s.edit_offline(|w| w.settings.general.language = Lang::Es.code().into()));
    rt.frame(FRAME);
    assert!(
        rt.find_by_role("status", "Chief está ejecutando cargo test")
            .is_ok()
    );

    set_activity(&mut rt, ActivityKind::Editing, Some("instructions.md"));
    assert!(
        rt.find_by_role("status", "Chief está editando instructions.md")
            .is_ok()
    );
}

#[test]
fn learning_indicator_hides_the_model_name() {
    let mut rt = demo(|s| {
        s.edit_offline(|w| w.learning.model = "secret-learning-model-xyz".into());
        scenes::chief_learning_bg(s);
    });
    rt.frame(FRAME);
    let label = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(LEARNING))
        .and_then(|e| e.label)
        .unwrap_or_default();
    assert!(!label.contains("secret-learning-model-xyz"), "{label}");
    for el in rt.elements() {
        for s in [el.text, el.label, el.help].into_iter().flatten() {
            assert!(
                !s.contains("secret-learning-model-xyz"),
                "leaked model name: {s}"
            );
        }
    }
}

#[test]
fn working_agent_indicator_advances_step_only_when_visible() {
    let mut state = AppState::demo();
    state.frozen_now = None;
    state.nav.panel_open = false;
    state.nav.drawer = None;
    state.edit_offline(|w| {
        w.chat.chief_busy = false;
        w.learning.active_tasks.clear();
        for a in &mut w.agents.agents {
            a.status = mh_protocol::agents::Status::Done;
            a.archived = true;
        }
    });
    let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(rt.state.shell.working.agent_step, 0);
    rt.frame(0.5);
    assert_eq!(rt.state.shell.working.agent_step, 0);

    rt.update(|s, _| {
        s.nav.panel_open = true;
        s.edit_offline(|w| {
            let a = &mut w.agents.agents[0];
            a.status = mh_protocol::agents::Status::Running;
            a.archived = false;
            a.finished_at = None;
        });
    });
    rt.frame(0.0);
    let before = rt.state.shell.working.agent_step;
    rt.frame(0.2);
    assert!(rt.state.shell.working.agent_step > before);
}

#[test]
fn stop_replaces_send_while_busy_and_enter_still_steers() {
    let mut rt = demo(|_| {});
    assert!(shown(&rt, composer::COMPOSER_SEND));
    assert!(!shown(&rt, composer::COMPOSER_STOP));
    let idle_texts: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();

    set_busy(&mut rt, true);
    assert!(!shown(&rt, composer::COMPOSER_SEND));
    assert!(shown(&rt, composer::COMPOSER_STOP));
    assert_eq!(
        element(&rt, composer::COMPOSER_STOP).label.as_deref(),
        Some("Stop")
    );
    let busy_texts: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert_eq!(busy_texts, idle_texts);

    rt.update(|s, _| s.edit_offline(|w| w.settings.general.language = Lang::Es.code().into()));
    rt.frame(FRAME);
    assert_eq!(
        element(&rt, composer::COMPOSER_STOP).label.as_deref(),
        Some("Detener")
    );

    rt.click(composer::COMPOSER_STOP);
    rt.frame(FRAME);
    type_in(&mut rt, composer::COMPOSER, "steer now");
    press(&mut rt, Key::Enter);
    assert_eq!(
        sent(&rt),
        [
            Command::Stop,
            Command::Send {
                text: "steer now".into(),
                reply_to: None,
                attachments: Vec::new(),
            },
        ]
    );

    set_busy(&mut rt, false);
    assert!(shown(&rt, composer::COMPOSER_SEND));
    assert!(!shown(&rt, composer::COMPOSER_STOP));
}

#[test]
fn a_lost_link_shows_send_instead_of_stop() {
    let (mut rt, open, wakes) = linked(scenes::chief_working);
    until(&mut rt, &wakes, |s| s.ready);
    rt.frame(FRAME);
    assert!(shown(&rt, composer::COMPOSER_STOP));

    drop(open);
    until(&mut rt, &wakes, AppState::disconnected);
    rt.frame(FRAME);
    assert!(shown(&rt, composer::COMPOSER_SEND));
    assert!(!shown(&rt, composer::COMPOSER_STOP));
}
