#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mh_core::{Ctx, Domain, Hub, Presence, Sender};
use mh_protocol::agents::{self, Agent};
use mh_protocol::chat::{self, Message, Role};
use mh_protocol::connectors::{self, GatewayStatus};
use mh_protocol::envelope::ClientKind;
use mh_protocol::settings::{self, Project, ProviderConfig};
use mh_protocol::{Event, WorkspaceState, browser, learning};
use mh_runtime::{Agents, Chat, Options, Providers, Runtime};
use mh_store::Store;
use serde_json::Value;
use tokio::sync::broadcast;

pub const LIMIT: Duration = Duration::from_secs(20);
const TICK: Duration = Duration::from_millis(20);
pub const GATEWAY: &str = "http://127.0.0.1:8080/mcp";
pub const OWNER_TOKEN: &str = "token-of-the-owner";
pub const NO_CLAUDE: &str = "/no/real/claude/in/tests";
pub const PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 1,
    0x86, 0, 0, 3, 0x4c, 8, 6, 0, 0, 0,
];
const OWN_SETUP: &[&str] = &[
    "FIREWORKS_API_KEY",
    "XDG_CONFIG_HOME",
    "CLAUDE_CONFIG_DIR",
    "CLAUDE_CODE_EXECUTABLE",
    "INITIAL_AGENT_MODE",
    "DISABLE_MCP_CONFIG_FILTERING",
    "ANTHROPIC_",
    "CODEX_",
    "OPENAI_",
    "OPENCODE_",
    "ZCODE_",
];
const CLIS: [(&str, &str); 5] = [
    ("anthropic", "claude-agent-acp"),
    ("google", "agy"),
    ("openai", "codex-acp"),
    ("opencode", "opencode"),
    ("zcode", "zcode-acp-server"),
];

pub struct OwnerHub {
    store: Store,
    active: AtomicBool,
    looks: AtomicUsize,
    tokens: Mutex<HashMap<String, String>>,
    issued: AtomicUsize,
    kept: Mutex<HashSet<String>>,
    let_go: Mutex<Option<WorkspaceState>>,
}

impl OwnerHub {
    fn new() -> Self {
        Self {
            store: Store::in_memory().unwrap(),
            active: AtomicBool::new(false),
            looks: AtomicUsize::new(0),
            tokens: Mutex::default(),
            issued: AtomicUsize::new(0),
            kept: Mutex::default(),
            let_go: Mutex::default(),
        }
    }

    pub fn state_when_let_go(&self) -> WorkspaceState {
        self.let_go.lock().unwrap().clone().unwrap()
    }

    pub fn keeps(&self, agent: &str) -> bool {
        self.kept.lock().unwrap().contains(agent)
    }

    pub fn token(&self, agent: &str) -> Option<String> {
        self.tokens.lock().unwrap().get(agent).cloned()
    }

    pub fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::SeqCst);
    }

    pub fn looks(&self) -> usize {
        self.looks.load(Ordering::SeqCst)
    }
}

impl Hub for OwnerHub {
    fn emit(&self, event: Event) {
        self.store.emit(event);
    }

    fn snapshot(&self) -> WorkspaceState {
        self.store.snapshot()
    }

    fn subscribe(&self) -> broadcast::Receiver<Arc<(u64, Event)>> {
        self.store.subscribe()
    }

    fn presence(&self) -> Vec<Presence> {
        self.looks.fetch_add(1, Ordering::SeqCst);
        vec![Presence {
            client_id: "desktop".to_owned(),
            client: ClientKind::Desktop,
            device: None,
            active: self.active.load(Ordering::SeqCst),
        }]
    }

    fn issue_agent_token(&self, agent: &str) -> Option<String> {
        let number = self.issued.fetch_add(1, Ordering::SeqCst);
        let mut tokens = self.tokens.lock().unwrap();
        let token = tokens.entry(agent.to_owned());
        Some(token.or_insert(format!("token-{number}")).clone())
    }

    fn revoke_agent_token(&self, agent: &str) {
        self.tokens.lock().unwrap().remove(agent);
    }

    fn keeps_a_command(&self, agent: &str, alive: bool) {
        let mut kept = self.kept.lock().unwrap();
        if alive {
            kept.insert(agent.to_owned());
        } else {
            kept.remove(agent);
            *self.let_go.lock().unwrap() = Some(self.snapshot());
        }
    }
}

struct CleanupGuard {
    data_dir: PathBuf,
    runtime: Arc<Runtime>,
    armed: bool,
}

impl Drop for CleanupGuard {
    fn drop(&mut self) {
        if self.armed {
            self.runtime.force_stop_sync();
            mh_runtime::stop_all_sessions(&self.data_dir);
        }
    }
}

pub struct World {
    cleanup: CleanupGuard,
    pub runtime: Arc<Runtime>,
    pub hub: Arc<OwnerHub>,
    pub options: Options,
    pub dir: tempfile::TempDir,
}

pub fn options() -> Options {
    Options {
        env: Some(
            std::env::vars()
                .filter(|(key, _)| !OWN_SETUP.iter().any(|own| key.starts_with(own)))
                .chain([
                    ("MANGO_HARNESS_TOKEN".to_owned(), OWNER_TOKEN.to_owned()),
                    ("CLAUDE_CODE_EXECUTABLE".to_owned(), NO_CLAUDE.to_owned()),
                ])
                .collect(),
        ),
        daemon: Some("http://127.0.0.1:4871".to_owned()),
        session_bin: Some(PathBuf::from(env!("CARGO_BIN_EXE_mh-session"))),
        gateway_wait: Duration::ZERO,
        usage_every: None,
        ..Options::default()
    }
}

pub fn alive(pid: &str) -> bool {
    let listed = Command::new("ps")
        .args(["-o", "stat=", "-p", pid])
        .output()
        .unwrap();
    let state = String::from_utf8(listed.stdout).unwrap();
    !state.trim().is_empty() && !state.starts_with('Z')
}

pub fn git(repo: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn state(dir: &Path, caps: &str) -> WorkspaceState {
    let repo = dir.join("shield");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(dir.join("fake")).unwrap();
    std::fs::write(dir.join("fake/forbidden"), OWNER_TOKEN).unwrap();
    git(&repo, &["init", "--quiet", "--initial-branch=main"]);
    std::fs::write(repo.join("policy.sql"), "using (true);\nkeep\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "--quiet", "-m", "first"]);

    let mut state = WorkspaceState::default();
    let home = dir.join("fake");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(dir.join("home")).unwrap();
    state.settings.chief.name = "Chief".to_owned();
    state.settings.chief.provider = "anthropic".to_owned();
    state.settings.providers = CLIS
        .map(|(id, cli)| {
            let program = bin.join(cli);
            symlink(env!("CARGO_BIN_EXE_mh-fake-agent"), &program).unwrap();
            ProviderConfig {
                id: id.to_owned(),
                enabled: matches!(id, "anthropic" | "google"),
                command: format!("'{}' acp '{}' {caps}", program.display(), home.display()),
                default_model: String::new(),
                default_effort: String::new(),
            }
        })
        .to_vec();
    state.settings.projects = vec![Project {
        id: "shield".to_owned(),
        name: "Shield".to_owned(),
        path: repo.display().to_string(),
        instructions: "Usa RLS en cada tabla.".to_owned(),
    }];
    state.settings.rules.auto_compact = true;
    state.settings.rules.compact_threshold_pct = 80;
    state.connectors.gateway_url = GATEWAY.to_owned();
    state.connectors.status = GatewayStatus::Ready;
    state
}

fn seed(hub: &OwnerHub, state: WorkspaceState) {
    let settings = state.settings;
    let mut events = vec![
        Event::Settings(settings::Event::Chief(settings.chief)),
        Event::Settings(settings::Event::Rules(settings.rules)),
        Event::Connectors(connectors::Event::Gateway {
            url: state.connectors.gateway_url,
            status: state.connectors.status,
        }),
        Event::Browser(browser::Event::McpPublished {
            path: state.browser.mcp,
        }),
    ];
    let providers = settings.providers.into_iter();
    events.extend(providers.map(|config| Event::Settings(settings::Event::Provider(config))));
    let profiles = settings.agents.iter().cloned();
    events.extend(
        profiles.map(|profile| Event::Settings(settings::Event::AgentUpserted(Box::new(profile)))),
    );
    let groups = state.agents.groups.iter().cloned();
    events.extend(groups.map(|group| Event::Agents(agents::Event::GroupUpserted(Box::new(group)))));
    let agents = state.agents.agents.into_iter().map(Box::new);
    events.extend(agents.map(|agent| Event::Agents(agents::Event::AgentUpserted(agent))));
    let projects = settings.projects.into_iter();
    events.extend(projects.map(|it| Event::Settings(settings::Event::ProjectUpserted(it))));
    events.extend(state.learning.active_tasks.into_iter().map(|agent| {
        Event::Learning(learning::Event::ReviewStarted {
            agent,
            provider: String::new(),
            model: String::new(),
        })
    }));
    for event in events {
        hub.emit(event);
    }
}

impl World {
    pub async fn new(caps: &str) -> Self {
        Self::with(caps, options(), |_| {}).await
    }

    pub async fn with(
        caps: &str,
        mut options: Options,
        change: impl FnOnce(&mut WorkspaceState),
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home").display().to_string();
        let env = options.env.get_or_insert_default();
        env.push(("HOME".to_owned(), home));
        let mut state = state(dir.path(), caps);
        change(&mut state);
        let hub = Arc::new(OwnerHub::new());
        seed(&hub, state);
        Self::start(dir, hub, options).await
    }

    async fn start(dir: tempfile::TempDir, hub: Arc<OwnerHub>, options: Options) -> Self {
        let data_dir = dir.path().join("data");
        let ctx = Ctx {
            data_dir: data_dir.clone(),
            hub: hub.clone(),
        };
        let runtime = Arc::new(Runtime::with_options(ctx, options.clone()));
        let cleanup = CleanupGuard {
            data_dir,
            runtime: runtime.clone(),
            armed: true,
        };
        Chat(runtime.clone()).start().await.unwrap();
        Agents(runtime.clone()).start().await.unwrap();
        Providers(runtime.clone()).start().await.unwrap();
        Self {
            cleanup,
            runtime,
            hub,
            options,
            dir,
        }
    }

    pub async fn stop(&self) {
        Chat(self.runtime.clone()).stop().await;
    }

    pub async fn detach(&self) {
        Chat(self.runtime.clone()).detach().await;
    }

    pub async fn detach_into_parts(mut self) -> (tempfile::TempDir, Arc<OwnerHub>, Options) {
        self.detach().await;
        self.cleanup.armed = false;
        let Self {
            cleanup,
            dir,
            hub,
            options,
            runtime,
        } = self;
        drop(cleanup);
        drop(runtime);
        assert_eq!(Arc::strong_count(&hub), 1, "detach left work running");
        (dir, hub, options)
    }

    pub async fn resume_from_parts(
        dir: tempfile::TempDir,
        hub: Arc<OwnerHub>,
        options: Options,
    ) -> Self {
        Self::start(dir, hub, options).await
    }

    pub async fn restart(mut self, change: impl FnOnce(&mut WorkspaceState)) -> Self {
        self.stop().await;
        self.cleanup.armed = false;
        let Self {
            cleanup,
            dir,
            hub,
            options,
            runtime,
        } = self;
        drop(cleanup);
        drop(runtime);
        assert_eq!(Arc::strong_count(&hub), 1, "stop left work running");
        let mut state = hub.snapshot();
        change(&mut state);
        seed(&hub, state);
        Self::start(dir, hub, options).await
    }

    pub fn ctx(&self) -> Ctx {
        Ctx {
            data_dir: self.data(),
            hub: self.hub.clone(),
        }
    }

    pub fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    pub fn repo(&self) -> PathBuf {
        self.dir.path().join("shield")
    }

    pub fn state(&self) -> WorkspaceState {
        self.hub.snapshot()
    }

    pub async fn asked(&self, method: &str) {
        self.until(method, |_| {
            (!self.requests(method).is_empty()).then_some(())
        })
        .await;
    }

    pub fn open_the_provider(&self) {
        std::fs::write(self.dir.path().join("fake/open"), "").unwrap();
    }

    pub fn reach(&self, point: &str) {
        std::fs::write(self.dir.path().join("fake").join(point), "").unwrap();
    }

    pub fn record(&self, key: &str) -> Value {
        let record = self.data().join("sessions").join(key).join("session.json");
        serde_json::from_slice(&std::fs::read(record).unwrap()).unwrap()
    }

    pub fn transcript(&self, key: &str) -> Vec<String> {
        let lines = mh_runtime::transcript(&self.data(), key).unwrap();
        lines.into_iter().map(|line| line.text).collect()
    }

    pub fn hold_the_provider(&self) {
        std::fs::remove_file(self.dir.path().join("fake/open")).unwrap();
    }

    pub fn script(&self, text: &str) {
        std::fs::write(self.dir.path().join("fake/script"), text).unwrap();
    }

    pub async fn chat_as_the_chief(
        &self,
        command: chat::Command,
    ) -> Result<(), mh_core::DomainError> {
        let chief = Sender::Agent("chief".to_owned());
        let chat = Chat(self.runtime.clone());
        chat.handle_from(chief, command).await
    }

    pub async fn chat(&self, command: chat::Command) {
        Chat(self.runtime.clone()).handle(command).await.unwrap();
    }

    pub async fn send(&self, text: &str) {
        self.chat(chat::Command::Send {
            text: text.to_owned(),
            reply_to: None,
            attachments: Vec::new(),
        })
        .await;
    }

    pub async fn ask(&self, text: &str) -> Message {
        self.send(text).await;
        self.idle().await
    }

    pub async fn idle(&self) -> Message {
        self.until("the Chief to finish", |state| {
            (!state.chat.chief_busy).then(|| state.chat.messages.last().cloned())
        })
        .await
        .filter(|message| message.role == Role::Chief)
        .expect("the Chief answered")
    }

    pub async fn agents(&self, command: agents::Command) -> Result<(), mh_core::DomainError> {
        Agents(self.runtime.clone()).handle(command).await
    }

    pub async fn send_journey_comments(&self, journey: &str) -> Result<(), mh_core::DomainError> {
        Agents(self.runtime.clone())
            .send_journey_comments(&Sender::Owner, journey)
            .await
    }

    pub async fn agents_as_the_chief(
        &self,
        command: agents::Command,
    ) -> Result<(), mh_core::DomainError> {
        let chief = Sender::Agent("chief".to_owned());
        let agents = Agents(self.runtime.clone());
        agents.handle_from(chief, command).await
    }

    pub async fn agents_from(
        &self,
        sender: Sender,
        command: agents::Command,
    ) -> Result<(), mh_core::DomainError> {
        Agents(self.runtime.clone())
            .handle_from(sender, command)
            .await
    }

    pub async fn dispatch(&self, task: &str) -> Agent {
        self.agents(agents::Command::Dispatch {
            project: "#shield".to_owned(),
            task: task.to_owned(),
            provider: None,
            model: None,
            effort: None,
            agent_profile: None,
            name: None,
            avatar: None,
            parent: None,
        })
        .await
        .unwrap();
        self.state().agents.agents.last().unwrap().clone()
    }

    pub async fn agent(&self, id: &str, status: agents::Status) -> Agent {
        let what = format!("{id} to be {status:?}");
        self.until(&what, |state| {
            state
                .agents
                .agents
                .iter()
                .find(|agent| agent.id == id && agent.status == status)
                .cloned()
        })
        .await
    }

    pub async fn until<T>(
        &self,
        what: &str,
        mut check: impl FnMut(&WorkspaceState) -> Option<T>,
    ) -> T {
        let mut events = self.hub.subscribe();
        let wait = async {
            loop {
                if let Some(found) = check(&self.state()) {
                    return found;
                }
                tokio::select! {
                    event = events.recv() => drop(event.expect("the hub is alive")),
                    () = tokio::time::sleep(TICK) => {}
                }
            }
        };
        match tokio::time::timeout(LIMIT, wait).await {
            Ok(found) => found,
            Err(_) => panic!("timed out waiting for {what}: {:#?}", self.state().agents),
        }
    }

    pub async fn gone(&self, pid: &str) {
        self.until("the process to be gone", |_| (!alive(pid)).then_some(()))
            .await;
    }

    pub async fn revoked(&self, agent: &str) {
        let gone = |_: &_| self.hub.token(agent).is_none().then_some(());
        self.until("the token to be revoked", gone).await;
    }

    pub fn requests(&self, method: &str) -> Vec<Value> {
        let log = self.dir.path().join("fake/requests.jsonl");
        std::fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|message| message["method"] == method)
            .map(|message| message["params"].clone())
            .collect()
    }

    pub fn prompts(&self) -> Vec<String> {
        self.requests("session/prompt")
            .iter()
            .map(|params| {
                params["prompt"][0]["text"]
                    .as_str()
                    .unwrap_or("")
                    .to_owned()
            })
            .collect()
    }

    pub fn agent_messages(&self, id: &str) -> usize {
        self.state()
            .agents
            .agents
            .iter()
            .find(|agent| agent.id == id)
            .map_or(0, |agent| agent.messages.len())
    }
}

pub async fn gated(world: &World) -> Agent {
    let agent = world
        .dispatch("!run printf 'using (org);\\nkeep\\n' > policy.sql\n!run echo x > other.txt\n!say Falta tu aprobación.")
        .await;
    world.agent(&agent.id, agents::Status::Done).await;
    world
        .agents(agents::Command::OpenGate(Box::new(agents::GateRequest {
            agent: agent.id.clone(),
            title: "Políticas RLS".to_owned(),
            summary: "Activa RLS".to_owned(),
            facts: vec![agents::GateFact {
                text: "1 política".to_owned(),
                warn: false,
            }],
            paths: vec!["policy.sql".to_owned()],
        })))
        .await
        .unwrap();
    world.agent(&agent.id, agents::Status::Gate).await
}
