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
        reply_to: None,
        scheduled_run: None,
        agent_completion: None,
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
            reply_to: None,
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
            reply_to: None,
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
    assert!(ui.shows("agent-reply-strip"));
    ui.click("agent-reply-close");
    assert!(!ui.shows("agent-reply-strip"));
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
fn deployed_agent_chat_renders_collapsible_thinking_tools_and_load_older_but_bots_stay_clean() {
    use mh_protocol::chat::ActivityKind;
    use mh_protocol::history::{
        AgentActivityResponse, AgentThinkingSegment, AgentToolCall, ToolCallStatus,
    };

    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let milo = agent(&mut state.agents, "milo");
            milo.has_more_messages = true;
            milo.total_messages = 140;
            milo.tool_count = 3;
            milo.thinking_count = 2;
            milo.activity_rev = 5;
        });
        s.panel.activity.seed(
            "milo",
            AgentActivityResponse {
                agent_id: "milo".into(),
                thinking: vec![
                    AgentThinkingSegment {
                        id: "th-done".into(),
                        text: "Checked Gradle signing configuration and keystore env vars.".into(),
                        started_at: mh_fixtures::NOW_MS - 9_000,
                        finished_at: Some(mh_fixtures::NOW_MS - 6_600),
                        active: false,
                        after_message: Some("milo-1".into()),
                    },
                    AgentThinkingSegment {
                        id: "th-active".into(),
                        text: "Verifying APK v2 signature block.".into(),
                        started_at: mh_fixtures::NOW_MS - 1_500,
                        finished_at: None,
                        active: true,
                        after_message: Some("milo-2".into()),
                    },
                ],
                tool_calls: vec![
                    AgentToolCall {
                        id: "tc-read".into(),
                        kind: ActivityKind::Reading,
                        title: "read_file".into(),
                        target: Some("build.gradle.kts".into()),
                        targets: vec!["build.gradle.kts".into(), "signing.properties".into()],
                        detail: Some("Inspect release signingConfig".into()),
                        output: Some("signingConfig release ok".into()),
                        status: ToolCallStatus::Done,
                        started_at: mh_fixtures::NOW_MS - 6_500,
                        finished_at: Some(mh_fixtures::NOW_MS - 5_900),
                        after_message: Some("milo-1".into()),
                    },
                    AgentToolCall {
                        id: "tc-run".into(),
                        kind: ActivityKind::Running,
                        title: "run_command".into(),
                        target: Some("gradle assembleRelease".into()),
                        targets: Vec::new(),
                        detail: Some("./gradlew :app:assembleRelease".into()),
                        output: None,
                        status: ToolCallStatus::Running,
                        started_at: mh_fixtures::NOW_MS - 2_000,
                        finished_at: None,
                        after_message: Some("milo-2".into()),
                    },
                    AgentToolCall {
                        id: "tc-fail".into(),
                        kind: ActivityKind::Running,
                        title: "apksigner".into(),
                        target: Some("app-release.apk".into()),
                        targets: Vec::new(),
                        detail: Some("apksigner verify app-release.apk".into()),
                        output: Some("DOES NOT VERIFY: missing v3 block".into()),
                        status: ToolCallStatus::Failed,
                        started_at: mh_fixtures::NOW_MS - 5_500,
                        finished_at: Some(mh_fixtures::NOW_MS - 5_100),
                        after_message: Some("milo-1".into()),
                    },
                ],
                subagents_count: 2,
                revision: 5,
            },
        );
    });
    ui.click(&list::row_key("milo"));
    let settled_grp = "grp:6:milo-1:t:th-done";
    let live_grp = "grp:6:milo-2:c:tc-run";
    let settled_head = format!("agent-group-{settled_grp}");
    let live_head = format!("agent-group-{live_grp}");
    assert!(ui.shows("load-older-agent-milo"));
    assert!(ui.shows(&settled_head));
    assert!(ui.shows(&live_head));
    assert!(ui.shows("agent-composer-subagents-milo"));

    // Settled group starts collapsed: inner rows stay hidden until expanded
    assert!(!ui.shows("agent-thinking-th-done"));
    assert!(!ui.shows("agent-tool-tc-read"));
    assert!(!ui.shows("agent-tool-tc-fail"));
    // All-live group auto-expands so live items stay visible immediately
    assert!(ui.shows("agent-tool-tc-run"));
    assert!(ui.shows("agent-thinking-th-active"));

    let summary_text = drawn_text(&ui);
    assert!(
        summary_text.contains("Load older messages"),
        "{summary_text}"
    );
    assert!(summary_text.contains("2 tools"), "{summary_text}");
    assert!(summary_text.contains("1 failed"), "{summary_text}");
    assert!(summary_text.contains("1 thought"), "{summary_text}");
    assert!(summary_text.contains("3.4s"), "{summary_text}");
    assert!(summary_text.contains("Running 1 tool"), "{summary_text}");
    assert!(summary_text.contains("Thinking"), "{summary_text}");
    assert!(
        !summary_text.contains("ACP") && !summary_text.contains("acp:"),
        "{summary_text}"
    );

    // Expanding settled group reveals inner rows (still collapsed individually)
    ui.click(&settled_head);
    assert!(ui.shows("agent-thinking-th-done"));
    assert!(ui.shows("agent-tool-tc-read"));
    assert!(ui.shows("agent-tool-tc-fail"));
    assert!(!ui.shows("agent-thinking-th-done-body"));
    assert!(!ui.shows("agent-tool-tc-read-details"));
    assert!(!ui.shows("agent-tool-tc-fail-details"));

    let text = drawn_text(&ui);
    assert!(text.contains("Thought for 2.4s"), "{text}");
    assert!(text.contains("build.gradle.kts"), "{text}");

    // Clicking thinking row expands reasoning text and clicking again collapses it
    ui.click("agent-thinking-th-done");
    assert!(ui.shows("agent-thinking-th-done-body"));
    assert!(drawn_text(&ui).contains("Checked Gradle signing configuration"));
    ui.click("agent-thinking-th-done");
    assert!(!ui.shows("agent-thinking-th-done-body"));

    // Clicking tool rows expands targets, detail, and output/error cleanly
    ui.click("agent-tool-tc-read");
    assert!(ui.shows("agent-tool-tc-read-details"));
    let read_text = drawn_text(&ui);
    assert!(read_text.contains("signing.properties"), "{read_text}");
    assert!(
        read_text.contains("signingConfig release ok"),
        "{read_text}"
    );

    ui.click("agent-tool-tc-fail");
    assert!(ui.shows("agent-tool-tc-fail-details"));
    assert!(drawn_text(&ui).contains("missing v3 block"));

    // Spanish localization updates group and thinking labels cleanly
    ui.update(|s| {
        s.edit_offline(|state| state.settings.general.language = "es".into());
    });
    let es_text = drawn_text(&ui);
    assert!(es_text.contains("2 herramientas"), "{es_text}");
    assert!(es_text.contains("1 falló"), "{es_text}");
    assert!(es_text.contains("1 pensamiento"), "{es_text}");
    assert!(es_text.contains("Ejecutando 1 herramienta"), "{es_text}");
    assert!(es_text.contains("Pensó durante 2.4s"), "{es_text}");
    assert!(es_text.contains("Pensando"), "{es_text}");

    // Bot chats stay clean: no tool calls, no thinking rows, no groups, no subagents/steps pills
    let mut bot_ui = Harness::new(|s| {
        s.panel.bots.tab = super::super::bots::PanelTab::Bots;
        s.panel.bots.open_bot("bot-sol".into());
        s.panel.activity.seed(
            "bot-sol",
            AgentActivityResponse {
                agent_id: "bot-sol".into(),
                thinking: vec![AgentThinkingSegment {
                    id: "bot-th".into(),
                    text: "Should never show".into(),
                    started_at: mh_fixtures::NOW_MS - 3_000,
                    finished_at: Some(mh_fixtures::NOW_MS - 1_000),
                    active: false,
                    after_message: None,
                }],
                tool_calls: vec![
                    AgentToolCall {
                        id: "bot-tc-1".into(),
                        kind: ActivityKind::Running,
                        title: "bash".into(),
                        target: Some("ls".into()),
                        targets: Vec::new(),
                        detail: None,
                        output: None,
                        status: ToolCallStatus::Done,
                        started_at: mh_fixtures::NOW_MS - 2_000,
                        finished_at: Some(mh_fixtures::NOW_MS - 1_000),
                        after_message: None,
                    },
                    AgentToolCall {
                        id: "bot-tc-2".into(),
                        kind: ActivityKind::Reading,
                        title: "read".into(),
                        target: Some("README.md".into()),
                        targets: Vec::new(),
                        detail: None,
                        output: None,
                        status: ToolCallStatus::Done,
                        started_at: mh_fixtures::NOW_MS - 900,
                        finished_at: Some(mh_fixtures::NOW_MS - 500),
                        after_message: None,
                    },
                ],
                subagents_count: 1,
                revision: 1,
            },
        );
    });
    assert!(!bot_ui.shows("agent-thinking-bot-th"));
    assert!(!bot_ui.shows("agent-tool-bot-tc-1"));
    assert!(!bot_ui.shows("agent-tool-bot-tc-2"));
    assert!(
        !bot_ui.0.elements().iter().any(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("agent-group-"))
        }),
        "bot chats must never render activity groups"
    );
    assert!(!bot_ui.shows("agent-composer-subagents"));
    assert!(!bot_ui.shows("agent-composer-progress"));
    let _ = &mut bot_ui;
}

#[test]
fn activity_grouping_boundaries_singletons_and_unloaded_anchors() {
    use super::super::drawer::{ActivityItemRef, TimelineEntry, build_timeline};
    use mh_protocol::agents::{AgentCompletionNotice, RunStatus, ScheduledRunNotice};
    use mh_protocol::chat::ActivityKind;
    use mh_protocol::history::{
        AgentActivityResponse, AgentThinkingSegment, AgentToolCall, ToolCallStatus,
    };

    let make_tool = |id: &str, started_at: i64, after: Option<&str>| AgentToolCall {
        id: id.into(),
        kind: ActivityKind::Reading,
        title: "read_file".into(),
        target: Some(format!("{id}.rs")),
        targets: Vec::new(),
        detail: None,
        output: None,
        status: ToolCallStatus::Done,
        started_at,
        finished_at: Some(started_at + 100),
        after_message: after.map(str::to_owned),
    };
    let make_think = |id: &str, started_at: i64, after: Option<&str>| AgentThinkingSegment {
        id: id.into(),
        text: "thinking".into(),
        started_at,
        finished_at: Some(started_at + 100),
        active: false,
        after_message: after.map(str::to_owned),
    };

    let mut base = mh_fixtures::demo().agents.agents[0].clone();
    base.task = "Initial task".into();
    base.answer = String::new();
    base.inspector = Some(mh_protocol::agents::Inspector::Task {
        note: "Fallback note".into(),
    });
    let mut sched = message("m-sched", AgentMessageSender::Chief, "");
    sched.scheduled_run = Some(ScheduledRunNotice {
        task_id: "t1".into(),
        task_name: "Nightly".into(),
        run_id: "r1".into(),
        status: RunStatus::Done,
        at: 100,
    });
    let mut comp = message("m-comp", AgentMessageSender::Chief, "");
    comp.agent_completion = Some(AgentCompletionNotice {
        agent_id: "sub-1".into(),
        agent_name: "Sub".into(),
        folder: "proj".into(),
        task: "Check".into(),
        status: RunStatus::Done,
        duration_ms: Some(1_000),
        pr_number: None,
        pr_url: None,
        summary: "ok".into(),
        at: 200,
    });
    let mut err_msg = message("m-err", AgentMessageSender::Agent, "");
    err_msg.error = Some("boom".into());
    base.messages = vec![
        message("m-owner", AgentMessageSender::Owner, "hi"),
        message("m-chief", AgentMessageSender::Chief, "go"),
        sched,
        comp,
        err_msg,
        message("m-agent", AgentMessageSender::Agent, "done"),
    ];
    base.status = Status::Done;

    let act = AgentActivityResponse {
        agent_id: base.id.clone(),
        thinking: vec![
            make_think("th-solo", 500, Some("m-owner")),
            make_think("th-h3", 300, Some("unloaded-b")),
        ],
        tool_calls: vec![
            // Different unloaded anchors in head must never merge
            make_tool("tc-h1", 100, Some("unloaded-a")),
            make_tool("tc-h2", 200, Some("unloaded-a")),
            make_tool("tc-h4", 400, Some("unloaded-c")),
            // Single tool call stays standalone
            make_tool("tc-solo", 600, Some("m-chief")),
            // Separate groups broken by scheduled_run, completion, and error messages
            make_tool("tc-s1", 700, Some("m-sched")),
            make_tool("tc-s2", 800, Some("m-sched")),
            make_tool("tc-c1", 900, Some("m-comp")),
            make_tool("tc-c2", 1000, Some("m-comp")),
            make_tool("tc-e1", 1100, Some("m-err")),
            make_tool("tc-e2", 1200, Some("m-err")),
        ],
        subagents_count: 0,
        revision: 1,
    };

    let (timeline, _) = build_timeline(&base, Some(&act), true, true);
    assert!(matches!(timeline[0], TimelineEntry::Task));
    // Head: [unloaded-a (2 -> group), unloaded-b (1 -> thinking), unloaded-c (1 -> tool)]
    match &timeline[1] {
        TimelineEntry::ActivityGroup(g) => {
            assert_eq!(g.id, "grp:10:unloaded-a:c:tc-h1");
            assert_eq!(
                g.items,
                vec![ActivityItemRef::ToolCall(0), ActivityItemRef::ToolCall(1)]
            );
        }
        other => panic!("expected unloaded-a group, got {other:?}"),
    }
    assert_eq!(timeline[2], TimelineEntry::Thinking(1));
    assert_eq!(timeline[3], TimelineEntry::ToolCall(2));
    assert_eq!(timeline[4], TimelineEntry::Message(0)); // m-owner
    assert_eq!(timeline[5], TimelineEntry::Thinking(0)); // single thinking stays standalone
    assert_eq!(timeline[6], TimelineEntry::Message(1)); // m-chief
    assert_eq!(timeline[7], TimelineEntry::ToolCall(3)); // single tool stays standalone
    assert_eq!(timeline[8], TimelineEntry::Message(2)); // m-sched
    assert!(matches!(
        &timeline[9],
        TimelineEntry::ActivityGroup(g) if g.id == "grp:7:m-sched:c:tc-s1"
    ));
    assert_eq!(timeline[10], TimelineEntry::Message(3)); // m-comp
    assert!(matches!(
        &timeline[11],
        TimelineEntry::ActivityGroup(g) if g.id == "grp:6:m-comp:c:tc-c1"
    ));
    assert_eq!(timeline[12], TimelineEntry::Message(4)); // m-err
    assert!(matches!(
        &timeline[13],
        TimelineEntry::ActivityGroup(g) if g.id == "grp:5:m-err:c:tc-e1"
    ));
    assert_eq!(timeline[14], TimelineEntry::Message(5)); // m-agent
    assert_eq!(timeline.len(), 15);

    // Task, Answer, and Note also frame and break head activity cleanly
    let mut fallback_only = base.clone();
    fallback_only.messages.clear();
    fallback_only.answer = "Final answer".into();
    let fallback_act = AgentActivityResponse {
        agent_id: fallback_only.id.clone(),
        thinking: Vec::new(),
        tool_calls: vec![make_tool("tc-a", 10, None), make_tool("tc-b", 20, None)],
        subagents_count: 0,
        revision: 1,
    };
    let (fb_timeline, fb_note) = build_timeline(&fallback_only, Some(&fallback_act), true, true);
    assert_eq!(fb_note, Some("Fallback note"));
    assert_eq!(fb_timeline.len(), 4);
    assert!(matches!(fb_timeline[0], TimelineEntry::Task));
    assert!(matches!(
        &fb_timeline[1],
        TimelineEntry::ActivityGroup(g) if g.id == "grp:-:c:tc-a"
    ));
    assert!(matches!(fb_timeline[2], TimelineEntry::Answer));
    assert!(matches!(fb_timeline[3], TimelineEntry::Note));
}

#[test]
fn activity_group_duration_merges_intervals_and_respects_effective_status() {
    use super::super::drawer::{
        ActivityItemRef, effective_thinking_active, effective_tool_status, group_duration_ms,
    };
    use mh_protocol::chat::ActivityKind;
    use mh_protocol::history::{
        AgentActivityResponse, AgentThinkingSegment, AgentToolCall, ToolCallStatus,
    };

    assert_eq!(
        effective_tool_status(ToolCallStatus::Running, Status::Running),
        ToolCallStatus::Running
    );
    assert_eq!(
        effective_tool_status(ToolCallStatus::Running, Status::Failed),
        ToolCallStatus::Failed
    );
    assert_eq!(
        effective_tool_status(ToolCallStatus::Running, Status::Done),
        ToolCallStatus::Done
    );
    assert_eq!(
        effective_tool_status(ToolCallStatus::Failed, Status::Done),
        ToolCallStatus::Failed
    );
    assert!(effective_thinking_active(true, Status::Planning));
    assert!(!effective_thinking_active(true, Status::Done));
    assert!(!effective_thinking_active(true, Status::Failed));

    let act = AgentActivityResponse {
        agent_id: "milo".into(),
        thinking: vec![AgentThinkingSegment {
            id: "th-1".into(),
            text: "hmm".into(),
            started_at: 1_000,
            finished_at: Some(2_500),
            active: false,
            after_message: None,
        }],
        tool_calls: vec![
            // Overlaps th-1 [1_000, 2_500] and touches tc-2 [4_000, 5_000]
            AgentToolCall {
                id: "tc-1".into(),
                kind: ActivityKind::Reading,
                title: "read".into(),
                target: None,
                targets: Vec::new(),
                detail: None,
                output: None,
                status: ToolCallStatus::Done,
                started_at: 1_500,
                finished_at: Some(4_000),
                after_message: None,
            },
            AgentToolCall {
                id: "tc-2".into(),
                kind: ActivityKind::Editing,
                title: "edit".into(),
                target: None,
                targets: Vec::new(),
                detail: None,
                output: None,
                status: ToolCallStatus::Done,
                started_at: 4_000,
                finished_at: Some(5_000),
                after_message: None,
            },
            // Disjoint sequential interval [7_000, 8_500] (gap [5_000, 7_000] excluded)
            AgentToolCall {
                id: "tc-3".into(),
                kind: ActivityKind::Running,
                title: "run".into(),
                target: None,
                targets: Vec::new(),
                detail: None,
                output: None,
                status: ToolCallStatus::Running,
                started_at: 7_000,
                finished_at: Some(8_500),
                after_message: None,
            },
            // Missing started_at produces None alone
            AgentToolCall {
                id: "tc-zero".into(),
                kind: ActivityKind::Reading,
                title: "zero".into(),
                target: None,
                targets: Vec::new(),
                detail: None,
                output: None,
                status: ToolCallStatus::Done,
                started_at: 0,
                finished_at: Some(500),
                after_message: None,
            },
        ],
        subagents_count: 0,
        revision: 1,
    };
    let items = [
        ActivityItemRef::Thinking(0),
        ActivityItemRef::ToolCall(0),
        ActivityItemRef::ToolCall(1),
        ActivityItemRef::ToolCall(2),
    ];
    // Settled: [1_000, 5_000] (4_000) + [7_000, 8_500] (1_500) = 5_500ms
    assert_eq!(
        group_duration_ms(&act, &items, 10_000, Status::Done),
        Some(5_500)
    );
    // Live: tc-3 extends to now_ms=10_000 -> [1_000, 5_000] (4_000) + [7_000, 10_000] (3_000) = 7_000ms
    assert_eq!(
        group_duration_ms(&act, &items, 10_000, Status::Running),
        Some(7_000)
    );
    assert_eq!(
        group_duration_ms(&act, &[ActivityItemRef::ToolCall(3)], 10_000, Status::Done),
        None
    );
}

#[test]
fn activity_group_keyboard_toggle_preserves_inner_expand_state_and_prunes_overrides() {
    use mh_protocol::chat::ActivityKind;
    use mh_protocol::history::{
        AgentActivityResponse, AgentThinkingSegment, AgentToolCall, ToolCallStatus,
    };

    let grp_head = "agent-group-grp:6:milo-1:t:th-k";
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let milo = agent(&mut state.agents, "milo");
            milo.status = Status::Done;
            milo.tool_count = 1;
            milo.thinking_count = 1;
            milo.activity_rev = 2;
        });
        s.panel.activity.seed(
            "milo",
            AgentActivityResponse {
                agent_id: "milo".into(),
                thinking: vec![AgentThinkingSegment {
                    id: "th-k".into(),
                    text: "Keyboard thought detail".into(),
                    started_at: mh_fixtures::NOW_MS - 3_000,
                    finished_at: Some(mh_fixtures::NOW_MS - 2_000),
                    active: false,
                    after_message: Some("milo-1".into()),
                }],
                tool_calls: vec![AgentToolCall {
                    id: "tc-k".into(),
                    kind: ActivityKind::Reading,
                    title: "read_file".into(),
                    target: Some("  ".into()),
                    targets: vec!["   ".into(), "  Cargo.toml  ".into()],
                    detail: Some("Read workspace manifest".into()),
                    output: Some("ok".into()),
                    status: ToolCallStatus::Done,
                    started_at: mh_fixtures::NOW_MS - 1_900,
                    finished_at: Some(mh_fixtures::NOW_MS - 1_200),
                    after_message: Some("milo-1".into()),
                }],
                subagents_count: 0,
                revision: 2,
            },
        );
    });
    ui.click(&list::row_key("milo"));
    assert!(ui.shows(grp_head));
    assert!(!ui.shows("agent-thinking-th-k"));

    // Toggle via keyboard Enter
    ui.0.update(|_, tx| tx.focus(grp_head, true));
    ui.0.frame(1.0);
    ui.press(Key::Enter);
    assert!(ui.shows("agent-thinking-th-k"));
    assert!(ui.shows("agent-tool-tc-k"));
    // Whitespace target falls back to trimmed entry from tc.targets; blank/duplicate chips are omitted
    let k_text = drawn_text(&ui);
    assert!(k_text.contains("Cargo.toml"), "{k_text}");
    assert_eq!(k_text.matches("Cargo.toml").count(), 1, "{k_text}");

    // Expand both inner rows, collapse the group with Enter, re-expand with Enter: inner state persists
    ui.click("agent-thinking-th-k");
    ui.click("agent-tool-tc-k");
    assert!(ui.shows("agent-thinking-th-k-body"));
    assert!(ui.shows("agent-tool-tc-k-details"));
    ui.0.update(|_, tx| tx.focus(grp_head, true));
    ui.0.frame(1.0);
    ui.press(Key::Enter);
    assert!(!ui.shows("agent-thinking-th-k"));
    assert!(!ui.shows("agent-tool-tc-k"));
    ui.press(Key::Enter);
    assert!(ui.shows("agent-thinking-th-k-body"));
    assert!(ui.shows("agent-tool-tc-k-details"));

    // prune_if_needed removes evicted agent's group_overrides alongside tool/thinking toggles
    let mut cache = super::super::activity::ActivityState::default();
    for i in 0..26 {
        let id = format!("ag-{i}");
        cache.seed(
            id.clone(),
            AgentActivityResponse {
                agent_id: id.clone(),
                revision: 1,
                ..AgentActivityResponse::default()
            },
        );
        cache.toggle_tool(format!("{id}:tc"));
        cache.toggle_thinking(format!("{id}:th"));
        cache.set_group_override(format!("{id}:grp"), true);
    }
    cache.prune_if_needed("ag-25");
    assert!(!cache.is_tool_expanded("ag-0:tc"));
    assert!(!cache.is_thinking_expanded("ag-0:th"));
    assert_eq!(cache.group_override("ag-0:grp"), None);
    assert_eq!(cache.group_override("ag-25:grp"), Some(true));
}

#[test]
fn activity_group_active_pinned_live_settles_and_all_live_collapses_on_click() {
    use mh_protocol::chat::ActivityKind;
    use mh_protocol::history::{
        AgentActivityResponse, AgentThinkingSegment, AgentToolCall, ToolCallStatus,
    };

    let mixed_head = "agent-group-grp:6:milo-1:c:tc-done-1";
    let all_live_head = "agent-group-grp:6:milo-2:t:th-zero";
    let mut ui = Harness::new(|s| {
        s.shell.working.agent_elapsed = 5.0;
        s.edit_offline(|state| {
            let milo = agent(&mut state.agents, "milo");
            milo.status = Status::Running;
            milo.tool_count = 3;
            milo.thinking_count = 2;
            milo.activity_rev = 3;
        });
        s.panel.activity.seed(
            "milo",
            AgentActivityResponse {
                agent_id: "milo".into(),
                thinking: vec![
                    AgentThinkingSegment {
                        id: "th-live-1".into(),
                        text: "Checking output".into(),
                        started_at: mh_fixtures::NOW_MS - 1_200,
                        finished_at: None,
                        active: true,
                        after_message: Some("milo-1".into()),
                    },
                    // started_at == 0 must not fabricate "0.0s"
                    AgentThinkingSegment {
                        id: "th-zero".into(),
                        text: "No timestamp".into(),
                        started_at: 0,
                        finished_at: None,
                        active: true,
                        after_message: Some("milo-2".into()),
                    },
                ],
                tool_calls: vec![
                    AgentToolCall {
                        id: "tc-done-1".into(),
                        kind: ActivityKind::Reading,
                        title: "read_file".into(),
                        target: Some("a.rs".into()),
                        targets: Vec::new(),
                        detail: None,
                        output: None,
                        status: ToolCallStatus::Done,
                        started_at: mh_fixtures::NOW_MS - 4_000,
                        finished_at: Some(mh_fixtures::NOW_MS - 3_500),
                        after_message: Some("milo-1".into()),
                    },
                    AgentToolCall {
                        id: "tc-live-2".into(),
                        kind: ActivityKind::Running,
                        title: "run_command".into(),
                        target: Some("cargo".into()),
                        targets: Vec::new(),
                        detail: None,
                        output: None,
                        status: ToolCallStatus::Running,
                        started_at: mh_fixtures::NOW_MS - 2_000,
                        finished_at: None,
                        after_message: Some("milo-2".into()),
                    },
                ],
                subagents_count: 0,
                revision: 3,
            },
        );
    });
    ui.click(&list::row_key("milo"));

    // Mixed group (settled prefix + live tail): collapsed summary + ONLY live item pinned underneath
    assert!(ui.shows(mixed_head));
    assert!(!ui.shows("agent-tool-tc-done-1"));
    assert!(ui.shows("agent-thinking-th-live-1"));

    // All-live group auto-expands; th-zero does not fabricate "0.0s"
    assert!(ui.shows(all_live_head));
    assert!(ui.shows("agent-tool-tc-live-2"));
    assert!(ui.shows("agent-thinking-th-zero"));
    assert!(!drawn_text(&ui).contains("0.0s"), "{}", drawn_text(&ui));

    // Clicking mixed group expands settled prefix as well; clicking again restores pinned-only view
    ui.click(mixed_head);
    assert!(ui.shows("agent-tool-tc-done-1"));
    assert!(ui.shows("agent-thinking-th-live-1"));
    ui.click(mixed_head);
    assert!(!ui.shows("agent-tool-tc-done-1"));
    assert!(ui.shows("agent-thinking-th-live-1"));

    // All-live group collapses cleanly on click
    ui.click(all_live_head);
    assert!(!ui.shows("agent-tool-tc-live-2"));
    assert!(!ui.shows("agent-thinking-th-zero"));

    // Without a manual override, an active mixed group auto-collapses to 1 summary row when the agent settles
    let mut settling_ui = Harness::new(|s| {
        s.shell.working.agent_elapsed = 5.0;
        s.edit_offline(|state| {
            let milo = agent(&mut state.agents, "milo");
            milo.status = Status::Running;
            milo.tool_count = 1;
            milo.thinking_count = 2;
            milo.activity_rev = 3;
            // Add a third message so standalone th-zero can also be verified
            milo.messages.push(message(
                "milo-3",
                AgentMessageSender::Agent,
                "Standalone check",
            ));
        });
        s.panel.activity.seed(
            "milo",
            AgentActivityResponse {
                agent_id: "milo".into(),
                thinking: vec![
                    AgentThinkingSegment {
                        id: "th-live-1".into(),
                        text: "Checking output".into(),
                        started_at: mh_fixtures::NOW_MS - 1_200,
                        finished_at: None,
                        active: true,
                        after_message: Some("milo-1".into()),
                    },
                    AgentThinkingSegment {
                        id: "th-solo-zero".into(),
                        text: "No timestamp".into(),
                        started_at: 0,
                        finished_at: None,
                        active: true,
                        after_message: Some("milo-3".into()),
                    },
                ],
                tool_calls: vec![AgentToolCall {
                    id: "tc-done-1".into(),
                    kind: ActivityKind::Reading,
                    title: "read_file".into(),
                    target: Some("a.rs".into()),
                    targets: Vec::new(),
                    detail: None,
                    output: None,
                    status: ToolCallStatus::Done,
                    started_at: mh_fixtures::NOW_MS - 4_000,
                    finished_at: Some(mh_fixtures::NOW_MS - 3_500),
                    after_message: Some("milo-1".into()),
                }],
                subagents_count: 0,
                revision: 3,
            },
        );
    });
    settling_ui.click(&list::row_key("milo"));
    assert!(settling_ui.shows(mixed_head));
    assert!(!settling_ui.shows("agent-tool-tc-done-1"));
    assert!(settling_ui.shows("agent-thinking-th-live-1"));
    assert!(settling_ui.shows("agent-thinking-th-solo-zero"));
    assert!(
        !drawn_text(&settling_ui).contains("0.0s"),
        "{}",
        drawn_text(&settling_ui)
    );
    replace(&mut settling_ui, "milo", |milo| milo.status = Status::Done);
    assert!(settling_ui.shows(mixed_head));
    assert!(!settling_ui.shows("agent-tool-tc-done-1"));
    assert!(!settling_ui.shows("agent-thinking-th-live-1"));
}

#[test]
fn activity_group_localization_en_and_es_singular_and_plural() {
    use super::super::texts;
    use mh_i18n::Lang::{En, Es};

    // Running-only tools
    assert_eq!(
        texts::activity_group_primary(En, 1, 1, 0, 0, 0),
        "Running 1 tool"
    );
    assert_eq!(
        texts::activity_group_primary(En, 3, 3, 0, 0, 0),
        "Running 3 tools"
    );
    assert_eq!(
        texts::activity_group_primary(Es, 1, 1, 0, 0, 0),
        "Ejecutando 1 herramienta"
    );
    assert_eq!(
        texts::activity_group_primary(Es, 3, 3, 0, 0, 0),
        "Ejecutando 3 herramientas"
    );

    // Mixed / settled tools
    assert_eq!(texts::activity_group_primary(En, 1, 0, 0, 1, 0), "1 tool");
    assert_eq!(texts::activity_group_primary(En, 4, 1, 1, 1, 0), "4 tools");
    assert_eq!(
        texts::activity_group_primary(Es, 1, 0, 0, 1, 0),
        "1 herramienta"
    );
    assert_eq!(
        texts::activity_group_primary(Es, 4, 1, 1, 1, 0),
        "4 herramientas"
    );

    // Thinking-only groups
    assert_eq!(texts::activity_group_primary(En, 0, 0, 0, 2, 1), "Thinking");
    assert_eq!(texts::activity_group_primary(Es, 0, 0, 0, 2, 1), "Pensando");
    assert_eq!(
        texts::activity_group_primary(En, 0, 0, 0, 2, 0),
        "2 thoughts"
    );
    assert_eq!(
        texts::activity_group_primary(Es, 0, 0, 0, 2, 0),
        "2 pensamientos"
    );

    // Badges
    assert_eq!(texts::activity_group_running(En, 2), "2 running");
    assert_eq!(texts::activity_group_running(Es, 2), "2 en curso");
    assert_eq!(texts::activity_group_failed(En, 1), "1 failed");
    assert_eq!(texts::activity_group_failed(Es, 1), "1 falló");
    assert_eq!(texts::activity_group_failed(Es, 2), "2 fallaron");
    assert_eq!(texts::activity_group_thoughts(En, 1), "1 thought");
    assert_eq!(texts::activity_group_thoughts(Es, 1), "1 pensamiento");

    // Accessible summaries
    assert_eq!(
        texts::activity_group_a11y(En, 2, 1, 1, 1, Some("4.2s")),
        "Activity group, 2 done, 1 failed, 1 running, 1 thought, 4.2s"
    );
    assert_eq!(
        texts::activity_group_a11y(Es, 1, 1, 2, 2, None),
        "Grupo de actividad, 1 lista, 1 falló, 2 en curso, 2 pensamientos"
    );
}

#[test]
fn subagents_pill_renders_left_of_steps_left_and_opens_mutually_exclusive_popover() {
    use mh_protocol::agents::{PlanStep, PlanStepStatus};

    let sub_key = crate::panel::drawer::subagents_trigger_key("milo");
    let prog_key = crate::panel::drawer::progress_trigger_key("milo");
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
    assert!(ui.shows(&sub_key));
    assert!(ui.shows(&prog_key));

    let drawer_rect = rect(&ui, "drawer");
    let sub_rect = rect(&ui, &sub_key);
    let prog_rect = rect(&ui, &prog_key);
    assert!(
        sub_rect[0] + sub_rect[2] <= prog_rect[0] + 1.0,
        "subagents pill ({sub_rect:?}) must sit to the left of progress pill ({prog_rect:?})"
    );

    // Clicking subagents pill opens popover right-aligned directly above its trigger pill
    ui.click(&sub_key);
    assert!(ui.shows("agent-subagents-popover"));
    let sub_pop = rect(&ui, "agent-subagents-popover");
    assert!(
        ((sub_pop[0] + sub_pop[2]) - (sub_rect[0] + sub_rect[2])).abs() <= 1.5,
        "subagents popover ({sub_pop:?}) must right-align to pill ({sub_rect:?})"
    );
    assert!(
        (sub_rect[1] - (sub_pop[1] + sub_pop[3]) - 10.0).abs() <= 1.5,
        "subagents popover ({sub_pop:?}) must sit 10pt above pill ({sub_rect:?})"
    );
    assert!(
        sub_pop[0] >= drawer_rect[0] - 0.5,
        "subagents popover ({sub_pop:?}) must not overflow left of drawer ({drawer_rect:?})"
    );
    let text = drawn_text(&ui);
    assert!(text.contains("Duna"), "{text}");
    assert!(text.contains("Rolo"), "{text}");

    // Clicking progress pill closes subagents popover and opens progress popover right-aligned
    ui.click(&prog_key);
    assert!(!ui.shows("agent-subagents-popover"));
    assert!(ui.shows("agent-progress-popover"));
    let prog_pop = rect(&ui, "agent-progress-popover");
    assert!(
        ((prog_pop[0] + prog_pop[2]) - (prog_rect[0] + prog_rect[2])).abs() <= 1.5,
        "progress popover ({prog_pop:?}) must right-align to pill ({prog_rect:?})"
    );
    assert!(
        (prog_rect[1] - (prog_pop[1] + prog_pop[3]) - 10.0).abs() <= 1.5,
        "progress popover ({prog_pop:?}) must sit 10pt above pill ({prog_rect:?})"
    );
    assert!(
        prog_pop[0] >= drawer_rect[0] - 0.5,
        "progress popover ({prog_pop:?}) must not overflow left of drawer ({drawer_rect:?})"
    );

    // Clicking subagents pill again closes progress popover
    ui.click(&sub_key);
    assert!(ui.shows("agent-subagents-popover"));
    assert!(!ui.shows("agent-progress-popover"));
}

#[test]
fn deployed_agent_popovers_align_above_drawer_pills_with_background_bot_activity() {
    use crate::app::{self, AppState, Drawer};
    use mh_protocol::agents::{PlanStep, PlanStepStatus};
    use rune::{Env, Runtime};

    let mut state = AppState::demo();
    state.nav.bots_v2 = true;
    state.panel.bots.right_sidebar_open = false;
    state.edit_offline(|w| {
        if let Some(bot) = w.agents.agents.iter_mut().find(|a| a.id == "bot-sol") {
            bot.status = Status::Running;
            bot.plan = vec![
                PlanStep {
                    title: "Bot background step 1".into(),
                    status: PlanStepStatus::Completed,
                },
                PlanStep {
                    title: "Bot background step 2".into(),
                    status: PlanStepStatus::InProgress,
                },
            ];
        }
        // Attach a subagent to the background bot too so both subagents & progress pills exist
        let mut bot_sub = agent(&mut w.agents, "duna").clone();
        bot_sub.id = "bot-sol-sub-1".into();
        bot_sub.name = "BotSub".into();
        bot_sub.parent = Some("bot-sol".into());
        w.agents.agents.push(bot_sub);

        let milo = agent(&mut w.agents, "milo");
        milo.status = Status::Running;
        milo.plan = vec![
            PlanStep {
                title: "Check out branch".into(),
                status: PlanStepStatus::Completed,
            },
            PlanStep {
                title: "Run Daytona checks".into(),
                status: PlanStepStatus::InProgress,
            },
            PlanStep {
                title: "Open PR".into(),
                status: PlanStepStatus::Pending,
            },
        ];
    });
    state.nav.drawer = Some(Drawer::Inspector("milo".into()));

    let mut rt = Runtime::new(state, app::view, (1728.0, 1080.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0);

    let find_rect = |rt: &Runtime<AppState>, key: &str| -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("missing element {key}"))
            .rect
    };

    let drawer_rect = find_rect(&rt, "drawer");
    let bot_prog_key = crate::panel::drawer::progress_trigger_key("bot-sol");
    let milo_prog_key = crate::panel::drawer::progress_trigger_key("milo");
    let milo_sub_key = crate::panel::drawer::subagents_trigger_key("milo");

    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(bot_prog_key.as_str())),
        "bot chats hide progress pills"
    );
    let milo_prog_rect = find_rect(&rt, &milo_prog_key);
    let milo_sub_rect = find_rect(&rt, &milo_sub_key);

    // Open "N steps left" popover in the deployed agent drawer
    rt.click(&milo_prog_key);
    rt.frame(1.0);
    let prog_pop = find_rect(&rt, "agent-progress-popover");
    let prog_pop_right = prog_pop[0] + prog_pop[2];
    let milo_prog_right = milo_prog_rect[0] + milo_prog_rect[2];
    assert!(
        (prog_pop_right - milo_prog_right).abs() <= 1.5,
        "progress popover right ({prog_pop_right}) must align to drawer pill right ({milo_prog_right}); pop={prog_pop:?}"
    );
    assert!(
        (milo_prog_rect[1] - (prog_pop[1] + prog_pop[3]) - 10.0).abs() <= 1.5,
        "progress popover ({prog_pop:?}) must sit 10pt above drawer pill ({milo_prog_rect:?})"
    );
    assert!(
        prog_pop[0] >= drawer_rect[0] + 7.5,
        "progress popover ({prog_pop:?}) must not overflow left of drawer ({drawer_rect:?})"
    );

    // Open "N subagents" popover in the deployed agent drawer
    rt.click(&milo_sub_key);
    rt.frame(1.0);
    let sub_pop = find_rect(&rt, "agent-subagents-popover");
    let sub_pop_right = sub_pop[0] + sub_pop[2];
    let milo_sub_right = milo_sub_rect[0] + milo_sub_rect[2];
    assert!(
        (sub_pop_right - milo_sub_right).abs() <= 1.5,
        "subagents popover right ({sub_pop_right}) must align to drawer pill right ({milo_sub_right}); pop={sub_pop:?}"
    );
    assert!(
        (milo_sub_rect[1] - (sub_pop[1] + sub_pop[3]) - 10.0).abs() <= 1.5,
        "subagents popover ({sub_pop:?}) must sit 10pt above drawer pill ({milo_sub_rect:?})"
    );
    assert!(
        sub_pop[0] >= drawer_rect[0] + 7.5,
        "subagents popover ({sub_pop:?}) must not overflow left of drawer ({drawer_rect:?})"
    );

    // Narrow window: drawer boundary keeps popover clamped inside the drawer column
    let mut narrow_state = AppState::demo();
    narrow_state.nav.bots_v2 = false;
    narrow_state.nav.panel_open = true;
    narrow_state.edit_offline(|w| {
        let milo = agent(&mut w.agents, "milo");
        milo.plan = vec![
            PlanStep {
                title: "Long step label that stays clamped cleanly inside a narrow drawer".into(),
                status: PlanStepStatus::InProgress,
            },
            PlanStep {
                title: "Second step".into(),
                status: PlanStepStatus::Pending,
            },
        ];
    });
    narrow_state.nav.drawer = Some(Drawer::Inspector("milo".into()));
    narrow_state.panel.progress_popover =
        Some(crate::panel::ProgressPopover::Drawer("milo".into()));
    let mut narrow = Runtime::new(narrow_state, app::view, (900.0, 620.0), Env::new(true, 1.0));
    narrow.frame(0.0);
    narrow.frame(1.0);
    let narrow_drawer = find_rect(&narrow, "drawer");
    let narrow_pop = find_rect(&narrow, "agent-progress-popover");
    assert!(
        narrow_pop[0] >= narrow_drawer[0] - 0.5
            && narrow_pop[0] + narrow_pop[2] <= narrow_drawer[0] + narrow_drawer[2] + 0.5,
        "narrow drawer popover ({narrow_pop:?}) must stay inside drawer ({narrow_drawer:?})"
    );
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

#[test]
fn replying_in_agent_drawer_shows_strip_escapes_sends_and_renders_quote() {
    use crate::shell::recording::{self, RecordingTarget};

    let mut ui = opened("milo");
    hover(&mut ui, "agent-msg-milo-2");
    ui.click("agent-msg-milo-2-reply");
    assert!(ui.shows("agent-reply-strip"));
    assert_eq!(ui.focused().as_deref(), Some("agent-chat-composer"));
    assert_eq!(
        ui.state().panel.agent_reply("milo").map(String::as_str),
        Some("milo-2")
    );
    let strip_text = drawn_text(&ui);
    assert!(strip_text.contains("Replying to Milo"), "{strip_text}");
    assert!(
        strip_text.contains("Compiling release bundle in worktree"),
        "{strip_text}"
    );

    // Escape inside composer cancels reply without closing the drawer
    ui.escape();
    assert!(!ui.shows("agent-reply-strip"));
    assert!(ui.shows("drawer"));

    // Escape outside composer also cancels reply before closing the drawer
    hover(&mut ui, "agent-msg-milo-2");
    ui.click("agent-msg-milo-2-reply");
    assert!(ui.shows("agent-reply-strip"));
    ui.0.update(|_, tx| tx.focus("agent-msg-milo-2", false));
    ui.0.frame(1.0);
    ui.escape();
    assert!(!ui.shows("agent-reply-strip"));
    assert!(ui.shows("drawer"));
    ui.escape();
    assert!(!ui.shows("drawer"));

    // Reopen, reply to real message, empty send preserves reply, non-empty send clears & sends reply_to
    ui.click(&list::row_key("milo"));
    hover(&mut ui, "agent-msg-milo-2");
    ui.click("agent-msg-milo-2-reply");
    ui.press(rune::Key::Enter);
    assert!(ui.sent().is_empty());
    assert!(ui.shows("agent-reply-strip"));

    ui.click("agent-chat-composer");
    ui.type_text("Checked!");
    ui.click("agent-composer-send");
    assert!(!ui.shows("agent-reply-strip"));
    let sent_cmd = ui.sent()[0].clone();
    assert_eq!(
        sent_cmd,
        Command::Agents(AgentCommand::SendMessage {
            agent: "milo".into(),
            text: "Checked!".into(),
            attachments: Vec::new(),
            reply_to: Some("milo-2".into()),
        })
    );

    // Failure restores reply_to alongside composer text
    ui.0.update(|s, tx| {
        crate::app::report_failure(
            s,
            Failure {
                command: sent_cmd,
                problem: Problem::Offline,
            },
            tx,
        );
    });
    ui.0.frame(1.0);
    assert!(ui.shows("agent-reply-strip"));
    assert_eq!(
        ui.state().panel.agent_reply("milo").map(String::as_str),
        Some("milo-2")
    );

    // Voice recording keeps reply strip visible and forwards reply_to in RequestChangesAudio
    ui.0.update(|s, tx| {
        recording::start_with_target(
            RecordingTarget::Agent("milo".into()),
            s,
            tx,
            |config, opened| {
                let (stream, writer) = rune::AudioInputStream::open_synthetic(config).unwrap();
                writer.push_sine(440.0, 0.5, 16_000);
                let _ = opened.send(Ok(stream));
            },
        );
    });
    ui.0.frame(0.1);
    assert!(ui.shows("rec-strip"));
    assert!(ui.shows("agent-reply-strip"));
    ui.click("rec-send");
    assert!(!ui.shows("agent-reply-strip"));
    let voice_cmd = ui
        .sent()
        .iter()
        .find(|c| matches!(c, Command::Agents(AgentCommand::RequestChangesAudio { .. })))
        .cloned()
        .expect("RequestChangesAudio sent");
    assert!(matches!(
        &voice_cmd,
        Command::Agents(AgentCommand::RequestChangesAudio {
            agent,
            gate: None,
            reply_to,
            ..
        }) if agent == "milo" && reply_to.as_deref() == Some("milo-2")
    ));

    // Persisted message with reply_to renders quote above message and updates if target changes
    ui.receive(&Event::Agents(AgentEvent::AgentMessageUpserted {
        agent: "milo".into(),
        message: Box::new(AgentMessage {
            reply_to: Some("milo-2".into()),
            ..message("milo-reply", AgentMessageSender::Owner, "Got it")
        }),
    }));
    assert!(ui.shows("agent-msg-milo-reply-reply-quote"));
    let quote_text = drawn_text(&ui);
    assert!(quote_text.contains("Milo"), "{quote_text}");
    assert!(
        quote_text.contains("Compiling release bundle in worktree"),
        "{quote_text}"
    );
    replace(&mut ui, "milo", |milo| {
        if let Some(m) = milo.messages.iter_mut().find(|m| m.id == "milo-2") {
            m.text = "Updated **target** snippet".into();
        }
    });
    let updated_text = drawn_text(&ui);
    assert!(
        updated_text.contains("Updated target snippet"),
        "{updated_text}"
    );

    // Failed RequestChangesAudio restores reply_to
    ui.0.update(|s, tx| {
        crate::app::report_failure(
            s,
            Failure {
                command: voice_cmd,
                problem: Problem::Offline,
            },
            tx,
        );
    });
    ui.0.frame(1.0);
    assert_eq!(
        ui.state().panel.agent_reply("milo").map(String::as_str),
        Some("milo-2")
    );

    // Deleted target hides strip & quote gracefully and sends reply_to: None
    ui.update(|s| {
        s.panel.agent_composers.remove("milo");
    });
    replace(&mut ui, "milo", |milo| {
        milo.messages.retain(|m| m.id != "milo-2");
    });
    assert!(!ui.shows("agent-reply-strip"));
    assert!(!ui.shows("agent-msg-milo-reply-reply-quote"));
    ui.click("agent-chat-composer");
    ui.type_text("After delete");
    ui.click("agent-composer-send");
    assert!(matches!(
        ui.sent().last(),
        Some(Command::Agents(AgentCommand::SendMessage {
            agent,
            text,
            reply_to: None,
            ..
        })) if agent == "milo" && text == "After delete"
    ));

    // Synthetic fallback rows (task-0/task-1/task-note) are ignored by Reply
    let mut fallback = opened_any("paco");
    hover(&mut fallback, "agent-msg-task-0");
    fallback.click("agent-msg-task-0-reply");
    assert!(!fallback.shows("agent-reply-strip"));
    assert!(fallback.state().panel.agent_reply("paco").is_none());
}
