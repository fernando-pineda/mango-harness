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
