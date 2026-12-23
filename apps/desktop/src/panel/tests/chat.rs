use mh_client::{Failure, Problem};
use mh_protocol::agents::{
    Agent, AgentMessage, AgentMessageSender, Command as AgentCommand, Event as AgentEvent, Status,
};
use mh_protocol::{Command, Event};
use rune::Key;

use super::*;

fn message(id: &str, sender: AgentMessageSender, text: &str) -> AgentMessage {
    AgentMessage {
        id: id.into(),
        sender,
        text: text.into(),
        at: 0,
        attachments: Vec::new(),
        error: None,
    }
}

fn says(ui: &Harness, text: &str) -> bool {
    let labels = ui.labels();
    labels.contains(text)
}

fn drawn_text(ui: &Harness) -> String {
    let every = ui.0.elements();
    let texts = every.iter().filter_map(|e| e.text.as_deref());
    texts.collect::<Vec<_>>().join(" ")
}

fn rect(ui: &Harness, key: &str) -> [f32; 4] {
    let mut every = ui.0.elements().into_iter();
    every
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not on screen"))
        .rect
}

fn hover(ui: &mut Harness, key: &str) {
    let (x, y) = ui.0.find(key).unwrap_or_else(|| panic!("{key}"));
    ui.0.pointer_move(x, y);
    ui.0.frame(1.0);
    ui.0.settle_all();
    ui.0.frame(1.0);
}

fn replace(ui: &mut Harness, id: &str, change: impl FnOnce(&mut Agent)) {
    let mut updated = ui
        .state()
        .client
        .state()
        .agents
        .agents
        .iter()
        .find(|a| a.id == id)
        .unwrap()
        .clone();
    change(&mut updated);
    ui.receive(&Event::Agents(AgentEvent::AgentUpserted(Box::new(updated))));
}

#[test]
fn the_drawer_shows_the_conversation_for_every_inspector() {
    let cases: [(&str, &[&str], &[&str]); 5] = [
        (
            "tito",
            &["Fix checkout button on 390px", "El botón ya queda"],
            &[
                "Visual evidence",
                "Evidencia visual",
                "Checkout móvil a 390px",
                "El CTA y el total",
            ],
        ),
        (
            "brisa",
            &["Idempotent webhook retry", "El reintento ya es idempotente"],
            &[
                "Pull request",
                "Webhook idempotente",
                "fix/webhook-idempotency",
                "src/webhooks/handle.ts",
            ],
        ),
        (
            "nori",
            &["RLS migration policies"],
            &[
                "Políticas RLS para auditoría",
                "Activa RLS en",
                "supabase/migrations",
            ],
        ),
        (
            "paco",
            &[
                "Live reload socket fix",
                "El socket se cerraba",
                "Paco terminó el arreglo",
            ],
            &["Last answer", "Última respuesta"],
        ),
        (
            "milo",
            &[
                "Build the signed Android release bundle",
                "Compiling release bundle in worktree",
            ],
            &["Milo está compilando el bundle"],
        ),
    ];
    for (id, shown, hidden) in cases {
        let ui = opened(id);
        assert!(ui.shows("agent-chat-composer"), "{id}");
        assert!(!ui.shows("drawer-answer"), "{id}");
        for key in [
            "drawer-approve",
            "drawer-open-pr",
            "drawer-request-changes",
            "drawer-dismiss",
            "request-float",
            "shot-after",
            "shot-before",
        ] {
            assert!(!ui.shows(key), "{id}: {key}");
        }
        assert!(
            !ui.0.elements().iter().any(|e| e
                .key
                .as_deref()
                .is_some_and(|k| k.starts_with("diff-lines-"))),
            "{id}"
        );
        let labels = ui.labels();
        for text in shown {
            assert!(labels.contains(text), "{id}: missing {text}");
        }
        for text in hidden {
            assert!(!labels.contains(text), "{id}: leaked {text}");
        }
    }
}

#[test]
fn the_history_starts_with_the_task_and_includes_later_exchanges() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let paco = agent(&mut state.agents, "paco");
            paco.messages = vec![
                message("t0", AgentMessageSender::Chief, "First task"),
                message("o1", AgentMessageSender::Owner, "Later note"),
                message("a1", AgentMessageSender::Agent, "Agent reply"),
            ];
        });
    });
    ui.click(&list::row_key("paco"));
    let at = |key: &str| rect(&ui, key)[1];
    assert!(at("agent-msg-task-0") < at("agent-msg-t0"));
    assert!(at("agent-msg-t0") < at("agent-msg-o1"));
    assert!(at("agent-msg-o1") < at("agent-msg-a1"));
    for text in [
        "Live reload socket fix",
        "First task",
        "Later note",
        "Agent reply",
    ] {
        assert!(says(&ui, text), "{text}");
    }

    let ui = opened("paco");
    let at = |key: &str| rect(&ui, key)[1];
    assert!(at("agent-msg-task-0") < at("agent-msg-task-1"));
    assert!(at("agent-msg-task-1") < at("agent-msg-task-note"));
    assert!(says(&ui, "Live reload socket fix"));
    assert!(says(&ui, "El socket se cerraba"));
    assert!(says(&ui, "Paco terminó el arreglo"));
}

#[test]
fn agent_messages_stream_live_while_working() {
    let mut ui = opened("milo");
    assert!(
        drawn_text(&ui).contains("Milo is running gradle assembleRelease"),
        "{}",
        drawn_text(&ui)
    );
    ui.receive(&Event::Agents(AgentEvent::AgentTextAppended {
        agent: "milo".into(),
        id: "milo-2".into(),
        text: " Streaming now.".into(),
    }));
    assert!(says(
        &ui,
        "Compiling release bundle in worktree. Duna is verifying Gradle outputs and Rolo checked the APK signature. Streaming now."
    ));
    ui.receive(&Event::Agents(AgentEvent::AgentMessageUpserted {
        agent: "milo".into(),
        message: Box::new(message(
            "milo-3",
            AgentMessageSender::Agent,
            "Cierre en vivo.",
        )),
    }));
    assert!(ui.shows("agent-msg-milo-3"));
    assert!(says(&ui, "Cierre en vivo."));

    for (id, forbidden) in [
        ("tito", "drawer-approve"),
        ("brisa", "drawer-open-pr"),
        ("nori", "drawer-approve"),
    ] {
        let mut ui = opened(id);
        replace(&mut ui, id, |agent| {
            agent.answer = "Nueva respuesta **en vivo**.".into();
        });
        assert!(says(&ui, "Nueva respuesta en vivo."), "{id}");
        assert!(!ui.shows(forbidden), "{id}");
        assert!(ui.shows("agent-chat-composer"), "{id}");
    }
}

#[test]
fn only_the_last_reply_is_still_arriving_while_the_agent_works() {
    let mut ui = opened("milo");
    ui.receive(&Event::Agents(AgentEvent::AgentMessageUpserted {
        agent: "milo".into(),
        message: Box::new(message(
            "milo-live",
            AgentMessageSender::Agent,
            "listo **sin cerrar",
        )),
    }));
    let text = drawn_text(&ui);
    assert!(text.contains("listo sin cerrar"), "{text}");
    assert!(!text.contains("**sin cerrar"), "{text}");
    ui.receive(&Event::Agents(AgentEvent::AgentMessageUpserted {
        agent: "milo".into(),
        message: Box::new(message(
            "milo-next",
            AgentMessageSender::Agent,
            "Otra respuesta",
        )),
    }));
    let text = drawn_text(&ui);
    assert!(text.contains("listo **sin cerrar"), "{text}");
}

#[test]
fn the_conversation_is_anchored_to_the_bottom() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let paco = agent(&mut state.agents, "paco");
            paco.status = Status::Done;
            paco.messages = vec![message("only", AgentMessageSender::Agent, "Hola")];
        });
    });
    ui.click(&list::row_key("paco"));
    let [_, body_top, _, body_h] = rect(&ui, "drawer-body");
    let [_, msg_top, _, msg_h] = rect(&ui, "agent-msg-only");
    let composer_top = rect(&ui, "drawer-composer")[1];
    let msg_bottom = msg_top + msg_h;
    assert!(
        msg_top > body_top + body_h * 0.5,
        "{msg_top} {body_top} {body_h}"
    );
    assert!(msg_bottom <= composer_top, "{msg_bottom} {composer_top}");
    assert!(
        composer_top - msg_bottom <= 12.0,
        "{msg_bottom} {composer_top}"
    );
}

#[test]
fn the_conversation_keeps_the_last_message_visible_and_follows_new_ones() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let paco = agent(&mut state.agents, "paco");
            paco.status = Status::Running;
            paco.messages = (0..24)
                .map(|i| {
                    let sender = if i % 2 == 0 {
                        AgentMessageSender::Owner
                    } else {
                        AgentMessageSender::Agent
                    };
                    message(&format!("m-{i}"), sender, &format!("Message number {i}"))
                })
                .collect();
        });
    });
    ui.click(&list::row_key("paco"));
    let [_, body_top, _, _] = rect(&ui, "drawer-body");
    let composer_top = rect(&ui, "drawer-composer")[1];
    let last = rect(&ui, "agent-msg-m-23");
    let last_bottom = last[1] + last[3];
    let offset = ui.scrolled("drawer-body");
    assert!(
        offset > 0.0,
        "offset={offset} last={last:?} first={:?} body={:?}",
        rect(&ui, "agent-msg-m-0"),
        rect(&ui, "drawer-body")
    );
    assert!(last[1] >= body_top, "{} {body_top}", last[1]);
    assert!(last_bottom <= composer_top && last_bottom > composer_top - 24.0);
    let first = rect(&ui, "agent-msg-m-0");
    assert!(first[1] < body_top);

    ui.receive(&Event::Agents(AgentEvent::AgentMessageUpserted {
        agent: "paco".into(),
        message: Box::new(message("m-24", AgentMessageSender::Agent, "Newest")),
    }));
    let newest = rect(&ui, "agent-msg-m-24");
    let newest_bottom = newest[1] + newest[3];
    assert!(newest_bottom <= composer_top && newest_bottom > composer_top - 24.0);
}

#[test]
fn the_composer_sends_messages_when_finished_or_working() {
    for status in [Status::Done, Status::Failed, Status::Running] {
        let mut ui = Harness::new(|s| {
            s.edit_offline(|state| agent(&mut state.agents, "paco").status = status);
        });
        ui.click(&list::row_key("paco"));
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
        assert!(ui.state().panel.agent_composer.text.is_empty());
        assert_eq!(ui.focused().as_deref(), Some("agent-chat-composer"));
    }
}

#[test]
fn a_rejected_agent_message_returns_to_the_composer() {
    let mut ui = opened("paco");
    ui.click("agent-chat-composer");
    ui.type_text("No se envió");
    ui.click("agent-composer-send");
    let command = ui.sent()[0].clone();
    ui.0.update(|s, tx| {
        crate::app::report_failure(
            s,
            Failure {
                command,
                problem: Problem::Offline,
            },
            tx,
        );
    });
    ui.0.frame(1.0);
    assert_eq!(ui.state().panel.agent_composer.text, "No se envió");
    assert!(ui.state().toasts.last().is_some());
}

#[test]
fn return_sends_the_agent_message() {
    let mut ui = opened("paco");
    ui.click("agent-chat-composer");
    ui.type_text("Enter");
    ui.press(Key::Enter);
    assert_eq!(
        ui.sent(),
        [Command::Agents(AgentCommand::SendMessage {
            agent: "paco".into(),
            text: "Enter".into(),
            attachments: Vec::new(),
        })]
    );
}

#[test]
fn only_replies_render_markdown() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let paco = agent(&mut state.agents, "paco");
            paco.inspector = None;
            paco.messages = vec![
                message("o1", AgentMessageSender::Owner, "Mira **esto** `crudo`"),
                message("a1", AgentMessageSender::Agent, "Listo **ahora**"),
            ];
        });
    });
    ui.click(&list::row_key("paco"));
    let every = ui.0.elements();
    let texts: Vec<&str> = every.iter().filter_map(|e| e.text.as_deref()).collect();
    assert!(texts.contains(&"Mira **esto** `crudo`"), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("**ahora**")), "{texts:?}");
    assert!(ui.labels().contains("Listo ahora"));
}

#[test]
fn hovering_a_message_reveals_its_actions() {
    let mut ui = opened("milo");
    assert!(!ui.shows("agent-msg-milo-1-copy"));
    hover(&mut ui, "agent-msg-milo-1");
    for key in [
        "agent-msg-milo-1-copy",
        "agent-msg-milo-1-reply",
        "agent-msg-milo-1-more",
    ] {
        assert!(ui.shows(key), "{key}");
    }
    assert!(!ui.shows("agent-msg-milo-2-copy"));
    ui.click("agent-msg-milo-1-copy");
    assert_eq!(
        ui.0.take_copy_request().as_deref(),
        Some("Build the signed Android release bundle and check APK signatures.")
    );
    assert_eq!(
        ui.state().toasts.last().map(|t| t.text.as_str()),
        Some("Copied")
    );

    hover(&mut ui, "agent-msg-milo-2");
    ui.click("agent-msg-milo-2-reply");
    assert_eq!(ui.focused().as_deref(), Some("agent-chat-composer"));

    hover(&mut ui, "agent-msg-milo-2");
    ui.click("agent-msg-milo-2-more");
    ui.click("agent-msg-more-reuse");
    assert!(
        ui.state()
            .panel
            .agent_composer
            .text
            .contains("Compiling release bundle in worktree.")
    );
    assert_eq!(ui.focused().as_deref(), Some("agent-chat-composer"));
}

#[test]
fn the_drawer_chat_speaks_both_languages() {
    let mut ui = opened("paco");
    assert!(ui.labels().contains("Conversation"));
    assert!(ui.labels().contains("Close chat"));
    ui.update(|s| {
        s.edit_offline(|state| state.settings.general.language = "es".into());
    });
    assert!(ui.labels().contains("Conversación"));
    assert!(ui.labels().contains("Cerrar chat"));
}
