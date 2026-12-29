mod auth;
mod config;
mod domains;
mod fs_read;
mod history;
mod hub;
mod info;
mod pairing;
mod partial;
mod permissions;
mod sessions;
mod sockets;
mod sync;
mod texts;
mod update;
mod watchers;

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, anyhow};
use axum::routing::{get, post};
use axum::{Extension, Router};
use mh_core::{Ctx, Hub, Sender};
use mh_i18n::Lang;
use mh_protocol::{Event, settings};
use mh_store::{Store, StoreError, Update};
use mh_update::Releases;
use tokio::net::TcpListener;
use tokio::sync::{Mutex, Notify};
use tokio::task::{JoinHandle, JoinSet};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tower_http::services::ServeDir;

use auth::Caller;
pub use config::Config;
use domains::Domains;
use hub::DaemonHub;
use sockets::{Connection, CuttableListener};
pub use update::{UpdateConfig, Updater};

const STEP_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) struct App {
    store: Arc<Store>,
    hub: Arc<DaemonHub>,
    codes: pairing::Codes,
    public_url: Option<String>,
    addrs: Vec<SocketAddr>,
    data_dir: PathBuf,
    started_at: mh_protocol::UnixMs,
    domains: Domains,
    token: String,
    build: String,
    started: CancellationToken,
    stop: CancellationToken,
    detach: CancellationToken,
    restart: CancellationToken,
    restart_exe: Mutex<Option<PathBuf>>,
    tasks: TaskTracker,
    settled: Notify,
    settings_turn: Mutex<()>,
}

impl App {
    fn new(config: Config, store: Arc<Store>, addrs: Vec<SocketAddr>) -> Self {
        let grants_file = config.data_dir.join("agent-grants.json");
        let hub = Arc::new(DaemonHub::with_grants_file(store.clone(), grants_file));
        let data_dir = config.data_dir.clone();
        let ctx = Ctx {
            data_dir: config.data_dir,
            hub: hub.clone(),
        };
        let mut runtime = config.runtime;
        runtime.daemon = runtime.daemon.or_else(|| local_url(&addrs));
        Self {
            store,
            hub,
            codes: pairing::Codes::default(),
            public_url: config.public_url,
            addrs,
            data_dir,
            started_at: mh_core::now_ms(),
            domains: Domains::new(&ctx, config.connectors, runtime, config.push),
            token: config.token,
            build: config.build,
            started: CancellationToken::new(),
            stop: CancellationToken::new(),
            detach: CancellationToken::new(),
            restart: CancellationToken::new(),
            restart_exe: Mutex::new(None),
            tasks: TaskTracker::new(),
            settled: Notify::new(),
            settings_turn: Mutex::default(),
        }
    }

    fn lang(&self, sender: &Sender) -> Lang {
        match sender {
            Sender::Owner => self.hub.lang(),
            Sender::Agent(_) => Lang::En,
        }
    }

    fn allows(&self, caller: &Caller) -> Result<bool, StoreError> {
        match caller {
            Caller::Owner => Ok(true),
            Caller::Device(device) => self.store.is_paired(device),
            Caller::Agent { id, grant } => Ok(self.hub.is_granted(id, *grant)),
        }
    }
}

fn local_url(addrs: &[SocketAddr]) -> Option<String> {
    let mut addr = *addrs.first()?;
    if addr.ip().is_unspecified() {
        addr.set_ip(match addr {
            SocketAddr::V4(_) => Ipv4Addr::LOCALHOST.into(),
            SocketAddr::V6(_) => Ipv6Addr::LOCALHOST.into(),
        });
    }
    Some(format!("http://{addr}"))
}

#[cfg(test)]
impl App {
    fn for_test(dir: &Path) -> Arc<Self> {
        let config = Config {
            bind: Vec::new(),
            public_url: None,
            data_dir: dir.into(),
            token: "owner".into(),
            build: "test".into(),
            connectors: mh_connectors::Options::from_env(),
            update: None,
            runtime: mh_runtime::Options {
                env: Some(Vec::new()),
                ..mh_runtime::Options::default()
            },
            push: None,
        };
        let store = Arc::new(Store::open(dir).unwrap());
        Arc::new(Self::new(config, store, Vec::new()))
    }
}

pub struct Daemon {
    addrs: Vec<SocketAddr>,
    hub: Arc<dyn Hub>,
    app: Arc<App>,
    started: CancellationToken,
    stop: CancellationToken,
    detach: CancellationToken,
    done: Option<JoinHandle<anyhow::Result<Exit>>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exit {
    Stopped,
    Restart(PathBuf),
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
        let updater = config
            .update
            .clone()
            .map(|update| Updater::new(update, &config.data_dir, &config.build));
        let feed = Releases::new(config.data_dir.clone()).feed_dir(&config.build);

        let app = Arc::new(App::new(config, store, addrs.clone()));
        let (hub, started, stop, detach) = (
            app.hub.clone(),
            app.started.clone(),
            app.stop.clone(),
            app.detach.clone(),
        );
        let router = router(&app, &feed);
        let done = tokio::spawn({
            let app = app.clone();
            async move { run(&app, listeners, router, updater).await }
        });
        Ok(Self {
            addrs,
            hub,
            app,
            started,
            stop,
            detach,
            done: Some(done),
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

    pub async fn started(&self) {
        self.started.cancelled().await;
    }

    pub fn stopper(&self) -> CancellationToken {
        self.stop.clone()
    }

    pub fn detacher(&self) -> CancellationToken {
        self.detach.clone()
    }

    pub async fn wait(mut self) -> anyhow::Result<Exit> {
        self.done.take().expect("daemon awaited once").await?
    }

    pub async fn stop(self) -> anyhow::Result<()> {
        self.stop.cancel();
        self.wait().await.map(drop)
    }

    pub async fn detach(self) -> anyhow::Result<()> {
        self.detach.cancel();
        self.wait().await.map(drop)
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if let Some(done) = self.done.take()
            && !done.is_finished()
        {
            self.stop.cancel();
            done.abort();
            self.app.domains.force_stop_sync();
        }
    }
}

fn router(app: &Arc<App>, feed: &Path) -> Router {
    Router::new()
        .route("/v1/ws", get(sync::upgrade))
        .route("/v1/history/chat", get(history::chat))
        .route("/v1/history/agents/{id}", get(history::agent))
        .route("/v1/history/groups/{id}", get(history::group))
        .route("/v1/agents/{id}/diff", get(history::agent_diff))
        .route("/v1/agents/{id}/activity", get(history::agent_activity))
        .route("/v1/machines", get(info::machines))
        .route("/v1/fs/list", get(info::fs_list))
        .route("/v1/fs/read", get(fs_read::read_file))
        .route("/v1/fs/media", get(fs_read::serve_media))
        .route("/v1/fs/media/{name}", get(fs_read::serve_media))
        .route("/v1/fs/preview", get(fs_read::serve_preview))
        .route("/v1/fs/media/info", get(fs_read::media_info))
        .route("/v1/sessions", get(sessions::list))
        .route("/v1/sessions/stop-all", post(sessions::stop_all))
        .route("/v1/sessions/{key}/stop", post(sessions::stop_one))
        .route("/v1/daemon/restart", post(sessions::restart))
        .with_state(app.clone())
        .nest_service("/v1/update", ServeDir::new(feed))
        .merge(app.domains.routes())
        .layer(axum::middleware::from_fn(permissions::limit_agents))
        .layer(axum::middleware::from_fn_with_state(
            app.clone(),
            auth::require_token,
        ))
        .merge(
            Router::new()
                .route("/v1/pair", pairing::route())
                .with_state(app.clone())
                .merge(watchers::route(app.clone())),
        )
        .layer(Extension(app.tasks.token()))
}

async fn run(
    app: &Arc<App>,
    listeners: Vec<TcpListener>,
    router: Router,
    updater: Option<Updater>,
) -> anyhow::Result<Exit> {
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
    drop(router);
    servers.close();
    let starting = tokio::spawn({
        let app = app.clone();
        async move {
            let keep = app
                .store
                .snapshot()
                .agents
                .agents
                .into_iter()
                .map(|a| a.id)
                .collect();
            app.hub.prune_orphaned_grants(&keep);
            app.domains.start().await;
            app.started.cancel();
        }
    });

    let mut revocations = JoinSet::new();
    revocations.spawn({
        let app = app.clone();
        async move { cut_revoked_devices(&app).await }
    });

    let updated = async {
        match &updater {
            Some(updater) => updater.run(&app.store, &app.hub).await,
            None => std::future::pending().await,
        }
    };

    let (result, detach_domains) = tokio::select! {
        () = app.stop.cancelled() => (Ok(Exit::Stopped), false),
        () = app.detach.cancelled() => (Ok(Exit::Stopped), true),
        () = app.restart.cancelled() => {
            let exe = app
                .restart_exe
                .lock()
                .await
                .clone()
                .or_else(|| std::env::current_exe().ok().map(mh_update::launch_path));
            let exit = exe.map_or(Exit::Stopped, Exit::Restart);
            (Ok(exit), true)
        }
        exe = updated => {
            let ok = exe.is_ok();
            (exe.map(Exit::Restart), ok)
        }
        reason = app.store.failed() => (Err(anyhow!("cannot persist the workspace: {reason}")), false),
        Some(ended) = revocations.join_next() => {
            (Err(anyhow!("cannot watch for revoked devices: {ended:?}")), false)
        }
    };
    if detach_domains {
        app.domains.begin_detach();
    }
    app.stop.cancel();
    starting.abort();
    let _ = starting.await;
    app.tasks.close();
    within("closing connections", async {
        servers.wait().await;
        app.tasks.wait().await;
    })
    .await;
    if detach_domains {
        within("detaching domains", app.domains.detach()).await;
    } else {
        within("stopping domains", app.domains.stop()).await;
        app.hub.clear_grants();
    }
    revocations.shutdown().await;
    let exit = result?;
    app.store.checkpoint()?;
    Ok(exit)
}

async fn cut_revoked_devices(app: &App) -> StoreError {
    let mut follower = match app.store.follow(None) {
        Ok(follower) => follower,
        Err(error) => return error,
    };
    loop {
        match follower.next().await {
            Ok(Update::Snapshot { state, .. }) => {
                app.hub.sockets.keep_paired(&state.settings.devices)
            }
            Ok(Update::Event(event)) => {
                if let Event::Settings(settings::Event::DeviceRevoked { id }) = &event.1 {
                    app.hub.sockets.cut(&Caller::Device(id.clone()));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_finds_the_daemon_on_this_computer() {
        for (bound, url) in [
            ("127.0.0.1:4870", "http://127.0.0.1:4870"),
            ("100.64.0.7:5000", "http://100.64.0.7:5000"),
            ("0.0.0.0:5000", "http://127.0.0.1:5000"),
            ("[::]:5000", "http://[::1]:5000"),
        ] {
            let addrs = [bound, "10.0.0.1:1"].map(|addr| addr.parse().unwrap());
            assert_eq!(local_url(&addrs).as_deref(), Some(url));
        }
        assert_eq!(local_url(&[]), None);
    }
}
