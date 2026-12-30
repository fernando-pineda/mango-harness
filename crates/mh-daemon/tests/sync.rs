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

#[tokio::test(flavor = "multi_thread")]
async fn large_chats_and_pr_diffs_send_bounded_snapshots_and_paginate_over_http() {
    use mh_protocol::agents::{
        Agent, AgentAvatar, AgentMessage, AgentMessageSender, DiffLine, FileDiff, Group,
        GroupMessage, GroupSender, Inspector, LineKind, PullRequest, Status,
    };
    use mh_protocol::chat::{Message, Role};
    use mh_protocol::history::{
        SNAPSHOT_AGENT_MESSAGES, SNAPSHOT_CHAT_MESSAGES, SNAPSHOT_GROUP_MESSAGES,
        SNAPSHOT_PR_DIFF_LINES,
    };

    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;
    let hub = daemon.hub();

    for i in 0..140 {
        hub.emit(Event::Chat(mh_protocol::chat::Event::MessageUpserted(
            Message {
                id: format!("cm-{i}"),
                role: if i % 2 == 0 { Role::Owner } else { Role::Chief },
                text: format!("Chief message #{i}"),
                at: i as i64,
                routed: Vec::new(),
                reply_to: None,
                audio: None,
                error: None,
                attachments: Vec::new(),
            },
        )));
    }

    let big_files: Vec<FileDiff> = (0..25)
        .map(|f| FileDiff {
            path: format!("src/mod_{f}.rs"),
            additions: 40,
            deletions: 5,
            lines: (0..40)
                .map(|l| DiffLine {
                    kind: LineKind::Add,
                    old_no: None,
                    new_no: Some(l),
                    text: format!("pub const V_{f}_{l}: usize = {l};"),
                })
                .collect(),
        })
        .collect();
    hub.emit(Event::Agents(mh_protocol::agents::Event::AgentUpserted(
        Box::new(Agent {
            id: "bot-sol".into(),
            name: "Sol".into(),
            folder: "sonata".into(),
            provider: "anthropic".into(),
            model: None,
            effort: None,
            task: "Growth".into(),
            status: Status::Done,
            started_at: 1,
            finished_at: Some(2),
            progress: Some(100),
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: AgentAvatar {
                shape: "flower".into(),
                color: "#b494f0".into(),
                expression: None,
            },
            inspector: Some(Inspector::Pr(PullRequest {
                number: 159,
                title: "Big PR".into(),
                url: "https://example.test/pr/159".into(),
                branch: "fix/big".into(),
                base: "main".into(),
                additions: 1000,
                deletions: 125,
                checks_passed: 1,
                checks_total: 1,
                mergeable: Some(true),
                updated_at: 10,
                files: big_files,
                diff_omitted: false,
            })),
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            archived: false,
            recovered: false,
            messages: (0..90)
                .map(|i| AgentMessage {
                    id: format!("am-{i}"),
                    sender: AgentMessageSender::Agent,
                    text: format!("Agent message #{i}"),
                    at: i as i64,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: None,
                    agent_completion: None,
                    reply_to: None,
                })
                .collect(),
            total_messages: 0,
            has_more_messages: false,
            tool_count: 0,
            thinking_count: 0,
            activity_rev: 0,
            bot: Some(mh_protocol::agents::BotConfig::default()),
        }),
    )));

    hub.emit(Event::Agents(mh_protocol::agents::Event::GroupUpserted(
        Box::new(Group {
            id: "grp-1".into(),
            name: "Growth".into(),
            members: vec!["bot-sol".into()],
            chief: Some("bot-sol".into()),
            rules: String::new(),
            project: None,
            is_bot_group: true,
            notifications: true,
            pinned: false,
            created_at: 1,
            updated_at: 2,
            messages: (0..85)
                .map(|i| GroupMessage {
                    id: format!("gm-{i}"),
                    sender: GroupSender::Chief,
                    text: format!("Group message #{i}"),
                    at: i as i64,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: None,
                    reply_to: None,
                })
                .collect(),
            total_messages: 0,
            has_more_messages: false,
        }),
    )));

    let mut wire = Wire::hello(daemon.endpoint(), None).await;
    let (_, snap) = wire.snapshot().await;
    assert_eq!(snap.chat.messages.len(), SNAPSHOT_CHAT_MESSAGES);
    assert!(snap.chat.has_more_messages);
    assert_eq!(snap.chat.total_messages, 140);

    let sol = snap
        .agents
        .agents
        .iter()
        .find(|a| a.id == "bot-sol")
        .unwrap();
    assert_eq!(sol.messages.len(), SNAPSHOT_AGENT_MESSAGES);
    assert!(sol.has_more_messages);
    assert_eq!(sol.total_messages, 90);
    let Some(Inspector::Pr(pr)) = &sol.inspector else {
        panic!("expected PR inspector");
    };
    assert!(pr.diff_omitted);
    let wire_lines: usize = pr.files.iter().map(|f| f.lines.len()).sum();
    assert!(wire_lines <= SNAPSHOT_PR_DIFF_LINES);

    let grp = snap.agents.groups.iter().find(|g| g.id == "grp-1").unwrap();
    assert_eq!(grp.messages.len(), SNAPSHOT_GROUP_MESSAGES);
    assert!(grp.has_more_messages);
    assert_eq!(grp.total_messages, 85);

    // Fetch older pages & full diff via mh_client HTTP helpers (blocking call on spawn_blocking).
    let ep = daemon.endpoint();
    let oldest_chat = snap.chat.messages[0].id.clone();
    let oldest_agent = sol.messages[0].id.clone();
    let oldest_group = grp.messages[0].id.clone();
    let (chat_page, agent_page, group_page, diff_resp) = tokio::task::spawn_blocking(move || {
        (
            mh_client::fetch_chat_history(&ep, Some(&oldest_chat), Some(50)).unwrap(),
            mh_client::fetch_agent_history(&ep, "bot-sol", Some(&oldest_agent), Some(50)).unwrap(),
            mh_client::fetch_group_history(&ep, "grp-1", Some(&oldest_group), Some(50)).unwrap(),
            mh_client::fetch_agent_diff(&ep, "bot-sol").unwrap(),
        )
    })
    .await
    .unwrap();

    assert_eq!(chat_page.messages.len(), 40);
    assert!(!chat_page.has_more);
    assert_eq!(chat_page.messages[0].id, "cm-0");

    assert_eq!(agent_page.messages.len(), 30);
    assert!(!agent_page.has_more);
    assert_eq!(agent_page.messages[0].id, "am-0");

    assert_eq!(group_page.messages.len(), 25);
    assert!(!group_page.has_more);
    assert_eq!(group_page.messages[0].id, "gm-0");

    assert_eq!(diff_resp.kind, "pr");
    assert_eq!(diff_resp.files.len(), 25);
    let full_lines: usize = diff_resp.files.iter().map(|f| f.lines.len()).sum();
    assert_eq!(full_lines, 25 * 40);

    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_activity_endpoint_serves_deployed_agents_only_and_keeps_bots_empty() {
    use mh_protocol::agents::{Agent, AgentAvatar, BotConfig, Event as AgentEvent, Status};
    use mh_protocol::chat::ActivityKind;
    use mh_protocol::history::{
        AgentActivityResponse, AgentThinkingSegment, AgentToolCall, ToolCallStatus,
    };

    let dir = tempfile::tempdir().unwrap();
    let daemon = boot(dir.path()).await;

    let mut deployed = Agent {
        id: "milo".into(),
        name: "Milo".into(),
        folder: "proj".into(),
        provider: "anthropic".into(),
        model: None,
        effort: None,
        task: "Inspect activity".into(),
        status: Status::Running,
        started_at: 1_000,
        finished_at: None,
        progress: Some(50),
        output: String::new(),
        answer: String::new(),
        approved: false,
        parent: None,
        avatar: AgentAvatar {
            shape: "milo".into(),
            color: "mint".into(),

            expression: None,
        },
        inspector: None,
        profile_id: None,
        group: None,
        activity: None,
        plan: Vec::new(),
        archived: false,
        recovered: false,
        messages: Vec::new(),
        total_messages: 0,
        has_more_messages: false,
        tool_count: 1,
        thinking_count: 1,
        activity_rev: 2,
        bot: None,
    };
    let mut child = deployed.clone();
    child.id = "sub-duna".into();
    child.name = "Duna".into();
    child.parent = Some("milo".into());
    child.tool_count = 0;
    child.thinking_count = 0;
    child.activity_rev = 0;

    let mut bot = deployed.clone();
    bot.id = "bot-sol".into();
    bot.name = "Sol".into();
    bot.bot = Some(BotConfig::default());
    bot.tool_count = 0;
    bot.thinking_count = 0;
    bot.activity_rev = 0;
    deployed.tool_count = 1;

    daemon
        .hub()
        .emit(Event::Agents(AgentEvent::AgentUpserted(Box::new(deployed))));
    daemon
        .hub()
        .emit(Event::Agents(AgentEvent::AgentUpserted(Box::new(child))));
    daemon
        .hub()
        .emit(Event::Agents(AgentEvent::AgentUpserted(Box::new(bot))));

    // Write persisted activity files on disk for both milo and (hypothetically) bot-sol
    let milo_dir = dir.path().join("data").join("sessions").join("milo");
    std::fs::create_dir_all(&milo_dir).unwrap();
    let payload = AgentActivityResponse {
        agent_id: "milo".into(),
        tool_calls: vec![AgentToolCall {
            id: "tc-1".into(),
            kind: ActivityKind::Editing,
            title: "edit_file".into(),
            target: Some("drawer.rs".into()),
            targets: vec!["drawer.rs".into()],
            detail: Some("update drawer".into()),
            output: Some("ok".into()),
            status: ToolCallStatus::Done,
            started_at: 1_100,
            finished_at: Some(1_900),
            after_message: None,
        }],
        thinking: vec![AgentThinkingSegment {
            id: "th-1".into(),
            text: "Checking layout constraints.".into(),
            started_at: 1_050,
            finished_at: Some(1_100),
            active: false,
            after_message: None,
        }],
        subagents_count: 0,
        revision: 2,
    };
    std::fs::write(
        milo_dir.join("activity.json"),
        serde_json::to_vec(&payload).unwrap(),
    )
    .unwrap();

    let bot_dir = dir.path().join("data").join("sessions").join("bot-sol");
    std::fs::create_dir_all(&bot_dir).unwrap();
    std::fs::write(
        bot_dir.join("activity.json"),
        serde_json::to_vec(&payload).unwrap(),
    )
    .unwrap();

    let ep = daemon.endpoint();
    let (milo_act, bot_act, missing_err, traversal_err) = tokio::task::spawn_blocking(move || {
        (
            mh_client::fetch_agent_activity(&ep, "milo").unwrap(),
            mh_client::fetch_agent_activity(&ep, "bot-sol").unwrap(),
            mh_client::fetch_agent_activity(&ep, "does-not-exist").is_err(),
            mh_client::fetch_agent_activity(&ep, "../etc").is_err(),
        )
    })
    .await
    .unwrap();

    assert_eq!(milo_act.agent_id, "milo");
    assert_eq!(milo_act.tool_calls.len(), 1);
    assert_eq!(milo_act.thinking.len(), 1);
    assert_eq!(milo_act.subagents_count, 1);

    // Bots always return empty activity even if a stale file existed
    assert_eq!(bot_act.agent_id, "bot-sol");
    assert!(bot_act.tool_calls.is_empty());
    assert!(bot_act.thinking.is_empty());
    assert_eq!(bot_act.subagents_count, 0);

    assert!(missing_err);
    assert!(traversal_err);

    // Oversized activity.json (> 2 MiB) is safely skipped rather than causing unbounded reads.
    std::fs::write(
        milo_dir.join("activity.json"),
        vec![b'x'; 2 * 1024 * 1024 + 64],
    )
    .unwrap();
    let ep2 = daemon.endpoint();
    let oversized_act =
        tokio::task::spawn_blocking(move || mh_client::fetch_agent_activity(&ep2, "milo").unwrap())
            .await
            .unwrap();
    assert!(oversized_act.tool_calls.is_empty());
    assert!(oversized_act.thinking.is_empty());
    assert_eq!(oversized_act.subagents_count, 1);

    daemon.stop().await.unwrap();
}
