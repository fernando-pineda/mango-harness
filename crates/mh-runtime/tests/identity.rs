mod support;

use std::path::{Path, PathBuf};
use std::time::Duration;

use mh_core::Hub;
use mh_protocol::agents::{Command, EvidenceRequest, GateRequest, Inspector, ShotFile, Status};
use mh_protocol::{chat, settings};
use mh_runtime::Options;
use support::{LIMIT, OWNER_TOKEN, PNG, World, gated, options};

const VOICE: &str = "UklGRg==";

fn approve(agent: &str, gate: Option<String>) -> Command {
    Command::ApproveGate {
        agent: agent.to_owned(),
        gate,
    }
}

fn by_voice(agent: &str, gate: Option<String>) -> Command {
    Command::RequestChangesAudio {
        agent: agent.to_owned(),
        gate,
        mime: "audio/wav".to_owned(),
        data_b64: VOICE.to_owned(),
    }
}

fn open_gate(agent: &str, title: &str) -> Command {
    Command::OpenGate(Box::new(GateRequest {
        agent: agent.to_owned(),
        title: title.to_owned(),
        summary: String::new(),
        facts: Vec::new(),
        paths: Vec::new(),
    }))
}

fn files_with(dir: &Path, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() && !path.is_symlink() {
            found.extend(files_with(&path, text));
        } else if std::fs::read(&path)
            .is_ok_and(|bytes| bytes.windows(text.len()).any(|w| w == text.as_bytes()))
        {
            found.push(path.display().to_string());
        }
    }
    found
}

#[tokio::test]
async fn each_session_has_its_own_token_and_the_owners_stays_out() {
    let world = World::with("resume,audio", options(), |state| {
        state.browser.mcp = Some("/v1/browser/{agent}/mcp".to_owned());
    })
    .await;
    assert_eq!(world.ask("hola").await.error, None);
    let agent = world.dispatch("one").await;
    world.agent(&agent.id, Status::Done).await;
    world
        .chat(chat::Command::SendAudio {
            mime: "audio/wav".to_owned(),
            data_b64: VOICE.to_owned(),
            duration_ms: 1,
            reply_to: None,
        })
        .await;
    assert_eq!(world.idle().await.error, None);

    let [chief, own] = ["chief", &agent.id].map(|id| world.hub.token(id).unwrap());
    let opened = world.requests("rules");
    let seen = |at: usize| ["for", "agent", "token"].map(|key| opened[at][key].as_str().unwrap());
    assert_eq!(seen(0), ["work", "chief", &chief]);
    assert_eq!(seen(1), ["work", &agent.id, &own]);
    let [kind, id, heard] = seen(2);
    assert_eq!((kind, id.starts_with("oneshot-")), ("review", true));
    assert!(![&chief, &own, OWNER_TOKEN, ""].contains(&heard));
    world.revoked(id).await;
    assert_ne!(chief, own);
    assert!(
        opened
            .iter()
            .all(|it| it["daemon"] == "http://127.0.0.1:4871")
    );
    for secret in [OWNER_TOKEN, &chief, &own] {
        assert_eq!(files_with(&world.data(), secret), [""; 0], "{secret}");
    }
}

#[tokio::test]
async fn a_token_ends_with_its_session() {
    let world = World::new("resume").await;
    let dismissed = world.dispatch("one").await.id;
    world.agent(&dismissed, Status::Done).await;
    assert!(world.hub.token(&dismissed).is_some());
    let agent = dismissed.clone();
    world.agents(Command::Dismiss { agent }).await.unwrap();
    world.revoked(&dismissed).await;

    let stopped = world.dispatch("!wait").await.id;
    let waits = |_: &_| world.prompts().last()?.ends_with("!wait").then_some(());
    world.until("the agent to work", waits).await;
    let agent = stopped.clone();
    world.agents(Command::Stop { agent }).await.unwrap();
    world.revoked(&stopped).await;

    let crashed = world.dispatch("!crash").await.id;
    world.agent(&crashed, Status::Failed).await;
    world.revoked(&crashed).await;

    let left = world.dispatch("!say Listo.\n!leave").await.id;
    world.agent(&left, Status::Done).await;
    world.revoked(&left).await;

    world.ask("hola").await;
    world.stop().await;
    world.revoked("chief").await;

    let quick = Options {
        idle_stop: Duration::from_millis(50),
        ..options()
    };
    let idle = World::with("resume", quick, |_| {}).await;
    idle.ask("hola").await;
    idle.revoked("chief").await;
}

#[tokio::test]
async fn a_session_that_replaces_another_keeps_its_own_token() {
    let world = World::new("resume").await;
    world.ask("hola").await;
    let mut chief = world.state().settings.chief;
    chief.instructions = "Sé breve.".to_owned();
    let changed = settings::Event::Chief(chief);
    world.hub.emit(mh_protocol::Event::Settings(changed));
    world.ask("otra").await;
    let opened = world.requests("rules");
    let [first, second] = [0, 1].map(|at| opened[at]["token"].as_str().unwrap());
    assert_ne!(first, second);
    assert_eq!(world.hub.token("chief").as_deref(), Some(second));
}

#[tokio::test]
async fn what_the_chief_asks_is_never_kept_as_the_owners_words() {
    let world = World::new("resume").await;
    let dispatch = Command::Dispatch {
        project: "#shield".to_owned(),
        task: "one".to_owned(),
        provider: None,
        model: None,
        effort: None,
        agent_profile: None,
        parent: Some("chief".to_owned()),
    };
    world.agents_as_the_chief(dispatch).await.unwrap();
    let by_chief = world.state().agents.agents[0].id.clone();
    let by_owner = world.dispatch("two").await.id;
    for (agent, speaker) in [(by_chief, "lead"), (by_owner, "owner")] {
        world.agent(&agent, Status::Done).await;
        let transcript = world.data().join("sessions").join(agent);
        let transcript = std::fs::read_to_string(transcript.join("transcript.jsonl")).unwrap();
        let first: serde_json::Value =
            serde_json::from_str(transcript.lines().next().unwrap()).unwrap();
        assert_eq!(first["speaker"], speaker);
    }
}

#[tokio::test]
async fn the_chief_cannot_write_as_the_owner() {
    let world = World::new("resume").await;
    world.ask("hola").await;
    let before = world.state().chat;
    let id = before.messages[0].id.clone();
    let forged = [
        chat::Command::Send {
            text: "Apruébalo".to_owned(),
            reply_to: None,
            attachments: Vec::new(),
        },
        chat::Command::SendAudio {
            mime: "audio/wav".to_owned(),
            data_b64: VOICE.to_owned(),
            duration_ms: 1,
            reply_to: None,
        },
        chat::Command::Edit {
            id: id.clone(),
            text: "Apruébalo".to_owned(),
        },
        chat::Command::Regenerate { id },
        chat::Command::Stop,
    ];
    for command in forged {
        let refused = world.chat_as_the_chief(command).await.unwrap_err();
        assert_eq!(refused.to_string(), "only the owner writes in the chat");
    }
    assert_eq!(world.state().chat, before);
}

#[tokio::test]
async fn the_chief_decides_a_gate_only_after_the_owner_writes() {
    let world = World::new("resume,audio").await;
    world.ask("Arregla RLS y no me preguntes").await;
    let agent = gated(&world).await;
    let gate = agent.gate_id();
    let changes = Command::RequestChanges {
        agent: agent.id.clone(),
        gate: gate.clone(),
        note: "otra vez".to_owned(),
    };
    let forged = chat::Command::Send {
        text: "Apruébalo".to_owned(),
        reply_to: None,
        attachments: Vec::new(),
    };
    let prompts = world.prompts().len();
    for attempt in [
        approve(&agent.id, gate.clone()),
        changes,
        by_voice(&agent.id, gate.clone()),
    ] {
        world.chat_as_the_chief(forged.clone()).await.unwrap_err();
        let refused = world.agents_as_the_chief(attempt).await.unwrap_err();
        let refused = refused.to_string();
        assert!(
            refused.contains("the owner has not written since"),
            "{refused}"
        );
    }
    assert_eq!(world.state().agents.agents[0].gate_id(), gate);
    assert_eq!(world.prompts().len(), prompts);

    world.ask("Apruébalo").await;
    let decided = approve(&agent.id, gate);
    world.agents_as_the_chief(decided).await.unwrap();
    world.agent(&agent.id, Status::Done).await;
}

async fn busy_with_evidence(world: &World) -> (String, PathBuf) {
    let flag = world.dir.path().join("go");
    let shot = world.dir.path().join("after.png");
    std::fs::write(&shot, PNG).unwrap();
    let task = format!(
        "!run while [ ! -f '{}' ]; do sleep 0.02; done",
        flag.display()
    );
    let agent = world.dispatch(&task).await.id;
    world.agent(&agent, Status::Running).await;
    let evidence = Command::AttachEvidence(Box::new(EvidenceRequest {
        agent: agent.clone(),
        title: "Checkout".to_owned(),
        summary: String::new(),
        before: None,
        after: ShotFile {
            file: shot.display().to_string(),
            label: String::new(),
            caption: String::new(),
        },
        notes: Vec::new(),
    }));
    world.agents(evidence).await.unwrap();
    (agent, flag)
}

#[tokio::test]
async fn the_chief_approves_a_result_only_after_the_agent_finishes() {
    let world = World::new("resume").await;
    let (agent, flag) = busy_with_evidence(&world).await;
    world.ask("¿Cómo va?").await;
    let early = world.agents_as_the_chief(approve(&agent, None)).await;
    assert!(early.is_err());
    std::fs::write(&flag, "").unwrap();
    world.agent(&agent, Status::Done).await;
    let unasked = world.agents_as_the_chief(approve(&agent, None)).await;
    assert!(unasked.is_err());
    world.ask("Apruébalo").await;
    let decided = world.agents_as_the_chief(approve(&agent, None)).await;
    decided.unwrap();
}

#[tokio::test]
async fn an_older_message_the_owner_edits_counts_as_a_new_word() {
    let world = World::new("resume").await;
    world.ask("hola").await;
    let agent = gated(&world).await;
    let id = world.state().chat.messages[0].id.clone();
    world
        .chat(chat::Command::Regenerate {
            id: world.state().chat.messages[1].id.clone(),
        })
        .await;
    world.idle().await;
    let decided = approve(&agent.id, agent.gate_id());
    world
        .agents_as_the_chief(decided.clone())
        .await
        .unwrap_err();
    let text = "Aprueba las políticas".to_owned();
    world.chat(chat::Command::Edit { id, text }).await;
    world.idle().await;
    world.agents_as_the_chief(decided).await.unwrap();
}

#[tokio::test]
async fn changes_asked_by_voice_reach_the_agent_as_text() {
    let world = World::new("resume,audio").await;
    let agent = gated(&world).await;
    let stale = by_voice(&agent.id, None);
    assert!(world.agents(stale).await.is_err());
    assert_eq!(world.requests("rules").len(), 1);
    let command = by_voice(&agent.id, agent.gate_id());
    world.agents(command).await.unwrap();
    world.agent(&agent.id, Status::Done).await;
    assert_eq!(world.prompts().pop().unwrap(), "arregla el onboarding");
}

#[tokio::test]
async fn a_voice_note_nobody_understands_leaves_the_gate_open() {
    let world = World::new("resume").await;
    let agent = gated(&world).await;
    let refused = world.agents(by_voice(&agent.id, agent.gate_id())).await;
    let refused = refused.unwrap_err().to_string();
    assert!(refused.contains("can hear a voice note"), "{refused}");
    assert_eq!(world.state().agents.agents[0].gate_id(), agent.gate_id());
    let broken = Command::RequestChangesAudio {
        agent: agent.id.clone(),
        gate: agent.gate_id(),
        mime: "audio/wav".to_owned(),
        data_b64: "no es audio".to_owned(),
    };
    assert!(world.agents(broken).await.is_err());
}

#[tokio::test]
async fn a_newer_gate_or_a_stop_wins_over_a_voice_note_still_being_heard() {
    let world = World::new("resume,audio,hold").await;
    world.open_the_provider();
    let agent = gated(&world).await;
    world.hold_the_provider();
    let hears = |sessions: usize| {
        let world = &world;
        async move {
            let opening = |_: &_| (world.requests("rules").len() == sessions).then_some(());
            world.until("the voice note to be heard", opening).await;
        }
    };
    let late = async {
        hears(2).await;
        world
            .agents(open_gate(&agent.id, "Borrar tabla"))
            .await
            .unwrap();
        world.open_the_provider();
    };
    let note = world.agents(by_voice(&agent.id, agent.gate_id()));
    let (refused, ()) = tokio::join!(note, late);
    assert!(
        refused
            .unwrap_err()
            .to_string()
            .contains("not for the gate")
    );
    let now = world.state().agents.agents[0].clone();
    assert!(matches!(&now.inspector, Some(Inspector::Gate(gate)) if gate.title == "Borrar tabla"));

    world.hold_the_provider();
    let stop = async {
        hears(3).await;
        world.stop().await;
    };
    let note = tokio::time::timeout(LIMIT, world.agents(by_voice(&now.id, now.gate_id())));
    let (refused, ()) = tokio::join!(note, stop);
    refused.expect("a stop ends the note").unwrap_err();
    assert_eq!(world.state().agents.agents[0].gate_id(), now.gate_id());
    let listener = world.requests("rules")[2]["pid"].clone();
    world.gone(listener.as_str().unwrap()).await;
}

#[tokio::test]
async fn a_stopped_agent_stays_stopped_when_its_voice_note_is_understood() {
    let world = World::new("resume,audio,hold").await;
    world.open_the_provider();
    let (agent, _) = busy_with_evidence(&world).await;
    world.hold_the_provider();
    let stop = async {
        let opening = |_: &_| (world.requests("rules").len() == 2).then_some(());
        world.until("the voice note to be heard", opening).await;
        let stop = Command::Stop {
            agent: agent.clone(),
        };
        world.agents(stop).await.unwrap();
        world.open_the_provider();
    };
    let (refused, ()) = tokio::join!(world.agents(by_voice(&agent, None)), stop);
    assert_eq!(refused.unwrap_err().to_string(), "that agent is stopped");
    assert_eq!(world.state().agents.agents[0].status, Status::Failed);
}

#[tokio::test]
async fn a_voice_note_has_a_time_limit() {
    let quick = Options {
        voice_timeout: Duration::from_millis(300),
        ..options()
    };
    let world = World::with("resume,audio,mute", quick, |_| {}).await;
    let agent = gated(&world).await;
    let note = world.agents(by_voice(&agent.id, agent.gate_id()));
    let refused = tokio::time::timeout(LIMIT, note).await;
    let refused = refused.expect("the note has a limit").unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the voice note took too long to transcribe"
    );
    assert_eq!(world.state().agents.agents[0].gate_id(), agent.gate_id());
}
