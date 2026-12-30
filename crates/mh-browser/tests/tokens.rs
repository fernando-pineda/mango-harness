use std::net::Ipv4Addr;
use std::time::Duration;

use mh_daemon::{Config, Daemon, TailscaleMode};
use reqwest::{Client, StatusCode};

const TOKEN: &str = "only-for-the-tokens-test";

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_token_opens_its_own_tools_and_no_stream() {
    let dir = std::env::temp_dir().join(format!("mh-tokens-{}", std::process::id()));
    let config = Config {
        bind: vec![(Ipv4Addr::LOCALHOST, 0).into()],
        public_url: None,
        tailscale: TailscaleMode::Disabled,
        data_dir: dir.clone(),
        token: TOKEN.into(),
        build: "test-build".into(),
        connectors: mh_connectors::Options {
            listen: (Ipv4Addr::LOCALHOST, 0).into(),
            binary: dir.join("no-gateway"),
            login_timeout: Duration::ZERO,
        },
        update: None,
        runtime: mh_runtime::Options {
            env: Some(Vec::new()),
            gateway_wait: Duration::ZERO,
            ..mh_runtime::Options::default()
        },
        push: None,
    };
    let daemon = Daemon::start(config).await.unwrap();
    let nico = daemon.hub().issue_agent_token("nico").unwrap();
    let http = Client::new();
    let site = format!("http://{}/v1/browser", daemon.addr());
    let get = async |path: &str, token: &str| {
        let request = http.get(format!("{site}/{path}")).bearer_auth(token);
        request.send().await.unwrap().status()
    };
    for path in ["nico/stream", "paco/stream", "nico/screenshot", "paco/mcp"] {
        assert_ne!(get(path, &nico).await, StatusCode::FORBIDDEN, "{path}");
    }
    assert_eq!(get("nico/screenshot", &nico).await, StatusCode::NOT_FOUND);
    assert_eq!(
        http.get(format!("{site}/nico/screenshot"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(get("nico/screenshot", TOKEN).await, StatusCode::NOT_FOUND);
    for path in ["nico/mcp", "paco/mcp"] {
        let list = http
            .post(format!("{site}/{path}"))
            .bearer_auth(&nico)
            .header("content-type", "application/json")
            .body(r#"{ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }"#);
        let listed = list.send().await.unwrap();
        assert_eq!(listed.status(), StatusCode::OK, "{path}");
        assert!(listed.text().await.unwrap().contains("browser_navigate"));
    }
    daemon.stop().await.unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}
