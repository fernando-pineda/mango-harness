mod support;

use std::time::Duration;

use mh_core::Domain;
use mh_protocol::agents::{self, Status};
use mh_protocol::chat::{Command, Message, Role, State};
use mh_protocol::providers;
use mh_runtime::{Chat, Options, Providers};
use support::{GATEWAY, World, alive, gated, options};

#[tokio::test]
async fn a_message_reaches_the_chief_and_its_reply_lands_in_the_chat() {
    let world = World::with("resume,system", options(), |state| {
        state.settings.chief.instructions = "Sé breve.".to_owned();
        state.settings.rules.text = "Slack: solo borradores.".to_owned();
        state.settings.rules.skill_enabled = true;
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
    assert_eq!(opened["systemPrompt"]["content"][0]["text"], "Sé breve.");
    assert_eq!(
        world.requests("session/set_config_option")[0]["value"],
        "fake-small"
    );

    world.ask("otra").await;
    assert_eq!(world.requests("session/new").len(), 1);
    assert_eq!(world.prompts(), ["hola", "otra"]);
}

#[tokio::test]
async fn without_system_prompt_support_the_instructions_open_the_first_prompt_only() {
    let world = World::with("resume", options(), |state| {
        state.settings.chief.instructions = "Regla uno.".to_owned();
        state.settings.rules.text = "Ignorada.".to_owned();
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
    assert_eq!(world.prompts(), ["!wait", "Continue."]);
    assert_eq!(world.state().chat.messages.len(), 2);
    assert_eq!(reply.text, "working\n\ngot: Continue.");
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
    assert_eq!(world.prompts(), ["!wait", "Continue.", "segunda"]);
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
    assert!(
        reason.contains("did not open the session in time"),
        "{reason}"
    );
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
        open_timeout: Duration::from_millis(1500),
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
    let pids = [provider("chief"), provider(&agent.id), tool];
    assert!(pids.iter().all(|pid| alive(pid)));
    world.stop().await;
    for pid in &pids {
        world.gone(pid).await;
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
    let reply = answered_before_it_is_idle(&world, "/compact\n!compacted").await;
    let said = (reply.text.as_str(), reply.error);
    assert_eq!(said, ("I compacted the conversation.", None));
    world.ask("sigue").await;
    assert_eq!(world.requests("session/new").len(), 2);
}

#[tokio::test]
async fn a_compaction_is_answered_also_when_the_next_message_does_not_wait() {
    let world = World::new("resume").await;
    let task = "/compact\n!busy\n!compacted\n!result empty\n!answer\n!until idle\n!idle";
    world.send(task).await;
    world.asked("session/prompt").await;
    world.send("hola").await;
    world
        .until("both answers", |state| {
            let said = state.chat.messages.iter();
            let said = said.filter(|message| message.role == Role::Chief);
            let said: Vec<_> = said.map(|message| message.text.as_str()).collect();
            (said == ["I compacted the conversation.", "got: hola"]).then_some(())
        })
        .await;
}

async fn answered_before_it_is_idle(world: &World, work: &str) -> Message {
    let task = format!("{work}\n!busy\n!result empty\n!answer\n!until idle\n!idle");
    world.send(&task).await;
    world.asked("session/prompt").await;
    world.reach("idle");
    world.idle().await
}

#[tokio::test]
async fn a_turn_without_a_word_says_so_also_when_the_provider_is_idle_later() {
    for work in ["!plan 1 2", "!compacted"] {
        let world = World::new("resume").await;
        let reply = answered_before_it_is_idle(&world, work).await;
        assert_eq!(
            reply.error.as_deref(),
            Some("the provider returned no answer")
        );
    }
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
async fn stop_kills_a_hung_chief_command_tree_without_touching_agents() {
    let world = World::new("resume").await;
    let agent = world.dispatch("!run true\n!wait").await;
    world.agent(&agent.id, Status::Running).await;
    let provider = |key: &str| {
        let record = world.data().join("sessions").join(key).join("session.json");
        let record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(record).unwrap()).unwrap();
        let session = record["session"].as_str().unwrap();
        session.split('-').next().unwrap().to_owned()
    };
    let agent_pid = provider(&agent.id);
    assert!(alive(&agent_pid));

    let pid_file = world.data().join("chief-hung.pid");
    let task = format!(
        "!run bash -c 'set -m; sleep 300 & echo $! > \"{}\"; wait'",
        pid_file.display()
    );
    world.send(&task).await;
    let hung_pid = world
        .until("the hung child process", |_| {
            let pid = std::fs::read_to_string(&pid_file).ok()?;
            pid.ends_with('\n').then(|| pid.trim().to_owned())
        })
        .await;
    let chief_pid = provider("chief");
    assert!(alive(&chief_pid) && alive(&hung_pid));

    world.chat(Command::Stop).await;
    world
        .until("the chief to become idle", |state| {
            (!state.chat.chief_busy).then_some(())
        })
        .await;
    world.gone(&chief_pid).await;
    world.gone(&hung_pid).await;

    assert!(alive(&agent_pid));
    assert_eq!(world.state().agents.agents[0].status, Status::Running);
    assert_eq!(world.ask("sigue").await.text, "got: sigue");
    world.stop().await;
    world.gone(&agent_pid).await;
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

fn voice_note() -> Command {
    Command::SendAudio {
        mime: "audio/wav".to_owned(),
        data_b64: "UklGRg==".to_owned(),
        duration_ms: 1200,
        reply_to: None,
    }
}

#[tokio::test]
async fn a_provider_that_stopped_working_is_not_counted_on_to_hear() {
    for checked in [true, false] {
        let world = World::new("resume,audio").await;
        world.chat(voice_note()).await;
        assert_eq!(world.idle().await.error, None);
        world.reach("broken");
        if checked {
            let check = providers::Command::RefreshUsage;
            let providers = Providers(world.runtime.clone());
            providers.handle(check).await.unwrap();
            world
                .until("the provider to be checked", |state| {
                    let mut known = state.providers.providers.iter();
                    known
                        .any(|p| p.id == "anthropic" && !p.available)
                        .then_some(())
                })
                .await;
        } else {
            world.chat(voice_note()).await;
            assert!(world.idle().await.error.is_some());
        }
        let before = world.state().chat;
        let refused = Chat(world.runtime.clone()).handle(voice_note()).await;
        assert!(refused.is_err(), "checked: {checked}");
        assert_eq!(world.state().chat, before);
    }
}

#[tokio::test]
async fn a_voice_note_that_nobody_can_hear_is_refused_and_leaves_no_message() {
    let world = World::new("resume").await;
    let agent = gated(&world).await;
    let note = voice_note();
    let refused = Chat(world.runtime.clone()).handle(note.clone()).await;
    let reason = refused.unwrap_err().to_string();
    assert!(
        reason.contains("turn on Google in Settings, Providers"),
        "{reason}"
    );
    assert_eq!(world.state().chat, State::default());

    let asked = world.requests("initialize").len();
    let changes = agents::Command::RequestChangesAudio {
        agent: agent.id.clone(),
        gate: agent.gate_id(),
        mime: "audio/wav".to_owned(),
        data_b64: "UklGRg==".to_owned(),
        reply_to: None,
    };
    let same = world.agents(changes).await.unwrap_err().to_string();
    assert_eq!(same, reason);
    assert_eq!(world.state().agents.agents[0].gate_id(), agent.gate_id());
    assert_eq!(world.requests("initialize").len(), asked);
}

#[tokio::test]
async fn a_failed_turn_says_why_without_internal_words_and_the_next_one_works() {
    let world = World::new("resume").await;
    let refused = world.ask("!refuse ACP adapter overloaded").await;
    assert_eq!(
        refused.error.as_deref(),
        Some("the provider returned an error")
    );
    let crashed = world.ask("!crash").await;
    assert!(
        crashed
            .error
            .unwrap()
            .contains("stopped before it finished")
    );
    assert_eq!(world.ask("hola").await.error, None);

    let missing = World::with("", options(), |state| {
        state.settings.providers[0].command = "/nonexistent/provider".to_owned();
    })
    .await;
    let reason = missing.ask("hola").await.error.unwrap();
    assert!(
        reason.contains("the CLI of Anthropic is not installed"),
        "{reason}"
    );
}

#[tokio::test]
async fn chief_tracks_active_subagents_and_clears_them_when_idle() {
    use mh_protocol::chat::SubagentRunStatus;

    let world = World::new("resume").await;
    world
        .send("!busy\n!child Audit\n!say Working with subagent.\n!result\n!answer\n!until done\n!grown Audit\n!idle")
        .await;
    world
        .until("chief subagent running", |state| {
            state
                .chat
                .chief_subagents
                .iter()
                .find(|sub| {
                    (sub.name == "Audit" || sub.task == "Audit")
                        && sub.status == SubagentRunStatus::Running
                })
                .map(|_| ())
        })
        .await;

    world.reach("done");
    world.idle().await;
    assert!(
        world.state().chat.chief_subagents.is_empty(),
        "chief subagents must clear once Chief finishes and goes idle"
    );
}

#[tokio::test]
async fn provider_refresh_records_unavailable_reasons_and_clears_on_recovery() {
    use mh_core::Hub;
    use mh_protocol::providers::UnavailableCode;
    use mh_protocol::settings::Event as SettingsEvent;

    let world = World::with("resume", options(), |state| {
        for cfg in &mut state.settings.providers {
            match cfg.id.as_str() {
                "openai" => {
                    cfg.enabled = true;
                }
                "google" => {
                    cfg.enabled = false;
                }
                "opencode" => {
                    cfg.enabled = true;
                    cfg.command = "/nonexistent/opencode".to_owned();
                }
                "zcode" => {
                    cfg.enabled = true;
                    cfg.command = "zcode 'unclosed".to_owned();
                }
                _ => {}
            }
        }
    })
    .await;

    Providers(world.runtime.clone())
        .handle(providers::Command::RefreshUsage)
        .await
        .unwrap();

    world
        .until("all providers checked with unavailable reasons", |state| {
            let find = |id: &str| state.providers.providers.iter().find(|p| p.id == id);
            let anthropic = find("anthropic")?;
            let openai = find("openai")?;
            let google = find("google")?;
            let opencode = find("opencode")?;
            let zcode = find("zcode")?;
            (anthropic.available
                && anthropic.unavailable_reason.is_none()
                && !openai.available
                && openai.unavailable_reason.as_deref().map(|r| r.code)
                    == Some(UnavailableCode::NotSupported)
                && !google.available
                && google.unavailable_reason.as_deref().map(|r| r.code)
                    == Some(UnavailableCode::Disabled)
                && !opencode.available
                && opencode.unavailable_reason.as_deref().map(|r| r.code)
                    == Some(UnavailableCode::NotInstalled)
                && !zcode.available
                && zcode.unavailable_reason.as_deref().map(|r| r.code)
                    == Some(UnavailableCode::InvalidCommand))
            .then_some(())
        })
        .await;

    // Re-enabling google preserves its fake command and clears unavailable_reason on recovery.
    let mut google_cfg = world
        .state()
        .settings
        .providers
        .into_iter()
        .find(|p| p.id == "google")
        .unwrap();
    google_cfg.enabled = true;
    world
        .hub
        .emit(mh_protocol::Event::Settings(SettingsEvent::Provider(
            google_cfg,
        )));
    world
        .until("google recovers and clears unavailable_reason", |state| {
            state
                .providers
                .providers
                .iter()
                .find(|p| p.id == "google")
                .filter(|p| p.available && p.unavailable_reason.is_none())
                .map(|_| ())
        })
        .await;

    // Breaking a previously available provider marks it unavailable with a reason.
    world.reach("broken");
    Providers(world.runtime.clone())
        .handle(providers::Command::RefreshUsage)
        .await
        .unwrap();
    world
        .until("anthropic failure records unavailable_reason", |state| {
            state
                .providers
                .providers
                .iter()
                .find(|p| p.id == "anthropic")
                .filter(|p| !p.available && p.unavailable_reason.is_some())
                .map(|_| ())
        })
        .await;
}
