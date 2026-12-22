mod catalog;
mod door;
mod gateway;
mod jungle;
pub mod policy;
mod relay;
mod store;
mod target;

use std::collections::{BTreeMap, HashMap};
use std::convert::Infallible;
use std::fs;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use mh_core::{BoxFuture, Ctx, Domain, DomainError};
use mh_protocol::Event;
use mh_protocol::connectors::{self, CUSTOM_SERVER, Command, GatewayStatus};
use tokio::sync::{Notify, OwnedMutexGuard, watch};
use tokio::task::JoinSet;
use tokio::time::{sleep, sleep_until, timeout};
use url::Url;

use gateway::Process;
use jungle::{Credentials, Jungle, Registration, ServerInput};
use policy::Rule;
use relay::Relay;
use store::{Record, Store};
use target::Target;

const DEFAULT_LISTEN: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 8080);
const LISTEN_ENV: &str = "MANGO_HARNESS_GATEWAY_ADDR";
const BINARY_ENV: &str = "MANGO_HARNESS_MCPJUNGLE";
const READY_TIMEOUT: Duration = Duration::from_secs(30);
const LOGIN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const LOGIN_EXPIRED: &str = "el inicio de sesión venció; vuelve a conectar";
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
                dir,
                vendors: reqwest::Client::new(),
                gateway: loopback_client(),
                records: tokio::sync::Mutex::default(),
                committed: Mutex::default(),
                operations: Mutex::default(),
                pending: Mutex::default(),
                login_started: Notify::new(),
                relays: Mutex::default(),
                wanted: watch::Sender::new(false),
                stopping: watch::Sender::new(false),
                relaunch: Notify::new(),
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
}

impl Domain for Service {
    type Command = Command;

    fn handle(&self, command: Command) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(self.inner.handle(command))
    }

    fn start(&self) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            if let Err(e) = self.inner.load().await {
                self.inner.door_blocked();
                return Err(e);
            }
            let mut tasks = lock(&self.tasks);
            tasks.spawn(door::serve(self.inner.clone()));
            tasks.spawn(supervise(self.inner.clone()));
            Ok(())
        })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.inner.stopping.send_replace(true);
            let mut tasks = std::mem::take(&mut *lock(&self.tasks));
            while tasks.join_next().await.is_some() {}
            self.inner.door_closed();
        })
    }
}

#[derive(Clone)]
enum Phase {
    Idle,
    Starting,
    Ready(Jungle),
    Down(String),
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
    session: String,
    expires: Instant,
}

type Operation = OwnedMutexGuard<()>;

struct Inner {
    ctx: Ctx,
    options: Options,
    dir: PathBuf,
    store: Store,
    vendors: reqwest::Client,
    gateway: reqwest::Client,
    records: tokio::sync::Mutex<Vec<Record>>,
    committed: Mutex<Arc<[Record]>>,
    operations: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    pending: Mutex<HashMap<String, Pending>>,
    login_started: Notify,
    relays: Mutex<HashMap<String, Relay>>,
    wanted: watch::Sender<bool>,
    stopping: watch::Sender<bool>,
    relaunch: Notify,
    phase: watch::Sender<Phase>,
    agent_token: Mutex<Option<String>>,
    grants: AtomicU64,
    endpoint: Mutex<Endpoint>,
}

impl Inner {
    async fn handle(&self, command: Command) -> Result<(), DomainError> {
        let server = server_of(&command).map(str::to_owned);
        let result = self.execute(command).await;
        if let (Err(_), Some(server)) = (&result, server)
            && let Ok(record) = find(&self.records.lock().await, &server)
        {
            self.emit(connectors::Event::ServerUpserted(record.view()));
        }
        result
    }

    async fn execute(&self, command: Command) -> Result<(), DomainError> {
        match command {
            Command::Connect { server, .. } => self.connect(&server).await,
            Command::CompleteAuthorization { callback_url } => {
                let url = Url::parse(&callback_url)
                    .map_err(|_| DomainError::Invalid("la URL de retorno no es válida".into()))?;
                let value = |key| {
                    url.query_pairs()
                        .find_map(|(k, v)| (k == key).then(|| v.into_owned()))
                };
                self.complete_authorization(value("code"), value("state"))
                    .await
                    .map(drop)
            }
            Command::Disconnect { server } => self.disconnect(&server).await,
            Command::AddServer { name, target, .. } => self.add_server(name, &target).await,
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
        }
    }

    async fn load(&self) -> Result<(), DomainError> {
        let loaded = self.store.load().map_err(internal)?;
        self.wanted
            .send_replace(loaded.iter().any(|r| r.connected || r.restore));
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
        *lock(&self.relays) = loaded
            .iter()
            .filter_map(|r| Some((r.id.clone(), r.relay.clone()?)))
            .collect();
        *lock(&self.committed) = loaded.as_slice().into();
        *self.records.lock().await = loaded;
        lock(&self.endpoint).published = Some((published.gateway_url, published.status));
        self.publish_gateway();
        Ok(())
    }

    async fn connect(&self, server: &str) -> Result<(), DomainError> {
        let _operation = self.begin(server).await?;
        let record = find(&self.records.lock().await, server)?.clone();
        if record.connected {
            return Ok(());
        }
        self.register(record).await
    }

    async fn add_server(&self, name: Option<String>, target: &str) -> Result<(), DomainError> {
        let target = Target::parse(target)?;
        let name = name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
        let (id, _operation) = self.reserve_id(name.as_deref()).await;
        let name = name.unwrap_or_else(|| "Custom MCP".into());
        self.register(Record::new(&id, &name, Some(target))).await
    }

    async fn register(&self, mut record: Record) -> Result<(), DomainError> {
        let target = record.target.clone().ok_or_else(|| {
            DomainError::Invalid("agrega la URL remota o el comando del servidor".into())
        })?;
        let api = self.api().await?;
        let credentials = self.credentials(&record.id)?;
        record.relay = match &target {
            Target::Remote { url } if credentials.bearer_token.is_none() => {
                relay::discover(&self.vendors, url)
                    .await
                    .map_err(|e| failed(unreachable(&record.name), e.without_url()))?
            }
            _ => None,
        };
        self.route(&record);
        let input = self.server_input(&record, target, credentials);
        api.deregister(&record.id).await?;
        let registered = api.register(&input).await;
        match self.registered(&record, registered).await {
            Ok(Registration::Done) => self.finish(&api, record).await,
            Ok(Registration::Authorize { session, url }) => {
                self.await_authorization(record, session, url).await
            }
            Err(e) => {
                lock(&self.relays).remove(&record.id);
                Err(e)
            }
        }
    }

    async fn registered<T>(
        &self,
        record: &Record,
        result: Result<T, jungle::Error>,
    ) -> Result<T, DomainError> {
        if let Err(jungle::Error::Transport(e)) = &result {
            if e.is_timeout()
                && let Err(e) = self.stop_restoring(&record.id).await
            {
                tracing::warn!("{}: {e}", record.id);
            }
            self.relaunch.notify_waiters();
        }
        result.map_err(|e| self.explain(record, &e))
    }

    async fn stop_restoring(&self, server: &str) -> Result<(), DomainError> {
        let mut records = self.records.lock().await;
        let mut next = records.clone();
        for record in next.iter_mut().filter(|r| r.id == server) {
            record.restore = false;
        }
        self.commit(&mut records, next)
    }

    async fn await_authorization(
        &self,
        record: Record,
        session: String,
        url: Url,
    ) -> Result<(), DomainError> {
        let state = url
            .query_pairs()
            .find_map(|(k, v)| (k == "state").then(|| v.into_owned()))
            .ok_or_else(|| DomainError::Internal(format!("{}: OAuth sin state", record.name)))?;
        let server = record.id.clone();
        {
            let mut pending = lock(&self.pending);
            pending.retain(|_, p| p.server != server);
            let expires = Instant::now() + self.options.login_timeout;
            pending.insert(
                state,
                Pending {
                    server,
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
    ) -> Result<String, DomainError> {
        let pending = state
            .as_ref()
            .and_then(|s| lock(&self.pending).remove(s))
            .ok_or_else(|| internal(LOGIN_EXPIRED))?;
        let _operation = self.begin(&pending.server).await?;
        let record = find(&self.records.lock().await, &pending.server)?.clone();
        let name = record.name.clone();
        let result = match (code, state) {
            (Some(code), Some(state)) => {
                self.exchange(&record, &pending.session, &code, &state)
                    .await
            }
            _ => Err(internal(format!(
                "{name}: no se autorizó el acceso; vuelve a conectar"
            ))),
        };
        if result.is_err() {
            self.close_login(&pending.server).await?;
        }
        result.map(|()| name)
    }

    async fn close_login(&self, server: &str) -> Result<(), DomainError> {
        let mut records = self.records.lock().await;
        let mut next = records.clone();
        find_mut(&mut next, server)?.authorization_url = None;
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
                self.close_login(server).await?;
            }
            Ok::<_, DomainError>(())
        };
        if let Err(e) = closed.await {
            tracing::warn!("{server}: {e}");
        }
        lock(&self.pending).retain(|_, p| !expired(p));
    }

    async fn exchange(
        &self,
        record: &Record,
        session: &str,
        code: &str,
        state: &str,
    ) -> Result<(), DomainError> {
        let api = self.api().await?;
        let completed = api.complete_authorization(session, code, state).await;
        self.registered(record, completed).await?;
        self.finish(&api, record.clone()).await
    }

    async fn finish(&self, api: &Jungle, record: Record) -> Result<(), DomainError> {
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

    async fn disconnect(&self, server: &str) -> Result<(), DomainError> {
        let _operation = self.begin(server).await?;
        let api = self.api_if_connected(server).await?;
        lock(&self.pending).retain(|_, p| p.server != server);
        let mut records = self.records.lock().await;
        let mut next = records.clone();
        let record = find_mut(&mut next, server)?;
        record.connected = false;
        record.restore = false;
        record.authorization_url = None;
        if !catalog::records().iter().any(|r| r.id == server) {
            next.retain(|r| r.id != server);
        }
        match api {
            Some(api) => self.publish(&api, server, &mut records, next).await?,
            None => self.commit(&mut records, next)?,
        }
        lock(&self.relays).remove(server);
        Ok(())
    }

    async fn change(
        &self,
        server: &str,
        edit: impl FnOnce(&mut Record) -> Result<(), DomainError>,
    ) -> Result<(), DomainError> {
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
    ) -> Result<(), DomainError> {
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
                Ok::<_, DomainError>(())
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

    async fn reconcile(&self, api: &Jungle) -> Result<Vec<String>, DomainError> {
        for client in api.clients().await? {
            api.delete_client(&client).await?;
        }
        let registered = api.servers().await?;
        let mut records = self.records.lock().await;
        let mut next = records.clone();
        let mut missing = Vec::new();
        for record in next.iter_mut().filter(|r| r.connected || r.restore) {
            let reachable = registered.iter().any(|s| {
                s.name == record.id
                    && (record.relay.is_none() || s.url == self.relay_url(&record.id))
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
        self.grant(api, &next).await?;
        self.commit(&mut records, next)?;
        Ok(missing)
    }

    async fn grant(&self, api: &Jungle, records: &[Record]) -> Result<(), DomainError> {
        let grant = self.grants.fetch_add(1, Ordering::Relaxed);
        let client = |grant: u64| format!("agents-{grant}");
        let token = api.create_client(&client(grant), &granted(records)).await?;
        *lock(&self.agent_token) = Some(token);
        if let Some(retired) = grant.checked_sub(2)
            && let Err(e) = api.delete_client(&client(retired)).await
        {
            tracing::warn!("{e}");
        }
        Ok(())
    }

    fn commit(&self, records: &mut Vec<Record>, next: Vec<Record>) -> Result<(), DomainError> {
        self.store
            .save(&next)
            .map_err(|e| failed("no se pudo guardar connectors.json", e))?;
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

    async fn begin(&self, server: &str) -> Result<Operation, DomainError> {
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

    async fn api_if_connected(&self, server: &str) -> Result<Option<Jungle>, DomainError> {
        let connected = find(&self.records.lock().await, server)?.connected;
        Ok(match connected {
            true => Some(self.api().await?),
            false => None,
        })
    }

    fn refusal(&self, server: &str, tool: &str) -> Option<String> {
        let records = lock(&self.committed).clone();
        let record = records.iter().find(|r| r.connected && r.id == server);
        if record.is_some_and(|r| r.allows(tool)) {
            return None;
        }
        let slack = record.is_some_and(Record::is_slack);
        Some(match policy::rule(tool, slack) {
            Rule::Blocked => policy::BLOCKED_REASON.into(),
            Rule::On | Rule::Off => format!("{tool}: herramienta no disponible"),
        })
    }

    fn route(&self, record: &Record) {
        let mut relays = lock(&self.relays);
        match &record.relay {
            Some(relay) => relays.insert(record.id.clone(), relay.clone()),
            None => relays.remove(&record.id),
        };
    }

    fn relay(&self, server: &str) -> Option<Relay> {
        lock(&self.relays).get(server).cloned()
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
        target: Target,
        mut credentials: Credentials,
    ) -> ServerInput {
        let input = ServerInput {
            name: record.id.clone(),
            description: record.name.clone(),
            ..ServerInput::default()
        };
        match target {
            Target::Remote { url } => ServerInput {
                transport: "streamable_http",
                session_mode: "stateless",
                url: Some(match record.relay {
                    Some(_) => self.relay_url(&record.id),
                    None => url.into(),
                }),
                oauth_redirect_uri: Some(self.local_url("localhost", door::CALLBACK_PATH)),
                credentials,
                ..input
            },
            Target::Stdio { command, args, env } => {
                credentials.env.extend(env);
                ServerInput {
                    transport: "stdio",
                    session_mode: "stateful",
                    command: Some(command),
                    args,
                    credentials,
                    ..input
                }
            }
        }
    }

    fn credentials(&self, server: &str) -> Result<Credentials, DomainError> {
        let path = self.credentials_path();
        let bytes = match fs::read(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Credentials::default()),
            bytes => bytes.map_err(|e| failed(format!("no se pudo leer {}", path.display()), e))?,
        };
        let mut all: BTreeMap<String, Credentials> =
            serde_json::from_slice(&bytes).map_err(|e| {
                let (path, line, column) = (path.display(), e.line(), e.column());
                DomainError::Invalid(format!("{path}: línea {line}, columna {column}"))
            })?;
        Ok(all.remove(server).unwrap_or_default())
    }

    fn credentials_path(&self) -> PathBuf {
        self.dir.join("credentials.json")
    }

    fn explain(&self, record: &Record, error: &jungle::Error) -> DomainError {
        let timed_out = matches!(error, jungle::Error::Transport(e) if e.is_timeout());
        let mut error = error.to_string();
        if let Some(Target::Remote { url }) = &record.target {
            error = target::hide_url(&error, url, &record.endpoint);
        }
        let name = &record.name;
        tracing::warn!("{name}: {error}");
        DomainError::Internal(match &record.target {
            _ if error.contains("exchange OAuth authorization code") => {
                format!("{name} rechazó el inicio de sesión; vuelve a conectar")
            }
            _ if error.contains("OAuth session expired")
                || error.contains("OAuth session not found") =>
            {
                format!("{name}: {LOGIN_EXPIRED}")
            }
            _ if error.contains("dynamic client registration") => format!(
                "{name} pide un cliente OAuth propio; agrega \"{}\" en {}",
                record.id,
                self.credentials_path().display()
            ),
            Some(Target::Stdio { command, .. }) if error.contains("executable file not found") => {
                format!("{name}: falta el comando {command} en el PATH del daemon")
            }
            Some(Target::Stdio { command, .. }) if error.contains("no such file or directory") => {
                format!("{name}: no existe el comando {command}")
            }
            _ if timed_out => format!("{name} no respondió a tiempo"),
            _ => unreachable(name),
        })
    }

    async fn api(&self) -> Result<Jungle, DomainError> {
        self.wanted.send_replace(true);
        let mut phase = self.phase.subscribe();
        let settled = async {
            loop {
                match &*phase.borrow_and_update() {
                    Phase::Ready(api) => return Ok(api.clone()),
                    Phase::Down(reason) => return Err(internal(reason)),
                    Phase::Idle | Phase::Starting => {}
                }
                phase.changed().await.map_err(internal)?;
            }
        };
        timeout(READY_TIMEOUT, settled)
            .await
            .map_err(|_| internal("el gateway no respondió"))?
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
    if let Some(process) = &mut process
        && let Err(e) = process.stop().await
    {
        tracing::warn!("mcpjungle: {e}");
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
                inner.set_phase(Phase::Down(e.to_string()));
                e.to_string()
            }
        };
        *process = None;
        tracing::warn!("mcpjungle: {reason}");
        failures = if started.elapsed() > STABLE_RUN {
            0
        } else {
            failures + 1
        };
        sleep(RESTART_DELAY * 2u32.pow(failures.min(MAX_RESTART_DOUBLINGS))).await;
    }
}

async fn run(inner: &Inner, slot: &mut Option<Process>) -> Result<String, DomainError> {
    let launched = Process::launch(&inner.options.binary, &inner.dir, &inner.gateway).await;
    let process = slot.insert(launched.map_err(|e| failed(e.to_string(), format!("{e:?}")))?);
    let missing = inner.reconcile(&process.api).await?;
    inner.set_phase(Phase::Ready(process.api.clone()));
    let restore = async {
        for id in missing {
            if let Err(e) = inner.connect(&id).await {
                tracing::warn!("{id}: {e}");
            }
        }
        std::future::pending::<String>().await
    };
    let reason = tokio::select! {
        reason = process.until_unhealthy() => reason,
        reason = restore => reason,
        () = inner.relaunch.notified() => "un registro quedó sin respuesta".into(),
        never = inner.expire_logins() => match never {},
    };
    inner.set_phase(Phase::Starting);
    Ok(reason)
}

fn granted(records: &[Record]) -> Vec<&str> {
    let exposed = records.iter().filter(|r| r.connected && r.exposed);
    exposed.map(|r| r.id.as_str()).collect()
}

async fn discover(api: &Jungle, record: &mut Record) -> Result<(), DomainError> {
    let tools = api.tools(&record.id).await?;
    record.discovered(tools.into_iter().map(|t| (t.name, t.description)));
    Ok(())
}

async fn open_without_tools(api: &Jungle, server: &str) -> Result<(), DomainError> {
    api.set_server(server, true).await?;
    api.disable_server_tools(server).await?;
    Ok(())
}

async fn apply_tools(api: &Jungle, record: &Record) -> Result<(), DomainError> {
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
        Command::CompleteAuthorization { .. } | Command::AddServer { .. } => None,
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

fn find<'a>(records: &'a [Record], server: &str) -> Result<&'a Record, DomainError> {
    records
        .iter()
        .find(|r| r.id == server)
        .ok_or_else(|| DomainError::NotFound(server.to_owned()))
}

fn find_mut<'a>(records: &'a mut [Record], server: &str) -> Result<&'a mut Record, DomainError> {
    records
        .iter_mut()
        .find(|r| r.id == server)
        .ok_or_else(|| DomainError::NotFound(server.to_owned()))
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

fn loopback_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .pool_max_idle_per_host(0)
        .build()
        .expect("a client without custom certificates always builds")
}

fn unreachable(name: &str) -> String {
    format!("{name}: no se pudo conectar; revisa el registro del daemon")
}

fn failed(summary: impl Into<String>, detail: impl std::fmt::Display) -> DomainError {
    let summary = summary.into();
    tracing::warn!("{summary}: {detail}");
    DomainError::Internal(summary)
}

fn internal(error: impl std::fmt::Display) -> DomainError {
    DomainError::Internal(error.to_string())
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
