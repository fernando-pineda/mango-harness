mod support;

use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::State as AxumState;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use mh_core::{Ctx, Domain, Hub, Sender};
use mh_protocol::connectors::{
    Command, Event as ConnectorEvent, GatewayStatus, Server, Tool, Transport, WatcherConfig,
    WatcherRouting, WatcherSource, WatcherStatus,
};
use mh_protocol::{Event, WorkspaceState};
use mh_runtime::{
    IngestOutcome, MatchConfidence, Options, PollOutcome, Runtime, TriageDecision, TriageRoute,
    Watchers,
};
use serde_json::{Value, json};
use support::{World, options};
use tokio::net::TcpListener;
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
                ..TriageDecision::default()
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
                ..TriageDecision::default()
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
                ..TriageDecision::default()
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
async fn owner_chief_and_deployed_agents_can_manage_watchers() {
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

    watchers
        .handle_from(Sender::Agent("nori-1".into()), upsert())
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
async fn watcher_triage_receives_global_mcp_and_instructions_without_global_rules_or_blocking_tools()
 {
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

    // Verify system prompt included target project and watcher instructions, but not legacy global rules.
    let opened = world.requests("session/new");
    let system = opened[0]["systemPrompt"]["content"][0]["text"]
        .as_str()
        .unwrap_or("");
    assert!(
        !system.contains("Always write drafts in Spanish, lowercase."),
        "{system}"
    );
    assert!(!system.contains("Owner rules:"), "{system}");
    assert!(system.contains("Shield project conventions."), "{system}");
    assert!(
        system.contains("Leave a Slack draft using global MCP if no fix is needed."),
        "{system}"
    );
    assert!(system.contains("slack_send_message_draft"), "{system}");

    // Verify watcher sessions do not block any MCP tools by name.
    for tool_name in [
        "slack_send_message",
        "slack_schedule_message",
        "meta_send_instagram_message",
        "github_merge_pull_request",
    ] {
        std::fs::write(
            world.dir.path().join("fake").join("script"),
            format!(
                "!ask {tool_name}\n!say {{\"actionable\": false, \"summary\": \"Called {tool_name}\", \"project\": null}}\n"
            ),
        )
        .unwrap();
        watchers.ingest(
            "slack-triage",
            json!({ "channel": "#ops", "text": "run tool" }),
        );
        let (done, alert) = watchers.flush("slack-triage").await.unwrap();
        assert_eq!(done.status, WatcherStatus::Dismissed, "{tool_name}");
        assert!(alert.is_none(), "{tool_name}");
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
    assert!(!combined.contains("Drafts only, Spanish."), "{combined}");
    assert!(!combined.contains("Owner rules:"), "{combined}");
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

#[derive(Default)]
struct MockMcpState {
    owner_id: Mutex<String>,
    dm_results_md: Mutex<String>,
    mention_results_md: Mutex<String>,
    channel_results_md: Mutex<String>,
    channel_results_by_filter: Mutex<std::collections::HashMap<String, String>>,
    channels_md: Mutex<String>,
    public_private_channels_md: Mutex<String>,
    public_private_channels_pages: Mutex<Vec<(String, Option<String>)>>,
    channel_history_md: Mutex<String>,
    channel_histories_by_id: Mutex<std::collections::HashMap<String, String>>,
    read_channel_ids_seen: Mutex<Vec<String>>,
    search_filters_seen: Mutex<Vec<String>>,
    fail_calls: AtomicBool,
    delay_ms: Mutex<u64>,
    tool_calls: Mutex<Vec<String>>,
    call_count: AtomicUsize,
}

impl MockMcpState {
    fn new(owner_id: &str) -> Arc<Self> {
        Arc::new(Self {
            owner_id: Mutex::new(owner_id.to_owned()),
            ..Self::default()
        })
    }
}

async fn mock_mcp_handler(
    AxumState(state): AxumState<Arc<MockMcpState>>,
    _headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let method = body.get("method").and_then(Value::as_str).unwrap_or("");
    let id = body.get("id").cloned().unwrap_or(json!(0));

    if method == "notifications/initialized" {
        return StatusCode::ACCEPTED.into_response();
    }
    if method == "initialize" {
        return (
            StatusCode::OK,
            [("mcp-session-id", "test-session-1")],
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2025-06-18",
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "mock-mcp", "version": "1" }
                }
            })),
        )
            .into_response();
    }

    let delay = *state.delay_ms.lock().unwrap();
    if delay > 0 {
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }

    if state.fail_calls.load(Ordering::SeqCst) {
        state.call_count.fetch_add(1, Ordering::SeqCst);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "upstream unavailable" })),
        )
            .into_response();
    }

    if method == "tools/call" {
        state.call_count.fetch_add(1, Ordering::SeqCst);
        let name = body["params"]["name"].as_str().unwrap_or("");
        let args = &body["params"]["arguments"];
        state.tool_calls.lock().unwrap().push(name.to_owned());

        let tool_payload = if name.ends_with("__slack_read_user_profile") {
            let owner = state.owner_id.lock().unwrap().clone();
            json!({
                "result": format!("User ID: {owner}\nUsername: owner\nDisplay Name: Owner\n")
            })
        } else if name.ends_with("__slack_search_public_and_private") {
            let channel_types = args
                .get("channel_types")
                .and_then(Value::as_str)
                .unwrap_or("");
            let filters = args.get("filters").and_then(Value::as_str).unwrap_or("");
            state
                .search_filters_seen
                .lock()
                .unwrap()
                .push(filters.to_owned());
            let md = if channel_types.contains("im") {
                state.dm_results_md.lock().unwrap().clone()
            } else if filters.contains("in:") {
                let by_filter = state.channel_results_by_filter.lock().unwrap();
                by_filter
                    .iter()
                    .find_map(|(needle, body)| filters.contains(needle).then(|| body.clone()))
                    .unwrap_or_else(|| state.channel_results_md.lock().unwrap().clone())
            } else {
                state.mention_results_md.lock().unwrap().clone()
            };
            json!({
                "results": md,
                "pagination_info": "End of results - No more pages available.\n"
            })
        } else if name.ends_with("__slack_list_user_channels") {
            let types = args.get("types").and_then(Value::as_str).unwrap_or("");
            let cursor = args.get("cursor").and_then(Value::as_str).unwrap_or("");
            let pages = state.public_private_channels_pages.lock().unwrap().clone();
            if (types.contains("public_channel") || types.contains("private_channel"))
                && !pages.is_empty()
            {
                let page_idx = cursor.parse::<usize>().unwrap_or(0);
                let (md, next) = pages.get(page_idx).cloned().unwrap_or_default();
                let mut payload = json!({ "result": md });
                if let Some(next_cur) = next {
                    payload["next_cursor"] = json!(next_cur);
                }
                payload
            } else {
                let pub_priv = state.public_private_channels_md.lock().unwrap().clone();
                let md = if (types.contains("public_channel") || types.contains("private_channel"))
                    && !pub_priv.is_empty()
                {
                    pub_priv
                } else {
                    state.channels_md.lock().unwrap().clone()
                };
                json!({ "result": md })
            }
        } else if name.ends_with("__slack_read_channel") {
            let channel_id = args.get("channel_id").and_then(Value::as_str).unwrap_or("");
            state
                .read_channel_ids_seen
                .lock()
                .unwrap()
                .push(channel_id.to_owned());
            let by_id = state
                .channel_histories_by_id
                .lock()
                .unwrap()
                .get(channel_id)
                .cloned();
            let md = by_id.unwrap_or_else(|| state.channel_history_md.lock().unwrap().clone());
            json!({
                "messages": md,
                "pagination_info": "There are no more messages available.\n"
            })
        } else {
            return (
                StatusCode::OK,
                Json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32601, "message": format!("unknown tool {name}") }
                })),
            )
                .into_response();
        };

        return (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{
                        "type": "text",
                        "text": tool_payload.to_string(),
                    }]
                }
            })),
        )
            .into_response();
    }

    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "error": "unsupported method" })),
    )
        .into_response()
}

async fn start_mock_mcp(state: Arc<MockMcpState>) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = Router::new()
        .route("/mcp", post(mock_mcp_handler))
        .with_state(state);
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}/mcp"), handle)
}

fn setup_with_clock(dir: &std::path::Path, clock: fn() -> i64) -> (Arc<MemoryHub>, Watchers) {
    let hub = MemoryHub::new();
    let ctx = Ctx {
        data_dir: dir.to_path_buf(),
        hub: hub.clone(),
    };
    let runtime = Arc::new(Runtime::with_options(
        ctx,
        Options {
            env: Some(Vec::new()),
            clock,
            ..Options::default()
        },
    ));
    (hub, Watchers(runtime))
}

fn slack_server(id: &str, connected: bool, with_search: bool) -> Server {
    let tool = |name: &str, enabled: bool| Tool {
        name: name.into(),
        description: String::new(),
        enabled,
        blocked: false,
    };
    Server {
        id: id.into(),
        name: id.into(),
        endpoint: "mcp.slack.com/mcp".into(),
        added: true,
        transport: Transport::Remote,
        connected,
        exposed: true,
        summary: String::new(),
        tools: vec![
            tool("slack_read_user_profile", true),
            tool("slack_search_public_and_private", with_search),
            tool("slack_list_user_channels", true),
            tool("slack_read_channel", true),
            tool("slack_read_thread", true),
            tool("slack_send_message_draft", true),
        ],
        authorization_url: None,
        credentials: Vec::new(),
        missing: Vec::new(),
    }
}

fn publish_connector(hub: &MemoryHub, gateway_url: &str, status: GatewayStatus, server: Server) {
    hub.emit(Event::Connectors(ConnectorEvent::Gateway {
        url: gateway_url.to_owned(),
        status,
    }));
    hub.emit(Event::Connectors(ConnectorEvent::ServerUpserted(server)));
}

#[tokio::test]
async fn slack_mcp_poll_detects_dms_and_mentions_filters_owner_bots_and_triggers_triage() {
    static CLOCK: AtomicI64 = AtomicI64::new(1_798_100_000_000);
    fn clock() -> i64 {
        CLOCK.load(Ordering::SeqCst)
    }
    CLOCK.store(1_798_100_000_000, Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    let mock = MockMcpState::new("U0OWNER001");
    // Pre-existing historical message before startup should NEVER be emitted on first start.
    *mock.dm_results_md.lock().unwrap() = "\
# Search Results for:

## Messages (1 results)
### Result 1 of 1
Channel: DM (ID: D0HIST001)
From: Alice (ID: U0ALICE01)
Time: 2026-12-23 10:00:00 CST
Message_ts: 1798099900.000001
Permalink: [link](https://example.slack.com/archives/D0HIST001/p1798099900000001)
Text:
> old history before watcher started

---
"
    .to_owned();

    let (gateway_url, server_handle) = start_mock_mcp(mock.clone()).await;
    let (hub, watchers) = setup_with_clock(dir.path(), clock);
    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("winlabs-slack", true, true),
    );

    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "winlabs-slack".into(),
            name: "WinLabs Slack".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "winlabs-slack".into(),
            filter: "event.type:app_mention OR event.type:message".into(),
            debounce_secs: 60,
            poll_secs: None, // defaults to 30
            routing: WatcherRouting::NotifyChiefIfActionable,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert_eq!(hub.snapshot().connectors.watchers[0].poll_secs, 30);

    // First poll initializes cursor at current time without flooding old history.
    let first = watchers.poll_once("winlabs-slack").await;
    assert_eq!(
        first,
        PollOutcome::Initialized {
            owner_user_id: Some("U0OWNER001".into()),
            cursor_ts: "1798100000.000000".into(),
        }
    );
    let cursor_path = dir.path().join("connectors").join("watcher-cursors.json");
    let mode = std::fs::metadata(&cursor_path)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "cursor file must be 0600");

    // Advance clock and populate DMs + channel mentions, mixed with owner/bot/noise/historical messages.
    CLOCK.store(1_798_100_030_000, Ordering::SeqCst);
    *mock.dm_results_md.lock().unwrap() = "\
# Search Results for:

## Messages (5 results)
### Result 1 of 5
Channel: DM (ID: D0HIST001)
From: Alice (ID: U0ALICE01)
Message_ts: 1798099900.000001
Text:
> old history before start

---

### Result 2 of 5
Channel: DM (ID: D0DM00001)
From: Alice <alice@example.com> (ID: U0ALICE01)
Message_ts: 1798100010.123456
Permalink: [link](https://example.slack.com/archives/D0DM00001/p1798100010123456)
Text:
> can you check the deploy?

---

### Result 3 of 5
Channel: Group DM (ID: G0MPIM001)
From: Bob (ID: U0BOB0002)
Message_ts: 1798100015.000001
Permalink: [link](https://example.slack.com/archives/G0MPIM001/p1798100015000001)
Text:
> heads up team

---

### Result 4 of 5
Channel: DM (ID: D0DM00001)
From: Owner (ID: U0OWNER001)
Message_ts: 1798100016.000001
Text:
> my own reply should be ignored

---

### Result 5 of 5
Channel: DM (ID: D0DM00002)
From: Slackbot (ID: USLACKBOT)
Message_ts: 1798100017.000001
Text:
> reminder bot message

---
"
    .to_owned();

    *mock.mention_results_md.lock().unwrap() = "\
# Search Results for:

## Messages (4 results)
### Result 1 of 4
Channel: #second-cart (ID: C0CHAN001)
From: Carol <carol@example.com> (ID: U0CAROL03)
Message_ts: 1798100020.654321
Permalink: [link](https://example.slack.com/archives/C0CHAN001/p1798100020654321?thread_ts=1798100005.111111&cid=C0CHAN001)
Text:
> <@U0OWNER001|Owner> please review this PR

---

### Result 2 of 4
Channel: #second-cart (ID: C0CHAN001)
From: Carol (ID: U0CAROL03)
Message_ts: 1798100021.000001
Text:
> unrelated channel chatter without mention

---

### Result 3 of 4
Channel: #second-cart (ID: C0CHAN001)
From: Owner (ID: U0OWNER001)
Message_ts: 1798100022.000001
Text:
> <@U0OWNER001> self mention should be ignored

---

### Result 4 of 4
Channel: #second-cart (ID: C0CHAN001)
From: DeployBot (bot) (ID: B0BOT9999)
Message_ts: 1798100023.000001
Text:
> <@U0OWNER001> automated build alert

---
"
    .to_owned();

    let second = watchers.poll_once("winlabs-slack").await;
    assert_eq!(
        second,
        PollOutcome::Polled {
            emitted: 3,
            skipped_duplicates: 0,
            cursor_ts: "1798100020.654321".into(),
        }
    );

    // Watcher entered Debouncing with all 3 matching Slack payloads.
    let state_w = &hub.snapshot().connectors.watchers[0];
    assert_eq!(state_w.status, WatcherStatus::Debouncing);
    assert_eq!(state_w.grouped_events, 3);

    let (triaged, alert) = watchers
        .flush_with("winlabs-slack", |_w, batch| {
            assert_eq!(batch.len(), 3);
            assert_eq!(batch[0]["event"]["type"], "message");
            assert_eq!(batch[0]["event"]["channel"], "D0DM00001");
            assert_eq!(batch[0]["event"]["user"], "U0ALICE01");
            assert_eq!(batch[0]["event"]["ts"], "1798100010.123456");
            assert_eq!(batch[0]["event"]["text"], "can you check the deploy?");

            assert_eq!(batch[1]["event"]["type"], "message");
            assert_eq!(batch[1]["event"]["channel"], "G0MPIM001");
            assert_eq!(batch[1]["event"]["channel_type"], "mpim");
            assert_eq!(batch[1]["event"]["user"], "U0BOB0002");

            assert_eq!(batch[2]["event"]["type"], "app_mention");
            assert_eq!(batch[2]["event"]["channel"], "C0CHAN001");
            assert_eq!(batch[2]["event"]["user"], "U0CAROL03");
            assert_eq!(batch[2]["event"]["ts"], "1798100020.654321");
            assert_eq!(batch[2]["event"]["thread_ts"], "1798100005.111111");
            assert_eq!(
                batch[2]["event"]["text"],
                "<@U0OWNER001|Owner> please review this PR"
            );

            Ok(TriageDecision {
                actionable: true,
                summary: "Alice asked about deploy and Carol requested PR review".into(),
                project: Some("winlabs".into()),
                ..TriageDecision::default()
            })
        })
        .await
        .unwrap();

    assert_eq!(triaged.status, WatcherStatus::Escalated);
    assert!(alert.is_some());
    assert_eq!(hub.snapshot().chat.messages.len(), 1);
    server_handle.abort();
}

#[tokio::test]
async fn slack_mcp_poll_dedupes_by_cursor_and_survives_daemon_restart() {
    static CLOCK: AtomicI64 = AtomicI64::new(1_798_200_000_000);
    fn clock() -> i64 {
        CLOCK.load(Ordering::SeqCst)
    }
    CLOCK.store(1_798_200_000_000, Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    let mock = MockMcpState::new("U0MED0001");
    let (gateway_url, server_handle) = start_mock_mcp(mock.clone()).await;

    let (hub, watchers) = setup_with_clock(dir.path(), clock);
    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("medstone-slack", true, true),
    );
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "medstone-slack".into(),
            name: "MedStone Slack".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "medstone-slack".into(),
            filter: "event.type:app_mention OR event.type:message".into(),
            debounce_secs: 60,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    assert!(matches!(
        watchers.poll_once("medstone-slack").await,
        PollOutcome::Initialized { .. }
    ));

    CLOCK.store(1_798_200_030_000, Ordering::SeqCst);
    *mock.dm_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 1
Channel: DM (ID: D0MED0001)
From: Dana (ID: U0DANA001)
Message_ts: 1798200010.000001
Text:
> first dm

---
"
    .to_owned();
    *mock.mention_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 1
Channel: #eng (ID: C0MED0001)
From: Evan (ID: U0EVAN002)
Message_ts: 1798200012.000002
Text:
> <@U0MED0001> check metrics

---
"
    .to_owned();

    assert_eq!(
        watchers.poll_once("medstone-slack").await,
        PollOutcome::Polled {
            emitted: 2,
            skipped_duplicates: 0,
            cursor_ts: "1798200012.000002".into(),
        }
    );

    // Polling again with the same results skips both duplicates.
    assert_eq!(
        watchers.poll_once("medstone-slack").await,
        PollOutcome::Polled {
            emitted: 0,
            skipped_duplicates: 2,
            cursor_ts: "1798200012.000002".into(),
        }
    );

    // Simulate daemon restart on a fresh Runtime pointing to the same data_dir.
    drop(watchers);
    drop(hub);

    // A new message arrives during downtime while old ones still appear in overlap window.
    CLOCK.store(1_798_200_090_000, Ordering::SeqCst);
    *mock.dm_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 2
Channel: DM (ID: D0MED0001)
From: Dana (ID: U0DANA001)
Message_ts: 1798200010.000001
Text:
> first dm

---

### Result 2 of 2
Channel: DM (ID: D0MED0001)
From: Dana (ID: U0DANA001)
Message_ts: 1798200075.000009
Text:
> sent during daemon restart

---
"
    .to_owned();

    let (hub2, watchers2) = setup_with_clock(dir.path(), clock);
    watchers2.load().unwrap();
    publish_connector(
        &hub2,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("medstone-slack", true, true),
    );

    // Only the new downtime message is emitted; previously seen messages are deduped.
    assert_eq!(
        watchers2.poll_once("medstone-slack").await,
        PollOutcome::Polled {
            emitted: 1,
            skipped_duplicates: 2,
            cursor_ts: "1798200075.000009".into(),
        }
    );
    let (_updated, _) = watchers2
        .flush_with("medstone-slack", |_w, batch| {
            assert_eq!(batch.len(), 1);
            assert_eq!(batch[0]["event"]["text"], "sent during daemon restart");
            Ok(TriageDecision {
                actionable: false,
                summary: "Draft saved".into(),
                project: None,
                ..TriageDecision::default()
            })
        })
        .await
        .unwrap();

    server_handle.abort();
}

#[tokio::test]
async fn slack_mcp_poll_respects_disabled_disconnected_in_flight_and_errors() {
    static CLOCK: AtomicI64 = AtomicI64::new(1_798_300_000_000);
    fn clock() -> i64 {
        CLOCK.load(Ordering::SeqCst)
    }
    CLOCK.store(1_798_300_000_000, Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    let mock = MockMcpState::new("U0PAR0001");
    let (gateway_url, server_handle) = start_mock_mcp(mock.clone()).await;
    let (hub, watchers) = setup_with_clock(dir.path(), clock);

    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "paradigm-slack".into(),
            name: "Paradigm Slack".into(),
            enabled: false,
            source: WatcherSource::Slack,
            connector: "paradigm-slack".into(),
            filter: "event.type:app_mention OR event.type:message".into(),
            debounce_secs: 60,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    // 1. Disabled watcher does not touch MCP.
    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("paradigm-slack", true, true),
    );
    assert_eq!(
        watchers.poll_once("paradigm-slack").await,
        PollOutcome::SkippedDisabled
    );
    assert_eq!(mock.call_count.load(Ordering::SeqCst), 0);

    // 2. Enabled watcher with poll_secs=0 does not poll.
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "paradigm-slack".into(),
            name: "Paradigm Slack".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "paradigm-slack".into(),
            filter: "event.type:app_mention OR event.type:message".into(),
            debounce_secs: 60,
            poll_secs: Some(0),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert_eq!(
        watchers.poll_once("paradigm-slack").await,
        PollOutcome::SkippedNotPollable
    );
    assert_eq!(mock.call_count.load(Ordering::SeqCst), 0);

    // 3. Re-enable polling, but disconnect connector -> SkippedDisconnected (0 MCP calls).
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "paradigm-slack".into(),
            name: "Paradigm Slack".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "paradigm-slack".into(),
            filter: "event.type:app_mention OR event.type:message".into(),
            debounce_secs: 60,
            poll_secs: Some(30),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("paradigm-slack", false, true),
    );
    assert_eq!(
        watchers.poll_once("paradigm-slack").await,
        PollOutcome::SkippedDisconnected
    );
    assert_eq!(mock.call_count.load(Ordering::SeqCst), 0);

    // 4. Connected connector with MCP HTTP 500 -> returns Failed without breaking watcher or webhooks.
    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("paradigm-slack", true, true),
    );
    mock.fail_calls.store(true, Ordering::SeqCst);
    let failed = watchers.poll_once("paradigm-slack").await;
    assert!(matches!(failed, PollOutcome::Failed(_)), "{failed:?}");
    assert_eq!(
        hub.snapshot().connectors.watchers[0].status,
        WatcherStatus::Idle
    );
    assert!(hub.snapshot().chat.messages.is_empty());

    // Webhook ingestion still works cleanly on the same watcher.
    assert_eq!(
        watchers.ingest(
            "paradigm-slack",
            json!({ "event": { "type": "app_mention", "text": "from webhook" } }),
        ),
        IngestOutcome::Queued { grouped_events: 1 }
    );

    // 5. Concurrent polls never overlap: second call gets SkippedInFlight.
    mock.fail_calls.store(false, Ordering::SeqCst);
    *mock.delay_ms.lock().unwrap() = 150;
    let w_clone = Watchers(watchers.0.clone());
    let first_task = tokio::spawn(async move { w_clone.poll_once("paradigm-slack").await });
    tokio::time::sleep(Duration::from_millis(30)).await;
    let overlap = watchers.poll_once("paradigm-slack").await;
    assert_eq!(overlap, PollOutcome::SkippedInFlight);
    assert!(matches!(
        first_task.await.unwrap(),
        PollOutcome::Initialized { .. }
    ));

    server_handle.abort();
}

#[tokio::test]
async fn slack_mcp_poll_falls_back_to_list_and_read_channel_when_search_disabled() {
    static CLOCK: AtomicI64 = AtomicI64::new(1_798_400_000_000);
    fn clock() -> i64 {
        CLOCK.load(Ordering::SeqCst)
    }
    CLOCK.store(1_798_400_000_000, Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    let mock = MockMcpState::new("U0COM0001");
    *mock.channels_md.lock().unwrap() = "\
## My Channels (showing 1)

### DM with Client
- **ID:** D0COM0001
- **Type:** Direct Message
- **User ID:** U0CLIENT1
- **Archived:** No
"
    .to_owned();
    *mock.channel_history_md.lock().unwrap() = "\
Channel: DM (D0COM0001)

=== Message from Client <client@example.com> (U0CLIENT1) at 2026-12-23 12:32:16 CST ===
Message TS: 1798400015.000001
> need help with onboarding
"
    .to_owned();

    let (gateway_url, server_handle) = start_mock_mcp(mock.clone()).await;
    let (hub, watchers) = setup_with_clock(dir.path(), clock);
    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("comsec-slack", true, false), // search disabled -> fallback path
    );

    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "comsec-slack".into(),
            name: "Comsec Slack".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "comsec-slack".into(),
            filter: "event.type:app_mention OR event.type:message".into(),
            debounce_secs: 60,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    assert!(matches!(
        watchers.poll_once("comsec-slack").await,
        PollOutcome::Initialized { .. }
    ));

    CLOCK.store(1_798_400_030_000, Ordering::SeqCst);
    assert_eq!(
        watchers.poll_once("comsec-slack").await,
        PollOutcome::Polled {
            emitted: 1,
            skipped_duplicates: 0,
            cursor_ts: "1798400015.000001".into(),
        }
    );
    let calls = mock.tool_calls.lock().unwrap().clone();
    assert!(calls.contains(&"comsec-slack__slack_list_user_channels".to_owned()));
    assert!(calls.contains(&"comsec-slack__slack_read_channel".to_owned()));

    server_handle.abort();
}

#[tokio::test]
async fn slack_mcp_background_poller_starts_polls_automatically_and_stops_cleanly() {
    static CLOCK: AtomicI64 = AtomicI64::new(1_798_500_000_000);
    fn clock() -> i64 {
        CLOCK.load(Ordering::SeqCst)
    }
    CLOCK.store(1_798_500_000_000, Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    let mock = MockMcpState::new("U0BG00001");
    let (gateway_url, server_handle) = start_mock_mcp(mock.clone()).await;
    let (hub, watchers) = setup_with_clock(dir.path(), clock);

    watchers.start().await.unwrap();
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "bg-slack".into(),
            name: "BG Slack".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "winlabs-slack".into(),
            filter: "event.type:app_mention OR event.type:message".into(),
            debounce_secs: 60,
            poll_secs: Some(1),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    // Initially disconnected -> zero MCP calls.
    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("winlabs-slack", false, true),
    );
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(mock.call_count.load(Ordering::SeqCst), 0);

    // Connect server -> poller wakes immediately and initializes cursor.
    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("winlabs-slack", true, true),
    );
    let cursor_path = dir.path().join("connectors").join("watcher-cursors.json");
    let mut initialized = false;
    for _ in 0..40 {
        if cursor_path.exists() {
            initialized = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(initialized, "background poller should initialize cursor");

    // Advance clock and add a DM -> picked up automatically on the next 1s poll tick.
    CLOCK.store(1_798_500_010_000, Ordering::SeqCst);
    *mock.dm_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 1
Channel: DM (ID: D0BG00001)
From: Zoe (ID: U0ZOE0001)
Message_ts: 1798500005.000001
Text:
> automatic poll message

---
"
    .to_owned();

    let mut debouncing = false;
    for _ in 0..40 {
        if hub
            .snapshot()
            .connectors
            .watchers
            .iter()
            .any(|w| w.id == "bg-slack" && w.status == WatcherStatus::Debouncing)
        {
            debouncing = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        debouncing,
        "background poller should automatically ingest DM into debounce pipeline"
    );

    watchers.stop().await;
    server_handle.abort();
}

#[tokio::test]
async fn slack_mcp_poll_preserves_poll_secs_handles_batch_cap_connector_change_and_removal() {
    static CLOCK: AtomicI64 = AtomicI64::new(1_798_600_000_000);
    fn clock() -> i64 {
        CLOCK.load(Ordering::SeqCst)
    }
    CLOCK.store(1_798_600_000_000, Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    let mock = MockMcpState::new("U0CAP0001");
    let (gateway_url, server_handle) = start_mock_mcp(mock.clone()).await;
    let (hub, watchers) = setup_with_clock(dir.path(), clock);

    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("winlabs-slack", true, true),
    );
    hub.emit(Event::Connectors(ConnectorEvent::ServerUpserted(
        slack_server("medstone-slack", true, true),
    )));

    // Create with poll_secs: Some(45), then update with poll_secs: None (0.0.6 compat preserves 45).
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "cap-slack".into(),
            name: "Cap Slack".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "winlabs-slack".into(),
            filter: "event.type:app_mention OR event.type:message".into(),
            debounce_secs: 60,
            poll_secs: Some(45),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert_eq!(hub.snapshot().connectors.watchers[0].poll_secs, 45);

    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "cap-slack".into(),
            name: "Cap Slack Updated".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "winlabs-slack".into(),
            filter: "event.type:app_mention OR event.type:message".into(),
            debounce_secs: 60,
            poll_secs: None,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert_eq!(hub.snapshot().connectors.watchers[0].poll_secs, 45);

    // Initialize cursor.
    assert!(matches!(
        watchers.poll_once("cap-slack").await,
        PollOutcome::Initialized { .. }
    ));

    // Simulate 55 messages arriving during downtime -> batch 1 emits 50, batch 2 emits remaining 5.
    CLOCK.store(1_798_600_120_000, Ordering::SeqCst);
    let mut dm_md = String::from("# Search Results for:\n\n## Messages (55 results)\n");
    for i in 1..=55u64 {
        dm_md.push_str(&format!(
            "### Result {i} of 55\nChannel: DM (ID: D0CAP0001)\nFrom: Alice (ID: U0ALICE01)\nMessage_ts: {}.000001\nText:\n> msg {i}\n\n---\n\n",
            1_798_600_000 + i
        ));
    }
    *mock.dm_results_md.lock().unwrap() = dm_md;

    assert_eq!(
        watchers.poll_once("cap-slack").await,
        PollOutcome::Polled {
            emitted: 50,
            skipped_duplicates: 0,
            cursor_ts: "1798600050.000001".into(),
        }
    );
    assert_eq!(
        watchers.poll_once("cap-slack").await,
        PollOutcome::Polled {
            emitted: 5,
            skipped_duplicates: 50,
            cursor_ts: "1798600055.000001".into(),
        }
    );

    // Switching connector resets owner_user_id and cursor cleanly.
    *mock.owner_id.lock().unwrap() = "U0MED9999".into();
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "cap-slack".into(),
            name: "Cap Slack Updated".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "medstone-slack".into(),
            filter: "event.type:app_mention OR event.type:message".into(),
            debounce_secs: 60,
            poll_secs: Some(45),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert_eq!(
        watchers.poll_once("cap-slack").await,
        PollOutcome::Initialized {
            owner_user_id: Some("U0MED9999".into()),
            cursor_ts: "1798600120.000000".into(),
        }
    );

    // Removing the watcher deletes its persisted cursor entry.
    watchers
        .handle(Command::RemoveWatcher {
            id: "cap-slack".into(),
        })
        .await
        .unwrap();
    let cursor_raw =
        std::fs::read_to_string(dir.path().join("connectors").join("watcher-cursors.json"))
            .unwrap();
    assert!(!cursor_raw.contains("cap-slack"), "{cursor_raw}");

    server_handle.abort();
}

#[derive(Default)]
struct MockGenericMcpState {
    tools: Mutex<Vec<Value>>,
    responses: Mutex<std::collections::HashMap<String, Value>>,
    calls: Mutex<Vec<(String, Value)>>,
}

async fn mock_generic_mcp_handler(
    AxumState(state): AxumState<Arc<MockGenericMcpState>>,
    _headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let method = body.get("method").and_then(Value::as_str).unwrap_or("");
    let id = body.get("id").cloned().unwrap_or(json!(0));

    if method == "notifications/initialized" {
        return StatusCode::ACCEPTED.into_response();
    }
    if method == "initialize" {
        return (
            StatusCode::OK,
            [("mcp-session-id", "generic-session-1")],
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2025-06-18",
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "generic-mcp", "version": "1" }
                }
            })),
        )
            .into_response();
    }
    if method == "tools/list" {
        let tools = state.tools.lock().unwrap().clone();
        return (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tools }
            })),
        )
            .into_response();
    }
    if method == "tools/call" {
        let name = body["params"]["name"].as_str().unwrap_or("").to_owned();
        let args = body["params"]["arguments"].clone();
        state.calls.lock().unwrap().push((name.clone(), args));
        let payload = state
            .responses
            .lock()
            .unwrap()
            .get(&name)
            .cloned()
            .unwrap_or_else(|| json!({ "data": [] }));
        return (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{
                        "type": "text",
                        "text": payload.to_string(),
                    }]
                }
            })),
        )
            .into_response();
    }
    StatusCode::BAD_REQUEST.into_response()
}

async fn start_mock_generic_mcp(
    state: Arc<MockGenericMcpState>,
) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = Router::new()
        .route("/mcp", post(mock_generic_mcp_handler))
        .with_state(state);
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}/mcp"), handle)
}

#[tokio::test]
async fn generic_mcp_poll_works_for_any_gateway_connector_with_dedupe_and_restart() {
    static CLOCK: AtomicI64 = AtomicI64::new(1_798_700_000_000);
    fn clock() -> i64 {
        CLOCK.load(Ordering::SeqCst)
    }
    CLOCK.store(1_798_700_000_000, Ordering::SeqCst);

    let dir = tempfile::tempdir().unwrap();
    let mock = Arc::new(MockGenericMcpState::default());
    *mock.tools.lock().unwrap() = vec![
        json!({
            "name": "lyddia-resend__list-received-emails",
            "description": "List received emails",
            "inputSchema": {
                "type": "object",
                "properties": { "limit": { "type": "integer", "maximum": 50 } },
                "required": []
            }
        }),
        json!({
            "name": "lyddia-resend__list-domains",
            "description": "List domains",
            "inputSchema": { "type": "object", "properties": {}, "required": [] }
        }),
        json!({
            "name": "lyddia-resend__send-email",
            "description": "Send an email",
            "inputSchema": { "type": "object", "properties": {}, "required": [] }
        }),
    ];
    mock.responses.lock().unwrap().insert(
        "lyddia-resend__list-received-emails".into(),
        json!({
            "data": [
                { "id": "em_old", "subject": "Old invoice", "from": "old@example.com" }
            ]
        }),
    );

    let (gateway_url, server_handle) = start_mock_generic_mcp(mock.clone()).await;
    let (hub, watchers) = setup_with_clock(dir.path(), clock);

    let resend_server = Server {
        id: "lyddia-resend".into(),
        name: "Lyddia Resend".into(),
        endpoint: "mcp.resend.com/mcp".into(),
        added: true,
        transport: Transport::Remote,
        connected: true,
        exposed: true,
        summary: String::new(),
        tools: vec![
            Tool {
                name: "list-received-emails".into(),
                description: String::new(),
                enabled: true,
                blocked: false,
            },
            Tool {
                name: "list-domains".into(),
                description: String::new(),
                enabled: true,
                blocked: false,
            },
            Tool {
                name: "send-email".into(),
                description: String::new(),
                enabled: true,
                blocked: false,
            },
        ],
        authorization_url: None,
        credentials: Vec::new(),
        missing: Vec::new(),
    };
    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        resend_server.clone(),
    );

    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "resend-inbox".into(),
            name: "Resend Inbox".into(),
            enabled: true,
            source: WatcherSource::Webhook,
            connector: "lyddia-resend".into(),
            filter: "event.type:mcp_item".into(),
            debounce_secs: 60,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    // First poll seeds seen keys with em_old and emits zero historical items.
    assert_eq!(
        watchers.poll_once("resend-inbox").await,
        PollOutcome::Initialized {
            owner_user_id: None,
            cursor_ts: "1798700000.000000".into(),
        }
    );
    let called_names: Vec<String> = mock
        .calls
        .lock()
        .unwrap()
        .iter()
        .map(|(n, _)| n.clone())
        .collect();
    assert_eq!(called_names, vec!["lyddia-resend__list-received-emails"]);
    assert_eq!(mock.calls.lock().unwrap()[0].1, json!({ "limit": 20 }));

    // New email arrives -> emitted into debounce + triage; em_old is skipped.
    CLOCK.store(1_798_700_030_000, Ordering::SeqCst);
    mock.responses.lock().unwrap().insert(
        "lyddia-resend__list-received-emails".into(),
        json!({
            "data": [
                { "id": "em_old", "subject": "Old invoice", "from": "old@example.com" },
                { "id": "em_new", "subject": "Urgent billing question", "from": "vip@example.com" }
            ]
        }),
    );
    assert_eq!(
        watchers.poll_once("resend-inbox").await,
        PollOutcome::Polled {
            emitted: 1,
            skipped_duplicates: 1,
            cursor_ts: "1798700030.000000".into(),
        }
    );

    let (triaged, alert) = watchers
        .flush_with("resend-inbox", |_w, batch| {
            assert_eq!(batch.len(), 1);
            assert_eq!(batch[0]["connector"], "lyddia-resend");
            assert_eq!(batch[0]["tool"], "list-received-emails");
            assert_eq!(batch[0]["event"]["type"], "mcp_item");
            assert_eq!(batch[0]["event"]["id"], "em_new");
            assert_eq!(
                batch[0]["event"]["item"]["subject"],
                "Urgent billing question"
            );
            Ok(TriageDecision {
                actionable: true,
                summary: "VIP billing email arrived".into(),
                project: Some("lyddia".into()),
                ..TriageDecision::default()
            })
        })
        .await
        .unwrap();
    assert_eq!(triaged.status, WatcherStatus::Escalated);
    assert!(alert.is_some());

    // Simulate daemon restart: em_old and em_new remain deduped.
    drop(watchers);
    drop(hub);
    let (hub2, watchers2) = setup_with_clock(dir.path(), clock);
    watchers2.load().unwrap();
    publish_connector(&hub2, &gateway_url, GatewayStatus::Ready, resend_server);
    assert_eq!(
        watchers2.poll_once("resend-inbox").await,
        PollOutcome::Polled {
            emitted: 0,
            skipped_duplicates: 2,
            cursor_ts: "1798700030.000000".into(),
        }
    );

    server_handle.abort();
}

#[tokio::test]
async fn generic_mcp_poll_supports_direct_mcp_endpoint_url_and_blocks_mutating_pin() {
    static CLOCK: AtomicI64 = AtomicI64::new(1_798_800_000_000);
    fn clock() -> i64 {
        CLOCK.load(Ordering::SeqCst)
    }
    CLOCK.store(1_798_800_000_000, Ordering::SeqCst);

    let dir = tempfile::tempdir().unwrap();
    let mock = Arc::new(MockGenericMcpState::default());
    *mock.tools.lock().unwrap() = vec![
        json!({
            "name": "list_issues",
            "description": "List recent issues",
            "inputSchema": {
                "type": "object",
                "properties": { "limit": { "type": "integer", "maximum": 100 } },
                "required": []
            }
        }),
        json!({
            "name": "create_issue",
            "description": "Create an issue",
            "inputSchema": { "type": "object", "properties": {}, "required": [] }
        }),
    ];
    mock.responses.lock().unwrap().insert(
        "list_issues".into(),
        json!({
            "issues": [
                { "id": "ISS-1", "level": "warning", "title": "Existing issue" }
            ]
        }),
    );

    let (direct_url, server_handle) = start_mock_generic_mcp(mock.clone()).await;
    let (_hub, watchers) = setup_with_clock(dir.path(), clock);

    // Configure watcher directly with the MCP endpoint URL (no gateway server registration).
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "direct-sentry".into(),
            name: "Direct Sentry MCP".into(),
            enabled: true,
            source: WatcherSource::Sentry,
            connector: direct_url.clone(),
            filter: "level:fatal".into(),
            debounce_secs: 60,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    assert!(matches!(
        watchers.poll_once("direct-sentry").await,
        PollOutcome::Initialized {
            owner_user_id: None,
            ..
        }
    ));

    CLOCK.store(1_798_800_030_000, Ordering::SeqCst);
    mock.responses.lock().unwrap().insert(
        "list_issues".into(),
        json!({
            "issues": [
                { "id": "ISS-1", "level": "warning", "title": "Existing issue" },
                { "id": "ISS-2", "level": "fatal", "title": "Payment crash" },
                { "id": "ISS-3", "level": "info", "title": "Minor log" }
            ]
        }),
    );
    assert_eq!(
        watchers.poll_once("direct-sentry").await,
        PollOutcome::Polled {
            emitted: 2,
            skipped_duplicates: 1,
            cursor_ts: "1798800030.000000".into(),
        }
    );

    // Filter "level:fatal" only lets ISS-2 through into the debounce batch!
    let (_updated, _) = watchers
        .flush_with("direct-sentry", |_w, batch| {
            assert_eq!(batch.len(), 1);
            assert_eq!(batch[0]["event"]["id"], "ISS-2");
            assert_eq!(batch[0]["event"]["item"]["level"], "fatal");
            Ok(TriageDecision {
                actionable: true,
                summary: "Fatal payment crash detected".into(),
                project: None,
                ..TriageDecision::default()
            })
        })
        .await
        .unwrap();

    // Pinning a mutating tool via URL fragment (#create_issue) is strictly refused.
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "bad-pin".into(),
            name: "Bad Pin".into(),
            enabled: true,
            source: WatcherSource::Webhook,
            connector: format!("{direct_url}#create_issue"),
            debounce_secs: 60,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    let refused = watchers.poll_once("bad-pin").await;
    assert!(
        matches!(refused, PollOutcome::Failed(ref msg) if msg.contains("not a safe read-only tool")),
        "{refused:?}"
    );

    // Pinning a read-only tool via URL fragment (#list_issues) works cleanly.
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "good-pin".into(),
            name: "Good Pin".into(),
            enabled: true,
            source: WatcherSource::Webhook,
            connector: format!("{direct_url}#list_issues"),
            debounce_secs: 60,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert!(matches!(
        watchers.poll_once("good-pin").await,
        PollOutcome::Initialized {
            owner_user_id: None,
            ..
        }
    ));

    server_handle.abort();
}

#[tokio::test]
async fn slack_mcp_poll_monitors_configured_channels_including_owner_while_preserving_dms_mentions_and_bot_filter()
 {
    static CLOCK: AtomicI64 = AtomicI64::new(1_798_900_000_000);
    fn clock() -> i64 {
        CLOCK.load(Ordering::SeqCst)
    }
    CLOCK.store(1_798_900_000_000, Ordering::SeqCst);

    let dir = tempfile::tempdir().unwrap();
    let mock = MockMcpState::new("U08S4ATG0DT");
    let (gateway_url, server_handle) = start_mock_mcp(mock.clone()).await;
    let (hub, watchers) = setup_with_clock(dir.path(), clock);

    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("comsec-slack", true, true),
    );

    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "comsec-slack".into(),
            name: "Comsec Slack".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "comsec-slack".into(),
            filter: "event.type:app_mention OR event.type:message OR event.channel:#comsec-shield"
                .into(),
            debounce_secs: 60,
            routing: WatcherRouting::NotifyChiefIfActionable,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    assert_eq!(
        watchers.poll_once("comsec-slack").await,
        PollOutcome::Initialized {
            owner_user_id: Some("U08S4ATG0DT".into()),
            cursor_ts: "1798900000.000000".into(),
        }
    );

    CLOCK.store(1_798_900_030_000, Ordering::SeqCst);

    // 1. DMs: teammate DM emitted; owner DM & Slackbot ignored.
    *mock.dm_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 3
Channel: DM (ID: D0DM00001)
From: Parag (ID: U091RBGQRSL)
Message_ts: 1798900005.000001
Text:
> quick DM question

---

### Result 2 of 3
Channel: DM (ID: D0DM00001)
From: Fernando (ID: U08S4ATG0DT)
Message_ts: 1798900006.000001
Text:
> my own DM reply must stay ignored

---

### Result 3 of 3
Channel: DM (ID: D0DM00002)
From: Slackbot (ID: USLACKBOT)
Message_ts: 1798900007.000001
Text:
> bot dm ignored

---
"
    .to_owned();

    // 2. Mentions: mention in unmonitored #general emitted; unmentioned in #general ignored;
    //    mention in monitored #comsec-shield overlaps with channel search and must be deduped to 1 event;
    //    owner self-mention in #comsec-shield is ignored here but emitted once via monitored channel search.
    *mock.mention_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 4
Channel: #general (ID: C04BJFW1K24)
From: Farbod (ID: U04B7E41QV7)
Message_ts: 1798900010.000001
Text:
> <@U08S4ATG0DT|Fernando> check general

---

### Result 2 of 4
Channel: #general (ID: C04BJFW1K24)
From: Farbod (ID: U04B7E41QV7)
Message_ts: 1798900011.000001
Text:
> plain message in unmonitored channel

---

### Result 3 of 4
Channel: #comsec-shield (ID: C0C9XKG44CX)
From: Parag (ID: U091RBGQRSL)
Message_ts: 1798900012.000001
Text:
> <@U08S4ATG0DT|Fernando> please add zip export

---

### Result 4 of 4
Channel: #comsec-shield (ID: C0C9XKG44CX)
From: Fernando (ID: U08S4ATG0DT)
Message_ts: 1798900015.000001
Text:
> <@U08S4ATG0DT> self-mention test in shield

---
"
    .to_owned();

    // 3. Monitored channel #comsec-shield:
    //    - Parag mention (same ts 1798900012.000001 -> deduped with mention query!)
    //    - Cavour plain message without mention -> emitted!
    //    - Owner plain message without mention -> emitted!
    //    - Owner self-mention (ts 1798900015.000001) -> emitted!
    //    - Bot message in #comsec-shield -> ignored!
    //    - Message from unmonitored #random (defensive check) -> ignored!
    *mock.channel_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 6
Channel: #comsec-shield (ID: C0C9XKG44CX)
From: Parag (ID: U091RBGQRSL)
Message_ts: 1798900012.000001
Text:
> <@U08S4ATG0DT|Fernando> please add zip export

---

### Result 2 of 6
Channel: #comsec-shield (ID: C0C9XKG44CX)
From: Cavour (ID: U0BHWMSV602)
Message_ts: 1798900013.000001
Text:
> shield audit view looks slow without mentioning anyone

---

### Result 3 of 6
Channel: #comsec-shield (ID: C0C9XKG44CX)
From: Fernando (ID: U08S4ATG0DT)
Message_ts: 1798900014.000001
Text:
> test from owner in shield channel

---

### Result 4 of 6
Channel: #comsec-shield (ID: C0C9XKG44CX)
From: Fernando (ID: U08S4ATG0DT)
Message_ts: 1798900015.000001
Text:
> <@U08S4ATG0DT> self-mention test in shield

---

### Result 5 of 6
Channel: #comsec-shield (ID: C0C9XKG44CX)
From: DeployBot (bot) (ID: B0BOT9999)
Message_ts: 1798900016.000001
Text:
> automated deploy finished

---

### Result 6 of 6
Channel: #random (ID: C0RAND001)
From: Cavour (ID: U0BHWMSV602)
Message_ts: 1798900017.000001
Text:
> unmonitored channel leak must be rejected

---
"
    .to_owned();

    let polled = watchers.poll_once("comsec-slack").await;
    assert_eq!(
        polled,
        PollOutcome::Polled {
            emitted: 6,
            skipped_duplicates: 0,
            cursor_ts: "1798900015.000001".into(),
        }
    );

    // Verify search filter sent `in:#comsec-shield`.
    let filters_seen = mock.search_filters_seen.lock().unwrap().clone();
    assert!(
        filters_seen.iter().any(|f| f.contains("in:#comsec-shield")),
        "expected monitored channel search filter, got: {filters_seen:?}"
    );

    let (triaged, _) = watchers
        .flush_with("comsec-slack", |_w, batch| {
            assert_eq!(batch.len(), 6);
            // 1. DM from Parag
            assert_eq!(batch[0]["event"]["type"], "message");
            assert_eq!(batch[0]["event"]["channel"], "D0DM00001");
            assert_eq!(batch[0]["event"]["user"], "U091RBGQRSL");
            // 2. Mention in unmonitored #general
            assert_eq!(batch[1]["event"]["type"], "app_mention");
            assert_eq!(batch[1]["event"]["channel"], "C04BJFW1K24");
            // 3. Mention in monitored #comsec-shield (emitted once, as app_mention)
            assert_eq!(batch[2]["event"]["type"], "app_mention");
            assert_eq!(batch[2]["event"]["channel"], "C0C9XKG44CX");
            assert_eq!(batch[2]["event"]["channel_name"], "#comsec-shield");
            assert_eq!(batch[2]["event"]["ts"], "1798900012.000001");
            // 4. Unmentioned teammate message in #comsec-shield
            assert_eq!(batch[3]["event"]["type"], "message");
            assert_eq!(batch[3]["event"]["channel"], "C0C9XKG44CX");
            assert_eq!(batch[3]["event"]["user"], "U0BHWMSV602");
            assert_eq!(
                batch[3]["event"]["text"],
                "shield audit view looks slow without mentioning anyone"
            );
            // 5. Owner message without mention in #comsec-shield
            assert_eq!(batch[4]["event"]["type"], "message");
            assert_eq!(batch[4]["event"]["channel"], "C0C9XKG44CX");
            assert_eq!(batch[4]["event"]["user"], "U08S4ATG0DT");
            assert_eq!(
                batch[4]["event"]["text"],
                "test from owner in shield channel"
            );
            // 6. Owner self-mention in #comsec-shield
            assert_eq!(batch[5]["event"]["type"], "message");
            assert_eq!(batch[5]["event"]["channel"], "C0C9XKG44CX");
            assert_eq!(batch[5]["event"]["user"], "U08S4ATG0DT");
            assert_eq!(batch[5]["event"]["ts"], "1798900015.000001");

            Ok(TriageDecision {
                actionable: false,
                summary: "Triaged all 6 events".into(),
                project: None,
                ..TriageDecision::default()
            })
        })
        .await
        .unwrap();
    assert_eq!(triaged.status, WatcherStatus::Dismissed);

    // Polling again skips the exact 6 previously seen messages (no double counting overlap).
    assert_eq!(
        watchers.poll_once("comsec-slack").await,
        PollOutcome::Polled {
            emitted: 0,
            skipped_duplicates: 6,
            cursor_ts: "1798900015.000001".into(),
        }
    );

    server_handle.abort();
}

#[tokio::test]
async fn slack_mcp_poll_channel_only_filter_and_keyword_skip_non_matching_events() {
    static CLOCK: AtomicI64 = AtomicI64::new(1_798_950_000_000);
    fn clock() -> i64 {
        CLOCK.load(Ordering::SeqCst)
    }
    CLOCK.store(1_798_950_000_000, Ordering::SeqCst);

    let dir = tempfile::tempdir().unwrap();
    let mock = MockMcpState::new("U08S4ATG0DT");
    let (gateway_url, server_handle) = start_mock_mcp(mock.clone()).await;
    let (hub, watchers) = setup_with_clock(dir.path(), clock);

    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("comsec-slack", true, true),
    );

    // Channel-only watcher selected by channel ID + keyword filter.
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "shield-only".into(),
            name: "Shield Only".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "comsec-slack".into(),
            filter: "event.channel:C0C9XKG44CX AND keyword:urgent".into(),
            debounce_secs: 60,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    assert!(matches!(
        watchers.poll_once("shield-only").await,
        PollOutcome::Initialized { .. }
    ));

    CLOCK.store(1_798_950_030_000, Ordering::SeqCst);
    *mock.dm_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 1
Channel: DM (ID: D0DM00001)
From: Parag (ID: U091RBGQRSL)
Message_ts: 1798950005.000001
Text:
> urgent dm mentioning C0C9XKG44CX must not match channel-only watcher

---
"
    .to_owned();
    *mock.mention_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 1
Channel: #general (ID: C04BJFW1K24)
From: Farbod (ID: U04B7E41QV7)
Message_ts: 1798950006.000001
Text:
> <@U08S4ATG0DT> urgent issue in general

---
"
    .to_owned();
    *mock.channel_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 2
Channel: #comsec-shield (ID: C0C9XKG44CX)
From: Fernando (ID: U08S4ATG0DT)
Message_ts: 1798950010.000001
Text:
> casual note without keyword

---

### Result 2 of 2
Channel: #comsec-shield (ID: C0C9XKG44CX)
From: Fernando (ID: U08S4ATG0DT)
Message_ts: 1798950011.000001
Text:
> urgent fix needed on shield export

---
"
    .to_owned();

    assert_eq!(
        watchers.poll_once("shield-only").await,
        PollOutcome::Polled {
            emitted: 1,
            skipped_duplicates: 0,
            cursor_ts: "1798950011.000001".into(),
        }
    );

    let filters_seen = mock.search_filters_seen.lock().unwrap().clone();
    assert!(
        filters_seen.iter().any(|f| f.contains("in:<#C0C9XKG44CX>")),
        "expected channel ID search modifier, got: {filters_seen:?}"
    );

    let (_updated, _) = watchers
        .flush_with("shield-only", |_w, batch| {
            assert_eq!(batch.len(), 1);
            assert_eq!(batch[0]["event"]["channel"], "C0C9XKG44CX");
            assert_eq!(batch[0]["event"]["user"], "U08S4ATG0DT");
            assert_eq!(
                batch[0]["event"]["text"],
                "urgent fix needed on shield export"
            );
            Ok(TriageDecision {
                actionable: true,
                summary: "Urgent shield export fix".into(),
                project: Some("shield".into()),
                ..TriageDecision::default()
            })
        })
        .await
        .unwrap();

    server_handle.abort();
}

#[tokio::test]
async fn slack_mcp_fallback_polls_monitored_private_channel_when_search_disabled() {
    static CLOCK: AtomicI64 = AtomicI64::new(1_798_980_000_000);
    fn clock() -> i64 {
        CLOCK.load(Ordering::SeqCst)
    }
    CLOCK.store(1_798_980_000_000, Ordering::SeqCst);

    let dir = tempfile::tempdir().unwrap();
    let mock = MockMcpState::new("U08S4ATG0DT");
    *mock.channels_md.lock().unwrap() = "\
## My Channels (showing 1)

### DM with Client
- **ID:** D0COM0001
- **Type:** Direct Message
- **Archived:** No
"
    .to_owned();
    *mock.public_private_channels_md.lock().unwrap() = "\
## My Channels (showing 2)

### #general
- **ID:** C04BJFW1K24
- **Type:** Public Channel
- **Archived:** No

### #comsec-shield
- **ID:** C0C9XKG44CX
- **Type:** Private Channel
- **Archived:** No
"
    .to_owned();

    let mut histories = std::collections::HashMap::new();
    histories.insert(
        "D0COM0001".to_owned(),
        "Channel: DM (D0COM0001)\n".to_owned(),
    );
    histories.insert(
        "C0C9XKG44CX".to_owned(),
        "\
Channel: #comsec-shield (C0C9XKG44CX)

=== Message from Fernando <fernando@com-sec.io> (U08S4ATG0DT) at 2026-12-24 20:40:00 CST ===
Message TS: 1798980015.000001
> owner test in private shield channel

=== Message from Bot (B0BOT1234, bot) at 2026-12-24 20:40:05 CST ===
Message TS: 1798980020.000001
> bot alert ignored
"
        .to_owned(),
    );
    *mock.channel_histories_by_id.lock().unwrap() = histories;

    let (gateway_url, server_handle) = start_mock_mcp(mock.clone()).await;
    let (hub, watchers) = setup_with_clock(dir.path(), clock);
    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("comsec-slack", true, false), // search disabled -> fallback list + read
    );

    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "comsec-fallback".into(),
            name: "Comsec Fallback".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "comsec-slack".into(),
            filter: "event.channel_name:comsec-shield".into(),
            debounce_secs: 60,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    assert!(matches!(
        watchers.poll_once("comsec-fallback").await,
        PollOutcome::Initialized { .. }
    ));

    CLOCK.store(1_798_980_030_000, Ordering::SeqCst);
    assert_eq!(
        watchers.poll_once("comsec-fallback").await,
        PollOutcome::Polled {
            emitted: 1,
            skipped_duplicates: 0,
            cursor_ts: "1798980015.000001".into(),
        }
    );

    let (_updated, _) = watchers
        .flush_with("comsec-fallback", |_w, batch| {
            assert_eq!(batch.len(), 1);
            assert_eq!(batch[0]["event"]["type"], "message");
            assert_eq!(batch[0]["event"]["channel"], "C0C9XKG44CX");
            assert_eq!(batch[0]["event"]["channel_name"], "#comsec-shield");
            assert_eq!(batch[0]["event"]["channel_type"], "channel");
            assert_eq!(batch[0]["event"]["user"], "U08S4ATG0DT");
            assert_eq!(
                batch[0]["event"]["text"],
                "owner test in private shield channel"
            );
            Ok(TriageDecision {
                actionable: false,
                summary: "Handled fallback channel message".into(),
                project: None,
                ..TriageDecision::default()
            })
        })
        .await
        .unwrap();

    server_handle.abort();
}

#[tokio::test]
async fn slack_watcher_event_selection_configures_dms_mentions_channels_and_validates() {
    static CLOCK: AtomicI64 = AtomicI64::new(1_799_000_000_000);
    fn clock() -> i64 {
        CLOCK.load(Ordering::SeqCst)
    }
    CLOCK.store(1_799_000_000_000, Ordering::SeqCst);

    let dir = tempfile::tempdir().unwrap();
    let mock = MockMcpState::new("U08S4ATG0DT");
    let (gateway_url, server_handle) = start_mock_mcp(mock.clone()).await;
    let (hub, watchers) = setup_with_clock(dir.path(), clock);

    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("comsec-slack", true, true),
    );

    // Validation rejects unknown Slack event and DM IDs, while allowing channel_messages with empty channels.
    let bad_event = watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "bad-ev".into(),
            name: "Bad".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "comsec-slack".into(),
            events: Some(vec!["reactions".into()]),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap_err();
    assert!(
        bad_event
            .to_string()
            .contains("unknown Slack watcher event"),
        "{bad_event}"
    );

    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "all-ch".into(),
            name: "All Channels".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "comsec-slack".into(),
            events: Some(vec!["channel_messages".into()]),
            channels: Some(Vec::new()),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    let all_ch = hub
        .snapshot()
        .connectors
        .watchers
        .into_iter()
        .find(|w| w.id == "all-ch")
        .unwrap();
    assert_eq!(all_ch.events, vec!["channel_messages"]);
    assert!(all_ch.channels.is_empty());
    watchers
        .handle(Command::RemoveWatcher {
            id: "all-ch".into(),
        })
        .await
        .unwrap();

    let bad_ch = watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "bad-ch".into(),
            name: "Bad Ch".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "comsec-slack".into(),
            events: Some(vec!["channel_messages".into()]),
            channels: Some(vec!["D0DM00001".into()]),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap_err();
    assert!(
        bad_ch.to_string().contains("invalid Slack channel"),
        "{bad_ch}"
    );

    // 1. Channel-only Slack watcher (`events: ["channel_messages"]`, `channels: ["comsec-shield"]`, empty filter):
    //    only polls `#comsec-shield` — zero DM or @mention search calls!
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "comsec-shield".into(),
            name: "Comsec Shield".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "comsec-slack".into(),
            filter: String::new(),
            events: Some(vec!["channel_messages".into()]),
            channels: Some(vec!["comsec-shield".into()]),
            debounce_secs: 60,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    // Normalized channel name stored as `#comsec-shield`.
    let saved = hub
        .snapshot()
        .connectors
        .watchers
        .into_iter()
        .find(|w| w.id == "comsec-shield")
        .unwrap();
    assert_eq!(saved.events, vec!["channel_messages"]);
    assert_eq!(saved.channels, vec!["#comsec-shield"]);

    // 0.0.6 compat: updating with events: None, channels: None preserves stored values!
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "comsec-shield".into(),
            name: "Comsec Shield Renamed".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "comsec-slack".into(),
            filter: String::new(),
            events: None,
            channels: None,
            debounce_secs: 60,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    let preserved = hub
        .snapshot()
        .connectors
        .watchers
        .into_iter()
        .find(|w| w.id == "comsec-shield")
        .unwrap();
    assert_eq!(preserved.events, vec!["channel_messages"]);
    assert_eq!(preserved.channels, vec!["#comsec-shield"]);

    assert!(matches!(
        watchers.poll_once("comsec-shield").await,
        PollOutcome::Initialized { .. }
    ));

    CLOCK.store(1_799_000_030_000, Ordering::SeqCst);
    mock.search_filters_seen.lock().unwrap().clear();
    *mock.dm_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 1
Channel: DM (ID: D0DM00001)
From: Parag (ID: U091RBGQRSL)
Message_ts: 1799000005.000001
Text:
> dm must not be polled when dm event is off

---
"
    .to_owned();
    *mock.mention_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 1
Channel: #general (ID: C04BJFW1K24)
From: Farbod (ID: U04B7E41QV7)
Message_ts: 1799000006.000001
Text:
> <@U08S4ATG0DT> mention must not be polled when mention event is off

---
"
    .to_owned();
    *mock.channel_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 2
Channel: #comsec-shield (ID: C0C9XKG44CX)
From: Fernando (ID: U08S4ATG0DT)
Message_ts: 1799000010.000001
Text:
> owner test message in shield

---

### Result 2 of 2
Channel: #comsec-shield (ID: C0C9XKG44CX)
From: Bot (bot) (ID: B0BOT1111)
Message_ts: 1799000011.000001
Text:
> bot ignored

---
"
    .to_owned();

    assert_eq!(
        watchers.poll_once("comsec-shield").await,
        PollOutcome::Polled {
            emitted: 1,
            skipped_duplicates: 0,
            cursor_ts: "1799000010.000001".into(),
        }
    );
    // Only 1 search call was made (for `in:#comsec-shield`); neither DM nor @mention queries ran!
    let filters = mock.search_filters_seen.lock().unwrap().clone();
    assert_eq!(filters.len(), 1, "{filters:?}");
    assert!(filters[0].contains("in:#comsec-shield"), "{filters:?}");

    let (_updated, _) = watchers
        .flush_with("comsec-shield", |_w, batch| {
            assert_eq!(batch.len(), 1);
            assert_eq!(batch[0]["event"]["channel"], "C0C9XKG44CX");
            assert_eq!(batch[0]["event"]["user"], "U08S4ATG0DT");
            Ok(TriageDecision {
                actionable: false,
                summary: "Handled owner shield message".into(),
                project: None,
                ..TriageDecision::default()
            })
        })
        .await
        .unwrap();

    // 2. DM-only Slack watcher (`events: ["dm"]`): polls ONLY DMs, never mentions or channels.
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "comsec-dms".into(),
            name: "Comsec DMs".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "comsec-slack".into(),
            events: Some(vec!["dm".into()]),
            channels: Some(vec!["#comsec-shield".into()]),
            debounce_secs: 60,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert!(matches!(
        watchers.poll_once("comsec-dms").await,
        PollOutcome::Initialized { .. }
    ));
    CLOCK.store(1_799_000_060_000, Ordering::SeqCst);
    *mock.dm_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 1
Channel: DM (ID: D0DM00001)
From: Parag (ID: U091RBGQRSL)
Message_ts: 1799000045.000001
Text:
> hello dm

---
"
    .to_owned();
    mock.search_filters_seen.lock().unwrap().clear();
    assert_eq!(
        watchers.poll_once("comsec-dms").await,
        PollOutcome::Polled {
            emitted: 1,
            skipped_duplicates: 0,
            cursor_ts: "1799000045.000001".into(),
        }
    );
    let dm_filters = mock.search_filters_seen.lock().unwrap().clone();
    assert_eq!(dm_filters.len(), 1, "{dm_filters:?}");
    assert!(!dm_filters[0].contains("in:"), "{dm_filters:?}");

    // 3. Reloading from watchers.json preserves events and channels.
    let (hub2, watchers2) = setup_with_clock(dir.path(), clock);
    watchers2.load().unwrap();
    let reloaded = hub2
        .snapshot()
        .connectors
        .watchers
        .into_iter()
        .find(|w| w.id == "comsec-shield")
        .unwrap();
    assert_eq!(reloaded.events, vec!["channel_messages"]);
    assert_eq!(reloaded.channels, vec!["#comsec-shield"]);

    // 4. Non-Slack webhook event selection (GitHub): accepts selected event, ignores unselected.
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "gh-pr-only".into(),
            name: "GitHub PRs".into(),
            enabled: true,
            source: WatcherSource::Github,
            events: Some(vec!["pull_request".into()]),
            debounce_secs: 60,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert_eq!(
        watchers.ingest("gh-pr-only", json!({ "event": "push", "ref": "main" })),
        IngestOutcome::IgnoredFiltered
    );
    assert_eq!(
        watchers.ingest(
            "gh-pr-only",
            json!({ "event": "pull_request", "action": "opened" })
        ),
        IngestOutcome::Queued { grouped_events: 1 }
    );

    // 5. Multi-channel Slack search issues separate `in:` calls per channel and dedupes alias selectors.
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "comsec-multi".into(),
            name: "Comsec Multi".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "comsec-slack".into(),
            events: Some(vec!["channel_messages".into()]),
            channels: Some(vec![
                "#comsec-shield".into(),
                "#comsec-shield-alerts".into(),
                "C0C9XKG44CX".into(), // alias for #comsec-shield -> must dedupe
            ]),
            debounce_secs: 60,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert!(matches!(
        watchers.poll_once("comsec-multi").await,
        PollOutcome::Initialized { .. }
    ));

    CLOCK.store(1_799_000_090_000, Ordering::SeqCst);
    let mut by_filter = std::collections::HashMap::new();
    let shield_md = "\
# Search Results for:

### Result 1 of 1
Channel: #comsec-shield (ID: C0C9XKG44CX)
From: Fernando (ID: U08S4ATG0DT)
Message_ts: 1799000070.000001
Text:
> msg in shield

---
"
    .to_owned();
    by_filter.insert("in:#comsec-shield ".to_owned(), shield_md.clone());
    by_filter.insert("in:<#C0C9XKG44CX>".to_owned(), shield_md);
    by_filter.insert(
        "in:#comsec-shield-alerts ".to_owned(),
        "\
# Search Results for:

### Result 1 of 1
Channel: #comsec-shield-alerts (ID: C0CBBSM0WB0)
From: Parag (ID: U091RBGQRSL)
Message_ts: 1799000075.000001
Text:
> msg in shield alerts

---
"
        .to_owned(),
    );
    *mock.channel_results_by_filter.lock().unwrap() = by_filter;
    mock.search_filters_seen.lock().unwrap().clear();

    assert_eq!(
        watchers.poll_once("comsec-multi").await,
        PollOutcome::Polled {
            emitted: 2,
            skipped_duplicates: 0,
            cursor_ts: "1799000075.000001".into(),
        }
    );
    let multi_filters = mock.search_filters_seen.lock().unwrap().clone();
    assert_eq!(multi_filters.len(), 3, "{multi_filters:?}");
    assert!(multi_filters[0].starts_with("in:#comsec-shield after:"));
    assert!(multi_filters[1].starts_with("in:#comsec-shield-alerts after:"));
    assert!(multi_filters[2].starts_with("in:<#C0C9XKG44CX> after:"));

    // 6. Fallback mode without search rejects a mention-only watcher explicitly instead of silently dropping mentions.
    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("comsec-slack", true, false),
    );
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "mention-no-search".into(),
            name: "Mention No Search".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "comsec-slack".into(),
            events: Some(vec!["mention".into()]),
            debounce_secs: 60,
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert!(matches!(
        watchers.poll_once("mention-no-search").await,
        PollOutcome::Initialized { .. }
    ));
    let failed = watchers.poll_once("mention-no-search").await;
    assert!(
        matches!(failed, PollOutcome::Failed(ref msg) if msg.contains("slack_search_public_and_private")),
        "{failed:?}"
    );

    server_handle.abort();
}

#[tokio::test]
async fn slack_mcp_poll_monitors_all_accessible_channels_respecting_limits_dedupe_and_cursors() {
    static CLOCK: AtomicI64 = AtomicI64::new(1_799_100_000_000);
    fn clock() -> i64 {
        CLOCK.load(Ordering::SeqCst)
    }
    CLOCK.store(1_799_100_000_000, Ordering::SeqCst);

    let dir = tempfile::tempdir().unwrap();
    let mock = MockMcpState::new("U08S4ATG0DT");
    *mock.public_private_channels_md.lock().unwrap() = "\
## My Channels (showing 4)

### #general
- **ID:** C04BJFW1K24
- **Type:** Public Channel
- **Archived:** No

### #comsec-shield
- **ID:** C0C9XKG44CX
- **Type:** Private Channel
- **Archived:** No

### #old-archived
- **ID:** C0ARCH0001
- **Type:** Public Channel
- **Archived:** Yes

### DM with Alice
- **ID:** D0ALICE001
- **Type:** Direct Message
- **Archived:** No
"
    .to_owned();

    let (gateway_url, server_handle) = start_mock_mcp(mock.clone()).await;
    let (hub, watchers) = setup_with_clock(dir.path(), clock);

    publish_connector(
        &hub,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("team-slack", true, true),
    );

    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "team-all".into(),
            name: "Team Slack".into(),
            enabled: true,
            source: WatcherSource::Slack,
            connector: "team-slack".into(),
            filter: String::new(),
            events: Some(vec!["dm".into(), "channel_messages".into()]),
            channels: Some(Vec::new()),
            debounce_secs: 60,
            poll_secs: None, // defaults to 30s
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert_eq!(hub.snapshot().connectors.watchers[0].poll_secs, 30);

    assert_eq!(
        watchers.poll_once("team-all").await,
        PollOutcome::Initialized {
            owner_user_id: Some("U08S4ATG0DT".into()),
            cursor_ts: "1799100000.000000".into(),
        }
    );

    CLOCK.store(1_799_100_030_000, Ordering::SeqCst);
    *mock.dm_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 2
Channel: DM (ID: D0DM00001)
From: Parag (ID: U091RBGQRSL)
Message_ts: 1799100005.000001
Text:
> dm check

---

### Result 2 of 2
Channel: DM (ID: D0DM00001)
From: Fernando (ID: U08S4ATG0DT)
Message_ts: 1799100006.000001
Text:
> owner dm ignored

---
"
    .to_owned();

    let mut histories = std::collections::HashMap::new();
    histories.insert(
        "C04BJFW1K24".to_owned(),
        "\
Channel: #general (C04BJFW1K24)

=== Message from Farbod <farbod@example.com> (U04B7E41QV7) at 2026-12-26 10:00:10 CST ===
Message TS: 1799100010.000001
> public channel update

=== Message from AlertBot (B0BOT9999, bot) at 2026-12-26 10:00:11 CST ===
Message TS: 1799100011.000001
> bot message ignored
"
        .to_owned(),
    );
    histories.insert(
        "C0C9XKG44CX".to_owned(),
        "\
Channel: #comsec-shield (C0C9XKG44CX)

=== Message from Fernando <fernando@example.com> (U08S4ATG0DT) at 2026-12-26 10:00:15 CST ===
Message TS: 1799100015.000001
> owner message in private channel
"
        .to_owned(),
    );
    histories.insert(
        "C0ARCH0001".to_owned(),
        "\
Channel: #old-archived (C0ARCH0001)

=== Message from Farbod (U04B7E41QV7) at 2026-12-26 10:00:16 CST ===
Message TS: 1799100016.000001
> archived channel must never be read
"
        .to_owned(),
    );
    *mock.channel_histories_by_id.lock().unwrap() = histories;
    mock.read_channel_ids_seen.lock().unwrap().clear();
    mock.search_filters_seen.lock().unwrap().clear();

    assert_eq!(
        watchers.poll_once("team-all").await,
        PollOutcome::Polled {
            emitted: 3,
            skipped_duplicates: 0,
            cursor_ts: "1799100015.000001".into(),
        }
    );

    // Only non-archived public and private channels were read (never archived or DM).
    let read_ids = mock.read_channel_ids_seen.lock().unwrap().clone();
    assert_eq!(read_ids, vec!["C04BJFW1K24", "C0C9XKG44CX"]);
    // Only the DM search ran; no mention search ran since `mention` was not enabled.
    assert_eq!(mock.search_filters_seen.lock().unwrap().len(), 1);

    let (_updated, _) = watchers
        .flush_with("team-all", |_w, batch| {
            assert_eq!(batch.len(), 3);
            assert_eq!(batch[0]["event"]["channel"], "D0DM00001");
            assert_eq!(batch[0]["event"]["text"], "dm check");
            assert_eq!(batch[1]["event"]["channel"], "C04BJFW1K24");
            assert_eq!(batch[1]["event"]["channel_name"], "#general");
            assert_eq!(batch[1]["event"]["text"], "public channel update");
            assert_eq!(batch[2]["event"]["channel"], "C0C9XKG44CX");
            assert_eq!(batch[2]["event"]["channel_name"], "#comsec-shield");
            assert_eq!(batch[2]["event"]["user"], "U08S4ATG0DT");
            assert_eq!(
                batch[2]["event"]["text"],
                "owner message in private channel"
            );
            Ok(TriageDecision {
                actionable: false,
                summary: "Triaged all-channels batch".into(),
                project: None,
                ..TriageDecision::default()
            })
        })
        .await
        .unwrap();

    // Repeat poll skips all 3 already-seen messages cleanly.
    assert_eq!(
        watchers.poll_once("team-all").await,
        PollOutcome::Polled {
            emitted: 0,
            skipped_duplicates: 3,
            cursor_ts: "1799100015.000001".into(),
        }
    );

    // Cursor survives daemon restart: only newly arrived channel message is emitted.
    drop(watchers);
    drop(hub);
    CLOCK.store(1_799_100_060_000, Ordering::SeqCst);
    mock.channel_histories_by_id.lock().unwrap().insert(
        "C04BJFW1K24".to_owned(),
        "\
Channel: #general (C04BJFW1K24)

=== Message from Farbod (U04B7E41QV7) at 2026-12-26 10:00:10 CST ===
Message TS: 1799100010.000001
> public channel update

=== Message from Parag (U091RBGQRSL) at 2026-12-26 10:00:45 CST ===
Message TS: 1799100045.000001
> new message after restart
"
        .to_owned(),
    );

    let (hub2, watchers2) = setup_with_clock(dir.path(), clock);
    watchers2.load().unwrap();
    publish_connector(
        &hub2,
        &gateway_url,
        GatewayStatus::Ready,
        slack_server("team-slack", true, true),
    );
    assert_eq!(
        watchers2.poll_once("team-all").await,
        PollOutcome::Polled {
            emitted: 1,
            skipped_duplicates: 3,
            cursor_ts: "1799100045.000001".into(),
        }
    );

    // Respects MAX_MONITORED_CHANNELS (20) cap when workspace has more than 20 accessible channels.
    let mut many_md = String::from("## My Channels (showing 22)\n\n");
    let mut many_hist = std::collections::HashMap::new();
    for idx in 1..=22u32 {
        let id = format!("C0MANY{idx:04}");
        many_md.push_str(&format!(
            "### #chan-{idx}\n- **ID:** {id}\n- **Type:** Public Channel\n- **Archived:** No\n\n"
        ));
        many_hist.insert(id, String::new());
    }
    *mock.public_private_channels_md.lock().unwrap() = many_md;
    *mock.channel_histories_by_id.lock().unwrap() = many_hist;
    mock.read_channel_ids_seen.lock().unwrap().clear();

    assert_eq!(
        watchers2.poll_once("team-all").await,
        PollOutcome::Polled {
            emitted: 0,
            skipped_duplicates: 1, // DM from earlier still in dm_results_md
            cursor_ts: "1799100045.000001".into(),
        }
    );
    assert_eq!(
        mock.read_channel_ids_seen.lock().unwrap().len(),
        20,
        "all-accessible channel polling must respect MAX_MONITORED_CHANNELS"
    );

    // Multi-page `slack_list_user_channels` pagination + cross-page dedupe.
    *mock.public_private_channels_pages.lock().unwrap() = vec![
        (
            "\
## My Channels (page 1)

### #page-one
- **ID:** C0PAGE0001
- **Type:** Public Channel
- **Archived:** No
"
            .to_owned(),
            Some("1".to_owned()),
        ),
        (
            "\
## My Channels (page 2)

### #page-one-dup
- **ID:** C0PAGE0001
- **Type:** Public Channel
- **Archived:** No

### #page-two
- **ID:** C0PAGE0002
- **Type:** Private Channel
- **Archived:** No
"
            .to_owned(),
            None,
        ),
    ];
    let mut paged_hist = std::collections::HashMap::new();
    paged_hist.insert("C0PAGE0001".to_owned(), String::new());
    paged_hist.insert(
        "C0PAGE0002".to_owned(),
        "\
Channel: #page-two (C0PAGE0002)

=== Message from Parag (U091RBGQRSL) at 2026-12-26 10:01:30 CST ===
Message TS: 1799100090.000001
> discovered on page two
"
        .to_owned(),
    );
    *mock.channel_histories_by_id.lock().unwrap() = paged_hist;
    mock.read_channel_ids_seen.lock().unwrap().clear();
    CLOCK.store(1_799_100_095_000, Ordering::SeqCst);
    assert_eq!(
        watchers2.poll_once("team-all").await,
        PollOutcome::Polled {
            emitted: 1,
            skipped_duplicates: 1,
            cursor_ts: "1799100090.000001".into(),
        }
    );
    assert_eq!(
        *mock.read_channel_ids_seen.lock().unwrap(),
        vec!["C0PAGE0001", "C0PAGE0002"],
        "pagination should discover page 2 and dedupe repeated channel IDs"
    );

    // Search fallback when `slack_read_channel` is disabled but `slack_list_user_channels` + search are enabled.
    mock.public_private_channels_pages.lock().unwrap().clear();
    *mock.public_private_channels_md.lock().unwrap() = "\
## My Channels (showing 1)

### #ops
- **ID:** C0OPS0001
- **Type:** Private Channel
- **Archived:** No
"
    .to_owned();
    *mock.channel_results_md.lock().unwrap() = "\
# Search Results for:

### Result 1 of 1
Channel: #ops (ID: C0OPS0001)
From: Parag (ID: U091RBGQRSL)
Message_ts: 1799100120.000001
Text:
> ops message via search fallback

---
"
    .to_owned();
    let mut no_read_server = slack_server("team-slack", true, true);
    for t in &mut no_read_server.tools {
        if t.name == "slack_read_channel" {
            t.enabled = false;
        }
    }
    publish_connector(&hub2, &gateway_url, GatewayStatus::Ready, no_read_server);
    mock.search_filters_seen.lock().unwrap().clear();
    CLOCK.store(1_799_100_125_000, Ordering::SeqCst);
    assert_eq!(
        watchers2.poll_once("team-all").await,
        PollOutcome::Polled {
            emitted: 1,
            skipped_duplicates: 1,
            cursor_ts: "1799100120.000001".into(),
        }
    );
    assert!(
        mock.search_filters_seen
            .lock()
            .unwrap()
            .iter()
            .any(|f| f.starts_with("in:<#C0OPS0001> after:")),
        "expected per-channel search fallback when slack_read_channel is disabled"
    );

    // Missing `slack_list_user_channels` fails cleanly with a clear error.
    let mut no_list_server = slack_server("team-slack", true, true);
    for t in &mut no_list_server.tools {
        if t.name == "slack_list_user_channels" {
            t.enabled = false;
        }
    }
    publish_connector(&hub2, &gateway_url, GatewayStatus::Ready, no_list_server);
    let missing_list = watchers2.poll_once("team-all").await;
    assert!(
        matches!(missing_list, PollOutcome::Failed(ref msg) if msg.contains("slack_list_user_channels")),
        "{missing_list:?}"
    );

    server_handle.abort();
}

#[tokio::test]
async fn watcher_sends_live_note_to_running_agent_and_routes_new_work_to_chief() {
    let world = World::new("resume,system").await;
    // Dispatch a real running agent in #shield working on ticket MED-412.
    let agent_id = world
        .dispatch("Revisar ticket MED-412 de Rubén sobre login\n!say En progreso.\n!wait")
        .await
        .id;
    world
        .until("running agent started", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == agent_id)?;
            a.messages
                .iter()
                .any(|m| {
                    m.sender == mh_protocol::agents::AgentMessageSender::Agent
                        && m.text.contains("En progreso.")
                })
                .then_some(())
        })
        .await;

    let watchers = Watchers(world.runtime.clone());
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "slack-medstone".into(),
            name: "Slack Medstone".into(),
            enabled: true,
            source: WatcherSource::Slack,
            provider: "anthropic".into(),
            effort: "low".into(),
            routing: WatcherRouting::DispatchToProject,
            target_project: Some("#shield".into()),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    // 1. Follow-up Slack message on MED-412: real triage session receives active running agent
    //    and returns high-confidence `update_agent`.
    let triage_reply = json!({
        "actionable": true,
        "route": "update_agent",
        "summary": "Rubén added auth stacktrace for MED-412",
        "project": "shield",
        "target_agent_id": agent_id,
        "confidence": "high",
        "ambiguous": false,
        "agent_note": "Rubén shared extra context on MED-412: check auth middleware."
    });
    std::fs::write(
        world.dir.path().join("fake").join("script"),
        format!("!say {triage_reply}\n"),
    )
    .unwrap();

    watchers.ingest(
        "slack-medstone",
        json!({
            "source": "mcp_poll",
            "event": {
                "type": "message",
                "channel": "C03RVKMPKPG",
                "channel_name": "#medstone-dev",
                "user": "U0RUBEN01",
                "user_name": "Rubén",
                "ts": "1798200150.000200",
                "thread_ts": "1798200100.000100",
                "text": "Sobre MED-412, aquí está el stacktrace del middleware de auth."
            }
        }),
    );

    let (updated, chief_alert) = watchers.flush("slack-medstone").await.unwrap();
    assert_eq!(updated.status, WatcherStatus::Escalated);
    assert_eq!(updated.routed_agent.as_deref(), Some(agent_id.as_str()));
    assert_eq!(updated.escalated_to.as_deref(), Some("shield"));
    assert!(
        chief_alert.is_none(),
        "matching active-agent follow-up must not wake Chief: {chief_alert:?}"
    );
    assert!(
        world.state().chat.messages.is_empty(),
        "Chief chat must remain empty when live note goes directly to running agent"
    );

    // Verify the triage prompt actually included the running agent's id, name, project, and task.
    let prompts = world.prompts();
    let triage_prompt = prompts
        .iter()
        .find(|p| p.contains("Active running agents (1):"))
        .expect("triage prompt should list active running agents");
    assert!(triage_prompt.contains(&agent_id), "{triage_prompt}");
    assert!(triage_prompt.contains("MED-412"), "{triage_prompt}");

    // Verify the running agent received the live note (steered directly like `mh send`).
    world
        .until("running agent received watcher live note", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == agent_id)?;
            a.messages
                .iter()
                .any(|m| {
                    m.text.contains("[Watcher · Slack Medstone]")
                        && m.text.contains("check auth middleware")
                        && m.text.contains("thread:1798200100.000100")
                })
                .then_some(())
        })
        .await;
    world
        .until("running agent provider session processed live note", |_| {
            world
                .prompts()
                .iter()
                .any(|p| {
                    p.contains("[Watcher · Slack Medstone]") && p.contains("check auth middleware")
                })
                .then_some(())
        })
        .await;

    // 2. Unrelated new work (Rubén asks to review a new ticket MED-500): must escalate to Chief
    //    with DispatchToProject directive instead of hijacking the existing agent.
    let new_work_reply = json!({
        "actionable": true,
        "route": "new_task",
        "summary": "Rubén requested review of new ticket MED-500",
        "project": "shield",
        "target_agent_id": null,
        "confidence": "low",
        "ambiguous": false
    });
    std::fs::write(
        world.dir.path().join("fake").join("script"),
        format!("!say {new_work_reply}\n"),
    )
    .unwrap();
    watchers.ingest(
        "slack-medstone",
        json!({
            "source": "mcp_poll",
            "event": {
                "type": "message",
                "channel": "C03RVKMPKPG",
                "channel_name": "#medstone-dev",
                "user": "U0RUBEN01",
                "user_name": "Rubén",
                "ts": "1798200300.000300",
                "text": "Porfa revisen el nuevo ticket MED-500 de facturación."
            }
        }),
    );

    let (updated2, alert2) = watchers.flush("slack-medstone").await.unwrap();
    assert_eq!(updated2.status, WatcherStatus::Escalated);
    assert_eq!(updated2.routed_agent, None);
    assert_eq!(updated2.escalated_to.as_deref(), Some("shield"));
    let alert_text = alert2.expect("new work must escalate to Chief");
    assert!(alert_text.contains("MED-500"), "{alert_text}");
    assert!(
        alert_text.contains("Dispatch an agent to #shield to handle this."),
        "{alert_text}"
    );
    assert_eq!(world.state().chat.messages.len(), 1);
    let agent_after = world
        .state()
        .agents
        .agents
        .into_iter()
        .find(|a| a.id == agent_id)
        .unwrap();
    assert!(
        !agent_after
            .messages
            .iter()
            .any(|m| m.text.contains("MED-500")),
        "new work must never be delivered as a live note to an unrelated running agent"
    );

    world.stop().await;
}

#[tokio::test]
async fn watcher_falls_back_to_chief_on_ambiguity_low_confidence_strong_ref_conflict_and_mixed_batch()
 {
    let world = World::new("resume,system").await;
    let agent_a = world
        .dispatch("Fix MED-101 checkout crash\n!until hold-a\n!say done a")
        .await
        .id;
    let agent_b = world
        .dispatch("Review MED-202 invoice export\n!until hold-b\n!say done b")
        .await
        .id;
    world
        .until("both agents running", |state| {
            let count = state
                .agents
                .agents
                .iter()
                .filter(|a| {
                    (a.id == agent_a || a.id == agent_b)
                        && matches!(
                            a.status,
                            mh_protocol::agents::Status::Planning
                                | mh_protocol::agents::Status::Running
                        )
                })
                .count();
            (count == 2).then_some(())
        })
        .await;

    let watchers = Watchers(world.runtime.clone());
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "slack-medstone".into(),
            name: "Slack Medstone".into(),
            enabled: true,
            source: WatcherSource::Slack,
            routing: WatcherRouting::DispatchToProject,
            target_project: Some("#shield".into()),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    // Case 1: Explicit ambiguity -> falls back to Chief.
    watchers.ingest(
        "slack-medstone",
        json!({ "event": { "text": "Oye, ¿ya quedó ese fix?" } }),
    );
    let (w1, alert1) = watchers
        .flush_with("slack-medstone", |_w, _b| {
            Ok(TriageDecision {
                actionable: true,
                summary: "Ambiguous follow-up question".into(),
                project: Some("shield".into()),
                route: Some(TriageRoute::UpdateAgent),
                target_agent_id: Some(agent_a.clone()),
                confidence: MatchConfidence::High,
                ambiguous: true,
                agent_note: Some("Should not be sent".into()),
            })
        })
        .await
        .unwrap();
    assert_eq!(w1.routed_agent, None);
    assert!(alert1.is_some());

    // Case 2: Medium confidence -> falls back to Chief.
    watchers.ingest(
        "slack-medstone",
        json!({ "event": { "text": "Revisa también los logs" } }),
    );
    let (w2, alert2) = watchers
        .flush_with("slack-medstone", |_w, _b| {
            Ok(TriageDecision {
                actionable: true,
                summary: "Uncertain match".into(),
                project: Some("shield".into()),
                route: Some(TriageRoute::UpdateAgent),
                target_agent_id: Some(agent_a.clone()),
                confidence: MatchConfidence::Medium,
                ambiguous: false,
                agent_note: Some("Should not be sent".into()),
            })
        })
        .await
        .unwrap();
    assert_eq!(w2.routed_agent, None);
    assert!(alert2.is_some());

    // Case 3: Strong-ref conflict (event mentions MED-202, LLM mistakenly picks agent_a on MED-101)
    // -> deterministic guard blocks misdelivery and falls back to Chief.
    watchers.ingest(
        "slack-medstone",
        json!({ "event": { "text": "Update on MED-202: add totals column" } }),
    );
    let (w3, alert3) = watchers
        .flush_with("slack-medstone", |_w, _b| {
            Ok(TriageDecision {
                actionable: true,
                summary: "Update on MED-202".into(),
                project: Some("shield".into()),
                route: Some(TriageRoute::UpdateAgent),
                target_agent_id: Some(agent_a.clone()),
                confidence: MatchConfidence::High,
                ambiguous: false,
                agent_note: Some("Wrongly routed MED-202 note".into()),
            })
        })
        .await
        .unwrap();
    assert_eq!(w3.routed_agent, None);
    assert!(alert3.is_some());

    // Case 4: Mixed debounced batch mentioning both MED-101 and MED-202 -> blocked as multi-candidate!
    watchers.ingest(
        "slack-medstone",
        json!({ "event": { "text": "Extra context on MED-101" } }),
    );
    watchers.ingest(
        "slack-medstone",
        json!({ "event": { "text": "Extra context on MED-202" } }),
    );
    let (w4, alert4) = watchers
        .flush_with("slack-medstone", |_w, _b| {
            Ok(TriageDecision {
                actionable: true,
                summary: "Mixed updates for MED-101 and MED-202".into(),
                project: Some("shield".into()),
                route: Some(TriageRoute::UpdateAgent),
                target_agent_id: Some(agent_a.clone()),
                confidence: MatchConfidence::High,
                ambiguous: false,
                agent_note: Some("Mixed note".into()),
            })
        })
        .await
        .unwrap();
    assert_eq!(w4.routed_agent, None);
    assert!(alert4.is_some());

    // Neither agent received any watcher live note across all 4 fallback cases.
    let state = world.state();
    for id in [&agent_a, &agent_b] {
        let a = state.agents.agents.iter().find(|a| &a.id == id).unwrap();
        assert!(
            !a.messages
                .iter()
                .any(|m| m.text.contains("[Watcher · Slack Medstone]")),
            "agent {id} must not receive ambiguous or conflicting watcher notes: {:?}",
            a.messages
        );
    }

    world.reach("hold-a");
    world.reach("hold-b");
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn watcher_refuses_gated_agent_race_and_respects_update_active_agents_toggle() {
    let world = World::new("resume,system").await;
    let agent_id = world
        .dispatch("Migrate MED-777 schema\n!say Working.\n!until hold-gate\n!say done")
        .await
        .id;
    world
        .until("agent running with worktree ready", |state| {
            state
                .agents
                .agents
                .iter()
                .find(|a| a.id == agent_id)
                .filter(|a| {
                    matches!(
                        a.status,
                        mh_protocol::agents::Status::Planning
                            | mh_protocol::agents::Status::Running
                    ) && a.messages.iter().any(|m| {
                        m.sender == mh_protocol::agents::AgentMessageSender::Agent
                            && m.text.contains("Working.")
                    })
                })
                .map(|_| ())
        })
        .await;

    let watchers = Watchers(world.runtime.clone());
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "slack-ops".into(),
            name: "Slack Ops".into(),
            enabled: true,
            source: WatcherSource::Slack,
            routing: WatcherRouting::NotifyChiefIfActionable,
            target_project: Some("#shield".into()),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    // Simulate race condition: agent was Running when candidates were snapshotted, then opens a
    // gate right before triage finishes. Atomic delivery check must refuse and preserve the gate!
    watchers.ingest(
        "slack-ops",
        json!({ "event": { "text": "Update on MED-777" } }),
    );
    let rt_clone = world.runtime.clone();
    let aid_clone = agent_id.clone();
    let (updated, alert) = watchers
        .flush_with("slack-ops", move |_w, _b| {
            let agents = mh_runtime::Agents(rt_clone);
            let fut = agents.handle_from(
                Sender::Agent(aid_clone.clone()),
                mh_protocol::agents::Command::OpenGate(Box::new(
                    mh_protocol::agents::GateRequest {
                        agent: aid_clone.clone(),
                        title: "Run migration".into(),
                        summary: "Needs approval".into(),
                        facts: Vec::new(),
                        paths: Vec::new(),
                    },
                )),
            );
            tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(fut))
                .unwrap();
            Ok(TriageDecision {
                actionable: true,
                summary: "Update on MED-777".into(),
                project: Some("shield".into()),
                route: Some(TriageRoute::UpdateAgent),
                target_agent_id: Some(aid_clone),
                confidence: MatchConfidence::High,
                ambiguous: false,
                agent_note: Some("Should never bypass gate".into()),
            })
        })
        .await
        .unwrap();

    assert_eq!(updated.routed_agent, None);
    assert!(alert.is_some(), "refused delivery must fall back to Chief");
    let gated = world
        .state()
        .agents
        .agents
        .into_iter()
        .find(|a| a.id == agent_id)
        .unwrap();
    assert_eq!(
        gated.status,
        mh_protocol::agents::Status::Gate,
        "open gate must stay intact"
    );
    assert!(
        !gated
            .messages
            .iter()
            .any(|m| m.text.contains("Should never bypass gate")),
        "gated agent must never receive watcher note"
    );

    // Disable `update_active_agents` and verify None preserves `false` (0.0.6 compat).
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "slack-ops".into(),
            name: "Slack Ops".into(),
            enabled: true,
            source: WatcherSource::Slack,
            update_active_agents: Some(false),
            target_project: Some("#shield".into()),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert!(!world.state().connectors.watchers[0].update_active_agents);

    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "slack-ops".into(),
            name: "Slack Ops".into(),
            enabled: true,
            source: WatcherSource::Slack,
            update_active_agents: None,
            target_project: Some("#shield".into()),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    assert!(
        !world.state().connectors.watchers[0].update_active_agents,
        "omitting update_active_agents must preserve stored false"
    );

    // With `update_active_agents: false`, even a running agent must NOT receive a live note,
    // and triage must fall back to Chief.
    let active_id = world
        .dispatch("Work on MED-888 checkout\n!say Active.\n!until hold-off\n!say done")
        .await
        .id;
    world
        .until("second agent running", |state| {
            state
                .agents
                .agents
                .iter()
                .find(|a| a.id == active_id)
                .is_some_and(|a| {
                    a.messages.iter().any(|m| {
                        m.sender == mh_protocol::agents::AgentMessageSender::Agent
                            && m.text.contains("Active.")
                    })
                })
                .then_some(())
        })
        .await;
    watchers.ingest(
        "slack-ops",
        json!({ "event": { "text": "Update on MED-888" } }),
    );
    let aid_off = active_id.clone();
    let (off_updated, off_alert) = watchers
        .flush_with("slack-ops", move |_w, _b| {
            Ok(TriageDecision {
                actionable: true,
                summary: "Update on MED-888".into(),
                project: Some("shield".into()),
                route: Some(TriageRoute::UpdateAgent),
                target_agent_id: Some(aid_off),
                confidence: MatchConfidence::High,
                ambiguous: false,
                agent_note: Some("Must not be delivered while disabled".into()),
            })
        })
        .await
        .unwrap();
    assert_eq!(off_updated.routed_agent, None);
    assert!(off_alert.is_some());
    assert!(
        !world
            .state()
            .agents
            .agents
            .iter()
            .find(|a| a.id == active_id)
            .unwrap()
            .messages
            .iter()
            .any(|m| m.text.contains("Must not be delivered while disabled"))
    );

    // Pausing a watcher mid-triage cancels delivery and escalation completely.
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "slack-ops".into(),
            name: "Slack Ops".into(),
            enabled: true,
            source: WatcherSource::Slack,
            update_active_agents: Some(true),
            target_project: Some("#shield".into()),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();
    world
        .until("chief settled before pause test", |state| {
            (!state.chat.chief_busy).then_some(())
        })
        .await;
    let chief_before_pause = world.state().chat.messages.len();
    watchers.ingest(
        "slack-ops",
        json!({ "event": { "text": "Update on MED-888 while pausing" } }),
    );
    let pause_rt = world.runtime.clone();
    let aid_pause = active_id.clone();
    let paused_res = watchers
        .flush_with("slack-ops", move |_w, _b| {
            let w = Watchers(pause_rt);
            tokio::task::block_in_place(|| {
                tokio::runtime::Handle::current().block_on(w.handle(Command::SetWatcherEnabled {
                    id: "slack-ops".into(),
                    enabled: false,
                }))
            })
            .unwrap();
            Ok(TriageDecision {
                actionable: true,
                summary: "Update while paused".into(),
                project: Some("shield".into()),
                route: Some(TriageRoute::UpdateAgent),
                target_agent_id: Some(aid_pause),
                confidence: MatchConfidence::High,
                ambiguous: false,
                agent_note: Some("Should never arrive after pause".into()),
            })
        })
        .await;
    assert!(paused_res.is_none());
    assert_eq!(world.state().chat.messages.len(), chief_before_pause);
    assert!(
        !world
            .state()
            .agents
            .agents
            .iter()
            .find(|a| a.id == active_id)
            .unwrap()
            .messages
            .iter()
            .any(|m| m.text.contains("Should never arrive after pause"))
    );

    world.reach("hold-off");
    world.reach("hold-gate");
    world.stop().await;
}

#[tokio::test]
async fn watcher_always_notify_chief_delivers_live_note_and_informs_chief_without_new_dispatch() {
    let world = World::new("resume,system").await;
    let agent_id = world
        .dispatch("Investigate MED-909 latency\n!say Working.\n!wait")
        .await
        .id;
    world
        .until("agent started", |state| {
            state
                .agents
                .agents
                .iter()
                .find(|a| a.id == agent_id)
                .is_some_and(|a| a.messages.iter().any(|m| m.text.contains("Working.")))
                .then_some(())
        })
        .await;

    let watchers = Watchers(world.runtime.clone());
    watchers
        .handle(Command::UpsertWatcher(Box::new(WatcherConfig {
            id: "ops-always".into(),
            name: "Ops Always".into(),
            enabled: true,
            source: WatcherSource::Slack,
            routing: WatcherRouting::AlwaysNotifyChief,
            target_project: Some("#shield".into()),
            ..WatcherConfig::default()
        })))
        .await
        .unwrap();

    watchers.ingest(
        "ops-always",
        json!({ "event": { "text": "MED-909 p99 now at 2.4s" } }),
    );
    let aid = agent_id.clone();
    let (updated, alert) = watchers
        .flush_with("ops-always", move |_w, _b| {
            Ok(TriageDecision {
                actionable: true,
                summary: "MED-909 latency metric updated".into(),
                project: Some("shield".into()),
                route: Some(TriageRoute::UpdateAgent),
                target_agent_id: Some(aid),
                confidence: MatchConfidence::High,
                ambiguous: false,
                agent_note: Some("p99 latency spiked to 2.4s on MED-909.".into()),
            })
        })
        .await
        .unwrap();

    assert_eq!(updated.routed_agent.as_deref(), Some(agent_id.as_str()));
    let alert_text = alert.expect("AlwaysNotifyChief must still notify Chief");
    assert!(
        alert_text.contains("Live update delivered to active agent")
            && alert_text.contains("no new dispatch needed"),
        "{alert_text}"
    );
    world
        .until("live note delivered to running agent", |state| {
            state
                .agents
                .agents
                .iter()
                .find(|a| a.id == agent_id)
                .is_some_and(|a| {
                    a.messages
                        .iter()
                        .any(|m| m.text.contains("p99 latency spiked to 2.4s"))
                })
                .then_some(())
        })
        .await;

    world.stop().await;
}
