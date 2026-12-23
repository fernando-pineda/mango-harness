use std::sync::Arc;

use mh_core::Ctx;
use serde_json::Value;
use tokio::sync::{Notify, watch};

use crate::error::{ProviderError, because};
use crate::host::{Host, Options, Pass};
use crate::rules::Permissions;
use crate::session::{Session, Setup, Step, Wish, scratch, text_block};
use crate::unique;

pub struct OneShots(Arc<Host>);

pub struct OneShot {
    _pass: Pass,
    session: Session,
    host: Arc<Host>,
}

impl OneShots {
    pub fn new(ctx: Ctx, options: Options) -> Self {
        Self(Arc::new(Host::new(ctx, options)))
    }

    pub fn spawn(&self, work: impl Future<Output = ()> + Send + 'static) {
        self.0.spawn(work);
    }

    pub async fn stop(&self) {
        self.0.stop().await;
    }

    pub(crate) fn on(host: Arc<Host>) -> Self {
        Self(host)
    }

    pub async fn open_light(&self, provider: &str, model: &str) -> Result<OneShot, ProviderError> {
        self.open(provider, Wish::Light(model)).await
    }

    pub(crate) async fn open(
        &self,
        provider: &str,
        model: Wish<'_>,
    ) -> Result<OneShot, ProviderError> {
        let host = &self.0;
        let cwd =
            scratch(&host.ctx.data_dir, "scratch").map_err(because(ProviderError::NotSaved))?;
        let pass = host.pass(&unique("oneshot"))?;
        let own = host.default_model(provider);
        let launch = host.launch(provider, &own, &pass, cwd, Permissions::Deny);
        let session = Session::open(Setup {
            launch: launch.await?,
            system: "",
            model,
            effort: "",
            servers: Vec::new(),
            resume: None,
            limit: host.options.open_timeout,
        })
        .await?;
        Ok(OneShot {
            _pass: pass,
            session,
            host: host.clone(),
        })
    }
}

impl OneShot {
    pub fn model(&self) -> &str {
        self.session.model.as_deref().unwrap_or("")
    }

    pub(crate) fn session(&self) -> &Session {
        &self.session
    }

    pub(crate) fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    pub async fn ask(&mut self, text: &str) -> Result<String, ProviderError> {
        self.ask_blocks(vec![text_block(text)]).await
    }

    pub(crate) async fn ask_blocks(&mut self, blocks: Vec<Value>) -> Result<String, ProviderError> {
        let (_keep, mut stop) = watch::channel(0);
        let mut reply = String::new();
        let mut collect = |step: Step<'_>| {
            if let Step::Text { text, .. } = step {
                reply.push_str(text);
            }
        };
        let response = self.session.send(blocks)?;
        self.session
            .finish(
                Some(response),
                &self.host.options,
                &mut stop,
                None,
                &Notify::new(),
                &mut collect,
            )
            .await?;
        Ok(reply)
    }

    pub async fn close(self) {
        self.session.discard().await;
    }
}
