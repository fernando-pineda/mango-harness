use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use mh_i18n::Lang;
use mh_protocol::envelope::ClientKind;
use mh_protocol::{AgentId, Event, UnixMs, WorkspaceState};
use tokio::sync::broadcast;

pub fn under_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => path.into(),
    }
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, thiserror::Error)]
pub enum DomainError {
    #[error("no existe {0}")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Internal(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presence {
    pub client_id: String,
    pub client: ClientKind,
    pub device: Option<String>,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sender {
    Owner,
    Agent(AgentId),
}

pub trait Hub: Send + Sync + 'static {
    fn emit(&self, event: Event);
    fn snapshot(&self) -> WorkspaceState;
    fn subscribe(&self) -> broadcast::Receiver<Arc<(u64, Event)>>;

    fn lang(&self) -> Lang {
        Lang::from_code(&self.snapshot().settings.general.language)
    }

    fn presence(&self) -> Vec<Presence> {
        Vec::new()
    }

    fn owner_is_here(&self) -> bool {
        self.presence().iter().any(|presence| presence.active)
    }

    fn issue_agent_token(&self, _agent: &str) -> Option<String> {
        None
    }

    fn revoke_agent_token(&self, _agent: &str) {}

    fn keeps_a_command(&self, _agent: &str, _alive: bool) {}
}

#[derive(Clone)]
pub struct Ctx {
    pub data_dir: PathBuf,
    pub hub: Arc<dyn Hub>,
}

pub trait Domain: Send + Sync + 'static {
    type Command: Send + 'static;

    fn handle(&self, command: Self::Command) -> BoxFuture<'_, Result<(), DomainError>>;

    fn handle_from(
        &self,
        _sender: Sender,
        command: Self::Command,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        self.handle(command)
    }

    fn start(&self) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }

    fn detach(&self) -> BoxFuture<'_, ()> {
        self.stop()
    }

    fn routes(&self) -> axum::Router {
        axum::Router::new()
    }
}

pub fn now_ms() -> UnixMs {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after 1970")
        .as_millis() as UnixMs
}
