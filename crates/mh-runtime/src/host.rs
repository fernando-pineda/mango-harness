use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use mh_client::Config;
use mh_core::{Ctx, Hub};
use mh_protocol::UnixMs;
use mh_protocol::connectors::GatewayStatus;
use mh_protocol::envelope::ClientKind;
use mh_protocol::settings;
use tokio::process::Command;
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::acp::Launch;
use crate::claude::{CUSTOM_MODEL, Claude, EXECUTABLE};
use crate::error::ProviderError;
use crate::rules::{Cli, Permissions, Rules, Start, Tested};
use crate::{CHIEF, now_ms};

const DAEMON_URL: &str = "MANGO_HARNESS_URL";
const DAEMON_TOKEN: &str = "MANGO_HARNESS_TOKEN";
const ENV_MARK: &str = "mh-login-env";
const LOGIN_LIMIT: Duration = Duration::from_secs(20);
const SHELL_NOISE: &[&str] = &[
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_SSE_PORT",
];

#[derive(Clone, Debug)]
pub struct Options {
    pub env: Option<Vec<(String, String)>>,
    pub daemon: Option<String>,
    pub session_bin: Option<PathBuf>,
    pub sidecar_watchdog: Option<Duration>,
    pub opencode_db: Option<PathBuf>,
    pub opencode_poll: Duration,
    pub idle_stop: Duration,
    pub compact_after: Duration,
    pub compact_min_messages: usize,
    pub turn_idle_timeout: Duration,
    pub background_timeout: Duration,
    pub command_wait: Duration,
    pub follow_up_wait: Duration,
    pub open_timeout: Duration,
    pub voice_timeout: Duration,
    pub checks_every: Duration,
    pub gateway_wait: Duration,
    pub usage_every: Option<Duration>,
    pub presence_every: Duration,
    pub clock: fn() -> UnixMs,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            env: None,
            daemon: None,
            session_bin: None,
            sidecar_watchdog: None,
            opencode_db: None,
            opencode_poll: Duration::from_millis(500),
            idle_stop: Duration::from_secs(10 * 60),
            compact_after: Duration::from_secs(30 * 60),
            compact_min_messages: 4,
            turn_idle_timeout: Duration::from_secs(30 * 60),
            background_timeout: Duration::from_secs(2 * 60 * 60),
            command_wait: Duration::from_secs(10 * 60),
            follow_up_wait: Duration::from_secs(5),
            open_timeout: Duration::from_secs(2 * 60),
            voice_timeout: Duration::from_secs(2 * 60),
            checks_every: Duration::from_secs(60),
            gateway_wait: Duration::from_secs(15),
            usage_every: Some(Duration::from_secs(10 * 60)),
            presence_every: Duration::from_secs(1),
            clock: now_ms,
        }
    }
}

pub(crate) struct Kind {
    pub id: &'static str,
    pub label: &'static str,
    commands: &'static [&'static str],
    env: &'static [(&'static str, &'static str)],
    tested: Option<Tested>,
    pub model_prefix: Option<&'static str>,
}

pub(crate) const KINDS: &[Kind] = &[
    Kind {
        id: "anthropic",
        label: "Anthropic",
        commands: &["claude-agent-acp"],
        env: &[("ENABLE_CLAUDEAI_MCP_SERVERS", "false")],
        tested: Some(Tested {
            cli: Cli::Claude,
            reports: "@agentclientprotocol/claude-agent-acp",
            since: [0, 119, 0],
        }),
        model_prefix: None,
    },
    Kind {
        id: "google",
        label: "Google",
        commands: &["agy acp"],
        env: &[],
        tested: Some(Tested {
            cli: Cli::Antigravity,
            reports: "Antigravity ACP Server",
            since: [1, 6, 1],
        }),
        model_prefix: None,
    },
    Kind {
        id: "openai",
        label: "OpenAI",
        commands: &["codex-acp"],
        env: &[],
        tested: Some(Tested {
            cli: Cli::Codex,
            reports: "@agentclientprotocol/codex-acp",
            since: [2, 18, 0],
        }),
        model_prefix: None,
    },
    Kind {
        id: "opencode",
        label: "OpenCode",
        commands: &["opencode acp"],
        env: &[],
        tested: Some(Tested {
            cli: Cli::OpenCode,
            reports: "OpenCode",
            since: [2, 6, 6],
        }),
        model_prefix: None,
    },
    Kind {
        id: "zcode",
        label: "ZCode",
        commands: &["zcode-acp-server", "zcode-acp server"],
        env: &[
            ("ZCODE_ACP_BACKEND", "zcode"),
            ("ZCODE_ACP_COMPILE", "0"),
            ("ZCODE_ACP_SHOW_COMPLETION_STATUS", "0"),
            ("ZCODE_ACP_REMOTE", "0"),
        ],
        tested: Some(Tested {
            cli: Cli::ZCode,
            reports: "zcode-acp-server",
            since: [0, 118, 5],
        }),
        model_prefix: None,
    },
];

pub(crate) fn canonical_provider(id: &str) -> &str {
    match id {
        "fireworks" => "opencode",
        other => other,
    }
}

pub(crate) fn kind(id: &str) -> Option<&'static Kind> {
    let canonical = canonical_provider(id);
    KINDS.iter().find(|kind| kind.id == canonical)
}

fn tested(id: &str) -> Result<(&'static Kind, &'static Tested), ProviderError> {
    let kind = kind(id).ok_or(ProviderError::Unknown)?;
    let tested = kind.tested.as_ref();
    Ok((kind, tested.ok_or(ProviderError::Off(kind.label))?))
}

pub(crate) struct Server {
    pub name: &'static str,
    pub url: String,
    pub token: Option<String>,
}

pub(crate) struct Pass {
    hub: Arc<dyn Hub>,
    agent: String,
    token: String,
    detaching: Arc<AtomicBool>,
    detachable: bool,
}

impl Drop for Pass {
    fn drop(&mut self) {
        if self.detachable && self.detaching.load(Ordering::Acquire) {
            return;
        }
        self.hub.revoke_agent_token(&self.agent);
    }
}

pub(crate) struct Kept {
    hub: Arc<dyn Hub>,
    agent: String,
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.hub.keeps_a_command(&self.agent, false);
    }
}

pub(crate) struct Host {
    pub ctx: Ctx,
    pub options: Options,
    env: OnceCell<Vec<(String, String)>>,
    claude: Claude,
    stopping: CancellationToken,
    detach_signal: CancellationToken,
    detaching: Arc<AtomicBool>,
    owns_sidecars: bool,
    tasks: TaskTracker,
    detachable: TaskTracker,
}

impl Host {
    pub(crate) fn spawn(&self, work: impl Future<Output = ()> + Send + 'static) {
        let stopping = self.stopping.clone();
        self.tasks.spawn(async move {
            stopping.run_until_cancelled(work).await;
        });
    }

    pub(crate) fn spawn_detachable(&self, work: impl Future<Output = ()> + Send + 'static) {
        let stopping = self.stopping.clone();
        self.detachable.spawn(async move {
            stopping.run_until_cancelled(work).await;
        });
    }

    pub(crate) fn detach_signal(&self) -> CancellationToken {
        self.detach_signal.clone()
    }

    pub(crate) fn detaching_flag(&self) -> Arc<AtomicBool> {
        self.detaching.clone()
    }

    pub(crate) async fn stop(&self) {
        self.stopping.cancel();
        self.tasks.close();
        self.detachable.close();
        tokio::join!(self.tasks.wait(), self.detachable.wait());
        if self.owns_sidecars && !self.detaching.load(Ordering::Acquire) {
            let data_dir = self.ctx.data_dir.clone();
            let _ =
                tokio::task::spawn_blocking(move || crate::sidecar::kill_all_sidecars(&data_dir))
                    .await;
        }
    }

    pub(crate) fn force_stop_sync(&self) {
        self.stopping.cancel();
        self.tasks.close();
        self.detachable.close();
        if self.owns_sidecars && !self.detaching.load(Ordering::Acquire) {
            let _ = crate::sidecar::kill_all_sidecars(&self.ctx.data_dir);
        }
    }

    pub(crate) fn begin_detach(&self) {
        self.detaching.store(true, Ordering::Release);
    }

    pub(crate) async fn detach(&self) {
        self.begin_detach();
        self.detach_signal.cancel();
        self.detachable.close();
        let _ = tokio::time::timeout(Duration::from_secs(5), self.detachable.wait()).await;
        self.stopping.cancel();
        self.tasks.close();
        tokio::join!(self.tasks.wait(), self.detachable.wait());
    }

    pub(crate) fn keep_a_command(&self, agent: &str) -> Kept {
        let hub = self.ctx.hub.clone();
        hub.keeps_a_command(agent, true);
        Kept {
            hub,
            agent: agent.to_owned(),
        }
    }

    pub(crate) fn new(ctx: Ctx, options: Options) -> Self {
        Self::create(ctx, options, true)
    }

    pub(crate) fn new_direct(ctx: Ctx, options: Options) -> Self {
        Self::create(ctx, options, false)
    }

    fn create(ctx: Ctx, options: Options, owns_sidecars: bool) -> Self {
        Self {
            ctx,
            options,
            env: OnceCell::new(),
            claude: Claude::default(),
            stopping: CancellationToken::new(),
            detach_signal: CancellationToken::new(),
            detaching: Arc::new(AtomicBool::new(false)),
            owns_sidecars,
            tasks: TaskTracker::new(),
            detachable: TaskTracker::new(),
        }
    }

    pub(crate) fn settings(&self) -> settings::State {
        self.ctx.hub.snapshot().settings
    }

    pub(crate) fn default_provider(&self) -> String {
        match self.settings().chief.provider.trim() {
            "" => KINDS[0].id.to_owned(),
            provider => canonical_provider(provider).to_owned(),
        }
    }

    pub(crate) fn default_model(&self, provider: &str) -> String {
        let canonical = canonical_provider(provider);
        let providers = self.settings().providers;
        providers
            .iter()
            .find(|config| config.id == canonical)
            .or_else(|| {
                providers
                    .iter()
                    .find(|config| canonical_provider(&config.id) == canonical)
            })
            .map(|config| config.default_model.clone())
            .unwrap_or_default()
    }

    pub(crate) fn default_effort(&self, provider: &str) -> String {
        let canonical = canonical_provider(provider);
        let settings = self.settings();
        let own = settings
            .providers
            .iter()
            .find(|config| config.id == canonical)
            .or_else(|| {
                settings
                    .providers
                    .iter()
                    .find(|config| canonical_provider(&config.id) == canonical)
            })
            .map(|config| config.default_effort.clone())
            .unwrap_or_default();
        if !own.is_empty() {
            own
        } else {
            settings.chief.effort
        }
    }

    pub(crate) async fn env(&self) -> &[(String, String)] {
        self.env
            .get_or_init(|| async {
                let mut env = match &self.options.env {
                    Some(env) => env.clone(),
                    None => with_own_dir(login_env().await),
                };
                env.retain(|(name, _)| name != DAEMON_TOKEN);
                env
            })
            .await
    }

    pub(crate) fn pass(&self, agent: &str) -> Result<Pass, ProviderError> {
        self.issue_pass(agent, true)
    }

    pub(crate) fn pass_ephemeral(&self, agent: &str) -> Result<Pass, ProviderError> {
        self.issue_pass(agent, false)
    }

    fn issue_pass(&self, agent: &str, detachable: bool) -> Result<Pass, ProviderError> {
        let hub = self.ctx.hub.clone();
        let token = hub.issue_agent_token(agent);
        let token = token.ok_or(ProviderError::NoToken)?;
        Ok(Pass {
            hub,
            agent: agent.to_owned(),
            token,
            detaching: self.detaching.clone(),
            detachable,
        })
    }

    pub(crate) async fn launch(
        &self,
        provider: &str,
        model: &str,
        pass: &Pass,
        cwd: PathBuf,
        permissions: Permissions,
    ) -> Result<Launch, ProviderError> {
        let mut command = self.command(provider).await?;
        let (kind, tested) = tested(provider)?;
        let mut env = self.launch_env(kind, pass).await;
        if tested.cli == Cli::Claude {
            let known = self.env().await;
            let installed = self.claude.installed(&command, &cwd, known).await;
            env.extend(installed.map(|cli| (EXECUTABLE.to_owned(), cli.display().to_string())));
            env.extend((!model.is_empty()).then(|| (CUSTOM_MODEL.to_owned(), model.to_owned())));
        }
        let mut start = Start {
            command: &mut command,
            env: &mut env,
            cwd: &cwd,
            data_dir: &self.ctx.data_dir,
        };
        let rules = Rules::apply(kind.label, tested, permissions, &mut start)?;
        Ok(Launch {
            provider: canonical_provider(provider).to_owned(),
            label: kind.label,
            command,
            env,
            cwd,
            rules,
        })
    }

    async fn launch_env(&self, kind: &Kind, pass: &Pass) -> Vec<(String, String)> {
        let mut env = self.env().await.to_vec();
        env.extend(
            kind.env
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned())),
        );
        env.push(("MH_AGENT".to_owned(), pass.agent.clone()));
        env.push((DAEMON_TOKEN.to_owned(), pass.token.clone()));
        env.extend(self.daemon().map(|url| (DAEMON_URL.to_owned(), url)));
        env
    }

    pub(crate) async fn connectors_server(&self) -> Option<Server> {
        self.gateway()
            .await
            .filter(|url| !url.is_empty())
            .map(|url| Server {
                name: "connectors",
                url,
                token: None,
            })
    }

    pub(crate) async fn servers(&self, pass: &Pass) -> Vec<Server> {
        let gateway = self.connectors_server().await;
        let browser = self
            .ctx
            .hub
            .snapshot()
            .browser
            .mcp_path(&pass.agent)
            .filter(|_| pass.agent != CHIEF)
            .and_then(|path| Some(format!("{}{path}", self.daemon()?)))
            .map(|url| Server {
                name: "browser",
                url,
                token: Some(pass.token.clone()),
            });
        gateway.into_iter().chain(browser).collect()
    }

    fn daemon(&self) -> Option<String> {
        if let Some(url) = &self.options.daemon {
            return Some(url.clone());
        }
        Config::load(ClientKind::Cli)
            .inspect_err(|error| tracing::warn!(%error, "a session does not know the daemon"))
            .ok()
            .map(|config| config.endpoint.url(""))
    }

    pub(crate) async fn command(&self, provider: &str) -> Result<Vec<String>, ProviderError> {
        let settings = self.settings();
        let path = path_of(self.env().await).to_owned();
        resolve_command(&settings.providers, provider, &path)
    }

    async fn gateway(&self) -> Option<String> {
        let mut events = self.ctx.hub.subscribe();
        let wait = async {
            loop {
                let connectors = self.ctx.hub.snapshot().connectors;
                match connectors.status {
                    GatewayStatus::Ready => return Some(connectors.gateway_url),
                    GatewayStatus::Down => return None,
                    GatewayStatus::Starting => {}
                }
                if let Err(tokio::sync::broadcast::error::RecvError::Closed) = events.recv().await {
                    return None;
                }
            }
        };
        tokio::time::timeout(self.options.gateway_wait, wait)
            .await
            .unwrap_or_else(|_| {
                tracing::warn!(
                    "the connectors gateway is not ready; the session starts without it"
                );
                None
            })
    }
}

pub(crate) fn path_of(env: &[(String, String)]) -> &str {
    env.iter()
        .rfind(|(key, _)| key == "PATH")
        .map_or("", |(_, value)| value)
}

pub(crate) fn find_program(program: &str, path: &str) -> Option<PathBuf> {
    let candidate = Path::new(program);
    if candidate.components().count() > 1 {
        return candidate.is_file().then(|| candidate.to_owned());
    }
    std::env::split_paths(path)
        .map(|dir| dir.join(program))
        .find(|candidate| candidate.is_file())
}

pub(crate) fn resolve_command(
    configured: &[settings::ProviderConfig],
    provider: &str,
    path: &str,
) -> Result<Vec<String>, ProviderError> {
    let canonical = canonical_provider(provider);
    let config = configured
        .iter()
        .find(|config| config.id == canonical)
        .or_else(|| {
            configured
                .iter()
                .find(|config| canonical_provider(&config.id) == canonical)
        });
    if let Some(kind) = kind(canonical)
        && config.is_some_and(|config| !config.enabled)
    {
        return Err(ProviderError::Disabled(kind.label));
    }
    let (kind, _) = tested(canonical)?;
    let own = config
        .map(|config| config.command.trim())
        .filter(|command| !command.is_empty());
    let candidates = own.map_or_else(|| kind.commands.to_vec(), |command| vec![command]);
    for candidate in candidates {
        let mut words = shlex::split(candidate).ok_or(ProviderError::OpenQuote(kind.label))?;
        if let Some(program) = words.first().and_then(|word| find_program(word, path)) {
            words[0] = program.display().to_string();
            return Ok(words);
        }
    }
    Err(ProviderError::NotInstalled(kind.label))
}

fn own_dir_for_exe(exe: PathBuf) -> Option<PathBuf> {
    mh_update::launch_path(exe).parent().map(Path::to_owned)
}

fn with_own_dir(mut env: Vec<(String, String)>) -> Vec<(String, String)> {
    let own = std::env::current_exe().ok().and_then(own_dir_for_exe);
    if let Some(dir) = own {
        let path = match path_of(&env) {
            "" => dir.display().to_string(),
            path => format!("{}:{path}", dir.display()),
        };
        env.retain(|(key, _)| key != "PATH");
        env.push(("PATH".to_owned(), path));
    }
    env
}

async fn login_env() -> Vec<(String, String)> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_owned());
    let output = Command::new(&shell)
        .args([
            "-l",
            "-i",
            "-c",
            &format!("printf '\\0{ENV_MARK}\\0'; env -0"),
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let env = match tokio::time::timeout(LOGIN_LIMIT, output).await {
        Ok(Ok(output)) => parse_env(&output.stdout),
        Ok(Err(error)) => {
            tracing::warn!(%error, %shell, "cannot read the login environment");
            None
        }
        Err(_) => {
            tracing::warn!(%shell, "the login shell did not answer");
            None
        }
    };
    let mut env = env.unwrap_or_else(|| std::env::vars().collect());
    env.retain(|(key, _)| !SHELL_NOISE.contains(&key.as_str()));
    env
}

fn parse_env(stdout: &[u8]) -> Option<Vec<(String, String)>> {
    let text = String::from_utf8_lossy(stdout);
    let (_, vars) = text.split_once(&format!("\0{ENV_MARK}\0"))?;
    let vars: Vec<_> = vars
        .split('\0')
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
    (!vars.is_empty()).then_some(vars)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mh_protocol::settings::ProviderConfig;

    fn config(id: &str, enabled: bool, command: &str) -> ProviderConfig {
        ProviderConfig {
            id: id.to_owned(),
            enabled,
            command: command.to_owned(),
            default_model: String::new(),
            default_effort: String::new(),
        }
    }

    #[test]
    fn the_login_environment_ignores_what_the_shell_prints_first() {
        let printed = b"welcome\nA=not-env\0mh-login-env\0PATH=/bin\0TWO=a\nb=c\0";
        assert_eq!(
            parse_env(printed).unwrap(),
            [
                ("PATH".to_owned(), "/bin".to_owned()),
                ("TWO".to_owned(), "a\nb=c".to_owned())
            ]
        );
        assert!(parse_env(b"no mark").is_none());
    }

    #[test]
    fn the_owner_command_wins_over_the_default() {
        let command = resolve_command(
            &[config("anthropic", true, "sh -c 'two words'")],
            "anthropic",
            "/bin:/usr/bin",
        )
        .unwrap();
        assert!(command[0].ends_with("/sh"));
        assert_eq!(command[1..], ["-c", "two words"]);
    }

    #[test]
    fn a_disabled_unknown_or_missing_provider_says_why() {
        let reason = |configured: &[ProviderConfig], id: &str| {
            resolve_command(configured, id, "/nonexistent").unwrap_err()
        };
        assert_eq!(
            reason(&[config("openai", false, "")], "openai"),
            ProviderError::Disabled("OpenAI")
        );
        assert_eq!(reason(&[], "other"), ProviderError::Unknown);
        assert_eq!(
            reason(&[], "opencode"),
            ProviderError::NotInstalled("OpenCode")
        );
        assert_eq!(
            reason(&[], "fireworks"),
            ProviderError::NotInstalled("OpenCode")
        );
        assert_eq!(reason(&[], "openai"), ProviderError::NotInstalled("OpenAI"));
        assert_eq!(
            reason(&[config("openai", true, "codex-acp 'bad")], "openai"),
            ProviderError::OpenQuote("OpenAI")
        );
        let openai =
            resolve_command(&[config("openai", true, "sh")], "openai", "/bin:/usr/bin").unwrap();
        assert!(openai[0].ends_with("/sh"));
        assert_eq!(
            reason(&[config("google", true, "agy 'acp")], "google"),
            ProviderError::OpenQuote("Google")
        );
    }

    #[test]
    fn packaged_exe_resolves_path_through_current_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("releases/0.0.13/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("mango-harnessd");
        std::fs::write(&exe, b"").unwrap();
        std::os::unix::fs::symlink("releases/0.0.13", dir.path().join("current")).unwrap();
        assert_eq!(own_dir_for_exe(exe), Some(dir.path().join("current/bin")));
    }
}
