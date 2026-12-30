mod payload;
mod registry;
mod relay;
mod texts;
mod watch;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use mh_core::{BoxFuture, Ctx, Domain, DomainError, Hub, now_ms};
use mh_i18n::{Lang, Text};
use mh_protocol::push::Command;
use mh_protocol::{Event, UnixMs, agents, settings};
use serde_json::{Value, json};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::sync::oneshot;
use tokio::task::{AbortHandle, JoinHandle, JoinSet};
use tokio::time::{Instant, timeout};

use registry::{Phone, Registry};
pub use relay::Relay;
use relay::Sent;
use watch::{GateKey, Notice, Watch, gate_key, is_gate_open};

const FAREWELL: Duration = Duration::from_secs(8);

#[derive(Default)]
struct LiveStatus {
    held_gates: BTreeSet<GateKey>,
    in_flight_gates: BTreeMap<GateKey, usize>,
}

struct InFlightGuard {
    gate: GateKey,
    live: Arc<Mutex<LiveStatus>>,
}

impl InFlightGuard {
    fn new(gate: GateKey, live: Arc<Mutex<LiveStatus>>) -> Self {
        {
            let mut status = live.lock().expect("no code panics with live push status");
            *status.in_flight_gates.entry(gate.clone()).or_insert(0) += 1;
        }
        Self { gate, live }
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        let mut status = self
            .live
            .lock()
            .expect("no code panics with live push status");
        if let Some(count) = status.in_flight_gates.get_mut(&self.gate) {
            if *count <= 1 {
                status.in_flight_gates.remove(&self.gate);
            } else {
                *count -= 1;
            }
        }
    }
}

pub struct Service {
    ctx: Ctx,
    relay: Option<Relay>,
    registry: Arc<Mutex<Option<Arc<Registry>>>>,
    watching: Mutex<Option<Watching>>,
    live: Arc<Mutex<LiveStatus>>,
}

struct Watching {
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

fn open_registry(
    slot: &Mutex<Option<Arc<Registry>>>,
    data_dir: &std::path::Path,
) -> io::Result<Arc<Registry>> {
    let mut open = slot.lock().expect("no code panics with it");
    if let Some(registry) = &*open {
        return Ok(registry.clone());
    }
    let file = data_dir.join("push.json");
    let registry = Arc::new(Registry::open(file)?);
    *open = Some(registry.clone());
    Ok(registry)
}

impl Service {
    pub fn new(ctx: Ctx, relay: Option<Relay>) -> Self {
        Self {
            ctx,
            relay,
            registry: Arc::default(),
            watching: Mutex::default(),
            live: Arc::default(),
        }
    }

    fn registry(&self) -> Result<Arc<Registry>, DomainError> {
        open_registry(&self.registry, &self.ctx.data_dir).map_err(|error| self.internal(&error))
    }

    fn is_paired(&self, device: &str) -> bool {
        let paired = self.ctx.hub.snapshot().settings.devices;
        paired.iter().any(|known| known.id == device)
    }

    fn invalid(&self, text: Text) -> DomainError {
        DomainError::Invalid(text.get(self.ctx.hub.lang()).into())
    }

    fn internal(&self, error: &io::Error) -> DomainError {
        tracing::error!(%error, "cannot save the phones to notify");
        DomainError::Internal(texts::NOT_SAVED.get(self.ctx.hub.lang()).into())
    }
}

impl Domain for Service {
    type Command = Command;

    fn handle(&self, command: Command) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            let registry = self.registry()?;
            match command {
                Command::Register {
                    device,
                    token,
                    environment,
                } => {
                    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(self.invalid(texts::BAD_TOKEN));
                    }
                    if !self.is_paired(&device) {
                        return Err(self.invalid(texts::NOT_PAIRED));
                    }
                    let phone = Phone { token, environment };
                    registry.register(device.clone(), phone).and_then(|()| {
                        if self.is_paired(&device) {
                            Ok(())
                        } else {
                            registry.forget(&device)
                        }
                    })
                }
                Command::Unregister { device } => registry.forget(&device),
            }
            .map_err(|error| self.internal(&error))
        })
    }

    fn start(&self) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            let registry = self.registry()?;
            let Some(relay) = self.relay.clone() else {
                tracing::info!("no push relay configured, phones get no notifications");
                return Ok(());
            };
            let events = self.ctx.hub.subscribe();
            let state = self.ctx.hub.snapshot();
            registry
                .keep_only(&state.settings.devices)
                .and_then(|()| registry.forget_closed_gates(&state))
                .map_err(|error| self.internal(&error))?;
            let clock = Clock::new();
            let watch = Watch::new(&state, &registry.told_gates(), clock.now());
            {
                let mut live = self.live.lock().expect("no code panics with it");
                live.held_gates = watch.held_gates();
            }
            let post = Post {
                clock,
                hub: self.ctx.hub.clone(),
                registry,
                relay,
                watch,
                sending: JoinSet::new(),
                in_flight: HashMap::new(),
                live: self.live.clone(),
            };
            let (stop, stopped) = oneshot::channel();
            let watching = Watching {
                stop,
                task: tokio::spawn(post.run(events, stopped)),
            };
            *self.watching.lock().expect("no code panics with it") = Some(watching);
            Ok(())
        })
    }

    fn routes(&self) -> Router {
        let mut routes = Router::new();
        if self.relay.is_some() {
            routes = routes.route("/v1/push", get(|| async { StatusCode::NO_CONTENT }));
        }
        let relay_configured = self.relay.is_some();
        let hub = self.ctx.hub.clone();
        let live = self.live.clone();
        let registry_slot = self.registry.clone();
        let data_dir = self.ctx.data_dir.clone();
        routes.route(
            "/v1/push/status",
            get(move || {
                let hub = hub.clone();
                let live = live.clone();
                let registry_slot = registry_slot.clone();
                let data_dir = data_dir.clone();
                async move {
                    let registry = match open_registry(&registry_slot, &data_dir) {
                        Ok(reg) => reg,
                        Err(error) => {
                            tracing::error!(?error, "cannot open push registry for status");
                            return (
                                StatusCode::INTERNAL_SERVER_ERROR,
                                Json(json!({ "error": "cannot read push registry" })),
                            );
                        }
                    };
                    let state = hub.snapshot();
                    let open_gates: BTreeSet<GateKey> =
                        state.agents.agents.iter().filter_map(gate_key).collect();
                    let devices = registry.device_summaries();
                    let told_gates = registry.told_gates();
                    let (held_gates, in_flight_gates) = {
                        let status = live.lock().expect("no code panics with live push status");
                        (
                            status.held_gates.clone(),
                            status
                                .in_flight_gates
                                .keys()
                                .cloned()
                                .collect::<BTreeSet<_>>(),
                        )
                    };
                    let devices: Vec<Value> = devices
                        .into_iter()
                        .map(|(id, environment)| json!({ "id": id, "environment": environment }))
                        .collect();
                    let notifying_bots: Vec<&str> = state
                        .agents
                        .bots()
                        .filter(|b| b.bot.as_ref().is_some_and(|c| c.notifications))
                        .map(|b| b.id.as_str())
                        .collect();
                    let muted_bots: Vec<&str> = state
                        .agents
                        .bots()
                        .filter(|b| b.bot.as_ref().is_some_and(|c| !c.notifications))
                        .map(|b| b.id.as_str())
                        .collect();
                    let notifying_groups: Vec<&str> = state
                        .agents
                        .bot_groups()
                        .filter(|g| g.notifications)
                        .map(|g| g.id.as_str())
                        .collect();
                    let muted_groups: Vec<&str> = state
                        .agents
                        .bot_groups()
                        .filter(|g| !g.notifications)
                        .map(|g| g.id.as_str())
                        .collect();
                    (
                        StatusCode::OK,
                        Json(json!({
                            "relay_configured": relay_configured,
                            "devices": devices,
                            "open_gates": open_gates,
                            "told_gates": told_gates,
                            "held_gates": held_gates,
                            "in_flight_gates": in_flight_gates,
                            "notifying_bots": notifying_bots,
                            "muted_bots": muted_bots,
                            "notifying_groups": notifying_groups,
                            "muted_groups": muted_groups,
                        })),
                    )
                }
            }),
        )
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let watching = self.watching.lock().expect("no code panics with it").take();
            if let Some(Watching { stop, mut task }) = watching {
                let _ = stop.send(());
                if timeout(FAREWELL, &mut task).await.is_err() {
                    tracing::warn!(
                        "some notifications were not delivered before the daemon stopped"
                    );
                    task.abort();
                }
            }
        })
    }
}

type Events = broadcast::Receiver<Arc<(u64, Event)>>;

struct Clock {
    started: Instant,
    at: UnixMs,
}

impl Clock {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            at: now_ms(),
        }
    }

    fn now(&self) -> UnixMs {
        self.at + self.started.elapsed().as_millis() as UnixMs
    }
}

struct Post {
    clock: Clock,
    hub: Arc<dyn Hub>,
    registry: Arc<Registry>,
    relay: Relay,
    watch: Watch,
    sending: JoinSet<()>,
    in_flight: HashMap<GateKey, Vec<AbortHandle>>,
    live: Arc<Mutex<LiveStatus>>,
}

impl Post {
    async fn run(mut self, mut events: Events, mut stopped: oneshot::Receiver<()>) {
        loop {
            self.sync_held();
            let wait = self
                .watch
                .next()
                .map(|at| (at - self.clock.now()).max(0) as u64);
            let notices = tokio::select! {
                event = events.recv() => match event {
                    Ok(event) => self.heard(&event.1),
                    Err(RecvError::Lagged(_)) => {
                        events = events.resubscribe();
                        self.missed_some()
                    }
                    Err(RecvError::Closed) => break,
                },
                () = tokio::time::sleep(Duration::from_millis(wait.unwrap_or(0))),
                    if wait.is_some() => self.watch.due(&self.hub.snapshot(), self.clock.now()),
                Some(_) = self.sending.join_next() => {
                    self.prune_finished_handles();
                    continue;
                }
                _ = &mut stopped => break,
            };
            self.tell(notices);
        }
        while let Ok(event) = events.try_recv() {
            let notices = self.heard(&event.1);
            self.tell(notices);
        }
        self.sync_held();
        while self.sending.join_next().await.is_some() {}
    }

    fn heard(&mut self, event: &Event) -> Vec<Notice> {
        match event {
            Event::Settings(settings::Event::DeviceRevoked { id }) => {
                self.log(self.registry.forget(id));
            }
            Event::Agents(agents::Event::AgentUpserted(agent)) => {
                let current = gate_key(agent);
                self.cancel_agent_gates(&agent.id, current.as_ref().map(|(_, g)| g.as_str()));
                self.log(
                    self.registry
                        .forget_agent_gates(&agent.id, current.as_ref().map(|(_, g)| g.as_str())),
                );
            }
            Event::Agents(agents::Event::AgentRemoved { id }) => {
                self.cancel_agent_gates(id, None);
                self.log(self.registry.forget_agent_gates(id, None));
            }
            _ => {}
        }
        let here = self.hub.owner_is_here();
        let hub = &self.hub;
        let notice = self
            .watch
            .event(event, here, self.clock.now(), || hub.snapshot());
        self.sync_held();
        notice.into_iter().collect()
    }

    fn missed_some(&mut self) -> Vec<Notice> {
        let state = self.hub.snapshot();
        let open: BTreeSet<GateKey> = state.agents.agents.iter().filter_map(gate_key).collect();
        self.cancel_closed_gates(&open);
        self.log(self.registry.keep_only(&state.settings.devices));
        self.log(self.registry.forget_closed_gates(&state));
        let notices = self
            .watch
            .catch_up(&state, self.hub.owner_is_here(), self.clock.now());
        self.sync_held();
        notices
    }

    fn tell(&mut self, notices: Vec<Notice>) {
        if notices.is_empty() {
            return;
        }
        let snapshot = self.hub.snapshot();
        let lang = Lang::from_code(&snapshot.settings.general.language);
        for notice in notices {
            let gate = notice.gate();
            if let Some(gate) = &gate {
                if !is_gate_open(&snapshot, gate) {
                    continue;
                }
                match self.registry.record_told(gate.clone()) {
                    Ok(false) => continue,
                    Ok(true) => {}
                    Err(error) => {
                        tracing::error!(%error, "cannot save the phones to notify");
                    }
                }
            }
            let push = Arc::new(Push {
                id: notice.id(),
                payload: payload::payload(&notice, &snapshot.settings, lang),
            });
            for phone in self.registry.phones().into_values() {
                let (relay, registry, hub) =
                    (self.relay.clone(), self.registry.clone(), self.hub.clone());
                let guard = gate
                    .as_ref()
                    .map(|key| InFlightGuard::new(key.clone(), self.live.clone()));
                let handle = self.sending.spawn(send(
                    relay,
                    registry,
                    hub,
                    phone,
                    push.clone(),
                    gate.clone(),
                    guard,
                ));
                if let Some(key) = &gate {
                    self.in_flight.entry(key.clone()).or_default().push(handle);
                }
            }
        }
    }

    fn cancel_gates_matching(&mut self, mut stale_pred: impl FnMut(&GateKey) -> bool) {
        let stale: Vec<GateKey> = self
            .in_flight
            .keys()
            .filter(|key| stale_pred(key))
            .cloned()
            .collect();
        for key in stale {
            if let Some(handles) = self.in_flight.remove(&key) {
                for handle in handles {
                    handle.abort();
                }
            }
        }
    }

    fn cancel_agent_gates(&mut self, agent: &str, keep: Option<&str>) {
        self.cancel_gates_matching(|(aid, gid)| aid == agent && keep != Some(gid.as_str()));
    }

    fn cancel_closed_gates(&mut self, open: &BTreeSet<GateKey>) {
        self.cancel_gates_matching(|key| !open.contains(key));
    }

    fn prune_finished_handles(&mut self) {
        self.in_flight.retain(|_, handles| {
            handles.retain(|handle| !handle.is_finished());
            !handles.is_empty()
        });
    }

    fn sync_held(&self) {
        let next = self.watch.held_gates();
        let mut live = self
            .live
            .lock()
            .expect("no code panics with live push status");
        if live.held_gates != next {
            live.held_gates = next;
        }
    }

    fn log(&self, saved: io::Result<()>) {
        if let Err(error) = saved {
            tracing::error!(%error, "cannot save the phones to notify");
        }
    }
}

struct Push {
    id: String,
    payload: Value,
}

async fn send(
    relay: Relay,
    registry: Arc<Registry>,
    hub: Arc<dyn Hub>,
    phone: Phone,
    push: Arc<Push>,
    gate: Option<GateKey>,
    _guard: Option<InFlightGuard>,
) {
    let mut pauses = relay.pauses.into_iter();
    loop {
        if let Some(key) = &gate
            && !is_gate_open(&hub.snapshot(), key)
        {
            tracing::debug!(agent = %key.0, gate = %key.1, "skipping push for resolved gate");
            return;
        }
        let (relay, phone, push) = (relay.clone(), phone.clone(), push.clone());
        let token = phone.token.clone();
        let sent = tokio::task::spawn_blocking(move || {
            relay.send(&push.id, &phone.token, phone.environment, &push.payload)
        })
        .await;
        match sent {
            Ok(Sent::Delivered) => return,
            Ok(Sent::DeadToken) => {
                tracing::info!("a phone no longer takes notifications");
                if let Err(error) = registry.forget_token(&token) {
                    tracing::error!(%error, "cannot save the phones to notify");
                }
                return;
            }
            Ok(Sent::Refused(status @ 400..500)) => {
                tracing::warn!(status, "the push relay refused a notification");
                return;
            }
            failed => {
                let Some(pause) = pauses.next() else {
                    tracing::warn!(?failed, "a notification was not delivered");
                    return;
                };
                tokio::time::sleep(pause).await;
            }
        }
    }
}
