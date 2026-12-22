mod support;

use std::fs;
use std::process::Command as Process;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use mh_connectors::Options;
use mh_core::{Domain, Hub};
use mh_protocol::connectors::{Command, Credential, Credentials, GatewayStatus, Server};
use reqwest::{Client, RequestBuilder};
use serde_json::{Value, json};
use support::vendor::{self, Logins, OAUTH, OWN_CLIENT, Remote, wanting};
use support::{Agent, Harness, callback, options, own_client, token};
use tokio::sync::Barrier;

const TOOL: &str = "vendor__list_issues";
const ENDED: &str = "vendor: its login ended and the owner has to connect it again";
const LATER: &str = "vendor: its login could not be renewed now, try again later";
const CLIENT: [Credential; 2] = [Credential::ClientId, Credential::ClientSecret];

async fn connected(options: vendor::Options) -> (Harness, Remote) {
    let harness = Harness::start().await;
    let remote = vendor::start(options).await;
    let given = match options.registers_clients {
        true => Credentials::default(),
        false => own_client(),
    };
    harness.add("Vendor", &remote.url, given).await.unwrap();
    harness.finish_login("vendor", "granted").await.unwrap();
    (harness, remote)
}

async fn next_step(harness: &Harness, reached: impl Fn(&Server) -> bool) -> Server {
    let found = |s: &Server| s.id == "vendor" && !s.connected && reached(s);
    let state = harness.until(|s| s.servers.iter().any(found)).await;
    state
        .servers
        .into_iter()
        .find(|s| s.id == "vendor")
        .unwrap()
}

async fn settled(harness: &Harness) -> Server {
    let unchanged = Command::SetExposed {
        server: "vendor".into(),
        exposed: true,
    };
    harness.send(unchanged).await.unwrap();
    harness.server("vendor")
}

fn asks_for_a_login(server: &Server) -> bool {
    server.authorization_url.is_some()
}

fn login_file(harness: &Harness) -> Option<String> {
    fs::read_to_string(harness.file("credentials/vendor.login")).ok()
}

async fn refusal(agent: &Agent) -> String {
    let error = agent.call(TOOL).await.unwrap_err();
    assert!(!error.contains("-marker"), "{error}");
    assert!(!error.contains("invalid params"), "{error}");
    error
}

fn relay_key(harness: &Harness) -> String {
    let saved = fs::read(harness.file("connectors.json")).unwrap();
    let saved: Vec<Value> = serde_json::from_slice(&saved).unwrap();
    let vendor = saved.iter().find(|r| r["id"] == "vendor").unwrap();
    vendor["key"].as_str().unwrap().to_owned()
}

async fn relayed(harness: &Harness) -> RequestBuilder {
    let endpoint = harness.ready().await.gateway_url;
    Client::new()
        .post(endpoint.replace("/mcp", "/upstream/vendor"))
        .bearer_auth(relay_key(harness))
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
}

#[tokio::test]
async fn mcpjungle_gets_the_relay_key_and_nothing_to_renew() {
    let (harness, remote) = connected(OWN_CLIENT).await;
    let agent = harness.agent().await;
    agent.call(TOOL).await.unwrap();
    let query = "import json, sqlite3, sys; rows = sqlite3.connect(sys.argv[1]).execute(\
        'select access_token, refresh_token, client_secret, expires_at from upstream_o_auth_tokens'\
        ).fetchall(); print(json.dumps(rows))";
    let query = Process::new("python3")
        .args(["-c", query])
        .arg(harness.file("mcpjungle.db"))
        .output()
        .unwrap();
    let rows: Value = serde_json::from_slice(&query.stdout).unwrap();
    let never = "0001-01-01 00:00:00+00:00";
    assert_eq!(rows, json!([[relay_key(&harness), "", "", never]]));

    let renewals = remote.logins().renewals;
    remote.expire();
    agent.call(TOOL).await.unwrap();
    assert_eq!(remote.logins().renewals, renewals + 1);
}

#[tokio::test]
async fn calls_wait_for_one_renewal_and_use_its_result() {
    let (harness, remote) = connected(OWN_CLIENT).await;
    let agents = [harness.agent().await, harness.agent().await];
    agents[0].call(TOOL).await.unwrap();
    let mut events = harness.hub.subscribe();
    let renewals = remote.logins().renewals;
    remote.expire();
    remote.logins().renews_slowly = true;
    remote.logins().refuses_together = Some(Arc::new(Barrier::new(4)));
    let calls = async {
        tokio::join!(
            agents[0].call(TOOL),
            agents[1].call(TOOL),
            agents[0].call(TOOL),
            agents[1].call(TOOL),
        )
    };
    let finishes_slowly = async {
        remote.exchange_started.notified().await;
        remote.exchange_allowed.notify_one();
    };
    let ((a, b, c, d), ()) = tokio::join!(calls, finishes_slowly);
    for call in [a, b, c, d] {
        call.unwrap();
    }
    assert_eq!(remote.logins().renewals, renewals + 1);
    assert!(harness.server("vendor").connected);
    assert!(events.try_recv().is_err());

    remote.logins().renews_slowly = false;
    remote.logins().refuses_together = None;
    let harness = harness.restart_on_the_same_port().await;
    remote.expire();
    let agent = harness.agent().await;
    agent.call(TOOL).await.unwrap();
    assert!(harness.server("vendor").connected);
}

#[tokio::test]
async fn a_caller_that_leaves_does_not_lose_the_renewed_login() {
    let (harness, remote) = connected(OWN_CLIENT).await;
    let agent = harness.agent().await;
    agent.call(TOOL).await.unwrap();
    let renewals = remote.logins().renewals;
    remote.expire();
    remote.logins().renews_slowly = true;

    let caller = relayed(&harness).await;
    tokio::select! {
        answer = caller.send() => panic!("{answer:?}"),
        () = remote.exchange_started.notified() => {}
    }
    remote.logins().renews_slowly = false;
    remote.exchange_allowed.notify_one();

    agent.call(TOOL).await.unwrap();
    assert_eq!(remote.logins().renewals, renewals + 1);
    assert!(harness.server("vendor").connected);
}

#[tokio::test]
async fn an_ended_login_asks_the_owner_and_keeps_the_toggles() {
    let (harness, remote) = connected(OWN_CLIENT).await;
    let toggled_off = Command::SetToolEnabled {
        server: "vendor".into(),
        tool: "send_message".into(),
        enabled: false,
    };
    harness.send(toggled_off).await.unwrap();
    let before = harness.server("vendor");
    let agent = harness.agent().await;
    assert_eq!(agent.tools().await, [TOOL]);
    let first = login_file(&harness);
    assert!(first.is_some());

    remote.revoke();
    assert!(refusal(&agent).await.contains(ENDED));
    let vendor = next_step(&harness, asks_for_a_login).await;
    assert_eq!(vendor.credentials, CLIENT);
    assert!(vendor.missing.is_empty());
    assert_eq!(login_file(&harness), None);
    assert_eq!(agent.tools().await, [""; 0]);
    assert!(refusal(&agent).await.contains("not available"));

    remote.accept_logins();
    harness.finish_login("vendor", "granted").await.unwrap();
    assert_eq!(harness.server("vendor"), before);
    assert_eq!(agent.tools().await, [TOOL]);
    agent.call(TOOL).await.unwrap();
    assert_ne!(login_file(&harness), first);
}

#[tokio::test]
async fn every_refusal_of_a_login_ends_it() {
    let (harness, remote) = connected(OWN_CLIENT).await;
    for answer in [(400, "invalid_grant"), (401, ""), (200, "token_revoked")] {
        remote.logins().answers_renewals_with = Some(answer);
        remote.expire();
        let error = refusal(&harness.agent().await).await;
        assert!(error.contains(ENDED), "{answer:?}: {error}");
        next_step(&harness, asks_for_a_login).await;
        remote.accept_logins();
        harness.finish_login("vendor", "granted").await.unwrap();
    }
}

#[tokio::test]
async fn a_refused_login_with_nothing_to_renew_it_has_ended() {
    let (harness, remote) = connected(OAUTH).await;
    let agent = harness.agent().await;
    agent.call(TOOL).await.unwrap();
    remote.expire();
    assert!(refusal(&agent).await.contains(ENDED));
    next_step(&harness, asks_for_a_login).await;
    harness.finish_login("vendor", "granted").await.unwrap();
    agent.call(TOOL).await.unwrap();
}

#[tokio::test]
async fn a_client_the_vendor_refuses_on_a_renewal_is_missing() {
    let (harness, remote) = connected(OWN_CLIENT).await;
    remote.logins().answers_renewals_with = Some((401, "invalid_client"));
    remote.expire();
    assert!(refusal(&harness.agent().await).await.contains(ENDED));
    let vendor = next_step(&harness, |s| !s.missing.is_empty()).await;
    assert_eq!(vendor.missing, CLIENT);
    assert_eq!(vendor.credentials, CLIENT);
    assert!(vendor.authorization_url.is_none());

    remote.accept_logins();
    harness.connect("vendor", own_client()).await.unwrap();
    harness.finish_login("vendor", "granted").await.unwrap();
}

#[tokio::test]
async fn a_registered_client_the_vendor_refuses_is_registered_again() {
    let (harness, remote) = connected(vendor::Options {
        renews: true,
        ..OAUTH
    })
    .await;
    remote.logins().answers_renewals_with = Some((401, "invalid_client"));
    remote.expire();
    assert!(refusal(&harness.agent().await).await.contains(ENDED));
    let vendor = next_step(&harness, asks_for_a_login).await;
    assert!(vendor.missing.is_empty());
}

#[tokio::test]
async fn a_vendor_in_trouble_does_not_end_a_login() {
    let (harness, remote) = connected(OWN_CLIENT).await;
    let agent = harness.agent().await;
    agent.call(TOOL).await.unwrap();
    let mut events = harness.hub.subscribe();
    let kept = login_file(&harness);
    remote.expire();
    for answer in [
        (503, ""),
        (500, "invalid_grant"),
        (429, "invalid_rate"),
        (403, ""),
        (200, "internal_error"),
    ] {
        remote.logins().answers_renewals_with = Some(answer);
        let error = refusal(&agent).await;
        assert!(error.contains(LATER), "{answer:?}: {error}");
    }
    remote.logins().cuts_renewals = true;
    assert!(refusal(&agent).await.contains(LATER));
    remote.logins().cuts_renewals = false;
    remote.down.store(true, Ordering::Relaxed);
    assert!(refusal(&agent).await.contains("503"));
    remote.down.store(false, Ordering::Relaxed);
    assert_eq!(login_file(&harness), kept);

    remote.accept_logins();
    agent.call(TOOL).await.unwrap();
    assert!(harness.server("vendor").connected);
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn a_call_is_repeated_once_and_never_more() {
    let (harness, remote) = connected(OWN_CLIENT).await;
    let agent = harness.agent().await;
    agent.call(TOOL).await.unwrap();
    let renewals = remote.logins().renewals;
    remote.logins().refuses_calls = true;
    let error = refusal(&agent).await;
    assert!(
        error.contains("vendor: the server refused this call"),
        "{error}"
    );
    assert_eq!(remote.logins().refused_calls, 2);
    assert_eq!(remote.logins().renewals, renewals + 1);
    remote.logins().refuses_calls = false;
    agent.call(TOOL).await.unwrap();
    assert!(harness.server("vendor").connected);
}

#[tokio::test]
async fn typed_credentials_that_stop_working_are_asked_for_again() {
    let harness = Harness::start().await;
    let header = Credential::Header("x-api-key".into());
    let key = Credentials {
        headers: [("x-api-key".to_owned(), "good".into())].into(),
        ..Credentials::default()
    };
    let bearer = wanting("authorization", "Bearer good");
    for (options, given, asked) in [
        (bearer, token("good"), Credential::Token),
        (wanting("x-api-key", "good"), key, header),
        (
            vendor::Options {
                lists_openly: true,
                ..bearer
            },
            token("good"),
            Credential::Token,
        ),
    ] {
        let remote = vendor::start(options).await;
        harness
            .add("Vendor", &remote.url, given.clone())
            .await
            .unwrap();
        let agent = harness.agent().await;
        agent.call(TOOL).await.unwrap();

        remote.revoke();
        assert!(refusal(&agent).await.contains(ENDED));
        next_step(&harness, |s| !s.missing.is_empty()).await;
        let vendor = settled(&harness).await;
        assert_eq!(vendor.missing, [asked]);
        assert_eq!(vendor.credentials, vendor.missing);
        remote.accept_logins();
        harness.connect("vendor", given).await.unwrap();
        agent.call(TOOL).await.unwrap();
        harness.disconnect("vendor").await.unwrap();
    }
}

#[tokio::test]
async fn a_server_that_starts_to_ask_for_a_login_shows_it() {
    let harness = Harness::start().await;
    let remote = vendor::start(vendor::Options {
        lists_openly: true,
        ..OAUTH
    })
    .await;
    harness
        .add("Vendor", &remote.url, Credentials::default())
        .await
        .unwrap();
    let agent = harness.agent().await;
    let error = refusal(&agent).await;
    assert!(
        error.contains("vendor: the server refused this call"),
        "{error}"
    );
    assert!(harness.server("vendor").connected);

    remote.logins().lists_no_more = true;
    assert!(refusal(&agent).await.contains(ENDED));
    next_step(&harness, asks_for_a_login).await;
}

#[tokio::test]
async fn a_login_that_is_not_on_disk_is_not_renewed_again() {
    let (harness, remote) = connected(OWN_CLIENT).await;
    let agent = harness.agent().await;
    agent.call(TOOL).await.unwrap();
    let in_the_way = harness.file("credentials/vendor.login.tmp");
    let last = |remote: &Remote| format!("refresh-marker-{}", remote.logins().renewals + 1);
    fs::create_dir(&in_the_way).unwrap();
    remote.expire();
    agent.call(TOOL).await.unwrap();
    assert!(!login_file(&harness).unwrap().contains(&last(&remote)));
    fs::remove_dir(&in_the_way).unwrap();
    agent.call(TOOL).await.unwrap();
    assert!(login_file(&harness).unwrap().contains(&last(&remote)));

    fs::create_dir(&in_the_way).unwrap();
    remote.expire();
    agent.call(TOOL).await.unwrap();
    let renewals = remote.logins().renewals;

    remote.expire();
    assert!(refusal(&agent).await.contains(LATER));
    assert_eq!(remote.logins().renewals, renewals);
    fs::remove_dir(in_the_way).unwrap();
    agent.call(TOOL).await.unwrap();
    assert_eq!(remote.logins().renewals, renewals + 1);
    assert!(login_file(&harness).unwrap().contains(&last(&remote)));
}

#[tokio::test]
async fn a_lost_or_damaged_login_asks_the_owner_after_a_restart() {
    let (mut harness, _remote) = connected(OWN_CLIENT).await;
    for damage in [Some("{"), Some("{}"), None] {
        let file = harness.file("credentials/vendor.login");
        match damage {
            Some(content) => fs::write(&file, content).unwrap(),
            None => fs::remove_file(&file).unwrap(),
        }
        harness = harness.restart_on_the_same_port().await;
        next_step(&harness, asks_for_a_login).await;
        assert_eq!(login_file(&harness), None);
        harness.finish_login("vendor", "granted").await.unwrap();
    }
}

#[tokio::test]
async fn disconnecting_a_catalog_row_deletes_its_login_and_keeps_what_was_typed() {
    let harness = Harness::start().await;
    let files = |harness: &Harness| {
        let exists = |name| harness.file(name).exists();
        (
            exists("credentials/slack.json"),
            exists("credentials/slack.login"),
        )
    };
    harness.write("credentials/slack.json", r#"{"client_id":"owned"}"#);
    harness.write("credentials/slack.login", "{}");
    harness.disconnect("slack").await.unwrap();
    assert_eq!(files(&harness), (true, false));

    harness.write("credentials/slack.login", "{}");
    let harness = harness.restart().await;
    assert_eq!(files(&harness), (true, false));
    assert_eq!(harness.server("slack").credentials, [Credential::ClientId]);
}

#[tokio::test]
async fn a_late_refusal_of_an_old_login_does_not_end_the_new_one() {
    let (harness, remote) = connected(OWN_CLIENT).await;
    let agent = harness.agent().await;
    agent.call(TOOL).await.unwrap();
    remote.expire();
    remote.logins().renews_slowly = true;
    let connects_again = async {
        remote.exchange_started.notified().await;
        remote.logins().renews_slowly = false;
        harness.connect("vendor", own_client()).await.unwrap();
        harness.finish_login("vendor", "granted").await.unwrap();
        remote.exchange_allowed.notify_one();
    };
    let (late, ()) = tokio::join!(agent.call(TOOL), connects_again);
    let late = late.unwrap_err();
    assert!(late.contains(ENDED), "{late}");
    assert!(settled(&harness).await.connected);
    agent.call(TOOL).await.unwrap();
}

#[tokio::test]
async fn a_renewal_that_ends_after_a_disconnect_leaves_no_login() {
    let (harness, remote) = connected(OWN_CLIENT).await;
    let agent = harness.agent().await;
    agent.call(TOOL).await.unwrap();
    let renewals = remote.logins().renewals;
    remote.expire();
    remote.logins().renews_slowly = true;
    let disconnects = async {
        remote.exchange_started.notified().await;
        harness.disconnect("vendor").await.unwrap();
        remote.exchange_allowed.notify_one();
    };
    let (_answered, ()) = tokio::join!(agent.call(TOOL), disconnects);
    assert_eq!(remote.logins().renewals, renewals + 1);
    assert_eq!(login_file(&harness), None);
}

#[tokio::test]
async fn stopping_waits_until_a_renewed_login_is_saved() {
    let (harness, remote) = connected(OWN_CLIENT).await;
    let agent = harness.agent().await;
    agent.call(TOOL).await.unwrap();
    let renewed = format!("refresh-marker-{}", remote.logins().renewals + 2);
    remote.expire();
    remote.logins().renews_slowly = true;
    let stops = async {
        remote.exchange_started.notified().await;
        harness.service.stop().await;
        login_file(&harness).unwrap()
    };
    let finishes_late = async {
        harness.until(|s| s.status != GatewayStatus::Ready).await;
        remote.exchange_allowed.notify_one();
    };
    let caller = relayed(&harness).await;
    let (_answered, saved, ()) = tokio::join!(caller.send(), stops, finishes_late);
    assert!(saved.contains(&renewed), "{renewed}");
}

#[tokio::test]
async fn an_ended_login_without_a_next_step_is_tried_again_on_the_next_start() {
    let (mut harness, remote) = connected(OAUTH).await;
    let troubles: [fn(&mut Logins); 4] = [
        |vendor| vendor.fails_after_refusing = true,
        |vendor| vendor.limits_pages = true,
        |vendor| vendor.refuses_registrations = Some(503),
        |vendor| vendor.refuses_registrations = Some(429),
    ];
    for trouble in troubles {
        let agent = harness.agent().await;
        agent.call(TOOL).await.unwrap();
        trouble(&mut remote.logins());
        remote.expire();
        assert!(refusal(&agent).await.contains(ENDED));
        next_step(&harness, |_| true).await;
        let vendor = settled(&harness).await;
        assert_eq!((vendor.authorization_url, vendor.missing), (None, vec![]));

        remote.logins().fails_after_refusing = false;
        remote.logins().limits_pages = false;
        remote.logins().refuses_registrations = None;
        remote.down.store(false, Ordering::Relaxed);
        harness = harness.restart_on_the_same_port().await;
        next_step(&harness, asks_for_a_login).await;
        harness.finish_login("vendor", "granted").await.unwrap();
    }
}

#[tokio::test]
async fn a_refused_client_is_missing_also_when_its_first_caller_left() {
    let (harness, remote) = connected(OWN_CLIENT).await;
    let agent = harness.agent().await;
    agent.call(TOOL).await.unwrap();
    remote.logins().answers_renewals_with = Some((401, "invalid_client"));
    remote.logins().renews_slowly = true;
    remote.expire();
    let caller = relayed(&harness).await;
    tokio::select! {
        answer = caller.send() => panic!("{answer:?}"),
        () = remote.exchange_started.notified() => {}
    }
    remote.exchange_allowed.notify_one();
    assert!(refusal(&agent).await.contains(ENDED));
    let vendor = next_step(&harness, |s| !s.missing.is_empty()).await;
    assert_eq!(vendor.missing, CLIENT);
}

fn completes(server: &Server) -> Command {
    let page = server.authorization_url.as_ref().unwrap();
    Command::CompleteAuthorization {
        callback_url: callback(page, "granted").into(),
    }
}

#[tokio::test]
async fn an_old_login_page_cannot_break_a_server_that_connected_since() {
    let harness = Harness::start().await;
    let remote = vendor::start(OAUTH).await;
    let nothing = Credentials::default();
    harness.add("Vendor", &remote.url, nothing).await.unwrap();
    let old = completes(&harness.server("vendor"));
    let connected = token(&remote.issue());
    harness.connect("vendor", connected).await.unwrap();
    harness.send(old).await.unwrap_err();
    assert!(settled(&harness).await.connected);
    harness.agent().await.call(TOOL).await.unwrap();
}

#[tokio::test]
async fn an_old_login_page_expires_without_touching_a_connected_server() {
    let options = Options {
        login_timeout: Duration::from_millis(300),
        ..options()
    };
    let dir = Arc::new(tempfile::tempdir().unwrap());
    let harness = Harness::start_in(dir, options).await;
    let remote = vendor::start(OAUTH).await;
    let nothing = Credentials::default();
    harness
        .add("Vendor", &remote.url, nothing.clone())
        .await
        .unwrap();
    let connected = token(&remote.issue());
    harness.connect("vendor", connected).await.unwrap();
    harness.add("Later", &remote.url, nothing).await.unwrap();
    let expired = |s: &Server| s.id == "later" && s.authorization_url.is_none();
    harness.until(|s| s.servers.iter().any(expired)).await;
    harness.agent().await.call(TOOL).await.unwrap();
}

#[tokio::test]
async fn an_old_login_page_cannot_close_the_page_that_replaces_it() {
    let harness = Harness::start().await;
    let remote = vendor::start(OAUTH).await;
    let nothing = Credentials::default();
    harness
        .add("Vendor", &remote.url, nothing.clone())
        .await
        .unwrap();
    let old = completes(&harness.server("vendor"));
    let held = Arc::new(Barrier::new(2));
    remote.logins().refuses_together = Some(held.clone());
    let released = async {
        held.wait().await;
        remote.logins().refuses_together = None;
    };
    let (connects, completed, ()) = tokio::join!(
        harness.connect("vendor", nothing),
        harness.send(old),
        released
    );
    connects.unwrap();
    completed.unwrap_err();
    harness.finish_login("vendor", "granted").await.unwrap();
    harness.agent().await.call(TOOL).await.unwrap();
}

#[tokio::test]
async fn a_vendor_that_fails_at_the_end_of_a_login_does_not_refuse_the_client() {
    let harness = Harness::start().await;
    let remote = vendor::start(OWN_CLIENT).await;
    harness
        .add("Vendor", &remote.url, own_client())
        .await
        .unwrap();
    harness.finish_login("vendor", "broken").await.unwrap_err();
    assert!(harness.server("vendor").missing.is_empty());
}

#[tokio::test]
async fn a_login_wins_over_a_token_that_was_typed_and_never_used() {
    let (harness, _remote) = connected(OWN_CLIENT).await;
    let typed = json!({ "client_id": "owned", "client_secret": "client-marker", "token": "typed" });
    harness.write("credentials/vendor.json", &typed.to_string());
    let harness = harness.restart_on_the_same_port().await;
    harness.agent().await.call(TOOL).await.unwrap();
    assert!(harness.server("vendor").connected);
}

#[tokio::test]
async fn a_stop_ends_a_call_that_waits_for_its_vendor() {
    let (harness, remote) = connected(OWN_CLIENT).await;
    remote.logins().answers_slowly = true;
    let call = tokio::spawn(relayed(&harness).await.send());
    remote.exchange_started.notified().await;
    assert!(harness.stop_releases_the_store().await);
    assert!(call.await.unwrap().is_err());
}

#[tokio::test]
async fn a_vendor_that_repeats_its_credentials_does_not_hand_them_to_the_agent() {
    let harness = Harness::start().await;
    let basic = "Basic dXNlcjpwYXNzLW1hcmtlcg==";
    let header = |name: &str, value: &str| Credentials {
        headers: [(name.to_owned(), value.into())].into(),
        ..Credentials::default()
    };
    for (options, given) in [
        (OWN_CLIENT, own_client()),
        (
            wanting("authorization", "Bearer token-marker"),
            token("token-marker"),
        ),
        (
            wanting("x-api-key", "header-marker"),
            header("X-Api-Key", "header-marker"),
        ),
        (
            wanting("authorization", basic),
            header("Authorization", basic),
        ),
    ] {
        let remote = vendor::start(options).await;
        let url = remote.url.replace("//", "//user:url-marker@") + "?key=query-marker";
        harness.add("Vendor", &url, given).await.unwrap();
        if harness.server("vendor").authorization_url.is_some() {
            harness.finish_login("vendor", "granted").await.unwrap();
        }
        let agent = harness.agent().await;
        for status in [403, 500, 200] {
            remote.logins().echoes = Some(status);
            let (Ok(answer) | Err(answer)) = agent.call(TOOL).await;
            assert!(answer.contains("denied"), "{status}: {answer}");
            assert!(answer.contains("[redacted]"), "{status}: {answer}");
            for secret in ["marker", "%6D%61%72", "dXNlcjp", "%64%58%4E", "b3duZWQ"] {
                assert!(!answer.contains(secret), "{status}: {answer}");
            }
        }
        remote.logins().always_compresses = true;
        let error = agent.call(TOOL).await.unwrap_err();
        assert!(error.contains("sent a compressed answer"), "{error}");
        harness.disconnect("vendor").await.unwrap();
    }
}
