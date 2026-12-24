use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use mh_protocol::envelope::BUILD;
use mh_update::{hex, paths};
use serde::Deserialize;

pub const LAUNCH_AGENT_LABEL: &str = "dev.mango.harnessd";
pub const DEFAULT_LOCAL_URL: &str = "http://127.0.0.1:4870";
pub const DEFAULT_LOCAL_PORT: u16 = 4870;
pub const BUNDLED_HELPERS: &[&str] = &["mango-harnessd", "mh", "mh-session", "mcpjungle"];
pub const BUNDLED_LICENSES: &[&str] = &["mcpjungle.LICENSE", "Geist-OFL.txt", "third-party.md"];

const MIN_TOKEN_LEN: usize = 32;
const PROBE_TIMEOUT: Duration = Duration::from_millis(600);
const READY_TIMEOUT: Duration = Duration::from_secs(8);
const READY_POLL: Duration = Duration::from_millis(100);
const NO_LAUNCHAGENT_ENV: &str = "MANGO_HARNESS_NO_LAUNCHAGENT";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Local { url: String, config_exists: bool },
    Remote { url: String, from_env: bool },
}

impl Mode {
    pub fn url(&self) -> &str {
        match self {
            Self::Local { url, .. } | Self::Remote { url, .. } => url,
        }
    }

    pub fn is_local(&self) -> bool {
        matches!(self, Self::Local { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DaemonSource {
    FeedManaged(PathBuf),
    Bundled(PathBuf),
    EphemeralBundled {
        source_dir: PathBuf,
        resources_dir: Option<PathBuf>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BootstrapOutcome {
    Remote {
        url: String,
    },
    NoBundledDaemon,
    AlreadyRunning {
        url: String,
        build: String,
        daemon_exe: PathBuf,
    },
    Started {
        url: String,
        daemon_exe: PathBuf,
        via_launch_agent: bool,
    },
    Restarted {
        url: String,
        daemon_exe: PathBuf,
        via_launch_agent: bool,
    },
}

#[derive(Clone, Debug)]
pub struct DaemonStatus {
    pub mode: Mode,
    pub config_path: PathBuf,
    pub token_exists: bool,
    pub daemon_source: Option<PathBuf>,
    pub feed_managed: bool,
    pub launch_agent_path: Option<PathBuf>,
    pub launch_agent_exe: Option<PathBuf>,
    pub launch_agent_loaded: Option<bool>,
    pub reachable: bool,
    pub running_build: Option<String>,
    pub running_os: Option<String>,
    pub running_arch: Option<String>,
    pub running_data_dir: Option<String>,
    pub running_addrs: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ClientConfigFile {
    url: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct DaemonConfigFile {
    bind: Option<Vec<SocketAddr>>,
}

#[derive(Debug, Deserialize)]
struct MachinesProbe {
    daemon: DaemonProbe,
}

#[derive(Debug, Deserialize)]
struct DaemonProbe {
    build: String,
    os: String,
    arch: String,
    addrs: Vec<String>,
    data_dir: String,
}

pub fn detect_mode(config_dir: &Path, env_url: Option<&str>) -> anyhow::Result<Mode> {
    let client_path = config_dir.join("client.toml");
    let config_exists = client_path.is_file();
    let file_url = if config_exists {
        let text = fs::read_to_string(&client_path)
            .with_context(|| format!("cannot read {}", client_path.display()))?;
        let parsed: ClientConfigFile = toml::from_str(&text)
            .with_context(|| format!("{} is not valid", client_path.display()))?;
        parsed
            .url
            .map(|u| u.trim().to_owned())
            .filter(|u| !u.is_empty())
    } else {
        None
    };

    let (chosen, from_env) = match env_url.map(str::trim).filter(|u| !u.is_empty()) {
        Some(url) => (Some(url.to_owned()), true),
        None => (file_url, false),
    };

    let Some(url) = chosen else {
        return Ok(Mode::Local {
            url: DEFAULT_LOCAL_URL.to_owned(),
            config_exists,
        });
    };

    if is_local_daemon_url(&url, config_dir, from_env) {
        Ok(Mode::Local { url, config_exists })
    } else {
        Ok(Mode::Remote { url, from_env })
    }
}

pub fn is_loopback_url(url: &str) -> bool {
    parse_http_host_port(url).is_some_and(|(host, _)| is_loopback_host(&host))
}

fn is_local_daemon_url(url: &str, config_dir: &Path, from_env: bool) -> bool {
    let Some((host, port)) = parse_http_host_port(url) else {
        return false;
    };
    if !is_loopback_host(&host) {
        return false;
    }
    let configured_ports = daemon_bind_ports(config_dir);
    if configured_ports.contains(&port) {
        return true;
    }
    if from_env {
        return false;
    }
    port == DEFAULT_LOCAL_PORT
}

fn daemon_bind_ports(config_dir: &Path) -> Vec<u16> {
    let path = config_dir.join("daemon.toml");
    let Ok(text) = fs::read_to_string(path) else {
        return vec![DEFAULT_LOCAL_PORT];
    };
    let Ok(file) = toml::from_str::<DaemonConfigFile>(&text) else {
        return vec![DEFAULT_LOCAL_PORT];
    };
    match file.bind {
        Some(addrs) if !addrs.is_empty() => addrs.into_iter().map(|addr| addr.port()).collect(),
        _ => vec![DEFAULT_LOCAL_PORT],
    }
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1"
}

pub fn parse_http_host_port(url: &str) -> Option<(String, u16)> {
    let rest = url.strip_prefix("http://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() {
        return None;
    }
    if let Some(after_open) = authority.strip_prefix('[') {
        let (host, tail) = after_open.split_once(']')?;
        let port = match tail {
            "" => 80,
            tail => tail.strip_prefix(':')?.parse::<u16>().ok()?,
        };
        return Some((host.to_owned(), port));
    }
    match authority.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() => Some((host.to_owned(), port.parse().ok()?)),
        None => Some((authority.to_owned(), 80)),
        _ => None,
    }
}

pub fn ensure_owner_token(token_path: &Path) -> anyhow::Result<String> {
    match fs::read_to_string(token_path) {
        Ok(text) => validate_token(token_path, &text),
        Err(error) if error.kind() == ErrorKind::NotFound => create_token(token_path),
        Err(error) => Err(error).with_context(|| format!("cannot read {}", token_path.display())),
    }
}

fn validate_token(path: &Path, text: &str) -> anyhow::Result<String> {
    let token = text.trim();
    let safe = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    if token.len() < MIN_TOKEN_LEN || !token.chars().all(safe) {
        bail!(
            "{} must hold at least {MIN_TOKEN_LEN} letters or digits",
            path.display()
        );
    }
    Ok(token.to_owned())
}

fn create_token(path: &Path) -> anyhow::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).context("cannot generate owner token")?;
    let token = hex::encode(&bytes);
    let dir = path.parent().context("token path has no parent")?;
    fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let mut suffix = [0u8; 8];
    getrandom::fill(&mut suffix).context("cannot generate temporary token suffix")?;
    let tmp = dir.join(format!(".token.{}.tmp", hex::encode(&suffix)));
    let write_res = (|| -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(token.as_bytes())?;
        file.sync_all()
    })();
    if let Err(error) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(error).with_context(|| format!("cannot create {}", path.display()));
    }
    let link_res = fs::hard_link(&tmp, path);
    let _ = fs::remove_file(&tmp);
    match link_res {
        Ok(()) => Ok(token),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            let text = fs::read_to_string(path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            validate_token(path, &text)
        }
        Err(error) => Err(error).with_context(|| format!("cannot create {}", path.display())),
    }
}

pub fn is_ephemeral_path(path: &Path) -> bool {
    path.starts_with("/Volumes")
        || path
            .components()
            .any(|part| part.as_os_str() == "AppTranslocation")
}

pub fn find_daemon_source(current_exe: &Path, data_dir: &Path) -> Option<DaemonSource> {
    let feed_daemon = data_dir.join("current/bin/mango-harnessd");
    if feed_daemon.is_file() {
        return Some(DaemonSource::FeedManaged(feed_daemon));
    }
    if let Some(app) = mh_update::app_folder(current_exe) {
        let helpers = app.join("Contents/Helpers");
        let daemon = helpers.join("mango-harnessd");
        if daemon.is_file() {
            return Some(if is_ephemeral_path(app) {
                DaemonSource::EphemeralBundled {
                    source_dir: helpers,
                    resources_dir: Some(app.join("Contents/Resources")),
                }
            } else {
                DaemonSource::Bundled(daemon)
            });
        }
    }
    let exe_dir = current_exe.parent()?;
    let sibling = exe_dir.join("mango-harnessd");
    if sibling.is_file() {
        return Some(if is_ephemeral_path(&sibling) {
            DaemonSource::EphemeralBundled {
                source_dir: exe_dir.to_owned(),
                resources_dir: None,
            }
        } else {
            DaemonSource::Bundled(sibling)
        });
    }
    None
}

pub fn stage_local_helpers(
    source_dir: &Path,
    resources_dir: Option<&Path>,
    data_dir: &Path,
) -> anyhow::Result<PathBuf> {
    let bin_dir = data_dir.join("local/bin");
    fs::create_dir_all(&bin_dir).with_context(|| format!("cannot create {}", bin_dir.display()))?;
    for name in BUNDLED_HELPERS {
        let src = source_dir.join(name);
        if src.is_file() {
            sync_file(&src, &bin_dir.join(name), 0o755)?;
        }
    }
    let licenses_dir = data_dir.join("local/licenses");
    for name in BUNDLED_LICENSES {
        let src = resources_dir
            .map(|dir| dir.join(name))
            .filter(|path| path.is_file())
            .or_else(|| {
                let candidate = source_dir.join(name);
                candidate.is_file().then_some(candidate)
            });
        if let Some(src) = src {
            fs::create_dir_all(&licenses_dir)
                .with_context(|| format!("cannot create {}", licenses_dir.display()))?;
            sync_file(&src, &licenses_dir.join(name), 0o644)?;
        }
    }
    let daemon = bin_dir.join("mango-harnessd");
    if !daemon.is_file() {
        bail!("staged daemon is missing at {}", daemon.display());
    }
    Ok(daemon)
}

fn sync_file(src: &Path, dest: &Path, mode: u32) -> anyhow::Result<()> {
    if dest.is_file() && same_file_contents(src, dest) {
        let _ = fs::set_permissions(dest, fs::Permissions::from_mode(mode));
        return Ok(());
    }
    let parent = dest.parent().context("destination has no parent")?;
    let name = dest.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let mut suffix = [0u8; 6];
    let _ = getrandom::fill(&mut suffix);
    let tmp = parent.join(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        hex::encode(&suffix)
    ));
    let copy_result = (|| -> io::Result<()> {
        fs::copy(src, &tmp)?;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(mode))?;
        fs::rename(&tmp, dest)?;
        Ok(())
    })();
    if let Err(error) = copy_result {
        let _ = fs::remove_file(&tmp);
        return Err(error).with_context(|| format!("cannot stage {}", dest.display()));
    }
    Ok(())
}

fn same_file_contents(a: &Path, b: &Path) -> bool {
    let (Ok(mut fa), Ok(mut fb)) = (fs::File::open(a), fs::File::open(b)) else {
        return false;
    };
    let (Ok(ma), Ok(mb)) = (fa.metadata(), fb.metadata()) else {
        return false;
    };
    if ma.len() != mb.len() {
        return false;
    }
    let mut ba = [0u8; 64 * 1024];
    let mut bb = [0u8; 64 * 1024];
    loop {
        let Ok(n) = fa.read(&mut ba) else {
            return false;
        };
        if n == 0 {
            return true;
        }
        if fb.read_exact(&mut bb[..n]).is_err() || ba[..n] != bb[..n] {
            return false;
        }
    }
}

pub fn launch_agent_path(home: &Path) -> PathBuf {
    home.join(format!("Library/LaunchAgents/{LAUNCH_AGENT_LABEL}.plist"))
}

pub fn daemon_log_path(home: &Path) -> PathBuf {
    home.join("Library/Logs/mango-harnessd.log")
}

pub fn render_launch_agent_plist(daemon_exe: &Path, home: &Path) -> String {
    let exe = xml_escape(&daemon_exe.display().to_string());
    let log = xml_escape(&daemon_log_path(home).display().to_string());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{LAUNCH_AGENT_LABEL}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{exe}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<true/>
	<key>ThrottleInterval</key>
	<integer>2</integer>
	<key>ExitTimeOut</key>
	<integer>30</integer>
	<key>StandardErrorPath</key>
	<string>{log}</string>
</dict>
</plist>
"#
    )
}

pub fn parse_plist_program(xml: &str) -> Option<PathBuf> {
    let (_, after_key) = xml.split_once("<key>ProgramArguments</key>")?;
    let (_, after_array) = after_key.split_once("<array>")?;
    let (array_body, _) = after_array.split_once("</array>")?;
    let (_, after_open) = array_body.split_once("<string>")?;
    let (raw, _) = after_open.split_once("</string>")?;
    let unescaped = xml_unescape(raw.trim());
    (!unescaped.is_empty()).then(|| PathBuf::from(unescaped))
}

pub fn is_managed_daemon_path(path: &Path, data_dir: &Path) -> bool {
    if path.starts_with(data_dir.join("local/bin")) {
        return true;
    }
    let components: Vec<_> = path.components().collect();
    if components.len() >= 3 {
        let tail = &components[components.len() - 3..];
        if tail[0].as_os_str() == "Contents"
            && tail[1].as_os_str() == "Helpers"
            && tail[2].as_os_str() == "mango-harnessd"
        {
            return true;
        }
    }
    false
}

pub fn sync_launch_agent_plist(
    home: &Path,
    data_dir: &Path,
    daemon_exe: &Path,
    is_feed_managed: bool,
) -> anyhow::Result<(PathBuf, bool)> {
    let plist_path = launch_agent_path(home);
    let desired = render_launch_agent_plist(daemon_exe, home);
    if let Ok(existing) = fs::read_to_string(&plist_path)
        && let Some(existing_exe) = parse_plist_program(&existing)
    {
        if existing_exe.is_file()
            && !is_feed_managed
            && !is_managed_daemon_path(&existing_exe, data_dir)
        {
            return Ok((plist_path, false));
        }
        if existing == desired {
            return Ok((plist_path, false));
        }
    }
    if let Some(dir) = plist_path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    if let Some(log_dir) = daemon_log_path(home).parent() {
        fs::create_dir_all(log_dir)
            .with_context(|| format!("cannot create {}", log_dir.display()))?;
    }
    let tmp = plist_path.with_extension(format!("plist.{}.tmp", std::process::id()));
    fs::write(&tmp, desired.as_bytes())
        .with_context(|| format!("cannot write {}", tmp.display()))?;
    fs::rename(&tmp, &plist_path)
        .with_context(|| format!("cannot update {}", plist_path.display()))?;
    Ok((plist_path, true))
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn xml_unescape(input: &str) -> String {
    input
        .replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&gt;", ">")
        .replace("&lt;", "<")
        .replace("&amp;", "&")
}

pub fn ensure_running() -> anyhow::Result<BootstrapOutcome> {
    let home = std::env::home_dir().context("HOME is not set")?;
    let config_dir = paths::config_dir().context("HOME is not set")?;
    let data_dir = paths::data_dir().context("HOME is not set")?;
    let env_url = std::env::var("MANGO_HARNESS_URL").ok();
    let mode = detect_mode(&config_dir, env_url.as_deref())?;
    let Mode::Local { url, .. } = mode else {
        return Ok(BootstrapOutcome::Remote {
            url: mode.url().to_owned(),
        });
    };

    let current_exe = std::env::current_exe().context("cannot find current executable")?;
    let Some(source) = find_daemon_source(&current_exe, &data_dir) else {
        return Ok(BootstrapOutcome::NoBundledDaemon);
    };

    let token = match std::env::var("MANGO_HARNESS_TOKEN") {
        Ok(token) if !token.trim().is_empty() => token.trim().to_owned(),
        _ => ensure_owner_token(&config_dir.join("token"))?,
    };
    fs::create_dir_all(&data_dir)
        .with_context(|| format!("cannot create {}", data_dir.display()))?;

    let is_feed_managed = matches!(source, DaemonSource::FeedManaged(_));
    let daemon_exe = match source {
        DaemonSource::FeedManaged(path) | DaemonSource::Bundled(path) => path,
        DaemonSource::EphemeralBundled {
            source_dir,
            resources_dir,
        } => stage_local_helpers(&source_dir, resources_dir.as_deref(), &data_dir)?,
    };

    let (plist_path, _plist_changed) = if cfg!(target_os = "macos") {
        sync_launch_agent_plist(&home, &data_dir, &daemon_exe, is_feed_managed)?
    } else {
        (launch_agent_path(&home), false)
    };

    if let Some(probe) = probe_daemon(&url, &token) {
        if probe.build == BUILD || is_feed_managed {
            return Ok(BootstrapOutcome::AlreadyRunning {
                url,
                build: probe.build,
                daemon_exe,
            });
        }
        let via_launch_agent = restart_local_daemon(&url, &token, &home, &daemon_exe, &plist_path)?;
        wait_for_daemon(&url, &token, Some(BUILD))?;
        return Ok(BootstrapOutcome::Restarted {
            url,
            daemon_exe,
            via_launch_agent,
        });
    }

    let via_launch_agent = start_local_daemon(&home, &daemon_exe, &plist_path)?;
    wait_for_daemon(&url, &token, None)?;
    Ok(BootstrapOutcome::Started {
        url,
        daemon_exe,
        via_launch_agent,
    })
}

pub fn install_launch_agent() -> anyhow::Result<String> {
    let home = std::env::home_dir().context("HOME is not set")?;
    let config_dir = paths::config_dir().context("HOME is not set")?;
    let data_dir = paths::data_dir().context("HOME is not set")?;
    let env_url = std::env::var("MANGO_HARNESS_URL").ok();
    let mode = detect_mode(&config_dir, env_url.as_deref())?;
    if let Mode::Remote { url, .. } = mode {
        bail!(
            "remote daemon is configured ({url}); leaving ~/.config/mango-harness/client.toml untouched"
        );
    }
    let current_exe = std::env::current_exe().context("cannot find current executable")?;
    let source = find_daemon_source(&current_exe, &data_dir)
        .context("no bundled or installed mango-harnessd binary found")?;
    let _ = ensure_owner_token(&config_dir.join("token"))?;
    fs::create_dir_all(&data_dir)
        .with_context(|| format!("cannot create {}", data_dir.display()))?;
    let is_feed_managed = matches!(source, DaemonSource::FeedManaged(_));
    let daemon_exe = match source {
        DaemonSource::FeedManaged(path) | DaemonSource::Bundled(path) => path,
        DaemonSource::EphemeralBundled {
            source_dir,
            resources_dir,
        } => stage_local_helpers(&source_dir, resources_dir.as_deref(), &data_dir)?,
    };
    if !cfg!(target_os = "macos") {
        return Ok(format!(
            "Local daemon ready at {} (LaunchAgent installation applies on macOS).",
            daemon_exe.display()
        ));
    }
    let (plist_path, _) = sync_launch_agent_plist(&home, &data_dir, &daemon_exe, is_feed_managed)?;
    if should_use_launchctl(&home) {
        bootstrap_launch_agent(&plist_path)?;
        return Ok(format!(
            "Installed and loaded LaunchAgent {} -> {}",
            plist_path.display(),
            daemon_exe.display()
        ));
    }
    Ok(format!(
        "Wrote LaunchAgent {} -> {} (launchctl skipped: isolated HOME or {NO_LAUNCHAGENT_ENV})",
        plist_path.display(),
        daemon_exe.display()
    ))
}

pub fn stop_local_daemon() -> anyhow::Result<String> {
    let home = std::env::home_dir().context("HOME is not set")?;
    let config_dir = paths::config_dir().context("HOME is not set")?;
    let env_url = std::env::var("MANGO_HARNESS_URL").ok();
    let mode = detect_mode(&config_dir, env_url.as_deref())?;
    if let Mode::Remote { url, .. } = mode {
        bail!("remote daemon is configured ({url}); refusing to stop a remote daemon");
    }
    if cfg!(target_os = "macos") && should_use_launchctl(&home) {
        let uid = current_uid()?;
        let target = format!("gui/{uid}/{LAUNCH_AGENT_LABEL}");
        let output = Command::new("/bin/launchctl")
            .args(["bootout", &target])
            .output()
            .context("cannot run launchctl")?;
        if output.status.success() {
            return Ok(format!("Stopped local LaunchAgent ({LAUNCH_AGENT_LABEL})."));
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("Could not find service") || stderr.contains("No such process") {
            return Ok(format!("LaunchAgent ({LAUNCH_AGENT_LABEL}) is not loaded."));
        }
        bail!("launchctl bootout failed: {}", stderr.trim());
    }
    bail!("local LaunchAgent stop is only supported on macOS with the active user session");
}

pub fn status() -> anyhow::Result<DaemonStatus> {
    let home = std::env::home_dir().context("HOME is not set")?;
    let config_dir = paths::config_dir().context("HOME is not set")?;
    let data_dir = paths::data_dir().context("HOME is not set")?;
    let env_url = std::env::var("MANGO_HARNESS_URL").ok();
    let mode = detect_mode(&config_dir, env_url.as_deref())?;
    let config_path = config_dir.join("client.toml");
    let token_path = config_dir.join("token");
    let token = std::env::var("MANGO_HARNESS_TOKEN")
        .ok()
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
        .or_else(|| {
            fs::read_to_string(&token_path)
                .ok()
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
        });
    let token_exists = token.is_some();

    let source = std::env::current_exe()
        .ok()
        .and_then(|exe| find_daemon_source(&exe, &data_dir));
    let feed_managed = matches!(source, Some(DaemonSource::FeedManaged(_)));
    let daemon_source = match source {
        Some(DaemonSource::FeedManaged(p) | DaemonSource::Bundled(p)) => Some(p),
        Some(DaemonSource::EphemeralBundled { source_dir, .. }) => {
            Some(source_dir.join("mango-harnessd"))
        }
        None => None,
    };

    let (launch_agent_path, launch_agent_exe, launch_agent_loaded) = if cfg!(target_os = "macos") {
        let path = launch_agent_path(&home);
        let exe = fs::read_to_string(&path)
            .ok()
            .and_then(|xml| parse_plist_program(&xml));
        let loaded = if should_use_launchctl(&home) {
            Some(is_launch_agent_loaded())
        } else {
            None
        };
        (Some(path), exe, loaded)
    } else {
        (None, None, None)
    };

    let probe = token
        .as_deref()
        .and_then(|tok| probe_daemon(mode.url(), tok));
    let reachable = probe.is_some() || tcp_reachable(mode.url());

    Ok(DaemonStatus {
        mode,
        config_path,
        token_exists,
        daemon_source,
        feed_managed,
        launch_agent_path,
        launch_agent_exe,
        launch_agent_loaded,
        reachable,
        running_build: probe.as_ref().map(|p| p.build.clone()),
        running_os: probe.as_ref().map(|p| p.os.clone()),
        running_arch: probe.as_ref().map(|p| p.arch.clone()),
        running_data_dir: probe.as_ref().map(|p| p.data_dir.clone()),
        running_addrs: probe.map_or_else(Vec::new, |p| p.addrs),
    })
}

fn probe_daemon(url: &str, token: &str) -> Option<DaemonProbe> {
    let endpoint = format!("{}/v1/machines", url.trim_end_matches('/'));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(PROBE_TIMEOUT))
        .timeout_recv_response(Some(PROBE_TIMEOUT))
        .build()
        .into();
    let mut response = agent
        .get(&endpoint)
        .header("Authorization", format!("Bearer {token}"))
        .call()
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body = response.body_mut().read_to_string().ok()?;
    let parsed: MachinesProbe = serde_json::from_str(&body).ok()?;
    Some(parsed.daemon)
}

fn tcp_reachable(url: &str) -> bool {
    let Some((host, port)) = parse_http_host_port(url) else {
        return false;
    };
    let addr: SocketAddr = match host.as_str() {
        "localhost" | "127.0.0.1" => ([127, 0, 0, 1], port).into(),
        "::1" => ([0, 0, 0, 0, 0, 0, 0, 1], port).into(),
        _ => return false,
    };
    TcpStream::connect_timeout(&addr, PROBE_TIMEOUT).is_ok()
}

fn wait_for_daemon(url: &str, token: &str, expected_build: Option<&str>) -> anyhow::Result<()> {
    let deadline = Instant::now() + READY_TIMEOUT;
    let mut last_build = None;
    while Instant::now() < deadline {
        if let Some(probe) = probe_daemon(url, token) {
            if expected_build.is_none_or(|want| probe.build == want) {
                return Ok(());
            }
            last_build = Some(probe.build);
        }
        std::thread::sleep(READY_POLL);
    }
    if let (Some(want), Some(got)) = (expected_build, last_build) {
        bail!("local daemon on {url} is still running build {got} after restart (expected {want})");
    }
    bail!(
        "local daemon did not answer on {url} within {}s",
        READY_TIMEOUT.as_secs()
    )
}

fn start_local_daemon(home: &Path, daemon_exe: &Path, plist_path: &Path) -> anyhow::Result<bool> {
    if cfg!(target_os = "macos") && should_use_launchctl(home) {
        match bootstrap_launch_agent(plist_path) {
            Ok(()) => return Ok(true),
            Err(error) => {
                tracing::warn!(%error, "launchctl bootstrap failed, falling back to direct spawn");
            }
        }
    }
    spawn_detached(home, daemon_exe)?;
    Ok(false)
}

fn restart_local_daemon(
    url: &str,
    token: &str,
    home: &Path,
    daemon_exe: &Path,
    plist_path: &Path,
) -> anyhow::Result<bool> {
    if cfg!(target_os = "macos") && should_use_launchctl(home) {
        // Reload via launchctl so macOS always launches the new executable path at plist_path
        // even after an in-place .app bundle swap (RENAME_EXCHANGE / Finder replace).
        bootstrap_launch_agent(plist_path)?;
        return Ok(true);
    }
    let _ = request_daemon_restart(url, token);
    if !tcp_reachable(url) {
        spawn_detached(home, daemon_exe)?;
    }
    Ok(false)
}

fn request_daemon_restart(url: &str, token: &str) -> anyhow::Result<()> {
    let endpoint = format!("{}/v1/daemon/restart", url.trim_end_matches('/'));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(PROBE_TIMEOUT))
        .timeout_recv_response(Some(Duration::from_secs(2)))
        .build()
        .into();
    let response = agent
        .post(&endpoint)
        .header("Authorization", format!("Bearer {token}"))
        .send_empty()
        .context("restart request failed")?;
    if !response.status().is_success() {
        bail!("daemon restart returned {}", response.status());
    }
    Ok(())
}

fn spawn_detached(home: &Path, daemon_exe: &Path) -> anyhow::Result<()> {
    let log_path = daemon_log_path(home);
    if let Some(dir) = log_path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    let stderr = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map(Stdio::from)
        .unwrap_or_else(|_| Stdio::null());
    Command::new(daemon_exe)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr)
        .process_group(0)
        .spawn()
        .with_context(|| format!("cannot start {}", daemon_exe.display()))?;
    Ok(())
}

fn should_use_launchctl(home: &Path) -> bool {
    if !cfg!(target_os = "macos") {
        return false;
    }
    if let Ok(raw) = std::env::var(NO_LAUNCHAGENT_ENV)
        && matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes"
        )
    {
        return false;
    }
    let Some(real_home) = real_macos_home() else {
        return false;
    };
    let canonical_home = fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    let canonical_real = fs::canonicalize(&real_home).unwrap_or(real_home);
    canonical_home == canonical_real
}

fn real_macos_home() -> Option<PathBuf> {
    let user = Command::new("/usr/bin/id").arg("-un").output().ok()?;
    if !user.status.success() {
        return None;
    }
    let username = String::from_utf8_lossy(&user.stdout).trim().to_owned();
    if username.is_empty() {
        return None;
    }
    let output = Command::new("/usr/bin/dscl")
        .args([
            ".",
            "-read",
            &format!("/Users/{username}"),
            "NFSHomeDirectory",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let value = text.strip_prefix("NFSHomeDirectory:")?.trim();
    (!value.is_empty()).then(|| PathBuf::from(value))
}

fn current_uid() -> anyhow::Result<String> {
    let output = Command::new("/usr/bin/id")
        .arg("-u")
        .output()
        .context("cannot determine uid")?;
    if !output.status.success() {
        bail!("id -u failed");
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn is_launch_agent_loaded() -> bool {
    let Ok(uid) = current_uid() else {
        return false;
    };
    Command::new("/bin/launchctl")
        .args(["print", &format!("gui/{uid}/{LAUNCH_AGENT_LABEL}")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn bootstrap_launch_agent(plist_path: &Path) -> anyhow::Result<()> {
    let uid = current_uid()?;
    let domain = format!("gui/{uid}");
    let service = format!("{domain}/{LAUNCH_AGENT_LABEL}");
    let _ = Command::new("/bin/launchctl")
        .args(["bootout", &service])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let unload_deadline = Instant::now() + Duration::from_secs(2);
    while is_launch_agent_loaded() && Instant::now() < unload_deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    let mut last_stderr = String::new();
    for attempt in 0..3 {
        let output = Command::new("/bin/launchctl")
            .args(["bootstrap", &domain])
            .arg(plist_path)
            .output()
            .context("cannot run launchctl bootstrap")?;
        if output.status.success() {
            let _ = Command::new("/bin/launchctl")
                .args(["kickstart", &service])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            return Ok(());
        }
        last_stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        if attempt < 2 {
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    bail!("launchctl bootstrap failed: {last_stderr}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_config_defaults_to_local_mode() {
        let dir = tempfile::tempdir().unwrap();
        let mode = detect_mode(dir.path(), None).unwrap();
        assert_eq!(
            mode,
            Mode::Local {
                url: DEFAULT_LOCAL_URL.into(),
                config_exists: false,
            }
        );
        assert!(!dir.path().join("client.toml").exists());
    }

    #[test]
    fn remote_client_toml_is_preserved_and_detected_as_remote() {
        let dir = tempfile::tempdir().unwrap();
        let client_toml = dir.path().join("client.toml");
        let original = "url = \"http://100.117.74.1:4870\"\n";
        fs::write(&client_toml, original).unwrap();
        let mode = detect_mode(dir.path(), None).unwrap();
        assert_eq!(
            mode,
            Mode::Remote {
                url: "http://100.117.74.1:4870".into(),
                from_env: false,
            }
        );
        assert_eq!(fs::read_to_string(&client_toml).unwrap(), original);
    }

    #[test]
    fn loopback_client_toml_stays_local_and_env_overrides() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("client.toml"),
            "url = \"http://localhost:4870\"\n",
        )
        .unwrap();
        assert!(detect_mode(dir.path(), None).unwrap().is_local());
        let remote = detect_mode(dir.path(), Some("http://100.64.0.7:4870")).unwrap();
        assert_eq!(
            remote,
            Mode::Remote {
                url: "http://100.64.0.7:4870".into(),
                from_env: true,
            }
        );
        let custom_port = detect_mode(dir.path(), Some("http://127.0.0.1:19876")).unwrap();
        assert_eq!(
            custom_port,
            Mode::Remote {
                url: "http://127.0.0.1:19876".into(),
                from_env: true,
            }
        );
    }

    #[test]
    fn owner_token_is_created_with_0600_and_reused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config/token");
        let first = ensure_owner_token(&path).unwrap();
        assert_eq!(first.len(), 64);
        assert_eq!(ensure_owner_token(&path).unwrap(), first);
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn finds_feed_managed_before_bundled_and_flags_ephemeral_dmg_paths() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let app = dir.path().join("Applications/Mango Harness.app");
        let desktop = app.join("Contents/MacOS/mango-harness");
        let helper = app.join("Contents/Helpers/mango-harnessd");
        fs::create_dir_all(desktop.parent().unwrap()).unwrap();
        fs::create_dir_all(helper.parent().unwrap()).unwrap();
        fs::write(&desktop, b"desktop").unwrap();
        fs::write(&helper, b"daemon").unwrap();

        assert_eq!(
            find_daemon_source(&desktop, &data),
            Some(DaemonSource::Bundled(helper.clone()))
        );

        let feed_daemon = data.join("current/bin/mango-harnessd");
        fs::create_dir_all(feed_daemon.parent().unwrap()).unwrap();
        fs::write(&feed_daemon, b"feed").unwrap();
        assert_eq!(
            find_daemon_source(&desktop, &data),
            Some(DaemonSource::FeedManaged(feed_daemon))
        );

        assert!(is_ephemeral_path(Path::new(
            "/Volumes/Mango Harness/Mango Harness.app"
        )));
        assert!(is_ephemeral_path(Path::new(
            "/private/var/folders/aa/bb/T/AppTranslocation/1234/d/Mango Harness.app"
        )));
        assert!(!is_ephemeral_path(Path::new(
            "/Applications/Mango Harness.app"
        )));
    }

    #[test]
    fn stages_ephemeral_helpers_and_licenses_with_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let src_bin = dir.path().join("Helpers");
        let src_res = dir.path().join("Resources");
        let data = dir.path().join("data");
        fs::create_dir_all(&src_bin).unwrap();
        fs::create_dir_all(&src_res).unwrap();
        for name in BUNDLED_HELPERS {
            fs::write(src_bin.join(name), format!("bin-{name}")).unwrap();
        }
        for name in BUNDLED_LICENSES {
            fs::write(src_res.join(name), format!("lic-{name}")).unwrap();
        }

        let staged = stage_local_helpers(&src_bin, Some(&src_res), &data).unwrap();
        assert_eq!(staged, data.join("local/bin/mango-harnessd"));
        for name in BUNDLED_HELPERS {
            let target = data.join("local/bin").join(name);
            assert_eq!(fs::read_to_string(&target).unwrap(), format!("bin-{name}"));
            let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o755);
        }
        for name in BUNDLED_LICENSES {
            let target = data.join("local/licenses").join(name);
            assert_eq!(fs::read_to_string(&target).unwrap(), format!("lic-{name}"));
        }
    }

    #[test]
    fn launch_agent_plist_roundtrips_and_preserves_feed_managed_installs() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let data = home.join(".local/share/mango-harness");
        let bundled = dir
            .path()
            .join("Applications/Mango & Harness.app/Contents/Helpers/mango-harnessd");
        fs::create_dir_all(bundled.parent().unwrap()).unwrap();
        fs::write(&bundled, b"bin").unwrap();

        let (plist, changed) = sync_launch_agent_plist(&home, &data, &bundled, false).unwrap();
        assert!(changed);
        let xml = fs::read_to_string(&plist).unwrap();
        assert!(xml.contains("Mango &amp; Harness.app"));
        assert_eq!(parse_plist_program(&xml), Some(bundled.clone()));

        // Re-running with the same path is a no-op.
        let (_, changed_again) = sync_launch_agent_plist(&home, &data, &bundled, false).unwrap();
        assert!(!changed_again);

        // If a feed-managed plist exists and its target is on disk, a bundled launch does not overwrite it.
        let feed_bin = data.join("current/bin/mango-harnessd");
        fs::create_dir_all(feed_bin.parent().unwrap()).unwrap();
        fs::write(&feed_bin, b"feed").unwrap();
        let (_, feed_written) = sync_launch_agent_plist(&home, &data, &feed_bin, true).unwrap();
        assert!(feed_written);
        let (_, bundled_blocked) = sync_launch_agent_plist(&home, &data, &bundled, false).unwrap();
        assert!(!bundled_blocked);
        let kept = parse_plist_program(&fs::read_to_string(&plist).unwrap());
        assert_eq!(kept, Some(feed_bin));
    }

    #[test]
    fn launch_agent_updates_from_staged_dmg_copy_to_applications_and_repairs_missing_binary() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let data = home.join(".local/share/mango-harness");
        let staged = data.join("local/bin/mango-harnessd");
        let apps_bin = dir
            .path()
            .join("Applications/Mango Harness.app/Contents/Helpers/mango-harnessd");
        fs::create_dir_all(staged.parent().unwrap()).unwrap();
        fs::create_dir_all(apps_bin.parent().unwrap()).unwrap();
        fs::write(&staged, b"dmg-bin").unwrap();
        fs::write(&apps_bin, b"apps-bin").unwrap();

        let (plist, changed) = sync_launch_agent_plist(&home, &data, &staged, false).unwrap();
        assert!(changed);
        assert_eq!(
            parse_plist_program(&fs::read_to_string(&plist).unwrap()),
            Some(staged)
        );

        let (_, migrated) = sync_launch_agent_plist(&home, &data, &apps_bin, false).unwrap();
        assert!(migrated);
        assert_eq!(
            parse_plist_program(&fs::read_to_string(&plist).unwrap()),
            Some(apps_bin.clone())
        );

        // If a custom/feed binary disappears from disk, sync repairs the LaunchAgent.
        let missing = dir.path().join("gone/mango-harnessd");
        fs::write(&plist, render_launch_agent_plist(&missing, &home)).unwrap();
        let (_, repaired) = sync_launch_agent_plist(&home, &data, &apps_bin, false).unwrap();
        assert!(repaired);
        assert_eq!(
            parse_plist_program(&fs::read_to_string(&plist).unwrap()),
            Some(apps_bin)
        );
    }

    #[test]
    fn parse_http_host_port_handles_loopback_and_rejects_https() {
        assert_eq!(
            parse_http_host_port("http://127.0.0.1:4870"),
            Some(("127.0.0.1".into(), 4870))
        );
        assert_eq!(
            parse_http_host_port("http://localhost:4870/v1/ws"),
            Some(("localhost".into(), 4870))
        );
        assert_eq!(
            parse_http_host_port("http://[::1]:4870"),
            Some(("::1".into(), 4870))
        );
        assert!(is_loopback_url("http://127.0.0.1:4870"));
        assert!(is_loopback_url("http://localhost:4870"));
        assert!(is_loopback_url("http://[::1]:4870"));
        assert!(!is_loopback_url("http://100.117.74.1:4870"));
        assert!(!is_loopback_url("https://127.0.0.1:4870"));
    }
}
