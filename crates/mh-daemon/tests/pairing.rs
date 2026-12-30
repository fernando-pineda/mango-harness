mod common;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use common::*;
use mh_client::{Pairing, Problem};
use mh_daemon::{TailscaleDiscovery, TailscaleMode, TailscaleProbe};
use mh_protocol::envelope::ClientKind;
use mh_protocol::{ClientMsg, Command, ServerMsg, settings};
use serde_json::{Value, json};
use tokio::net::TcpListener;

async fn exchange(addr: SocketAddr, code: &str, name: &str) -> (u16, Value) {
    let body = json!({ "code": code, "name": name }).to_string();
    let (status, body) = http(addr, "POST", "/v1/pair", None, &body).await;
    (status, serde_json::from_str(&body).unwrap_or(Value::Null))
}

fn ask_for_code(desktop: &mut Device) -> String {
    desktop.client.request_pairing();
    desktop.wait_until("the link arrives", |c| {
        matches!(c.pairing(), Pairing::Ready { .. })
    });
    let Pairing::Ready { link, .. } = desktop.client.pairing() else {
        unreachable!()
    };
    let prefix = "mangoharness://connect?url=http%3A%2F%2F100.64.0.7%3A4870&code=";
    link.strip_prefix(prefix).unwrap().into()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_pairs_once_and_can_be_revoked_alone() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let mut desktop = Device::connect(daemon.endpoint(), ClientKind::Desktop);
    let code = ask_for_code(&mut desktop);

    assert_eq!(exchange(daemon.addr(), "guess", "iPhone").await.0, 403);
    assert_eq!(exchange(daemon.addr(), &code, " ").await.0, 400);
    let (status, paired) = exchange(daemon.addr(), &code, "iPhone de Fer").await;
    assert_eq!(status, 200);
    assert_eq!(exchange(daemon.addr(), &code, "iPhone").await.0, 403);
    let token = paired["token"].as_str().unwrap().to_string();
    let id = paired["device_id"].as_str().unwrap().to_string();
    assert_ne!(token, daemon.token);
    desktop.wait_until("the desktop lists the phone", |c| {
        let devices = &c.state().settings.devices;
        devices.len() == 1 && devices[0].id == id && devices[0].name == "iPhone de Fer"
    });
    drop(desktop);
    daemon.stop().await.unwrap();

    let daemon = boot(dir.path()).await;
    let mut phone = Wire::phone("iphone", &token, daemon.addr()).await;
    let (_, mut state) = phone.snapshot().await;
    phone.command(7, add_project("from-phone")).await;
    assert_eq!(phone.reply(&mut state).await, Some(7));
    let presence = daemon.hub().presence();
    let seat = presence.iter().find(|p| p.client_id == "iphone").unwrap();
    assert_eq!(seat.client, ClientKind::Mobile);
    assert_eq!(seat.device.as_deref(), Some(id.as_str()));
    phone.send(&ClientMsg::RequestPairing { id: 1 }).await;
    assert!(matches!(
        phone.next().await,
        Some(ServerMsg::Reply {
            id: 1,
            error: Some(_)
        })
    ));

    let mut second_socket = Wire::phone("widget", &token, daemon.addr()).await;
    let mut desktop = Device::connect(daemon.endpoint(), ClientKind::Desktop);
    desktop.wait_until("the desktop is online", |c| c.online());
    desktop.send_and_confirm(settings::Command::RevokeDevice { id: id.clone() });
    phone.until_cut().await;
    second_socket.until_cut().await;
    let socket = format!("ws://{}/v1/ws", daemon.addr());
    assert_eq!(upgrade_status(&socket, Some(&token)).await, 401);
    assert_eq!(upgrade_status(&socket, Some(&daemon.token)).await, 101);
    drop(desktop);
    daemon.stop().await.unwrap();

    for file in std::fs::read_dir(dir.path().join("data")).unwrap() {
        let bytes = std::fs::read(file.unwrap().path()).unwrap();
        for secret in [&token, &code] {
            assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()));
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_that_revokes_itself_is_disconnected() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let mut desktop = Device::connect(daemon.endpoint(), ClientKind::Desktop);
    let code = ask_for_code(&mut desktop);
    let (_, paired) = exchange(daemon.addr(), &code, "iPhone").await;
    let token = paired["token"].as_str().unwrap();
    let mut phone = Wire::phone("iphone", token, daemon.addr()).await;
    phone.snapshot().await;
    let id = paired["device_id"].as_str().unwrap().into();
    let revoke = Command::Settings(settings::Command::RevokeDevice { id });
    phone.command(1, revoke).await;
    phone.command(2, add_project("too-late")).await;
    phone.until_cut().await;
    desktop.wait_until("the phone is gone", |c| {
        c.state().settings.devices.is_empty()
    });
    assert!(desktop.client.online());
    daemon.stop().await.unwrap();
    let daemon = boot(dir.path()).await;
    assert!(daemon.hub().snapshot().settings.projects.is_empty());
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn guessing_codes_is_slowed_down() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let mut statuses = Vec::new();
    for _ in 0..11 {
        statuses.push(exchange(daemon.addr(), "guess", "iPhone").await.0);
    }
    assert_eq!(statuses[..10], [403; 10]);
    assert_eq!(statuses[10], 429);
    for (language, reason) in [
        ("en", "Too many wrong codes. Wait a minute."),
        ("es", "Demasiados códigos equivocados. Espera un minuto."),
    ] {
        speak(&daemon, language);
        let guess = r#"{"code":"guess","name":"iPhone"}"#;
        let refused = http(daemon.addr(), "POST", "/v1/pair", None, guess).await;
        assert_eq!(refused, (429, reason.into()));
    }
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_daemon_no_phone_can_reach_gives_no_link() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(dir.path());
    config.public_url = None;
    let daemon = TestDaemon::start(config).await;
    let mut desktop = Device::connect(daemon.endpoint(), ClientKind::Desktop);
    for (language, start) in [
        ("en", "Tailscale is not connected"),
        ("es", "Tailscale no está conectado"),
    ] {
        speak(&daemon, language);
        desktop.client.request_pairing();
        desktop.wait_until(
            "the daemon answers",
            |c| matches!(c.pairing(), Pairing::Failed(Problem::Refused(reason)) if reason.starts_with(start)),
        );
    }
    daemon.stop().await.unwrap();
}

#[derive(Debug)]
struct MockProbeState {
    discovery: TailscaleDiscovery,
    fail_bind: bool,
    discover_calls: usize,
    bound_targets: Vec<SocketAddr>,
    actual_listeners: Vec<(SocketAddr, SocketAddr)>,
}

#[derive(Debug)]
struct MockTailscaleProbe {
    state: Mutex<MockProbeState>,
}

impl MockTailscaleProbe {
    fn new(discovery: TailscaleDiscovery) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(MockProbeState {
                discovery,
                fail_bind: false,
                discover_calls: 0,
                bound_targets: Vec::new(),
                actual_listeners: Vec::new(),
            }),
        })
    }

    fn set_discovery(&self, discovery: TailscaleDiscovery) {
        self.state.lock().unwrap().discovery = discovery;
    }

    fn set_fail_bind(&self, fail: bool) {
        self.state.lock().unwrap().fail_bind = fail;
    }

    fn bind_targets(&self) -> Vec<SocketAddr> {
        self.state.lock().unwrap().bound_targets.clone()
    }

    fn discover_calls(&self) -> usize {
        self.state.lock().unwrap().discover_calls
    }

    fn actual_addr_for(&self, target: SocketAddr) -> Option<SocketAddr> {
        self.state
            .lock()
            .unwrap()
            .actual_listeners
            .iter()
            .rev()
            .find(|(t, _)| *t == target)
            .map(|(_, actual)| *actual)
    }
}

impl TailscaleProbe for MockTailscaleProbe {
    fn discover(
        &self,
        _local_port: u16,
    ) -> Pin<Box<dyn std::future::Future<Output = TailscaleDiscovery> + Send + '_>> {
        Box::pin(async move {
            let mut state = self.state.lock().unwrap();
            state.discover_calls += 1;
            state.discovery.clone()
        })
    }

    fn bind(
        &self,
        addr: SocketAddr,
    ) -> Pin<Box<dyn std::future::Future<Output = std::io::Result<TcpListener>> + Send + '_>> {
        Box::pin(async move {
            let fail = {
                let mut state = self.state.lock().unwrap();
                state.bound_targets.push(addr);
                state.fail_bind
            };
            if fail {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AddrInUse,
                    "simulated addr in use",
                ));
            }
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
            let actual = listener.local_addr()?;
            self.state
                .lock()
                .unwrap()
                .actual_listeners
                .push((addr, actual));
            Ok(listener)
        })
    }
}

fn wait_for_pairing_link(desktop: &mut Device) -> String {
    desktop.client.request_pairing();
    desktop.wait_until("the pairing link arrives", |c| {
        matches!(c.pairing(), Pairing::Ready { .. })
    });
    let Pairing::Ready { link, .. } = desktop.client.pairing() else {
        unreachable!()
    };
    link.clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn auto_tailscale_binds_at_boot_enforces_auth_and_pairs_phone() {
    let dir = tempfile::tempdir().unwrap();
    let tailnet_ip: IpAddr = "100.64.0.7".parse().unwrap();
    let probe = MockTailscaleProbe::new(TailscaleDiscovery::DirectIps(vec![tailnet_ip]));

    let mut cfg = config(dir.path());
    cfg.public_url = None;
    cfg.tailscale = TailscaleMode::Custom(probe.clone());
    let daemon = TestDaemon::start(cfg).await;

    let local_port = daemon.addr().port();
    let expected_target = SocketAddr::new(tailnet_ip, local_port);
    assert_eq!(probe.bind_targets(), vec![expected_target]);
    assert_eq!(daemon.live_addrs()[0], daemon.addr());
    assert!(daemon.live_addrs().contains(&expected_target));

    let dynamic_local = probe.actual_addr_for(expected_target).unwrap();
    // Auth MUST be enforced identically on the auto-bound Tailscale listener.
    let (unauth_status, _) = http(dynamic_local, "GET", "/v1/machines", None, "").await;
    assert_eq!(unauth_status, 401);
    let (auth_status, machines_body) = http(
        dynamic_local,
        "GET",
        "/v1/machines",
        Some(&daemon.token),
        "",
    )
    .await;
    assert_eq!(auth_status, 200);
    let machines: Value = serde_json::from_str(&machines_body).unwrap();
    let addrs = machines["daemon"]["addrs"].as_array().unwrap();
    assert!(
        addrs
            .iter()
            .any(|v| v.as_str() == Some(&expected_target.to_string())),
        "expected {expected_target} in /v1/machines addrs: {addrs:?}"
    );

    // Clicking Show code reuses the already-bound listener without duplicate binds.
    let mut desktop = Device::connect(daemon.endpoint(), ClientKind::Desktop);
    let link = wait_for_pairing_link(&mut desktop);
    let expected_prefix =
        format!("mangoharness://connect?url=http%3A%2F%2F100.64.0.7%3A{local_port}&code=");
    let code = link
        .strip_prefix(&expected_prefix)
        .unwrap_or_else(|| panic!("unexpected link {link}"));
    assert_eq!(probe.bind_targets(), vec![expected_target]);

    // Pairing over the auto-bound Tailscale listener works end-to-end.
    let (status, paired) = exchange(dynamic_local, code, "iPhone Tailscale").await;
    assert_eq!(status, 200);
    let token = paired["token"].as_str().unwrap();
    let (authed_device, _) = http(dynamic_local, "GET", "/v1/machines", Some(token), "").await;
    assert_eq!(authed_device, 200);

    drop(desktop);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn auto_tailscale_binds_on_demand_is_idempotent_and_handles_ip_changes() {
    let dir = tempfile::tempdir().unwrap();
    let probe = MockTailscaleProbe::new(TailscaleDiscovery::NotDetected);

    let mut cfg = config(dir.path());
    cfg.public_url = None;
    cfg.tailscale = TailscaleMode::Custom(probe.clone());
    let daemon = TestDaemon::start(cfg).await;
    let local_port = daemon.addr().port();

    // Boot succeeded cleanly with no Tailscale listener yet.
    assert!(probe.bind_targets().is_empty());
    assert_eq!(daemon.live_addrs(), vec![daemon.addr()]);

    let mut desktop = Device::connect(daemon.endpoint(), ClientKind::Desktop);

    // 1. Tailscale not detected -> friendly EN guidance.
    desktop.client.request_pairing();
    desktop.wait_until(
        "not detected error arrives",
        |c| matches!(c.pairing(), Pairing::Failed(Problem::Refused(msg)) if msg.contains("Tailscale is not connected")),
    );

    // 2. Tailscale installed but NeedsLogin -> specific EN & ES guidance.
    probe.set_discovery(TailscaleDiscovery::NotConnected {
        backend_state: "NeedsLogin".into(),
    });
    for (lang, expected) in [
        ("en", "Tailscale is installed but not connected"),
        ("es", "Tailscale está instalado pero no está conectado"),
    ] {
        speak(&daemon, lang);
        desktop.client.request_pairing();
        desktop.wait_until(
            "not connected error arrives",
            |c| matches!(c.pairing(), Pairing::Failed(Problem::Refused(msg)) if msg.contains(expected)),
        );
    }

    // 3. User signs in to Tailscale -> clicking Show code binds on the fly (no restart!).
    let first_ip: IpAddr = "100.88.12.3".parse().unwrap();
    let first_target = SocketAddr::new(first_ip, local_port);
    probe.set_discovery(TailscaleDiscovery::DirectIps(vec![first_ip]));
    let link1 = wait_for_pairing_link(&mut desktop);
    assert!(link1.starts_with(&format!(
        "mangoharness://connect?url=http%3A%2F%2F100.88.12.3%3A{local_port}&code="
    )));
    assert_eq!(probe.bind_targets(), vec![first_target]);
    assert!(daemon.live_addrs().contains(&first_target));

    // 4. Repeating Show code is idempotent (no duplicate bind).
    let link2 = wait_for_pairing_link(&mut desktop);
    assert!(link2.starts_with(&format!(
        "mangoharness://connect?url=http%3A%2F%2F100.88.12.3%3A{local_port}&code="
    )));
    assert_eq!(probe.bind_targets(), vec![first_target]);

    // 5. Tailscale IP changes -> old dynamic listener retired, new IP bound automatically.
    let second_ip: IpAddr = "100.99.44.5".parse().unwrap();
    let second_target = SocketAddr::new(second_ip, local_port);
    probe.set_discovery(TailscaleDiscovery::DirectIps(vec![second_ip]));
    let link3 = wait_for_pairing_link(&mut desktop);
    assert!(link3.starts_with(&format!(
        "mangoharness://connect?url=http%3A%2F%2F100.99.44.5%3A{local_port}&code="
    )));
    assert_eq!(probe.bind_targets(), vec![first_target, second_target]);
    assert!(!daemon.live_addrs().contains(&first_target));
    assert!(daemon.live_addrs().contains(&second_target));

    // 6. Tailscale Serve HTTPS detected -> upgrades pairing URL to https://*.ts.net.
    probe.set_discovery(TailscaleDiscovery::ServeHttps {
        url: "https://my-mac.tail1234.ts.net".into(),
    });
    let link4 = wait_for_pairing_link(&mut desktop);
    assert!(
        link4.starts_with("mangoharness://connect?url=https%3A%2F%2Fmy-mac.tail1234.ts.net&code=")
    );
    assert_eq!(daemon.live_addrs(), vec![daemon.addr()]);
    let (status, body) = http(
        daemon.addr(),
        "GET",
        "/v1/machines",
        Some(&daemon.token),
        "",
    )
    .await;
    assert_eq!(status, 200);
    let machines: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        machines["daemon"]["public_url"].as_str(),
        Some("https://my-mac.tail1234.ts.net")
    );

    drop(desktop);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn auto_tailscale_ignores_bind_errors_at_boot_and_rejects_non_tailscale_ips() {
    let dir = tempfile::tempdir().unwrap();
    // Include LAN + wildcard alongside a real Tailscale IP: only the Tailscale IP may be attempted.
    let lan_ip: IpAddr = "192.168.1.50".parse().unwrap();
    let any_ip: IpAddr = "0.0.0.0".parse().unwrap();
    let tailnet_ip: IpAddr = "100.64.0.8".parse().unwrap();
    let probe = MockTailscaleProbe::new(TailscaleDiscovery::DirectIps(vec![
        lan_ip, any_ip, tailnet_ip,
    ]));
    probe.set_fail_bind(true);

    let mut cfg = config(dir.path());
    cfg.public_url = None;
    cfg.tailscale = TailscaleMode::Custom(probe.clone());
    // Boot must NEVER fail even if Tailscale port bind returns AddrInUse.
    let daemon = TestDaemon::start(cfg).await;
    let local_port = daemon.addr().port();

    assert_eq!(
        probe.bind_targets(),
        vec![SocketAddr::new(tailnet_ip, local_port)]
    );

    let mut desktop = Device::connect(daemon.endpoint(), ClientKind::Desktop);
    for (lang, expected) in [
        (
            "en",
            "Tailscale is connected, but this port could not be opened",
        ),
        (
            "es",
            "Tailscale está conectado, pero no se pudo abrir este puerto",
        ),
    ] {
        speak(&daemon, lang);
        desktop.client.request_pairing();
        desktop.wait_until(
            "bind failed guidance arrives",
            |c| matches!(c.pairing(), Pairing::Failed(Problem::Refused(msg)) if msg.contains(expected)),
        );
    }

    drop(desktop);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn explicit_public_url_takes_precedence_over_auto_tailscale() {
    let dir = tempfile::tempdir().unwrap();
    let probe = MockTailscaleProbe::new(TailscaleDiscovery::DirectIps(vec![
        "100.99.99.99".parse().unwrap(),
    ]));
    let mut cfg = config(dir.path());
    cfg.public_url = Some("https://explicit.tail1234.ts.net".into());
    cfg.tailscale = TailscaleMode::Custom(probe.clone());
    let daemon = TestDaemon::start(cfg).await;
    let mut desktop = Device::connect(daemon.endpoint(), ClientKind::Desktop);

    let before = probe.discover_calls();
    let link = wait_for_pairing_link(&mut desktop);
    assert!(
        link.starts_with("mangoharness://connect?url=https%3A%2F%2Fexplicit.tail1234.ts.net&code=")
    );
    // Pairing must use explicit public_url immediately without probing Tailscale again.
    assert_eq!(probe.discover_calls(), before);

    drop(desktop);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn presence_follows_what_each_client_reports() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let hub = daemon.hub();
    let mut wire = Wire::hello_as("mac", daemon.endpoint(), None).await;
    let (_, mut state) = wire.snapshot().await;
    let mut id = 0;
    let mut check = async |wire: &mut Wire, active: bool| {
        id += 1;
        wire.command(id, add_project("kinal-web")).await;
        wire.reply(&mut state).await;
        let presence = hub.presence();
        assert_eq!(presence.len(), 1);
        assert_eq!(presence[0].client_id, "mac");
        assert_eq!(presence[0].client, ClientKind::Cli);
        assert_eq!(presence[0].device, None);
        assert_eq!(presence[0].active, active);
    };
    check(&mut wire, false).await;
    for active in [true, false] {
        wire.send(&ClientMsg::SetActive { active }).await;
        check(&mut wire, active).await;
    }
    drop(wire);
    daemon.stop().await.unwrap();
    assert!(hub.presence().is_empty());
}
