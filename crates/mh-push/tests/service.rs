use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::vec::IntoIter;

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::post;
use mh_core::{Ctx, Domain, Hub, Presence};
use mh_protocol::agents::{self, Status};
use mh_protocol::chat;
use mh_protocol::envelope::ClientKind;
use mh_protocol::push::{Command, Environment};
use mh_protocol::settings::{self, Device};
use mh_protocol::{Event, WorkspaceState};
use mh_push::{Relay, Service};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, mpsc};
use tokio::time::Instant;
use tower::ServiceExt;

type Answers = (Mutex<IntoIter<StatusCode>>, mpsc::UnboundedSender<Value>);

struct Workspace {
    state: Mutex<WorkspaceState>,
    events: broadcast::Sender<Arc<(u64, Event)>>,
    here: Mutex<bool>,
}

impl Hub for Workspace {
    fn emit(&self, event: Event) {
        self.state.lock().unwrap().apply(&event);
        let _ = self.events.send(Arc::new((1, event)));
    }

    fn snapshot(&self) -> WorkspaceState {
        self.state.lock().unwrap().clone()
    }

    fn subscribe(&self) -> broadcast::Receiver<Arc<(u64, Event)>> {
        self.events.subscribe()
    }

    fn presence(&self) -> Vec<Presence> {
        vec![Presence {
            client_id: "desk".into(),
            client: ClientKind::Desktop,
            device: None,
            active: *self.here.lock().unwrap(),
        }]
    }
}

fn device(id: &str) -> Device {
    Device {
        id: id.into(),
        name: "iPhone".into(),
        paired_at: 1,
    }
}

fn workspace() -> Arc<Workspace> {
    let mut state = mh_fixtures::demo();
    state.settings.devices = vec![device("phone")];
    for agent in &mut state.agents.agents {
        if agent.status == Status::Gate {
            agent.status = Status::Running;
        }
    }
    Arc::new(Workspace {
        state: Mutex::new(state),
        events: broadcast::channel(16).0,
        here: Mutex::new(false),
    })
}

fn finish_a_reply(hub: &Workspace) {
    let reply = chat::Message {
        id: "m-1".into(),
        role: chat::Role::Chief,
        text: "Listo".into(),
        at: 1,
        routed: Vec::new(),
        reply_to: None,
        audio: None,
        error: None,
        attachments: Vec::new(),
    };
    for _ in 0..2 {
        hub.emit(Event::Chat(chat::Event::MessageUpserted(reply.clone())));
    }
}

fn ask_for_approval(hub: &Workspace) {
    let mut agent = hub.snapshot().agents.agents[0].clone();
    agent.status = Status::Gate;
    agent.inspector = Some(agents::Inspector::Gate(agents::Gate {
        id: "g-1".into(),
        title: "Aplicar la migración".into(),
        summary: String::new(),
        facts: Vec::new(),
        files: Vec::new(),
        requested_at: 1,
        diff_omitted: false,
    }));
    hub.emit(Event::Agents(agents::Event::AgentUpserted(Box::new(agent))));
}

async fn relay(answers: Vec<StatusCode>) -> (Relay, mpsc::UnboundedReceiver<Value>) {
    let (sender, received) = mpsc::unbounded_channel();
    let answers = Mutex::new(answers.into_iter());
    let router = Router::new()
        .route(
            "/v1/push",
            post(
                async move |State(state): State<Arc<Answers>>, headers: HeaderMap, body: String| {
                    assert_eq!(headers["authorization"], "Bearer secret");
                    let (answers, sender) = &*state;
                    sender.send(serde_json::from_str(&body).unwrap()).unwrap();
                    answers.lock().unwrap().next().unwrap()
                },
            ),
        )
        .with_state(Arc::new((answers, sender)));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    (
        Relay::new(url, "secret").with_pauses([Duration::ZERO; 2]),
        received,
    )
}

fn ctx(hub: &Arc<Workspace>, dir: &Path) -> Ctx {
    Ctx {
        data_dir: dir.into(),
        hub: hub.clone(),
    }
}

async fn started(hub: &Arc<Workspace>, dir: &Path, relay: Relay) -> Service {
    let service = Service::new(ctx(hub, dir), Some(relay));
    service.start().await.unwrap();
    service
}

fn register(device: &str, token: &str) -> Command {
    Command::Register {
        device: device.into(),
        token: token.into(),
        environment: Environment::Sandbox,
    }
}

async fn until(mut done: impl FnMut() -> bool) {
    let waiting = async {
        while !done() {
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), waiting)
        .await
        .expect("it never happened");
}

fn saved(dir: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join("push.json")).unwrap()).unwrap()
}

fn close_gate(hub: &Workspace, next_status: Status) {
    let mut agent = hub.snapshot().agents.agents[0].clone();
    agent.status = next_status;
    agent.inspector = None;
    hub.emit(Event::Agents(agents::Event::AgentUpserted(Box::new(agent))));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_gate_reaches_the_paired_phone() {
    let dir = tempfile::tempdir().unwrap();
    let hub = workspace();
    let (relay, mut received) = relay(vec![StatusCode::OK]).await;
    let service = started(&hub, dir.path(), relay).await;
    service.handle(register("phone", "aa11")).await.unwrap();
    ask_for_approval(&hub);
    let push = received.recv().await.unwrap();
    assert_eq!(push["token"], "aa11");
    assert_eq!(push["environment"], "sandbox");
    assert_eq!(push["payload"]["open"]["gate"], "g-1");
    assert_eq!(
        push["payload"]["aps"]["alert"]["body"],
        "Aplicar la migración"
    );
    service.stop().await;
}

#[tokio::test]
async fn only_a_daemon_with_a_relay_says_it_can_notify() {
    let dir = tempfile::tempdir().unwrap();
    let relay = Relay::new("http://127.0.0.1:1", "secret");
    for (relay, status) in [
        (Some(relay), StatusCode::NO_CONTENT),
        (None, StatusCode::NOT_FOUND),
    ] {
        let service = Service::new(ctx(&workspace(), dir.path()), relay);
        let request = Request::get("/v1/push").body(Body::empty()).unwrap();
        let answer = service.routes().oneshot(request).await.unwrap();
        assert_eq!(answer.status(), status);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_notification_on_its_way_is_delivered_before_the_daemon_stops() {
    let dir = tempfile::tempdir().unwrap();
    let hub = workspace();
    let (relay, mut received) = relay(vec![StatusCode::BAD_GATEWAY, StatusCode::OK]).await;
    let service = started(&hub, dir.path(), relay).await;
    service.handle(register("phone", "aa11")).await.unwrap();
    finish_a_reply(&hub);
    service.stop().await;
    let first = received.try_recv().unwrap();
    assert_eq!(first["payload"]["open"]["message"], "m-1");
    assert_eq!(received.try_recv().unwrap(), first);
    assert!(received.try_recv().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_told_while_the_owner_is_here() {
    let dir = tempfile::tempdir().unwrap();
    let hub = workspace();
    *hub.here.lock().unwrap() = true;
    let (relay, mut received) = relay(vec![]).await;
    let service = started(&hub, dir.path(), relay).await;
    service.handle(register("phone", "aa11")).await.unwrap();
    finish_a_reply(&hub);
    ask_for_approval(&hub);
    service.stop().await;
    assert!(received.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn a_gate_nobody_answers_for_a_minute_is_told_while_the_owner_is_here() {
    let dir = tempfile::tempdir().unwrap();
    let hub = workspace();
    *hub.here.lock().unwrap() = true;
    let (relay, mut received) = relay(vec![StatusCode::OK]).await;
    let service = started(&hub, dir.path(), relay).await;
    service.handle(register("phone", "aa11")).await.unwrap();
    let asked = Instant::now();
    ask_for_approval(&hub);
    let push = received.recv().await.unwrap();
    assert!(asked.elapsed() >= Duration::from_secs(60));
    assert_eq!(push["payload"]["open"]["gate"], "g-1");
    service.stop().await;
    assert_eq!(saved(dir.path())["told_gates"][0][1], "g-1");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_notification_is_not_repeated_and_keeps_the_phone() {
    let dir = tempfile::tempdir().unwrap();
    let hub = workspace();
    let (relay, mut received) = relay(vec![StatusCode::BAD_REQUEST]).await;
    let service = started(&hub, dir.path(), relay).await;
    service.handle(register("phone", "aa11")).await.unwrap();
    ask_for_approval(&hub);
    service.stop().await;
    received.try_recv().unwrap();
    assert!(received.try_recv().is_err());
    assert_eq!(saved(dir.path())["phones"]["phone"]["token"], "aa11");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_token_apple_calls_dead_is_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let hub = workspace();
    let (relay, mut received) = relay(vec![StatusCode::GONE]).await;
    let service = started(&hub, dir.path(), relay).await;
    service.handle(register("phone", "aa11")).await.unwrap();
    ask_for_approval(&hub);
    received.recv().await.unwrap();
    until(|| saved(dir.path())["phones"] == json!({})).await;
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revoked_phone_is_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let hub = workspace();
    let (relay, _received) = relay(vec![StatusCode::OK]).await;
    let service = started(&hub, dir.path(), relay).await;
    service.handle(register("phone", "aa11")).await.unwrap();
    assert!(saved(dir.path())["phones"]["phone"].is_object());
    hub.emit(Event::Settings(settings::Event::DeviceRevoked {
        id: "phone".into(),
    }));
    until(|| saved(dir.path())["phones"] == json!({})).await;
    service.stop().await;
}

#[tokio::test]
async fn only_a_paired_phone_with_a_real_token_registers() {
    let dir = tempfile::tempdir().unwrap();
    let service = Service::new(ctx(&workspace(), dir.path()), None);
    service.start().await.unwrap();
    assert!(service.handle(register("other", "aa11")).await.is_err());
    assert!(service.handle(register("phone", "../a")).await.is_err());
    assert!(service.handle(register("phone", "")).await.is_err());
    service.handle(register("phone", "aa11")).await.unwrap();
    let gone = Command::Unregister {
        device: "phone".into(),
    };
    service.handle(gone).await.unwrap();
    assert_eq!(saved(dir.path())["phones"], json!({}));
}

#[tokio::test(flavor = "multi_thread")]
async fn resolving_a_gate_cancels_pending_retries_and_cleans_push_json() {
    let dir = tempfile::tempdir().unwrap();
    let hub = workspace();
    let (relay, mut received) = relay(vec![StatusCode::BAD_GATEWAY, StatusCode::OK]).await;
    let relay = relay.with_pauses([Duration::from_millis(250), Duration::from_secs(5)]);
    let service = started(&hub, dir.path(), relay).await;
    service.handle(register("phone", "aa11")).await.unwrap();

    ask_for_approval(&hub);
    // First attempt hits BAD_GATEWAY; retry is paused for 250ms.
    let first = received.recv().await.unwrap();
    assert_eq!(first["payload"]["open"]["gate"], "g-1");

    // Resolve the gate before the retry pause elapses.
    close_gate(&hub, Status::Running);
    until(|| saved(dir.path())["told_gates"] == json!([])).await;

    // Wait past the first retry pause; no second attempt may ever be sent.
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(received.try_recv().is_err());
    service.stop().await;
}

#[tokio::test(start_paused = true)]
async fn resolving_a_held_gate_before_patience_never_notifies() {
    let dir = tempfile::tempdir().unwrap();
    let hub = workspace();
    *hub.here.lock().unwrap() = true;
    let (relay, mut received) = relay(vec![StatusCode::OK]).await;
    let service = started(&hub, dir.path(), relay).await;
    service.handle(register("phone", "aa11")).await.unwrap();

    ask_for_approval(&hub);
    tokio::time::sleep(Duration::from_secs(10)).await;
    close_gate(&hub, Status::Done);
    tokio::time::sleep(Duration::from_secs(70)).await;

    assert!(received.try_recv().is_err());
    assert_eq!(saved(dir.path())["told_gates"], json!([]));
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn push_status_endpoint_reports_state_without_leaking_tokens() {
    let dir = tempfile::tempdir().unwrap();
    let hub = workspace();
    let (relay, mut received) = relay(vec![StatusCode::OK]).await;
    let service = started(&hub, dir.path(), relay).await;
    service
        .handle(register("phone", "deadbeefcafebabe"))
        .await
        .unwrap();
    ask_for_approval(&hub);
    received.recv().await.unwrap();
    until(|| {
        saved(dir.path())["told_gates"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    })
    .await;

    let response = service
        .routes()
        .oneshot(Request::get("/v1/push/status").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 1024 * 64)
        .await
        .unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    assert!(!text.contains("deadbeefcafebabe"));
    let parsed: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed["relay_configured"], true);
    assert_eq!(parsed["devices"][0]["id"], "phone");
    assert_eq!(parsed["devices"][0]["environment"], "sandbox");
    assert_eq!(parsed["open_gates"][0][1], "g-1");
    assert_eq!(parsed["told_gates"][0][1], "g-1");

    close_gate(&hub, Status::Done);
    until(|| saved(dir.path())["told_gates"] == json!([])).await;
    let after = service
        .routes()
        .oneshot(Request::get("/v1/push/status").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let after_body = axum::body::to_bytes(after.into_body(), 1024 * 64)
        .await
        .unwrap();
    let after_json: Value = serde_json::from_slice(&after_body).unwrap();
    assert_eq!(after_json["open_gates"], json!([]));
    assert_eq!(after_json["told_gates"], json!([]));
    assert!(after_json["notifying_bots"].is_array());
    assert!(after_json["muted_bots"].is_array());
    assert!(after_json["notifying_groups"].is_array());
    assert!(after_json["muted_groups"].is_array());
    service.stop().await;
}

fn sample_bot(
    id: &str,
    name: &str,
    shape: &str,
    color: &str,
    notifications: bool,
) -> agents::Agent {
    agents::Agent {
        id: id.into(),
        name: name.into(),
        folder: "ops".into(),
        provider: "anthropic".into(),
        model: None,
        effort: None,
        task: "Ops".into(),
        status: Status::Running,
        started_at: 1,
        finished_at: None,
        progress: None,
        output: String::new(),
        answer: String::new(),
        approved: false,
        parent: None,
        avatar: agents::AgentAvatar {
            shape: shape.into(),
            color: color.into(),
            expression: None,
        },
        inspector: None,
        profile_id: None,
        group: None,
        activity: None,
        plan: Vec::new(),
        archived: false,
        recovered: false,
        messages: Vec::new(),
        total_messages: 0,
        has_more_messages: false,
        tool_count: 0,
        thinking_count: 0,
        activity_rev: 0,
        bot: Some(agents::BotConfig {
            role: "Operations".into(),
            expression: "worried".into(),
            notifications,
            ..agents::BotConfig::default()
        }),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn bot_direct_and_supervised_group_messages_notify_with_avatars_and_toggles() {
    let dir = tempfile::tempdir().unwrap();
    let hub = workspace();
    let ops = sample_bot("bot-ops", "Ops", "star", "#f29191", true);
    let luna = sample_bot("bot-luna", "Luna", "flower", "#b494f0", true);
    let designer = sample_bot("bot-design", "Designer", "petal", "#a3e0df", true);
    let muted = sample_bot("bot-quiet", "Quiet", "cloud", "#8fb3f5", false);
    let group = agents::Group {
        id: "grp-growth".into(),
        name: "Growth".into(),
        members: vec!["bot-luna".into(), "bot-design".into()],
        chief: Some("bot-luna".into()),
        rules: String::new(),
        project: Some("ops".into()),
        is_bot_group: true,
        notifications: true,
        pinned: false,
        created_at: 1,
        updated_at: 1,
        messages: Vec::new(),
        total_messages: 0,
        has_more_messages: false,
    };
    {
        let mut state = hub.state.lock().unwrap();
        state.settings.general.language = "en".into();
        state.agents.agents.push(ops.clone());
        state.agents.agents.push(luna.clone());
        state.agents.agents.push(designer.clone());
        state.agents.agents.push(muted.clone());
        state.agents.groups.push(group);
    }

    let (relay, mut received) = relay(vec![StatusCode::OK, StatusCode::OK]).await;
    let service = started(&hub, dir.path(), relay).await;
    service.handle(register("phone", "aa11")).await.unwrap();

    // Direct bot message streams and settles -> notifies with full bot avatar and "needs you" title.
    hub.emit(Event::Agents(agents::Event::AgentMessageUpserted {
        agent: "bot-ops".into(),
        message: Box::new(agents::AgentMessage {
            id: "am-1".into(),
            sender: agents::AgentMessageSender::Agent,
            text: "Pay Olmo Paper $4,820?".into(),
            at: 2,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            agent_completion: None,
            reply_to: None,
        }),
    }));
    let mut ops_done = ops.clone();
    ops_done.status = Status::Done;
    hub.emit(Event::Agents(agents::Event::AgentUpserted(Box::new(
        ops_done,
    ))));

    let first = received.recv().await.unwrap();
    assert_eq!(first["payload"]["aps"]["alert"]["title"], "Ops needs you");
    assert_eq!(
        first["payload"]["aps"]["alert"]["body"],
        "Pay Olmo Paper $4,820?"
    );
    assert_eq!(first["payload"]["open"]["bot"], "bot-ops");
    assert_eq!(first["payload"]["sender"]["bot"]["shape"], "star");
    assert_eq!(first["payload"]["sender"]["bot"]["color"], "#f29191");
    assert_eq!(first["payload"]["sender"]["bot"]["expression"], "worried");

    // Muted bot does not notify.
    hub.emit(Event::Agents(agents::Event::AgentMessageUpserted {
        agent: "bot-quiet".into(),
        message: Box::new(agents::AgentMessage {
            id: "am-q1".into(),
            sender: agents::AgentMessageSender::Agent,
            text: "Should be silent".into(),
            at: 3,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            agent_completion: None,
            reply_to: None,
        }),
    }));
    let mut quiet_done = muted.clone();
    quiet_done.status = Status::Done;
    hub.emit(Event::Agents(agents::Event::AgentUpserted(Box::new(
        quiet_done,
    ))));

    // Supervised group: internal @Designer handoff and non-supervisor reply are suppressed.
    hub.emit(Event::Agents(agents::Event::GroupMessageUpserted {
        group: "grp-growth".into(),
        message: Box::new(agents::GroupMessage {
            id: "gm-1".into(),
            sender: agents::GroupSender::Agent {
                id: luna.id.clone(),
                name: luna.name.clone(),
                folder: luna.folder.clone(),
                avatar: luna.avatar.clone(),
            },
            text: "@Designer prepare the PDF brief".into(),
            at: 4,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            reply_to: None,
        }),
    }));
    hub.emit(Event::Agents(agents::Event::GroupMessageUpserted {
        group: "grp-growth".into(),
        message: Box::new(agents::GroupMessage {
            id: "gm-2".into(),
            sender: agents::GroupSender::Agent {
                id: designer.id.clone(),
                name: designer.name.clone(),
                folder: designer.folder.clone(),
                avatar: designer.avatar.clone(),
            },
            text: "Draft uploaded".into(),
            at: 5,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            reply_to: None,
        }),
    }));

    // Supervisor announces brief ready -> single group push (and no duplicate direct push on settle).
    hub.emit(Event::Agents(agents::Event::AgentMessageUpserted {
        agent: "bot-luna".into(),
        message: Box::new(agents::AgentMessage {
            id: "am-l1".into(),
            sender: agents::AgentMessageSender::Agent,
            text: "The PDF brief is ready for review".into(),
            at: 6,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            agent_completion: None,
            reply_to: None,
        }),
    }));
    hub.emit(Event::Agents(agents::Event::GroupMessageUpserted {
        group: "grp-growth".into(),
        message: Box::new(agents::GroupMessage {
            id: "gm-3".into(),
            sender: agents::GroupSender::Agent {
                id: luna.id.clone(),
                name: luna.name.clone(),
                folder: luna.folder.clone(),
                avatar: luna.avatar.clone(),
            },
            text: "The PDF brief is ready for review".into(),
            at: 6,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            reply_to: None,
        }),
    }));
    let mut luna_done = luna.clone();
    luna_done.status = Status::Done;
    hub.emit(Event::Agents(agents::Event::AgentUpserted(Box::new(
        luna_done,
    ))));

    let second = received.recv().await.unwrap();
    assert_eq!(second["payload"]["aps"]["alert"]["title"], "Luna needs you");
    assert_eq!(
        second["payload"]["aps"]["alert"]["body"],
        "Growth · The PDF brief is ready for review"
    );
    assert_eq!(second["payload"]["open"]["bot_group"], "grp-growth");
    assert_eq!(second["payload"]["sender"]["bot"]["group"], "grp-growth");
    assert_eq!(second["payload"]["sender"]["bot"]["group_name"], "Growth");
    assert_eq!(second["payload"]["sender"]["bot"]["shape"], "flower");

    // Status endpoint reflects notifying vs muted bots and groups.
    let status = service
        .routes()
        .oneshot(Request::get("/v1/push/status").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status_body = axum::body::to_bytes(status.into_body(), 1024 * 64)
        .await
        .unwrap();
    let status_json: Value = serde_json::from_slice(&status_body).unwrap();
    assert!(
        status_json["notifying_bots"]
            .as_array()
            .unwrap()
            .contains(&json!("bot-ops"))
    );
    assert!(
        status_json["muted_bots"]
            .as_array()
            .unwrap()
            .contains(&json!("bot-quiet"))
    );
    assert!(
        status_json["notifying_groups"]
            .as_array()
            .unwrap()
            .contains(&json!("grp-growth"))
    );

    service.stop().await;
    assert!(received.try_recv().is_err());
}
