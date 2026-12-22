mod browser;
mod browsers;
mod cdp;
mod error;
mod gate;
mod host;
mod keys;
mod layout;
mod mcp;
mod outline;
mod page;
mod process;
mod programs;
mod routes;
mod slack;
mod texts;
mod tools;
mod voxl;

use std::sync::{Arc, Mutex, Weak};

use mh_core::{BoxFuture, Ctx, Domain, DomainError};
use mh_protocol::browser::{Command, Controller, Event};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinSet;

use browsers::Browsers;
use programs::Programs;

const MCP_PATH: &str = "/v1/browser/{agent}/mcp";

pub struct Service {
    ctx: Ctx,
    browsers: Arc<Browsers>,
    watching: Mutex<JoinSet<()>>,
}

impl Service {
    pub fn new(ctx: Ctx) -> Self {
        Self {
            browsers: Arc::new(Browsers::new(ctx.clone())),
            ctx,
            watching: Mutex::default(),
        }
    }
}

impl Domain for Service {
    type Command = Command;

    fn handle(&self, command: Command) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            match command {
                Command::TakeControl { agent } => self.browsers.control(&agent, Controller::Owner),
                Command::ReleaseControl { agent } => {
                    self.browsers.control(&agent, Controller::Agent)
                }
                Command::Navigate { agent, action } => self.browsers.navigate(&agent, action).await,
                Command::Close { agent } => self.browsers.close(&agent).map(drop),
            }
            .map_err(|error| error.for_owner(self.ctx.hub.lang()))
        })
    }

    fn start(&self) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            for session in self.ctx.hub.snapshot().browser.sessions {
                self.browsers.emit(Event::SessionClosed {
                    agent: session.agent,
                });
            }
            let path = match Programs::find() {
                Ok(_) => Some(MCP_PATH.into()),
                Err(error) => {
                    tracing::warn!(%error, "agents have no browser on this machine");
                    None
                }
            };
            self.browsers.emit(Event::McpPublished { path });
            let events = self.ctx.hub.subscribe();
            let watch = close_with_agents(events, Arc::downgrade(&self.browsers));
            self.watching.lock().unwrap().spawn(watch);
            Ok(())
        })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let mut watching = std::mem::take(&mut *self.watching.lock().unwrap());
            watching.shutdown().await;
            self.browsers.stop().await;
        })
    }

    fn routes(&self) -> axum::Router {
        routes::router(self.browsers.clone())
    }
}

async fn close_with_agents(
    mut events: broadcast::Receiver<Arc<(u64, mh_protocol::Event)>>,
    browsers: Weak<Browsers>,
) {
    loop {
        match events.recv().await {
            Ok(event) => {
                let Some(browsers) = browsers.upgrade() else {
                    return;
                };
                if let mh_protocol::Event::Agents(mh_protocol::agents::Event::AgentRemoved { id }) =
                    &event.1
                    && let Ok(closing) = browsers.close(id)
                {
                    tracing::debug!(agent = id, task = %closing.id(), "closing a removed agent's browser");
                }
            }
            Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use mh_protocol::WorkspaceState;

    use super::*;

    struct Bus(broadcast::Sender<Arc<(u64, mh_protocol::Event)>>);

    impl mh_core::Hub for Bus {
        fn emit(&self, event: mh_protocol::Event) {
            let _ = self.0.send(Arc::new((0, event)));
        }

        fn snapshot(&self) -> WorkspaceState {
            WorkspaceState::default()
        }

        fn subscribe(&self) -> broadcast::Receiver<Arc<(u64, mh_protocol::Event)>> {
            self.0.subscribe()
        }
    }

    #[tokio::test]
    async fn a_stopped_service_holds_nothing_of_the_hub() {
        let events = broadcast::Sender::new(8);
        let hub = Arc::new(Bus(events.clone()));
        let service = Service::new(Ctx {
            data_dir: std::env::temp_dir(),
            hub: hub.clone(),
        });
        service.start().await.unwrap();
        assert_eq!(events.receiver_count(), 1);
        service.stop().await;
        assert_eq!(events.receiver_count(), 0);
        drop(service);
        assert_eq!(Arc::strong_count(&hub), 1);
    }

    #[tokio::test]
    async fn a_stopped_service_opens_nothing() {
        let service = Service::new(Ctx {
            data_dir: std::env::temp_dir(),
            hub: Arc::new(mh_store::Store::in_memory().unwrap()),
        });
        service.stop().await;
        let refused = service.browsers.open("nico").await.err().unwrap();
        assert_eq!(refused.to_string(), "the daemon is stopping");
    }

    #[tokio::test]
    async fn a_dropped_service_lets_go_of_the_hub() {
        let hub = Arc::new(mh_store::Store::in_memory().unwrap());
        let service = Service::new(Ctx {
            data_dir: std::env::temp_dir(),
            hub: hub.clone(),
        });
        service.start().await.unwrap();
        tokio::task::yield_now().await;
        service.stop().await;
        drop(service);
        assert_eq!(Arc::strong_count(&hub), 1);
    }
}
