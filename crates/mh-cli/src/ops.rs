use std::time::Duration;

use anyhow::{Context, bail};
use mh_client::local_daemon::{self, BootstrapOutcome, DaemonStatus, Mode};
use mh_client::{Config, Endpoint, FsMediaInfo, fs_media_info_path};
use mh_protocol::envelope::ClientKind;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;

use crate::args::{DaemonVerb, PushVerb, SessionVerb};
use crate::retry::{Budget, is_transient_http_status, is_transient_ureq};

const CONNECT_LIMIT: Duration = Duration::from_secs(10);
const REPLY_LIMIT: Duration = Duration::from_secs(30);

#[derive(Debug)]
struct SessionSummary {
    key: String,
    provider: String,
    pid: u32,
    provider_pid: Option<u32>,
    alive: bool,
    attached: bool,
    in_flight: usize,
    tail_seq: u64,
}

fn parse_sessions(body: &str) -> anyhow::Result<Vec<SessionSummary>> {
    let items: Vec<Value> =
        serde_json::from_str(body.trim()).context("invalid sessions response")?;
    Ok(items
        .into_iter()
        .map(|item| SessionSummary {
            key: item["key"].as_str().unwrap_or_default().to_owned(),
            provider: item["provider"].as_str().unwrap_or_default().to_owned(),
            pid: item["pid"].as_u64().unwrap_or_default() as u32,
            provider_pid: item["provider_pid"].as_u64().map(|p| p as u32),
            alive: item["alive"].as_bool().unwrap_or(false),
            attached: item["attached"].as_bool().unwrap_or(false),
            in_flight: item["in_flight"].as_u64().unwrap_or_default() as usize,
            tail_seq: item["tail_seq"].as_u64().unwrap_or_default(),
        })
        .collect())
}

#[derive(Debug)]
struct PushDeviceSummary {
    id: String,
    environment: String,
}

#[derive(Debug)]
struct PushStatusSummary {
    relay_configured: bool,
    devices: Vec<PushDeviceSummary>,
    open_gates: Vec<(String, String)>,
    told_gates: Vec<(String, String)>,
    held_gates: Vec<(String, String)>,
    in_flight_gates: Vec<(String, String)>,
    notifying_bots: Vec<String>,
    muted_bots: Vec<String>,
    notifying_groups: Vec<String>,
    muted_groups: Vec<String>,
}

fn parse_string_list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn parse_gate_list(value: &Value) -> Vec<(String, String)> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|pair| {
                    let arr = pair.as_array()?;
                    let agent = arr.first()?.as_str()?.to_owned();
                    let gate = arr.get(1)?.as_str()?.to_owned();
                    Some((agent, gate))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_push_status(body: &str) -> anyhow::Result<PushStatusSummary> {
    let parsed: Value =
        serde_json::from_str(body.trim()).context("invalid push status response")?;
    let devices = parsed["devices"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| PushDeviceSummary {
                    id: item["id"].as_str().unwrap_or_default().to_owned(),
                    environment: item["environment"].as_str().unwrap_or_default().to_owned(),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(PushStatusSummary {
        relay_configured: parsed["relay_configured"].as_bool().unwrap_or(false),
        devices,
        open_gates: parse_gate_list(&parsed["open_gates"]),
        told_gates: parse_gate_list(&parsed["told_gates"]),
        held_gates: parse_gate_list(&parsed["held_gates"]),
        in_flight_gates: parse_gate_list(&parsed["in_flight_gates"]),
        notifying_bots: parse_string_list(&parsed["notifying_bots"]),
        muted_bots: parse_string_list(&parsed["muted_bots"]),
        notifying_groups: parse_string_list(&parsed["notifying_groups"]),
        muted_groups: parse_string_list(&parsed["muted_groups"]),
    })
}

fn format_string_list(items: &[String]) -> String {
    if items.is_empty() {
        return "none".to_owned();
    }
    items.join(", ")
}

fn format_gate_list(gates: &[(String, String)]) -> String {
    if gates.is_empty() {
        return "none".to_owned();
    }
    gates
        .iter()
        .map(|(agent, gate)| format!("{agent}/{gate}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_push_status(status: &PushStatusSummary) -> String {
    let devices = if status.devices.is_empty() {
        "none".to_owned()
    } else {
        status
            .devices
            .iter()
            .map(|d| format!("{} ({})", d.id, d.environment))
            .collect::<Vec<_>>()
            .join(", ")
    };
    [
        format!(
            "relay: {}",
            if status.relay_configured {
                "configured"
            } else {
                "disabled"
            }
        ),
        format!("devices: {devices}"),
        format!("open_gates: {}", format_gate_list(&status.open_gates)),
        format!("told_gates: {}", format_gate_list(&status.told_gates)),
        format!("held_gates: {}", format_gate_list(&status.held_gates)),
        format!(
            "in_flight_gates: {}",
            format_gate_list(&status.in_flight_gates)
        ),
        format!(
            "notifying_bots: {}",
            format_string_list(&status.notifying_bots)
        ),
        format!("muted_bots: {}", format_string_list(&status.muted_bots)),
        format!(
            "notifying_groups: {}",
            format_string_list(&status.notifying_groups)
        ),
        format!("muted_groups: {}", format_string_list(&status.muted_groups)),
    ]
    .join("\n")
}

pub fn run_push(verb: PushVerb, me: Option<&str>) -> anyhow::Result<String> {
    match verb {
        PushVerb::Status => {
            if me.is_some_and(|agent| agent != "chief") {
                bail!("only the owner and the Chief can inspect push notification status");
            }
            let endpoint = Config::load(ClientKind::Cli)?.endpoint;
            let body = request_get(&endpoint, "/v1/push/status")?;
            let status = parse_push_status(&body)?;
            Ok(format_push_status(&status))
        }
    }
}

pub fn run_session(verb: SessionVerb, me: Option<&str>) -> anyhow::Result<String> {
    match verb {
        SessionVerb::List => {
            if me.is_some_and(|agent| agent != "chief") {
                bail!("only the owner and the Chief can inspect live sessions");
            }
            let endpoint = Config::load(ClientKind::Cli)?.endpoint;
            let body = request_get(&endpoint, "/v1/sessions")?;
            let sessions = parse_sessions(&body)?;
            Ok(format_sessions(&sessions))
        }
        SessionVerb::Stop { key, all } => {
            if me.is_some() {
                bail!("only the owner can stop sessions");
            }
            let endpoint = Config::load(ClientKind::Cli)?.endpoint;
            if all {
                let body = request_post(&endpoint, "/v1/sessions/stop-all")?;
                let parsed: Value = serde_json::from_str(body.trim()).unwrap_or(Value::Null);
                let count = parsed["stopped"].as_u64().unwrap_or(0);
                return Ok(format!("Stopped {count} live session(s)."));
            }
            let key = key.context("provide a session key or --all")?;
            let encoded = utf8_percent_encode(&key, NON_ALPHANUMERIC);
            let body = request_post(&endpoint, &format!("/v1/sessions/{encoded}/stop"))?;
            let parsed: Value = serde_json::from_str(body.trim()).unwrap_or(Value::Null);
            if parsed["stopped"].as_bool().unwrap_or(false) {
                Ok(format!("Stopped session {key}."))
            } else {
                Ok(format!("No live session found for {key}."))
            }
        }
    }
}

pub fn run_daemon(verb: DaemonVerb, me: Option<&str>) -> anyhow::Result<String> {
    if matches!(verb, DaemonVerb::Status) {
        if me.is_some_and(|agent| agent != "chief") {
            bail!("only the owner and the Chief can inspect daemon status");
        }
        return Ok(format_daemon_status(&local_daemon::status()?));
    }
    if me.is_some() {
        bail!("only the owner can manage the daemon");
    }
    match verb {
        DaemonVerb::Status => unreachable!(),
        DaemonVerb::Install => local_daemon::install_launch_agent(),
        DaemonVerb::Start => match local_daemon::ensure_running()? {
            BootstrapOutcome::Remote { url } => Ok(format!(
                "Remote daemon configured ({url}); local daemon was not started."
            )),
            BootstrapOutcome::NoBundledDaemon => {
                bail!("no bundled or installed mango-harnessd binary found")
            }
            BootstrapOutcome::AlreadyRunning {
                url,
                build,
                daemon_exe,
            } => Ok(format!(
                "Local daemon already running at {url} (build {build}, {}).",
                daemon_exe.display()
            )),
            BootstrapOutcome::Started {
                url,
                daemon_exe,
                via_launch_agent,
            } => Ok(format!(
                "Started local daemon at {url} ({}, launch_agent={via_launch_agent}).",
                daemon_exe.display()
            )),
            BootstrapOutcome::Restarted {
                url,
                daemon_exe,
                via_launch_agent,
            } => Ok(format!(
                "Restarted local daemon at {url} ({}, launch_agent={via_launch_agent}).",
                daemon_exe.display()
            )),
        },
        DaemonVerb::Stop => local_daemon::stop_local_daemon(),
        DaemonVerb::Restart => {
            let endpoint = Config::load(ClientKind::Cli)?.endpoint;
            let body = request_post_once(&endpoint, "/v1/daemon/restart")?;
            let parsed: Value = serde_json::from_str(body.trim()).unwrap_or(Value::Null);
            let exe = parsed["exe"].as_str().unwrap_or("mango-harnessd");
            Ok(format!(
                "Daemon restart requested ({exe}); live sessions preserved."
            ))
        }
    }
}

pub fn run_media_inspect(raw_path: &str, me: Option<&str>) -> anyhow::Result<String> {
    if me.is_some_and(|agent| agent != "chief") {
        bail!("only the owner and the Chief can inspect media files");
    }
    let path = normalize_media_path(raw_path);
    let endpoint = Config::load(ClientKind::Cli)?.endpoint;
    let body = request_get(&endpoint, &fs_media_info_path(&path))?;
    let info: FsMediaInfo =
        serde_json::from_str(body.trim()).context("invalid media info response")?;
    Ok(format_media_info(&info))
}

fn normalize_media_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed
        .strip_prefix("file://localhost/")
        .or_else(|| trimmed.strip_prefix("FILE://localhost/"))
    {
        let clean = rest.split(['#', '?']).next().unwrap_or(rest);
        let decoded = percent_encoding::percent_decode_str(clean).decode_utf8_lossy();
        return format!("/{decoded}");
    }
    if let Some(rest) = trimmed
        .strip_prefix("file://")
        .or_else(|| trimmed.strip_prefix("FILE://"))
    {
        let clean = rest.split(['#', '?']).next().unwrap_or(rest);
        return percent_encoding::percent_decode_str(clean)
            .decode_utf8_lossy()
            .into_owned();
    }
    trimmed.to_owned()
}

fn format_media_info(info: &FsMediaInfo) -> String {
    let kind = info.kind.as_deref().unwrap_or("other");
    let mut lines = vec![
        format!("path: {}", info.path),
        format!("name: {}", info.name),
        format!("kind: {kind}"),
        format!("mime: {}", info.mime),
        format!("size: {} bytes", info.size),
        format!("previewable: {}", info.previewable),
    ];
    if let Some(pages) = info.page_count {
        lines.push(format!("pages: {pages}"));
    }
    lines.join("\n")
}

fn format_daemon_status(status: &DaemonStatus) -> String {
    let mut lines = Vec::new();
    match &status.mode {
        Mode::Local { url, config_exists } => {
            lines.push(format!(
                "mode: local ({url}, client.toml={})",
                if *config_exists { "present" } else { "default" }
            ));
        }
        Mode::Remote { url, from_env } => {
            lines.push(format!(
                "mode: remote ({url}, source={})",
                if *from_env { "env" } else { "client.toml" }
            ));
        }
    }
    lines.push(format!("config: {}", status.config_path.display()));
    lines.push(format!(
        "token: {}",
        if status.token_exists {
            "present"
        } else {
            "missing"
        }
    ));
    if let Some(src) = &status.daemon_source {
        let kind = if status.feed_managed {
            "feed"
        } else {
            "bundled"
        };
        lines.push(format!("daemon_binary: {} ({kind})", src.display()));
    } else {
        lines.push("daemon_binary: none".to_owned());
    }
    if let Some(plist) = &status.launch_agent_path {
        let state = match (&status.launch_agent_exe, status.launch_agent_loaded) {
            (Some(exe), Some(true)) => format!("loaded -> {}", exe.display()),
            (Some(exe), Some(false)) => format!("installed (not loaded) -> {}", exe.display()),
            (Some(exe), None) => format!("installed -> {}", exe.display()),
            (None, _) => "not installed".to_owned(),
        };
        lines.push(format!("launch_agent: {} ({state})", plist.display()));
    }
    if status.reachable {
        let detail = match (
            &status.running_build,
            &status.running_os,
            &status.running_arch,
        ) {
            (Some(build), Some(os), Some(arch)) => format!("v{build} ({os}/{arch})"),
            _ => "reachable".to_owned(),
        };
        lines.push(format!("status: running — {detail}"));
        if !status.running_addrs.is_empty() {
            lines.push(format!("addrs: {}", status.running_addrs.join(", ")));
        }
        if let Some(data_dir) = &status.running_data_dir {
            lines.push(format!("data_dir: {data_dir}"));
        }
    } else {
        lines.push("status: stopped".to_owned());
    }
    lines.join("\n")
}

fn format_sessions(sessions: &[SessionSummary]) -> String {
    if sessions.is_empty() {
        return "No live sessions.".to_owned();
    }
    sessions
        .iter()
        .map(|s| {
            let state = match (s.alive, s.attached) {
                (true, true) => "attached",
                (true, false) => "detached",
                (false, _) => "exited",
            };
            let provider_pid = s
                .provider_pid
                .map_or_else(|| "-".to_owned(), |pid| pid.to_string());
            format!(
                "{}  {}  {}  pid={}  provider_pid={}  in_flight={}  seq={}",
                s.key, s.provider, state, s.pid, provider_pid, s.in_flight, s.tail_seq
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_LIMIT))
        .timeout_recv_response(Some(REPLY_LIMIT))
        .build()
        .into()
}

fn request_get(endpoint: &Endpoint, path: &str) -> anyhow::Result<String> {
    let url = endpoint.url(path);
    let agent = http_agent();
    let mut budget = Budget::start();
    loop {
        let response = agent
            .get(&url)
            .header("Authorization", format!("Bearer {}", endpoint.token))
            .call();
        match handle_response(endpoint, response, &mut budget)? {
            Some(body) => return Ok(body),
            None => continue,
        }
    }
}

fn request_post(endpoint: &Endpoint, path: &str) -> anyhow::Result<String> {
    let url = endpoint.url(path);
    let agent = http_agent();
    let mut budget = Budget::start();
    loop {
        let response = agent
            .post(&url)
            .header("Authorization", format!("Bearer {}", endpoint.token))
            .send_empty();
        match handle_response(endpoint, response, &mut budget)? {
            Some(body) => return Ok(body),
            None => continue,
        }
    }
}

fn request_post_once(endpoint: &Endpoint, path: &str) -> anyhow::Result<String> {
    let url = endpoint.url(path);
    let agent = http_agent();
    let mut response = agent
        .post(&url)
        .header("Authorization", format!("Bearer {}", endpoint.token))
        .send_empty()
        .with_context(|| format!("no answer from {}", endpoint.url))?;
    let status = response.status();
    let body = response
        .body_mut()
        .read_to_string()
        .with_context(|| format!("interrupted answer from {}", endpoint.url))?;
    if status.is_success() {
        return Ok(body);
    }
    match body.trim() {
        "" => bail!("the daemon answered {status}"),
        reason => bail!("{reason}"),
    }
}

fn handle_response(
    endpoint: &Endpoint,
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    budget: &mut Budget,
) -> anyhow::Result<Option<String>> {
    match response {
        Ok(mut response) => {
            let status = response.status();
            let body = match response.body_mut().read_to_string() {
                Ok(body) => body,
                Err(error) => {
                    let transient = is_transient_ureq(&error);
                    let wrapped = anyhow::Error::from(error)
                        .context(format!("interrupted answer from {}", endpoint.url));
                    if transient && let Some(delay) = budget.next_delay() {
                        std::thread::sleep(delay);
                        return Ok(None);
                    }
                    return Err(wrapped);
                }
            };
            if status.is_success() {
                return Ok(Some(body));
            }
            let err = match body.trim() {
                "" => anyhow::anyhow!("the daemon answered {status}"),
                reason => anyhow::anyhow!("{reason}"),
            };
            if is_transient_http_status(status.as_u16())
                && let Some(delay) = budget.next_delay()
            {
                std::thread::sleep(delay);
                return Ok(None);
            }
            Err(err)
        }
        Err(error) => {
            let transient = is_transient_ureq(&error);
            let wrapped =
                anyhow::Error::from(error).context(format!("no answer from {}", endpoint.url));
            if transient && let Some(delay) = budget.next_delay() {
                std::thread::sleep(delay);
                return Ok(None);
            }
            Err(wrapped)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_empty_and_active_sessions() {
        assert_eq!(format_sessions(&[]), "No live sessions.");
        let out = format_sessions(&[SessionSummary {
            key: "chief".into(),
            provider: "anthropic".into(),
            pid: 100,
            provider_pid: Some(101),
            alive: true,
            attached: true,
            in_flight: 1,
            tail_seq: 42,
        }]);
        assert_eq!(
            out,
            "chief  anthropic  attached  pid=100  provider_pid=101  in_flight=1  seq=42"
        );
    }

    #[test]
    fn formats_local_and_remote_daemon_status_without_secrets() {
        let local = DaemonStatus {
            mode: Mode::Local {
                url: "http://127.0.0.1:4870".into(),
                config_exists: false,
            },
            config_path: "/tmp/home/.config/mango-harness/client.toml".into(),
            token_exists: true,
            daemon_source: Some(
                "/Applications/Mango Harness.app/Contents/Helpers/mango-harnessd".into(),
            ),
            feed_managed: false,
            launch_agent_path: Some(
                "/tmp/home/Library/LaunchAgents/dev.mango.harnessd.plist".into(),
            ),
            launch_agent_exe: Some(
                "/Applications/Mango Harness.app/Contents/Helpers/mango-harnessd".into(),
            ),
            launch_agent_loaded: Some(true),
            reachable: true,
            running_build: Some("0.0.15".into()),
            running_os: Some("macos".into()),
            running_arch: Some("aarch64".into()),
            running_data_dir: Some("/tmp/home/.local/share/mango-harness".into()),
            running_addrs: vec!["127.0.0.1:4870".into()],
        };
        let rendered = format_daemon_status(&local);
        assert!(rendered.contains("mode: local (http://127.0.0.1:4870, client.toml=default)"));
        assert!(rendered.contains("token: present"));
        assert!(
            rendered.contains(
                "loaded -> /Applications/Mango Harness.app/Contents/Helpers/mango-harnessd"
            )
        );
        assert!(rendered.contains("status: running — v0.0.15 (macos/aarch64)"));

        let remote = DaemonStatus {
            mode: Mode::Remote {
                url: "http://100.117.74.1:4870".into(),
                from_env: false,
            },
            token_exists: false,
            launch_agent_path: None,
            launch_agent_exe: None,
            launch_agent_loaded: None,
            reachable: false,
            running_build: None,
            running_os: None,
            running_arch: None,
            running_data_dir: None,
            running_addrs: Vec::new(),
            ..local
        };
        let remote_rendered = format_daemon_status(&remote);
        assert!(
            remote_rendered.contains("mode: remote (http://100.117.74.1:4870, source=client.toml)")
        );
        assert!(remote_rendered.contains("token: missing"));
        assert!(remote_rendered.contains("status: stopped"));
    }

    #[test]
    fn normalizes_file_urls_and_formats_media_info() {
        assert_eq!(
            normalize_media_path("file:///home/user/My%20Shot.png#L1"),
            "/home/user/My Shot.png"
        );
        assert_eq!(
            normalize_media_path("file://localhost/tmp/brief.pdf"),
            "/tmp/brief.pdf"
        );
        assert_eq!(normalize_media_path("/tmp/clip.mp4"), "/tmp/clip.mp4");
        let rendered = format_media_info(&FsMediaInfo {
            path: "/tmp/brief.pdf".into(),
            name: "brief.pdf".into(),
            kind: Some("pdf".into()),
            mime: "application/pdf".into(),
            size: 1024,
            previewable: true,
            page_count: Some(3),
        });
        assert!(rendered.contains("kind: pdf"));
        assert!(rendered.contains("pages: 3"));
        assert!(rendered.contains("previewable: true"));
    }

    #[test]
    fn parses_and_formats_push_status_without_secrets() {
        let body = r#"{
            "relay_configured": true,
            "devices": [{ "id": "iphone-1", "environment": "production" }],
            "open_gates": [["sonata-1", "g-1"]],
            "told_gates": [["sonata-1", "g-1"]],
            "held_gates": [],
            "in_flight_gates": [],
            "notifying_bots": ["bot-ops", "bot-luna"],
            "muted_bots": ["bot-quiet"],
            "notifying_groups": ["grp-growth"],
            "muted_groups": []
        }"#;
        let parsed = parse_push_status(body).unwrap();
        let out = format_push_status(&parsed);
        assert!(out.contains("relay: configured"));
        assert!(out.contains("devices: iphone-1 (production)"));
        assert!(out.contains("open_gates: sonata-1/g-1"));
        assert!(out.contains("told_gates: sonata-1/g-1"));
        assert!(out.contains("held_gates: none"));
        assert!(out.contains("in_flight_gates: none"));
        assert!(out.contains("notifying_bots: bot-ops, bot-luna"));
        assert!(out.contains("muted_bots: bot-quiet"));
        assert!(out.contains("notifying_groups: grp-growth"));
        assert!(out.contains("muted_groups: none"));
    }
}
