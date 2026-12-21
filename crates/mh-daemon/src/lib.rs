mod auth;
mod config;
mod domains;
mod hub;
mod pairing;
mod sockets;
mod sync;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, anyhow};
use axum::Router;
use axum::routing::get;
use mh_core::{Ctx, Hub};
use mh_protocol::{Event, settings};
use mh_store::{Store, StoreError, Update};
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::task::{JoinHandle, JoinSet};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use auth::Caller;
pub use config::Config;
use domains::Domains;
use hub::DaemonHub;
use sockets::{Connection, CuttableListener, DeviceSockets};

const STEP_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) struct App {
    store: Arc<Store>,
    hub: Arc<DaemonHub>,
    codes: pairing::Codes,
    sockets: DeviceSockets,
    public_url: Option<String>,
    addrs: Vec<SocketAddr>,
    domains: Domains,
    token: String,
    build: String,
    stop: CancellationToken,
    tasks: TaskTracker,
    settled: Notify,
}

impl App {
    fn allows(&self, caller: &Caller) -> Result<bool, StoreError> {
        match caller {
            Caller::Owner => Ok(true),
            Caller::Device(device) => self.store.is_paired(device),
        }
    }
}

pub struct Daemon {
    addrs: Vec<SocketAddr>,
    hub: Arc<dyn Hub>,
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
        let addrs: Vec<SocketAddr> = listeners
            .iter()
            .map(TcpListener::local_addr)
            .collect::<Result<_, _>>()?;
        let hub = Arc::new(DaemonHub::new(store.clone()));

        let ctx = Ctx {
            data_dir: config.data_dir,
            hub: hub.clone(),
        };
        let stop = CancellationToken::new();
        let app = Arc::new(App {
            store,
            hub: hub.clone(),
            codes: pairing::Codes::default(),
            sockets: DeviceSockets::default(),
            public_url: config.public_url,
            addrs: addrs.clone(),
            domains: Domains::new(&ctx, config.connectors),
            token: config.token,
            build: config.build,
            stop: stop.clone(),
            tasks: TaskTracker::new(),
            settled: Notify::new(),
        });
        let router = router(&app);
        let done = tokio::spawn(async move { run(&app, listeners, router).await });
        Ok(Self {
            addrs,
            hub,
            stop,
            done,
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addrs[0]
    }

    pub fn addrs(&self) -> &[SocketAddr] {
        &self.addrs
    }

    pub fn hub(&self) -> Arc<dyn Hub> {
        self.hub.clone()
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
        .merge(
            Router::new()
                .route("/v1/pair", pairing::route())
                .with_state(app.clone()),
        )
}

async fn run(app: &Arc<App>, listeners: Vec<TcpListener>, router: Router) -> anyhow::Result<()> {
    let servers = TaskTracker::new();
    for listener in listeners {
        let router = router.clone();
        let server = axum::serve(
            CuttableListener(listener),
            router.into_make_service_with_connect_info::<Connection>(),
        )
        .with_graceful_shutdown(app.stop.clone().cancelled_owned());
        servers.spawn(async move { server.await });
    }
    servers.close();
    let starting = tokio::spawn({
        let app = app.clone();
        async move { app.domains.start().await }
    });

    let mut revocations = JoinSet::new();
    revocations.spawn({
        let app = app.clone();
        async move { cut_revoked_devices(&app).await }
    });

    let result = tokio::select! {
        () = app.stop.cancelled() => Ok(()),
        reason = app.store.failed() => Err(anyhow!("cannot persist the workspace: {reason}")),
        Some(ended) = revocations.join_next() => {
            Err(anyhow!("cannot watch for revoked devices: {ended:?}"))
        }
    };
    app.stop.cancel();
    starting.abort();
    let _ = starting.await;
    app.tasks.close();
    within("closing connections", async {
        servers.wait().await;
        app.tasks.wait().await;
    })
    .await;
    within("stopping domains", app.domains.stop()).await;
    revocations.shutdown().await;
    result?;
    app.store.checkpoint()?;
    Ok(())
}

async fn cut_revoked_devices(app: &App) -> StoreError {
    let mut follower = match app.store.follow(None) {
        Ok(follower) => follower,
        Err(error) => return error,
    };
    loop {
        match follower.next().await {
            Ok(Update::Snapshot { state, .. }) => app.sockets.keep_only(&state.settings.devices),
            Ok(Update::Event(event)) => {
                if let Event::Settings(settings::Event::DeviceRevoked { id }) = &event.1 {
                    app.sockets.cut(id);
                }
            }
            Err(error) => return error,
        }
    }
}

async fn within(step: &str, work: impl Future<Output = ()>) {
    if tokio::time::timeout(STEP_TIMEOUT, work).await.is_err() {
        tracing::warn!(step, "gave up waiting");
    }
}
