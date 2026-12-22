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
    assert!(ui.shows("agent-chat-composer"));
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
    assert!(says(&ui, "Detenido"));
    assert_eq!(times(&ui, "El socket se cerraba"), 1);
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
fn an_agent_chat_sends_messages_when_finished_or_working() {
    for status in [Status::Done, Status::Failed, Status::Running] {
        let mut ui = with("paco", |paco| paco.status = status);
        assert!(ui.shows("agent-chat-composer"));
        ui.click("agent-chat-composer");
        ui.type_text("Sí, arréglalo");
        ui.click("agent-composer-send");
        let sent = AgentCommand::SendMessage {
            agent: "paco".into(),
            text: "Sí, arréglalo".into(),
            attachments: Vec::new(),
        };
        assert_eq!(ui.sent(), [Command::Agents(sent)]);
    }
}

#[test]
fn a_review_note_can_be_spoken() {
    let mut ui = opened("brisa");
    ui.click(drawer::REQUEST_KEY);
    ui.record(1);
    ui.click(voice::SEND_KEY);
    let [Command::Agents(AgentCommand::RequestChangesAudio { agent, gate, .. })] = ui.sent() else {
        panic!("not a voice note");
    };
    assert_eq!((agent.as_str(), gate), ("brisa", &None));
}

#[test]
fn a_gate_that_closed_refuses_sending_the_old_gate_note() {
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
    assert!(ui.shows("agent-chat-composer"));
}

#[test]
fn a_working_agent_opens_its_live_chat_with_activity() {
    let ui = with("paco", |paco| {
        paco.status = Status::Running;
        paco.activity = Some(mh_protocol::chat::ChiefActivity {
            kind: mh_protocol::chat::ActivityKind::Reading,
            target: Some("instructions.md".into()),
        });
    });
    assert!(ui.shows("agent-chat-composer"));
    assert!(times(&ui, "Paco is reading instructions.md") >= 1);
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

#[test]
fn groups_live_in_the_same_list_and_open_a_group_chat() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            state.agents.agents.clear();
        });
    });
    assert!(ui.shows("group-row-release-crew"));
    ui.click("group-row-release-crew");
    assert!(ui.shows("group-composer-input"));
    ui.click("group-composer-input");
    ui.type_text("Deploy listo");
    ui.click("group-composer-send");
    assert_eq!(
        ui.sent(),
        [Command::Agents(AgentCommand::SendGroupMessage {
            group: "release-crew".into(),
            text: "Deploy listo".into(),
            attachments: Vec::new(),
        })]
    );
}
