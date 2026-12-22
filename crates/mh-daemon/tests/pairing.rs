mod common;

use std::net::SocketAddr;

use common::*;
use mh_client::{Pairing, Problem};
use mh_protocol::envelope::ClientKind;
use mh_protocol::{ClientMsg, Command, ServerMsg, settings};
use serde_json::{Value, json};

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
    for (language, start) in [("en", "Your phone cannot"), ("es", "Tu teléfono no puede")] {
        speak(&daemon, language);
        desktop.client.request_pairing();
        desktop.wait_until(
            "the daemon answers",
            |c| matches!(c.pairing(), Pairing::Failed(Problem::Refused(reason)) if reason.starts_with(start)),
        );
    }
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
