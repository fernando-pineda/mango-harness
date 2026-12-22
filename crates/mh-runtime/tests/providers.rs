mod support;

use std::time::Duration;

use mh_core::{Domain, Hub};
use mh_protocol::Event;
use mh_protocol::chat::Event as ChatEvent;
use mh_protocol::providers::Command;
use mh_runtime::{Options, Providers};
use support::{World, options};

#[tokio::test]
async fn a_refresh_shows_real_models_and_usage_and_marks_what_is_not_installed() {
    let world = World::new("resume,quota").await;
    Providers(world.runtime.clone())
        .handle(Command::RefreshUsage)
        .await
        .unwrap();
    for id in ["anthropic", "google"] {
        let provider = world
            .until(&format!("the usage of {id}"), |state| {
                state
                    .providers
                    .providers
                    .iter()
                    .find(|p| p.id == id && p.usage.is_some())
                    .cloned()
            })
            .await;
        let usage = provider.usage.unwrap();
        assert_eq!((usage.used_pct, usage.window.as_str()), (42, "5 h"));
        assert_eq!(provider.models, ["fake-large", "fake-small"]);
        assert!(provider.available);
    }
    assert!(!world.requests("session/delete").is_empty());
}

#[tokio::test]
async fn a_provider_without_a_usage_source_shows_no_number() {
    let world = World::new("resume").await;
    Providers(world.runtime.clone())
        .handle(Command::RefreshUsage)
        .await
        .unwrap();
    let anthropic = world
        .until("the models of anthropic", |state| {
            state
                .providers
                .providers
                .iter()
                .find(|p| p.id == "anthropic" && !p.models.is_empty())
                .cloned()
        })
        .await;
    assert_eq!(anthropic.usage, None);
}

#[tokio::test]
async fn usage_is_read_only_while_the_owner_is_there_and_again_on_time() {
    let every = Options {
        usage_every: Some(Duration::from_millis(200)),
        presence_every: Duration::from_millis(10),
        ..options()
    };
    let world = World::with("resume,quota", every, |_| {}).await;
    world
        .until("some looks for the owner", |_| {
            (world.hub.looks() > 5).then_some(())
        })
        .await;
    assert!(world.requests("initialize").is_empty());
    assert!(!world.data().exists());
    world.hub.set_active();
    let busy = async {
        loop {
            world.hub.emit(Event::Chat(ChatEvent::ChiefBusy(false)));
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let read_again = world.until("a second reading of both providers", |_| {
        (world.requests("quota/status").len() >= 3).then_some(())
    });
    tokio::select! {
        () = busy => {}
        () = read_again => {}
    }
}
