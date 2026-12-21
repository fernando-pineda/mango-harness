mod auth;
mod config;
mod domains;
mod sync;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, anyhow};
use axum::Router;
use axum::routing::get;
use axum::serve::ListenerExt;
use mh_core::Ctx;
use mh_store::Store;
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

pub use config::Config;
use domains::Domains;

const STEP_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) struct App {
    store: Arc<Store>,
    domains: Domains,
    token: String,
    build: String,
    stop: CancellationToken,
    tasks: TaskTracker,
    settled: Notify,
}

pub struct Daemon {
    addrs: Vec<SocketAddr>,
    stop: CancellationToken,
    done: JoinHandle<anyhow::Result<()>>,
}

impl Daemon {
    pub async fn start(config: Config) -> anyhow::Result<Self> {
        std::fs::create_dir_all(&config.data_dir)
            .with_context(|| format!("cannot create {}", config.data_dir.display()))?;
        let store = Arc::new(Store::open(&config.data_dir)?);
        let mut listeners = Vec::new();
        for addr in &config.bind {
            let listener = TcpListener::bind(addr)
                .await
                .with_context(|| format!("cannot listen on {addr}"))?;
            listeners.push(listener);
        }
        let addrs = listeners
            .iter()
            .map(TcpListener::local_addr)
            .collect::<Result<_, _>>()?;

        let ctx = Ctx {
            data_dir: config.data_dir,
            hub: store.clone(),
        };
        let stop = CancellationToken::new();
        let app = Arc::new(App {
            store,
            domains: Domains::new(&ctx),
            token: config.token,
            build: config.build,
            stop: stop.clone(),
            tasks: TaskTracker::new(),
            settled: Notify::new(),
        });
        let router = router(&app);
        let done = tokio::spawn(async move { run(&app, listeners, router).await });
        Ok(Self { addrs, stop, done })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addrs[0]
    }

    pub fn addrs(&self) -> &[SocketAddr] {
        &self.addrs
    }

    pub fn stopper(&self) -> CancellationToken {
        self.stop.clone()
    }

    pub async fn wait(self) -> anyhow::Result<()> {
        self.done.await?
    }

    pub async fn stop(self) -> anyhow::Result<()> {
        self.stop.cancel();
        self.wait().await
    }
}

fn router(app: &Arc<App>) -> Router {
    Router::new()
        .route("/v1/ws", get(sync::upgrade))
        .with_state(app.clone())
        .merge(app.domains.routes())
        .layer(axum::middleware::from_fn_with_state(
            app.clone(),
            auth::require_token,
        ))
}

async fn run(app: &Arc<App>, listeners: Vec<TcpListener>, router: Router) -> anyhow::Result<()> {
    let servers = TaskTracker::new();
    for listener in listeners {
        let listener = listener.tap_io(|tcp| {
            if let Err(error) = tcp.set_nodelay(true) {
                tracing::warn!(%error, "cannot disable Nagle's algorithm");
            }
        });
        let server = axum::serve(listener, router.clone())
            .with_graceful_shutdown(app.stop.clone().cancelled_owned());
        servers.spawn(async move { server.await });
    }
    servers.close();
    let starting = tokio::spawn({
        let app = app.clone();
        async move { app.domains.start().await }
    });

    let result = tokio::select! {
        () = app.stop.cancelled() => Ok(()),
        reason = app.store.failed() => Err(anyhow!("cannot persist the workspace: {reason}")),
    };
    app.stop.cancel();
    starting.abort();
    app.tasks.close();
    within("closing connections", async {
        servers.wait().await;
        app.tasks.wait().await;
    })
    .await;
    within("stopping domains", app.domains.stop()).await;
    result?;
    app.store.checkpoint()?;
    Ok(())
}

async fn within(step: &str, work: impl Future<Output = ()>) {
    if tokio::time::timeout(STEP_TIMEOUT, work).await.is_err() {
        tracing::warn!(step, "gave up waiting");
    }
}
