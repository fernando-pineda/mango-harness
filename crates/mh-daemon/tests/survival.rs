mod common;

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::*;
use mh_daemon::{Daemon, Exit};
use mh_protocol::chat::{self, Role};
use mh_protocol::settings::{self, ProviderConfig};
use mh_protocol::{Command, Event};
use serde_json::Value;

fn fake_bins() -> (PathBuf, PathBuf) {
    // mh-daemon integration tests share target/debug with mh-runtime's binaries.
    let self_exe = std::env::current_exe().unwrap();
    let deps_dir = self_exe.parent().unwrap();
    let target_dir = deps_dir.parent().unwrap();
    let fake_agent = target_dir.join("mh-fake-agent");
    let session_bin = target_dir.join("mh-session");
    assert!(
        fake_agent.is_file(),
        "mh-fake-agent not found at {} (build mh-runtime binaries first)",
        fake_agent.display()
    );
    assert!(
        session_bin.is_file(),
        "mh-session not found at {} (build mh-runtime binaries first)",
        session_bin.display()
    );
    (fake_agent, session_bin)
}

fn daemon_config(dir: &Path, session_bin: PathBuf) -> mh_daemon::Config {
    let mut cfg = config(dir);
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    cfg.runtime.env = Some(vec![
        ("HOME".into(), home.display().to_string()),
        ("PATH".into(), std::env::var("PATH").unwrap_or_default()),
        ("CLAUDE_CODE_EXECUTABLE".into(), "/no/real/claude".into()),
    ]);
    cfg.runtime.session_bin = Some(session_bin);
    cfg.runtime.gateway_wait = Duration::ZERO;
    cfg.runtime.usage_every = None;
    cfg
}

fn setup_fake_provider(dir: &Path, fake_agent: &Path) -> Event {
    let bin = dir.join("bin");
    let fake_home = dir.join("fake");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&fake_home).unwrap();
    let program = bin.join("claude-agent-acp");
    if !program.exists() {
        symlink(fake_agent, &program).unwrap();
    }
    Event::Settings(settings::Event::Provider(ProviderConfig {
        id: "anthropic".into(),
        enabled: true,
        command: format!("'{}' acp '{}'", program.display(), fake_home.display()),
        default_model: String::new(),
        default_effort: String::new(),
    }))
}

fn read_chief_rules_requests(dir: &Path) -> Vec<Value> {
    let log = dir.join("fake/requests.jsonl");
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|msg| msg["method"] == "rules" && msg["params"]["agent"] == "chief")
        .map(|msg| msg["params"].clone())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn daemon_restart_preserves_running_chief_token_and_sidecar() {
    let (fake_agent, session_bin) = fake_bins();
    let dir = tempfile::tempdir().unwrap();
    let cfg = daemon_config(dir.path(), session_bin.clone());
    let token = cfg.token.clone();

    let daemon = Daemon::start(cfg).await.unwrap();
    daemon.started().await;
    let addr = daemon.addr();
    let hub = daemon.hub();
    hub.emit(setup_fake_provider(dir.path(), &fake_agent));

    let mut owner = Wire::hello(endpoint(addr, &token), None).await;
    owner.snapshot().await;
    owner
        .command(
            1,
            Command::Chat(chat::Command::Send {
                text: "!say alpha \n!until go\n!say beta".into(),
                reply_to: None,
                attachments: Vec::new(),
            }),
        )
        .await;

    until("first chunk appears in Chief chat", || {
        hub.snapshot()
            .chat
            .messages
            .iter()
            .any(|m| m.role == Role::Chief && m.text.contains("alpha"))
    })
    .await;

    // GET /v1/sessions shows Chief's live attached sidecar.
    let (status, body) = http(addr, "GET", "/v1/sessions", Some(&token), "").await;
    assert_eq!(status, 200, "{body}");
    let sessions: Vec<Value> = serde_json::from_str(&body).unwrap();
    assert_eq!(sessions.len(), 1, "{sessions:?}");
    assert_eq!(sessions[0]["key"], "chief");
    assert_eq!(sessions[0]["attached"], true);
    assert_eq!(sessions[0]["alive"], true);

    let rules = read_chief_rules_requests(dir.path());
    assert_eq!(rules.len(), 1);
    let provider_pid = rules[0]["pid"].as_str().unwrap().to_owned();
    let chief_token = rules[0]["token"].as_str().unwrap().to_owned();

    // Trigger graceful restart via POST /v1/daemon/restart.
    let (status, body) = http(addr, "POST", "/v1/daemon/restart", Some(&token), "").await;
    assert_eq!(status, 200, "{body}");
    drop(owner);
    drop(hub);

    let exit = tokio::time::timeout(Duration::from_secs(10), daemon.wait())
        .await
        .expect("daemon restarts cleanly")
        .unwrap();
    assert!(
        matches!(exit, Exit::Restart(_)),
        "expected Exit::Restart, got {exit:?}"
    );

    // Let provider finish the turn while daemon is down.
    std::fs::write(dir.path().join("fake/go"), "").unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;

    // Boot a new daemon on the same data_dir.
    let daemon = Daemon::start(daemon_config(dir.path(), session_bin))
        .await
        .unwrap();
    daemon.started().await;
    let addr = daemon.addr();
    let hub = daemon.hub();

    until("Chief finishes reattached turn", || {
        let chat = hub.snapshot().chat;
        !chat.chief_busy
            && chat
                .messages
                .iter()
                .any(|m| m.role == Role::Chief && m.text == "alpha beta")
    })
    .await;

    // Same provider PID — never respawned.
    let rules_after = read_chief_rules_requests(dir.path());
    assert_eq!(rules_after.len(), 1);
    assert_eq!(rules_after[0]["pid"].as_str().unwrap(), provider_pid);

    // Chief's persisted MANGO_HARNESS_TOKEN is STILL accepted across restart!
    let (status, body) = http(addr, "GET", "/v1/sessions", Some(&chief_token), "").await;
    assert_eq!(status, 200, "chief token should stay valid: {body}");

    // Chief is not blocked from calling session stop endpoints.
    let (status, body) = http(
        addr,
        "POST",
        "/v1/sessions/other/stop",
        Some(&chief_token),
        "",
    )
    .await;
    assert_eq!(status, 200, "{body}");

    // Owner stops all live sessions cleanly.
    let (status, body) = http(addr, "POST", "/v1/sessions/stop-all", Some(&token), "").await;
    assert_eq!(status, 200, "{body}");
    let stopped: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(stopped["stopped"], 1);

    let (status, body) = http(addr, "GET", "/v1/sessions", Some(&token), "").await;
    assert_eq!(status, 200);
    let remaining: Vec<Value> = serde_json::from_str(&body).unwrap();
    assert!(remaining.is_empty(), "{remaining:?}");

    drop(hub);
    daemon.stop().await.unwrap();
}

fn pid_alive(pid: &str) -> bool {
    let out = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", pid])
        .output()
        .unwrap();
    let stat = String::from_utf8_lossy(&out.stdout);
    !stat.trim().is_empty() && !stat.trim().starts_with('Z')
}

#[tokio::test(flavor = "multi_thread")]
async fn dropping_daemon_without_stop_kills_sidecar_and_provider() {
    let (fake_agent, session_bin) = fake_bins();
    let dir = tempfile::tempdir().unwrap();
    let cfg = daemon_config(dir.path(), session_bin);
    let token = cfg.token.clone();

    let daemon = Daemon::start(cfg).await.unwrap();
    daemon.started().await;
    let addr = daemon.addr();
    let hub = daemon.hub();
    hub.emit(setup_fake_provider(dir.path(), &fake_agent));

    let mut owner = Wire::hello(endpoint(addr, &token), None).await;
    owner.snapshot().await;
    owner
        .command(
            1,
            Command::Chat(chat::Command::Send {
                text: "!say alpha \n!until go\n!say beta".into(),
                reply_to: None,
                attachments: Vec::new(),
            }),
        )
        .await;

    until("first chunk appears in Chief chat", || {
        hub.snapshot()
            .chat
            .messages
            .iter()
            .any(|m| m.role == Role::Chief && m.text.contains("alpha"))
    })
    .await;

    let (status, body) = http(addr, "GET", "/v1/sessions", Some(&token), "").await;
    assert_eq!(status, 200, "{body}");
    let sessions: Vec<Value> = serde_json::from_str(&body).unwrap();
    assert_eq!(sessions.len(), 1, "{sessions:?}");
    let sidecar_pid = sessions[0]["pid"].as_u64().unwrap().to_string();
    let provider_pid = read_chief_rules_requests(dir.path())[0]["pid"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(pid_alive(&sidecar_pid));
    assert!(pid_alive(&provider_pid));

    // Intentionally drop Daemon without calling daemon.stop().await (simulates test panic).
    drop(owner);
    drop(hub);
    drop(daemon);

    assert!(
        !pid_alive(&sidecar_pid),
        "mh-session (pid {sidecar_pid}) leaked after Daemon drop"
    );
    assert!(
        !pid_alive(&provider_pid),
        "provider (pid {provider_pid}) leaked after Daemon drop"
    );
}
