mod catalog;
mod credentials;
mod door;
mod gateway;
mod jungle;
pub mod policy;
mod redact;
mod relay;
mod session;
mod store;
mod target;
mod texts;

use std::collections::HashMap;
use std::convert::Infallible;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use mh_core::{BoxFuture, Ctx, Domain, DomainError};
use mh_i18n::{Lang, Text};
use mh_protocol::Event;
use mh_protocol::connectors::{
    self, CUSTOM_SERVER, Command, Credential, Credentials, GatewayStatus,
};
use tokio::sync::{Notify, OwnedMutexGuard, oneshot, watch};
use tokio::task::JoinSet;
use tokio::time::{sleep, sleep_until, timeout};
use url::Url;

use credentials::Vault;
use gateway::{ActiveGateway, Process};
use jungle::{Jungle, Registration, ServerInput};
use relay::{Access, Route};
use session::{Refusal, Session};
use store::{Record, Store};
use target::Target;

const DEFAULT_LISTEN: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 8080);
const LISTEN_ENV: &str = "MANGO_HARNESS_GATEWAY_ADDR";
const BINARY_ENV: &str = "MANGO_HARNESS_MCPJUNGLE";
const READY_TIMEOUT: Duration = Duration::from_secs(30);
const LOGIN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const BACKGROUND_LIMIT: Duration = Duration::from_secs(8);
const RESTART_DELAY: Duration = Duration::from_millis(250);
const MAX_RESTART_DOUBLINGS: u32 = 7;
const STABLE_RUN: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
pub struct Options {
    pub listen: SocketAddr,
    pub binary: PathBuf,
    pub login_timeout: Duration,
}

impl Options {
    pub fn from_env() -> Self {
        let listen = std::env::var(LISTEN_ENV).map_or(DEFAULT_LISTEN, |address| {
            address
                .parse()
                .unwrap_or_else(|e| panic!("{LISTEN_ENV}={address}: {e}"))
        });
        assert!(
            listen.ip().is_loopback(),
            "{LISTEN_ENV} must be a loopback address"
        );
        let binary = std::env::var_os(BINARY_ENV).map_or_else(
            || {
                std::env::current_exe()
                    .expect("the daemon knows its own path")
                    .with_file_name("mcpjungle")
            },
            PathBuf::from,
        );
        Self {
            listen,
            binary,
            login_timeout: LOGIN_TIMEOUT,
        }
    }
}

pub struct Service {
    inner: Arc<Inner>,
    tasks: Mutex<JoinSet<()>>,
}

impl Service {
    pub fn new(ctx: Ctx, options: Options) -> Self {
        let dir = ctx.data_dir.join("connectors");
        Self {
            inner: Arc::new(Inner {
                store: Store::new(&dir),
                vault: Vault::new(&dir),
                dir,
                vendors: relay::vendors(),
                pages: reqwest::Client::new(),
                gateway: loopback_client(),
                records: tokio::sync::Mutex::default(),
                committed: Mutex::default(),
                operations: Mutex::default(),
                pending: Mutex::default(),
                login_started: Notify::new(),
                routes: Mutex::default(),
                wanted: watch::Sender::new(false),
                stopping: watch::Sender::new(false),
                detaching: Arc::new(AtomicBool::new(false)),
                active_gateway: Arc::new(Mutex::new(None)),
                relaunch: Notify::new(),
                background: Mutex::default(),
                phase: watch::Sender::new(Phase::Idle),
                agent_token: Mutex::default(),
                grants: AtomicU64::new(0),
                endpoint: Mutex::new(Endpoint {
                    address: options.listen,
                    door: Door::Opening,
                    published: None,
                }),
                options,
                ctx,
            }),
            tasks: Mutex::default(),
        }
    }

    pub fn begin_detach(&self) {
        self.inner.detaching.store(true, Ordering::Release);
    }

    pub fn force_stop_sync(&self) {
        self.inner.stopping.send_replace(true);
        lock(&self.tasks).abort_all();
        lock(&self.inner.background).abort_all();
        if !self.inner.detaching.load(Ordering::Acquire)
            && let Some(handle) = self
                .inner
                .active_gateway
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
        {
            handle.kill_now();
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.force_stop_sync();
    }
}

impl Domain for Service {
    type Command = Command;

    fn handle(&self, command: Command) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(self.inner.handle(command))
    }

    fn start(&self) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            if let Err(problem) = self.inner.load().await {
                self.inner.door_blocked();
                return Err(DomainError::Invalid(problem.get(Lang::En).into()));
            }
            let mut tasks = lock(&self.tasks);
            tasks.spawn(door::serve(self.inner.clone()));
            tasks.spawn(supervise(self.inner.clone()));
            Ok(())
        })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.inner.detaching.store(false, Ordering::Release);
            self.inner.stopping.send_replace(true);
            let mut tasks = std::mem::take(&mut *lock(&self.tasks));
            let closed = async {
                while tasks.join_next().await.is_some() {}
                self.inner.door_closed();
            };
            tokio::join!(closed, self.inner.background_ended());
        })
    }

    fn detach(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.inner.detaching.store(true, Ordering::Release);
            self.inner.stopping.send_replace(true);
            let mut tasks = std::mem::take(&mut *lock(&self.tasks));
            let closed = async {
                while tasks.join_next().await.is_some() {}
                self.inner.door_closed();
            };
            tokio::join!(closed, self.inner.background_ended());
        })
    }
}

#[derive(Clone)]
enum Phase {
    Idle,
    Starting,
    Ready(Jungle),
    Down(Text),
}

#[derive(Clone, Copy)]
enum Door {
    Opening,
    Open,
    Blocked,
}

struct Endpoint {
    address: SocketAddr,
    door: Door,
    published: Option<(String, GatewayStatus)>,
}

struct Pending {
    server: String,
    key: String,
    session: String,
    expires: Instant,
}

type Operation = OwnedMutexGuard<()>;

struct Inner {
    ctx: Ctx,
    options: Options,
    dir: PathBuf,
    store: Store,
    vault: Vault,
    vendors: reqwest::Client,
    pages: reqwest::Client,
    gateway: reqwest::Client,
    records: tokio::sync::Mutex<Vec<Record>>,
    committed: Mutex<Arc<[Record]>>,
    operations: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    pending: Mutex<HashMap<String, Pending>>,
    login_started: Notify,
    routes: Mutex<HashMap<String, Route>>,
    wanted: watch::Sender<bool>,
    stopping: watch::Sender<bool>,
    detaching: Arc<AtomicBool>,
    active_gateway: ActiveGateway,
    relaunch: Notify,
    background: Mutex<JoinSet<()>>,
    phase: watch::Sender<Phase>,
    agent_token: Mutex<Option<String>>,
    grants: AtomicU64,
    endpoint: Mutex<Endpoint>,
}

impl Inner {
    fn refused(&self, problem: Text) -> DomainError {
        DomainError::Invalid(problem.get(self.ctx.hub.lang()).into())
    }

    async fn handle(&self, command: Command) -> Result<(), DomainError> {
        let connects = matches!(command, Command::Connect { .. });
        let server = server_of(&command).map(str::to_owned);
        let result = self.execute(command).await;
        if (connects || result.is_err())
            && let Some(server) = server
            && let Ok(record) = find(&self.records.lock().await, &server)
        {
            self.emit(connectors::Event::ServerUpserted(record.view()));
        }
        result.map_err(|problem| self.refused(problem))
    }

    async fn execute(&self, command: Command) -> Result<(), Text> {
        match command {
            Command::Connect {
                server,
                credentials,
            } => self.connect(&server, credentials).await,
            Command::CompleteAuthorization { callback_url } => {
                let url = Url::parse(&callback_url).map_err(|_| texts::BAD_CALLBACK)?;
                let value = |key| {
                    url.query_pairs()
                        .find_map(|(k, v)| (k == key).then(|| v.into_owned()))
                };
                self.complete_authorization(value("code"), value("state"))
                    .await
                    .map(drop)
            }
            Command::Disconnect { server } => self.disconnect(&server).await,
            Command::AddServer {
                name,
                target,
                credentials,
            } => self.add_server(name, &target, credentials).await,
            Command::SetExposed { server, exposed } => {
                self.change(&server, |record| {
                    record.exposed = exposed;
                    Ok(())
                })
                .await
            }
            Command::SetToolEnabled {
                server,
                tool,
                enabled,
            } => {
                self.change(&server, |record| record.set_tool(&tool, enabled))
                    .await
            }
            Command::UpsertWatcher(_)
            | Command::RemoveWatcher { .. }
            | Command::SetWatcherEnabled { .. } => Ok(()),
        }
    }

    async fn load(&self) -> Result<(), Text> {
        let loaded = self.store.load();
        let (mut loaded, migrated) = loaded.map_err(|e| failed(texts::NOT_READ, e))?;
        if migrated && let Err(e) = self.store.save(&loaded) {
            tracing::warn!("connectors migration save: {e}");
        }
        self.wanted
            .send_replace(loaded.iter().any(|r| r.connected || r.restore));
        if let Err(e) = self.vault.keep_only(loaded.iter()) {
            tracing::warn!("credentials: {e}");
        }
        for record in &mut loaded {
            let Some(target) = &record.target else {
                continue;
            };
            let stored = self.vault.load(&record.id, target).unwrap_or_else(|e| {
                tracing::warn!("{}: {e}", record.id);
                record.restore |= record.connected;
                record.connected = false;
                Credentials::default()
            });
            record.credentials = stored.names();
            let has_login = record.connected && record.login.is_some();
            let session = has_login.then(|| self.vault.load_login(&record.id));
            match session.transpose() {
                Ok(session) if record.connected => self.route(record, &stored, session),
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!("{}: {e}", record.id);
                    record.connected = false;
                    record.restore = true;
                }
            }
        }
        let published = self.ctx.hub.snapshot().connectors;
        for server in &published.servers {
            if !loaded.iter().any(|r| r.id == server.id) {
                self.emit(connectors::Event::ServerRemoved {
                    id: server.id.clone(),
                });
            }
        }
        for view in loaded.iter().map(Record::view) {
            if !published.servers.contains(&view) {
                self.emit(connectors::Event::ServerUpserted(view));
            }
        }
        *lock(&self.committed) = loaded.as_slice().into();
        *self.records.lock().await = loaded;
        lock(&self.endpoint).published = Some((published.gateway_url, published.status));
        self.publish_gateway();
        Ok(())
    }

    async fn connect(&self, server: &str, given: Credentials) -> Result<(), Text> {
        let _operation = self.begin(server).await?;
        let record = find(&self.records.lock().await, server)?.clone();
        if record.connected && given.is_empty() {
            return Ok(());
        }
        self.register(record, given).await
    }

    async fn add_server(
        &self,
        name: Option<String>,
        target: &str,
        given: Credentials,
    ) -> Result<(), Text> {
        let (target, variables) = Target::parse(target)?;
        let mut credentials = Credentials {
            variables,
            ..Credentials::default()
        };
        credentials.merge(given);
        let name = name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
        let (id, _operation) = self.reserve_id(name.as_deref()).await;
        let name = name.unwrap_or_else(|| "Custom MCP".into());
        let record = Record::new(&id, &name, Some(target.clone()));
        self.forget(&id, &target)?;
        let added = self.register(record, credentials).await;
        if added.is_err() {
            self.forget(&id, &target)?;
        }
        added
    }

    fn forget(&self, server: &str, target: &Target) -> Result<(), Text> {
        let removed = self.vault.remove(server, target);
        removed.map_err(|e| failed(texts::NOT_SAVED, e))
    }

    async fn register(&self, mut record: Record, given: Credentials) -> Result<(), Text> {
        let target = record.target.clone().ok_or(texts::NO_TARGET)?;
        let given = credentials::used_by(&target, given)?;
        let mut credentials = match self.vault.load(&record.id, &target) {
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                tracing::warn!("{}: {e}", record.id);
                Credentials::default()
            }
            stored => stored.map_err(|e| failed(texts::NOT_READ, e))?,
        };
        if !given.is_empty() {
            credentials.merge(given);
            let saved = self.vault.save(&record.id, &target, &credentials);
            saved.map_err(|e| failed(texts::NOT_SAVED, e))?;
            let names = credentials.names();
            let given = |r: &mut Record| {
                r.credentials = names;
                r.asks.clear();
            };
            self.amend(&record.id, given).await?;
        }
        record.credentials = credentials.names();
        record.connected = false;
        record.restore = false;
        record.authorization_url = None;
        record.asks.clear();
        record.login = None;
        let optional = |c: &Credential| *c == Credential::ClientSecret;
        if !record.missing().iter().all(optional) {
            return self.set_aside(record).await;
        }

        let api = self.api().await?;
        match &target {
            Target::Remote { url } => {
                let access = relay::probe(&self.vendors, &self.pages, url, &credentials).await;
                let access = access.map_err(|e| {
                    let detail = format!("{}: {}", record.id, e.without_url());
                    failed(texts::UNREACHABLE, detail)
                })?;
                match access {
                    Access::Open => {}
                    Access::Login(login) => record.login = Some(login),
                    Access::Missing(asks) => {
                        record.asks = asks;
                        return self.set_aside(record).await;
                    }
                }
            }
            Target::Stdio { command, .. } if !is_installed(command, &self.dir) => {
                return Err(texts::NO_COMMAND);
            }
            Target::Stdio { .. } => {}
        }
        if self.api_if_connected(&record.id).await?.is_some() {
            self.set_aside(record.clone()).await?;
        }
        self.forget_login(&record.id)?;
        record.key = new_key();
        self.route(&record, &credentials, None);
        let input = self.server_input(&record, &target, &credentials);
        api.deregister(&record.id).await?;
        let registered = api.register(&input).await;
        if registered.as_ref().is_err_and(jungle::Error::needs_client) {
            record.login = None;
            record.asks = relay::client();
            return self.set_aside(record).await;
        }
        match self.registered(&record, registered).await {
            Ok(Registration::Done) => self.finish(&api, record).await,
            Ok(Registration::Authorize { session, url }) => {
                self.await_authorization(record, session, url).await
            }
            Err(e) => {
                lock(&self.routes).remove(&record.id);
                Err(e)
            }
        }
    }

    fn forget_login(&self, server: &str) -> Result<(), Text> {
        lock(&self.pending).retain(|_, p| p.server != server);
        lock(&self.routes).remove(server);
        let removed = self.vault.remove_login(server);
        removed.map_err(|e| failed(texts::NOT_SAVED, e))
    }

    fn in_background<F>(&self, work: F) -> oneshot::Receiver<F::Output>
    where
        F: Future<Output: Send> + Send + 'static,
    {
        let (answers, answer) = oneshot::channel();
        let mut background = lock(&self.background);
        if !*self.stopping.borrow() {
            while background.try_join_next().is_some() {}
            background.spawn(async move {
                let _ = answers.send(work.await);
            });
        }
        answer
    }

    async fn background_ended(&self) {
        let background = std::mem::take(&mut *lock(&self.background));
        if !ended_within(BACKGROUND_LIMIT, background).await {
            tracing::warn!("a login was still being renewed");
        }
    }

    fn save_login(&self, server: &str, route: &Route, session: &Session) -> io::Result<()> {
        let routes = lock(&self.routes);
        let is_current = routes.get(server).is_some_and(|r| r.key == route.key);
        let saved = if is_current {
            self.vault.save_login(server, session)
        } else {
            Err(io::Error::other("the server is not connected any more"))
        };
        saved.inspect_err(|e| tracing::warn!("{server}: its login could not be saved: {e}"))
    }

    async fn login_ended(&self, server: &str, key: &str, refusal: Refusal) {
        let ended = async {
            let _operation = self.begin(server).await?;
            let mut record = find(&self.records.lock().await, server)?.clone();
            if !record.connected || record.key != key {
                return Ok(());
            }
            record.connected = false;
            let own_client = record.credentials.contains(&Credential::ClientId);
            record.asks = match refusal {
                Refusal::Client if own_client => relay::client(),
                Refusal::Typed => relay::signing(&record.credentials),
                Refusal::Client | Refusal::Login => vec![],
            };
            record.restore = record.asks.is_empty();
            self.set_aside(record.clone()).await?;
            if !record.restore {
                return Ok(());
            }
            self.register(record, Credentials::default()).await
        };
        let ended: Result<(), Text> = tokio::select! {
            ended = ended => ended,
            () = self.stopped() => Ok(()),
        };
        if let Err(e) = ended {
            tracing::warn!("{server}: {}", e.get(Lang::En));
        }
    }

    async fn set_aside(&self, record: Record) -> Result<(), Text> {
        let server = record.id.clone();
        self.take_down(&server, |records| {
            upsert(records, record);
        })
        .await
    }

    async fn registered<T>(
        &self,
        record: &Record,
        result: Result<T, jungle::Error>,
    ) -> Result<T, Text> {
        if let Err(jungle::Error::Transport(e)) = &result {
            if e.is_timeout()
                && let Err(e) = self.amend(&record.id, |r| r.restore = false).await
            {
                tracing::warn!("{}: {}", record.id, e.get(Lang::En));
            }
            self.relaunch.notify_waiters();
        }
        result.map_err(|e| explain(record, &e))
    }

    async fn amend(&self, server: &str, edit: impl FnOnce(&mut Record)) -> Result<(), Text> {
        let mut records = self.records.lock().await;
        let mut next = records.clone();
        let Ok(record) = find_mut(&mut next, server) else {
            return Ok(());
        };
        edit(record);
        self.commit(&mut records, next)
    }

    async fn await_authorization(
        &self,
        record: Record,
        session: String,
        mut url: Url,
    ) -> Result<(), Text> {
        let state = url
            .query_pairs()
            .find_map(|(k, v)| (k == "state").then(|| v.into_owned()))
            .ok_or_else(|| {
                let detail = format!("{}: its login page has no state", record.id);
                failed(texts::UNREACHABLE, detail)
            })?;
        if let Some(row) = record.target.as_ref().and_then(catalog::row) {
            url = row.login_page(url);
        }
        let server = record.id.clone();
        {
            let mut pending = lock(&self.pending);
            pending.retain(|_, p| p.server != server);
            let expires = Instant::now() + self.options.login_timeout;
            pending.insert(
                state,
                Pending {
                    server,
                    key: record.key.clone(),
                    session,
                    expires,
                },
            );
        }
        self.login_started.notify_one();
        let mut records = self.records.lock().await;
        let mut next = records.clone();
        let record = upsert(&mut next, record);
        record.authorization_url = Some(url.into());
        record.restore = false;
        self.commit(&mut records, next)
    }

    async fn complete_authorization(
        &self,
        code: Option<String>,
        state: Option<String>,
    ) -> Result<String, Text> {
        let pending = state
            .as_ref()
            .and_then(|s| lock(&self.pending).remove(s))
            .ok_or(texts::LOGIN_EXPIRED)?;
        let _operation = self.begin(&pending.server).await?;
        let record = find(&self.records.lock().await, &pending.server)?.clone();
        if record.key != pending.key {
            return Err(texts::LOGIN_EXPIRED);
        }
        let name = record.name.clone();
        let result = match (code, state) {
            (Some(code), Some(state)) => {
                self.exchange(&record, &pending.session, &code, &state)
                    .await
            }
            _ => Err(texts::LOGIN_DENIED),
        };
        if let Err(problem) = result {
            let own_client = record.credentials.contains(&Credential::ClientId);
            let refused = own_client && problem == texts::LOGIN_REJECTED;
            let asks = if refused { relay::client() } else { vec![] };
            self.close_login(&pending.server, asks).await?;
        }
        result.map(|()| name)
    }

    async fn close_login(&self, server: &str, asks: Vec<Credential>) -> Result<(), Text> {
        self.forget_login(server)?;
        let mut records = self.records.lock().await;
        let mut next = records.clone();
        let record = find_mut(&mut next, server)?;
        record.authorization_url = None;
        record.asks = asks;
        self.commit(&mut records, next)
    }

    async fn expire_logins(&self) -> Infallible {
        loop {
            let next = lock(&self.pending)
                .values()
                .map(|p| (p.expires, p.server.clone()))
                .min();
            let Some((expires, server)) = next else {
                self.login_started.notified().await;
                continue;
            };
            tokio::select! {
                () = sleep_until(expires.into()) => self.expire_login(&server).await,
                () = self.login_started.notified() => {}
            }
        }
    }

    async fn expire_login(&self, server: &str) {
        let expired = |p: &Pending| p.server == server && p.expires <= Instant::now();
        let closed = async {
            let _operation = self.begin(server).await?;
            if lock(&self.pending).values().any(expired) {
                self.close_login(server, vec![]).await?;
            }
            Ok::<_, Text>(())
        };
        if let Err(e) = closed.await {
            tracing::warn!("{server}: {}", e.get(Lang::En));
        }
        lock(&self.pending).retain(|_, p| !expired(p));
    }

    async fn exchange(
        &self,
        record: &Record,
        session: &str,
        code: &str,
        state: &str,
    ) -> Result<(), Text> {
        let api = self.api().await?;
        let completed = api.complete_authorization(session, code, state).await;
        self.registered(record, completed).await?;
        self.finish(&api, record.clone()).await
    }

    async fn finish(&self, api: &Jungle, record: Record) -> Result<(), Text> {
        let mut records = self.records.lock().await;
        let mut next = records.clone();
        let id = record.id.clone();
        let record = upsert(&mut next, record);
        record.connected = true;
        record.restore = false;
        record.authorization_url = None;
        discover(api, record).await?;
        self.publish(api, &id, &mut records, next).await
    }

    async fn disconnect(&self, server: &str) -> Result<(), Text> {
        let _operation = self.begin(server).await?;
        let target = find(&self.records.lock().await, server)?.target.clone();
        let stays = catalog::has(server);
        self.take_down(server, |records| {
            if !stays {
                return records.retain(|r| r.id != server);
            }
            for record in records.iter_mut().filter(|r| r.id == server) {
                record.connected = false;
                record.restore = false;
                record.authorization_url = None;
            }
        })
        .await?;
        match target {
            Some(target) if !stays => self.forget(server, &target),
            _ => Ok(()),
        }
    }

    async fn take_down(
        &self,
        server: &str,
        edit: impl FnOnce(&mut Vec<Record>),
    ) -> Result<(), Text> {
        let api = self.api_if_connected(server).await?;
        let mut records = self.records.lock().await;
        let mut next = records.clone();
        edit(&mut next);
        match api {
            Some(api) => self.publish(&api, server, &mut records, next).await?,
            None => self.commit(&mut records, next)?,
        }
        self.forget_login(server)
    }

    async fn change(
        &self,
        server: &str,
        edit: impl FnOnce(&mut Record) -> Result<(), Text>,
    ) -> Result<(), Text> {
        let _operation = self.begin(server).await?;
        let api = self.api_if_connected(server).await?;
        let mut records = self.records.lock().await;
        let mut next = records.clone();
        edit(find_mut(&mut next, server)?)?;
        match api {
            Some(api) => self.publish(&api, server, &mut records, next).await,
            None => self.commit(&mut records, next),
        }
    }

    async fn publish(
        &self,
        api: &Jungle,
        server: &str,
        records: &mut Vec<Record>,
        next: Vec<Record>,
    ) -> Result<(), Text> {
        let token = self.agent_token();
        let before = granted(records).contains(&server);
        let after = granted(&next).contains(&server);
        let published = async {
            if after && !before {
                open_without_tools(api, server).await?;
            }
            if after != before {
                self.grant(api, &next).await?;
            }
            if let Some(record) = next.iter().find(|r| r.connected && r.id == server) {
                apply_tools(api, record).await?;
                return self.commit(records, next);
            }
            self.commit(records, next)?;
            if let Err(e) = api.deregister(server).await {
                tracing::warn!("{server}: {e}");
            }
            Ok(())
        }
        .await;
        if published.is_err() {
            let record = records.iter().find(|r| r.connected && r.id == server);
            let restored = async {
                if before && !after {
                    open_without_tools(api, server).await?;
                }
                if after != before {
                    self.grant(api, records).await?;
                }
                Ok::<_, Text>(())
            };
            if restored.await.is_err() {
                *lock(&self.agent_token) = token;
            }
            if let Some(record) = record {
                apply_tools(api, record).await.ok();
            }
        }
        published
    }

    async fn reconcile(&self, process: &Process) -> Result<Vec<String>, Text> {
        let api = &process.api;
        let adopted = process.adopted_grant().cloned();
        let existing_clients = api.clients().await?;
        let max_existing = existing_clients
            .iter()
            .filter_map(|name| name.strip_prefix("agents-")?.parse::<u64>().ok())
            .max();
        if let Some(max_id) = max_existing {
            self.grants.fetch_max(max_id + 1, Ordering::Relaxed);
        }
        if let Some(adopted) = &adopted {
            self.grants.fetch_max(adopted.grant + 1, Ordering::Relaxed);
            *lock(&self.agent_token) = Some(adopted.token.clone());
        }
        let registered = api.servers().await?;
        let mut records = self.records.lock().await;
        let mut next = records.clone();
        let mut missing = Vec::new();
        for record in next.iter_mut().filter(|r| r.connected || r.restore) {
            let is_remote = matches!(record.target, Some(Target::Remote { .. }));
            let reachable = registered.iter().any(|s| {
                s.name == record.id && (!is_remote || s.url == self.relay_url(&record.id))
            });
            if record.connected && reachable {
                api.set_server(&record.id, true).await?;
                discover(api, record).await?;
                apply_tools(api, record).await?;
            } else {
                record.connected = false;
                record.restore = true;
                missing.push(record.id.clone());
            }
        }
        for server in registered {
            if !next.iter().any(|r| r.connected && r.id == server.name) {
                api.deregister(&server.name).await?;
            }
        }
        let (active_client, token, grant) = self.grant_client(api, &next).await?;
        process.save_grant(&token, &active_client, grant);
        let keep_previous = adopted.as_ref().map(|a| a.client_name.as_str());
        for client in existing_clients {
            if client != active_client
                && Some(client.as_str()) != keep_previous
                && let Err(e) = api.delete_client(&client).await
            {
                tracing::warn!("{e}");
            }
        }
        self.commit(&mut records, next)?;
        Ok(missing)
    }

    async fn grant(&self, api: &Jungle, records: &[Record]) -> Result<(), Text> {
        let (name, token, grant) = self.grant_client(api, records).await?;
        gateway::update_grant_state(&self.dir, &token, &name, grant);
        Ok(())
    }

    async fn grant_client(
        &self,
        api: &Jungle,
        records: &[Record],
    ) -> Result<(String, String, u64), Text> {
        let grant = self.grants.fetch_add(1, Ordering::Relaxed);
        let client = |grant: u64| format!("agents-{grant}");
        let name = client(grant);
        let token = api.create_client(&name, &granted(records)).await?;
        *lock(&self.agent_token) = Some(token.clone());
        if let Some(retired) = grant.checked_sub(2)
            && let Err(e) = api.delete_client(&client(retired)).await
        {
            tracing::warn!("{e}");
        }
        Ok((name, token, grant))
    }

    fn commit(&self, records: &mut Vec<Record>, next: Vec<Record>) -> Result<(), Text> {
        self.store
            .save(&next)
            .map_err(|e| failed(texts::NOT_SAVED, e))?;
        *lock(&self.committed) = next.as_slice().into();
        let previous = std::mem::replace(records, next);
        for record in &previous {
            if !records.iter().any(|r| r.id == record.id) {
                self.emit(connectors::Event::ServerRemoved {
                    id: record.id.clone(),
                });
            }
        }
        for record in records.iter() {
            if !previous.contains(record) {
                self.emit(connectors::Event::ServerUpserted(record.view()));
            }
        }
        Ok(())
    }

    async fn begin(&self, server: &str) -> Result<Operation, Text> {
        find(&self.records.lock().await, server)?;
        let operation = lock(&self.operations)
            .entry(server.to_owned())
            .or_default()
            .clone();
        Ok(operation.lock_owned().await)
    }

    async fn reserve_id(&self, name: Option<&str>) -> (String, Operation) {
        let records = self.records.lock().await;
        let mut operations = lock(&self.operations);
        candidate_ids(name)
            .filter(|id| !records.iter().any(|r| r.id == *id))
            .find_map(|id| {
                let operation = operations.entry(id.clone()).or_default().clone();
                Some((id, operation.try_lock_owned().ok()?))
            })
            .expect("candidates never run out")
    }

    async fn api_if_connected(&self, server: &str) -> Result<Option<Jungle>, Text> {
        let records = self.records.lock().await.clone();
        Ok(
            match records.iter().any(|r| r.connected && r.id == server) {
                true => Some(self.api().await?),
                false => None,
            },
        )
    }

    fn refusal(&self, server: &str, tool: &str) -> Option<String> {
        let records = lock(&self.committed).clone();
        let record = records.iter().find(|r| r.connected && r.id == server);
        if record.is_some_and(|r| r.allows(tool)) {
            return None;
        }
        Some(format!("{tool}: tool not available"))
    }

    fn route(&self, record: &Record, credentials: &Credentials, session: Option<Session>) {
        if let Some(Target::Remote { url }) = &record.target {
            let route = Route {
                url: url.clone(),
                key: record.key.clone(),
                login: record.login.clone(),
                headers: credentials::headers(credentials),
                client_secret: credentials
                    .client_id
                    .as_ref()
                    .and(credentials.client_secret.clone()),
                renewals: Arc::new(session.into()),
            };
            lock(&self.routes).insert(record.id.clone(), route);
        }
    }

    fn routed(&self, server: &str) -> Option<Route> {
        lock(&self.routes).get(server).cloned()
    }

    fn relay_url(&self, server: &str) -> String {
        self.local_url("127.0.0.1", &format!("{}/{server}", door::RELAY_PATH))
    }

    fn local_url(&self, host: &str, path: &str) -> String {
        let port = lock(&self.endpoint).address.port();
        format!("http://{host}:{port}{path}")
    }

    fn server_input(
        &self,
        record: &Record,
        target: &Target,
        credentials: &Credentials,
    ) -> ServerInput {
        let input = ServerInput {
            name: record.id.clone(),
            description: record.name.clone(),
            ..ServerInput::default()
        };
        if let Some((command, args)) = self.vault.command(&record.id, target, credentials) {
            return ServerInput {
                transport: "stdio",
                session_mode: "stateful",
                command: Some(command),
                args,
                ..input
            };
        }
        let input = ServerInput {
            transport: "streamable_http",
            session_mode: "stateless",
            url: Some(self.relay_url(&record.id)),
            ..input
        };
        if record.login.is_none() {
            return ServerInput {
                bearer_token: Some(record.key.clone()),
                ..input
            };
        }
        let suggested = || catalog::row(target).map(|row| row.scopes.clone());
        ServerInput {
            oauth_redirect_uri: Some(self.local_url("localhost", door::CALLBACK_PATH)),
            oauth_client_id: credentials.client_id.clone(),
            oauth_scopes: credentials
                .scopes
                .clone()
                .or_else(suggested)
                .unwrap_or_default(),
            ..input
        }
    }

    async fn api(&self) -> Result<Jungle, Text> {
        self.wanted.send_replace(true);
        let mut phase = self.phase.subscribe();
        let settled = async {
            loop {
                match &*phase.borrow_and_update() {
                    Phase::Ready(api) => return Ok(api.clone()),
                    Phase::Down(problem) => return Err(*problem),
                    Phase::Idle | Phase::Starting => {}
                }
                let changed = phase.changed().await;
                changed.map_err(|_| texts::GATEWAY_SILENT)?;
            }
        };
        timeout(READY_TIMEOUT, settled)
            .await
            .map_err(|_| texts::GATEWAY_SILENT)?
    }

    async fn stopped(&self) {
        let mut stopping = self.stopping.subscribe();
        while !*stopping.borrow_and_update() && stopping.changed().await.is_ok() {}
    }

    fn agent_token(&self) -> Option<String> {
        lock(&self.agent_token).clone()
    }

    fn set_phase(&self, phase: Phase) {
        if !matches!(phase, Phase::Ready(_)) {
            lock(&self.agent_token).take();
        }
        self.phase.send_replace(phase);
        self.publish_gateway();
    }

    fn door_open(&self, address: SocketAddr) {
        {
            let mut endpoint = lock(&self.endpoint);
            endpoint.address = address;
            endpoint.door = Door::Open;
        }
        self.publish_gateway();
    }

    fn door_closed(&self) {
        lock(&self.endpoint).door = Door::Opening;
        self.set_phase(Phase::Idle);
    }

    fn door_blocked(&self) {
        lock(&self.endpoint).door = Door::Blocked;
        self.publish_gateway();
    }

    fn publish_gateway(&self) {
        let mut endpoint = lock(&self.endpoint);
        let status = match (&*self.phase.borrow(), endpoint.door) {
            (Phase::Down(_), _) | (_, Door::Blocked) => GatewayStatus::Down,
            (Phase::Starting, _) | (_, Door::Opening) => GatewayStatus::Starting,
            (Phase::Idle, Door::Open) if *self.wanted.borrow() => GatewayStatus::Starting,
            (Phase::Idle | Phase::Ready(_), Door::Open) => GatewayStatus::Ready,
        };
        let current = (format!("http://{}/mcp", endpoint.address), status);
        if endpoint.published.as_ref() != Some(&current) {
            let (url, status) = current.clone();
            self.emit(connectors::Event::Gateway { url, status });
            endpoint.published = Some(current);
        }
    }

    fn emit(&self, event: connectors::Event) {
        self.ctx.hub.emit(Event::Connectors(event));
    }
}

async fn supervise(inner: Arc<Inner>) {
    let mut process = None;
    tokio::select! {
        () = keep_running(&inner, &mut process) => {}
        () = inner.stopped() => {}
    }
    if let Some(mut process) = process.take() {
        if inner.detaching.load(Ordering::Acquire) {
            process.detach();
        } else if let Err(e) = process.stop().await {
            tracing::warn!("mcpjungle: {e}");
        }
    }
}

async fn keep_running(inner: &Inner, process: &mut Option<Process>) {
    let mut wanted = inner.wanted.subscribe();
    if wanted.wait_for(|w| *w).await.is_err() {
        return;
    }
    let mut failures = 0;
    loop {
        inner.set_phase(Phase::Starting);
        let started = Instant::now();
        let reason = match run(inner, process).await {
            Ok(reason) => reason,
            Err(e) => {
                inner.set_phase(Phase::Down(e));
                e.get(Lang::En).into()
            }
        };
        if let Some(mut running) = process.take()
            && let Err(e) = running.stop().await
        {
            tracing::warn!("mcpjungle stop: {e}");
        }
        tracing::warn!("mcpjungle: {reason}");
        failures = if started.elapsed() > STABLE_RUN {
            0
        } else {
            failures + 1
        };
        sleep(RESTART_DELAY * 2u32.pow(failures.min(MAX_RESTART_DOUBLINGS))).await;
    }
}

async fn run(inner: &Inner, slot: &mut Option<Process>) -> Result<String, Text> {
    let launched = Process::launch(
        &inner.options.binary,
        &inner.dir,
        &inner.gateway,
        inner.active_gateway.clone(),
        inner.detaching.clone(),
    )
    .await;
    let process = slot.insert(launched?);
    let missing = inner.reconcile(process).await?;
    inner.set_phase(Phase::Ready(process.api.clone()));
    let restore = async {
        for id in missing {
            if let Err(e) = inner.connect(&id, Credentials::default()).await {
                tracing::warn!("{id}: {}", e.get(Lang::En));
            }
        }
        std::future::pending::<String>().await
    };
    let reason = tokio::select! {
        reason = process.until_unhealthy() => reason,
        reason = restore => reason,
        () = inner.relaunch.notified() => "a registration got no answer".into(),
        never = inner.expire_logins() => match never {},
    };
    inner.set_phase(Phase::Starting);
    Ok(reason)
}

fn granted(records: &[Record]) -> Vec<&str> {
    let exposed = records.iter().filter(|r| r.connected && r.exposed);
    exposed.map(|r| r.id.as_str()).collect()
}

async fn discover(api: &Jungle, record: &mut Record) -> Result<(), Text> {
    let tools = api.tools(&record.id).await?;
    record.discovered(tools.into_iter().map(|t| (t.name, t.description)));
    Ok(())
}

async fn open_without_tools(api: &Jungle, server: &str) -> Result<(), Text> {
    api.set_server(server, true).await?;
    api.disable_server_tools(server).await?;
    Ok(())
}

async fn apply_tools(api: &Jungle, record: &Record) -> Result<(), Text> {
    if !record.exposed {
        api.set_server(&record.id, false).await?;
        return Ok(());
    }
    for tool in api.tools(&record.id).await? {
        let allowed = record.allows(&tool.name);
        if tool.enabled != allowed {
            api.set_tool(&record.id, &tool.name, allowed).await?;
        }
    }
    Ok(())
}

fn server_of(command: &Command) -> Option<&str> {
    match command {
        Command::Connect { server, .. }
        | Command::Disconnect { server }
        | Command::SetExposed { server, .. }
        | Command::SetToolEnabled { server, .. } => Some(server),
        Command::CompleteAuthorization { .. }
        | Command::AddServer { .. }
        | Command::UpsertWatcher(_)
        | Command::RemoveWatcher { .. }
        | Command::SetWatcherEnabled { .. } => None,
    }
}

fn candidate_ids(name: Option<&str>) -> impl Iterator<Item = String> {
    let slug = name
        .unwrap_or_default()
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let base = if slug.is_empty() {
        CUSTOM_SERVER.to_owned()
    } else {
        slug
    };
    std::iter::once(base.clone()).chain((1..).map(move |n: u32| format!("{base}-{n}")))
}

fn find<'a>(records: &'a [Record], server: &str) -> Result<&'a Record, Text> {
    records
        .iter()
        .find(|r| r.id == server)
        .ok_or(texts::NO_SERVER)
}

fn find_mut<'a>(records: &'a mut [Record], server: &str) -> Result<&'a mut Record, Text> {
    records
        .iter_mut()
        .find(|r| r.id == server)
        .ok_or(texts::NO_SERVER)
}

fn upsert(records: &mut Vec<Record>, record: Record) -> &mut Record {
    let index = match records.iter().position(|r| r.id == record.id) {
        Some(index) => {
            records[index] = record;
            index
        }
        None => {
            records.push(record);
            records.len() - 1
        }
    };
    &mut records[index]
}

fn new_key() -> String {
    let mut key = [0; 32];
    getrandom::fill(&mut key).expect("the system has randomness");
    key.map(|byte| format!("{byte:02x}")).concat()
}

async fn ended_within(limit: Duration, mut tasks: JoinSet<()>) -> bool {
    let ended = async { while tasks.join_next().await.is_some() {} };
    let in_time = timeout(limit, ended).await.is_ok();
    tasks.shutdown().await;
    in_time
}

fn loopback_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .pool_max_idle_per_host(0)
        .build()
        .expect("a client without custom certificates always builds")
}

fn explain(record: &Record, error: &jungle::Error) -> Text {
    let timed_out = matches!(error, jungle::Error::Transport(e) if e.is_timeout());
    let detail = error.to_string();
    let says = |text: &str| detail.contains(text);
    let problem = if says("exchange OAuth authorization code") && !error.is_vendor_in_trouble() {
        texts::LOGIN_REJECTED
    } else if says("OAuth session expired") || says("OAuth session not found") {
        texts::LOGIN_EXPIRED
    } else if timed_out {
        texts::TIMED_OUT
    } else {
        texts::UNREACHABLE
    };
    failed(problem, format!("{}: {detail}", record.id))
}

fn is_installed(command: &str, dir: &Path) -> bool {
    if command.contains('/') {
        return dir.join(command).is_file();
    }
    let folders = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&folders).any(|folder| folder.join(command).is_file())
}

fn failed(problem: Text, detail: impl std::fmt::Display) -> Text {
    tracing::warn!("{}: {detail}", problem.get(Lang::En));
    problem
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .expect("no connector lock is held across a panic")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_ids_come_from_the_name() {
        for (name, expected) in [
            (None, ["custom", "custom-1", "custom-2"]),
            (Some("Exa"), ["exa", "exa-1", "exa-2"]),
            (Some("日本"), ["custom", "custom-1", "custom-2"]),
        ] {
            assert!(candidate_ids(name).take(3).eq(expected));
        }
        let first = candidate_ids(Some("Mi  servidor__MCP")).next();
        assert_eq!(first.as_deref(), Some("mi-servidor-mcp"));
    }
}
