use std::sync::{Arc, Mutex};

use mh_core::{Ctx, Domain, Hub, Sender};
use mh_protocol::connectors::{
    Command, WatcherConfig, WatcherRouting, WatcherSource, WatcherStatus,
};
use mh_protocol::{Event, WorkspaceState};
use mh_runtime::{IngestOutcome, Options, Runtime, TriageDecision, Watchers};
use serde_json::json;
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
