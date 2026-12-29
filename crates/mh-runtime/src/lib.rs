mod acp;
mod agents;
mod attachments;
mod chief;
mod claude;
mod context;
mod conversation;
mod error;
mod git;
mod host;
mod journeys;
mod names;
mod oneshot;
mod opencode;
mod providers;
mod routing;
mod rules;
pub mod scheduler;
mod session;
#[doc(hidden)]
pub mod sidecar;
mod slack;
mod texts;
mod thread;
mod usage;
mod watcher_poll;
mod watchers;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use mh_core::{BoxFuture, Ctx, Domain, DomainError, Sender};
use mh_i18n::Lang;
use mh_protocol::{UnixMs, providers as providers_protocol};

pub use agents::Told;
pub use context::{Line, SKILL, Speaker};
pub use error::{ProviderError, lang_of};
pub use host::Options;
pub use oneshot::{OneShot, OneShots};
pub use sidecar::{
    MH_SESSION_PROTOCOL, SessionSummary, kill_all_sidecars as stop_all_sessions,
    kill_sidecar_by_key as stop_session, list_sidecars as live_sessions,
};
pub use thread::transcript;
pub use watcher_poll::PollOutcome;
pub use watchers::{
    ActiveAgentCandidate, IngestOutcome, MatchConfidence, TriageDecision, TriageRoute, Watchers,
    matches_filter,
};

use host::Host;

pub const CHIEF: &str = "chief";

pub struct Runtime {
    host: Arc<Host>,
    chief: chief::Chief,
    agents: agents::Agents,
    providers: providers::Providers,
    watchers: watchers::WatchersState,
    journey_queue: Mutex<()>,
}

impl Runtime {
    pub fn new(ctx: Ctx) -> Self {
        Self::with_options(ctx, Options::default())
    }

    pub fn with_options(ctx: Ctx, options: Options) -> Self {
        let runtime = Self {
            host: Arc::new(Host::new(ctx, options)),
            chief: chief::Chief::default(),
            agents: agents::Agents::default(),
            providers: providers::Providers::default(),
            watchers: watchers::WatchersState::default(),
            journey_queue: Mutex::new(()),
        };
        runtime.replace_unknown_avatars();
        runtime
    }

    pub fn force_stop_sync(&self) {
        self.host.force_stop_sync();
    }
}

pub struct Chat(pub Arc<Runtime>);
pub struct Agents(pub Arc<Runtime>);
pub struct Providers(pub Arc<Runtime>);

impl Chat {
    pub fn begin_detach(&self) {
        self.0.host.begin_detach();
    }

    pub fn force_stop_sync(&self) {
        self.0.force_stop_sync();
    }
}

impl Agents {
    pub async fn send_journey_comments(
        &self,
        sender: &Sender,
        journey: &str,
    ) -> Result<(), DomainError> {
        let lang = lang_of(&*self.0.host.ctx.hub, sender);
        self.0
            .send_journey_comments(sender, journey)
            .map_err(|refused| refused.into_error(lang))
    }
}

impl Domain for Chat {
    type Command = mh_protocol::chat::Command;

    fn handle(&self, command: Self::Command) -> BoxFuture<'_, Result<(), DomainError>> {
        self.handle_from(Sender::Owner, command)
    }

    fn handle_from(
        &self,
        sender: Sender,
        command: Self::Command,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            let lang = lang_of(&*self.0.host.ctx.hub, &sender);
            let done = self.0.chat(&sender, command).await;
            done.map_err(|refused| refused.into_error(lang))
        })
    }

    fn start(&self) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async {
            let started = self.0.clone().start_chief().await;
            started.map_err(|refused| refused.into_error(Lang::En))
        })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.0.host.stop())
    }

    fn detach(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.0.host.detach())
    }

    fn routes(&self) -> axum::Router {
        attachments::routes(self.0.host.clone())
    }
}

impl Domain for Agents {
    type Command = mh_protocol::agents::Command;

    fn handle(&self, command: Self::Command) -> BoxFuture<'_, Result<(), DomainError>> {
        self.handle_from(Sender::Owner, command)
    }

    fn handle_from(
        &self,
        sender: Sender,
        command: Self::Command,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            let lang = lang_of(&*self.0.host.ctx.hub, &sender);
            let done = self.0.clone().agents(sender, command).await;
            done.map_err(|refused| refused.into_error(lang))
        })
    }

    fn start(&self) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async {
            self.0.clone().resume_agents().await;
            self.0.sweep_orphaned_sidecars();
            self.0.host.spawn(self.0.clone().deliver_comments());
            self.0.host.spawn(self.0.clone().run_scheduler());
            Ok(())
        })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.0.host.stop())
    }

    fn detach(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.0.host.detach())
    }

    fn routes(&self) -> axum::Router {
        agents::routes(self.0.host.ctx.data_dir.clone())
    }
}

impl Domain for Providers {
    type Command = providers_protocol::Command;

    fn handle(&self, command: Self::Command) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            match command {
                providers_protocol::Command::RefreshUsage => self.0.providers.refresh(),
                providers_protocol::Command::SyncRegistry => {
                    self.0
                        .sync_registry()
                        .await
                        .map_err(DomainError::Internal)?;
                }
                providers_protocol::Command::InstallRegistryProvider { id } => {
                    self.0
                        .manage_registry_provider(&id, false)
                        .await
                        .map_err(DomainError::Internal)?;
                }
                providers_protocol::Command::UpdateRegistryProvider { id } => {
                    self.0
                        .manage_registry_provider(&id, true)
                        .await
                        .map_err(DomainError::Internal)?;
                }
            }
            Ok(())
        })
    }

    fn start(&self) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async {
            let events = self.0.host.ctx.hub.subscribe();
            self.0.host.spawn(self.0.clone().watch_providers(events));
            Ok(())
        })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.0.host.stop())
    }

    fn detach(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.0.host.detach())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn now_ms() -> UnixMs {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as UnixMs)
}

pub(crate) fn random() -> u32 {
    getrandom::u32().unwrap_or_else(|_| now_ms() as u32)
}

pub(crate) fn unique(prefix: &str) -> String {
    format!("{prefix}-{:x}{:04x}", now_ms(), random() & 0xffff)
}
