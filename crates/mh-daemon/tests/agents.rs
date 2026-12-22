mod common;

use std::time::Duration;

use common::*;
use mh_protocol::envelope::ClientKind;
use mh_protocol::{
    ClientMsg, Command, Event, ServerMsg, WorkspaceState, agents, connectors, journeys, learning,
    settings,
};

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
async fn only_the_owner_sees_the_login_page_of_a_connector() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let hub = daemon.hub();
    let token = hub.issue_agent_token("nico").unwrap();
    let mut server = mh_fixtures::demo().connectors.servers.remove(0);
    server.id = "vendor".into();
    server.authorization_url = Some("https://vendor.test/authorize?state=secret".into());
    let page = server.authorization_url.clone();
    let upserted = Event::Connectors(connectors::Event::ServerUpserted(server));
    let shown = |state: &WorkspaceState| {
        let mut servers = state.connectors.servers.iter();
        let vendor = servers.find(|server| server.id == "vendor").unwrap();
        vendor.authorization_url.clone()
    };
    hub.emit(upserted.clone());
    for (endpoint, seen) in [
        (endpoint(daemon.addr(), &token), None),
        (daemon.endpoint(), page),
    ] {
        let mut first = Wire::hello(endpoint.clone(), None).await;
        let (seq, mut state) = first.snapshot().await;
        assert_eq!(shown(&state), seen);
        hub.emit(upserted.clone());
        let mut again = Wire::hello(endpoint, Some(seq)).await;
        for wire in [&mut first, &mut again] {
            let event = loop {
                match wire.next().await {
                    Some(ServerMsg::Event { event, .. }) => {
                        if let Event::Connectors(connectors::Event::ServerUpserted(_)) = event {
                            break event;
                        }
                    }
                    other => panic!("expected the event of the connector, got {other:?}"),
                }
            };
            state.apply(&event);
            assert_eq!(shown(&state), seen);
        }
    }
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

#[tokio::test(flavor = "multi_thread")]
async fn a_voice_note_still_being_heard_holds_back_neither_a_stop_nor_the_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let hub = daemon.hub();
    let mut known = mh_fixtures::demo().agents.agents.into_iter();
    let asks = known.find(|agent| agent.gate_id().is_some()).unwrap();
    let (agent, gate) = (asks.id.clone(), asks.gate_id());
    let Some(agents::Inspector::Gate(open)) = &asks.inspector else {
        unreachable!()
    };
    let papers = dir.path().join("data/sessions").join(&agent);
    std::fs::create_dir_all(&papers).unwrap();
    let open = serde_json::json!({ "gate": open }).to_string();
    std::fs::write(papers.join("agent.json"), open).unwrap();
    hub.emit(Event::Agents(agents::Event::AgentUpserted(Box::new(asks))));
    let heard = dir.path().join("heard");
    let launches = || std::fs::read(&heard).map_or(0, |lines| lines.len());
    let listener = settings::ProviderConfig {
        id: "anthropic".into(),
        enabled: true,
        command: format!("/bin/sh -c 'echo >> {}; exec sleep 600'", heard.display()),
        default_model: String::new(),
    };
    hub.emit(Event::Settings(settings::Event::Provider(listener)));
    until("the daemon checks the provider", || launches() == 1).await;

    let mut phone = Wire::hello(daemon.endpoint(), None).await;
    phone.snapshot().await;
    let note = agents::Command::RequestChangesAudio {
        agent: agent.clone(),
        gate,
        mime: "audio/wav".into(),
        data_b64: String::new(),
    };
    phone.command(1, Command::Agents(note)).await;
    until("the note is being heard", || launches() == 2).await;
    let stop = agents::Command::Stop { agent };
    phone.command(2, Command::Agents(stop)).await;
    assert_eq!(answer(&mut phone, 2).await, None);

    drop(hub);
    let stopped = tokio::spawn(daemon.stop());
    let interrupted = refusal(&mut phone, 1).await;
    assert!(
        interrupted.starts_with("the daemon stopped"),
        "{interrupted}"
    );
    let stopped = tokio::time::timeout(Duration::from_secs(5), stopped).await;
    stopped.expect("the daemon stops in time").unwrap().unwrap();
    boot(dir.path()).await.stop().await.unwrap();
}
