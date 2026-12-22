mod common;

use common::*;
use mh_protocol::envelope::ClientKind;
use mh_protocol::{ClientMsg, Command, Event, ServerMsg, agents, journeys, learning, settings};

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
    assert_eq!(ask(&daemon.token).await.0, 404);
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
async fn an_agent_answers_a_comment_with_its_own_name() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let hub = daemon.hub();
    let demo = mh_fixtures::demo();
    let find = |id: &str| demo.agents.agents.iter().find(|a| a.id == id).unwrap();
    let agent = Box::new(find("tito").clone());
    hub.emit(Event::Agents(agents::Event::AgentUpserted(agent)));
    let journey = "kinal-onboarding";
    let stored = |hub: &dyn mh_core::Hub| {
        let journeys = hub.snapshot().journeys.journeys;
        journeys.into_iter().find(|j| j.id == journey).unwrap()
    };
    let published = demo.journeys.journeys.iter().find(|j| j.id == journey);
    let published = published.unwrap().clone();
    let comment = published.comments[0].id.clone();
    let upserted = journeys::Event::JourneyUpserted(published);
    hub.emit(Event::Journeys(upserted));

    let token = hub.issue_agent_token("tito").unwrap();
    let mut tito = Wire::agent("tito", &token, daemon.addr()).await;
    tito.snapshot().await;
    let reply = journeys::Command::Reply {
        journey: journey.into(),
        comment,
        body: "The button is smaller now".into(),
    };
    tito.command(1, Command::Journeys(reply)).await;
    assert_eq!(answer(&mut tito, 1).await, None);
    let replies = stored(&*hub).comments.remove(0).replies;
    let reply = replies.last().unwrap();
    assert_eq!(reply.body, "The button is smaller now");
    assert_eq!((reply.author.as_str(), reply.by_agent), ("Tito", true));

    let remove = journeys::Command::Remove {
        journey: journey.into(),
    };
    tito.command(2, Command::Journeys(remove)).await;
    let reason = "only the owner and the Chief delete a journey";
    assert_eq!(refusal(&mut tito, 2).await, reason);
    let ask = |method, path| http(daemon.addr(), method, path, Some(&token), "");
    assert_eq!(ask("PUT", "/v1/journeys/login").await.0, 400);
    assert_eq!(ask("GET", "/v1/journeys/login/a.png").await.0, 404);
    assert_eq!(ask("GET", "/v1/journeys/login").await.0, 403);
    drop(hub);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_is_answered_in_english_whatever_the_owner_speaks() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    speak(&daemon, "es");
    let token = daemon.hub().issue_agent_token("nico").unwrap();
    let mut nico = Wire::agent("nico", &token, daemon.addr()).await;
    let mut owner = Wire::hello(daemon.endpoint(), None).await;
    for (wire, reason) in [
        (
            &mut nico,
            "this daemon does not know that feature yet, it has to be updated",
        ),
        (
            &mut owner,
            "este daemon todavía no conoce esa función, hay que actualizarlo",
        ),
    ] {
        wire.snapshot().await;
        wire.send_text(r#"{"type":"request_song","id":1}"#).await;
        assert_eq!(refusal(wire, 1).await, reason);
    }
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
    let mut phone = Wire::phone("shared-id", &daemon.token, daemon.addr()).await;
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
