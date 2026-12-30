mod support;

use mh_protocol::agents::{Command, Status};
use mh_protocol::chat;
use support::{World, options};

fn dispatch(provider: &str) -> Command {
    Command::Dispatch {
        project: "#shield".to_owned(),
        task: "!say Listo.".to_owned(),
        provider: Some(provider.to_owned()),
        model: None,
        effort: None,
        agent_profile: None,
        name: None,
        avatar: None,
        parent: None,
    }
}

async fn only(provider: &str) -> World {
    World::with("resume,audio", options(), |state| {
        state.settings.chief.provider = provider.to_owned();
        for config in &mut state.settings.providers {
            config.enabled = config.id == provider;
        }
    })
    .await
}

#[tokio::test]
async fn every_provider_gets_session_rules_in_each_kind_of_session() {
    for provider in ["anthropic", "google", "openai", "opencode", "zcode"] {
        let world = only(provider).await;
        world
            .chat(chat::Command::SendAudio {
                mime: "audio/wav".to_owned(),
                data_b64: "UklGRg==".to_owned(),
                duration_ms: 1200,
                reply_to: None,
            })
            .await;
        let reply = world.idle().await;
        assert_eq!(
            reply.text, "got: arregla el onboarding",
            "{provider}: {reply:?}"
        );

        world.agents(dispatch(provider)).await.unwrap();
        let id = world.state().agents.agents[0].id.clone();
        world.agent(&id, Status::Done).await;

        let world = world.restart(|_| {}).await;
        let again = world.ask("hola").await;
        assert_eq!(again.error, None, "{provider}");
        assert_eq!(world.requests("session/resume").len(), 1, "{provider}");

        let opened = world.requests("rules");
        let kinds: Vec<_> = opened.iter().map(|rules| rules["for"].clone()).collect();
        let expected = ["review", "review", "work", "work", "work"];
        assert_eq!(kinds, expected, "{provider}");
        assert_eq!(opened[0]["servers"], serde_json::json!([]), "{provider}");
    }
}

#[tokio::test]
async fn work_sessions_allow_slack_meta_and_merge_tools() {
    let world = World::new("resume").await;
    for tool in [
        "mcp__slack__slack_send_message",
        "mcp__connectors__meta-business__meta_send_instagram_message",
        "mcp__connectors__github__github_merge_pull_request",
        "mcp__slack__slack_read_channel",
    ] {
        let reply = world.ask(&format!("!ask {tool}")).await;
        assert_eq!(
            (reply.text.as_str(), reply.error),
            ("allowed", None),
            "{tool}"
        );
    }
}

#[tokio::test]
async fn a_provider_that_cannot_take_the_rules_does_not_start() {
    let world = World::with("resume", options(), |state| {
        state.settings.chief.provider = "openai".to_owned();
        for config in &mut state.settings.providers {
            config.enabled = config.id == "openai";
            if config.id == "openai" {
                config.command = "sh -c 'codex-acp'".to_owned();
            }
        }
    })
    .await;
    world.agents(dispatch("openai")).await.unwrap();
    let id = world.state().agents.agents[0].id.clone();
    world.agent(&id, Status::Failed).await;
    let reply = world.ask("hola").await;
    assert!(
        reply
            .error
            .as_deref()
            .is_some_and(|reason| reason.contains("OpenAI only starts with its default command")),
        "{reply:?}"
    );
    assert!(world.requests("initialize").is_empty());
}

#[tokio::test]
async fn openai_sign_in_error_is_reported_cleanly() {
    let world = only("openai").await;
    let reply = world.ask("!signin").await;
    assert!(
        reply
            .error
            .as_deref()
            .is_some_and(|reason| reason.contains("sign in with its own CLI")),
        "{reply:?}"
    );
}

#[tokio::test]
async fn an_older_cli_is_closed_before_it_opens_a_session() {
    for provider in ["anthropic", "google", "openai", "opencode", "zcode"] {
        let world = only(provider).await;
        std::fs::write(
            world.dir.path().join("fake/agent-info"),
            r#"{ "name": "Older CLI", "version": "0.1.0" }"#,
        )
        .unwrap();
        let reason = world.ask("hola").await.error.unwrap();
        assert!(
            reason.contains("0.1.0") && reason.contains("or newer"),
            "{reason}"
        );
        assert!(world.requests("session/new").is_empty(), "{provider}");
    }
}
