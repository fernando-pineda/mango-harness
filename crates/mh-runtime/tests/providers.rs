mod support;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

use mh_core::{Domain, Hub};
use mh_protocol::agents::{self, BotInput};
use mh_protocol::chat::Event as ChatEvent;
use mh_protocol::providers::Command;
use mh_protocol::{Event, UnixMs};
use mh_runtime::{Options, Providers};
use serde_json::{Value, json};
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

fn write_catalog(world: &World, catalog: &Value) {
    std::fs::write(
        world.dir.path().join("fake/model-catalog.json"),
        serde_json::to_vec(catalog).unwrap(),
    )
    .unwrap();
}

fn opencode_270_catalog(initial_effort: &str) -> Value {
    json!({
        "defaultModel": "opencode/hy4-flash-free",
        "effortConfigId": "variant",
        "models": [
            {
                "id": "opencode/hy4-flash-free",
                "name": "HY4 Flash Free",
                "efforts": ["none", "high", "default"],
                "currentEffort": initial_effort,
            },
            {
                "id": "opencode/deepseek-v4.1-flash-free",
                "name": "DeepSeek v4.1 Flash Free",
                "efforts": ["low", "high", "max", "default"],
                "currentEffort": "default",
            },
            {
                "id": "opencode/crux-alpha-free",
                "name": "Crux Alpha Free",
                "efforts": ["none", "low", "medium", "high", "xhigh", "max", "default"],
                "currentEffort": "default",
            },
            {
                "id": "opencode/muse-ember-1.1-free",
                "name": "Muse Ember 1.1 Free",
                "efforts": ["minimal", "low", "medium", "high", "xhigh", "max", "default"],
                "currentEffort": "default",
            },
            {
                "id": "opencode/nemotron-3.5-super-vl-free",
                "name": "Nemotron 3.5 Super VL Free",
                "efforts": ["none", "minimal", "low", "medium", "high", "xhigh", "default"],
                "currentEffort": "default",
            },
            {
                "id": "opencode/big-pickle",
                "name": "Big Pickle",
            },
            {
                "id": "opencode/flint-v1.1-free",
                "name": "Flint v1.1 Free",
            },
        ],
    })
}

async fn refresh_opencode_world(catalog: &Value) -> (World, mh_protocol::providers::Provider) {
    let world = World::with("resume", options(), |state| {
        state.settings.chief.provider = "opencode".to_owned();
        for config in &mut state.settings.providers {
            config.enabled = config.id == "opencode";
        }
    })
    .await;
    write_catalog(&world, catalog);
    Providers(world.runtime.clone())
        .handle(Command::RefreshUsage)
        .await
        .unwrap();
    let provider = world
        .until("the opencode provider catalog", |state| {
            state
                .providers
                .providers
                .iter()
                .find(|p| p.id == "opencode" && !p.models.is_empty())
                .cloned()
        })
        .await;
    (world, provider)
}

#[tokio::test]
async fn opencode_refresh_probes_per_model_efforts_and_reconciles_bot_provider() {
    let (world, provider) = refresh_opencode_world(&opencode_270_catalog("default")).await;
    assert_eq!(provider.efforts, ["none", "high"]);
    let expected = BTreeMap::from([
        (
            "opencode/hy4-flash-free".to_owned(),
            vec!["none".to_owned(), "high".to_owned()],
        ),
        (
            "opencode/deepseek-v4.1-flash-free".to_owned(),
            vec!["low".to_owned(), "high".to_owned(), "max".to_owned()],
        ),
        (
            "opencode/crux-alpha-free".to_owned(),
            vec![
                "none".to_owned(),
                "low".to_owned(),
                "medium".to_owned(),
                "high".to_owned(),
                "xhigh".to_owned(),
                "max".to_owned(),
            ],
        ),
        (
            "opencode/muse-ember-1.1-free".to_owned(),
            vec![
                "minimal".to_owned(),
                "low".to_owned(),
                "medium".to_owned(),
                "high".to_owned(),
                "xhigh".to_owned(),
                "max".to_owned(),
            ],
        ),
        (
            "opencode/nemotron-3.5-super-vl-free".to_owned(),
            vec![
                "none".to_owned(),
                "minimal".to_owned(),
                "low".to_owned(),
                "medium".to_owned(),
                "high".to_owned(),
                "xhigh".to_owned(),
            ],
        ),
        ("opencode/big-pickle".to_owned(), Vec::new()),
        ("opencode/flint-v1.1-free".to_owned(), Vec::new()),
    ]);
    assert_eq!(provider.model_efforts, expected);

    // Initial current model (hy4-flash-free) must not be redundantly re-probed.
    let switched: Vec<String> = world
        .requests("session/set_config_option")
        .into_iter()
        .filter(|params| params["configId"] == "model")
        .filter_map(|params| params["value"].as_str().map(str::to_owned))
        .collect();
    assert!(
        !switched.iter().any(|m| m == "opencode/hy4-flash-free"),
        "initial model should not be re-probed: {switched:?}"
    );
    assert_eq!(switched.len(), 6);

    world
        .agents(agents::Command::UpsertBot(Box::new(BotInput {
            id: Some("bot-oc".into()),
            name: "OpenCode Bot".into(),
            role: "Tester".into(),
            folder: "shield".into(),
            provider: "opencode".into(),
            model: Some("opencode/hy4-flash-free".into()),
            effort: Some("none".into()),
            shape: "flower".into(),
            color: "#b494f0".into(),
            expression: "neutral".into(),
            ..Default::default()
        })))
        .await
        .unwrap();

    let bot_effort = || {
        world
            .state()
            .agents
            .agents
            .into_iter()
            .find(|a| a.id == "bot-oc")
            .and_then(|a| a.effort)
    };

    // Switching to deepseek with unsupported "none" clears effort.
    world
        .agents(agents::Command::SetBotProvider {
            id: "bot-oc".into(),
            provider: "opencode".into(),
            model: Some("opencode/deepseek-v4.1-flash-free".into()),
            effort: Some("none".into()),
        })
        .await
        .unwrap();
    assert_eq!(bot_effort(), None);

    // Switching to big-pickle (no effort option) with "high" clears effort.
    world
        .agents(agents::Command::SetBotProvider {
            id: "bot-oc".into(),
            provider: "opencode".into(),
            model: Some("opencode/big-pickle".into()),
            effort: Some("high".into()),
        })
        .await
        .unwrap();
    assert_eq!(bot_effort(), None);

    // Switching to deepseek with supported "high" keeps effort.
    world
        .agents(agents::Command::SetBotProvider {
            id: "bot-oc".into(),
            provider: "opencode".into(),
            model: Some("opencode/deepseek-v4.1-flash-free".into()),
            effort: Some("high".into()),
        })
        .await
        .unwrap();
    assert_eq!(bot_effort().as_deref(), Some("high"));

    // Switching to hy4 with "NONE" normalizes to "none".
    world
        .agents(agents::Command::SetBotProvider {
            id: "bot-oc".into(),
            provider: "opencode".into(),
            model: Some("opencode/hy4-flash-free".into()),
            effort: Some("NONE".into()),
        })
        .await
        .unwrap();
    assert_eq!(bot_effort().as_deref(), Some("none"));
}

#[tokio::test]
async fn negotiate_switch_clears_stale_effort_and_ignores_unsupported_effort() {
    let (world, _provider) = refresh_opencode_world(&opencode_270_catalog("high")).await;

    // 1. Switch from hy4-flash-free (high) to big-pickle (no effort option) with requested "high".
    world
        .agents(agents::Command::Dispatch {
            project: "#shield".into(),
            task: "!say big-pickle ok".into(),
            provider: Some("opencode".into()),
            model: Some("opencode/big-pickle".into()),
            effort: Some("high".into()),
            agent_profile: None,
            name: None,
            avatar: None,
            parent: None,
        })
        .await
        .unwrap();
    let pickle_id = world.state().agents.agents.last().unwrap().id.clone();
    let pickle = world.agent(&pickle_id, agents::Status::Done).await;
    assert_eq!(pickle.effort, None);

    // 2. Switch from hy4-flash-free (high) to deepseek-v4.1-flash-free with unsupported "none".
    world
        .agents(agents::Command::Dispatch {
            project: "#shield".into(),
            task: "!say deepseek ok".into(),
            provider: Some("opencode".into()),
            model: Some("opencode/deepseek-v4.1-flash-free".into()),
            effort: Some("none".into()),
            agent_profile: None,
            name: None,
            avatar: None,
            parent: None,
        })
        .await
        .unwrap();
    let deepseek_id = world.state().agents.agents.last().unwrap().id.clone();
    let deepseek = world.agent(&deepseek_id, agents::Status::Done).await;
    assert_eq!(deepseek.effort, None);

    // Fake agent rejects unsupported effort options with -32602; assert none were even sent.
    let effort_rpcs: Vec<Value> = world
        .requests("session/set_config_option")
        .into_iter()
        .filter(|params| params["configId"] == "variant")
        .collect();
    assert!(
        effort_rpcs.is_empty(),
        "stale/unsupported effort RPCs should not be sent: {effort_rpcs:?}"
    );

    // SetEffort reconciles against model_efforts.
    world
        .agents(agents::Command::SetEffort {
            agent: deepseek_id.clone(),
            effort: "high".into(),
        })
        .await
        .unwrap();
    assert_eq!(
        world
            .state()
            .agents
            .agents
            .iter()
            .find(|a| a.id == deepseek_id)
            .and_then(|a| a.effort.as_deref()),
        Some("high")
    );
    world
        .agents(agents::Command::SetEffort {
            agent: deepseek_id.clone(),
            effort: "none".into(),
        })
        .await
        .unwrap();
    assert_eq!(
        world
            .state()
            .agents
            .agents
            .iter()
            .find(|a| a.id == deepseek_id)
            .and_then(|a| a.effort.as_deref()),
        None
    );
}

#[tokio::test]
async fn probe_model_efforts_bails_out_when_config_omitted_or_method_unsupported() {
    let models: Vec<Value> = (0..6)
        .map(|i| {
            json!({
                "id": format!("opencode/m{i}"),
                "name": format!("Model {i}"),
                "efforts": ["none", "high", "default"],
                "currentEffort": "default",
            })
        })
        .collect();

    // Case A: provider omits configOptions on model switch -> stops after 2 RPCs.
    let (world_omitted, omitted) = refresh_opencode_world(&json!({
        "defaultModel": "opencode/m0",
        "effortConfigId": "variant",
        "omitConfigOnSwitch": true,
        "models": models,
    }))
    .await;
    assert_eq!(
        omitted.model_efforts,
        BTreeMap::from([(
            "opencode/m0".to_owned(),
            vec!["none".to_owned(), "high".to_owned()],
        )])
    );
    assert_eq!(
        world_omitted.requests("session/set_config_option").len(),
        2,
        "should bail out after two replies without configOptions"
    );

    // Case B: provider refuses switch with -32601 -> stops after 1 RPC.
    let (world_refused, refused) = refresh_opencode_world(&json!({
        "defaultModel": "opencode/m0",
        "effortConfigId": "variant",
        "refuseSwitchCode": -32601,
        "models": models,
    }))
    .await;
    assert_eq!(
        refused.model_efforts,
        BTreeMap::from([(
            "opencode/m0".to_owned(),
            vec!["none".to_owned(), "high".to_owned()],
        )])
    );
    assert_eq!(
        world_refused.requests("session/set_config_option").len(),
        1,
        "should bail out immediately on -32601"
    );
}

#[tokio::test]
async fn probe_model_efforts_respects_total_budget() {
    let models: Vec<Value> = (0..8)
        .map(|i| {
            json!({
                "id": format!("opencode/m{i}"),
                "name": format!("Model {i}"),
                "efforts": ["low", "high", "default"],
                "currentEffort": "default",
            })
        })
        .collect();
    let start = Instant::now();
    let (_world, provider) = refresh_opencode_world(&json!({
        "defaultModel": "opencode/m0",
        "effortConfigId": "variant",
        "switchDelayMs": 1800,
        "models": models,
    }))
    .await;
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_secs(12),
        "probe should stop at total budget instead of probing all 8 models: {elapsed:?}"
    );
    assert!(
        provider.model_efforts.len() >= 2 && provider.model_efforts.len() < 8,
        "expected partial catalog within budget, got {:?}",
        provider.model_efforts.keys().collect::<Vec<_>>()
    );
    assert_eq!(
        provider.model_efforts.get("opencode/m0"),
        Some(&vec!["low".to_owned(), "high".to_owned()])
    );
}
