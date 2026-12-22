mod common;

use common::*;
use mh_protocol::envelope::ClientKind;
use mh_protocol::{ClientMsg, Command, ServerMsg, agents, learning, settings};

async fn answer(wire: &mut Wire, id: u64) -> Option<String> {
    loop {
        match wire.next().await {
            Some(ServerMsg::Event { .. }) => {}
            Some(ServerMsg::Reply {
                id: answered,
                error,
            }) if answered == id => return error,
            other => panic!("expected an answer, got {other:?}"),
        }
    }
}

async fn refusal(wire: &mut Wire, id: u64) -> String {
    answer(wire, id).await.expect("a refusal")
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_works_with_its_own_token_until_it_is_revoked() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let hub = daemon.hub();
    let token = hub.issue_agent_token("nico").unwrap();
    let chief = hub.issue_agent_token("chief").unwrap();
    let evidence = "/v1/agents/nico/evidence/a.png";
    let ask = |token| http(daemon.addr(), "GET", evidence, Some(token), "");
    assert_eq!(ask("guess").await.0, 401);
    assert_eq!(ask(&token).await.0, 403);
    assert_eq!(ask(TOKEN).await.0, 404);
    let update = "/v1/update/bundle.json";
    let refused = http(daemon.addr(), "GET", update, Some(&token), "").await;
    assert_eq!(refused, (403, "agents cannot open this path".into()));

    let mut nico = Wire::agent("nico", &token, daemon.addr()).await;
    let mut other = Wire::agent("chief", &chief, daemon.addr()).await;
    nico.snapshot().await;
    other.snapshot().await;
    hub.revoke_agent_token("nico");
    nico.until_cut().await;
    assert_eq!(ask(&token).await.0, 401);
    let forget = Command::Learning(learning::Command::Forget { id: "x".into() });
    other.command(1, forget).await;
    answer(&mut other, 1).await;
    drop(other);
    drop(hub);
    daemon.stop().await.unwrap();

    let daemon = boot(dir.path()).await;
    let socket = format!("ws://{}/v1/ws", daemon.addr());
    assert_eq!(upgrade_status(&socket, Some(&chief)).await, 401);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_is_refused_what_only_the_owner_does() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let hub = daemon.hub();
    let nico = hub.issue_agent_token("nico").unwrap();
    let chief = hub.issue_agent_token("chief").unwrap();
    let before = hub.snapshot().settings;
    let report = |agent: &str| {
        Command::Agents(agents::Command::Report {
            agent: agent.into(),
            progress: Some(50),
            output: None,
        })
    };
    let settings = settings::Command::SetRules(settings::Rules::default());
    for (name, token) in [("nico", &nico), ("chief", &chief)] {
        let mut wire = Wire::agent(name, token, daemon.addr()).await;
        wire.snapshot().await;
        wire.command(1, Command::Settings(settings.clone())).await;
        assert_eq!(refusal(&mut wire, 1).await, "agents cannot change settings");
        wire.send(&ClientMsg::RequestPairing { id: 2 }).await;
        assert_eq!(refusal(&mut wire, 2).await, "agents cannot pair a phone");
        wire.command(3, report("lara")).await;
        let is_ours = refusal(&mut wire, 3).await != "an agent only reports its own work";
        assert_eq!(is_ours, name == "chief");
    }
    assert_eq!(hub.snapshot().settings, before);
    drop(hub);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_is_not_someone_using_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let hub = daemon.hub();
    let token = hub.issue_agent_token("nico").unwrap();
    let mut nico = Wire::agent("shared-id", &token, daemon.addr()).await;
    nico.snapshot().await;
    let mut phone = Wire::phone("shared-id", TOKEN, daemon.addr()).await;
    phone.snapshot().await;
    let mut nico = Wire::agent("shared-id", &token, daemon.addr()).await;
    nico.snapshot().await;
    nico.send(&ClientMsg::SetActive { active: true }).await;
    nico.send(&ClientMsg::RequestPairing { id: 1 }).await;
    refusal(&mut nico, 1).await;
    let presence = hub.presence();
    assert_eq!(presence.len(), 1);
    assert_eq!(presence[0].client, ClientKind::Mobile);
    assert!(!presence[0].active);
    drop(hub);
    daemon.stop().await.unwrap();
}
