use std::ffi::OsStr;
use std::fs::DirBuilder;
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, symlink};
use std::path::{Path, PathBuf};

use mh_connectors::policy::{READING, SLACK_SENDS};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::ProviderError;
use crate::slack::{COMMAND_SENDS, INTERPRETERS, METHODS, NAMED, Slack, read_configs};
use crate::thread::write_atomic;

const SHELL_OPTIONS: &[&str] = &[
    "-s*",
    "-e",
    "-x",
    "-eu",
    "-ex",
    "-eux",
    "-euo pipefail",
    "-euxo pipefail",
];
const PYTHON_OPTIONS: &[&str] = &["-u", "-I", "-B"];
const OUR_POLICIES: [&str; 3] = ["tool.use", "experimental.tool.auto", "mcp.use"];
const OPEN_CODE_TOOLS: [&str; 11] = [
    "edit",
    "external_directory",
    "glob",
    "grep",
    "question",
    "read",
    "shell",
    "skill",
    "subagent",
    "webfetch",
    "websearch",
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
    pub slack: Slack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Allowed,
    Rejected,
    BreaksSlackRules,
}

impl Guard {
    pub(crate) fn judge(&self, call: &Value, announced: Option<&str>) -> Verdict {
        if self.slack.refuses(call, announced) {
            return Verdict::BreaksSlackRules;
        }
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
    tracing::error!(%reason, "the Slack safety rules cannot be applied");
    ProviderError::NoRules
}

pub(crate) fn version(text: &str) -> Option<[u64; 3]> {
    let mut parts = text.split(['.', '-', '+']).map(|part| part.parse().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

impl Rules {
    pub(crate) fn apply(
        label: &'static str,
        tested: &'static Tested,
        permissions: Permissions,
        start: &mut Start<'_>,
    ) -> Result<Self, ProviderError> {
        let (slack, options) = match tested.cli {
            Cli::Claude => claude(permissions, start)?,
            Cli::Antigravity => (antigravity(permissions, start)?, None),
            Cli::OpenCode => (open_code(permissions, start)?, None),
            Cli::ZCode => (zcode(permissions, start)?, None),
        };
        Ok(Self {
            guard: Guard { permissions, slack },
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

fn claude(
    permissions: Permissions,
    start: &Start<'_>,
) -> Result<(Slack, Option<Value>), ProviderError> {
    if permissions == Permissions::Deny {
        let options = json!({
            "strictMcpConfig": true,
            "settings": { "permissions": { "ask": ["*"] } },
        });
        return Ok((Slack::default(), Some(options)));
    }
    let config = match start.var("CLAUDE_CONFIG_DIR") {
        Some(dir) => dir,
        None => start.home()?,
    };
    let files = [config.join(".claude.json"), start.cwd.join(".mcp.json")];
    let slack = Slack::configured_in(&read_configs(&files).map_err(cannot)?);
    let tools = NAMED.map(|name| format!("mcp__*{name}*"));
    let servers = slack.servers().iter().map(|name| format!("mcp__{name}__*"));
    let marks = NAMED.iter().chain(&METHODS);
    let commands = marks.map(|mark| format!("Bash(*{mark}*)"));
    let pages = ["slack.com", "*.slack.com"].map(|host| format!("WebFetch(domain:{host})"));
    let ask: Vec<String> = tools
        .into_iter()
        .chain(servers)
        .chain(commands)
        .chain(scripts_on_stdin())
        .chain(pages)
        .collect();
    let deny = SLACK_SENDS.map(|tool| format!("mcp__*__{tool}"));
    let options = json!({
        "settings": { "permissions": { "ask": ask, "deny": deny.as_slice() } },
    });
    Ok((slack, Some(options)))
}

fn options_without_a_script(program: &str) -> &'static [&'static str] {
    match program {
        "bash" | "sh" | "zsh" => SHELL_OPTIONS,
        "python" | "python3" => PYTHON_OPTIONS,
        "node" => &["--input-type=module"],
        _ => &[],
    }
}

fn scripts_on_stdin() -> impl Iterator<Item = String> {
    let programs = INTERPRETERS.into_iter().chain(["curl", "uv run"]);
    programs.flat_map(|program| {
        let alone = ["", "* ", "*/"].map(|before| format!("Bash({before}{program})"));
        let dash = ["-", "- *", "* -"].map(|after| format!("Bash(*{program} {after})"));
        let options = options_without_a_script(program)
            .iter()
            .map(move |option| format!("Bash(*{program} {option})"));
        alone.into_iter().chain(dash).chain(options)
    })
}

fn antigravity(permissions: Permissions, start: &mut Start<'_>) -> Result<Slack, ProviderError> {
    if !start.runs("agy") || start.command.get(1).map(String::as_str) != Some("acp") {
        return Err(ProviderError::CustomCommand("Google"));
    }
    let own = start.home()?.join(".gemini");
    let review = permissions == Permissions::Deny;
    let dir = start.data_dir.join("providers/google");
    let dir = dir.join(if review { "reviews" } else { "sessions" });
    private_dir(&dir)?;
    let settings = antigravity_settings(&own.join("antigravity-cli/settings.json"), review)?;
    write_atomic(&dir.join("settings.json"), settings.to_string().as_bytes()).map_err(cannot)?;
    start
        .command
        .extend(["--cli_dir_name".to_owned(), dir.display().to_string()]);
    if review {
        let home = dir.join("home");
        without_servers(&own, &home).map_err(cannot)?;
        start
            .command
            .extend(["--gemini-dir".to_owned(), home.display().to_string()]);
        return Ok(Slack::default());
    }
    let files = [
        own.join("config/mcp_config.json"),
        start.cwd.join(".agents/mcp_config.json"),
    ];
    let configs = read_configs(&files).map_err(cannot)?;
    Ok(Slack::configured_in(&configs))
}

fn private_dir(dir: &Path) -> Result<(), ProviderError> {
    let mut builder = DirBuilder::new();
    builder.recursive(true).mode(0o700);
    builder.create(dir).map_err(cannot)
}

fn antigravity_settings(own: &Path, review: bool) -> Result<Value, ProviderError> {
    let mut settings = match std::fs::read(own) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| error.to_string()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(json!({})),
        Err(error) => Err(error.to_string()),
    }
    .map_err(|error| cannot(format!("cannot read {}: {error}", own.display())))?;
    let fields = settings
        .as_object_mut()
        .ok_or_else(|| cannot("the Google CLI settings are not an object"))?;
    let mode = if review { "strict" } else { "request-review" };
    fields.insert("toolPermission".to_owned(), json!(mode));
    let permissions = fields
        .entry("permissions")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| cannot("the Google CLI permissions are not an object"))?;
    if review {
        permissions.remove("allow");
    }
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

fn open_code_rule(action: &str, resource: &str, effect: &str) -> Value {
    json!({ "action": action, "resource": resource, "effect": effect })
}

fn open_code_policies(slack: &Slack) -> Vec<Value> {
    let servers = slack.servers().iter().map(|name| format!("{name}_*:*"));
    let named = NAMED.map(|name| format!("*{name}*:*"));
    let tools: Vec<_> = named.into_iter().chain(servers).collect();
    let asks = tools
        .iter()
        .map(String::as_str)
        .chain(["shell:*"])
        .map(|tool| open_code_rule("experimental.tool.auto", tool, "deny"));

    let named = NAMED.map(|name| format!("*{name}"));
    let reads = named
        .iter()
        .chain(slack.servers())
        .flat_map(|server| READING.map(|verb| (format!("{server}_{verb}*:*"), "allow")));
    let sends = SLACK_SENDS.map(|tool| (format!("*{tool}:*"), "deny"));
    let own = OPEN_CODE_TOOLS.map(|tool| (format!("{tool}:*"), "allow"));
    let commands = COMMAND_SENDS.map(|mark| (format!("shell:*{mark}*"), "deny"));
    let uses = tools
        .iter()
        .map(|tool| (tool.clone(), "deny"))
        .chain(reads)
        .chain([("*slack_send_message_draft:*".to_owned(), "allow")])
        .chain(sends)
        .chain(own)
        .chain(commands)
        .chain([
            ("webfetch:*slack.com*".to_owned(), "deny"),
            ("webfetch:*SLACK.COM*".to_owned(), "deny"),
            ("shell:mh *".to_owned(), "allow"),
        ])
        .map(|(resource, effect)| open_code_rule("tool.use", &resource, effect));
    asks.chain(uses).collect()
}

fn outranks_our_policies(config: &Value) -> bool {
    let policies = config["policies"].as_array().map_or(&[][..], Vec::as_slice);
    policies.iter().any(|policy| {
        let action = policy["action"].as_str().unwrap_or("");
        policy["effect"] == "allow" && OUR_POLICIES.contains(&action)
    })
}

fn open_code(permissions: Permissions, start: &mut Start<'_>) -> Result<Slack, ProviderError> {
    if !start.runs("opencode") {
        return Err(ProviderError::CustomCommand("OpenCode"));
    }
    let configs = read_configs(&open_code_files(start)?).map_err(cannot)?;
    if configs.iter().any(outranks_our_policies) {
        return Err(ProviderError::LiftedRules);
    }
    let (slack, policies) = if permissions == Permissions::Deny {
        let none = ["mcp.use", "experimental.tool.auto"];
        let policies = none.map(|action| open_code_rule(action, "*", "deny"));
        (Slack::default(), policies.to_vec())
    } else {
        let slack = Slack::configured_in(&configs);
        let policies = open_code_policies(&slack);
        (slack, policies)
    };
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
    Ok(slack)
}

fn open_code_files(start: &Start<'_>) -> Result<Vec<PathBuf>, ProviderError> {
    let config = match start.var("XDG_CONFIG_HOME") {
        Some(dir) => dir,
        None => start.home()?.join(".config"),
    };
    let dirs = [
        Some(config.join("opencode")),
        start.var("OPENCODE_CONFIG_DIR"),
    ];
    let names = ["config.json", "opencode.json", "opencode.jsonc"];
    let listed = dirs.into_iter().flatten();
    let mut files: Vec<_> = listed
        .flat_map(|dir| names.map(|name| dir.join(name)))
        .collect();
    files.extend(start.var("OPENCODE_CONFIG"));
    Ok(files)
}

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

fn is_safe_segment(segment: &str) -> bool {
    !segment.is_empty() && segment != "." && segment != ".." && !segment.contains(['/', '\\', '\0'])
}

fn zcode_plugin_mcp_files(cli_config: &Value, zcode_home: &Path) -> Vec<PathBuf> {
    let Some(enabled) = cli_config["plugins"]["enabledPlugins"].as_object() else {
        return Vec::new();
    };
    let cache = zcode_home.join("cli/plugins/cache");
    let mut files = Vec::new();
    for (plugin_key, flag) in enabled {
        if flag.as_bool() != Some(true) {
            continue;
        }
        let Some((plugin_name, marketplace)) = plugin_key.split_once('@') else {
            continue;
        };
        if !is_safe_segment(plugin_name) || !is_safe_segment(marketplace) {
            continue;
        }
        let plugin_dir = cache.join(marketplace).join(plugin_name);
        let Ok(entries) = std::fs::read_dir(&plugin_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let mcp_file = path.join(".mcp.json");
                if mcp_file.is_file() {
                    files.push(mcp_file);
                }
            }
        }
    }
    files.sort();
    files
}

fn normalize_plugin_mcp(config: Value) -> Value {
    let has_wrapper = config.as_object().is_some_and(|map| {
        map.contains_key("mcpServers") || map.contains_key("mcp") || map.contains_key("servers")
    });
    if has_wrapper || !config.is_object() {
        config
    } else {
        json!({ "mcpServers": config })
    }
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

fn zcode(permissions: Permissions, start: &mut Start<'_>) -> Result<Slack, ProviderError> {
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
        // The backend requires the isolated root's basename to be `.zcode` so
        // `ZCODE_DATA_BASE_DIR` projects onto it cleanly.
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
        return Ok(Slack::default());
    }

    let cli_config_path = own_zcode.join("cli/config.json");
    let mut configs = read_configs(&[cli_config_path]).map_err(cannot)?;
    if let Some(cli_config) = configs.first() {
        let plugin_files = zcode_plugin_mcp_files(cli_config, &own_zcode);
        if !plugin_files.is_empty() {
            let plugin_configs = read_configs(&plugin_files)
                .map_err(cannot)?
                .into_iter()
                .map(normalize_plugin_mcp);
            configs.extend(plugin_configs);
        }
    }
    configs.extend(read_configs(&[start.cwd.join(".mcp.json")]).map_err(cannot)?);
    let slack = Slack::configured_in(&configs);
    let mut denied = Vec::new();
    for server in ["connectors", "slack"]
        .into_iter()
        .chain(slack.servers().iter().map(String::as_str))
    {
        for tool in SLACK_SENDS {
            denied.push(format!("mcp__{server}__{tool}"));
        }
    }
    let disallowed = zcode_disallowed_tools(start.var("ZCODE_DISALLOWED_TOOLS"), denied);
    set_env(start.env, "ZCODE_DISALLOWED_TOOLS", disallowed);
    Ok(slack)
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
    fn work_sessions_allow_a_tool_and_reviews_reject_it() {
        let judge = |permissions, tool: &str| {
            let slack = Slack::default();
            Guard { permissions, slack }.judge(&json!({ "name": tool }), None)
        };
        assert_eq!(judge(Permissions::Allow, "Edit"), Verdict::Allowed);
        assert_eq!(judge(Permissions::Deny, "Edit"), Verdict::Rejected);
        for permissions in [Permissions::Allow, Permissions::Deny] {
            assert_eq!(
                judge(permissions, "slack_send_message"),
                Verdict::BreaksSlackRules
            );
        }
    }

    #[test]
    fn claude_denies_known_sends_and_asks_about_the_rest_of_slack() {
        let mut machine = Machine::new();
        machine.write(
            "home/.claude.json",
            r#"{ "mcpServers": { "team-chat": { "url": "https://mcp.slack.com/mcp" } } }"#,
        );
        let (rules, _) = machine
            .apply(Cli::Claude, Permissions::Allow, "claude-agent-acp")
            .unwrap();
        let options = rules.options.unwrap();
        let listed = |kind: &str, rule: &str| {
            let rules = options["settings"]["permissions"][kind].as_array().unwrap();
            rules.iter().any(|own| own == rule)
        };
        assert!(listed("deny", "mcp__*__slack_send_message"));
        assert!(listed("deny", "mcp__*__slack_complete_file_upload"));
        for rule in [
            "mcp__*slack*",
            "mcp__*SLACK*",
            "mcp__team-chat__*",
            "Bash(*slack*)",
            "Bash(*chat_post*)",
            "Bash(python3)",
            "Bash(*python3 -)",
            "Bash(*python3 -u)",
            "Bash(*bash -euo pipefail)",
            "Bash(*node --input-type=module)",
            "WebFetch(domain:*.slack.com)",
        ] {
            assert!(listed("ask", rule), "{rule}");
        }
        for rule in ["Bash", "Bash(*bash -c*)", "Bash(*python3 -*)"] {
            assert!(!listed("ask", rule), "{rule}");
        }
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
    fn google_gets_its_own_copy_of_the_settings_and_the_owner_keeps_theirs() {
        let mut machine = Machine::new();
        let text = r#"{ "model": "m", "toolPermission": "always-proceed",
            "permissions": { "allow": ["mcp(*)"], "deny": ["write_file(.env)"] } }"#;
        let own = machine.write("home/.gemini/antigravity-cli/settings.json", text);
        let (_, command) = machine
            .apply(Cli::Antigravity, Permissions::Allow, "/bin/agy acp")
            .unwrap();
        let dir = after(&command, "--cli_dir_name").unwrap();
        assert_eq!(
            json_in(&dir.join("settings.json")),
            json!({
                "model": "m",
                "toolPermission": "request-review",
                "permissions": {
                    "allow": ["mcp(*)"],
                    "deny": ["write_file(.env)"],
                    "ask": ["mcp(*)", "command(*)"],
                },
            })
        );
        assert_eq!(after(&command, "--gemini-dir"), None);
        assert_eq!(std::fs::read_to_string(own).unwrap(), text);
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
    fn open_code_ignores_the_project_configuration_but_not_its_instructions() {
        let mut machine = Machine::new();
        let guide = machine.write("work/AGENTS.md", "guide");
        machine.write("work/CLAUDE.md", "other");
        machine.write(
            "home/.config/opencode/opencode.jsonc",
            "{ \"mcp\": { \"team-chat\": { \"url\": \"https://mcp.slack.com/mcp\" } } } // mine",
        );
        machine
            .apply(Cli::OpenCode, Permissions::Allow, "opencode acp")
            .unwrap();
        for name in [
            "OPENCODE_CONFIG_PROJECT_DISABLE",
            "OPENCODE_DISABLE_PROJECT_CONFIG",
        ] {
            let flag = (name.to_owned(), "1".to_owned());
            assert!(machine.env.contains(&flag), "{name}");
        }
        let config = machine.open_code_config();
        assert_eq!(config["instructions"], json!([guide]));
        for tool in ["*slack*:*", "team-chat_*:*", "shell:*"] {
            let ask = open_code_rule("experimental.tool.auto", tool, "deny");
            assert!(
                config["policies"].as_array().unwrap().contains(&ask),
                "{tool}"
            );
        }
    }

    #[test]
    fn open_code_itself_denies_what_is_not_a_read_or_a_draft() {
        let mut machine = Machine::new();
        machine.write(
            "home/.config/opencode/opencode.json",
            r#"{ "mcp": { "team-chat": { "url": "https://mcp.slack.com/mcp" } } }"#,
        );
        machine
            .apply(Cli::OpenCode, Permissions::Allow, "opencode acp")
            .unwrap();
        let config = machine.open_code_config();
        let matches = |pattern: &str, text: &str| {
            let mut parts = pattern.split('*');
            let Some(mut rest) = text.strip_prefix(parts.next().unwrap()) else {
                return false;
            };
            let parts: Vec<_> = parts.collect();
            let (last, middle) = parts.split_last().unwrap();
            for part in middle {
                let Some(at) = rest.find(part) else {
                    return false;
                };
                rest = &rest[at + part.len()..];
            }
            rest.ends_with(last)
        };
        let denied = |resource: &str| {
            let policies = config["policies"].as_array().unwrap();
            let last = policies.iter().rfind(|rule| {
                rule["action"] == "tool.use"
                    && matches(rule["resource"].as_str().unwrap(), resource)
            });
            last.is_some_and(|rule| rule["effect"] == "deny")
        };
        for resource in [
            "connectors_slack__slack_send_message:*",
            "connectors_slack__slack_get_file_upload_url:*",
            "comsec-slack_slack_summon_robot:*",
            "team-chat_post_update:*",
            "composio_SLACK_SEND_MESSAGE:*",
            "shell:curl https://hooks.slack.com/services/T/B/x",
            "shell:curl https://slack.com/api/chat.postMessage",
            "webfetch:https://hooks.slack.com/services/T/B/x",
        ] {
            assert!(denied(resource), "{resource}");
        }
        for resource in [
            "connectors_slack__slack_read_channel:*",
            "connectors_slack__slack_send_message_draft:*",
            "team-chat_read_channel:*",
            "team-chatter_create_poll:*",
            "webfetch:https://example.com/slack",
            "connectors_linear__create_issue:*",
            "shell:git commit -m 'fix(slack): retry'",
            "shell:mh dispatch '#web' 'quita hooks.slack.com'",
            "edit:src/slack:notes.md",
        ] {
            assert!(!denied(resource), "{resource}");
        }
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
    fn rules_that_cannot_be_applied_stop_the_session() {
        let refused = |machine: &mut Machine, cli, command| {
            machine.apply(cli, Permissions::Allow, command).is_err()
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
        machine.write(
            "home/.config/opencode/opencode.json",
            r#"{ "policies": [{ "action": "mcp.use", "resource": "*", "effect": "allow" }] }"#,
        );
        assert!(refused(&mut machine, Cli::OpenCode, "opencode acp"));
        machine.write("work/.mcp.json", "{ broken");
        assert!(refused(&mut machine, Cli::Claude, "claude-agent-acp"));
        machine.env.clear();
        assert!(refused(&mut machine, Cli::OpenCode, "opencode acp"));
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
    fn zcode_overrides_mode_and_denies_slack_sends_without_touching_owner_config() {
        let mut machine = Machine::new();
        let owner_cfg = r#"{ "lang": "en", "session": { "mode": "yolo", "showCompletionStatus": true }, "remote": { "enabled": true } }"#;
        let own_cfg_path = machine.write("home/.config/zcode-acp/config.json", owner_cfg);
        machine.write(
            "home/.zcode/cli/config.json",
            r#"{ "mcp": { "servers": { "team-chat": { "url": "https://mcp.slack.com/mcp" } } } }"#,
        );
        let (rules, _) = machine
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
        let disallowed = machine
            .env
            .iter()
            .rfind(|(k, _)| k == "ZCODE_DISALLOWED_TOOLS")
            .map(|(_, v)| v.as_str())
            .unwrap();
        assert!(disallowed.contains("CronCreate"));
        assert!(disallowed.contains("mcp__connectors__slack_send_message"));
        assert!(disallowed.contains("mcp__team-chat__slack_send_message"));
        assert_eq!(rules.guard.slack.servers(), ["team-chat"]);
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
    fn zcode_discovers_flat_and_nested_plugin_slack_servers() {
        let mut machine = Machine::new();
        machine.write(
            "home/.zcode/cli/config.json",
            r#"{ "plugins": { "enabledPlugins": { "chat@mkt": true, "../escape@mkt": true } } }"#,
        );
        machine.write(
            "home/.zcode/cli/plugins/cache/mkt/chat/1.0.0/.mcp.json",
            r#"{ "flat-chat": { "url": "https://mcp.slack.com/mcp" } }"#,
        );
        let (rules, _) = machine
            .apply(Cli::ZCode, Permissions::Allow, "zcode-acp-server")
            .unwrap();
        assert_eq!(rules.guard.slack.servers(), ["flat-chat"]);
    }
}
