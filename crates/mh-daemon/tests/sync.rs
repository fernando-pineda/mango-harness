mod common;

use common::*;
use mh_client::Problem;
use mh_daemon::Daemon;
use mh_protocol::envelope::ClientKind;
use mh_protocol::{ClientMsg, Command, Event, PROTOCOL_VERSION, ServerMsg, settings};
use std::time::Duration;

const BURST: u64 = 200;

#[tokio::test(flavor = "multi_thread")]
async fn every_device_sees_one_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let mut desktop = Device::connect(daemon.endpoint(), ClientKind::Desktop);
    let mut mobile = Device::connect(daemon.endpoint(), ClientKind::Mobile);
    desktop.wait_until("the desktop has settings", |c| {
        c.online() && c.state().settings == mh_store::default_settings()
    });
    mobile.wait_until("the mobile is online", |c| c.online());

    desktop.client.send(add_project("kinal-web"));
    mobile.wait_until("the mobile sees the desktop's project", |c| {
        project_ids(c.state()) == ["kinal-web"]
    });
    mobile.client.send(add_project("shield"));
    for device in [&mut desktop, &mut mobile] {
        device.wait_until("both projects are there", |c| {
            project_ids(c.state()) == ["kinal-web", "shield"]
        });
    }
    assert_eq!(desktop.client.state(), mobile.client.state());
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reconnect_replays_only_what_was_missed() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let mut away = Wire::hello(daemon.endpoint(), None).await;
    let (_, mut state) = away.snapshot().await;
    let mut other = Wire::hello(daemon.endpoint(), None).await;
    other.snapshot().await;
    other.command(1, add_project("first")).await;
    let Some(ServerMsg::Event { seq: seen, event }) = away.next().await else {
        panic!("expected the first project");
    };
    state.apply(&event);
    drop(away);

    for (id, name) in [(2, "second"), (3, "third")] {
        other.command(id, add_project(name)).await;
    }
    let mut last = 0;
    while last < 3 {
        if let Some(ServerMsg::Reply { id, error }) = other.next().await {
            assert_eq!(error, None);
            last = id;
        }
    }

    let mut back = Wire::hello(daemon.endpoint(), Some(seen)).await;
    let mut position = seen;
    for _ in 0..2 {
        let Some(ServerMsg::Event { seq, event }) = back.next().await else {
            panic!("expected a replayed event");
        };
        assert!(seq > position);
        position = seq;
        state.apply(&event);
    }
    assert_eq!(project_ids(&state), ["first", "second", "third"]);
    assert_eq!(state, daemon.hub().snapshot());
    drop((back, other));
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_resumes_across_a_daemon_restart() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let door = Door::to(daemon.addr()).await;
    let mut desktop = Device::connect(endpoint(door.addr, &daemon.token), ClientKind::Desktop);
    desktop.send_and_confirm(settings::Command::UpsertProject(project("before")));
    daemon.stop().await.unwrap();
    desktop.wait_until("the desktop notices", |c| !c.online());
    let queued = settings::Command::UpsertProject(project("while-away"));
    desktop.client.send(Command::Settings(queued.clone()));

    let daemon = boot(dir.path()).await;
    door.lead_to(daemon.addr());
    desktop.wait_until_confirmed(&Event::Settings(queued.event()));
    assert_eq!(
        project_ids(desktop.client.state()),
        ["before", "while-away"]
    );
    assert_eq!(desktop.client.state(), &daemon.hub().snapshot());
    assert!(desktop.client.take_failures().is_empty());
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn every_reply_arrives_after_its_events() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let mut wire = Wire::hello(daemon.endpoint(), None).await;
    let (_, mut state) = wire.snapshot().await;
    for id in 0..BURST {
        wire.command(id, add_project(&format!("p{id}"))).await;
    }
    for id in 0..BURST {
        assert_eq!(wire.reply(&mut state).await, Some(id));
        assert!(project_ids(&state).contains(&format!("p{id}").as_str()));
    }
    drop(wire);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_answers_every_command_it_ran() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let mut wire = Wire::hello(daemon.endpoint(), None).await;
    let (_, mut state) = wire.snapshot().await;
    for id in 0..BURST {
        wire.command(id, add_project(&format!("p{id}"))).await;
    }
    let mut answered = 0;
    let stopped = tokio::spawn(daemon.stop());
    while let Some(id) = wire.reply(&mut state).await {
        assert_eq!(id, answered);
        answered += 1;
    }
    stopped.await.unwrap().unwrap();

    let daemon = boot(dir.path()).await;
    let stored = daemon.hub().snapshot();
    assert_eq!(project_ids(&stored).len() as u64, answered);
    assert_same_after_restart(stored, &state);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn commands_outlive_their_connection() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let mut wire = Wire::hello(daemon.endpoint(), None).await;
    for id in 0..BURST {
        wire.command(id, add_project(&format!("p{id}"))).await;
    }
    wire.close().await;
    let mut desktop = Device::connect(daemon.endpoint(), ClientKind::Desktop);
    desktop.wait_until("every command ran", |c| {
        project_ids(c.state()).len() as u64 == BURST
    });
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_sent_again_runs_once() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let remove = |id: &str| Command::Settings(settings::Command::RemoveProject { id: id.into() });
    let mut wire = Wire::hello_as("phone", daemon.endpoint(), None).await;
    wire.snapshot().await;
    wire.command(1, add_project("kinal-web")).await;
    wire.command(2, remove("shield")).await;
    wire.command(3, remove("kinal-web")).await;
    let mut replies = Vec::new();
    while replies.len() < 3 {
        if let Some(ServerMsg::Reply { id, error }) = wire.next().await {
            replies.push((id, error));
        }
    }
    let rejected = Some("that project does not exist".to_string());
    assert_eq!(replies, [(1, None), (2, rejected.clone()), (3, None)]);
    drop(wire);
    daemon.stop().await.unwrap();

    let daemon = boot(dir.path()).await;
    let mut again = Wire::hello_as("phone", daemon.endpoint(), None).await;
    again.snapshot().await;
    again.command(1, add_project("kinal-web")).await;
    again.command(2, remove("shield")).await;
    assert_eq!(
        again.next().await,
        Some(ServerMsg::Reply { id: 1, error: None })
    );
    let error = rejected;
    assert_eq!(again.next().await, Some(ServerMsg::Reply { id: 2, error }));
    assert!(daemon.hub().snapshot().settings.projects.is_empty());
    drop(again);
    daemon.stop().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_silent_client_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let mut wire = Wire::hello(daemon.endpoint(), None).await;
    wire.snapshot().await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    wire.until_dropped().await;
    daemon.stop().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_slow_upload_is_not_silence() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let mut wire = Wire::hello(daemon.endpoint(), None).await;
    let (_, mut state) = wire.snapshot().await;
    let mut long = project("kinal-web");
    long.instructions = "x".repeat(500);
    let command = Command::Settings(settings::Command::UpsertProject(long));
    let upload = ClientMsg::Command { id: 1, command };
    wire.send_slowly(&upload, 12, Duration::from_secs(9)).await;
    assert_eq!(wire.reply(&mut state).await, Some(1));
    assert_eq!(project_ids(&state), ["kinal-web"]);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rejected_command_comes_back_to_its_sender() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let mut desktop = Device::connect(daemon.endpoint(), ClientKind::Desktop);
    desktop.wait_until("the desktop is online", |c| c.online());
    let command = Command::Settings(settings::Command::RemoveProject { id: "ghost".into() });
    for (language, reason) in [
        ("en", "that project does not exist"),
        ("es", "no existe ese proyecto"),
    ] {
        let mut general = desktop.client.state().settings.general.clone();
        general.language = language.into();
        desktop.send_and_confirm(settings::Command::SetGeneral(general));
        desktop.client.send(command.clone());
        let mut failures = Vec::new();
        while failures.is_empty() {
            let seen = desktop.client.revision();
            desktop.wait_until("something changes", |c| c.revision() > seen);
            failures = desktop.client.take_failures();
        }
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].command, command);
        assert_eq!(failures[0].problem, Problem::Refused(reason.into()));
    }
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn only_matching_clients_sync() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let next = PROTOCOL_VERSION + 1;
    for (client, protocol, build, syncs) in [
        (ClientKind::Desktop, PROTOCOL_VERSION, BUILD, true),
        (ClientKind::Desktop, PROTOCOL_VERSION, "old-build", false),
        (ClientKind::Cli, PROTOCOL_VERSION, "old-build", true),
        (ClientKind::Cli, next, BUILD, false),
        (ClientKind::Mobile, PROTOCOL_VERSION, "old-build", true),
        (ClientKind::Mobile, next, BUILD, false),
    ] {
        let mut wire = Wire::open(daemon.endpoint()).await;
        let label = format!("{client:?} protocol {protocol} build {build}");
        wire.send(&ClientMsg::Hello {
            protocol,
            build: build.into(),
            client,
            client_id: label.clone(),
            last_seq: None,
        })
        .await;
        let answer = wire.next().await;
        if syncs {
            assert!(matches!(answer, Some(ServerMsg::Welcome { .. })), "{label}");
            wire.snapshot().await;
        } else {
            let build = BUILD.into();
            assert_eq!(answer, Some(ServerMsg::UpdateRequired { build }), "{label}");
            assert_eq!(wire.next().await, None, "{label}");
        }
    }
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn detach_preserves_persisted_agent_tokens_across_daemon_restart() {
    let dir = tempfile::tempdir().unwrap();
    let daemon1 = boot(dir.path()).await;
    let chief_token = daemon1.hub().issue_agent_token("chief").unwrap();
    daemon1.detach().await.unwrap();

    let daemon2 = boot(dir.path()).await;
    let mut endpoint = daemon2.endpoint();
    endpoint.token = chief_token;
    let mut wire = Wire::open(endpoint).await;
    wire.send(&ClientMsg::Hello {
        protocol: PROTOCOL_VERSION,
        build: "older-cli-build".into(),
        client: ClientKind::Cli,
        client_id: "mh-agent-test".into(),
        last_seq: None,
    })
    .await;
    assert!(matches!(wire.next().await, Some(ServerMsg::Welcome { .. })));
    wire.snapshot().await;
    daemon2.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newer_phone_is_answered_not_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let mut wire = Wire::hello(daemon.endpoint(), None).await;
    wire.snapshot().await;
    for unknown in [
        r#"{"type":"command","id":1,"command":{"domain":"settings","command":{"type":"set_mood","data":7}}}"#,
        r#"{"type":"command","id":2,"command":{"domain":"weather","command":{"type":"rain"}}}"#,
        r#"{"type":"request_song","id":3}"#,
    ] {
        wire.send_text(unknown).await;
    }
    wire.send_text(r#"{"type":"wave"}"#).await;
    wire.send_text("[]").await;
    wire.command(4, add_project("kinal-web")).await;
    for expected in 1..=3 {
        match wire.next().await {
            Some(ServerMsg::Reply { id, error }) => {
                assert_eq!(id, expected);
                assert!(error.is_some());
            }
            other => panic!("expected a reply, got {other:?}"),
        }
    }
    assert!(matches!(wire.next().await, Some(ServerMsg::Event { .. })));
    assert_eq!(
        wire.next().await,
        Some(ServerMsg::Reply { id: 4, error: None })
    );
    wire.send_text("{").await;
    assert_eq!(wire.next().await, None);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_phone_keeps_the_fields_it_does_not_know() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let mut wire = Wire::hello(daemon.endpoint(), None).await;
    let (_, mut state) = wire.snapshot().await;
    let mut expected = state.settings.clone();
    wire.command(1, add_project("kinal-web")).await;
    for (id, kind, data) in [
        (2, "upsert_project", r#"{"id":"kinal-web","name":"Kinal"}"#),
        (3, "set_chief", r#"{"self_learning":{"enabled":false}}"#),
        (4, "set_chief", r#"{"name":"Tony"}"#),
    ] {
        wire.send_text(&format!(
            r#"{{"type":"command","id":{id},"command":{{"domain":"settings","command":{{"type":"{kind}","data":{data}}}}}}}"#
        ))
        .await;
    }
    for id in 1..=4 {
        assert_eq!(wire.reply(&mut state).await, Some(id));
    }
    expected.projects = vec![settings::Project {
        name: "Kinal".into(),
        ..project("kinal-web")
    }];
    expected.chief.name = "Tony".into();
    expected.chief.self_learning.enabled = false;
    assert_eq!(state.settings, expected);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_device_token_opens_the_api() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let addr = daemon.addr();
    let socket = format!("ws://{addr}/v1/ws");

    assert_eq!(upgrade_status(&socket, None).await, 401);
    assert_eq!(upgrade_status(&socket, Some("wrong")).await, 401);
    assert_eq!(upgrade_status(&format!("{socket}?token="), None).await, 401);
    assert_eq!(upgrade_status(&socket, Some(&daemon.token)).await, 101);
    assert_eq!(
        upgrade_status(&daemon.endpoint().ws("/v1/ws"), None).await,
        101
    );

    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn one_daemon_owns_the_data() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    assert!(Daemon::start(config(dir.path())).await.is_err());
    daemon.stop().await.unwrap();
    boot(dir.path()).await.stop().await.unwrap();
}
