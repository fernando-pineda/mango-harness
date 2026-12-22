mod voice;

use std::net::{SocketAddr, TcpListener};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use mh_client::{Client, Config, Endpoint, Failure, Problem};
use mh_protocol::envelope::{BUILD, ClientKind};
use mh_protocol::{ClientMsg, PROTOCOL_VERSION, ServerMsg, UnixMs};
use serde_json::{Value, json};
use tungstenite::Message;

use super::*;
use crate::panel::actions;

const PATIENCE: Duration = Duration::from_secs(20);

struct Daemon {
    addr: SocketAddr,
    commands: Receiver<(u64, Command)>,
    uses: Receiver<bool>,
    says: Sender<ServerMsg>,
}

impl Daemon {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (sender, commands) = channel();
        let (used, uses) = channel();
        let (says, lines) = channel();
        thread::spawn(move || serve(&listener, &sender, &used, &lines));
        Self {
            addr,
            commands,
            uses,
            says,
        }
    }

    fn receive(&self) -> (u64, Command) {
        self.commands.recv_timeout(PATIENCE).unwrap()
    }

    fn answer(&self, id: u64, error: Option<&str>) {
        let error = error.map(Into::into);
        self.says.send(ServerMsg::Reply { id, error }).unwrap();
    }
}

fn serve(
    listener: &TcpListener,
    commands: &Sender<(u64, Command)>,
    uses: &Sender<bool>,
    says: &Receiver<ServerMsg>,
) -> Option<()> {
    let mut socket = tungstenite::accept(listener.accept().ok()?.0).ok()?;
    let text = |message: &ServerMsg| Message::text(serde_json::to_string(message).unwrap());
    let welcome = ServerMsg::Welcome {
        protocol: PROTOCOL_VERSION,
        build: BUILD.into(),
    };
    let snapshot = ServerMsg::Snapshot {
        seq: 1,
        state: Box::new(mh_fixtures::demo()),
    };
    for message in [welcome, snapshot] {
        socket.send(text(&message)).ok()?;
    }
    loop {
        let message = socket.read().ok()?;
        match serde_json::from_slice(&message.into_data()) {
            Ok(ClientMsg::Command { id, command }) => commands.send((id, command)).ok()?,
            Ok(ClientMsg::SetActive { active }) => {
                uses.send(active).ok()?;
                continue;
            }
            _ => continue,
        }
        loop {
            let message = says.recv().ok()?;
            socket.send(text(&message)).ok()?;
            if matches!(message, ServerMsg::Reply { .. }) {
                break;
            }
        }
    }
}

struct Linked {
    ui: Harness,
    wakes: Receiver<()>,
}

impl Linked {
    fn online(daemon: &Daemon, folder: &Path) -> Self {
        let endpoint = Endpoint {
            url: format!("http://{}", daemon.addr),
            token: "token".into(),
        };
        let (wake, wakes) = channel();
        let waker = Arc::new(move || {
            wake.send(()).ok();
        });
        let config = Config {
            outbox: Some(folder.into()),
            ..Config::new(endpoint, ClientKind::Desktop)
        };
        let mut state = AppState::demo();
        state.nav.panel_open = true;
        let app = crate::app_with(state);
        let mut rt = app.headless_runtime(WINDOW, Env::new(true, 1.0));
        rt.frame(0.0);
        rt.state.ready = false;
        rt.state.client = Client::connect(config, waker);
        rt.update(|s, tx| shell::open(s, folder, tx));
        let mut linked = Self {
            ui: Harness(rt),
            wakes,
        };
        linked.until(|s| s.client.online());
        linked
    }

    fn until(&mut self, done: impl Fn(&AppState) -> bool) {
        self.ui.0.frame(0.0);
        while !done(self.ui.state()) {
            self.wakes.recv_timeout(PATIENCE).unwrap();
            self.ui.0.frame(0.0);
        }
    }

    fn until_answered(&mut self) {
        self.until(|s| s.client.unanswered().next().is_none());
    }

    fn send(&mut self, note: &str) {
        open_note(&mut self.ui);
        self.ui.type_text(note);
        self.ui.click(request::SEND_KEY);
    }

    fn clear(&mut self, note: &str) {
        open_note(&mut self.ui);
        for _ in note.chars() {
            self.ui.press(Key::Backspace);
        }
        assert_eq!(self.note(), None);
    }

    fn open_gate(&mut self, daemon: &Daemon, id: &str) {
        let mut nori = self.ui.state().client.state().agents.agents[2].clone();
        if let Some(Inspector::Gate(gate)) = &mut nori.inspector {
            gate.id = id.into();
        }
        let event = Event::Agents(AgentEvent::AgentUpserted(Box::new(nori)));
        let opened = ServerMsg::Event { seq: 2, event };
        daemon.says.send(opened).unwrap();
        self.until(|s| s.client.state().agents.agents[2].gate_id().as_deref() == Some(id));
    }

    fn note(&self) -> Option<&str> {
        let draft = self.ui.state().panel.drafts.get("nori")?;
        (!draft.is_blank()).then_some(&draft.note.text)
    }
}

fn request(gate: &str, note: &str) -> Command {
    Command::Agents(AgentCommand::RequestChanges {
        agent: "nori".into(),
        gate: Some(gate.into()),
        note: note.into(),
    })
}

fn saved(folder: &Path) -> Option<Value> {
    let bytes = std::fs::read(folder.join("draft.json")).ok()?;
    let draft: Value = serde_json::from_slice(&bytes).unwrap();
    Some(draft["requests"].clone())
}

const GATE: &str = "gate-rls-audit";

#[test]
fn a_sent_note_stays_until_the_daemon_confirms_it() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    linked.send("Falta DELETE");
    let (id, command) = daemon.receive();
    assert_eq!(command, request(GATE, "Falta DELETE"));
    let kept = json!({ "nori": { "gate": GATE, "text": "Falta DELETE" } });
    assert_eq!(saved(dir.path()), Some(kept));

    open_note(&mut linked.ui);
    assert!(linked.ui.labels().contains("Waiting for confirmation"));
    linked.ui.press(Key::Enter);
    assert_eq!(linked.ui.state().client.unanswered().count(), 1);

    daemon.answer(id, None);
    linked.until_answered();
    assert_eq!(linked.note(), None);
    assert_eq!(saved(dir.path()), None);
}

#[test]
fn a_refused_note_stays_and_can_be_sent_again() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    linked.send("Falta DELETE");
    let (id, refused) = daemon.receive();
    daemon.answer(id, Some("ese gate ya no está abierto"));
    linked.until_answered();
    assert!(linked.ui.labels().contains("ese gate ya no está abierto"));
    assert_eq!(linked.note(), Some("Falta DELETE"));
    assert!(saved(dir.path()).is_some());

    linked.send("");
    assert_eq!(daemon.receive().1, refused);
}

#[test]
fn a_note_that_ran_out_of_time_stays_and_can_be_sent_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut ui = write_to_nori(dir.path(), "Falta DELETE");
    ui.0.update(|s, tx| {
        actions::send_request(s, "nori".into(), "Nori", tx);
        let failure = Failure {
            command: request(GATE, "Falta DELETE"),
            problem: Problem::Offline,
        };
        app::report_failure(s, failure, tx);
    });
    ui.0.frame(1.0);
    assert!(ui.labels().contains("there was no connection"));
    assert!(saved(dir.path()).is_some());

    open_note(&mut ui);
    ui.click(request::SEND_KEY);
    assert_eq!(ui.sent(), [(); 2].map(|()| request(GATE, "Falta DELETE")));
}

#[test]
fn a_refused_note_that_was_cleared_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    linked.send("Falta");
    let (id, _) = daemon.receive();
    linked.clear("Falta");
    daemon.answer(id, Some("ese gate ya no está abierto"));
    linked.until_answered();
    assert_eq!(linked.note(), Some("Falta"));
}

#[test]
fn an_edit_made_while_waiting_survives_the_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    linked.send("Falta DELETE");
    let (id, _) = daemon.receive();
    open_note(&mut linked.ui);
    linked.ui.type_text(" y pruebas");
    daemon.answer(id, None);
    linked.until_answered();
    assert_eq!(linked.note(), Some("Falta DELETE y pruebas"));
    linked.ui.click(request::SEND_KEY);
    assert_eq!(daemon.receive().1, request(GATE, "Falta DELETE y pruebas"));
}

#[test]
fn the_same_text_for_another_gate_survives_the_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    linked.send("Falta DELETE");
    let (id, _) = daemon.receive();
    linked.open_gate(&daemon, "gate-2");
    linked.clear("Falta DELETE");
    linked.ui.click("request-cancel");
    linked.ui.click(drawer::REQUEST_KEY);
    linked.ui.type_text("Falta DELETE");
    daemon.answer(id, None);
    linked.until_answered();
    assert_eq!(linked.note(), Some("Falta DELETE"));
    linked.ui.click(request::SEND_KEY);
    assert_eq!(daemon.receive().1, request("gate-2", "Falta DELETE"));
}

#[test]
fn leaving_a_waiting_note_does_not_keep_it_after_the_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    linked.send("Falta DELETE");
    let (id, _) = daemon.receive();
    linked.open_gate(&daemon, "gate-2");
    open_note(&mut linked.ui);
    linked.ui.click("request-cancel");
    daemon.answer(id, None);
    linked.until_answered();
    assert_eq!(linked.note(), None);
}

#[test]
fn a_note_without_an_answer_is_unsent_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    linked.send("Falta DELETE");
    daemon.receive();
    drop((linked, daemon));

    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    assert_eq!(linked.ui.state().client.unanswered().count(), 0);
    open_note(&mut linked.ui);
    assert!(linked.ui.labels().contains("Send to Nori"));
    linked.ui.type_text(" y pruebas");
    linked.ui.click(request::SEND_KEY);
    assert_eq!(daemon.receive().1, request(GATE, "Falta DELETE y pruebas"));
}

#[test]
fn a_note_sent_before_a_silent_update_still_waits_for_its_answer() {
    let dir = tempfile::tempdir().unwrap();
    let kept = json!({ "nori": { "gate": GATE, "text": "Falta DELETE" } });
    let draft = json!({ "text": "", "reply_to": null, "edit": null, "requests": kept });
    let issued_at = UNIX_EPOCH.elapsed().unwrap().as_millis() as UnixMs;
    let message = json!({ "command": request(GATE, "Falta DELETE"), "issued_at": issued_at });
    for (name, content) in [("draft.json", draft), ("message-1.json", message)] {
        std::fs::write(dir.path().join(name), content.to_string()).unwrap();
    }
    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    let (id, command) = daemon.receive();
    assert_eq!(command, request(GATE, "Falta DELETE"));
    open_note(&mut linked.ui);
    assert!(linked.ui.labels().contains("Waiting for confirmation"));
    daemon.answer(id, None);
    linked.until_answered();
    assert_eq!(linked.note(), None);
    assert_eq!(saved(dir.path()), None);
}
