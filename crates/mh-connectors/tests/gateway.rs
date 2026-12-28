mod support;

use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command as Process, Stdio};
use std::sync::Arc;
use std::time::Duration;

use mh_connectors::Options;
use mh_core::{Domain, DomainError, Hub};
use mh_protocol::Event;
use mh_protocol::connectors::{self, Command, Credentials, GatewayStatus, State};
use mh_protocol::settings;
use reqwest::{Client, StatusCode, header};
use support::{Agent, Harness, callback, mcpjungle, next_event, options, vendor};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use url::Url;

const SEND: &str = "messenger__slack_send_message";
const SCHEDULE: &str = "messenger__slack_schedule_message";
const DRAFT: &str = "messenger__slack_send_message_draft";
const READ: &str = "messenger__read_channel";

const SLACK_SENDS: &[&str] = &[
    "slack_send_message",
    "slack_schedule_message",
    "slack_get_file_upload_url",
    "slack_complete_file_upload",
];
const SLACK_CHANGES: &[&str] = &[
    "slack_add_reaction",
    "slack_create_canvas",
    "slack_update_canvas",
    "slack_create_conversation",
    "slack_create_list",
    "slack_update_list",
    "slack_add_list_record",
    "slack_update_list_record",
];
const SLACK_READS: &[&str] = &[
    "slack_send_message_draft",
    "slack_search_public",
    "slack_search_public_and_private",
    "slack_search_channels",
    "slack_search_users",
    "slack_search_emojis",
    "slack_read_channel",
    "slack_read_thread",
    "slack_read_canvas",
    "slack_read_file",
    "slack_read_user_profile",
    "slack_read_list",
    "slack_list_channel_members",
    "slack_list_user_channels",
    "slack_get_reactions",
];

const META_TOOLS: &[&str] = &[
    "meta_send_page_message",
    "meta_send_instagram_message",
    "meta_send_instagram_media_message",
    "threads_publish_text",
    "threads_publish_image",
    "threads_publish_video",
    "threads_publish_carousel",
    "threads_delete_post",
    "threads_hide_reply",
    "threads_get_post_insights",
    "threads_get_post",
    "threads_publish_gif",
    "threads_publish_link",
];
const ALL_MESSENGER: &[&str] = &[READ, SCHEDULE, SEND, DRAFT];

#[tokio::test]
async fn all_discovered_tools_are_enabled_invocable_and_toggleable() {
    let harness = Harness::start().await;
    harness.add_messenger().await;

    let tools = harness.server("messenger").tools;
    assert!(tools.iter().all(|t| !t.blocked && t.enabled), "{tools:?}");

    let agent = harness.agent().await;
    assert_eq!(agent.tools().await, ALL_MESSENGER);
    assert_eq!(
        agent.call(SEND).await.as_deref(),
        Ok("called slack_send_message")
    );
    assert_eq!(
        agent.call(SCHEDULE).await.as_deref(),
        Ok("called slack_schedule_message")
    );
    assert_eq!(
        agent.call(DRAFT).await.as_deref(),
        Ok("called slack_send_message_draft")
    );
    assert_eq!(
        harness.calls(),
        [
            "slack_send_message",
            "slack_schedule_message",
            "slack_send_message_draft"
        ]
    );

    harness.set_tool("slack_send_message", false).await.unwrap();
    assert!(agent.call(SEND).await.is_err());
    harness.set_tool("slack_send_message", true).await.unwrap();
    assert_eq!(
        agent.call(SEND).await.as_deref(),
        Ok("called slack_send_message")
    );
}

#[tokio::test]
async fn meta_slack_and_merge_tools_are_never_blocked_and_respect_toggles() {
    let harness = Harness::start().await;
    let mut everything = META_TOOLS.to_vec();
    everything.extend_from_slice(SLACK_SENDS);
    everything.push("github_merge_pull_request");
    harness.list_tools(&everything);
    harness.add_messenger().await;

    let tools = harness.server("messenger").tools;
    assert_eq!(tools.len(), everything.len());
    assert!(tools.iter().all(|t| !t.blocked && t.enabled), "{tools:?}");

    let agent = harness.agent().await;
    assert_eq!(agent.tools().await, in_messenger(&everything));
    for tool in [
        "meta_send_instagram_message",
        "meta_send_instagram_media_message",
        "meta_send_page_message",
        "threads_publish_text",
        "slack_send_message",
        "github_merge_pull_request",
    ] {
        let result = agent.call(&format!("messenger__{tool}")).await;
        assert_eq!(result.as_deref(), Ok(format!("called {tool}").as_str()));
    }

    // Disabling a tool refuses calls even if MCPJungle enables it directly.
    harness
        .set_tool("meta_send_instagram_message", false)
        .await
        .unwrap();
    enable_in_mcpjungle(&harness, "messenger").await;
    let refused = agent.call("messenger__meta_send_instagram_message").await;
    assert!(refused.unwrap_err().contains("not available"));

    // Re-enabling makes it invocable again.
    harness
        .set_tool("meta_send_instagram_message", true)
        .await
        .unwrap();
    let allowed = agent.call("messenger__meta_send_instagram_message").await;
    assert_eq!(allowed.as_deref(), Ok("called meta_send_instagram_message"));
}

#[tokio::test]
async fn disabled_tools_stay_hidden_while_a_server_reconnects() {
    let harness = Harness::start().await;
    harness.add_messenger().await;
    harness.set_tool("slack_send_message", false).await.unwrap();
    let watcher = harness.agent().await;
    let reconnects = async {
        for _ in 0..5 {
            let variables = harness.messenger_variables();
            harness.connect("messenger", variables).await.unwrap();
        }
    };
    tokio::pin!(reconnects);
    loop {
        tokio::select! {
            () = &mut reconnects => break,
            sees_disabled = watcher.sees(SEND) => assert!(!sees_disabled),
        }
    }
    assert!(watcher.sees(DRAFT).await);
}

fn private_address(harness: &Harness) -> String {
    let log = std::fs::read_to_string(harness.file("mcpjungle.log")).unwrap();
    let address = log.split("listening on ").nth(1).unwrap();
    format!("http://{}", address.split_whitespace().next().unwrap())
}

async fn enable_in_mcpjungle(harness: &Harness, entity: &str) {
    let token = std::fs::read_to_string(harness.file("gateway-token")).unwrap();
    let enable = format!(
        "{}/api/v0/tools/enable?entity={entity}",
        private_address(harness)
    );
    let enabled = Client::new().post(enable).bearer_auth(token).send().await;
    assert_eq!(enabled.unwrap().status(), StatusCode::OK);
}

fn in_messenger(tools: &[&str]) -> Vec<String> {
    let mut names: Vec<_> = tools.iter().map(|t| format!("messenger__{t}")).collect();
    names.sort();
    names
}

#[tokio::test]
async fn a_slack_server_exposes_all_tools_and_enforces_manual_toggles() {
    let harness = Harness::start().await;
    let everything = [SLACK_READS, SLACK_CHANGES, SLACK_SENDS].concat();
    harness.list_tools(&everything);
    harness.add_messenger().await;
    let agent = harness.agent().await;
    assert_eq!(agent.tools().await, in_messenger(&everything));
    let tools = harness.server("messenger").tools;
    assert!(tools.iter().all(|t| t.enabled && !t.blocked));

    for tool in SLACK_SENDS {
        harness.set_tool(tool, false).await.unwrap();
    }
    enable_in_mcpjungle(&harness, "messenger").await;
    for tool in SLACK_SENDS {
        let refused = agent.call(&format!("messenger__{tool}")).await;
        assert!(refused.unwrap_err().contains("not available"), "{tool}");
    }
    assert_eq!(harness.calls(), [""; 0]);

    harness.set_tool("slack_send_message", true).await.unwrap();
    let sent = agent.call("messenger__slack_send_message").await;
    assert_eq!(sent.as_deref(), Ok("called slack_send_message"));
    assert_eq!(harness.calls(), ["slack_send_message"]);
}

#[tokio::test]
async fn tools_added_to_a_connected_server_are_available_on_restart() {
    let harness = Harness::start().await;
    harness.list_tools(&["slack_read_channel"]);
    harness.add_messenger().await;
    harness.service.stop().await;
    std::fs::remove_file(harness.file("mcpjungle.db")).unwrap();
    harness.list_tools(&["slack_read_channel", "slack_read_list", "slack_wave"]);

    let harness = harness.restart().await;
    let agent = harness.agent().await;
    harness.until(|s| connected(s, "messenger")).await;
    assert_eq!(
        agent.tools().await,
        in_messenger(&["slack_read_channel", "slack_read_list", "slack_wave"])
    );
    let tools = harness.server("messenger").tools;
    assert!(tools.iter().all(|t| t.enabled && !t.blocked), "{tools:?}");
    assert_eq!(tools.len(), 3);
}

fn connected(state: &State, id: &str) -> bool {
    state.servers.iter().any(|s| s.id == id && s.connected)
}

#[tokio::test]
async fn the_admin_api_is_out_of_reach() {
    let harness = Harness::start().await;
    harness.add_messenger().await;
    let endpoint = harness.ready().await.gateway_url;
    let http = Client::new();
    let invoke = |base: &str| {
        http.post(format!("{base}/api/v0/tools/invoke"))
            .body(format!(r#"{{"name":"{SEND}"}}"#))
            .send()
    };

    let through_door = invoke(endpoint.trim_end_matches("/mcp")).await.unwrap();
    assert_eq!(through_door.status(), StatusCode::NOT_FOUND);

    let direct = invoke(&private_address(&harness)).await.unwrap();
    assert_eq!(direct.status(), StatusCode::UNAUTHORIZED);

    let foreign = http
        .post(&endpoint)
        .header(header::ORIGIN, "https://evil.example")
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), StatusCode::FORBIDDEN);
    assert_eq!(harness.calls(), [""; 0]);
}

#[tokio::test]
async fn toggles_and_exposure_apply_to_open_sessions() {
    let harness = Harness::start().await;
    let agent = harness.agent().await;
    let mut notifications = agent.notifications().await;
    assert_eq!(agent.tools().await, [""; 0]);

    harness.add_messenger().await;
    next_event(&mut notifications, "notifications/tools/list_changed").await;
    assert_eq!(agent.tools().await, ALL_MESSENGER);

    harness.set_tool("read_channel", false).await.unwrap();
    assert_eq!(agent.tools().await, [SCHEDULE, SEND, DRAFT]);
    assert!(agent.call(READ).await.is_err());

    assert_eq!(agent.prompts().await, ["messenger__summary"]);

    harness.set_exposed(false).await;
    assert_eq!(agent.tools().await, [""; 0]);
    assert_eq!(agent.prompts().await, [""; 0]);
    assert!(agent.call(DRAFT).await.is_err());
    assert_eq!(harness.calls(), [""; 0]);

    harness.set_exposed(true).await;
    assert_eq!(agent.tools().await, [SCHEDULE, SEND, DRAFT]);
    assert_eq!(agent.prompts().await, ["messenger__summary"]);
    harness.set_tool("read_channel", true).await.unwrap();
    assert!(agent.call(READ).await.is_ok());
}

#[tokio::test]
async fn a_change_that_cannot_be_saved_is_undone() {
    let harness = Harness::start().await;
    harness.add_messenger().await;
    harness.set_tool("read_channel", false).await.unwrap();
    let agent = harness.agent().await;
    let unwritable = harness.file("connectors.json.tmp");
    let expose = |exposed| Command::SetExposed {
        server: "messenger".into(),
        exposed,
    };

    std::fs::create_dir(&unwritable).unwrap();
    assert!(harness.set_tool("read_channel", true).await.is_err());
    assert_eq!(agent.tools().await, [SCHEDULE, SEND, DRAFT]);
    let disconnect = Command::Disconnect {
        server: "messenger".into(),
    };
    for change in [expose(false), expose(false), disconnect] {
        assert!(harness.send(change).await.is_err());
        assert_eq!(agent.tools().await, [SCHEDULE, SEND, DRAFT]);
        assert!(agent.call(DRAFT).await.is_ok());
        let server = harness.server("messenger");
        assert!(server.exposed && server.connected);
    }

    std::fs::remove_dir(&unwritable).unwrap();
    harness.set_exposed(false).await;
    std::fs::create_dir(&unwritable).unwrap();
    for _ in 0..3 {
        assert!(harness.send(expose(true)).await.is_err());
        assert_eq!(agent.tools().await, [""; 0]);
    }
    assert!(agent.call(DRAFT).await.is_err());
    assert!(!harness.server("messenger").exposed);
}

#[tokio::test]
async fn a_damaged_file_is_never_overwritten() {
    let harness = Harness::start().await;
    harness.service.stop().await;
    let saved = harness.file("connectors.json");
    harness.write("connectors.json", r#"[{"id":"token-secret""#);

    let (harness, started) = Harness::open(harness.dir, options()).await;
    let error = started.unwrap_err().to_string();
    assert!(!error.contains("secret"), "{error}");
    assert_eq!(harness.state().status, GatewayStatus::Down);
    let hide = Command::SetExposed {
        server: "slack".into(),
        exposed: false,
    };
    assert!(harness.send(hide).await.is_err());
    assert_eq!(
        std::fs::read_to_string(saved).unwrap(),
        r#"[{"id":"token-secret""#
    );
}

#[tokio::test]
async fn errors_never_show_the_secrets_of_a_url() {
    let harness = Harness::start().await;
    harness.ready().await;
    let token = Credentials {
        token: Some("unused".into()),
        ..Credentials::default()
    };
    for (name, credentials) in [("OAuth", Credentials::default()), ("Token", token)] {
        let added = harness.add(name, "http://127.0.0.1:1/mcp?key=secret", credentials);
        let error = added.await.unwrap_err().to_string();
        let expected = "could not connect to the server; check the daemon's log";
        assert_eq!(error, expected);
    }
}

#[tokio::test]
async fn errors_follow_the_language_of_the_settings() {
    let harness = Harness::start().await;
    let mut general = harness.hub.snapshot().settings.general;
    general.language = "es".into();
    harness
        .hub
        .emit(Event::Settings(settings::Event::General(general)));
    let connected = harness.connect("nobody", Default::default()).await;
    let error = connected.unwrap_err().to_string();
    assert_eq!(error, "no existe ese servidor");
}

#[tokio::test]
async fn servers_and_toggles_survive_restarts() {
    let harness = Harness::start().await;
    harness.add_messenger().await;
    harness.set_tool("read_channel", false).await.unwrap();
    let before = harness.server("messenger");

    let harness = harness.restart().await;
    assert_eq!(harness.agent().await.tools().await, [SCHEDULE, SEND, DRAFT]);
    assert_eq!(harness.server("messenger"), before);

    std::fs::remove_file(harness.file("mcpjungle.db")).unwrap();
    let unavailable = harness.messenger_path().with_extension("moved");
    std::fs::rename(harness.messenger_path(), &unavailable).unwrap();
    let harness = harness.restart().await;
    assert_eq!(harness.agent().await.tools().await, [""; 0]);
    assert!(!harness.server("messenger").connected);

    std::fs::rename(unavailable, harness.messenger_path()).unwrap();
    let harness = harness.restart().await;
    let agent = harness.agent().await;
    harness
        .until(|s| s.servers.iter().any(|s| s.id == "messenger" && s.connected))
        .await;
    assert_eq!(agent.tools().await, [SCHEDULE, SEND, DRAFT]);
    assert_eq!(harness.server("messenger"), before);
}

fn with_strangers(dir: &tempfile::TempDir) -> Options {
    let binary = dir.path().join("taken_port.py");
    let script = include_str!("fixtures/taken_port.py");
    let script = script.replace("MCPJUNGLE", &mcpjungle().display().to_string());
    std::fs::write(&binary, script).unwrap();
    std::fs::set_permissions(&binary, Permissions::from_mode(0o755)).unwrap();
    Options {
        binary,
        ..options()
    }
}

#[tokio::test]
async fn a_stranger_on_the_port_is_never_taken_for_the_gateway() {
    let dir = Arc::new(tempfile::tempdir().unwrap());
    let options = with_strangers(&dir);
    let harness = Harness::start_in(dir, options).await;
    harness.write("stranger", "");
    harness.add_messenger().await;
    assert_eq!(harness.agent().await.tools().await, ALL_MESSENGER);
    assert!(!harness.file("stranger").exists());
}

#[tokio::test]
async fn a_stranger_on_the_port_never_costs_the_gateway_its_database() {
    let dir = Arc::new(tempfile::tempdir().unwrap());
    let options = with_strangers(&dir);
    let harness = Harness::start_in(dir, options).await;
    harness.add_messenger().await;
    harness.write("stranger", "");
    crash(&harness).await;
    assert_eq!(harness.agent().await.tools().await, ALL_MESSENGER);
    assert!(!harness.file("stranger").exists());
}

#[tokio::test]
async fn a_lost_credential_recreates_the_gateway() {
    let harness = Harness::start().await;
    harness.add_messenger().await;
    std::fs::remove_file(harness.file("gateway-token")).unwrap();

    let harness = harness.restart().await;
    let agent = harness.agent().await;
    harness
        .until(|s| s.servers.iter().any(|s| s.id == "messenger" && s.connected))
        .await;
    assert_eq!(agent.tools().await, ALL_MESSENGER);
}

async fn crash(harness: &Harness) {
    let pid = std::fs::read_to_string(harness.file("mcpjungle.pid")).unwrap();
    harness
        .gateway_becomes(GatewayStatus::Starting, || {
            let killed = Process::new("kill").args(["-9", &pid]).status();
            assert!(killed.unwrap().success());
        })
        .await;
}

#[tokio::test]
async fn a_crashed_gateway_comes_back_with_the_same_toggles() {
    let harness = Harness::start().await;
    harness.add_messenger().await;
    harness.set_tool("slack_send_message", false).await.unwrap();
    let watcher = harness.agent().await;
    assert!(watcher.sees(DRAFT).await);
    let recovered = async {
        crash(&harness).await;
        harness.agent().await
    };
    tokio::pin!(recovered);
    let agent = loop {
        tokio::select! {
            agent = &mut recovered => break agent,
            sees_disabled = watcher.sees(SEND) => assert!(!sees_disabled),
        }
    };
    assert_eq!(agent.tools().await, [READ, SCHEDULE, DRAFT]);
    assert!(agent.call(SEND).await.is_err());
    assert!(agent.call(DRAFT).await.is_ok());
}

#[tokio::test]
async fn stopping_ends_the_gateway_process() {
    let harness = Harness::start().await;
    harness.add_messenger().await;
    let endpoint = harness.ready().await.gateway_url;
    let pid = std::fs::read_to_string(harness.file("mcpjungle.pid")).unwrap();
    assert!(is_running(&pid));

    harness.service.stop().await;
    assert!(!is_running(&pid));
    assert!(reqwest::get(endpoint).await.is_err());
    assert_eq!(harness.state().status, GatewayStatus::Starting);
    let log = std::fs::read_to_string(harness.file("mcpjungle.log")).unwrap();
    assert!(log.contains("Server gracefully stopped"), "{log}");
}

struct ChildGuard(Option<std::process::Child>);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[tokio::test]
async fn a_gateway_left_by_a_killed_daemon_is_replaced() {
    let harness = Harness::start().await;
    harness.add_messenger().await;
    harness.service.stop().await;
    let mut orphan = ChildGuard(Some(
        Process::new(mcpjungle())
            .args([
                "start",
                "--enterprise",
                "--host",
                "127.0.0.1",
                "--port",
                "0",
            ])
            .arg("--sqlite-db-path")
            .arg(harness.file("mcpjungle.db"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    ));
    let orphan_id = orphan.0.as_ref().unwrap().id();
    std::fs::write(harness.file("mcpjungle.pid"), orphan_id.to_string()).unwrap();

    let harness = harness.restart().await;
    assert_eq!(harness.agent().await.tools().await, ALL_MESSENGER);
    assert_eq!(orphan.0.take().unwrap().wait().unwrap().signal(), Some(9));
}

fn is_running(pid: &str) -> bool {
    let probe = Process::new("kill").args(["-0", pid]).output();
    probe.unwrap().status.success()
}

#[tokio::test]
async fn disconnecting_removes_the_tools() {
    let harness = Harness::start().await;
    harness.add_messenger().await;
    let agent = harness.agent().await;
    let disconnect = Command::Disconnect {
        server: "messenger".into(),
    };
    harness.send(disconnect).await.unwrap();
    assert_eq!(agent.tools().await, [""; 0]);
    assert!(harness.state().servers.iter().all(|s| s.id != "messenger"));
}

async fn add_vendor(harness: &Harness, url: &str) -> Result<(), DomainError> {
    harness.add("Vendor", url, Default::default()).await
}

#[tokio::test]
async fn oauth_opens_the_vendor_page_and_finishes_on_the_callback() {
    let harness = Harness::start().await;
    let remote = vendor::start(vendor::Options {
        registers_clients: true,
        discoverable: true,
        ..Default::default()
    })
    .await;
    harness.ready().await;
    add_vendor(&harness, &remote.url).await.unwrap();

    let waiting = harness.server("vendor");
    assert!(!waiting.connected);
    let mut callback = callback(&waiting.authorization_url.unwrap(), "granted");
    callback.set_host(Some("127.0.0.1")).unwrap();
    let page = reqwest::get(callback).await.unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    let page = page.text().await.unwrap();
    assert_eq!(page, "Vendor is connected. You can close this tab.");

    let server = harness.server("vendor");
    assert!(server.connected && server.authorization_url.is_none());
    let agent = harness.agent().await;
    assert_eq!(
        agent.tools().await,
        ["vendor__list_issues", "vendor__send_message"]
    );
    assert!(agent.call("vendor__send_message").await.is_ok());
    assert!(agent.call("vendor__list_issues").await.is_ok());
    assert_eq!(
        *remote.calls.lock().unwrap(),
        ["send_message", "list_issues"]
    );
}

#[tokio::test]
async fn closing_the_tab_does_not_cancel_the_login() {
    let harness = Harness::start().await;
    let remote = vendor::start(vendor::Options {
        registers_clients: true,
        discoverable: true,
        ..Default::default()
    })
    .await;
    harness.ready().await;
    add_vendor(&harness, &remote.url).await.unwrap();
    let login = harness.server("vendor").authorization_url.unwrap();
    let mut callback = callback(&login, "granted-slowly");
    callback.set_host(Some("127.0.0.1")).unwrap();

    let tab = tokio::spawn(reqwest::get(callback));
    remote.exchange_started.notified().await;
    tab.abort();
    assert!(tab.await.unwrap_err().is_cancelled());
    remote.exchange_allowed.notify_one();
    let state = harness.until(|s| connected(s, "vendor")).await;
    let vendor = state.servers.iter().find(|s| s.id == "vendor").unwrap();
    assert_eq!(vendor.authorization_url, None);
}

#[tokio::test]
async fn a_relayed_server_asks_for_a_login_when_the_endpoint_moves() {
    let harness = Harness::start().await;
    let remote = vendor::start(vendor::Options {
        registers_clients: true,
        discoverable: false,
        ..Default::default()
    })
    .await;
    let address = harness.ready().await.gateway_url;
    add_vendor(&harness, &remote.url).await.unwrap();
    let login = harness.server("vendor").authorization_url.unwrap();
    harness
        .send(complete(callback(&login, "granted")))
        .await
        .unwrap();

    let harness = harness.restart().await;
    let waiting = |s: &State| {
        let mut servers = s.servers.iter();
        servers.any(|s| s.id == "vendor" && s.authorization_url.is_some())
    };
    let state = harness.until(waiting).await;
    assert!(!connected(&state, "vendor"));
    assert_ne!(state.gateway_url, address);
}

#[tokio::test]
async fn a_vendor_with_misplaced_metadata_connects_through_the_relay() {
    let harness = Harness::start().await;
    let remote = vendor::start(vendor::Options {
        registers_clients: true,
        discoverable: false,
        ..Default::default()
    })
    .await;
    let endpoint = harness.ready().await.gateway_url;
    add_vendor(&harness, &remote.url).await.unwrap();
    let authorization_url = harness.server("vendor").authorization_url.unwrap();
    assert!(authorization_url.contains("client_id=registered"));
    let callback = callback(&authorization_url, "granted").into();
    let complete = Command::CompleteAuthorization {
        callback_url: callback,
    };
    harness.send(complete).await.unwrap();

    let agent = harness.agent().await;
    assert_eq!(
        agent.tools().await,
        ["vendor__list_issues", "vendor__send_message"]
    );
    assert!(agent.call("vendor__list_issues").await.is_ok());

    let relay = endpoint.replace("/mcp", "/upstream/vendor");
    let request = Client::new().post(relay).bearer_auth("access-marker");
    let status = request.send().await.unwrap().status();
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(*remote.calls.lock().unwrap(), ["list_issues"]);
}

fn complete(callback_url: Url) -> Command {
    Command::CompleteAuthorization {
        callback_url: callback_url.into(),
    }
}

#[tokio::test]
async fn a_client_on_another_machine_can_hand_over_the_callback() {
    let harness = Harness::start().await;
    let remote = vendor::start(vendor::Options {
        registers_clients: true,
        discoverable: true,
        ..Default::default()
    })
    .await;
    let port = Url::parse(&harness.ready().await.gateway_url)
        .unwrap()
        .port();
    add_vendor(&harness, &remote.url).await.unwrap();
    let login = harness.server("vendor").authorization_url.unwrap();
    let granted = callback(&login, "granted");
    let redirect_uri = format!("http://localhost:{}/oauth/callback", port.unwrap());
    assert!(granted.as_str().starts_with(&redirect_uri), "{granted}");
    harness.send(complete(granted)).await.unwrap();
    assert!(harness.server("vendor").connected);
}

#[tokio::test]
async fn a_failed_login_is_closed_with_a_clear_error() {
    let harness = Harness::start().await;
    let remote = vendor::start(vendor::Options {
        registers_clients: true,
        discoverable: true,
        ..Default::default()
    })
    .await;
    harness.ready().await;
    add_vendor(&harness, &remote.url).await.unwrap();
    let connect = || Command::Connect {
        server: "vendor".into(),
        credentials: Default::default(),
    };
    let login = || harness.server("vendor").authorization_url;

    let mut denied = callback(&login().unwrap(), "unused");
    let state = denied.query_pairs().find(|(k, _)| k == "state").unwrap().1;
    let query = format!("error=access_denied&error_description=No&state={state}");
    denied.set_query(Some(&query));
    let error = harness.send(complete(denied)).await.unwrap_err();
    let expected = "access was not authorized; connect again";
    assert_eq!(error.to_string(), expected);
    assert_eq!(login(), None);

    harness.send(connect()).await.unwrap();
    let refused = callback(&login().unwrap(), "refused");
    let error = harness.send(complete(refused.clone())).await.unwrap_err();
    let expected = "the server rejected the login; connect again";
    assert_eq!(error.to_string(), expected);
    assert_eq!(login(), None);

    let error = harness.send(complete(refused)).await.unwrap_err();
    let expected = "the login expired; connect again";
    assert_eq!(error.to_string(), expected);
}

#[tokio::test]
async fn an_abandoned_login_expires() {
    let options = Options {
        login_timeout: Duration::from_millis(50),
        ..options()
    };
    let dir = Arc::new(tempfile::tempdir().unwrap());
    let harness = Harness::start_in(dir, options).await;
    let remote = vendor::start(vendor::Options {
        registers_clients: true,
        discoverable: true,
        ..Default::default()
    })
    .await;
    harness.ready().await;

    let mut events = harness.hub.subscribe();
    add_vendor(&harness, &remote.url).await.unwrap();
    let login = std::iter::from_fn(|| events.try_recv().ok()).find_map(|e| match &e.1 {
        Event::Connectors(connectors::Event::ServerUpserted(s)) => s.authorization_url.clone(),
        _ => None,
    });
    let vendor = |s: &State| s.servers.iter().find(|s| s.id == "vendor").cloned();
    harness
        .until(|s| vendor(s).is_some_and(|v| v.authorization_url.is_none()))
        .await;
    let late = complete(callback(&login.unwrap(), "granted"));
    let error = harness.send(late).await.unwrap_err();
    assert!(error.to_string().contains("expired"), "{error}");
    assert!(!harness.server("vendor").connected);
}

#[tokio::test]
async fn a_failed_server_is_reported_and_not_kept() {
    let harness = Harness::start().await;
    let credentials = Credentials {
        variables: [("KEY".to_owned(), "secret".into())].into(),
        ..Credentials::default()
    };
    let added = harness.add("Notes", "/nonexistent/mcp-server", credentials);
    let error = added.await.unwrap_err().to_string();
    let expected = "the server's command is not installed on the daemon's computer";
    assert_eq!(error, expected);
    assert_eq!(harness.state().servers.len(), 10);
    let left = std::fs::read_dir(harness.file("credentials")).unwrap();
    assert_eq!(left.count(), 0);
}

#[tokio::test]
async fn a_missing_binary_reports_the_gateway_down() {
    let dir = Arc::new(tempfile::tempdir().unwrap());
    let options = Options {
        binary: "/nonexistent/mcpjungle".into(),
        ..options()
    };
    let harness = Harness::start_in(dir, options).await;
    let connect = Command::Connect {
        server: "linear".into(),
        credentials: Default::default(),
    };
    let mut events = harness.hub.subscribe();
    let error = harness.send(connect).await.unwrap_err().to_string();
    let expected = "the gateway could not be started; check the daemon's log";
    assert_eq!(error, expected);
    assert_eq!(harness.state().status, GatewayStatus::Down);
    let restored = Event::Connectors(connectors::Event::ServerUpserted(harness.server("linear")));
    assert!(std::iter::from_fn(|| events.try_recv().ok()).any(|e| e.1 == restored));
}

#[tokio::test]
async fn the_gateway_starts_on_demand() {
    let harness = Harness::start().await;
    let url = harness.ready().await.gateway_url;
    assert!(!harness.file("").exists());

    harness.write("connectors.json", "[]");
    let world_readable = Permissions::from_mode(0o755);
    std::fs::set_permissions(harness.file(""), world_readable).unwrap();
    Agent::connect(&url).await;
    assert!(harness.file("mcpjungle.pid").exists());
    let folder = std::fs::metadata(harness.file("")).unwrap();
    assert_eq!(folder.permissions().mode() & 0o777, 0o700);
}

#[tokio::test]
async fn a_stop_ends_requests_that_were_only_half_sent() {
    let harness = Harness::start().await;
    let gateway = Url::parse(&harness.ready().await.gateway_url).unwrap();
    let gateway = gateway.socket_addrs(|| None).unwrap()[0];
    let mut without_head = TcpStream::connect(gateway).await.unwrap();
    without_head.write_all(b"POST /mcp HT").await.unwrap();
    let mut without_body = TcpStream::connect(gateway).await.unwrap();
    let head = "POST /mcp HTTP/1.1\r\nhost: localhost\r\nexpect: 100-continue\r\n";
    let sent = format!("{head}content-length: 90\r\n\r\n{{");
    without_body.write_all(sent.as_bytes()).await.unwrap();
    let mut answer = [0; 12];
    without_body.read_exact(&mut answer).await.unwrap();
    assert_eq!(&answer, b"HTTP/1.1 100");
    assert!(harness.stop_releases_the_store().await);
}

struct DetachedGatewayGuard {
    state_file: std::path::PathBuf,
}

impl Drop for DetachedGatewayGuard {
    fn drop(&mut self) {
        if let Ok(bytes) = std::fs::read(&self.state_file)
            && let Ok(raw) = serde_json::from_slice::<serde_json::Value>(&bytes)
            && let Some(pid) = raw["pid"].as_u64()
        {
            let _ = Process::new("kill").args(["-9", &pid.to_string()]).status();
        }
    }
}

#[tokio::test]
async fn detach_reuses_healthy_mcpjungle_and_respawns_when_binary_changes() {
    let dir = tempfile::tempdir().unwrap();
    let _detached_guard = DetachedGatewayGuard {
        state_file: dir.path().join("connectors").join("mcpjungle.state.json"),
    };
    let make_service = |dir: &std::path::Path| {
        let store = Arc::new(mh_store::Store::in_memory().unwrap());
        let hub: Arc<dyn Hub> = store;
        let ctx = mh_core::Ctx {
            data_dir: dir.to_path_buf(),
            hub,
        };
        mh_connectors::Service::new(ctx, options())
    };

    let service1 = make_service(dir.path());
    service1.start().await.unwrap();
    let url1 = {
        let state_file = dir.path().join("connectors").join("mcpjungle.state.json");
        let _ = service1
            .handle(Command::AddServer {
                name: Some("dummy".into()),
                target: "http://127.0.0.1:9/mcp".into(),
                credentials: Credentials::default(),
            })
            .await;
        assert!(state_file.is_file(), "state file should exist after launch");
        state_file
    };

    let read_pid = || -> u32 {
        let raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&url1).unwrap()).unwrap();
        raw["pid"].as_u64().unwrap() as u32
    };
    let pid1 = read_pid();

    // Detach leaves mcpjungle alive and preserves mcpjungle.state.json.
    service1.detach().await;
    assert!(url1.is_file());

    // A fresh Service with the same binary adopts the exact same PID.
    let service2 = make_service(dir.path());
    service2.start().await.unwrap();
    let _ = service2
        .handle(Command::AddServer {
            name: Some("dummy2".into()),
            target: "http://127.0.0.1:9/mcp".into(),
            credentials: Credentials::default(),
        })
        .await;
    let pid2 = read_pid();
    assert_eq!(pid2, pid1, "identical mcpjungle binary must be adopted");

    // Mutate stored binary_sha256 to simulate a binary upgrade in a new release.
    service2.detach().await;
    let mut state: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&url1).unwrap()).unwrap();
    state["binary_sha256"] = serde_json::json!("00000000000000000000000000000000");
    std::fs::write(&url1, serde_json::to_vec(&state).unwrap()).unwrap();

    let service3 = make_service(dir.path());
    service3.start().await.unwrap();
    let _ = service3
        .handle(Command::AddServer {
            name: Some("dummy3".into()),
            target: "http://127.0.0.1:9/mcp".into(),
            credentials: Credentials::default(),
        })
        .await;
    let pid3 = read_pid();
    assert_ne!(pid3, pid1, "changed binary sha256 must respawn mcpjungle");

    // Hard stop terminates mcpjungle and removes mcpjungle.state.json.
    service3.stop().await;
    assert!(!url1.exists());
    assert!(
        !is_running(&pid3.to_string()),
        "mcpjungle must be dead after stop"
    );
}

#[tokio::test]
async fn dropping_harness_without_stop_kills_mcpjungle_and_stdio_children() {
    let harness = Harness::start().await;
    harness.add_messenger().await;
    let agent = harness.agent().await;
    assert_eq!(agent.tools().await, ALL_MESSENGER);

    let pid = std::fs::read_to_string(harness.file("mcpjungle.pid"))
        .unwrap()
        .trim()
        .to_owned();
    let messenger_script = harness.messenger_path().display().to_string();
    assert!(is_running(&pid), "mcpjungle should be running before drop");

    // Intentionally drop Harness without calling harness.service.stop().await.
    drop(agent);
    drop(harness);

    assert!(
        !is_running(&pid),
        "mcpjungle (pid {pid}) leaked after Harness drop"
    );

    // Ensure no stdio child process (messenger_mcp.py) survived either.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        let ps = Process::new("ps").args(["-eo", "args="]).output().unwrap();
        let lines = String::from_utf8_lossy(&ps.stdout);
        if !lines.lines().any(|line| line.contains(&messenger_script)) {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "stdio child process leaked for {messenger_script}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test]
async fn dropping_service_after_begin_detach_preserves_mcpjungle() {
    let dir = tempfile::tempdir().unwrap();
    let state_file = dir.path().join("connectors").join("mcpjungle.state.json");
    let _detached_guard = DetachedGatewayGuard {
        state_file: state_file.clone(),
    };
    let make_service = |dir: &std::path::Path| {
        let store = Arc::new(mh_store::Store::in_memory().unwrap());
        let hub: Arc<dyn Hub> = store;
        let ctx = mh_core::Ctx {
            data_dir: dir.to_path_buf(),
            hub,
        };
        mh_connectors::Service::new(ctx, options())
    };

    let service1 = make_service(dir.path());
    service1.start().await.unwrap();
    let _ = service1
        .handle(Command::AddServer {
            name: Some("dummy".into()),
            target: "http://127.0.0.1:9/mcp".into(),
            credentials: Credentials::default(),
        })
        .await;
    let raw: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&state_file).unwrap()).unwrap();
    let pid = raw["pid"].as_u64().unwrap().to_string();
    assert!(is_running(&pid));

    // Simulate a daemon restart where begin_detach() was called and Service is dropped.
    service1.begin_detach();
    drop(service1);
    assert!(
        is_running(&pid),
        "begin_detach must preserve live mcpjungle across drop"
    );

    // A fresh Service adopts and cleanly stops it.
    let service2 = make_service(dir.path());
    service2.start().await.unwrap();
    let _ = service2
        .handle(Command::AddServer {
            name: Some("dummy2".into()),
            target: "http://127.0.0.1:9/mcp".into(),
            credentials: Credentials::default(),
        })
        .await;
    service2.stop().await;
    assert!(!is_running(&pid));
}
