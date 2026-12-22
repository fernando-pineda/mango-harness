use super::*;
use crate::panel::voice;

fn with(id: &str, change: impl FnOnce(&mut Agent)) -> Harness {
    let mut ui = Harness::new(|s| s.edit_offline(|state| change(agent(&mut state.agents, id))));
    ui.click(&list::row_key(id));
    ui
}

fn top(ui: &Harness, key: &str) -> f32 {
    let mut every = ui.0.elements().into_iter();
    every
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key}"))
        .rect[1]
}

fn says(ui: &Harness, text: &str) -> bool {
    let mut every = ui.0.elements().into_iter();
    every.any(|e| e.text.as_deref() == Some(text))
}

fn times(ui: &Harness, text: &str) -> usize {
    let every = ui.0.elements().into_iter();
    every
        .filter(|e| e.text.as_deref().is_some_and(|it| it.contains(text)))
        .count()
}

#[test]
fn the_drawer_shows_the_whole_answer_and_the_chat_does_not() {
    let mut ui = Harness::new(|_| ());
    assert_eq!(times(&ui, "El socket se cerraba"), 0);
    ui.click(&list::row_key("paco"));
    assert!(says(&ui, "LAST ANSWER"));
    for part in ["El socket se cerraba", "npm test -- socket", "No lo toqué."] {
        assert_eq!(times(&ui, part), 1, "{part}");
    }
}

#[test]
fn a_note_that_only_repeats_the_answer_is_not_shown() {
    let note = |ui: &Harness| times(ui, "Terminé el arreglo");
    for note_of in ["Terminé el arreglo", "Terminé el arr..."] {
        let ui = with("paco", |paco| {
            paco.answer = "Terminé el arreglo del socket.".into();
            paco.inspector = Some(Inspector::Task {
                note: note_of.into(),
            });
        });
        assert_eq!(note(&ui), 1);
        assert_eq!(times(&ui, "Terminé el arr..."), 0);
    }
    let ui = with("paco", |paco| {
        paco.status = Status::Failed;
        paco.inspector = Some(Inspector::Task {
            note: "Detenido".into(),
        });
    });
    assert!(says(&ui, "Detenido") && says(&ui, "LAST ANSWER"));
}

#[test]
fn the_answer_is_read_before_what_is_decided() {
    let ui = opened("tito");
    assert!(top(&ui, "drawer-answer") < top(&ui, "shot-after"));

    let first_line = |ui: &Harness, id: &str| {
        let agents = &ui.state().client.state().agents.agents;
        let agent = agents.iter().find(|a| a.id == id).unwrap();
        let files = match &agent.inspector {
            Some(Inspector::Pr(pr)) => &pr.files,
            Some(Inspector::Gate(gate)) => &gate.files,
            _ => panic!("{id}"),
        };
        top(ui, &diff::lines_key(&files[0].path))
    };
    let ui = opened("brisa");
    assert!(top(&ui, "drawer-answer") < first_line(&ui, "brisa"));
    let ui = with("nori", |nori| {
        nori.answer = "¿Borro también la vista?".into()
    });
    assert!(top(&ui, "drawer-answer") < first_line(&ui, "nori"));
}

#[test]
fn a_finished_agent_with_nothing_to_review_gets_a_reply() {
    for status in [Status::Done, Status::Failed] {
        let mut ui = with("paco", |paco| paco.status = status);
        assert!(says(&ui, "Reply") && !says(&ui, "Request changes"));
        ui.click(drawer::REQUEST_KEY);
        assert!(ui.labels().contains("Write to Paco"));
        ui.type_text("Sí, arréglalo");
        ui.click(request::SEND_KEY);
        let reply = AgentCommand::RequestChanges {
            agent: "paco".into(),
            gate: None,
            note: "Sí, arréglalo".into(),
        };
        assert_eq!(ui.sent(), [Command::Agents(reply)]);
        let toast = ui.state().toasts.last().unwrap();
        assert_eq!(toast.text, "Message sent to Paco");
    }
}

#[test]
fn a_reply_can_be_spoken() {
    let mut ui = opened("paco");
    ui.click(drawer::REQUEST_KEY);
    ui.record(1);
    ui.click(voice::SEND_KEY);
    let [Command::Agents(AgentCommand::RequestChangesAudio { agent, gate, .. })] = ui.sent() else {
        panic!("not a voice note");
    };
    assert_eq!((agent.as_str(), gate), ("paco", &None));
}

#[test]
fn a_reply_waits_while_its_agent_works_again() {
    let mut ui = opened("paco");
    ui.click(drawer::REQUEST_KEY);
    ui.type_text("Sí, arréglalo");
    let status = |ui: &mut Harness, status| {
        ui.update(|s| s.edit_offline(|state| agent(&mut state.agents, "paco").status = status));
    };
    status(&mut ui, Status::Running);
    assert!(says(
        &ui,
        "It is working again. Send this when it finishes."
    ));
    ui.press(Key::Enter);
    assert!(ui.sent().is_empty() && ui.shows(request::NOTE_KEY));
    ui.escape();
    assert_eq!(ui.focused().as_deref(), Some(drawer::CLOSE_KEY));

    status(&mut ui, Status::Done);
    ui.click(drawer::REQUEST_KEY);
    ui.press(Key::Enter);
    assert_eq!(ui.sent().len(), 1);
}

#[test]
fn a_note_for_a_gate_that_closed_becomes_a_reply_after_cancel() {
    let mut ui = opened("nori");
    ui.click(drawer::REQUEST_KEY);
    ui.type_text("Falta DELETE");
    ui.update(|s| {
        s.edit_offline(|state| {
            let nori = agent(&mut state.agents, "nori");
            (nori.status, nori.inspector) = (Status::Done, None);
        });
    });
    assert!(says(
        &ui,
        "That gate closed, so this can no longer answer it."
    ));
    ui.press(Key::Enter);
    assert!(ui.sent().is_empty());
    ui.click("request-cancel");
    ui.click(drawer::REQUEST_KEY);
    ui.press(Key::Enter);
    let reply = AgentCommand::RequestChanges {
        agent: "nori".into(),
        gate: None,
        note: "Falta DELETE".into(),
    };
    assert_eq!(ui.sent(), [Command::Agents(reply)]);
}

#[test]
fn an_agent_that_works_and_a_subagent_get_no_reply() {
    let ui = with("paco", |paco| paco.status = Status::Running);
    assert!(!ui.shows(drawer::REQUEST_KEY));
    let ui = with("paco", |paco| paco.parent = Some("gone".into()));
    assert!(!ui.shows(drawer::REQUEST_KEY));
}

#[test]
fn what_was_approved_says_so_and_is_not_offered_again() {
    let mut ui = opened("tito");
    assert!(ui.shows("drawer-approve") && !says(&ui, "Approved"));
    ui.update(|s| s.edit_offline(|state| agent(&mut state.agents, "tito").approved = true));
    assert!(says(&ui, "Approved") && !ui.shows("drawer-approve"));
    assert!(ui.shows(drawer::REQUEST_KEY));

    let mut ui = opened("brisa");
    assert!(says(&ui, "Approved"));
    ui.update(|s| s.edit_offline(|state| agent(&mut state.agents, "brisa").approved = false));
    assert!(!says(&ui, "Approved"));
}

#[test]
fn a_new_gate_waits_although_the_evidence_was_approved() {
    let ui = with("nori", |nori| nori.approved = true);
    assert!(ui.shows("drawer-approve") && !says(&ui, "Approved"));
}
