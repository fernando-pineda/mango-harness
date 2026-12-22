use rune::{AudioInputError, QuitReason};

use super::*;
use crate::app::SettingsSection;
use crate::panel::voice::{self, DROP_KEY, SEND_KEY};

const REFUSED: &str = "no se entendió la nota de voz";
const TRANSCRIBING: &str = "Transcribing your voice message";

fn desk() -> Harness {
    let mut state = AppState::demo();
    state.nav.panel_open = true;
    let app = crate::app_with(state);
    let mut rt = app.headless_runtime(WINDOW, Env::new(true, 1.0));
    rt.frame(0.0);
    Harness(rt)
}

fn kept_voices(folder: &Path) -> Option<Value> {
    let bytes = std::fs::read(folder.join("request-voices.json")).ok()?;
    Some(serde_json::from_slice(&bytes).unwrap())
}

fn audio(command: &Command) -> (Option<&str>, &str) {
    let Command::Agents(AgentCommand::RequestChangesAudio {
        agent,
        gate,
        mime,
        data_b64,
    }) = command
    else {
        panic!("{command:?}");
    };
    assert_eq!((agent.as_str(), mime.as_str()), ("nori", "audio/wav"));
    (gate.as_deref(), data_b64)
}

fn holds_voice(ui: &Harness) -> bool {
    let draft = ui.state().panel.drafts.get("nori");
    draft.is_some_and(|draft| draft.voice.is_some())
}

fn close_gate(ui: &mut Harness) {
    let mut nori = ui.state().client.state().agents.agents[2].clone();
    nori.status = Status::Running;
    nori.inspector = None;
    ui.receive(&Event::Agents(AgentEvent::AgentUpserted(Box::new(nori))));
}

impl Linked {
    fn speak(&mut self) {
        open_note(&mut self.ui);
        self.ui.record(1);
        self.ui.click(SEND_KEY);
    }

    fn has_voice(&self) -> bool {
        holds_voice(&self.ui)
    }
}

#[test]
fn the_microphone_records_instead_of_the_note_and_leaves_it_as_it_was() {
    let mut ui = desk();
    open_note(&mut ui);
    ui.type_text("Falta DELETE");
    assert!(ui.shows(request::MIC_KEY));
    ui.record(2);
    assert!(ui.shows("request-strip") && !ui.shows(request::NOTE_KEY));
    assert!(ui.labels().contains("0:02"));
    ui.click(DROP_KEY);
    assert!(ui.shows(request::NOTE_KEY) && !ui.shows("request-strip"));
    assert!(ui.labels().contains("Falta DELETE") && ui.sent().is_empty());

    ui.record(1);
    ui.click(SEND_KEY);
    let [command] = ui.sent() else {
        panic!("{:?}", ui.sent());
    };
    let (gate, data) = audio(command);
    assert_eq!(gate, Some(GATE));
    assert!(data.starts_with("UklGR"));
}

#[test]
fn a_sent_recording_is_in_progress_on_its_agent_until_the_daemon_confirms_it() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    linked.speak();
    let (id, command) = daemon.receive();
    let (_, data) = audio(&command);
    let kept = json!({ "nori": { "gate": GATE, "audio": data } });
    assert!(kept_voices(dir.path()) == Some(kept));
    assert_eq!(inspected(&linked.ui), None);
    assert!(linked.ui.labels().contains(TRANSCRIBING));

    open_note(&mut linked.ui);
    linked.ui.click(SEND_KEY);
    linked.ui.click(DROP_KEY);
    assert_eq!(linked.ui.state().client.unanswered().count(), 1);
    assert!(linked.has_voice());

    daemon.answer(id, None);
    linked.until_answered();
    assert!(!linked.has_voice() && !linked.ui.labels().contains(TRANSCRIBING));
    assert!(kept_voices(dir.path()).is_none());
}

#[test]
fn a_refused_recording_says_why_and_can_be_sent_again_or_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    linked.speak();
    let (id, refused) = daemon.receive();
    daemon.answer(id, Some(REFUSED));
    linked.until_answered();
    let row = "Gate · Your voice message was not delivered";
    assert!(linked.ui.labels().contains(row));

    linked.ui.0.frame(10.0);
    open_note(&mut linked.ui);
    assert!(linked.ui.labels().contains(REFUSED));
    linked.ui.click(SEND_KEY);
    let (id, again) = daemon.receive();
    assert!(again == refused);
    daemon.answer(id, Some(REFUSED));
    linked.until_answered();

    open_note(&mut linked.ui);
    linked.ui.click(DROP_KEY);
    assert!(linked.ui.shows(request::NOTE_KEY) && !linked.has_voice());
    assert!(kept_voices(dir.path()).is_none());
}

#[test]
fn a_confirmed_recording_leaves_the_written_note() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    open_note(&mut linked.ui);
    linked.ui.type_text("Falta DELETE");
    linked.ui.escape();
    linked.ui.escape();
    linked.speak();
    let (id, _) = daemon.receive();
    daemon.answer(id, None);
    linked.until_answered();
    assert!(!linked.has_voice());
    assert_eq!(linked.note(), Some("Falta DELETE"));
}

#[test]
fn leaving_the_gate_stops_the_microphone_and_keeps_what_was_said() {
    let mut ui = desk();
    open_note(&mut ui);
    let feeder = ui.record(1);
    assert!(crate::panel::is_recording(ui.state()));
    ui.click(drawer::CLOSE_KEY);
    assert!(!crate::panel::is_recording(ui.state()));
    feeder.push_sine(440.0, 0.5, 16_000);
    open_note(&mut ui);
    let labels = ui.labels();
    assert!(labels.contains("0:01") && labels.contains("Delete"));
    ui.press(Key::Enter);
    assert_eq!(ui.sent().len(), 1);
}

#[test]
fn a_recording_without_an_answer_is_unsent_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    linked.speak();
    let (_, command) = daemon.receive();
    drop((linked, daemon));

    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    assert_eq!(linked.ui.state().client.unanswered().count(), 0);
    open_note(&mut linked.ui);
    linked.ui.click(SEND_KEY);
    assert!(daemon.receive().1 == command);
}

#[test]
fn a_recording_sent_before_a_silent_update_still_waits_for_its_answer() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    linked.speak();
    let (_, command) = daemon.receive();
    drop((linked, daemon));
    let issued_at = UNIX_EPOCH.elapsed().unwrap().as_millis() as UnixMs;
    let message = json!({ "command": command, "issued_at": issued_at });
    std::fs::write(dir.path().join("message-1.json"), message.to_string()).unwrap();

    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    let (id, again) = daemon.receive();
    assert!(again == command);
    assert!(linked.ui.labels().contains(TRANSCRIBING));
    daemon.answer(id, None);
    linked.until_answered();
    assert!(!linked.has_voice());
}

#[test]
fn a_recording_goes_away_with_its_gate_or_its_agent() {
    let endings: [fn(&mut Harness); 3] = [
        |ui| replace_gate(ui, "gate-2"),
        close_gate,
        |ui| ui.update(dismiss_everyone),
    ];
    for end in endings {
        let dir = tempfile::tempdir().unwrap();
        let mut ui = kept_in(dir.path());
        open_note(&mut ui);
        ui.record(1);
        ui.click(drawer::CLOSE_KEY);
        assert!(kept_voices(dir.path()).is_some());
        end(&mut ui);
        assert!(!holds_voice(&ui) && kept_voices(dir.path()).is_none());
    }

    let mut ui = desk();
    open_note(&mut ui);
    ui.record(1);
    ui.update(dismiss_everyone);
    assert!(!crate::panel::is_recording(ui.state()) && !holds_voice(&ui));
}

#[test]
fn a_spoken_reply_stays_when_its_agent_opens_a_gate() {
    let dir = tempfile::tempdir().unwrap();
    let mut ui = kept_in(dir.path());
    ui.click(&list::row_key("brisa"));
    ui.click(drawer::REQUEST_KEY);
    ui.record(1);
    ui.click(drawer::CLOSE_KEY);
    ui.update(|s| {
        s.edit_offline(|state| {
            let gate = agent(&mut state.agents, "nori").inspector.clone();
            agent(&mut state.agents, "brisa").inspector = gate;
        });
    });
    assert!(ui.state().panel.drafts["brisa"].voice.is_some());
    assert!(kept_voices(dir.path()).is_some());
}

#[test]
fn a_recording_does_not_answer_an_agent_without_a_gate() {
    let dir = tempfile::tempdir().unwrap();
    let mut ui = kept_in(dir.path());
    open_note(&mut ui);
    ui.record(1);
    close_gate(&mut ui);
    assert!(holds_voice(&ui) && kept_voices(dir.path()).is_none());
    ui.click(DROP_KEY);
    assert!(!holds_voice(&ui) && kept_voices(dir.path()).is_none());
}

#[test]
fn a_recording_refused_because_its_gate_closed_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    linked.speak();
    let (id, _) = daemon.receive();
    linked.open_gate(&daemon, "gate-2");
    assert!(linked.ui.labels().contains(TRANSCRIBING));
    daemon.answer(id, Some("ese gate ya no está abierto"));
    linked.until_answered();
    let labels = linked.ui.labels();
    assert!(labels.contains("ese gate ya no está abierto"));
    assert!(!labels.contains("was not delivered") && !linked.has_voice());
}

#[test]
fn closing_the_window_keeps_what_was_said() {
    let dir = tempfile::tempdir().unwrap();
    let mut ui = kept_in(dir.path());
    open_note(&mut ui);
    ui.record(2);
    ui.0.request_quit(QuitReason::User);
    drop(ui);

    let mut ui = kept_in(dir.path());
    open_note(&mut ui);
    assert!(ui.labels().contains("0:02"));
}

#[test]
fn a_covered_composer_does_not_record() {
    let covers: [fn(&mut AppState); 2] = [
        |s| s.nav.journeys = Some(JourneysView::List),
        |s| s.nav.settings = Some(SettingsSection::default()),
    ];
    for cover in covers {
        let mut ui = desk();
        open_note(&mut ui);
        ui.record(1);
        ui.update(cover);
        assert!(!crate::panel::is_recording(ui.state()) && holds_voice(&ui));
    }
}

#[test]
fn a_recording_that_cannot_be_written_is_reported_once_and_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("missing");
    let mut ui = kept_in(&folder);
    open_note(&mut ui);
    ui.record(1);
    ui.click(drawer::CLOSE_KEY);
    let toast = std::mem::take(&mut ui.0.state.toasts);
    let toast = &toast.last().unwrap().text;
    assert!(toast.starts_with("The draft could not be saved"), "{toast}");
    ui.0.frame(1.0);
    assert!(ui.state().toasts.last().is_none());

    std::fs::create_dir(&folder).unwrap();
    ui.0.frame(1.0);
    assert!(kept_voices(&folder).is_some());
}

#[test]
fn leaving_before_any_sound_gives_the_focus_back() {
    let mut ui = desk();
    open_note(&mut ui);
    ui.record(0);
    ui.escape();
    assert_eq!(ui.focused().as_deref(), Some(drawer::REQUEST_KEY));
}

#[test]
fn the_daemon_hears_when_a_recording_starts_and_ends() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Daemon::start();
    let mut linked = Linked::online(&daemon, dir.path());
    open_note(&mut linked.ui);
    linked.ui.record(1);
    assert!(daemon.uses.recv_timeout(PATIENCE).unwrap());
    linked.ui.click(drawer::CLOSE_KEY);
    assert!(!daemon.uses.recv_timeout(PATIENCE).unwrap());
}

#[test]
fn a_recording_for_a_gate_that_changed_waits_for_a_review() {
    let mut ui = desk();
    open_note(&mut ui);
    ui.record(1);
    replace_gate(&mut ui, "gate-2");
    assert!(ui.labels().contains("The gate changed"));
    ui.click(SEND_KEY);
    assert!(ui.sent().is_empty());
    ui.click(DROP_KEY);
    assert_eq!(inspected(&ui), Some("nori"));
    ui.click(drawer::REQUEST_KEY);
    ui.click(SEND_KEY);
    assert_eq!(audio(&ui.sent()[0]).0, Some("gate-2"));
}

#[test]
fn nothing_recorded_gives_the_note_back() {
    let mut ui = desk();
    open_note(&mut ui);
    ui.record(0);
    ui.click(SEND_KEY);
    assert!(ui.labels().contains("Nothing was recorded"));
    assert!(ui.shows(request::NOTE_KEY) && ui.sent().is_empty());

    ui.0.update(|s, tx| {
        voice::start_with(s, "nori".into(), tx, |_, opened| {
            opened.send(Err(AudioInputError::Unsupported)).unwrap();
        });
    });
    ui.0.frame(1.0);
    assert!(ui.labels().contains("The microphone could not be opened"));
    assert!(ui.shows(request::NOTE_KEY));
}
