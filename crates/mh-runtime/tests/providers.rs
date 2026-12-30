mod support;

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use mh_core::{Domain, Hub};
use mh_protocol::chat::Event as ChatEvent;
use mh_protocol::providers::Command;
use mh_protocol::{Event, UnixMs};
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
async fn zcode_refresh_reads_models_and_account_usage_stats() {
    let world = World::with("resume", options(), |state| {
        for config in &mut state.settings.providers {
            config.enabled = config.id == "zcode";
        }
    })
    .await;
    Providers(world.runtime.clone())
        .handle(Command::RefreshUsage)
        .await
        .unwrap();
    let provider = world
        .until("the usage of zcode", |state| {
            state
                .providers
                .providers
                .iter()
                .find(|p| p.id == "zcode" && p.usage.is_some())
                .cloned()
        })
        .await;
    assert!(provider.available);
    assert_eq!(
        provider.models,
        [
            "builtin:zai-coding-plan\\fake-large",
            "builtin:zai-coding-plan\\fake-small",
        ]
    );
    let usage = provider.usage.unwrap();
    assert_eq!((usage.used_pct, usage.window.as_str()), (35, "5 h"));
    assert_eq!(usage.windows.len(), 2);
}

#[tokio::test]
async fn openai_refresh_reads_models_quota_and_cleans_up_probe_session() {
    let world = World::with("resume,quota", options(), |state| {
        for config in &mut state.settings.providers {
            config.enabled = config.id == "openai";
        }
    })
    .await;
    Providers(world.runtime.clone())
        .handle(Command::RefreshUsage)
        .await
        .unwrap();
    let provider = world
        .until("the usage of openai", |state| {
            state
                .providers
                .providers
                .iter()
                .find(|p| p.id == "openai" && p.usage.is_some())
                .cloned()
        })
        .await;
    assert!(provider.available);
    assert_eq!(provider.models, ["fake-large", "fake-small"]);
    let usage = provider.usage.unwrap();
    assert_eq!((usage.used_pct, usage.window.as_str()), (42, "5 h"));
    assert!(!world.requests("session/delete").is_empty());
}

async fn a_few_looks(world: &World) {
    let seen = world.hub.looks();
    world
        .until("some looks for the owner", |_| {
            (world.hub.looks() > seen + 5).then_some(())
        })
        .await;
}

const REPORTED_RESET: UnixMs = 1_797_897_600_000;

async fn at(clock: fn() -> UnixMs, caps: &str) -> World {
    let controlled = Options {
        usage_every: Some(Duration::from_secs(600)),
        presence_every: Duration::from_millis(5),
        clock,
        ..options()
    };
    World::with(caps, controlled, |_| {}).await
}

#[tokio::test]
async fn a_reset_that_passes_during_a_read_is_read_after_it() {
    static NOW: AtomicI64 = AtomicI64::new(REPORTED_RESET - 1);
    let world = at(|| NOW.load(Ordering::SeqCst), "resume,quota,hold").await;
    let reads = || world.requests("quota/status").len();
    world.hub.set_active(true);
    world.asked("session/new").await;
    NOW.store(REPORTED_RESET, Ordering::SeqCst);
    world.open_the_provider();
    world
        .until("the read after the reset", |_| (reads() == 2).then_some(()))
        .await;
    a_few_looks(&world).await;
    assert_eq!(reads(), 2);
}

#[tokio::test]
async fn a_reset_that_has_passed_is_read_once_and_only_while_the_owner_is_there() {
    static NOW: AtomicI64 = AtomicI64::new(REPORTED_RESET - 1);
    let world = at(|| NOW.load(Ordering::SeqCst), "resume,quota").await;
    let reads = || world.requests("quota/status").len();
    let reach = |times| (reads() == times).then_some(());

    world.hub.set_active(true);
    world.until("the first read", |_| reach(1)).await;
    a_few_looks(&world).await;
    assert_eq!(reads(), 1);

    world.hub.set_active(false);
    NOW.store(REPORTED_RESET, Ordering::SeqCst);
    a_few_looks(&world).await;
    assert_eq!(reads(), 1);

    world.hub.set_active(true);
    world.until("the read of the reset", |_| reach(2)).await;
    for later in [0, 60_000] {
        NOW.store(REPORTED_RESET + later, Ordering::SeqCst);
        a_few_looks(&world).await;
        assert_eq!(reads(), 2);
    }
}

#[tokio::test]
async fn usage_is_read_only_while_the_owner_is_there_and_again_on_time() {
    let every = Options {
        usage_every: Some(Duration::from_millis(200)),
        presence_every: Duration::from_millis(10),
        ..options()
    };
    let world = World::with("resume,quota", every, |_| {}).await;
    a_few_looks(&world).await;
    assert!(world.requests("initialize").is_empty());
    assert!(!world.data().exists());
    world.hub.set_active(true);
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
