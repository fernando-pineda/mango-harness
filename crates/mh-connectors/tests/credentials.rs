mod support;

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};

use mh_connectors::Options;
use mh_core::Hub;
use mh_protocol::connectors::{Command, Credential, Credentials, State};
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use support::vendor::{self, OAUTH, OWN_CLIENT, wanting};
use support::{Harness, options, own_client, token};

struct Everything {
    client: vendor::Remote,
    _others: [vendor::Remote; 3],
}

impl Everything {
    const TOOLS: [&str; 9] = [
        "client__list_issues",
        "client__send_message",
        "command__read_channel",
        "header__list_issues",
        "header__send_message",
        "login__list_issues",
        "login__send_message",
        "token__list_issues",
        "token__send_message",
    ];

    async fn connect(harness: &Harness) -> Self {
        let login = vendor::start(OAUTH).await;
        let client = vendor::start(OWN_CLIENT).await;
        let with_token = vendor::start(wanting("authorization", "Bearer token-marker")).await;
        let with_header = vendor::start(wanting("x-api-key", "header-marker")).await;
        harness.ready().await;

        let nothing = Credentials::default();
        harness.add("Login", &login.url, nothing).await.unwrap();
        harness.finish_login("login", "granted").await.unwrap();
        let own = own_client();
        harness.add("Client", &client.url, own).await.unwrap();
        harness.finish_login("client", "granted").await.unwrap();
        let sent = token("token-marker");
        harness.add("Token", &with_token.url, sent).await.unwrap();
        let sent = Credentials {
            headers: [("X-Api-Key".to_owned(), "header-marker".into())].into(),
            ..Credentials::default()
        };
        harness.add("Header", &with_header.url, sent).await.unwrap();
        harness.list_tools(&["read_channel"]);
        let sent = Credentials {
            variables: [("CALLS".to_owned(), variable(harness).as_str().into())].into(),
            ..Credentials::default()
        };
        let command = harness.messenger();
        harness.add("Command", &command, sent).await.unwrap();
        Self {
            client,
            _others: [login, with_token, with_header],
        }
    }
}

fn variable(harness: &Harness) -> String {
    let path = harness.dir.path().join("variable-marker");
    path.display().to_string()
}

#[tokio::test]
async fn every_kind_of_server_shows_up_for_every_agent() {
    let harness = Harness::start().await;
    let _everything = Everything::connect(&harness).await;
    for agent in [harness.agent().await, harness.agent().await] {
        assert_eq!(agent.tools().await, Everything::TOOLS);
        for tool in Everything::TOOLS {
            assert!(agent.call(tool).await.is_ok(), "{tool}");
        }
    }
    let names = |id: &str| json!(harness.server(id).credentials);
    assert_eq!(names("login"), json!([]));
    let client = json!([{ "type": "client_id" }, { "type": "client_secret" }]);
    assert_eq!(names("client"), client);
    assert_eq!(names("token"), json!([{ "type": "token" }]));
    let header = json!([{ "type": "header", "name": "x-api-key" }]);
    assert_eq!(names("header"), header);
    let variable = json!([{ "type": "variable", "name": "CALLS" }]);
    assert_eq!(names("command"), variable);
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Log {
    fn capture() -> Self {
        static LOG: OnceLock<Log> = OnceLock::new();
        let start = || {
            let log = Self::default();
            let writer = log.clone();
            tracing_subscriber::fmt()
                .with_max_level(tracing_subscriber::filter::LevelFilter::TRACE)
                .with_ansi(false)
                .with_writer(move || writer.clone())
                .init();
            log
        };
        LOG.get_or_init(start).clone()
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn files(folder: &Path) -> Vec<std::path::PathBuf> {
    let entries = fs::read_dir(folder).unwrap().map(|e| e.unwrap().path());
    let nested = |path: std::path::PathBuf| match path.is_dir() {
        true => files(&path),
        false => vec![path],
    };
    entries.flat_map(nested).collect()
}

fn has_marker(content: &[u8]) -> bool {
    content.windows(7).any(|bytes| bytes == b"-marker")
}

#[cfg(target_os = "linux")]
fn gateway_processes(harness: &Harness) -> Vec<String> {
    let gateway = fs::read_to_string(harness.file("mcpjungle.pid")).unwrap();
    let parent = |pid: &str| {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let after_name = stat.rsplit_once(") ")?.1;
        Some(after_name.split(' ').nth(1)?.to_owned())
    };
    let every = fs::read_dir("/proc").unwrap();
    let every = every.map(|e| e.unwrap().file_name().into_string().unwrap());
    let children = every.filter(|pid| parent(pid).is_some_and(|p| p == gateway));
    let children: Vec<_> = children.collect();
    std::iter::once(gateway.clone()).chain(children).collect()
}

#[tokio::test]
async fn secrets_stay_in_the_store_of_the_daemon() {
    let log = Log::capture();
    let harness = Harness::start().await;
    let mut events = harness.hub.subscribe();
    let everything = Everything::connect(&harness).await;
    let agent = harness.agent().await;
    for tool in Everything::TOOLS {
        agent.call(tool).await.unwrap();
    }
    let client = &everything.client;
    client.expire();
    client.logins().answers_renewals_with = Some((503, "refresh-marker"));
    let error = agent.call("client__list_issues").await.unwrap_err();
    assert!(!has_marker(error.as_bytes()), "{error}");
    client.accept_logins();
    let own = own_client();
    harness.add("Refused", &client.url, own).await.unwrap();
    harness.finish_login("refused", "denied").await.unwrap_err();
    harness.disconnect("refused").await.unwrap();

    let store = harness.file("credentials");
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&store), 0o700);
    let (stored, others): (Vec<_>, Vec<_>) = files(harness.dir.path())
        .into_iter()
        .partition(|path| path.starts_with(&store));
    assert_eq!(stored.len(), 6);
    for path in stored {
        assert_eq!(mode(&path), 0o600);
        assert!(has_marker(&fs::read(&path).unwrap()), "{path:?}");
    }
    let saved = |name: &str| fs::read_to_string(store.join(name)).unwrap();
    let (login, client) = (saved("login.login"), saved("client.login"));
    assert!(login.contains("access-marker") && login.contains("issued-marker"));
    assert!(client.contains("access-marker") && client.contains("refresh-marker"));
    assert!(!client.contains("client-marker"));
    for name in ["mcpjungle.db", "mcpjungle.log", "connectors.json"] {
        assert!(others.contains(&harness.file(name)), "{name}");
    }
    for path in others {
        assert!(!has_marker(&fs::read(&path).unwrap()), "{path:?}");
    }
    let state = json!(harness.hub.snapshot()).to_string();
    assert!(!has_marker(state.as_bytes()), "{state}");
    while let Ok(event) = events.try_recv() {
        let event = json!(event.1).to_string();
        assert!(!has_marker(event.as_bytes()), "{event}");
    }
    let log = log.text();
    assert!(log.contains("mh_connectors") || log.contains("reqwest"));
    for line in log.lines() {
        assert!(!has_marker(line.as_bytes()), "{line}");
    }

    #[cfg(target_os = "linux")]
    {
        let mut with_variable = 0;
        for (index, pid) in gateway_processes(&harness).iter().enumerate() {
            let arguments = fs::read(format!("/proc/{pid}/cmdline")).unwrap();
            let environment = fs::read(format!("/proc/{pid}/environ")).unwrap();
            assert!(!has_marker(&arguments));
            if has_marker(&environment) {
                assert_ne!(index, 0, "mcpjungle has a secret in its environment");
                with_variable += 1;
            }
        }
        assert!(with_variable > 0);
    }
}

#[tokio::test]
async fn stored_credentials_come_back_after_a_restart() {
    let harness = Harness::start().await;
    let _everything = Everything::connect(&harness).await;
    harness.write("credentials/crashed.env", "export KEY=left-behind");
    let harness = harness.restart().await;
    assert!(!harness.file("credentials/crashed.env").exists());
    let agent = harness.agent().await;
    let returned = ["token", "header", "command"];
    let state = harness
        .until(|s| {
            let connected = |id| s.servers.iter().any(|s| s.id == id && s.connected);
            returned.into_iter().all(connected)
        })
        .await;
    for server in state.servers.iter().filter(|s| s.id == "client") {
        assert_eq!(server.credentials.len(), 2);
    }
    assert!(agent.call("token__list_issues").await.is_ok());
    assert!(agent.call("header__list_issues").await.is_ok());
    assert!(agent.call("command__read_channel").await.is_ok());
}

#[tokio::test]
async fn a_login_survives_a_restart() {
    let harness = Harness::start().await;
    let remote = vendor::start(OWN_CLIENT).await;
    harness
        .add("Vendor", &remote.url, own_client())
        .await
        .unwrap();
    harness.finish_login("vendor", "granted").await.unwrap();

    let harness = harness.restart_on_the_same_port().await;
    let agent = harness.agent().await;
    assert!(harness.server("vendor").connected);
    assert!(agent.call("vendor__list_issues").await.is_ok());
}

#[tokio::test]
async fn a_new_server_never_gets_the_credentials_of_an_old_one() {
    let harness = Harness::start().await;
    let remote = vendor::start(wanting("authorization", "Bearer left-behind")).await;
    harness.write("credentials/notes.json", r#"{"token":"left-behind"}"#);
    let nothing = Credentials::default();
    harness.add("Notes", &remote.url, nothing).await.unwrap();
    let notes = harness.server("notes");
    assert!(!notes.connected && notes.credentials.is_empty());
}

#[tokio::test]
async fn every_connect_ends_by_sending_the_row_of_its_server() {
    let harness = Harness::start().await;
    let remote = vendor::start(wanting("authorization", "Bearer good")).await;
    let nothing = Credentials::default();
    let added = harness.add("Notes", &remote.url, nothing.clone());
    let sent = harness.rows_sent_by(added).await;
    assert_eq!(sent.last(), Some(&harness.server("notes")));

    for given in [token("bad"), token("bad"), token("good"), nothing] {
        let connected = harness.connect("notes", given);
        let sent = harness.rows_sent_by(connected).await;
        assert_eq!(sent.last(), Some(&harness.server("notes")));
    }
}

#[tokio::test]
async fn a_server_says_what_it_is_missing_and_keeps_its_row() {
    let harness = Harness::start().await;
    let remote = vendor::start(wanting("authorization", "Bearer good")).await;
    let missing = |id: &str| harness.server(id).missing;
    let nothing = Credentials::default();
    harness.add("Notes", &remote.url, nothing).await.unwrap();
    assert_eq!(missing("notes"), [Credential::Token]);

    harness.connect("notes", token("bad")).await.unwrap();
    let notes = harness.server("notes");
    assert!(!notes.connected);
    assert_eq!(notes.credentials, [Credential::Token]);
    assert_eq!(notes.missing, [Credential::Token]);

    harness.connect("notes", token("good")).await.unwrap();
    let notes = harness.server("notes");
    assert!(notes.connected && notes.missing.is_empty());

    harness.connect("notes", token("good")).await.unwrap();
    assert!(harness.server("notes").connected);
    let agent = harness.agent().await;
    assert!(agent.call("notes__list_issues").await.is_ok());

    harness.connect("notes", token("bad")).await.unwrap();
    assert!(!harness.server("notes").connected);
    assert_eq!(harness.agent().await.tools().await, [""; 0]);
    harness.connect("notes", token("")).await.unwrap();
    let notes = harness.server("notes");
    assert!(notes.credentials.is_empty());
    assert_eq!(notes.missing, [Credential::Token]);
}

#[tokio::test]
async fn a_vendor_that_registers_nobody_asks_for_a_client() {
    let harness = Harness::start().await;
    let remote = vendor::start(OWN_CLIENT).await;
    let nothing = Credentials::default();
    harness.add("Vendor", &remote.url, nothing).await.unwrap();
    let client = [Credential::ClientId, Credential::ClientSecret];
    assert_eq!(harness.server("vendor").missing, client);

    let wrong = Credentials {
        client_secret: Some("wrong".into()),
        scopes: Some(vec!["read".into()]),
        ..own_client()
    };
    for _ in 0..2 {
        harness.connect("vendor", wrong.clone()).await.unwrap();
        let vendor = harness.server("vendor");
        let page = vendor.authorization_url.unwrap();
        assert!(page.contains("client_id=owned") && page.contains("scope=read"));
        assert!(vendor.missing.is_empty());

        let error = harness.finish_login("vendor", "granted").await.unwrap_err();
        assert!(error.to_string().contains("rejected"), "{error}");
        let vendor = harness.server("vendor");
        assert!(vendor.authorization_url.is_none());
        assert_eq!(vendor.missing, client);
        assert!(
            client
                .iter()
                .all(|asked| vendor.credentials.contains(asked))
        );
    }

    harness.connect("vendor", own_client()).await.unwrap();
    harness.finish_login("vendor", "granted").await.unwrap();
    assert!(harness.server("vendor").connected);
}

#[tokio::test]
async fn a_client_is_not_refused_because_the_vendor_is_down() {
    let harness = Harness::start().await;
    let remote = vendor::start(OWN_CLIENT).await;
    harness
        .add("Vendor", &remote.url, own_client())
        .await
        .unwrap();
    remote.down.store(true, Ordering::Relaxed);
    let error = harness.finish_login("vendor", "granted").await.unwrap_err();
    assert!(error.to_string().contains("could not connect"), "{error}");
    assert!(harness.server("vendor").missing.is_empty());
}

#[tokio::test]
async fn an_open_server_logs_in_only_when_the_owner_gave_a_client() {
    let harness = Harness::start().await;
    let remote = vendor::start(vendor::Options {
        lists_openly: true,
        ..OWN_CLIENT
    })
    .await;
    let nothing = Credentials::default();
    harness.add("Open", &remote.url, nothing).await.unwrap();
    assert!(harness.server("open").connected);

    harness.add("Own", &remote.url, own_client()).await.unwrap();
    assert!(!harness.server("own").connected);
    harness.finish_login("own", "granted").await.unwrap();
    let agent = harness.agent().await;
    assert!(agent.call("own__list_issues").await.is_ok());
    assert_eq!(*remote.calls.lock().unwrap(), ["list_issues"]);
}

#[tokio::test]
async fn catalog_rows_ask_before_they_contact_anyone() {
    let harness = Harness::start().await;
    let client = [Credential::ClientId, Credential::ClientSecret];
    for id in ["slack", "github", "gcal", "gmail"] {
        assert_eq!(harness.server(id).missing, client, "{id}");
    }
    let variable = Credential::Variable("DATABASE_URI".into());
    assert_eq!(harness.server("postgres").missing, [variable]);
    assert!(harness.server("linear").missing.is_empty());

    for id in ["slack", "postgres"] {
        harness.connect(id, Credentials::default()).await.unwrap();
        assert!(!harness.server(id).connected);
    }
    assert!(!harness.file("mcpjungle.pid").exists());
}

#[tokio::test]
async fn what_was_saved_is_never_shown_as_missing() {
    let dir = Arc::new(tempfile::tempdir().unwrap());
    let options = Options {
        binary: "/nonexistent/mcpjungle".into(),
        ..options()
    };
    let harness = Harness::start_in(dir, options).await;
    harness.connect("slack", own_client()).await.unwrap_err();
    let slack = harness.server("slack");
    let client = [Credential::ClientId, Credential::ClientSecret];
    assert_eq!(slack.credentials, client);
    assert!(slack.missing.is_empty());
}

#[tokio::test]
async fn a_credential_that_was_never_tried_is_not_shown_as_refused() {
    let harness = Harness::start().await;
    let remote = vendor::start(wanting("authorization", "Bearer good")).await;
    let nothing = Credentials::default();
    harness.add("Notes", &remote.url, nothing).await.unwrap();
    remote.down.store(true, Ordering::Relaxed);
    harness.connect("notes", token("good")).await.unwrap_err();
    let notes = harness.server("notes");
    assert_eq!(notes.credentials, [Credential::Token]);
    assert!(notes.missing.is_empty());
}

#[tokio::test]
async fn a_secret_without_its_client_is_not_used() {
    let harness = Harness::start().await;
    let remote = vendor::start(OAUTH).await;
    let secret = Credentials {
        client_id: None,
        ..own_client()
    };
    harness.add("Vendor", &remote.url, secret).await.unwrap();
    harness.finish_login("vendor", "granted").await.unwrap();
    assert!(harness.server("vendor").connected);
}

#[tokio::test]
async fn a_damaged_credentials_file_is_replaced_by_new_ones() {
    let harness = Harness::start().await;
    let remote = vendor::start(wanting("authorization", "Bearer good")).await;
    let nothing = Credentials::default();
    harness.add("Notes", &remote.url, nothing).await.unwrap();
    harness.write("credentials/notes.json", "{");
    harness.connect("notes", token("good")).await.unwrap();
    assert!(harness.server("notes").connected);

    harness.write("credentials/notes.json", "{");
    let harness = harness.restart_on_the_same_port().await;
    let asks = |s: &State| s.servers.iter().any(|s| s.missing == [Credential::Token]);
    harness.until(asks).await;
    harness.connect("notes", token("good")).await.unwrap();
    assert!(harness.server("notes").connected);
}

#[tokio::test]
async fn credentials_never_follow_a_redirect_to_another_origin() {
    let harness = Harness::start().await;
    let elsewhere = vendor::start(wanting("x-api-key", "key")).await;
    let moved = vendor::moved_to(&elsewhere.url).await;
    let key = Credentials {
        headers: [("X-Api-Key".to_owned(), "key".into())].into(),
        ..Credentials::default()
    };
    let error = harness.add("Moved", &moved, key).await.unwrap_err();
    assert!(error.to_string().contains("could not connect"), "{error}");
}

#[tokio::test]
async fn the_token_endpoint_only_finishes_a_login_once() {
    let harness = Harness::start().await;
    let remote = vendor::start(OWN_CLIENT).await;
    let relay = harness.ready().await.gateway_url;
    harness
        .add("Vendor", &remote.url, own_client())
        .await
        .unwrap();
    let ask = |origin: &str, form: &'static str| {
        Client::new()
            .post(relay.replace("/mcp", "/upstream/vendor/token"))
            .header("origin", origin)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(form)
            .send()
    };
    for form in [
        "grant_type=client_credentials&client_id=owned",
        "Grant_Type=client_credentials&client_id=owned",
        "grant_type=authorization_code&Grant_Type=client_credentials",
        "client_id=owned&code=granted",
        "grant_type=refresh_token&client_id=owned&refresh_token=refresh-marker-0",
        "grant_type=authorization_code&client_id=owned&code=granted&client_secret=x",
    ] {
        let status = ask("http://localhost", form).await.unwrap().status();
        assert_eq!(status, StatusCode::BAD_REQUEST, "{form}");
    }
    let login = "grant_type=authorization_code&client_id=owned&code=granted";
    let foreign = ask("https://evil.example", login).await.unwrap().status();
    assert_eq!(foreign, StatusCode::FORBIDDEN);
    let local = ask("http://localhost", login).await.unwrap();
    assert_eq!(local.status(), StatusCode::OK);
    let reply = local.text().await.unwrap();
    assert!(!has_marker(reply.as_bytes()), "{reply}");
    let again = ask("http://localhost", login).await.unwrap().status();
    assert_eq!(again, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn removing_a_server_deletes_its_credentials() {
    let harness = Harness::start().await;
    let _everything = Everything::connect(&harness).await;
    let left = || fs::read_dir(harness.file("credentials")).unwrap().count();
    assert_eq!(left(), 6);
    let expected = [
        ("login", 5),
        ("client", 3),
        ("token", 2),
        ("header", 1),
        ("command", 0),
    ];
    for (id, expected) in expected {
        harness.disconnect(id).await.unwrap();
        assert_eq!(left(), expected, "{id}");
    }
}

#[tokio::test]
async fn only_mcpjungle_can_use_the_relay_of_a_server() {
    let harness = Harness::start().await;
    let remote = vendor::start(wanting("authorization", "Bearer good")).await;
    let endpoint = harness.ready().await.gateway_url;
    harness
        .add("Notes", &remote.url, token("good"))
        .await
        .unwrap();
    let relay = endpoint.replace("/mcp", "/upstream/notes");
    let call = |tool: &str| {
        let params = json!({ "name": tool });
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params })
    };
    for guess in [None, Some("good"), Some("")] {
        let mut request = Client::new().post(&relay).json(&call("list_issues"));
        if let Some(guess) = guess {
            request = request.bearer_auth(guess);
        }
        let status = request.send().await.unwrap().status();
        assert_eq!(status, StatusCode::FORBIDDEN, "{guess:?}");
    }

    harness
        .send(Command::SetToolEnabled {
            server: "notes".into(),
            tool: "send_message".into(),
            enabled: false,
        })
        .await
        .unwrap();
    let saved = fs::read(harness.file("connectors.json")).unwrap();
    let saved: Vec<Value> = serde_json::from_slice(&saved).unwrap();
    let notes = saved.iter().find(|r| r["id"] == "notes").unwrap();
    let with_key = |tool| {
        let request = Client::new().post(&relay).json(&call(tool));
        request.bearer_auth(notes["key"].as_str().unwrap()).send()
    };
    let reply = with_key("send_message").await.unwrap();
    let reply = reply.text().await.unwrap();
    assert!(reply.contains("tool not available"), "{reply}");
    assert!(remote.calls.lock().unwrap().is_empty());

    harness.disconnect("notes").await.unwrap();
    let status = with_key("list_issues").await.unwrap().status();
    assert_eq!(status, StatusCode::NOT_FOUND);
}
