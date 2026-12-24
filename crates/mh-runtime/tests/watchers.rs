mod support;

use std::sync::{Arc, Mutex};

use mh_core::{Ctx, Domain, Hub, Sender};
use mh_protocol::connectors::{
    Command, WatcherConfig, WatcherRouting, WatcherSource, WatcherStatus,
};
use mh_protocol::{Event, WorkspaceState};
use mh_runtime::{IngestOutcome, Options, Runtime, TriageDecision, Watchers};
use serde_json::json;
use support::{World, options};
use tokio::sync::broadcast;

struct MemoryHub {
    state: Mutex<WorkspaceState>,
    events: Mutex<Vec<Event>>,
    tx: broadcast::Sender<Arc<(u64, Event)>>,
    seq: Mutex<u64>,
}

impl MemoryHub {
    fn new() -> Arc<Self> {
        let (tx, _) = broadcast::channel(128);
        Arc::new(Self {
            state: Mutex::new(WorkspaceState::default()),
            events: Mutex::new(Vec::new()),
            tx,
            seq: Mutex::new(0),
        })
    }

    fn events(&self) -> Vec<Event> {
        self.events.lock().unwrap().clone()
    }
}

impl Hub for MemoryHub {
    fn emit(&self, event: Event) {
        let mut seq = self.seq.lock().unwrap();
        *seq += 1;
        let current = *seq;
        self.state.lock().unwrap().apply(&event);
        self.events.lock().unwrap().push(event.clone());
        let _ = self.tx.send(Arc::new((current, event)));
    }

    fn snapshot(&self) -> WorkspaceState {
        self.state.lock().unwrap().clone()
    }

    fn subscribe(&self) -> broadcast::Receiver<Arc<(u64, Event)>> {
        self.tx.subscribe()
    }
}

fn setup(dir: &std::path::Path) -> (Arc<MemoryHub>, Watchers) {
    let hub = MemoryHub::new();
    let ctx = Ctx {
        data_dir: dir.to_path_buf(),
        hub: hub.clone(),
    };
    let runtime = Arc::new(Runtime::with_options(
        ctx,
        Options {
            env: Some(Vec::new()),
            ..Options::default()
        },
    ));
    (hub, Watchers(runtime))
}

#[tokio::test]
async fn debounce_groups_events_and_dismissed_does_not_wake_chief() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, watchers) = setup(dir.path());
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "sentry".into(),
            name: "Sentry".into(),
            enabled: true,
            source: WatcherSource::Sentry,
            filter: "level:fatal".into(),
            debounce_secs: 60,
            provider: "anthropic".into(),
            model: "claude-haiku-4.5".into(),
            effort: "low".into(),
            routing: WatcherRouting::NotifyChiefIfActionable,
            secret: Some("whsec-abc".into()),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    // Non-matching event is ignored.
    assert_eq!(
        watchers.ingest("sentry", json!({ "level": "info" })),
        IngestOutcome::IgnoredFiltered
    );

    // Three matching events group into one debounced batch.
    assert_eq!(
        watchers.ingest("sentry", json!({ "level": "fatal", "n": 1 })),
        IngestOutcome::Queued { grouped_events: 1 }
    );
    assert_eq!(
        watchers.ingest("sentry", json!({ "level": "fatal", "n": 2 })),
        IngestOutcome::Queued { grouped_events: 2 }
    );
    assert_eq!(
        watchers.ingest("sentry", json!({ "level": "fatal", "n": 3 })),
        IngestOutcome::Queued { grouped_events: 3 }
    );

    let (updated, alert) = watchers
        .flush_with("sentry", |_w, batch| {
            assert_eq!(batch.len(), 3);
            Ok(TriageDecision {
                actionable: false,
                summary: "Known noisy bot error".into(),
                project: None,
            })
        })
        .await
        .unwrap();

    assert_eq!(updated.status, WatcherStatus::Dismissed);
    assert_eq!(updated.grouped_events, 3);
    assert_eq!(
        updated.last_summary.as_deref(),
        Some("Known noisy bot error")
    );
    assert_eq!(updated.escalated_to, None);
    assert!(updated.has_secret);
    assert!(alert.is_none());

    // Chief chat received zero messages when dismissed.
    assert!(hub.snapshot().chat.messages.is_empty());
    assert!(!hub.events().iter().any(|e| matches!(e, Event::Chat(_))));
    // Secret never leaked into WorkspaceState JSON.
    let json_state = serde_json::to_string(&hub.snapshot()).unwrap();
    assert!(!json_state.contains("whsec-abc"));
}

#[tokio::test]
async fn escalated_and_always_notify_wake_chief_and_persist_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, watchers) = setup(dir.path());
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "gh".into(),
            name: "GitHub".into(),
            enabled: true,
            source: WatcherSource::Github,
            filter: "label:bug OR check:failed".into(),
            debounce_secs: 60,
            routing: WatcherRouting::DispatchToProject,
            target_project: Some("#medstone-web".into()),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    assert_eq!(
        watchers.ingest("gh", json!({ "labels": ["bug"], "pr": 42 })),
        IngestOutcome::Queued { grouped_events: 1 }
    );
    let (updated, alert) = watchers
        .flush_with("gh", |_w, _batch| {
            Ok(TriageDecision {
                actionable: true,
                summary: "CI check failed on main".into(),
                project: None,
            })
        })
        .await
        .unwrap();

    assert_eq!(updated.status, WatcherStatus::Escalated);
    assert_eq!(updated.escalated_to.as_deref(), Some("medstone-web"));
    assert!(alert.is_some());

    let messages = hub.snapshot().chat.messages;
    assert_eq!(messages.len(), 1);
    assert!(messages[0].text.contains("CI check failed on main"));
    assert!(messages[0].text.contains("#medstone-web"));

    // AlwaysNotifyChief escalates even if triage says not actionable.
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "ops".into(),
            name: "Ops".into(),
            enabled: true,
            source: WatcherSource::Webhook,
            debounce_secs: 60,
            routing: WatcherRouting::AlwaysNotifyChief,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    watchers.ingest("ops", json!({ "status": 500 }));
    let (ops_updated, ops_alert) = watchers
        .flush_with("ops", |_w, _batch| {
            Ok(TriageDecision {
                actionable: false,
                summary: "Heartbeat warning".into(),
                project: None,
            })
        })
        .await
        .unwrap();
    assert_eq!(ops_updated.status, WatcherStatus::Escalated);
    assert!(ops_alert.is_some());

    // Reload on a fresh runtime preserves watchers from watchers.json.
    let (hub2, watchers2) = setup(dir.path());
    watchers2.load().unwrap();
    let loaded = hub2.snapshot().connectors.watchers;
    assert_eq!(loaded.len(), 2);
    assert!(
        loaded
            .iter()
            .any(|w| w.id == "gh" && w.status == WatcherStatus::Escalated)
    );
    assert!(loaded.iter().any(|w| w.id == "ops"));
}

#[tokio::test]
async fn chief_and_owner_can_manage_watchers_while_deployed_agents_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, watchers) = setup(dir.path());
    let upsert = || {
        Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "sentry".into(),
            name: "Sentry".into(),
            enabled: true,
            source: WatcherSource::Sentry,
            ..WatcherConfig::default()
        }))
    };

    let refused = watchers
        .handle_from(Sender::Agent("nori-1".into()), upsert())
        .await
        .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("agents cannot change watchers")
    );

    watchers
        .handle_from(Sender::Agent("chief".into()), upsert())
        .await
        .unwrap();
    assert_eq!(hub.snapshot().connectors.watchers.len(), 1);

    watchers
        .handle_from(
            Sender::Agent("chief".into()),
            Command::SetWatcherEnabled {
                id: "sentry".into(),
                enabled: false,
            },
        )
        .await
        .unwrap();
    assert!(!hub.snapshot().connectors.watchers[0].enabled);

    watchers
        .handle_from(
            Sender::Owner,
            Command::RemoveWatcher {
                id: "sentry".into(),
            },
        )
        .await
        .unwrap();
    assert!(hub.snapshot().connectors.watchers.is_empty());
}

#[tokio::test]
async fn watcher_instructions_persist_preserve_on_none_and_clear_on_empty() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, watchers) = setup(dir.path());
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "slack-ops".into(),
            name: "Slack Ops".into(),
            enabled: true,
            source: WatcherSource::Slack,
            instructions: Some(
                "Leave a Slack draft following owner rules if no task needs delegation.".into(),
            ),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert_eq!(
        hub.snapshot().connectors.watchers[0].instructions,
        "Leave a Slack draft following owner rules if no task needs delegation."
    );

    // Omitting instructions (None, e.g. from an older 0.0.6 client) preserves stored instructions.
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "slack-ops".into(),
            name: "Slack Ops Renamed".into(),
            enabled: true,
            source: WatcherSource::Slack,
            instructions: None,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert_eq!(
        hub.snapshot().connectors.watchers[0].instructions,
        "Leave a Slack draft following owner rules if no task needs delegation."
    );

    // Reloading from watchers.json keeps instructions intact.
    let (hub2, watchers2) = setup(dir.path());
    watchers2.load().unwrap();
    assert_eq!(
        hub2.snapshot().connectors.watchers[0].instructions,
        "Leave a Slack draft following owner rules if no task needs delegation."
    );

    // Passing Some("") clears instructions explicitly.
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "slack-ops".into(),
            name: "Slack Ops Renamed".into(),
            enabled: true,
            source: WatcherSource::Slack,
            instructions: Some(String::new()),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert!(
        hub.snapshot().connectors.watchers[0]
            .instructions
            .is_empty()
    );
}

#[tokio::test]
async fn watcher_triage_receives_global_mcp_owner_rules_instructions_and_blocks_slack_send() {
    let world = World::with("resume,system", options(), |state| {
        state.settings.rules.text = "Always write drafts in Spanish, lowercase.".to_owned();
        state.settings.projects[0].instructions = "Shield project conventions.".to_owned();
    })
    .await;
    let watchers = Watchers(world.runtime.clone());
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "slack-triage".into(),
            name: "Slack Triage".into(),
            enabled: true,
            source: WatcherSource::Slack,
            provider: "anthropic".into(),
            effort: "low".into(),
            routing: WatcherRouting::NotifyChiefIfActionable,
            target_project: Some("#shield".into()),
            instructions: Some("Leave a Slack draft using global MCP if no fix is needed.".into()),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    // Script the fake agent to return non-actionable JSON after drafting.
    std::fs::write(
        world.dir.path().join("fake").join("script"),
        "!say {\"actionable\": false, \"summary\": \"Saved Slack draft in #ops\", \"project\": null}\n",
    )
    .unwrap();
    watchers.ingest(
        "slack-triage",
        json!({ "channel": "#ops", "text": "status?" }),
    );
    let (updated, alert) = watchers.flush("slack-triage").await.unwrap();
    assert_eq!(updated.status, WatcherStatus::Dismissed);
    assert_eq!(
        updated.last_summary.as_deref(),
        Some("Saved Slack draft in #ops")
    );
    assert!(alert.is_none());
    assert!(world.state().chat.messages.is_empty());

    // Verify the provider session ran with Permissions::Allow ("work") and Mango's global MCP ("connectors").
    let rules = world.requests("rules");
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0]["for"], "work");
    let servers = rules[0]["servers"].as_array().unwrap();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0]["name"], "connectors");
    assert_eq!(servers[0]["url"], "http://127.0.0.1:8080/mcp");

    // Verify system prompt included owner rules, target project instructions, and watcher instructions.
    let opened = world.requests("session/new");
    let system = opened[0]["systemPrompt"]["content"][0]["text"]
        .as_str()
        .unwrap_or("");
    assert!(
        system.contains("Always write drafts in Spanish, lowercase."),
        "{system}"
    );
    assert!(system.contains("Shield project conventions."), "{system}");
    assert!(
        system.contains("Leave a Slack draft using global MCP if no fix is needed."),
        "{system}"
    );
    assert!(system.contains("slack_send_message_draft"), "{system}");

    // Verify Slack send & schedule are still strictly blocked inside watcher sessions.
    for blocked_tool in ["slack_send_message", "slack_schedule_message"] {
        std::fs::write(
            world.dir.path().join("fake").join("script"),
            format!("!ask {blocked_tool}\n"),
        )
        .unwrap();
        watchers.ingest(
            "slack-triage",
            json!({ "channel": "#ops", "text": "send now" }),
        );
        let (blocked, blocked_alert) = watchers.flush("slack-triage").await.unwrap();
        assert_eq!(blocked.status, WatcherStatus::Error, "{blocked_tool}");
        assert!(blocked_alert.is_none(), "{blocked_tool}");
    }
}

#[tokio::test]
async fn watcher_triage_delivers_instructions_for_first_prompt_providers() {
    let world = World::with("resume", options(), |state| {
        state.settings.rules.text = "Drafts only, Spanish.".to_owned();
    })
    .await;
    let watchers = Watchers(world.runtime.clone());
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "first-prompt".into(),
            name: "First Prompt".into(),
            enabled: true,
            source: WatcherSource::Webhook,
            provider: "anthropic".into(),
            instructions: Some("Create a draft if no fix is needed.".into()),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    std::fs::write(
        world.dir.path().join("fake").join("script"),
        "!say {\"actionable\": false, \"summary\": \"Handled\", \"project\": null}\n",
    )
    .unwrap();
    watchers.ingest("first-prompt", json!({ "event": "ping" }));
    let (updated, _) = watchers.flush("first-prompt").await.unwrap();
    assert_eq!(updated.status, WatcherStatus::Dismissed);

    let prompts = world.requests("session/prompt");
    let blocks = prompts[0]["prompt"].as_array().unwrap();
    let combined: String = blocks
        .iter()
        .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(combined.contains("Drafts only, Spanish."), "{combined}");
    assert!(
        combined.contains("Create a draft if no fix is needed."),
        "{combined}"
    );
    assert_eq!(
        combined
            .matches("Create a draft if no fix is needed.")
            .count(),
        1,
        "instructions should not be duplicated: {combined}"
    );
}
