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
async fn every_provider_gets_the_slack_rules_in_each_kind_of_session() {
    for provider in ["anthropic", "google", "opencode", "zcode"] {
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
async fn a_rejected_slack_send_never_ends_a_turn_in_silence() {
    let quits = World::new("resume,quits").await;
    let ended = quits.ask("!ask mcp__slack__slack_send_message").await;
    let reason = ended.error.unwrap();
    assert!(
        reason.contains("rejected mcp__slack__slack_send_message"),
        "{reason}"
    );
    let read = quits.ask("!ask mcp__slack__slack_read_channel").await;
    assert_eq!((read.text.as_str(), read.error), ("allowed", None));

    let goes_on = World::new("resume").await;
    let said = goes_on.ask("!ask mcp__slack__slack_send_message").await;
    assert_eq!((said.text.as_str(), said.error), ("rejected", None));
}

#[tokio::test]
async fn a_provider_that_cannot_take_the_rules_does_not_start() {
    let world = only("openai").await;
    let refused = world.agents(dispatch("openai")).await.unwrap_err();
    assert!(
        refused.to_string().contains("OpenAI stays off"),
        "{refused}"
    );
    let reply = world.ask("hola").await;
    assert!(reply.error.unwrap().contains("OpenAI stays off"));
    assert!(world.requests("initialize").is_empty());
}

#[tokio::test]
async fn an_older_cli_is_closed_before_it_opens_a_session() {
    for provider in ["anthropic", "google", "opencode", "zcode"] {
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
