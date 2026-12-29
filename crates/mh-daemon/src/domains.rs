use std::sync::Arc;

use mh_core::{Ctx, Domain, DomainError, Sender};
use mh_protocol::Command;

pub struct Domains {
    chat: mh_runtime::Chat,
    agents: mh_runtime::Agents,
    providers: mh_runtime::Providers,
    watchers: mh_runtime::Watchers,
    learning: mh_curator::Service,
    connectors: mh_connectors::Service,
    browser: mh_browser::Service,
    settings: mh_store::Service,
    journeys: mh_journeys::Service,
    push: mh_push::Service,
}

impl Domains {
    pub fn new(
        ctx: &Ctx,
        connectors: mh_connectors::Options,
        runtime: mh_runtime::Options,
        relay: Option<mh_push::Relay>,
    ) -> Self {
        let reviews = runtime.clone();
        let runtime = Arc::new(mh_runtime::Runtime::with_options(ctx.clone(), runtime));
        let curator_runtime = runtime.clone();
        let bot_sink: mh_curator::BotCommandSink = Arc::new(move |cmd| {
            let rt = curator_runtime.clone();
            Box::pin(async move { mh_runtime::Agents(rt).handle_from(Sender::Owner, cmd).await })
        });
        Self {
            chat: mh_runtime::Chat(runtime.clone()),
            agents: mh_runtime::Agents(runtime.clone()),
            providers: mh_runtime::Providers(runtime.clone()),
            watchers: mh_runtime::Watchers(runtime),
            learning: mh_curator::Service::with_bot_sink(ctx.clone(), reviews, bot_sink),
            connectors: mh_connectors::Service::new(ctx.clone(), connectors),
            browser: mh_browser::Service::new(ctx.clone()),
            settings: mh_store::Service::new(ctx.clone()),
            journeys: mh_journeys::Service::new(ctx.clone()),
            push: mh_push::Service::new(ctx.clone(), relay),
        }
    }

    pub fn watcher_secret(&self, id: &str) -> Option<Option<String>> {
        self.watchers.secret_for(id)
    }

    pub fn ingest_watcher(
        &self,
        id: &str,
        payload: serde_json::Value,
    ) -> mh_runtime::IngestOutcome {
        self.watchers.ingest(id, payload)
    }

    pub fn routes(&self) -> axum::Router {
        axum::Router::new()
            .merge(self.chat.routes())
            .merge(self.agents.routes())
            .merge(self.providers.routes())
            .merge(self.learning.routes())
            .merge(self.connectors.routes())
            .merge(self.browser.routes())
            .merge(self.settings.routes())
            .merge(self.journeys.routes())
            .merge(self.push.routes())
    }

    pub async fn start(&self) {
        tokio::join!(
            start("settings", &self.settings),
            start("connectors", &self.connectors),
            start("watchers", &self.watchers),
            start("browser", &self.browser),
            start("providers", &self.providers),
            start("chat", &self.chat),
            start("agents", &self.agents),
            start("learning", &self.learning),
            start("journeys", &self.journeys),
            start("push", &self.push),
        );
    }

    pub async fn stop(&self) {
        tokio::join!(
            self.chat.stop(),
            self.agents.stop(),
            self.providers.stop(),
            self.learning.stop(),
            self.watchers.stop(),
            self.connectors.stop(),
            self.browser.stop(),
            self.settings.stop(),
            self.journeys.stop(),
            self.push.stop(),
        );
    }

    pub fn begin_detach(&self) {
        self.chat.begin_detach();
        self.connectors.begin_detach();
    }

    pub fn force_stop_sync(&self) {
        self.chat.force_stop_sync();
        self.connectors.force_stop_sync();
    }

    pub async fn detach(&self) {
        tokio::join!(
            self.chat.detach(),
            self.agents.detach(),
            self.providers.detach(),
            self.learning.detach(),
            self.watchers.detach(),
            self.connectors.detach(),
            self.browser.detach(),
            self.settings.detach(),
            self.journeys.detach(),
            self.push.detach(),
        );
    }

    pub async fn handle(&self, sender: Sender, command: Command) -> Result<(), DomainError> {
        match command {
            Command::Chat(c) => self.chat.handle_from(sender, c).await,
            Command::Agents(c) => self.agents.handle_from(sender, c).await,
            Command::Providers(c) => self.providers.handle_from(sender, c).await,
            Command::Learning(c) => self.learning.handle_from(sender, c).await,
            Command::Connectors(
                c @ (mh_protocol::connectors::Command::UpsertWatcher(_)
                | mh_protocol::connectors::Command::RemoveWatcher { .. }
                | mh_protocol::connectors::Command::SetWatcherEnabled { .. }),
            ) => self.watchers.handle_from(sender, c).await,
            Command::Connectors(c) => self.connectors.handle_from(sender, c).await,
            Command::Browser(c) => self.browser.handle_from(sender, c).await,
            Command::Settings(c) => self.settings.handle_from(sender, c).await,
            Command::Journeys(mh_protocol::journeys::Command::SendComments { journey }) => {
                self.agents.send_journey_comments(&sender, &journey).await
            }
            Command::Journeys(c) => self.journeys.handle_from(sender, c).await,
            Command::Push(c) => self.push.handle_from(sender, c).await,
        }
    }
}

async fn start(name: &str, domain: &impl Domain) {
    if let Err(error) = domain.start().await {
        tracing::error!(domain = name, %error, "domain did not start");
    }
}
