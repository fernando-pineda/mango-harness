mod support;

use std::time::Duration;

use mh_protocol::agents::Status;
use mh_protocol::chat::{Command, Role};
use mh_runtime::Options;
use support::{GATEWAY, World, options};

#[tokio::test]
async fn a_message_reaches_the_chief_and_its_reply_lands_in_the_chat() {
    let world = World::with("resume,system", options(), |state| {
        state.settings.chief.instructions = "Sé breve.".to_owned();
        state.settings.rules.text = "Slack: solo borradores.".to_owned();
        state.settings.providers[0].default_model = "fake-small".to_owned();
    })
    .await;
    let reply = world.ask("hola").await;
    assert_eq!(
        (reply.role, reply.text.as_str()),
        (Role::Chief, "got: hola")
    );
    assert_eq!(reply.error, None);

    let opened = &world.requests("session/new")[0];
    assert_eq!(opened["mcpServers"][0]["url"], GATEWAY);
    assert_eq!(
        opened["systemPrompt"]["content"][0]["text"],
        "Sé breve.\n\nSlack: solo borradores."
    );
    assert_eq!(
        world.requests("session/set_config_option")[0]["value"],
        "fake-small"
    );

    world.ask("otra").await;
    assert_eq!(world.requests("session/new").len(), 1);
    assert_eq!(world.prompts(), ["hola", "otra"]);
}

#[tokio::test]
async fn without_system_prompt_support_the_rules_open_the_first_prompt_only() {
    let world = World::with("resume", options(), |state| {
        state.settings.rules.text = "Regla uno.".to_owned();
    })
    .await;
    world.ask("hola").await;
    world.ask("otra").await;
    assert_eq!(world.prompts(), ["Regla uno.\n\nhola", "otra"]);
}

#[tokio::test]
async fn a_restart_resumes_the_same_session() {
    for (caps, method) in [("resume", "session/resume"), ("load", "session/load")] {
        let world = World::new(caps).await;
        world.ask("uno").await;
        let world = world.restart(|_| {}).await;
        let reply = world.ask("dos").await;
        assert_eq!(reply.text, "got: dos", "{method}");
        assert_eq!(world.requests(method).len(), 1);
        assert_eq!(world.requests("session/new").len(), 1);
    }
}

#[tokio::test]
async fn a_provider_that_cannot_resume_gets_the_conversation_again() {
    let world = World::new("").await;
    world.ask("uno").await;
    let world = world.restart(|_| {}).await;
    world.ask("dos").await;
    assert_eq!(
        world.prompts()[1],
        "<conversation>\nOwner: uno\nYou: got: uno\n</conversation>\n\ndos"
    );
}

#[tokio::test]
async fn a_turn_cut_by_a_restart_continues_on_its_own() {
    let world = World::new("resume").await;
    world.send("!wait").await;
    world
        .until("the first words", |state| {
            (state.chat.messages.last()?.text == "working").then_some(())
        })
        .await;
    let world = world.restart(|_| {}).await;
    let reply = world.idle().await;
    assert_eq!(world.prompts(), ["!wait", "Continúa."]);
    assert_eq!(world.state().chat.messages.len(), 2);
    assert_eq!(reply.text, "working\n\ngot: Continúa.");
}

#[tokio::test]
async fn a_message_queued_behind_a_turn_is_still_answered_after_a_restart() {
    let world = World::new("resume,hold").await;
    world.send("!wait").await;
    world.asked("session/new").await;
    world.send("segunda").await;
    world.open_the_provider();
    world
        .until("the first words", |state| {
            (state.chat.messages.last()?.text == "working").then_some(())
        })
        .await;
    let world = world.restart(|_| {}).await;
    let reply = world.idle().await;
    assert_eq!(reply.text, "got: segunda");
    assert_eq!(world.prompts(), ["!wait", "Continúa.", "segunda"]);
}

#[tokio::test]
async fn a_message_cut_before_it_was_sent_is_sent_after_the_restart() {
    let world = World::new("resume,hold").await;
    world.open_the_provider();
    world.ask("uno").await;
    let world = world.restart(|_| {}).await;
    world.hold_the_provider();
    world.send("dos").await;
    world.asked("session/resume").await;
    let world = world.restart(|_| {}).await;
    world.open_the_provider();
    assert_eq!(world.idle().await.text, "got: dos");
    assert_eq!(world.prompts(), ["uno", "dos"]);
}

#[tokio::test]
async fn stop_while_the_provider_opens_sends_nothing_to_it() {
    let world = World::new("resume,hold").await;
    world.send("borra todo").await;
    world.asked("session/new").await;
    world.chat(Command::Stop).await;
    world
        .until("the chat to be free", |state| {
            (!state.chat.chief_busy).then_some(())
        })
        .await;
    world.open_the_provider();
    world.ask("hola").await;
    let prompts = world.prompts();
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].ends_with("</conversation>\n\nhola"));
}

#[tokio::test]
async fn a_provider_that_never_opens_ends_the_turn_with_the_reason() {
    let quick = Options {
        open_timeout: Duration::from_millis(200),
        ..options()
    };
    let world = World::with("resume,hold", quick, |_| {}).await;
    let reason = world.ask("hola").await.error.unwrap();
    assert!(reason.contains("no abrió la sesión a tiempo"), "{reason}");
}

#[tokio::test]
async fn an_edit_of_a_skipped_message_still_drops_what_followed() {
    let world = World::new("resume").await;
    world.send("!wait").await;
    world.asked("session/prompt").await;
    world.send("saltado").await;
    world.chat(Command::Stop).await;
    world.ask("posterior").await;
    let chat = world.state().chat.messages;
    let skipped = chat.iter().find(|m| m.text == "saltado").unwrap();
    let opened = world.requests("session/new").len();
    world
        .chat(Command::Edit {
            id: skipped.id.clone(),
            text: "corregido".to_owned(),
        })
        .await;
    world.idle().await;
    assert_eq!(world.requests("session/new").len(), opened + 1);
    let prompt = world.prompts().pop().unwrap();
    assert!(prompt.contains("Owner: !wait") && !prompt.contains("posterior"));
    assert!(prompt.ends_with("\n\ncorregido"), "{prompt}");
}

#[tokio::test]
async fn a_message_the_provider_never_got_is_context_for_the_next_one() {
    let quick = Options {
        open_timeout: Duration::from_millis(400),
        ..options()
    };
    let world = World::with("resume,hold", quick, |_| {}).await;
    world.open_the_provider();
    world.ask("uno").await;
    let world = world.restart(|_| {}).await;
    world.hold_the_provider();
    assert!(world.ask("usa azul").await.error.is_some());
    world.open_the_provider();
    world.ask("reintenta").await;
    assert_eq!(world.requests("session/new").len(), 1);
    assert_eq!(
        world.prompts(),
        [
            "uno",
            "<conversation>\nOwner: usa azul\n</conversation>\n\nreintenta"
        ]
    );
}

#[tokio::test]
async fn stop_ends_the_providers_and_their_tools_and_leaves_the_turn_to_resume() {
    let world = World::new("resume").await;
    world.send("!wait").await;
    let agent = world
        .dispatch("!run bash -c 'set -m; sleep 300 & echo $! > tool.pid; wait'")
        .await;
    world.agent(&agent.id, Status::Running).await;
    let tool = world.data().join("worktrees/shield").join(&agent.id);
    let tool = world
        .until("the tool to run in its own group", |_| {
            let pid = std::fs::read_to_string(tool.join("tool.pid")).ok()?;
            pid.ends_with('\n').then(|| pid.trim().to_owned())
        })
        .await;
    world
        .until("the first words", |state| {
            (state.chat.messages.last()?.text == "working").then_some(())
        })
        .await;
    let provider = |key: &str| {
        let record = world.data().join("sessions").join(key).join("session.json");
        let record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(record).unwrap()).unwrap();
        let session = record["session"].as_str().unwrap();
        assert_eq!(record["in_flight"], true);
        session.split('-').next().unwrap().to_owned()
    };
    let alive = |pid: &str| {
        let listed = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", pid])
            .output()
            .unwrap();
        let state = String::from_utf8(listed.stdout).unwrap();
        !state.trim().is_empty() && !state.starts_with('Z')
    };
    let pids = [provider("chief"), provider(&agent.id), tool];
    assert!(pids.iter().all(|pid| alive(pid)));
    world.stop().await;
    for pid in &pids {
        world
            .until("the process to be gone", |_| (!alive(pid)).then_some(()))
            .await;
    }
    let state = world.state();
    assert!(state.chat.chief_busy);
    assert_eq!(state.agents.agents[0].status, Status::Running);
    assert_eq!(state.chat.messages.last().unwrap().error, None);
}

#[tokio::test]
async fn reaching_the_threshold_compacts_and_the_next_turn_starts_a_fresh_session() {
    let world = World::new("resume").await;
    world.ask("!usage 799 1000").await;
    world.ask("!usage 800 1000").await;
    world.ask("sigue").await;
    assert_eq!(world.requests("session/new").len(), 2);
    let woke = world.prompts().pop().unwrap();
    assert!(
        woke.starts_with(
            "<conversation>\nPrevious conversation summary: Conversation compacted: Owner: !usage 799 1000;"
        ),
        "{woke}"
    );
    assert!(woke.ends_with("</conversation>\n\nsigue"), "{woke}");
}

#[tokio::test]
async fn auto_compaction_off_keeps_the_session_over_the_threshold() {
    let world = World::with("resume", options(), |state| {
        state.settings.rules.auto_compact = false;
    })
    .await;
    world.ask("!usage 990 1000\n!compacted").await;
    world.ask("sigue").await;
    assert_eq!(world.requests("session/new").len(), 1);
}

#[tokio::test]
async fn a_compaction_made_by_the_provider_also_starts_a_fresh_session() {
    let world = World::new("resume").await;
    world.ask("!compacted").await;
    world.ask("sigue").await;
    assert_eq!(world.requests("session/new").len(), 2);
}

#[tokio::test]
async fn an_idle_conversation_is_compacted_and_survives_a_restart() {
    let quick = Options {
        compact_after: Duration::from_millis(300),
        ..options()
    };
    let world = World::with("resume", quick, |_| {}).await;
    world.ask("alpha-one").await;
    world.ask("beta-two").await;
    let record = world.data().join("sessions/chief/session.json");
    tokio::time::timeout(support::LIMIT, async {
        while !std::fs::read_to_string(&record)
            .unwrap()
            .contains("Compacted 4 messages after inactivity")
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the idle conversation is compacted");
    let world = world.restart(|_| {}).await;
    world.ask("raw").await;
    let woke = world.prompts().pop().unwrap();
    assert!(woke.contains("Previous conversation summary: Compacted 4 messages after inactivity:"));
    assert!(!woke.contains("\nOwner: alpha-one"), "{woke}");
}

#[tokio::test]
async fn stop_cancels_the_turn_and_keeps_what_was_said() {
    let world = World::new("resume").await;
    world.send("!wait").await;
    world
        .until("the first words", |state| {
            (state.chat.messages.last()?.text == "working").then_some(())
        })
        .await;
    world.chat(Command::Stop).await;
    let reply = world.idle().await;
    assert_eq!((reply.text.as_str(), reply.error), ("working", None));
    assert_eq!(world.requests("session/cancel").len(), 1);
    assert_eq!(world.ask("sigue").await.text, "got: sigue");
}

#[tokio::test]
async fn an_edit_drops_what_followed_and_asks_again_with_the_earlier_context() {
    let world = World::new("resume").await;
    world.ask("uno").await;
    world.ask("dos").await;
    let second = world.state().chat.messages[2].id.clone();
    world
        .chat(Command::Edit {
            id: second,
            text: "tres".to_owned(),
        })
        .await;
    world.idle().await;
    let texts: Vec<_> = world
        .state()
        .chat
        .messages
        .iter()
        .map(|m| m.text.clone())
        .collect();
    assert_eq!(texts[..3], ["uno", "got: uno", "tres"]);
    assert_eq!(texts.len(), 4);
    let prompt = world.prompts().pop().unwrap();
    assert!(prompt.contains("Owner: uno\nYou: got: uno\n") && !prompt.contains("dos"));
}

#[tokio::test]
async fn regenerate_replaces_only_that_reply() {
    let world = World::new("resume").await;
    world.ask("uno").await;
    let before = world.ask("dos").await;
    world
        .chat(Command::Regenerate {
            id: before.id.clone(),
        })
        .await;
    let after = world.idle().await;
    assert_ne!(after.id, before.id);
    assert_eq!(world.state().chat.messages.len(), 4);
    assert!(world.prompts().pop().unwrap().ends_with("\n\ndos"));
}

#[tokio::test]
async fn a_voice_note_is_transcribed_and_then_answered() {
    let world = World::new("resume,audio").await;
    world
        .chat(Command::SendAudio {
            mime: "audio/wav".to_owned(),
            data_b64: "UklGRg==".to_owned(),
            duration_ms: 1200,
            reply_to: None,
        })
        .await;
    let reply = world.idle().await;
    let note = world.state().chat.messages[0].clone();
    assert_eq!(note.text, "arregla el onboarding");
    assert_eq!(
        note.audio.unwrap().transcript.unwrap(),
        "arregla el onboarding"
    );
    assert_eq!(reply.text, "got: arregla el onboarding");
}

#[tokio::test]
async fn a_failed_turn_says_why_without_internal_words_and_the_next_one_works() {
    let world = World::new("resume").await;
    let refused = world.ask("!refuse ACP adapter overloaded").await;
    assert_eq!(
        refused.error.as_deref(),
        Some("el proveedor devolvió un error")
    );
    let crashed = world.ask("!crash").await;
    assert!(crashed.error.unwrap().contains("se detuvo"));
    assert_eq!(world.ask("hola").await.error, None);

    let missing = World::with("", options(), |state| {
        state.settings.providers[0].command = "/nonexistent/provider".to_owned();
    })
    .await;
    let reason = missing.ask("hola").await.error.unwrap();
    assert!(reason.contains("anthropic no está instalada"), "{reason}");
}
