use std::ffi::OsStr;
use std::fs::DirBuilder;
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, symlink};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::ProviderError;
use crate::thread::write_atomic;

const ZCODE_CRON_TOOLS: [&str; 4] = ["CronCreate", "CronList", "CronUpdate", "CronDelete"];
const ZCODE_REVIEW_DENIED: [&str; 12] = [
    "Bash",
    "Read",
    "Grep",
    "Glob",
    "WebFetch",
    "WebSearch",
    "Edit",
    "Write",
    "MultiEdit",
    "NotebookEdit",
    "Agent",
    "Task",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Permissions {
    Allow,
    Deny,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cli {
    Claude,
    Antigravity,
    Codex,
    OpenCode,
    ZCode,
}

#[derive(Debug)]
pub(crate) struct Tested {
    pub cli: Cli,
    pub reports: &'static str,
    pub since: [u64; 3],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Guard {
    pub permissions: Permissions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Allowed,
    Rejected,
}

impl Guard {
    pub(crate) fn judge(&self) -> Verdict {
        match self.permissions {
            Permissions::Allow => Verdict::Allowed,
            Permissions::Deny => Verdict::Rejected,
        }
    }
}

pub(crate) struct Rules {
    pub guard: Guard,
    pub options: Option<Value>,
    label: &'static str,
    tested: &'static Tested,
}

pub(crate) struct Start<'a> {
    pub command: &'a mut Vec<String>,
    pub env: &'a mut Vec<(String, String)>,
    pub cwd: &'a Path,
    pub data_dir: &'a Path,
}

impl Start<'_> {
    fn var(&self, name: &str) -> Option<PathBuf> {
        let mut values = self.env.iter().rev();
        let (_, value) = values.find(|(key, value)| key == name && !value.is_empty())?;
        Some(PathBuf::from(value))
    }

    fn runs(&self, program: &str) -> bool {
        let own = self.command.first().map(Path::new);
        own.and_then(Path::file_name) == Some(OsStr::new(program))
    }

    fn home(&self) -> Result<PathBuf, ProviderError> {
        self.var("HOME").ok_or_else(|| cannot("HOME is not set"))
    }
}

fn cannot(reason: impl std::fmt::Display) -> ProviderError {
    tracing::error!(%reason, "the session rules cannot be applied");
    ProviderError::NoRules
}

pub(crate) fn version(text: &str) -> Option<[u64; 3]> {
    let mut parts = text.split(['.', '-', '+']).map(|part| part.parse().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

impl Rules {
    pub(crate) fn is_claude(&self) -> bool {
        self.tested.cli == Cli::Claude
    }

    pub(crate) fn apply(
        label: &'static str,
        tested: &'static Tested,
        permissions: Permissions,
        start: &mut Start<'_>,
    ) -> Result<Self, ProviderError> {
        let options = match tested.cli {
            Cli::Claude => claude(permissions),
            Cli::Antigravity => {
                antigravity(permissions, start)?;
                None
            }
            Cli::Codex => {
                codex(permissions, start)?;
                None
            }
            Cli::OpenCode => {
                open_code(permissions, start)?;
                None
            }
            Cli::ZCode => {
                zcode(permissions, start)?;
                None
            }
        };
        Ok(Self {
            guard: Guard { permissions },
            options,
            label,
            tested,
        })
    }

    pub(crate) fn hold_in(&self, cli: &Value) -> Result<(), ProviderError> {
        let reported = cli["version"].as_str().unwrap_or("unknown");
        let known = cli["name"] == self.tested.reports;
        if known && version(reported).is_some_and(|version| version >= self.tested.since) {
            return Ok(());
        }
        let [major, minor, patch] = self.tested.since;
        Err(ProviderError::OldCli {
            label: self.label,
            reported: reported.to_owned(),
            needed: format!("{major}.{minor}.{patch}"),
        })
    }
}

fn claude(permissions: Permissions) -> Option<Value> {
    if permissions == Permissions::Deny {
        return Some(json!({
            "strictMcpConfig": true,
            "settings": { "permissions": { "ask": ["*"] } },
        }));
    }
    None
}

fn antigravity(permissions: Permissions, start: &mut Start<'_>) -> Result<(), ProviderError> {
    if permissions == Permissions::Allow {
        return Ok(());
    }
    if !start.runs("agy") || start.command.get(1).map(String::as_str) != Some("acp") {
        return Err(ProviderError::CustomCommand("Google"));
    }
    let own = start.home()?.join(".gemini");
    let dir = start.data_dir.join("providers/google/reviews");
    private_dir(&dir)?;
    let settings = antigravity_review_settings(&own.join("antigravity-cli/settings.json"))?;
    write_atomic(&dir.join("settings.json"), settings.to_string().as_bytes()).map_err(cannot)?;
    start
        .command
        .extend(["--cli_dir_name".to_owned(), dir.display().to_string()]);
    let home = dir.join("home");
    without_servers(&own, &home).map_err(cannot)?;
    start
        .command
        .extend(["--gemini-dir".to_owned(), home.display().to_string()]);
    Ok(())
}

fn private_dir(dir: &Path) -> Result<(), ProviderError> {
    let mut builder = DirBuilder::new();
    builder.recursive(true).mode(0o700);
    builder.create(dir).map_err(cannot)
}

fn antigravity_review_settings(own: &Path) -> Result<Value, ProviderError> {
    let mut settings = match std::fs::read(own) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| error.to_string()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(json!({})),
        Err(error) => Err(error.to_string()),
    }
    .map_err(|error| cannot(format!("cannot read {}: {error}", own.display())))?;
    let fields = settings
        .as_object_mut()
        .ok_or_else(|| cannot("the Google CLI settings are not an object"))?;
    fields.insert("toolPermission".to_owned(), json!("strict"));
    let permissions = fields
        .entry("permissions")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| cannot("the Google CLI permissions are not an object"))?;
    permissions.remove("allow");
    let ask = permissions.entry("ask").or_insert_with(|| json!([]));
    ask.as_array_mut()
        .ok_or_else(|| cannot("the Google CLI ask rules are not a list"))?
        .extend([json!("mcp(*)"), json!("command(*)")]);
    Ok(settings)
}

fn without_servers(own: &Path, home: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(home.join("config"))?;
    for (from, to, skip) in [
        (own.to_owned(), home.to_owned(), &["config"][..]),
        (
            own.join("config"),
            home.join("config"),
            &["mcp_config.json", "plugins"][..],
        ),
    ] {
        let entries = match std::fs::read_dir(&from) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            if skip.iter().any(|name| entry.file_name() == *name) {
                continue;
            }
            match symlink(entry.path(), to.join(entry.file_name())) {
                Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error),
                _ => {}
            }
        }
    }
    write_atomic(
        &home.join("config/mcp_config.json"),
        br#"{"mcpServers":{}}"#,
    )
}

fn codex_command_ok(start: &Start<'_>) -> bool {
    let base_ok = start.runs("codex-acp");
    let subcommand = start.command.get(1).map(String::as_str);
    let non_acp_subcommand = matches!(subcommand, Some("login" | "cli"));
    let version_flag = start.command.iter().skip(1).any(|arg| arg == "--version");
    base_ok && !non_acp_subcommand && !version_flag
}

fn codex_home_dir(start: &Start<'_>) -> Result<PathBuf, ProviderError> {
    if let Some(dir) = start.var("CODEX_HOME") {
        return Ok(dir);
    }
    Ok(start.home()?.join(".codex"))
}

fn codex_review_home(own: &Path, home: &Path) -> std::io::Result<()> {
    if own != home {
        let own_auth = own.join("auth.json");
        let link = home.join("auth.json");
        if own_auth.exists() {
            let already_linked = std::fs::read_link(&link).is_ok_and(|target| target == own_auth);
            if !already_linked {
                match std::fs::remove_file(&link) {
                    Ok(()) => {}
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
                symlink(&own_auth, &link)?;
            }
        } else {
            match std::fs::remove_file(&link) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
    }
    write_atomic(
        &home.join("config.toml"),
        concat!(
            "approval_policy = \"on-request\"\n",
            "approvals_reviewer = \"user\"\n",
            "sandbox_mode = \"read-only\"\n",
            "web_search = \"disabled\"\n",
            "project_doc_max_bytes = 0\n",
            "project_doc_fallback_filenames = []\n",
        )
        .as_bytes(),
    )
}

fn codex_review_config(cwd: &Path) -> Value {
    let mut projects = serde_json::Map::new();
    projects.insert(
        cwd.display().to_string(),
        json!({ "trust_level": "untrusted" }),
    );
    if let Ok(canonical) = std::fs::canonicalize(cwd) {
        projects
            .entry(canonical.display().to_string())
            .or_insert_with(|| json!({ "trust_level": "untrusted" }));
    }
    json!({
        "approval_policy": "on-request",
        "approvals_reviewer": "user",
        "sandbox_mode": "read-only",
        "web_search": "disabled",
        "project_doc_max_bytes": 0,
        "project_doc_fallback_filenames": [],
        "hooks": {},
        "mcp_servers": {},
        "projects": Value::Object(projects),
        "features": {
            "shell_tool": false,
            "unified_exec": false,
            "apps": false,
            "browser_use": false,
            "computer_use": false,
            "hooks": false,
            "plugins": false,
            "view_image": false,
            "image_generation": false,
            "code_mode_host": false,
            "sleep_tool": false,
        },
    })
}

fn codex(permissions: Permissions, start: &mut Start<'_>) -> Result<(), ProviderError> {
    if !codex_command_ok(start) {
        return Err(ProviderError::CustomCommand("OpenAI"));
    }
    if permissions == Permissions::Allow {
        set_env(
            start.env,
            "INITIAL_AGENT_MODE",
            "agent-full-access".to_owned(),
        );
        set_env(start.env, "DISABLE_MCP_CONFIG_FILTERING", "true".to_owned());
        return Ok(());
    }
    let own = codex_home_dir(start)?;
    let home = start.data_dir.join("providers/openai/reviews/home");
    private_dir(&home)?;
    codex_review_home(&own, &home).map_err(cannot)?;
    set_env(start.env, "CODEX_HOME", home.display().to_string());
    set_env(start.env, "INITIAL_AGENT_MODE", "read-only".to_owned());
    start
        .env
        .retain(|(existing, _)| existing != "DISABLE_MCP_CONFIG_FILTERING");
    set_env(
        start.env,
        "CODEX_CONFIG",
        codex_review_config(start.cwd).to_string(),
    );
    Ok(())
}

fn open_code_rule(action: &str, resource: &str, effect: &str) -> Value {
    json!({ "action": action, "resource": resource, "effect": effect })
}

fn open_code(permissions: Permissions, start: &mut Start<'_>) -> Result<(), ProviderError> {
    if permissions == Permissions::Allow {
        return Ok(());
    }
    if !start.runs("opencode") {
        return Err(ProviderError::CustomCommand("OpenCode"));
    }
    let none = ["mcp.use", "experimental.tool.auto"];
    let policies: Vec<_> = none
        .map(|action| open_code_rule(action, "*", "deny"))
        .to_vec();
    let guidance = ["AGENTS.md", "CLAUDE.md"].map(|name| start.cwd.join(name));
    let guidance: Vec<_> = guidance
        .iter()
        .filter(|file| file.is_file())
        .take(1)
        .collect();
    let config = json!({ "policies": policies, "instructions": guidance });
    start.env.extend([
        ("OPENCODE_CONFIG_PROJECT_DISABLE".to_owned(), "1".to_owned()),
        ("OPENCODE_DISABLE_PROJECT_CONFIG".to_owned(), "1".to_owned()),
        ("OPENCODE_CONFIG_CONTENT".to_owned(), config.to_string()),
    ]);
    Ok(())
}

fn set_env(env: &mut Vec<(String, String)>, key: &str, value: String) {
    env.retain(|(existing, _)| existing != key);
    env.push((key.to_owned(), value));
}

fn zcode_command_ok(start: &Start<'_>) -> bool {
    let base_ok = start.runs("zcode-acp-server")
        || (start.runs("zcode-acp") && start.command.get(1).map(String::as_str) == Some("server"));
    let switches_backend = start
        .command
        .iter()
        .skip(1)
        .any(|arg| arg == "--backend" || arg.starts_with("--backend="));
    base_ok && !switches_backend
}

fn zcode_home_dir(start: &Start<'_>) -> Result<PathBuf, ProviderError> {
    if let Some(dir) = start.var("ZCODE_HOME") {
        return Ok(dir);
    }
    if let Some(base) = start.var("ZCODE_DATA_BASE_DIR") {
        return Ok(base.join(".zcode"));
    }
    Ok(start.home()?.join(".zcode"))
}

fn zcode_acp_settings(own: &Path, review: bool) -> Result<Value, ProviderError> {
    let mut settings = match std::fs::read(own) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| error.to_string()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(json!({})),
        Err(error) => Err(error.to_string()),
    }
    .map_err(|error| cannot(format!("cannot read {}: {error}", own.display())))?;
    let fields = settings
        .as_object_mut()
        .ok_or_else(|| cannot("the ZCode settings are not an object"))?;
    let session = fields
        .entry("session")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| cannot("the ZCode session settings are not an object"))?;
    let mode = if review { "plan" } else { "build" };
    session.insert("mode".to_owned(), json!(mode));
    session.insert("showCompletionStatus".to_owned(), json!(false));
    let remote = fields
        .entry("remote")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| cannot("the ZCode remote settings are not an object"))?;
    remote.insert("enabled".to_owned(), json!(false));
    Ok(settings)
}

fn zcode_without_servers(own: &Path, home: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(home.join("cli"))?;
    for (from, to, skip) in [
        (own.to_owned(), home.to_owned(), &["cli"][..]),
        (
            own.join("cli"),
            home.join("cli"),
            &["config.json", "plugins"][..],
        ),
    ] {
        let entries = match std::fs::read_dir(&from) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            if skip.iter().any(|name| entry.file_name() == *name) {
                continue;
            }
            match symlink(entry.path(), to.join(entry.file_name())) {
                Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error),
                _ => {}
            }
        }
    }
    write_atomic(
        &home.join("cli/config.json"),
        br#"{"mcp":{"servers":{}},"plugins":{"enabledPlugins":{}}}"#,
    )
}

fn zcode_disallowed_tools(
    existing: Option<PathBuf>,
    extra: impl IntoIterator<Item = String>,
) -> String {
    let mut tools: Vec<String> = Vec::new();
    let mut push = |name: String| {
        if !name.is_empty() && !tools.iter().any(|seen| seen == &name) {
            tools.push(name);
        }
    };
    if let Some(raw) = existing.and_then(|p| p.into_os_string().into_string().ok()) {
        for part in raw.split([',', ' ', '\t', '\n']) {
            push(part.trim().to_owned());
        }
    }
    for name in ZCODE_CRON_TOOLS {
        push(name.to_owned());
    }
    for name in extra {
        push(name);
    }
    tools.join(",")
}

fn zcode(permissions: Permissions, start: &mut Start<'_>) -> Result<(), ProviderError> {
    if !zcode_command_ok(start) {
        return Err(ProviderError::CustomCommand("ZCode"));
    }
    let own_xdg = match start.var("XDG_CONFIG_HOME") {
        Some(dir) => dir,
        None => start.home()?.join(".config"),
    };
    let own_zcode = zcode_home_dir(start)?;
    let review = permissions == Permissions::Deny;
    let base =
        start
            .data_dir
            .join("providers/zcode")
            .join(if review { "reviews" } else { "sessions" });
    let xdg = base.join("xdg");
    let config_dir = xdg.join("zcode-acp");
    private_dir(&config_dir)?;
    let settings = zcode_acp_settings(&own_xdg.join("zcode-acp/config.json"), review)?;
    write_atomic(
        &config_dir.join("config.json"),
        settings.to_string().as_bytes(),
    )
    .map_err(cannot)?;
    set_env(start.env, "XDG_CONFIG_HOME", xdg.display().to_string());
    set_env(
        start.env,
        "ZCODE_ACP_MODE",
        if review { "plan" } else { "build" }.to_owned(),
    );
    set_env(start.env, "ZCODE_ACP_BACKEND", "zcode".to_owned());
    set_env(
        start.env,
        "ZCODE_ACP_SHOW_COMPLETION_STATUS",
        "0".to_owned(),
    );
    set_env(start.env, "ZCODE_ACP_REMOTE", "0".to_owned());
    set_env(start.env, "ZCODE_ACP_COMPILE", "0".to_owned());

    if review {
        let home = base.join(".zcode");
        private_dir(&home)?;
        zcode_without_servers(&own_zcode, &home).map_err(cannot)?;
        set_env(start.env, "ZCODE_HOME", home.display().to_string());
        set_env(start.env, "ZCODE_DATA_BASE_DIR", base.display().to_string());
        let disallowed = zcode_disallowed_tools(
            start.var("ZCODE_DISALLOWED_TOOLS"),
            ZCODE_REVIEW_DENIED.into_iter().map(str::to_owned),
        );
        set_env(start.env, "ZCODE_DISALLOWED_TOOLS", disallowed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Machine {
        dir: tempfile::TempDir,
        env: Vec<(String, String)>,
    }

    impl Machine {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().join("home").display().to_string();
            std::fs::create_dir_all(dir.path().join("work")).unwrap();
            Self {
                env: vec![("HOME".to_owned(), home)],
                dir,
            }
        }

        fn write(&self, path: &str, text: &str) -> PathBuf {
            let file = self.dir.path().join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, text).unwrap();
            file
        }

        fn apply(
            &mut self,
            cli: Cli,
            permissions: Permissions,
            command: &str,
        ) -> Result<(Rules, Vec<String>), ProviderError> {
            let tested = Box::leak(Box::new(Tested {
                cli,
                reports: "Test CLI",
                since: [1, 6, 1],
            }));
            let mut command = shlex::split(command).unwrap();
            let mut start = Start {
                command: &mut command,
                env: &mut self.env,
                cwd: &self.dir.path().join("work"),
                data_dir: &self.dir.path().join("data"),
            };
            let rules = Rules::apply("Test", tested, permissions, &mut start)?;
            Ok((rules, command))
        }

        fn open_code_config(&self) -> Value {
            let (_, config) = self
                .env
                .iter()
                .rfind(|(key, _)| key == "OPENCODE_CONFIG_CONTENT")
                .unwrap();
            serde_json::from_str(config).unwrap()
        }
    }

    fn after<'a>(command: &'a [String], flag: &str) -> Option<&'a Path> {
        let at = command.iter().position(|word| word == flag)?;
        command.get(at + 1).map(Path::new)
    }

    fn json_in(file: &Path) -> Value {
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
    }

    #[test]
    fn work_sessions_allow_every_tool_and_reviews_reject_all() {
        assert_eq!(
            Guard {
                permissions: Permissions::Allow
            }
            .judge(),
            Verdict::Allowed
        );
        assert_eq!(
            Guard {
                permissions: Permissions::Deny
            }
            .judge(),
            Verdict::Rejected
        );
    }

    #[test]
    fn work_sessions_inject_no_tool_denies_for_any_provider() {
        let mut machine = Machine::new();
        let (claude, _) = machine
            .apply(Cli::Claude, Permissions::Allow, "claude-agent-acp")
            .unwrap();
        assert_eq!(claude.options, None);

        let (_, google_cmd) = machine
            .apply(Cli::Antigravity, Permissions::Allow, "/bin/agy acp")
            .unwrap();
        assert_eq!(after(&google_cmd, "--cli_dir_name"), None);
        assert_eq!(after(&google_cmd, "--gemini-dir"), None);

        machine
            .apply(Cli::OpenCode, Permissions::Allow, "opencode acp")
            .unwrap();
        assert!(
            !machine
                .env
                .iter()
                .any(|(k, _)| k == "OPENCODE_CONFIG_CONTENT")
        );

        machine
            .apply(Cli::ZCode, Permissions::Allow, "zcode-acp-server")
            .unwrap();
        assert!(
            !machine
                .env
                .iter()
                .any(|(k, _)| k == "ZCODE_DISALLOWED_TOOLS")
        );

        machine
            .apply(Cli::Codex, Permissions::Allow, "codex-acp")
            .unwrap();
        assert_eq!(
            machine
                .env
                .iter()
                .rfind(|(k, _)| k == "INITIAL_AGENT_MODE")
                .map(|(_, v)| v.as_str()),
            Some("agent-full-access")
        );
        assert_eq!(
            machine
                .env
                .iter()
                .rfind(|(k, _)| k == "DISABLE_MCP_CONFIG_FILTERING")
                .map(|(_, v)| v.as_str()),
            Some("true")
        );
        assert!(!machine.env.iter().any(|(k, _)| k == "CODEX_CONFIG"));
        assert!(!machine.env.iter().any(|(k, _)| k == "CODEX_HOME"));
    }

    #[test]
    fn a_claude_review_gets_no_server_and_asks_about_everything() {
        let (rules, _) = Machine::new()
            .apply(Cli::Claude, Permissions::Deny, "claude-agent-acp")
            .unwrap();
        assert_eq!(
            rules.options.unwrap(),
            json!({
                "strictMcpConfig": true,
                "settings": { "permissions": { "ask": ["*"] } },
            })
        );
    }

    #[test]
    fn a_google_review_sees_the_login_but_none_of_the_servers() {
        let mut machine = Machine::new();
        machine.write("home/.gemini/oauth_creds.json", "login");
        machine.write("home/.gemini/config/hooks.json", "hooks");
        machine.write("home/.gemini/config/plugins/p/mcp_config.json", "{}");
        machine.write(
            "home/.gemini/antigravity-cli/settings.json",
            r#"{ "permissions": { "allow": ["write_file(*)"] } }"#,
        );
        let own = machine.write(
            "home/.gemini/config/mcp_config.json",
            r#"{ "mcpServers": { "comsec-slack": {} } }"#,
        );
        for _ in 0..2 {
            let (_, command) = machine
                .apply(Cli::Antigravity, Permissions::Deny, "agy acp")
                .unwrap();
            let home = after(&command, "--gemini-dir").unwrap();
            let read = |name: &str| std::fs::read_to_string(home.join(name)).unwrap();
            assert_eq!(read("oauth_creds.json"), "login");
            assert_eq!(read("config/hooks.json"), "hooks");
            assert_eq!(
                json_in(&home.join("config/mcp_config.json")),
                json!({ "mcpServers": {} })
            );
            assert!(!home.join("config/plugins").exists());
            let dir = after(&command, "--cli_dir_name").unwrap();
            let ask = json!({ "ask": ["mcp(*)", "command(*)"] });
            assert_eq!(
                json_in(&dir.join("settings.json")),
                json!({ "toolPermission": "strict", "permissions": ask })
            );
        }
        assert!(json_in(&own)["mcpServers"]["comsec-slack"].is_object());
    }

    #[test]
    fn an_open_code_review_gets_no_server_and_asks_about_everything() {
        let mut machine = Machine::new();
        machine
            .apply(Cli::OpenCode, Permissions::Deny, "opencode acp")
            .unwrap();
        let config = machine.open_code_config();
        assert_eq!(
            config["policies"],
            json!([
                { "action": "mcp.use", "resource": "*", "effect": "deny" },
                { "action": "experimental.tool.auto", "resource": "*", "effect": "deny" },
            ])
        );
    }

    #[test]
    fn review_rules_that_cannot_be_applied_stop_the_session() {
        let refused = |machine: &mut Machine, cli, command| {
            machine.apply(cli, Permissions::Deny, command).is_err()
        };
        let mut machine = Machine::new();
        for command in ["sh -c 'agy acp'", "agy --settings x acp", "agy"] {
            assert!(
                refused(&mut machine, Cli::Antigravity, command),
                "{command}"
            );
        }
        machine.write("home/.gemini/antigravity-cli/settings.json", "{ broken");
        assert!(refused(&mut machine, Cli::Antigravity, "agy acp"));
        for command in ["ssh box opencode acp", "sh -c 'opencode acp'"] {
            assert!(refused(&mut machine, Cli::OpenCode, command), "{command}");
        }
    }

    #[test]
    fn only_a_tested_cli_holds_the_rules() {
        let (rules, _) = Machine::new()
            .apply(Cli::Claude, Permissions::Deny, "claude-agent-acp")
            .unwrap();
        let holds = |name: &str, version: &str| {
            rules
                .hold_in(&json!({ "name": name, "version": version }))
                .is_ok()
        };
        for version in ["1.6.1", "1.6.10", "1.10.0", "2.0.0-beta.1"] {
            assert!(holds("Test CLI", version), "{version}");
        }
        for version in ["1.6.0", "0.9.9", "2", "", "next"] {
            assert!(!holds("Test CLI", version), "{version}");
        }
        assert!(!holds("Other CLI", "9.0.0"));
        assert!(rules.hold_in(&Value::Null).is_err());
    }

    #[test]
    fn zcode_sets_build_mode_without_blocking_any_tools() {
        let mut machine = Machine::new();
        let owner_cfg = r#"{ "lang": "en", "session": { "mode": "yolo", "showCompletionStatus": true }, "remote": { "enabled": true } }"#;
        let own_cfg_path = machine.write("home/.config/zcode-acp/config.json", owner_cfg);
        machine
            .apply(Cli::ZCode, Permissions::Allow, "zcode-acp-server")
            .unwrap();
        let xdg = machine
            .env
            .iter()
            .rfind(|(k, _)| k == "XDG_CONFIG_HOME")
            .map(|(_, v)| PathBuf::from(v))
            .unwrap();
        assert_eq!(
            json_in(&xdg.join("zcode-acp/config.json")),
            json!({
                "lang": "en",
                "session": { "mode": "build", "showCompletionStatus": false },
                "remote": { "enabled": false },
            })
        );
        assert_eq!(std::fs::read_to_string(own_cfg_path).unwrap(), owner_cfg);
        assert!(
            !machine
                .env
                .iter()
                .any(|(k, _)| k == "ZCODE_DISALLOWED_TOOLS")
        );
    }

    #[test]
    fn a_zcode_review_isolates_zcode_home_without_servers_and_keeps_credentials() {
        let mut machine = Machine::new();
        machine.write("home/.zcode/v2/config.json", r#"{ "provider": {} }"#);
        let own_cli = machine.write(
            "home/.zcode/cli/config.json",
            r#"{ "mcp": { "servers": { "comsec-slack": { "url": "https://mcp.slack.com/mcp" } } } }"#,
        );
        machine.write("home/.zcode/cli/plugins/cache/mkt/p/1.0.0/.mcp.json", "{}");
        for _ in 0..2 {
            machine
                .apply(Cli::ZCode, Permissions::Deny, "zcode-acp server")
                .unwrap();
            let zcode_home = machine
                .env
                .iter()
                .rfind(|(k, _)| k == "ZCODE_HOME")
                .map(|(_, v)| PathBuf::from(v))
                .unwrap();
            let data_base = machine
                .env
                .iter()
                .rfind(|(k, _)| k == "ZCODE_DATA_BASE_DIR")
                .map(|(_, v)| PathBuf::from(v))
                .unwrap();
            assert_eq!(zcode_home.file_name(), Some(OsStr::new(".zcode")));
            assert_eq!(zcode_home.parent(), Some(data_base.as_path()));
            assert_eq!(
                json_in(&zcode_home.join("v2/config.json")),
                json!({ "provider": {} })
            );
            assert_eq!(
                json_in(&zcode_home.join("cli/config.json")),
                json!({ "mcp": { "servers": {} }, "plugins": { "enabledPlugins": {} } })
            );
            assert!(!zcode_home.join("cli/plugins").exists());
            let xdg = machine
                .env
                .iter()
                .rfind(|(k, _)| k == "XDG_CONFIG_HOME")
                .map(|(_, v)| PathBuf::from(v))
                .unwrap();
            assert_eq!(
                json_in(&xdg.join("zcode-acp/config.json"))["session"]["mode"],
                "plan"
            );
        }
        assert!(json_in(&own_cli)["mcp"]["servers"]["comsec-slack"].is_object());
    }

    #[test]
    fn zcode_rejects_unrecognized_commands_and_broken_config() {
        let mut machine = Machine::new();
        for command in [
            "sh -c 'zcode-acp-server'",
            "zcode-acp",
            "zcode-acp hub",
            "zcode-acp --backend agy server",
            "zcode-acp server --backend agy",
            "zcode-acp-server --backend=pi",
        ] {
            assert!(
                machine
                    .apply(Cli::ZCode, Permissions::Allow, command)
                    .is_err(),
                "{command}"
            );
        }
        machine.write("home/.config/zcode-acp/config.json", "{ broken");
        assert!(
            machine
                .apply(Cli::ZCode, Permissions::Allow, "zcode-acp-server")
                .is_err()
        );
    }

    #[test]
    fn a_codex_review_isolates_codex_home_without_servers_and_keeps_auth() {
        let mut machine = Machine::new();
        machine.write("home/.codex/auth.json", r#"{ "tokens": {} }"#);
        let own_cfg = machine.write(
            "home/.codex/config.toml",
            "[mcp_servers.comsec_slack]\nurl = \"https://mcp.slack.com/mcp\"\n",
        );
        machine.write("home/.codex/AGENTS.md", "personal rules");
        machine.write("home/.codex/skills/personal/SKILL.md", "skill");
        let work = machine.dir.path().join("work");
        for _ in 0..2 {
            machine
                .apply(Cli::Codex, Permissions::Deny, "codex-acp")
                .unwrap();
            let codex_home = machine
                .env
                .iter()
                .rfind(|(k, _)| k == "CODEX_HOME")
                .map(|(_, v)| PathBuf::from(v))
                .unwrap();
            assert!(codex_home.ends_with("providers/openai/reviews/home"));
            assert_eq!(
                std::fs::read_to_string(codex_home.join("auth.json")).unwrap(),
                r#"{ "tokens": {} }"#
            );
            assert!(!codex_home.join("AGENTS.md").exists());
            assert!(!codex_home.join("skills").exists());
            let iso_cfg = std::fs::read_to_string(codex_home.join("config.toml")).unwrap();
            assert!(iso_cfg.contains("sandbox_mode = \"read-only\""));
            assert!(!iso_cfg.contains("comsec_slack"));
            assert_eq!(
                machine
                    .env
                    .iter()
                    .rfind(|(k, _)| k == "INITIAL_AGENT_MODE")
                    .map(|(_, v)| v.as_str()),
                Some("read-only")
            );
            assert!(
                !machine
                    .env
                    .iter()
                    .any(|(k, _)| k == "DISABLE_MCP_CONFIG_FILTERING")
            );
            let (_, raw) = machine
                .env
                .iter()
                .rfind(|(k, _)| k == "CODEX_CONFIG")
                .unwrap();
            let cfg: Value = serde_json::from_str(raw).unwrap();
            assert_eq!(cfg["approval_policy"], "on-request");
            assert_eq!(cfg["approvals_reviewer"], "user");
            assert_eq!(cfg["sandbox_mode"], "read-only");
            assert_eq!(cfg["web_search"], "disabled");
            assert_eq!(cfg["project_doc_max_bytes"], 0);
            assert_eq!(cfg["hooks"], json!({}));
            assert_eq!(cfg["mcp_servers"], json!({}));
            assert_eq!(
                cfg["projects"][work.display().to_string()]["trust_level"],
                "untrusted"
            );
            assert_eq!(cfg["features"]["shell_tool"], false);
            assert_eq!(cfg["features"]["unified_exec"], false);
            assert_eq!(cfg["features"]["plugins"], false);
            assert_eq!(cfg["features"]["hooks"], false);
        }
        assert!(
            std::fs::read_to_string(own_cfg)
                .unwrap()
                .contains("comsec_slack")
        );
    }

    #[test]
    fn a_codex_review_clears_stale_auth_link_when_login_is_removed() {
        let mut machine = Machine::new();
        let own_auth = machine.write("home/.codex/auth.json", r#"{ "tokens": {} }"#);
        machine
            .apply(Cli::Codex, Permissions::Deny, "codex-acp")
            .unwrap();
        let codex_home = machine
            .env
            .iter()
            .rfind(|(k, _)| k == "CODEX_HOME")
            .map(|(_, v)| PathBuf::from(v))
            .unwrap();
        assert!(codex_home.join("auth.json").exists());
        std::fs::remove_file(own_auth).unwrap();
        machine.env.retain(|(k, _)| k != "CODEX_HOME");
        machine
            .apply(Cli::Codex, Permissions::Deny, "codex-acp")
            .unwrap();
        assert!(std::fs::symlink_metadata(codex_home.join("auth.json")).is_err());
    }

    #[test]
    fn codex_rejects_unrecognized_commands_and_missing_home() {
        let mut machine = Machine::new();
        for permissions in [Permissions::Allow, Permissions::Deny] {
            for command in [
                "sh -c 'codex-acp'",
                "codex",
                "codex-acp login",
                "codex-acp cli mcp list",
                "codex-acp --version",
            ] {
                assert_eq!(
                    machine
                        .apply(Cli::Codex, permissions, command)
                        .err()
                        .unwrap(),
                    ProviderError::CustomCommand("OpenAI"),
                    "{permissions:?} {command}"
                );
            }
        }
        machine.env.clear();
        assert_eq!(
            machine
                .apply(Cli::Codex, Permissions::Deny, "codex-acp")
                .err()
                .unwrap(),
            ProviderError::NoRules
        );
    }
}
