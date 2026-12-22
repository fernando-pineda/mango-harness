mod payload;
mod registry;
mod relay;
mod texts;
mod watch;

use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use mh_core::{BoxFuture, Ctx, Domain, DomainError, Hub, now_ms};
use mh_i18n::{Lang, Text};
use mh_protocol::push::Command;
use mh_protocol::{Event, UnixMs, settings};
use serde_json::Value;
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::sync::oneshot;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, timeout};

use registry::{Phone, Registry};
pub use relay::Relay;
use relay::Sent;
use watch::{Notice, Watch};

const FAREWELL: Duration = Duration::from_secs(8);

pub struct Service {
    ctx: Ctx,
    relay: Option<Relay>,
    registry: Mutex<Option<Arc<Registry>>>,
    watching: Mutex<Option<Watching>>,
}

struct Watching {
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl Service {
    pub fn new(ctx: Ctx, relay: Option<Relay>) -> Self {
        Self {
            ctx,
            relay,
            registry: Mutex::default(),
            watching: Mutex::default(),
        }
    }

    fn registry(&self) -> Result<Arc<Registry>, DomainError> {
        let mut open = self.registry.lock().expect("no code panics with it");
        if let Some(registry) = &*open {
            return Ok(registry.clone());
        }
        let file = self.ctx.data_dir.join("push.json");
        let registry = Arc::new(Registry::open(file).map_err(|error| self.internal(&error))?);
        *open = Some(registry.clone());
        Ok(registry)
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
            let post = Post {
                clock,
                hub: self.ctx.hub.clone(),
                registry,
                relay,
                watch,
                sending: JoinSet::new(),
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
        let routes = Router::new();
        if self.relay.is_none() {
            return routes;
        }
        routes.route("/v1/push", get(|| async { StatusCode::NO_CONTENT }))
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
}

impl Post {
    async fn run(mut self, mut events: Events, mut stopped: oneshot::Receiver<()>) {
        loop {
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
                Some(_) = self.sending.join_next() => continue,
                _ = &mut stopped => break,
            };
            self.tell(notices);
        }
        while let Ok(event) = events.try_recv() {
            let notices = self.heard(&event.1);
            self.tell(notices);
        }
        while self.sending.join_next().await.is_some() {}
    }

    fn heard(&mut self, event: &Event) -> Vec<Notice> {
        if let Event::Settings(settings::Event::DeviceRevoked { id }) = event {
            self.log(self.registry.forget(id));
        }
        let here = self.hub.owner_is_here();
        let notice = self.watch.event(event, here, self.clock.now());
        notice.into_iter().collect()
    }

    fn missed_some(&mut self) -> Vec<Notice> {
        let state = self.hub.snapshot();
        self.log(self.registry.keep_only(&state.settings.devices));
        self.watch
            .catch_up(&state, self.hub.owner_is_here(), self.clock.now())
    }

    fn tell(&mut self, notices: Vec<Notice>) {
        for notice in notices {
            let settings = self.hub.snapshot().settings;
            let lang = Lang::from_code(&settings.general.language);
            let push = Arc::new(Push {
                id: notice.id(),
                payload: payload::payload(&notice, &settings.chief, lang),
            });
            if let Some(gate) = notice.gate() {
                self.log(self.registry.told(gate));
            }
            for phone in self.registry.phones().into_values() {
                let (relay, registry) = (self.relay.clone(), self.registry.clone());
                self.sending
                    .spawn(send(relay, registry, phone, push.clone()));
            }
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

async fn send(relay: Relay, registry: Arc<Registry>, phone: Phone, push: Arc<Push>) {
    let mut pauses = relay.pauses.into_iter();
    loop {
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
