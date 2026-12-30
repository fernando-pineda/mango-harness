use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::channel;

use mh_client::{Config, Endpoint};
use mh_i18n::Lang;
use mh_protocol::Command as Workspace;
use mh_protocol::agents::{Agent, AgentAvatar, Status};
use mh_protocol::chat::{Command, Message};
use mh_protocol::envelope::ClientKind;
use mh_protocol::settings::{Project, Theme};
use rune::{
    AudioInputFeeder, AudioInputStream, ElementInfo, Env, Key, KeyEvent, Mods, QuitReason, Runtime,
};

use super::chat::Editing;
use super::{composer, recording, scenes, texts};
use crate::app::{AppState, Drawer};
use crate::keep_awake::fake::Fake;
use crate::keep_awake::{Controller, KeepAwakeIssue, KeepAwakeStatus};

mod first_steps;
mod popovers;
mod working;

const FRAME: f64 = 1.0 / 60.0;

fn demo(prepare: impl FnOnce(&mut AppState)) -> Runtime<AppState> {
    let mut state = AppState::demo();
    state.nav.bots_v2 = false;
    state.edit_offline(|w| {
        w.settings.projects = ["kinal-app", "kinal-web", "mango", "shield"]
            .map(|id| Project {
                id: id.into(),
                ..Project::default()
            })
            .into();
    });
    prepare(&mut state);
    state.nav.bots_v2 = false;
    let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn without_daemon(outbox: &Path) -> Runtime<AppState> {
    thread_local!(static OUTBOX: RefCell<PathBuf> = RefCell::default());
    OUTBOX.set(outbox.into());
    let mut state = AppState::loading(|| {
        let endpoint = Endpoint {
            url: "http://127.0.0.1:1".into(),
            token: String::new(),
        };
        Ok(Config {
            outbox: Some(OUTBOX.with_borrow(PathBuf::clone)),
            ..Config::new(endpoint, ClientKind::Desktop)
        })
    });
    state.nav.bots_v2 = false;
    let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<AppState>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(FRAME);
}

fn type_in(rt: &mut Runtime<AppState>, key: &str, text: &str) {
    rt.click(key);
    press(rt, Key::Text(text.into()));
}

fn element(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
    let mut every = rt.elements().into_iter();
    every
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not on screen"))
}

fn shown(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.find(key).is_some()
}

fn sent(rt: &Runtime<AppState>) -> Vec<Command> {
    rt.state
        .client
        .sent()
        .iter()
        .filter_map(|command| match command {
            Workspace::Chat(command) => Some(command.clone()),
            _ => None,
        })
        .collect()
}

fn hover(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).expect("hover target");
    rt.pointer_move(x, y);
    rt.frame(FRAME);
    rt.settle_all();
    rt.frame(FRAME);
}

#[test]
fn the_chief_is_whole_at_every_width() {
    for (panel_open, name) in [
        (true, "Chief"),
        (false, "Chief"),
        (true, "Chief of the workshop"),
    ] {
        let mut rt = demo(|s| {
            s.nav.panel_open = panel_open;
            s.edit_offline(|w| w.settings.chief.name = name.into());
        });
        let mut head_at = |width: f32| {
            rt.set_viewport((width, 640.0), 1.0);
            rt.frame(FRAME);
            let [x, _, w, _] = element(&rt, "chief-head").rect;
            (x, w, element(&rt, "chat-messages").rect[0] + 36.0)
        };
        let (_, whole, _) = head_at(1920.0);
        for width in (980..1440).step_by(20) {
            let (x, w, text_x) = head_at(width as f32);
            let beside = (x + w + 10.0 - text_x).abs() < 0.5;
            let above = (x - text_x).abs() < 0.5;
            assert!(x >= 0.0 && w >= whole - 0.5, "{name} at {width}: {x} {w}");
            assert!(beside || above, "{name} at {width}: {x} {w}");
        }
    }
}

#[test]
fn the_chief_stays_beside_its_text_in_a_wide_window() {
    for width in [1280.0, 1440.0, 1920.0] {
        let mut rt = demo(|_| ());
        rt.set_viewport((width, 900.0), 1.0);
        rt.frame(FRAME);
        let [x, _, w, _] = element(&rt, "chief-head").rect;
        let text_x = element(&rt, "chat-messages").rect[0] + 36.0;
        assert!((x + w + 10.0 - text_x).abs() < 0.5, "at {width}");
    }
}

#[test]
fn main_chat_expands_when_panel_is_closed() {
    let mut rt = demo(|s| s.nav.panel_open = true);
    rt.set_viewport((1440.0, 900.0), 1.0);
    rt.frame(FRAME);
    let open_w = element(&rt, "chat-messages").rect[2];

    rt.update(|s, _| s.nav.panel_open = false);
    rt.frame(FRAME);
    let closed_w = element(&rt, "chat-messages").rect[2];

    assert!(
        (open_w - super::chat::COLUMN_W).abs() < 0.5,
        "open={open_w}"
    );
    assert!(
        (closed_w - super::chat::EXPANDED_COLUMN_W).abs() < 0.5,
        "closed={closed_w}"
    );
    assert!(closed_w > open_w + 180.0);
}

#[test]
fn the_reader_keeps_the_place_when_the_chief_changes_place() {
    let mut rt = demo(|s| {
        s.nav.panel_open = true;
        s.edit_offline(|w| {
            let earlier = w.chat.messages.clone().into_iter().map(|m| Message {
                id: format!("early-{}", m.id),
                ..m
            });
            w.chat.messages.splice(0..0, earlier.collect::<Vec<_>>());
        });
    });
    let settle = |rt: &mut Runtime<AppState>| {
        rt.settle_all();
        rt.frame(FRAME);
    };
    rt.set_viewport((1150.0, 640.0), 1.0);
    rt.frame(FRAME);
    settle(&mut rt);
    rt.pointer_move(300.0, 400.0);
    rt.frame(FRAME);
    rt.wheel(300.0, 400.0, 150.0);
    for _ in 0..30 {
        rt.frame(FRAME);
    }
    settle(&mut rt);
    let is_beside = |rt: &Runtime<AppState>| {
        element(rt, "chief-head").rect[0] < element(rt, "chat-messages").rect[0] + 36.0
    };
    assert!(!is_beside(&rt));
    let first = rt.elements().into_iter().find(|e| {
        let is_message = e.role == "listitem" && e.path.contains("chat-messages");
        is_message && e.rect[1] > crate::theme::TOPBAR_H
    });
    let first = first.unwrap();
    rt.update(|s, _| s.nav.panel_open = false);
    settle(&mut rt);
    assert!(is_beside(&rt));
    let moved = element(&rt, &first.key.unwrap()).rect[1] - first.rect[1];
    assert!(moved.abs() < 1.0, "moved {moved}");
}

#[test]
fn the_chief_is_whole_in_the_first_frame_of_the_smallest_window() {
    let mut state = AppState::demo();
    state.nav.bots_v2 = false;
    state.nav.panel_open = true;
    let mut rt = crate::app_with(state).headless_runtime((980.0, 640.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let [x, y, _, height] = element(&rt, "chief-head").rect;
    let text = rt
        .elements()
        .into_iter()
        .find(|e| e.path.contains("msg-") && e.text.is_some() && e.rect[0] == x && e.rect[1] > y);
    assert!(text.unwrap().rect[1] >= y + height);
}

#[test]
fn the_picker_filters_moves_and_inserts_a_folder() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "revisa #kin");
    assert!(shown(&rt, "pick-kinal-app") && shown(&rt, "pick-kinal-web"));
    assert!(!shown(&rt, "pick-shield"));
    type_in(&mut rt, "picker-search", "web");
    assert!(!shown(&rt, "pick-kinal-app"));
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.shell.composer.text, "revisa #kinal-web ");
    assert!(rt.state.shell.picker.is_none());
}

#[test]
fn arrows_choose_in_the_picker_and_enter_does_not_send() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "#kinal");
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.shell.composer.text, "#kinal-web ");
}

fn tokens_in(rt: &Runtime<AppState>) -> Vec<String> {
    let composer = &rt.state.shell.composer;
    composer.pills().map(|(_, id)| id.to_string()).collect()
}

#[test]
fn a_chosen_folder_is_one_piece_and_is_sent_as_text() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "#kinal-w");
    press(&mut rt, Key::Tab);
    assert_eq!(tokens_in(&rt), ["kinal-web"]);
    assert!(!shown(&rt, "picker"));
    press(&mut rt, Key::Backspace);
    assert_eq!(rt.state.shell.composer.text, "#kinal-web");
    assert!(!shown(&rt, "picker"));
    press(&mut rt, Key::Backspace);
    assert_eq!(rt.state.shell.composer.text, "");

    type_in(&mut rt, composer::COMPOSER, "#kinal-w");
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Text("arregla el login".into()));
    press(&mut rt, Key::Enter);
    let text = "#kinal-web arregla el login".into();
    assert_eq!(
        sent(&rt),
        [Command::Send {
            text,
            reply_to: None,
            attachments: Vec::new(),
        }]
    );
}

#[test]
fn chosen_folders_stay_when_other_text_is_added() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "#shield");
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Text("#".into()));
    assert!(shown(&rt, "picker"));
    press(&mut rt, Key::Escape);
    rt.update(|s, _| super::restore(s, rejected("antes")));
    rt.frame(FRAME);
    assert_eq!(rt.state.shell.composer.text, "antes\n#shield #");
    assert_eq!(tokens_in(&rt), ["shield"]);
}

#[test]
fn choosing_a_folder_is_undone_in_one_step() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "revisa #kinal-w");
    press(&mut rt, Key::Enter);
    rt.update(|s, _| s.shell.composer.undo());
    assert_eq!(rt.state.shell.composer.text, "revisa #kinal-w");
}

#[test]
fn the_picker_closes_when_the_caret_leaves_the_word() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "revisa #kin");
    assert!(shown(&rt, "picker"));
    press(&mut rt, Key::Home);
    assert!(!shown(&rt, "picker"));
}

#[test]
fn a_message_that_comes_back_does_not_move_the_caret() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "nuevo");
    rt.state.shell.composer.set_caret(0);
    super::restore(&mut rt.state, rejected("anterior"));
    press(&mut rt, Key::Text("lo ".into()));
    assert_eq!(rt.state.shell.composer.text, "anterior\nlo nuevo");
}

#[test]
fn a_dismissed_picker_stays_closed_until_another_word_starts() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "#kin");
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Text("a".into()));
    assert!(!shown(&rt, "picker"));
    press(&mut rt, Key::Text(" #sh".into()));
    assert!(shown(&rt, "pick-shield"));

    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "#kin");
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Text("#kin".into()));
    assert!(shown(&rt, "pick-kinal-web"));
}

#[test]
fn the_picker_closes_with_escape_and_outside_press() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "#");
    assert!(shown(&rt, "picker"));
    press(&mut rt, Key::Escape);
    assert!(rt.state.shell.picker.is_none());
    press(&mut rt, Key::Text(" #".into()));
    assert!(shown(&rt, "picker"));
    rt.click("topbar");
    assert!(rt.state.shell.picker.is_none());
}

#[test]
fn enter_sends_and_clears_the_composer() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "hola");
    press(&mut rt, Key::Enter);
    assert!(rt.state.shell.composer.text.is_empty());
    assert_eq!(
        sent(&rt),
        [Command::Send {
            text: "hola".into(),
            reply_to: None,
            attachments: Vec::new(),
        }]
    );
    press(&mut rt, Key::Enter);
    assert_eq!(sent(&rt).len(), 1);
}

#[test]
fn the_shell_follows_the_language_at_once() {
    let mut rt = demo(|_| {});
    assert!(rt.find_by_role("button", "Send message").is_ok());
    rt.update(|s, _| s.edit_offline(|w| w.settings.general.language = "es".into()));
    rt.frame(FRAME);
    assert!(rt.find_by_role("button", "Enviar mensaje").is_ok());
    hover(&mut rt, "msg-m1");
    rt.click("msg-m1-copy");
    assert_eq!(rt.state.toasts.last().map(|t| &*t.text), Some("Copiado"));
}

#[test]
fn hovering_a_message_shows_only_its_actions() {
    let mut rt = demo(|_| {});
    assert!(!shown(&rt, "msg-m1-copy"));
    hover(&mut rt, "msg-m1");
    for key in ["msg-m1-copy", "msg-m1-edit", "msg-m1-reply", "msg-m1-more"] {
        assert!(shown(&rt, key), "{key}");
    }
    assert!(!shown(&rt, "msg-m2-copy"));
    hover(&mut rt, "msg-m2");
    for key in ["msg-m2-copy", "msg-m2-reply", "msg-m2-regen", "msg-m2-more"] {
        assert!(shown(&rt, key), "{key}");
    }
    assert!(!shown(&rt, "msg-m2-edit") && !shown(&rt, "msg-m1-copy"));
}

#[test]
fn replying_adds_a_removable_strip() {
    let mut rt = demo(|_| {});
    hover(&mut rt, "msg-m2");
    rt.click("msg-m2-reply");
    assert_eq!(rt.state.shell.reply_to.as_deref(), Some("m2"));
    assert!(shown(&rt, "reply-strip"));
    rt.click("reply-close");
    assert!(!shown(&rt, "reply-strip"));
}

#[test]
fn typing_continues_after_sending() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "uno");
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Text("dos".into()));
    assert_eq!(rt.state.shell.composer.text, "dos");
    rt.click("composer-send");
    rt.frame(FRAME);
    press(&mut rt, Key::Text("tres".into()));
    assert_eq!(rt.state.shell.composer.text, "tres");
}

#[test]
fn a_reply_names_the_message_it_answers() {
    let mut rt = demo(|_| {});
    hover(&mut rt, "msg-m2");
    rt.click("msg-m2-reply");
    type_in(&mut rt, composer::COMPOSER, "sigue");
    rt.click("composer-send");
    assert_eq!(
        sent(&rt),
        [Command::Send {
            text: "sigue".into(),
            reply_to: Some("m2".into()),
            attachments: Vec::new(),
        }]
    );
    assert!(!shown(&rt, "reply-strip"));
}

#[test]
fn saving_an_edit_and_regenerating_reach_the_daemon() {
    let mut rt = demo(|_| {});
    hover(&mut rt, "msg-m5");
    rt.click("msg-m5-edit");
    type_in(&mut rt, "msg-edit-input", " Gracias.");
    rt.click("msg-edit-save");
    hover(&mut rt, "msg-m6");
    rt.click("msg-m6-regen");
    let commands = sent(&rt);
    assert!(
        matches!(&commands[0], Command::Edit { id, text } if id == "m5" && text.contains("Gracias."))
    );
    assert_eq!(commands[1], Command::Regenerate { id: "m6".into() });
}

fn rejected(text: &str) -> Workspace {
    Workspace::Chat(Command::Send {
        text: text.into(),
        reply_to: Some("m2".into()),
        attachments: Vec::new(),
    })
}

#[test]
fn a_rejected_message_returns_above_the_draft_and_keeps_focus() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "nuevo");
    super::restore(&mut rt.state, rejected("anterior"));
    rt.frame(FRAME);
    assert_eq!(rt.state.shell.composer.text, "anterior\nnuevo");
    assert_eq!(rt.state.shell.reply_to.as_deref(), Some("m2"));
    press(&mut rt, Key::Text("!".into()));
    assert_eq!(rt.state.shell.composer.text, "anterior\nnuevo!");
}

#[test]
fn a_rejected_edit_reopens_its_editor() {
    let mut rt = demo(|_| {});
    let command = Command::Edit {
        id: "m1".into(),
        text: "corregido".into(),
    };
    super::restore(&mut rt.state, Workspace::Chat(command.clone()));
    rt.frame(FRAME);
    rt.click("msg-edit-save");
    assert_eq!(sent(&rt), [command]);
}

#[test]
fn a_rejected_voice_note_can_be_sent_again() {
    let mut rt = demo(|_| {});
    let feeder = record(&mut rt);
    feeder.push_sine(440.0, 0.5, 16_000);
    rt.click("rec-send");
    let first = sent(&rt).remove(0);
    super::restore(&mut rt.state, Workspace::Chat(first.clone()));
    rt.frame(FRAME);
    assert!(shown(&rt, "rec-strip"));
    rt.click("rec-send");
    let Command::SendAudio { duration_ms, .. } = &sent(&rt)[1] else {
        panic!("no second note");
    };
    assert_eq!(*duration_ms, 1000);
}

#[test]
fn text_stays_in_the_composer_while_nothing_can_receive_it() {
    let mut rt = demo(|s| s.ready = false);
    type_in(&mut rt, composer::COMPOSER, "hola");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.shell.composer.text, "hola");
    assert!(sent(&rt).is_empty() && rt.state.toasts.last().is_some());
}

#[test]
fn a_reply_to_a_removed_message_is_sent_without_it() {
    let mut rt = demo(|s| s.shell.reply_to = Some("borrado".into()));
    type_in(&mut rt, composer::COMPOSER, "hola");
    press(&mut rt, Key::Enter);
    assert!(matches!(
        &sent(&rt)[0],
        Command::Send { reply_to: None, .. }
    ));
}

#[test]
fn message_actions_are_reachable_from_the_keyboard() {
    let mut rt = demo(|_| {});
    rt.update(|_, tx| tx.focus("msg-m6", true));
    rt.frame(FRAME);
    rt.frame(FRAME);
    assert!(shown(&rt, "msg-m6-copy"));
    press(&mut rt, Key::Up);
    rt.frame(FRAME);
    assert!(shown(&rt, "msg-m5-copy") && !shown(&rt, "msg-m6-copy"));
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Enter);
    assert!(rt.state.toasts.last().is_some());
}

#[test]
fn reusing_a_message_keeps_the_draft() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "borrador");
    hover(&mut rt, "msg-m5");
    rt.click("msg-m5-more");
    rt.click("msg-more-reuse");
    let text = &rt.state.shell.composer.text;
    assert!(text.starts_with("borrador\nGood. Now"), "{text}");
}

#[test]
fn an_unsaved_edit_is_not_replaced_by_another() {
    let mut rt = demo(|_| {});
    hover(&mut rt, "msg-m1");
    rt.click("msg-m1-edit");
    type_in(&mut rt, "msg-edit-input", "cambio");
    hover(&mut rt, "msg-m3");
    rt.click("msg-m3-edit");
    rt.click("msg-edit-save");
    assert!(
        matches!(&sent(&rt)[0], Command::Edit { id, text } if id == "m1" && text.contains("cambio"))
    );
}

#[test]
fn the_more_menu_survives_crossing_another_message() {
    let mut rt = demo(|_| {});
    hover(&mut rt, "msg-m5");
    rt.click("msg-m5-more");
    hover(&mut rt, "msg-m3");
    assert!(shown(&rt, "msg-more") && !shown(&rt, "msg-m3-more"));
    rt.click(composer::COMPOSER);
    rt.frame(FRAME);
    assert!(
        rt.state.shell.more.is_none()
            && rt.state.shell.hovered_message.is_none()
            && rt.state.shell.focused_message.is_none()
    );
}

#[test]
fn clicking_the_composer_closes_the_learning_popover_and_types_there() {
    let mut rt = demo(scenes::chief_learning_bg);
    rt.click("learning-indicator");
    rt.click(composer::COMPOSER);
    rt.frame(FRAME);
    press(&mut rt, Key::Text("hola".into()));
    assert!(!rt.state.shell.learning_open);
    assert_eq!(rt.state.shell.composer.text, "hola");
}

#[test]
fn the_learning_title_has_no_count_without_reviews() {
    let rt = demo(|s| s.shell.learning_open = true);
    let title = "Learning in the background · open memories and wiki";
    assert!(rt.find_by_role("button", title).is_ok());
}

#[test]
fn a_new_search_starts_at_the_first_folder() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "#");
    for _ in 0..3 {
        press(&mut rt, Key::Down);
    }
    type_in(&mut rt, "picker-search", "kin");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.shell.composer.text, "#kinal-app ");
}

#[test]
fn the_picker_works_where_the_caret_is() {
    let mut rt = demo(|_| {});
    type_in(&mut rt, composer::COMPOSER, "revisa el login");
    rt.state.shell.composer.set_caret("revisa ".len());
    press(&mut rt, Key::Text("#shi".into()));
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.shell.composer.text, "revisa #shield el login");
    press(&mut rt, Key::Text("y ".into()));
    assert_eq!(rt.state.shell.composer.text, "revisa #shield y el login");
}

#[test]
fn starting_never_shows_the_empty_state() {
    let mut state = AppState::with(mh_fixtures::empty());
    state.nav.bots_v2 = false;
    state.ready = false;
    let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(shown(&rt, "chat-starting") && !shown(&rt, "chat-welcome"));
    assert!(rt.state.startup_notice.is_none());
    rt.frame(1.0);
    assert!(
        rt.find_by_role("status", "Connecting to the daemon...")
            .is_ok()
    );
}

#[test]
fn a_restart_keeps_the_waiting_messages_and_the_draft() {
    let dir = tempfile::tempdir().unwrap();
    let mut rt = without_daemon(dir.path());
    type_in(&mut rt, composer::COMPOSER, "primero");
    press(&mut rt, Key::Enter);
    type_in(&mut rt, composer::COMPOSER, "#kinal-web segundo");
    rt.state.shell.editing = Some(Editing::new("m1".into(), "corregido".into()));
    rt.request_quit(QuitReason::User);
    drop(rt);

    let mut rt = without_daemon(dir.path());
    let waiting = "Message from you, waiting: primero";
    assert!(rt.find_by_role("listitem", waiting).is_ok());
    assert!(!shown(&rt, "waiting-1") && !shown(&rt, "chat-starting"));
    assert_eq!(rt.state.shell.composer.text, "#kinal-web segundo");
    let editing = rt.state.shell.editing.as_ref();
    assert_eq!(editing.map(|e| e.draft.text.as_str()), Some("corregido"));
    assert!(!shown(&rt, "connection-notice"));
    rt.frame(1.0);
    assert!(shown(&rt, "connection-notice"));

    rt.update(|_, tx| tx.focus("waiting-0", true));
    rt.frame(FRAME);
    let elements = rt.elements();
    let focused = elements.iter().find(|e| e.focus_visible);
    assert_eq!(focused.and_then(|e| e.key.as_deref()), Some("waiting-0"));
}

fn starts_in(folder: &Path) -> (Lang, bool) {
    let rt = without_daemon(folder);
    let placeholder = rt.find_by_role("textbox", texts::MESSAGE.get(Lang::Es));
    let lang = if placeholder.is_ok() {
        Lang::Es
    } else {
        Lang::En
    };
    let canvas = rt.elements().into_iter().find_map(|e| e.effective_fill);
    let dark = canvas == Some(crate::theme::tokens(true).canvas);
    (lang, dark)
}

fn synced(rt: &mut Runtime<AppState>, language: &str, theme: Theme) {
    rt.update(|s, _| {
        s.ready = true;
        s.edit_offline(|w| {
            w.settings.general.language = language.into();
            w.settings.general.theme = theme;
        });
    });
    rt.frame(FRAME);
}

#[test]
fn a_start_looks_like_the_last_synced_settings_until_the_first_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(starts_in(dir.path()), (Lang::En, true));
    let mut rt = without_daemon(dir.path());
    synced(&mut rt, "es", Theme::Light);
    assert_eq!(starts_in(dir.path()), (Lang::Es, false));

    let mut rt = without_daemon(dir.path());
    synced(&mut rt, "es", Theme::Dark);
    assert_eq!(starts_in(dir.path()), (Lang::Es, true));
    synced(&mut rt, "en", Theme::Dark);
    assert_eq!((rt.state.lang(), rt.state.dark()), (Lang::En, true));
    assert_eq!(starts_in(dir.path()), (Lang::En, true));
}

#[test]
fn an_unknown_last_look_falls_back_to_the_default_without_a_notice() {
    let dir = tempfile::tempdir().unwrap();
    for (saved, look) in [
        ("{\"lang", (Lang::En, true)),
        (r#"{"language":"es","theme":"sepia"}"#, (Lang::Es, true)),
        (r#"{"language":"fr","theme":"light"}"#, (Lang::En, false)),
    ] {
        std::fs::write(dir.path().join("look.json"), saved).unwrap();
        assert_eq!(starts_in(dir.path()), look, "{saved}");
        assert!(without_daemon(dir.path()).state.toasts.last().is_none());
    }
}

#[test]
fn a_waiting_voice_note_is_shown_as_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut rt = without_daemon(dir.path());
    rt.update(|s, _| {
        s.client.send(Workspace::Chat(Command::SendAudio {
            mime: "audio/wav".into(),
            data_b64: String::new(),
            duration_ms: 4200,
            reply_to: None,
        }));
    });
    rt.frame(FRAME);
    let waiting = "Message from you, waiting: Voice message";
    assert!(rt.find_by_role("listitem", waiting).is_ok() && shown(&rt, "voice"));
}

#[test]
fn a_reply_sent_before_the_first_snapshot_keeps_its_target() {
    let dir = tempfile::tempdir().unwrap();
    let mut rt = without_daemon(dir.path());
    rt.state.shell.reply_to = Some("m2".into());
    type_in(&mut rt, composer::COMPOSER, "sigue");
    assert!(shown(&rt, "reply-strip"));
    press(&mut rt, Key::Enter);
    let queued: Vec<_> = rt.state.client.queued().cloned().collect();
    assert_eq!(queued, [rejected("sigue")]);
}

#[test]
fn editing_a_message_can_be_cancelled_with_escape() {
    let mut rt = demo(|_| {});
    hover(&mut rt, "msg-m1");
    rt.click("msg-m1-edit");
    assert!(shown(&rt, "msg-edit-input"));
    rt.click("msg-edit-input");
    press(&mut rt, Key::Escape);
    assert!(rt.state.shell.editing.is_none());
}

#[test]
fn copying_shows_a_toast_that_expires() {
    let mut rt = demo(|_| {});
    hover(&mut rt, "msg-m1");
    rt.click("msg-m1-copy");
    assert!(rt.state.toasts.last().is_some());
    rt.frame(4.0);
    assert!(rt.state.toasts.last().is_some());
    rt.frame(6.0);
    assert!(rt.state.toasts.last().is_none());
}

#[test]
fn the_usage_popover_toggles_and_closes() {
    let mut rt = demo(|_| {});
    rt.click("usage-google");
    assert!(shown(&rt, "usage-row-openai"));
    rt.click("usage-openai");
    assert!(rt.state.shell.usage.is_none());
    rt.click("usage-google");
    press(&mut rt, Key::Escape);
    assert!(rt.state.shell.usage.is_none());
    rt.click("usage-google");
    rt.click("msg-m5");
    assert!(rt.state.shell.usage.is_none());
}

#[test]
fn a_usage_window_that_already_reset_says_nothing_about_it() {
    let expected = [
        ["5-hour", "Provider usage: Anthropic · 68% used"],
        ["5 horas", "Uso de Anthropic · 68% usado"],
    ];
    for (lang, [window, ring]) in Lang::ALL.into_iter().zip(expected) {
        let mut rt = demo(|s| {
            let now = s.frozen_now.unwrap();
            s.edit_offline(|w| {
                w.settings.general.language = lang.code().into();
                let anthropic = &mut w.providers.providers[0];
                let usage = anthropic.usage.as_mut().unwrap();
                usage.resets_at = Some(now - 1);
                if let Some(first) = usage.windows.first_mut() {
                    first.resets_at = Some(now - 1);
                }
            });
        });
        assert!(rt.find_by_role("button", ring).is_ok(), "{lang:?}");
        rt.click("usage-anthropic");
        rt.frame(FRAME);
        let mut shown = rt.elements().into_iter();
        assert!(shown.any(|e| e.text.as_deref() == Some(window)), "{lang:?}");
    }
}

#[test]
fn the_learning_popover_switches_tabs_and_closes() {
    let mut rt = demo(scenes::chief_learning_bg);
    rt.click("learning-indicator");
    assert!(shown(&rt, "learning-mem-shield"));
    rt.click("learning-wiki");
    assert!(shown(&rt, "learning-wiki-shield") && !shown(&rt, "learning-mem-shield"));
    press(&mut rt, Key::Escape);
    assert!(!rt.state.shell.learning_open);
    rt.click("learning-indicator");
    rt.click("learning-close");
    assert!(!rt.state.shell.learning_open);
    rt.click("learning-indicator");
    rt.click("composer-input");
    assert!(!rt.state.shell.learning_open);
    rt.click("learning-indicator");
    rt.click("learning-indicator");
    assert!(!rt.state.shell.learning_open);
}

#[test]
fn the_learning_indicator_hides_when_nothing_is_reviewed() {
    let rt = demo(|_| {});
    assert!(!shown(&rt, "learning-indicator"));
}

fn record(rt: &mut Runtime<AppState>) -> AudioInputFeeder {
    let mut feeder = None;
    rt.update(|s, tx| {
        recording::start_with(s, tx, |config, opened| {
            let (stream, feed) =
                AudioInputStream::open_synthetic(config).expect("synthetic stream");
            feeder = Some(feed);
            opened.send(Ok(stream)).expect("a waiting recording");
        });
    });
    rt.frame(FRAME);
    feeder.expect("synthetic microphone")
}

#[test]
fn recording_replaces_the_composer_and_cancel_restores_it() {
    let mut rt = demo(|_| {});
    let feeder = record(&mut rt);
    feeder.push_sine(440.0, 0.5, 16_000);
    rt.frame(1.0);
    assert!(shown(&rt, "rec-strip") && !shown(&rt, composer::COMPOSER));
    rt.click("rec-cancel");
    assert!(shown(&rt, composer::COMPOSER) && !shown(&rt, "rec-strip"));
    assert!(sent(&rt).is_empty());
}

#[test]
fn a_recording_is_sent_as_wav() {
    let mut rt = demo(|_| {});
    let feeder = record(&mut rt);
    feeder.push_sine(440.0, 0.5, 16_000);
    rt.click("rec-send");
    let commands = sent(&rt);
    let [
        Command::SendAudio {
            mime,
            data_b64,
            duration_ms,
            reply_to: None,
        },
    ] = &commands[..]
    else {
        panic!("{commands:?}");
    };
    assert_eq!((mime.as_str(), *duration_ms), ("audio/wav", 1000));
    assert!(data_b64.starts_with("UklGR"));
}

#[test]
fn an_empty_recording_sends_nothing() {
    let mut rt = demo(|_| {});
    record(&mut rt);
    rt.click("rec-send");
    assert_eq!(
        rt.state.toasts.last().map(|t| t.text.as_str()),
        Some("Nothing was recorded")
    );
    record(&mut rt).disconnect("unplugged");
    rt.frame(FRAME);
    assert!(rt.state.shell.recording.is_none());
    assert!(sent(&rt).is_empty());
}

#[test]
fn a_disconnected_microphone_keeps_what_was_recorded() {
    let mut rt = demo(|_| {});
    let feeder = record(&mut rt);
    feeder.push_sine(440.0, 0.5, 16_000);
    feeder.disconnect("unplugged");
    rt.frame(FRAME);
    assert!(shown(&rt, "rec-strip") && sent(&rt).is_empty());
    press(&mut rt, Key::Enter);
    assert!(matches!(
        &sent(&rt)[..],
        [Command::SendAudio {
            duration_ms: 1000,
            ..
        }]
    ));
}

#[test]
fn a_recording_stops_at_the_limit_and_waits_for_the_owner() {
    let mut rt = demo(|_| {});
    let feeder = record(&mut rt);
    feeder.push_sine(440.0, 0.5, 300 * 16_000);
    rt.frame(FRAME);
    feeder.push_sine(440.0, 0.5, 16_000);
    rt.frame(FRAME);
    assert!(shown(&rt, "rec-strip") && sent(&rt).is_empty());
    rt.click("rec-send");
    assert!(matches!(
        &sent(&rt)[..],
        [Command::SendAudio {
            duration_ms: 300_000,
            ..
        }]
    ));
}

#[test]
fn topbar_omits_panel_toggle_and_settings_button_opens_settings() {
    let mut rt = demo(|_| {});
    assert!(!shown(&rt, "topbar-panel"));
    rt.click("topbar-settings");
    assert!(rt.state.nav.settings.is_some());
}

#[test]
fn keep_awake_sits_between_the_usage_rings_and_journeys() {
    let mut rt = demo(|_| {});
    let [rings, button, journeys] =
        ["usage-halos", "topbar-keep-awake", "topbar-journeys"].map(|key| element(&rt, key).rect);
    assert!(rings[0] + rings[2] <= button[0]);
    assert!(button[0] + button[2] <= journeys[0]);
    assert_eq!(button[1..], journeys[1..]);

    rt.state.keep_awake = Controller::for_test(KeepAwakeStatus {
        supported: false,
        active: false,
        issue: None,
    });
    rt.update(|_, _| ());
    rt.frame(FRAME);
    assert!(!shown(&rt, "topbar-keep-awake"));
}

#[test]
fn keep_awake_waits_for_the_system_before_it_changes() {
    let (allow, allowed) = channel::<()>();
    let mut fake = Fake::default();
    fake.during_start = Mutex::new(Some(Box::new(move || allowed.recv().unwrap())));
    let (controller, wakes) = Controller::with_fake(fake);
    let mut rt = demo(|_| {});
    rt.state.keep_awake = controller;
    let shows = |rt: &Runtime<AppState>, active: bool| {
        let help = ["Keep awake (off)", "Keep awake (on)"][usize::from(active)];
        assert_eq!(element(rt, "topbar-keep-awake").help.as_deref(), Some(help));
        assert_eq!(shown(rt, "keep-awake-on"), active);
        assert_eq!(shown(rt, "keep-awake-off"), !active);
        assert!(!shown(rt, "keep-awake-dot"));
    };
    shows(&rt, false);

    rt.click("topbar-keep-awake");
    rt.settle_all();
    rt.frame(FRAME);
    let button = element(&rt, "topbar-keep-awake");
    assert!(button.disabled && button.busy);
    assert_eq!(button.opacity, 0.6);
    rt.click("topbar-keep-awake");
    rt.frame(FRAME);
    shows(&rt, false);

    allow.send(()).unwrap();
    wakes.recv().unwrap();
    rt.frame(FRAME);
    shows(&rt, true);
    let button = element(&rt, "topbar-keep-awake");
    assert!(!button.disabled && !button.busy);
    assert_eq!(button.fill, rt.state.tokens().selected);
    assert!(!shown(&rt, "keep-awake-dot"));

    rt.click("topbar-keep-awake");
    wakes.recv().unwrap();
    rt.frame(FRAME);
    shows(&rt, false);
}

#[test]
fn quitting_lets_the_computer_sleep_again() {
    let (controller, wakes) = Controller::with_fake(Fake::default());
    let mut rt = demo(|_| {});
    rt.state.keep_awake = controller;
    rt.click("topbar-keep-awake");
    wakes.recv().unwrap();
    rt.frame(FRAME);
    assert!(rt.state.keep_awake.status().active);
    rt.request_quit(QuitReason::User);
    assert!(!rt.state.keep_awake.status().active);
}

#[test]
fn keep_awake_says_why_it_did_not_change() {
    let failed = KeepAwakeIssue::Failed {
        message: "caffeinate did not start".into(),
    };
    let expected = [
        (
            KeepAwakeIssue::Cancelled,
            [
                "Keep awake (authorization cancelled)",
                "Mantener despierto (autorización cancelada)",
            ],
        ),
        (
            failed,
            [
                "Keep awake (caffeinate did not start)",
                "Mantener despierto (caffeinate did not start)",
            ],
        ),
    ];
    for (issue, helps) in expected {
        for ((lang, help), active) in Lang::ALL.into_iter().zip(helps).zip([false, true]) {
            let rt = demo(|s| {
                s.edit_offline(|w| w.settings.general.language = lang.code().into());
                s.keep_awake = Controller::for_test(KeepAwakeStatus {
                    supported: true,
                    active,
                    issue: Some(issue.clone()),
                });
            });
            let name = texts::KEEP_AWAKE.get(lang);
            assert!(rt.find_by_role("button", name).is_ok(), "{lang:?}");
            let button = element(&rt, "topbar-keep-awake");
            assert_eq!(button.help.as_deref(), Some(help));
            assert!(!shown(&rt, "keep-awake-dot"));
            assert_eq!(shown(&rt, "keep-awake-on"), active);
        }
    }
}

#[test]
fn the_composer_switches_provider_model_and_effort() {
    let mut rt = demo(|_| {});
    assert!(
        rt.find_by_role("button", "Provider and effort: Claude Haiku 4.5 · High")
            .is_ok()
    );
    rt.click(composer::PROVIDER_TRIGGER);
    rt.frame(FRAME);
    assert!(shown(&rt, composer::PROVIDER_MENU));
    rt.click("composer-model-claude-sonnet-4.6");
    rt.frame(FRAME);
    assert!(
        rt.find_by_role("button", "Provider and effort: Claude Sonnet 4.6 · High")
            .is_ok()
    );
    rt.click("composer-provider-google");
    rt.frame(FRAME);
    assert_eq!(rt.state.client.state().settings.chief.provider, "google");
    assert!(
        rt.find_by_role("button", "Provider and effort: Gemini 3 Flash · High")
            .is_ok()
    );
    rt.click("composer-effort-low");
    rt.frame(FRAME);
    assert_eq!(rt.state.client.state().settings.chief.effort, "low");
    assert!(
        rt.find_by_role("button", "Provider and effort: Gemini 3 Flash · Low")
            .is_ok()
    );
}
#[test]
fn a_route_chip_opens_its_agent() {
    let mut rt = demo(|s| {
        s.edit_offline(|w| {
            w.agents.agents = vec![Agent {
                id: "brisa".into(),
                name: "Brisa".into(),
                folder: "aspire-api".into(),
                provider: "anthropic".into(),
                model: None,
                effort: None,
                task: String::new(),
                status: Status::Done,
                started_at: 0,
                finished_at: None,
                progress: None,
                output: String::new(),
                answer: String::new(),
                approved: false,
                parent: None,
                avatar: AgentAvatar {
                    shape: "brisa".into(),
                    color: String::new(),
                    expression: None,
                },
                inspector: None,
                profile_id: None,
                group: None,
                activity: None,
                plan: Vec::new(),
                messages: Vec::new(),
                total_messages: 0,
                has_more_messages: false,
                archived: false,
                recovered: false,
                tool_count: 0,
                thinking_count: 0,
                activity_rev: 0,
                bot: None,
            }];
        });
    });
    assert!(!shown(&rt, "route-m2-tito"));
    rt.click("route-m2-brisa");
    assert_eq!(rt.state.nav.drawer, Some(Drawer::Inspector("brisa".into())));
}

#[test]
fn a_failed_message_shows_its_error() {
    let rt = demo(|s| {
        s.edit_offline(|w| w.chat.messages[5].error = Some("El proveedor no respondió".into()));
    });
    assert!(
        rt.find_by_role("alert", "El proveedor no respondió")
            .is_ok()
    );
}

#[test]
fn composer_plus_attaches_files_shows_tiles_and_sends_without_text() {
    let dir = tempfile::tempdir().unwrap();
    let img_path = dir.path().join("shot.png");
    let doc_path = dir.path().join("spec.pdf");
    let png = include_bytes!("../panel/assets/rls.png");
    std::fs::write(&img_path, png).unwrap();
    std::fs::write(&doc_path, b"%PDF-1.7 test").unwrap();

    let mut rt = demo(|_| {});
    assert_eq!(
        element(&rt, "composer-add").help.as_deref(),
        Some("Attach files")
    );
    rt.update({
        let paths = vec![img_path.clone(), doc_path.clone()];
        move |s, tx| super::attachments::attach_paths(s, &paths, tx)
    });
    rt.frame(FRAME);
    assert!(shown(&rt, "composer-attachments"));
    assert!(shown(&rt, "composer-tile-1"));
    assert!(shown(&rt, "composer-tile-2"));

    rt.click("composer-tile-remove-2");
    rt.frame(FRAME);
    assert!(shown(&rt, "composer-tile-1"));
    assert!(!shown(&rt, "composer-tile-2"));

    rt.click("composer-send");
    rt.frame(FRAME);
    assert!(!shown(&rt, "composer-attachments"));
    let commands = sent(&rt);
    assert_eq!(commands.len(), 1);
    let Command::Send {
        text,
        reply_to,
        attachments,
    } = &commands[0]
    else {
        panic!("expected Command::Send");
    };
    assert!(text.is_empty());
    assert!(reply_to.is_none());
    assert_eq!(attachments.len(), 1);
    assert_eq!(attachments[0].name, "shot.png");
    assert_eq!(
        attachments[0].kind,
        mh_protocol::chat::AttachmentKind::Image
    );
}

#[test]
fn chat_renders_image_video_and_file_attachments_and_opens_lightbox() {
    let png = include_bytes!("../panel/assets/rls.png");
    let mut rt = demo(|s| {
        s.shell
            .attachments
            .stage_demo_bytes("/v1/chat/attachments/img1.png", png.to_vec());
        s.edit_offline(|w| {
            w.chat.messages[4].attachments = vec![
                mh_protocol::chat::Attachment {
                    id: "img1.png".into(),
                    kind: mh_protocol::chat::AttachmentKind::Image,
                    name: "mockup.png".into(),
                    mime: "image/png".into(),
                    size: png.len() as u64,
                    path: "/v1/chat/attachments/img1.png".into(),
                },
                mh_protocol::chat::Attachment {
                    id: "vid1.mp4".into(),
                    kind: mh_protocol::chat::AttachmentKind::Video,
                    name: "demo.mp4".into(),
                    mime: "video/mp4".into(),
                    size: 4_500_000,
                    path: "/v1/chat/attachments/vid1.mp4".into(),
                },
                mh_protocol::chat::Attachment {
                    id: "aud1.mp3".into(),
                    kind: mh_protocol::chat::AttachmentKind::File,
                    name: "voice-note.mp3".into(),
                    mime: "audio/mpeg".into(),
                    size: 420_000,
                    path: "/v1/chat/attachments/aud1.mp3".into(),
                },
                mh_protocol::chat::Attachment {
                    id: "doc1.pdf".into(),
                    kind: mh_protocol::chat::AttachmentKind::File,
                    name: "report.pdf".into(),
                    mime: "application/pdf".into(),
                    size: 12_400,
                    path: "/v1/chat/attachments/doc1.pdf".into(),
                },
                mh_protocol::chat::Attachment {
                    id: "pkg1.zip".into(),
                    kind: mh_protocol::chat::AttachmentKind::File,
                    name: "bundle.zip".into(),
                    mime: "application/zip".into(),
                    size: 8_400,
                    path: "/v1/chat/attachments/pkg1.zip".into(),
                },
            ];
        });
    });
    assert!(shown(&rt, "chat-img-img1.png"));
    assert!(shown(&rt, "chat-video-vid1.mp4"));
    assert!(shown(&rt, "chat-audio-aud1.mp3"));
    assert!(shown(&rt, "chat-pdf-doc1.pdf"));
    assert!(shown(&rt, "chat-file-pkg1.zip"));

    // Clicking play on an unavailable offline video transitions inline to the visible error state
    // with Retry and Open externally actions rather than failing silently.
    rt.click("chat-video-vid1.mp4-poster");
    rt.frame(FRAME);
    assert!(shown(&rt, "chat-video-vid1.mp4-retry"));
    assert!(shown(&rt, "chat-video-vid1.mp4-open-ext"));

    // Clicking Retry re-attempts playback cleanly without crashing.
    rt.click("chat-video-vid1.mp4-retry");
    rt.frame(FRAME);
    assert!(shown(&rt, "chat-video-vid1.mp4-retry"));

    rt.click("chat-img-img1.png");
    rt.frame(FRAME);
    assert!(shown(&rt, "attachment-lightbox"));
    let [sx, sy, sw, sh] = element(&rt, "lightbox-scrim").rect;
    assert_eq!((sx, sy, sw, sh), (0.0, 0.0, 1440.0, 900.0));
    let modal = element(&rt, "attachment-lightbox").rect;
    let [mx, my, mw, mh] = modal;
    assert!(
        mx >= 31.0 && my >= 31.0,
        "modal top-left clipped: {modal:?}"
    );
    assert!(
        mx + mw <= 1440.0 - 31.0 && my + mh <= 900.0 - 31.0,
        "modal bottom-right clipped: {modal:?}"
    );
    assert!(
        ((mx + mw / 2.0) - 720.0).abs() <= 2.0 && ((my + mh / 2.0) - 450.0).abs() <= 2.0,
        "modal not centered in 1440x900 viewport: {modal:?}"
    );
    let preview = element(&rt, "lightbox-preview").rect;
    let [px, py, pw, ph] = preview;
    assert!(
        px >= mx && py >= my && px + pw <= mx + mw + 0.5 && py + ph <= my + mh + 0.5,
        "preview outside modal: preview={preview:?} modal={modal:?}"
    );
    press(&mut rt, Key::Escape);
    rt.frame(FRAME);
    assert!(!shown(&rt, "attachment-lightbox"));
}

#[test]
fn attachment_lightbox_fits_and_centers_in_compact_viewport() {
    let png = include_bytes!("../panel/assets/rls.png");
    let mut state = AppState::demo();
    state
        .shell
        .attachments
        .stage_demo_bytes("/v1/chat/attachments/big.png", png.to_vec());
    state.shell.attachments.open_lightbox_demo(
        super::attachments::MediaItem::from_attachment(&mh_protocol::chat::Attachment {
            id: "big.png".into(),
            kind: mh_protocol::chat::AttachmentKind::Image,
            name: "tall-screen.png".into(),
            mime: "image/png".into(),
            size: png.len() as u64,
            path: "/v1/chat/attachments/big.png".into(),
        }),
        None,
    );
    let mut rt = crate::app_with(state).headless_runtime((980.0, 620.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.1);
    let modal = element(&rt, "attachment-lightbox").rect;
    let [mx, my, mw, mh] = modal;
    assert!(
        mx >= 31.0 && my >= 31.0,
        "compact clipped top-left: {modal:?}"
    );
    assert!(
        mx + mw <= 980.0 - 31.0 && my + mh <= 620.0 - 31.0,
        "compact clipped bottom-right: {modal:?}"
    );
    assert!(
        ((mx + mw / 2.0) - 490.0).abs() <= 2.0 && ((my + mh / 2.0) - 310.0).abs() <= 2.0,
        "compact modal not centered: {modal:?}"
    );
}

#[test]
fn typing_at_opens_agent_mention_menu_and_inserts_selected_agent() {
    let mut rt = demo(|_| {});
    rt.click(composer::COMPOSER);
    press(&mut rt, Key::Text("@".into()));
    assert!(shown(&rt, "picker"));
    assert!(!shown(&rt, "pick-mention-reviewer"));
    assert!(shown(&rt, "pick-mention-milo"));
    assert!(shown(&rt, "pick-mention-tito"));

    press(&mut rt, Key::Text("mil".into()));
    assert!(shown(&rt, "pick-mention-milo"));
    assert!(!shown(&rt, "pick-mention-tito"));

    press(&mut rt, Key::Enter);
    assert!(!shown(&rt, "picker"));
    assert_eq!(rt.state.shell.composer.text, "@Milo ");

    // Mid-word @ (like an email) never opens the mention menu
    press(&mut rt, Key::Text("user@example".into()));
    assert!(!shown(&rt, "picker"));
}

#[test]
fn copying_works_on_scrolled_and_error_only_messages() {
    let mut rt = demo(|s| {
        s.frozen_now = None;
        s.edit_offline(|w| {
            for i in 10..22 {
                w.chat.messages.push(Message {
                    id: format!("m{i}"),
                    role: if i % 2 == 0 {
                        mh_protocol::chat::Role::Owner
                    } else {
                        mh_protocol::chat::Role::Chief
                    },
                    text: format!(
                        "Message number {i} with enough text to wrap across lines in the chat stream."
                    ),
                    at: 1_700_000_000_000 + i * 1000,
                    routed: Vec::new(),
                    reply_to: None,
                    audio: None,
                    error: None,
                    attachments: Vec::new(),
                });
            }
            w.chat.messages.push(Message {
                id: "m-err".into(),
                role: mh_protocol::chat::Role::Chief,
                text: String::new(),
                at: 1_700_000_030_000,
                routed: Vec::new(),
                reply_to: None,
                audio: None,
                error: Some("the turn ended when the Slack safety rules rejected shell".into()),
                attachments: Vec::new(),
            });
        });
    });
    rt.frame(FRAME);
    rt.click(composer::COMPOSER);
    rt.frame(FRAME);

    let (mx, my) = rt.find("msg-m20").expect("msg-m20");
    rt.pointer_move(mx, my);
    rt.frame(FRAME);
    assert!(shown(&rt, "msg-m20-copy"));
    let [x, y, _w, h] = element(&rt, "msg-m20-copy").rect;
    assert!(
        h >= 24.0,
        "action hit target should span row height, got {h}"
    );
    rt.pointer_move(x + 4.0, y + h / 2.0);
    rt.frame(FRAME);
    rt.pointer_down(x + 4.0, y + h / 2.0);
    rt.frame(FRAME);
    rt.pointer_up(x + 4.0, y + h / 2.0);
    rt.frame(FRAME);
    assert_eq!(
        rt.take_copy_request().as_deref(),
        Some("Message number 20 with enough text to wrap across lines in the chat stream.")
    );
    assert_eq!(
        rt.state.toasts.last().map(|t| t.text.as_str()),
        Some("Copied")
    );

    let (ex, ey) = rt.find("msg-m-err").expect("msg-m-err");
    rt.pointer_move(ex, ey);
    rt.frame(FRAME);
    assert!(shown(&rt, "msg-m-err-copy"));
    let [cx, cy, cw, ch] = element(&rt, "msg-m-err-copy").rect;
    rt.pointer_move(cx + cw / 2.0, cy + ch / 2.0);
    rt.frame(FRAME);
    rt.pointer_down(cx + cw / 2.0, cy + ch / 2.0);
    rt.frame(FRAME);
    rt.pointer_up(cx + cw / 2.0, cy + ch / 2.0);
    rt.frame(FRAME);
    assert_eq!(
        rt.take_copy_request().as_deref(),
        Some("the turn ended when the Slack safety rules rejected shell")
    );
}

#[test]
fn typing_slash_opens_provider_commands_and_inserts_atomic_token() {
    let mut rt = demo(|s| {
        s.edit_offline(|w| w.settings.chief.provider = "anthropic".into());
    });
    rt.click(composer::COMPOSER);
    press(&mut rt, Key::Text("/".into()));
    assert!(shown(&rt, "picker"));
    assert!(shown(&rt, "pick-cmd-compact"));
    assert!(shown(&rt, "pick-cmd-goal"));
    assert!(!shown(&rt, "pick-cmd-resume"));

    press(&mut rt, Key::Text("comp".into()));
    assert!(shown(&rt, "pick-cmd-compact"));
    assert!(!shown(&rt, "pick-cmd-goal"));

    press(&mut rt, Key::Enter);
    assert!(!shown(&rt, "picker"));
    assert_eq!(rt.state.shell.composer.text, "/compact ");
    assert_eq!(tokens_in(&rt), ["/compact"]);

    // Backspace removes the space, then the atomic command token in one press.
    press(&mut rt, Key::Backspace);
    assert_eq!(rt.state.shell.composer.text, "/compact");
    press(&mut rt, Key::Backspace);
    assert_eq!(rt.state.shell.composer.text, "");

    // Mid-sentence slashes never trigger the command picker.
    press(&mut rt, Key::Text("see /home/user".into()));
    assert!(!shown(&rt, "picker"));

    // Selecting a command and sending transmits plain text.
    rt.update(|s, _| s.shell.composer = rune::TextEdit::default());
    rt.frame(FRAME);
    type_in(&mut rt, composer::COMPOSER, "/go");
    assert!(shown(&rt, "picker"));
    assert!(shown(&rt, "pick-cmd-goal"));
    press(&mut rt, Key::Tab);
    assert_eq!(rt.state.shell.composer.text, "/goal ");
    press(&mut rt, Key::Text("finish it".into()));
    assert_eq!(rt.state.shell.composer.text, "/goal finish it");
    press(&mut rt, Key::Enter);
    assert_eq!(
        sent(&rt),
        [Command::Send {
            text: "/goal finish it".into(),
            reply_to: None,
            attachments: Vec::new(),
        }]
    );
}

#[test]
fn slash_commands_follow_the_provider_of_agent_and_group_composers() {
    let mut rt = demo(|s| {
        s.edit_offline(|w| {
            w.settings.chief.provider = "anthropic".into();
            if let Some(brisa) = w.agents.agents.iter_mut().find(|a| a.id == "brisa") {
                brisa.provider = "google".into();
            }
        });
        s.nav.panel_open = true;
        s.nav.drawer = Some(Drawer::Inspector("brisa".into()));
    });
    rt.click("agent-chat-composer");
    press(&mut rt, Key::Text("/".into()));
    assert!(shown(&rt, "picker"));
    assert!(shown(&rt, "pick-cmd-plan"));
    assert!(!shown(&rt, "pick-cmd-code-review"));
    press(&mut rt, Key::Text("pl".into()));
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.panel.agent_composer("brisa").text, "/plan ");

    rt.update(|s, _| {
        s.nav.drawer = None;
        s.nav.panel_open = true;
        s.panel.bots.tab = crate::panel::bots::PanelTab::Bots;
        s.panel.bots.joined = Some(crate::panel::bots::JoinedSelection::BotGroup(
            "bot-group-growth".into(),
        ));
        s.panel.bots.group_tab = crate::panel::bots::BotGroupViewTab::Chat;
    });
    rt.frame(FRAME);
    rt.click("group-composer-input");
    press(&mut rt, Key::Text("/".into()));
    assert!(shown(&rt, "picker"));
    assert!(shown(&rt, "pick-cmd-compact"));
}

#[test]
fn inline_file_media_renders_image_video_audio_pdf_and_lightbox_navigation() {
    let png = include_bytes!("../panel/assets/checkout-after.png");
    let thumb = include_bytes!("../panel/assets/checkout-thumb.png");
    let pdf_page = include_bytes!("../panel/assets/onboarding.png");
    let img_path = "/home/demo/mockups/contact-sheet-all-8-creatives.png";
    let vid_path = "/home/demo/recordings/walkthrough.mp4";
    let aud_path = "/home/demo/audio/feedback.mp3";
    let pdf_path = "/home/demo/docs/launch-brief.pdf";
    let zip_path = "/home/demo/docs/export.zip";

    let mut rt = demo(|s| {
        s.shell.attachments.stage_demo(img_path, png.to_vec());
        s.shell.attachments.stage_demo(vid_path, thumb.to_vec());
        s.shell.attachments.stage_demo(pdf_path, pdf_page.to_vec());
        s.shell.attachments.stage_demo_info(mh_client::FsMediaInfo {
            path: pdf_path.into(),
            name: "launch-brief.pdf".into(),
            kind: Some("pdf".into()),
            mime: "application/pdf".into(),
            size: 512_000,
            previewable: true,
            page_count: Some(3),
        });
        s.edit_offline(|w| {
            let msg = w.chat.messages.iter_mut().find(|m| m.id == "m6").unwrap();
            msg.text = format!(
                "Assets ready:\n![](file://{img_path})\nClip: [walkthrough.mp4](file://{vid_path})\nVoice: file://{aud_path}\nSpec:\n![](file://{pdf_path})\nArchive:\n![](file://{zip_path})"
            );
        });
    });

    // Never leak raw file:// URLs into visible text.
    for el in rt.elements() {
        if let Some(t) = el.text.as_deref() {
            assert!(!t.contains("file://"), "leaked raw file:// in {t:?}");
        }
    }

    // Inline cards exist for image, video, audio, pdf, and unsupported fallback.
    assert!(rt.elements().iter().any(|e| {
        e.key
            .as_deref()
            .is_some_and(|k| k.starts_with("chat-file-img-"))
    }));
    assert!(rt.elements().iter().any(|e| {
        e.key
            .as_deref()
            .is_some_and(|k| k.starts_with("chat-file-video-"))
    }));
    assert!(rt.elements().iter().any(|e| {
        e.key
            .as_deref()
            .is_some_and(|k| k.starts_with("chat-file-audio-"))
    }));
    let pdf_key = rt
        .elements()
        .into_iter()
        .find_map(|e| e.key.filter(|k| k.starts_with("chat-file-pdf-")))
        .expect("pdf card key");
    assert!(rt.elements().iter().any(|e| {
        e.key
            .as_deref()
            .is_some_and(|k| k.starts_with("chat-file-fallback-"))
    }));

    // Clicking the PDF card opens the PDF lightbox with page navigation.
    rt.click(&pdf_key);
    rt.frame(FRAME);
    assert!(shown(&rt, "attachment-lightbox"));
    assert!(shown(&rt, "lightbox-pdf-nav"));
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Page 1 of 3"))
    );

    rt.click("lightbox-pdf-next");
    rt.frame(FRAME);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Page 2 of 3"))
    );

    press(&mut rt, Key::Left);
    rt.frame(FRAME);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Page 1 of 3"))
    );

    press(&mut rt, Key::Escape);
    rt.frame(FRAME);
    assert!(!shown(&rt, "attachment-lightbox"));
}

#[test]
fn media_safe_extension_ignores_malicious_alt_text_and_memoized_images_stay_resident() {
    let target = crate::ui::file_link::FileTarget {
        path: "/home/demo/mockups/shot.png".into(),
        line_start: None,
        line_end: None,
    };
    let fm = crate::ui::file_link::InlineFileMedia::local(
        target,
        Some("../../evil.sh".into()),
        Some(crate::ui::file_link::MediaKind::Image),
    );
    let item = super::attachments::MediaItem::from_file_media(&fm);
    assert_eq!(item.safe_extension().as_deref(), Some("png"));

    let no_ext = super::attachments::MediaItem::from_file_media(
        &crate::ui::file_link::InlineFileMedia::local(
            crate::ui::file_link::FileTarget {
                path: "/home/demo/mockups/README".into(),
                line_start: None,
                line_end: None,
            },
            Some("trick.exe".into()),
            None,
        ),
    );
    assert_eq!(no_ext.safe_extension(), None);

    // Visible memoized rows keep their loaded images resident across frames after release_undrawn.
    let png = include_bytes!("../panel/assets/checkout-after.png");
    let img_path = "/home/demo/mockups/resident.png";
    let mut rt = demo(|s| {
        s.shell.attachments.stage_demo(img_path, png.to_vec());
        s.edit_offline(|w| {
            let msg = w.chat.messages.iter_mut().find(|m| m.id == "m6").unwrap();
            msg.text = format!("![](file://{img_path})");
        });
    });
    assert!(rt.state.shell.attachments.held_image_count() >= 1);
    for _ in 0..4 {
        rt.frame(FRAME);
        assert!(
            rt.state.shell.attachments.held_image_count() >= 1,
            "visible memoized image was evicted across frame boundary"
        );
    }
}

#[test]
fn chief_remote_markdown_images_render_as_images_and_open_lightbox_and_url() {
    let png = include_bytes!("../panel/assets/checkout-after.png");
    let img1 = "https://is1-ssl.mzstatic.com/image/thumb/PurpleSource211/7.png/600x900bb.jpg";
    let img2 = "https://is1-ssl.mzstatic.com/image/thumb/PurpleSource211/9.png/600x900bb.jpg";
    let mut rt = demo(|s| {
        s.shell.attachments.stage_demo(img1, png.to_vec());
        s.shell.attachments.stage_demo(img2, png.to_vec());
        s.edit_offline(|w| {
            let msg = w.chat.messages.iter_mut().find(|m| m.id == "m6").unwrap();
            msg.text = format!(
                "### Colony Flow! · [App Store](https://apps.apple.com/us/app/id1)\n![Colony Flow 1]({img1})\n![Colony Flow 2]({img2})"
            );
        });
    });

    // Standalone remote image markdown must not leak raw ![...](https://...) syntax.
    for el in rt.elements() {
        if let Some(t) = el.text.as_deref() {
            assert!(!t.contains("!["), "leaked raw markdown image in {t:?}");
            assert!(
                !t.contains("600x900bb.jpg"),
                "leaked raw remote image URL in {t:?}"
            );
        }
    }

    let remote_keys: Vec<String> = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key.filter(|k| k.starts_with("chat-remote-img-")))
        .collect();
    assert_eq!(
        remote_keys.len(),
        2,
        "expected 2 rendered remote image cards"
    );

    // Clicking a remote image opens the lightbox and Open launches the remote URL.
    rt.click(&remote_keys[0]);
    rt.frame(FRAME);
    assert!(shown(&rt, "attachment-lightbox"));
    assert!(shown(&rt, "lightbox-copy-url"));
    rt.click("lightbox-open");
    assert_eq!(rt.take_url_requests(), [img1]);
}

#[test]
fn chief_subagents_pill_opens_popover_left_of_watchers_and_clears_when_idle() {
    use mh_protocol::chat::{ActivityKind, ChiefActivity, ChiefSubagent, SubagentRunStatus};

    let mut rt = demo(|s| {
        s.edit_offline(|w| {
            w.chat.chief_busy = true;
            w.chat.chief_subagents = vec![
                ChiefSubagent {
                    id: "sub-1".into(),
                    name: "Codebase Researcher".into(),
                    task: "Audit desktop chat".into(),
                    status: SubagentRunStatus::Running,
                    activity: Some(ChiefActivity {
                        kind: ActivityKind::Reading,
                        target: Some("drawer.rs".into()),
                    }),
                    started_at: 1000,
                    finished_at: None,
                },
                ChiefSubagent {
                    id: "sub-2".into(),
                    name: "Swift Contract Audit".into(),
                    task: "Verify iOS models".into(),
                    status: SubagentRunStatus::Done,
                    activity: None,
                    started_at: 900,
                    finished_at: Some(980),
                },
            ];
        });
    });

    assert!(shown(&rt, "chief-composer-subagents"));
    if shown(&rt, "watchers-trigger") {
        let sub_rect = element(&rt, "chief-composer-subagents").rect;
        let watch_rect = element(&rt, "watchers-trigger").rect;
        assert!(
            sub_rect[0] + sub_rect[2] <= watch_rect[0] + 1.0,
            "chief subagents pill ({sub_rect:?}) must be left of watchers ({watch_rect:?})"
        );
    }

    rt.click("chief-composer-subagents");
    rt.frame(FRAME);
    assert!(shown(&rt, "chief-subagents-popover"));
    let all_text: String = rt
        .elements()
        .iter()
        .filter_map(|e| e.text.as_deref())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(all_text.contains("Codebase Researcher"), "{all_text}");
    assert!(all_text.contains("Swift Contract Audit"), "{all_text}");

    // Clearing subagents removes the pill and closes the popover, and a new turn
    // must not auto-reopen the popover unprompted.
    rt.update(|s, _| {
        s.edit_offline(|w| {
            w.chat.chief_busy = false;
            w.chat.chief_subagents.clear();
        });
    });
    rt.frame(FRAME);
    assert!(!shown(&rt, "chief-composer-subagents"));
    assert!(!shown(&rt, "chief-subagents-popover"));

    rt.update(|s, _| {
        s.edit_offline(|w| {
            w.chat.chief_busy = true;
            w.chat.chief_subagents = vec![ChiefSubagent {
                id: "sub-next".into(),
                name: "Next Turn Audit".into(),
                task: "Check release".into(),
                status: SubagentRunStatus::Running,
                activity: None,
                started_at: 2000,
                finished_at: None,
            }];
        });
    });
    rt.frame(FRAME);
    assert!(shown(&rt, "chief-composer-subagents"));
    assert!(!shown(&rt, "chief-subagents-popover"));
}

#[test]
fn chief_chat_with_many_long_multiline_messages_opens_anchored_at_bottom() {
    use mh_protocol::chat::Role;

    let long_reply = "Detailed investigation summary across daemon, desktop, and iOS companion.\n\n\
        1. Protocol fields use #[serde(default)] for 0.0.6 backwards compatibility.\n\
        2. Desktop virtual list keeps 60/120fps with row memoization.\n\
        3. iOS companion stays anchored at the bottom on initial open without blanking.\n\
        4. No raw provider internals or ACP labels appear anywhere in the interface.";

    let rt = demo(|s| {
        s.edit_offline(|w| {
            w.chat.messages = (0..22)
                .map(|i| Message {
                    id: format!("chief-tall-{i}"),
                    role: if i % 2 == 0 { Role::Owner } else { Role::Chief },
                    text: format!("Chief message #{i}\n\n{long_reply}"),
                    at: 1_700_000_000_000 + (i as i64) * 60_000,
                    reply_to: None,
                    attachments: Vec::new(),
                    audio: None,
                    routed: Vec::new(),
                    error: None,
                })
                .collect();
        });
    });

    assert!(
        shown(&rt, "msg-chief-tall-21"),
        "Chief chat must show the latest tall message immediately on open"
    );
    let scroll_rect = element(&rt, "chat-scroll").rect;
    let last_rect = element(&rt, "msg-chief-tall-21").rect;
    let scroll_bottom = scroll_rect[1] + scroll_rect[3];
    let last_bottom = last_rect[1] + last_rect[3];
    assert!(
        last_bottom <= scroll_bottom + 2.0 && last_bottom > scroll_rect[1],
        "last_rect={last_rect:?}, scroll_rect={scroll_rect:?}"
    );
}

#[test]
fn image_lightbox_supports_wheel_pinch_drag_double_click_keys_and_idle_zero_wakes() {
    use rune::{MagnifyEvent, WheelEvent};

    let png = include_bytes!("../panel/assets/rls.png");
    let mut rt = demo(|s| {
        s.shell
            .attachments
            .stage_demo_bytes("/v1/chat/attachments/zoom-test.png", png.to_vec());
        s.shell.attachments.open_lightbox_demo(
            super::attachments::MediaItem::from_attachment(&mh_protocol::chat::Attachment {
                id: "zoom-test.png".into(),
                kind: mh_protocol::chat::AttachmentKind::Image,
                name: "zoom-test.png".into(),
                mime: "image/png".into(),
                size: png.len() as u64,
                path: "/v1/chat/attachments/zoom-test.png".into(),
            }),
            None,
        );
    });
    // Settle initial decode & focus.
    rt.frame(0.1);
    rt.frame(0.1);

    assert!(shown(&rt, "attachment-lightbox"));
    assert!(shown(&rt, "lightbox-preview"));
    assert!(shown(&rt, "lightbox-preview-image"));
    assert!(shown(&rt, "lightbox-zoom-controls"));
    assert!(shown(&rt, "lightbox-zoom-in"));
    assert!(shown(&rt, "lightbox-zoom-out"));
    assert!(shown(&rt, "lightbox-zoom-reset"));
    assert!(rt.duplicate_keys().is_empty());

    let preview_rect = element(&rt, "lightbox-preview").rect;
    let [px, py, pw, ph] = preview_rect;
    let cx = px + pw * 0.5;
    let cy = py + ph * 0.5;
    let (scale0, pan0) = rt.state.shell.attachments.lightbox_zoom_for_test().unwrap();
    assert!((scale0 - 1.0).abs() < 1e-4);
    assert_eq!(pan0, [0.0, 0.0]);

    // Header button zoom in + reset.
    rt.click("lightbox-zoom-in");
    rt.frame(FRAME);
    let (scale_btn, _) = rt.state.shell.attachments.lightbox_zoom_for_test().unwrap();
    assert!(scale_btn > 1.3, "expected zoom in, got {scale_btn}");
    let zoomed_img_rect = element(&rt, "lightbox-preview-image").rect;
    assert!(
        zoomed_img_rect[2] > pw + 10.0 && zoomed_img_rect[3] > ph + 10.0,
        "zoomed image should grow inside viewport: {zoomed_img_rect:?} vs {preview_rect:?}"
    );
    assert_eq!(element(&rt, "lightbox-preview").rect, preview_rect);

    rt.click("lightbox-zoom-reset");
    rt.frame(FRAME);
    let (scale_reset, pan_reset) = rt.state.shell.attachments.lightbox_zoom_for_test().unwrap();
    assert!((scale_reset - 1.0).abs() < 1e-4);
    assert_eq!(pan_reset, [0.0, 0.0]);

    // Mouse wheel zooms in around cursor.
    let mut wheel = WheelEvent::new(0.0, 24.0);
    wheel.x = cx + pw * 0.2;
    wheel.y = cy - ph * 0.2;
    rt.wheel_event(wheel);
    rt.frame(FRAME);
    let (scale_wheel, _) = rt.state.shell.attachments.lightbox_zoom_for_test().unwrap();
    assert!(scale_wheel > 1.1, "expected wheel zoom, got {scale_wheel}");

    // Trackpad pinch (magnify) zooms further.
    let mut pinch = MagnifyEvent::new(0.4);
    pinch.x = cx;
    pinch.y = cy;
    rt.magnify_event(pinch);
    rt.frame(FRAME);
    let (scale_pinch, _) = rt.state.shell.attachments.lightbox_zoom_for_test().unwrap();
    assert!(
        scale_pinch > scale_wheel + 0.1,
        "expected pinch zoom > {scale_wheel}, got {scale_pinch}"
    );

    // Drag pans clamped strictly within zoomed bounds.
    rt.pointer_down(cx, cy);
    rt.pointer_move(cx + 5000.0, cy - 5000.0);
    rt.pointer_up(cx + 5000.0, cy - 5000.0);
    rt.frame(FRAME);
    let (scale_drag, pan_drag) = rt.state.shell.attachments.lightbox_zoom_for_test().unwrap();
    let max_x = ((pw * scale_drag - pw) * 0.5).max(0.0);
    let max_y = ((ph * scale_drag - ph) * 0.5).max(0.0);
    assert!(
        pan_drag[0] > 0.0 && pan_drag[0] <= max_x + 0.5,
        "pan_x out of bounds: {pan_drag:?}, max_x={max_x}"
    );
    assert!(
        pan_drag[1] < 0.0 && pan_drag[1] >= -max_y - 0.5,
        "pan_y out of bounds: {pan_drag:?}, max_y={max_y}"
    );

    // Cmd/Ctrl + =/-/0 controls the image lightbox without changing desktop font zoom.
    let base_font_zoom = rt.state.font_zoom_pct();
    let cmd_plus = KeyEvent {
        key: Key::Text("=".into()),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    };
    rt.key(cmd_plus);
    rt.frame(FRAME);
    assert_eq!(rt.state.font_zoom_pct(), base_font_zoom);
    let (scale_cmd, _) = rt.state.shell.attachments.lightbox_zoom_for_test().unwrap();
    assert!(scale_cmd > scale_drag);

    let cmd_zero = KeyEvent {
        key: Key::Text("0".into()),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    };
    rt.key(cmd_zero);
    rt.frame(FRAME);
    assert_eq!(rt.state.font_zoom_pct(), base_font_zoom);
    let (scale_cmd_reset, _) = rt.state.shell.attachments.lightbox_zoom_for_test().unwrap();
    assert!((scale_cmd_reset - 1.0).abs() < 1e-4);

    // Bare keyboard shortcuts (+, -, 0) work immediately with lightbox focused.
    press(&mut rt, Key::Text("+".into()));
    rt.frame(FRAME);
    let (scale_key_in, _) = rt.state.shell.attachments.lightbox_zoom_for_test().unwrap();
    assert!(scale_key_in > 1.3);
    press(&mut rt, Key::Text("-".into()));
    rt.frame(FRAME);
    let (scale_key_out, _) = rt.state.shell.attachments.lightbox_zoom_for_test().unwrap();
    assert!((scale_key_out - 1.0).abs() < 1e-4);

    // Double-click toggles zoom centered at click point and double-click again resets to fit.
    rt.pointer_down(cx + pw * 0.25, cy - ph * 0.25);
    rt.pointer_up(cx + pw * 0.25, cy - ph * 0.25);
    rt.frame(0.05);
    rt.pointer_down(cx + pw * 0.25, cy - ph * 0.25);
    rt.pointer_up(cx + pw * 0.25, cy - ph * 0.25);
    rt.frame(FRAME);
    let (scale_dbl, pan_dbl) = rt.state.shell.attachments.lightbox_zoom_for_test().unwrap();
    assert!(
        scale_dbl >= 1.9,
        "expected double-click zoom, got {scale_dbl}"
    );
    assert!(
        pan_dbl[0] < 0.0 && pan_dbl[1] > 0.0,
        "expected pan centered toward top-right tap: {pan_dbl:?}"
    );

    // At rest while zoomed, zero idle animation wakes are scheduled.
    rt.frame(0.5);
    assert!(
        rt.next_wake().is_none(),
        "zoomed image lightbox must schedule zero idle wakes"
    );

    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.frame(0.05);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.frame(FRAME);
    let (scale_dbl_reset, _) = rt.state.shell.attachments.lightbox_zoom_for_test().unwrap();
    assert!((scale_dbl_reset - 1.0).abs() < 1e-4);

    // Spanish labels render cleanly when language is switched.
    rt.update(|s, _| {
        s.edit_offline(|w| w.settings.general.language = "es".into());
    });
    rt.frame(FRAME);
    assert_eq!(
        element(&rt, "lightbox-zoom-reset").label.as_deref(),
        Some("Restablecer zoom")
    );
    assert_eq!(
        element(&rt, "lightbox-zoom-in").label.as_deref(),
        Some("Acercar")
    );
    assert_eq!(
        element(&rt, "lightbox-zoom-out").label.as_deref(),
        Some("Alejar")
    );

    // Escape closes the lightbox directly.
    press(&mut rt, Key::Escape);
    rt.frame(FRAME);
    assert!(!shown(&rt, "attachment-lightbox"));
}
