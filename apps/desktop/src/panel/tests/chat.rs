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
        scheduled_run: None,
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

fn opened_any(id: &str) -> Harness {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let target = agent(&mut state.agents, id);
            target.archived = false;
            target.recovered = true;
        });
    });
    ui.click(&list::row_key(id));
    ui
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
        let ui = opened_any(id);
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
            paco.archived = false;
            paco.recovered = true;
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

    let ui = opened_any("paco");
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
        let mut ui = opened_any(id);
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

fn wheel(ui: &mut Harness, delta: f32) {
    let [x, y, w, h] = rect(ui, "drawer-body");
    let (px, py) = (x + w / 2.0, y + h / 2.0);
    ui.0.pointer_move(px, py);
    ui.0.frame(1.0 / 60.0);
    let mut left = delta;
    while left != 0.0 {
        let step = left.clamp(-150.0, 150.0);
        ui.0.wheel(px, py, step);
        for _ in 0..6 {
            ui.0.frame(1.0 / 60.0);
        }
        left -= step;
    }
    for _ in 0..20 {
        ui.0.frame(1.0 / 60.0);
    }
    ui.0.pointer_move(50.0, 50.0);
    for _ in 0..5 {
        ui.0.frame(1.0 / 60.0);
    }
}

fn many_messages(prefix: &str, count: usize) -> Vec<AgentMessage> {
    (0..count)
        .map(|i| {
            let sender = if i % 2 == 0 {
                AgentMessageSender::Owner
            } else {
                AgentMessageSender::Agent
            };
            message(
                &format!("{prefix}-{i}"),
                sender,
                &format!("Message number {i} with enough text to wrap across lines."),
            )
        })
        .collect()
}

#[test]
fn few_messages_start_at_the_top_like_the_chief_chat() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let paco = agent(&mut state.agents, "paco");
            paco.status = Status::Done;
            paco.archived = false;
            paco.recovered = true;
            paco.task.clear();
            paco.answer.clear();
            paco.tool_calls.clear();
            paco.messages = vec![message("only", AgentMessageSender::Agent, "Hola")];
        });
    });
    ui.click(&list::row_key("paco"));
    let [_, body_top, _, body_h] = rect(&ui, "drawer-body");
    let [_, msg_top, _, msg_h] = rect(&ui, "agent-msg-only");
    let composer = rect(&ui, "drawer-composer");
    let drawer = rect(&ui, "drawer");
    assert!(msg_top >= body_top, "{msg_top} {body_top}");
    assert!(msg_top - body_top <= 24.0, "{msg_top} {body_top}");
    assert!(msg_top < body_top + body_h * 0.25);
    assert!(msg_top + msg_h <= composer[1]);
    assert!((composer[1] + composer[3] - (drawer[1] + drawer[3])).abs() <= 1.0);
    assert_eq!(ui.scrolled("drawer-body"), 0.0);
}

#[test]
fn the_conversation_opens_at_the_end_and_scrolls_up_like_the_chief_chat() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let paco = agent(&mut state.agents, "paco");
            paco.status = Status::Running;
            paco.archived = false;
            paco.messages = many_messages("m", 24);
        });
    });
    ui.click(&list::row_key("paco"));
    let [_, body_top, _, _] = rect(&ui, "drawer-body");
    let composer_top = rect(&ui, "drawer-composer")[1];
    let last = rect(&ui, "agent-msg-m-23");
    let last_bottom = last[1] + last[3];
    let bottom_offset = ui.scrolled("drawer-body");
    assert!(bottom_offset > 0.0);
    assert!(last[1] >= body_top, "{} {body_top}", last[1]);
    assert!(last_bottom <= composer_top && last_bottom > composer_top - 24.0);
    assert!(!ui.shows("agent-msg-m-0") || rect(&ui, "agent-msg-m-0")[1] < body_top);

    ui.receive(&Event::Agents(AgentEvent::AgentMessageUpserted {
        agent: "paco".into(),
        message: Box::new(message("m-24", AgentMessageSender::Agent, "Newest")),
    }));
    let newest = rect(&ui, "agent-msg-m-24");
    let newest_bottom = newest[1] + newest[3];
    assert!(newest_bottom <= composer_top && newest_bottom > composer_top - 24.0);
    let bottom_offset = ui.scrolled("drawer-body");

    wheel(&mut ui, 2000.0);
    let up = ui.scrolled("drawer-body");
    assert!(up < bottom_offset, "up={up} bottom={bottom_offset}");
    assert!(up < ui.0.scroll_max_f64("drawer-body").unwrap().1);
    assert!(rect(&ui, "agent-msg-m-0")[1] >= body_top - 1.0);

    ui.receive(&Event::Agents(AgentEvent::AgentMessageUpserted {
        agent: "paco".into(),
        message: Box::new(message("m-25", AgentMessageSender::Agent, "Still newer")),
    }));
    assert!(ui.scrolled("drawer-body") < ui.0.scroll_max_f64("drawer-body").unwrap().1);
    assert!(!ui.shows("agent-msg-m-25") || rect(&ui, "agent-msg-m-25")[1] > composer_top);

    wheel(&mut ui, -2000.0);
    let end = rect(&ui, "agent-msg-m-25");
    assert!(end[1] + end[3] <= composer_top && end[1] + end[3] > composer_top - 24.0);
}

#[test]
fn switching_agents_opens_the_new_chat_at_the_end() {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let paco = agent(&mut state.agents, "paco");
            paco.status = Status::Running;
            paco.archived = false;
            paco.messages = many_messages("p", 24);
            let brisa = agent(&mut state.agents, "brisa");
            brisa.status = Status::Running;
            brisa.archived = false;
            brisa.messages = many_messages("b", 24);
        });
    });
    ui.click(&list::row_key("paco"));
    wheel(&mut ui, 2000.0);
    assert!(rect(&ui, "agent-msg-p-0")[1] >= rect(&ui, "drawer-body")[1] - 1.0);
    ui.click(&list::row_key("brisa"));
    assert!(ui.shows("agent-msg-b-23"));
    let [_, body_top, _, _] = rect(&ui, "drawer-body");
    let composer_top = rect(&ui, "drawer-composer")[1];
    let last = rect(&ui, "agent-msg-b-23");
    let last_bottom = last[1] + last[3];
    assert!(ui.scrolled("drawer-body") > 0.0);
    assert!(last_bottom <= composer_top && last_bottom > composer_top - 24.0);
    assert!(!ui.shows("agent-msg-b-0") || rect(&ui, "agent-msg-b-0")[1] < body_top);
}

#[test]
fn the_composer_sends_messages_when_finished_or_working() {
    for status in [Status::Done, Status::Failed, Status::Running] {
        let mut ui = Harness::new(|s| {
            s.edit_offline(|state| {
                let paco = agent(&mut state.agents, "paco");
                paco.status = status;
                paco.archived = false;
                paco.recovered = true;
            });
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
        assert!(ui.state().panel.agent_composer("paco").text.is_empty());
        assert_eq!(ui.focused().as_deref(), Some("agent-chat-composer"));
    }
}

#[test]
fn a_rejected_agent_message_returns_to_the_composer() {
    let mut ui = opened("milo");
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
    assert_eq!(ui.state().panel.agent_composer("milo").text, "No se envió");
    assert!(ui.state().toasts.last().is_some());
}

#[test]
fn return_sends_the_agent_message() {
    let mut ui = opened("milo");
    ui.click("agent-chat-composer");
    ui.type_text("Enter");
    ui.press(Key::Enter);
    assert_eq!(
        ui.sent(),
        [Command::Agents(AgentCommand::SendMessage {
            agent: "milo".into(),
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
            paco.archived = false;
            paco.recovered = true;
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
            .agent_composer("milo")
            .text
            .contains("Compiling release bundle in worktree.")
    );
    assert_eq!(ui.focused().as_deref(), Some("agent-chat-composer"));
}

#[test]
fn the_drawer_chat_speaks_both_languages() {
    let mut ui = opened("milo");
    assert!(ui.labels().contains("Conversation"));
    assert!(ui.labels().contains("Close chat"));
    ui.update(|s| {
        s.edit_offline(|state| state.settings.general.language = "es".into());
    });
    assert!(ui.labels().contains("Conversación"));
    assert!(ui.labels().contains("Cerrar chat"));
}

#[test]
fn composer_drafts_and_attachments_stay_isolated_per_chat() {
    use crate::shell::attachments::ComposerTarget;
    use mh_protocol::chat::{Attachment, AttachmentKind};

    let mut ui = Harness::new(|s| {
        s.shell.attachments.restore(
            ComposerTarget::Chief,
            vec![Attachment {
                id: "att-1".into(),
                kind: AttachmentKind::Image,
                name: "chief.png".into(),
                mime: "image/png".into(),
                size: 100,
                path: "/v1/chat/attachments/att-1".into(),
            }],
        );
        s.shell.composer.replace_text_recorded("Chief draft");
    });

    assert!(ui.labels().contains("chief.png"));
    ui.click(&list::row_key("milo"));
    assert!(ui.state().panel.agent_composer("milo").text.is_empty());
    assert!(
        ui.state()
            .shell
            .attachments
            .staged_for(&ComposerTarget::Agent("milo".into()))
            .is_empty()
    );
    ui.click("agent-chat-composer");
    ui.type_text("Milo draft");
    ui.click(&list::row_key("nori"));
    assert!(ui.state().panel.agent_composer("nori").text.is_empty());
    assert_eq!(ui.state().panel.agent_composer("milo").text, "Milo draft");
    assert_eq!(ui.state().shell.composer.text, "Chief draft");
    assert_eq!(
        ui.state()
            .shell
            .attachments
            .staged_for(&ComposerTarget::Chief)
            .len(),
        1
    );
}

#[test]
fn agent_drawer_renders_inline_file_media_without_raw_file_urls() {
    let png = include_bytes!("../assets/checkout-after.png");
    let img_path = "/home/demo/mockups/agent-preview.png";
    let pdf_path = "/home/demo/specs/agent-spec.pdf";
    let mut ui = opened_any("milo");
    ui.update(|s| {
        s.shell.attachments.stage_demo(img_path, png.to_vec());
        s.shell.attachments.stage_demo(pdf_path, png.to_vec());
        s.edit_offline(|state| {
            let milo = agent(&mut state.agents, "milo");
            milo.messages.push(message(
                "m-media",
                AgentMessageSender::Agent,
                &format!("Preview ready:\n![](file://{img_path})\nSpec: file://{pdf_path}"),
            ));
        });
    });
    assert!(!drawn_text(&ui).contains("file://"));
    // Completed line renders inline even while the agent is still streaming.
    assert!(ui.0.elements().iter().any(|e| {
        e.key
            .as_deref()
            .is_some_and(|k| k.starts_with("chat-file-img-"))
    }));
    // Unfinished trailing file:// line waits until the turn finishes.
    assert!(!ui.0.elements().iter().any(|e| {
        e.key
            .as_deref()
            .is_some_and(|k| k.starts_with("chat-file-pdf-"))
    }));

    // Once the agent finishes streaming, the trailing PDF reference renders inline too.
    replace(&mut ui, "milo", |milo| milo.status = Status::Done);
    assert!(!drawn_text(&ui).contains("file://"));
    assert!(ui.0.elements().iter().any(|e| {
        e.key
            .as_deref()
            .is_some_and(|k| k.starts_with("chat-file-pdf-"))
    }));
}

#[test]
fn deployed_agent_chat_renders_live_tool_calls_inline_and_expands_details() {
    use mh_protocol::agents::{ToolCall, ToolCallStatus};
    use mh_protocol::chat::ActivityKind;

    let mut ui = opened("milo");
    // Milo fixture already has live tool calls anchored after milo-1 and milo-2
    assert!(ui.shows("agent-tool-milo-tc-1"));
    assert!(ui.shows("agent-tool-milo-tc-2"));
    let text = drawn_text(&ui);
    assert!(text.contains("build.gradle.kts"), "{text}");
    assert!(!text.contains("ACP") && !text.contains("acp:"), "{text}");

    // Live ToolCallUpserted appends a new running tool call inline
    ui.receive(&Event::Agents(AgentEvent::AgentToolCallUpserted {
        agent: "milo".into(),
        tool_call: Box::new(ToolCall {
            id: "milo-tc-live".into(),
            kind: ActivityKind::Editing,
            title: "edit_file".into(),
            target: Some("SigningConfig.kt".into()),
            targets: vec!["SigningConfig.kt".into(), "ProGuard.pro".into()],
            detail: Some("Updated release signing alias".into()),
            status: ToolCallStatus::Running,
            started_at: 2000,
            finished_at: None,
            after_message: Some("milo-2".into()),
        }),
    }));
    assert!(ui.shows("agent-tool-milo-tc-live"));

    // Expanding the tool call shows detail text
    ui.click("agent-tool-milo-tc-live");
    assert!(drawn_text(&ui).contains("Updated release signing alias"));

    // Adding >4 tool calls in one group collapses into a summary group that toggles open
    for idx in 1..=6 {
        ui.receive(&Event::Agents(AgentEvent::AgentToolCallUpserted {
            agent: "milo".into(),
            tool_call: Box::new(ToolCall {
                id: format!("milo-burst-{idx}"),
                kind: ActivityKind::Reading,
                title: "read_file".into(),
                target: Some(format!("File{idx}.kt")),
                targets: Vec::new(),
                detail: None,
                status: ToolCallStatus::Done,
                started_at: 3000 + idx,
                finished_at: Some(3005 + idx),
                after_message: Some("milo-2".into()),
            }),
        }));
    }
    let toggle_key = "agent-tool-group-tools-milo-tc-2";
    assert!(ui.shows(toggle_key));
    ui.click(toggle_key);
    assert!(ui.shows("agent-tool-milo-burst-6"));
}

#[test]
fn subagents_pill_renders_left_of_steps_left_and_opens_mutually_exclusive_popover() {
    use mh_protocol::agents::{PlanStep, PlanStepStatus};

    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let milo = agent(&mut state.agents, "milo");
            milo.plan = vec![
                PlanStep {
                    title: "Build release bundle".into(),
                    status: PlanStepStatus::Completed,
                },
                PlanStep {
                    title: "Verify APK signatures".into(),
                    status: PlanStepStatus::InProgress,
                },
            ];
        });
    });
    ui.click(&list::row_key("milo"));
    assert!(ui.shows("agent-composer-subagents"));
    assert!(ui.shows("agent-composer-progress"));

    let sub_rect = rect(&ui, "agent-composer-subagents");
    let prog_rect = rect(&ui, "agent-composer-progress");
    assert!(
        sub_rect[0] + sub_rect[2] <= prog_rect[0] + 1.0,
        "subagents pill ({sub_rect:?}) must sit to the left of progress pill ({prog_rect:?})"
    );

    // Clicking subagents pill opens popover with active + finished subagents
    ui.click("agent-composer-subagents");
    assert!(ui.shows("agent-subagents-popover"));
    let text = drawn_text(&ui);
    assert!(text.contains("Duna"), "{text}");
    assert!(text.contains("Rolo"), "{text}");

    // Clicking progress pill closes subagents popover and opens progress popover
    ui.click("agent-composer-progress");
    assert!(!ui.shows("agent-subagents-popover"));
    assert!(ui.shows("agent-progress-popover"));

    // Clicking subagents pill again closes progress popover
    ui.click("agent-composer-subagents");
    assert!(ui.shows("agent-subagents-popover"));
    assert!(!ui.shows("agent-progress-popover"));
}

#[test]
fn opening_chat_with_many_long_multiline_messages_shows_latest_message_immediately() {
    let long_paragraph = "This is a realistic multi-paragraph agent update covering protocol changes, \
        runtime event persistence, UI virtualization, and SwiftUI parity checks. \
        It intentionally wraps across many visual lines so that the real row height \
        is much larger than the virtual list estimate (400px+ vs 104px).\n\n\
        Second paragraph with bullet details:\n\
        - Verified backwards compatibility with #[serde(default)]\n\
        - Checked dark and light themes in English and Spanish\n\
        - Confirmed scroll anchoring stays at the latest message on initial open.";

    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let paco = agent(&mut state.agents, "paco");
            paco.status = Status::Done;
            paco.archived = false;
            paco.tool_calls.clear();
            paco.messages = (0..22)
                .map(|i| {
                    let sender = if i % 2 == 0 {
                        AgentMessageSender::Owner
                    } else {
                        AgentMessageSender::Agent
                    };
                    message(
                        &format!("tall-{i}"),
                        sender,
                        &format!("Update #{i}\n\n{long_paragraph}"),
                    )
                })
                .collect();
        });
    });

    ui.click(&list::row_key("paco"));
    let [_, body_top, _, _] = rect(&ui, "drawer-body");
    let composer_top = rect(&ui, "drawer-composer")[1];
    assert!(
        ui.shows("agent-msg-tall-21"),
        "latest message must be visible immediately on open without manual scroll"
    );
    let last = rect(&ui, "agent-msg-tall-21");
    let last_bottom = last[1] + last[3];
    assert!(
        last_bottom <= composer_top + 1.0 && last_bottom > body_top,
        "last message rect={last:?}, body_top={body_top}, composer_top={composer_top}"
    );
    let bottom_offset = ui.scrolled("drawer-body");
    assert!(bottom_offset > 0.0);

    // Scrolling up keeps the reader's position when a new message arrives
    wheel(&mut ui, 2200.0);
    let scrolled_up = ui.scrolled("drawer-body");
    assert!(scrolled_up < bottom_offset);

    ui.receive(&Event::Agents(AgentEvent::AgentMessageUpserted {
        agent: "paco".into(),
        message: Box::new(message(
            "tall-22",
            AgentMessageSender::Agent,
            "Brand new incoming reply while user reads history.",
        )),
    }));
    let after_incoming = ui.scrolled("drawer-body");
    assert!(
        after_incoming < ui.0.scroll_max_f64("drawer-body").unwrap().1 - 10.0,
        "incoming message must not yank user back to bottom (after={after_incoming})"
    );
}
