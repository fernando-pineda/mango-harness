mod support;

use std::path::Path;
use std::time::Duration;

use mh_core::Hub;
use mh_protocol::Event as AnyEvent;
use mh_protocol::agents::{
    Agent, AgentMessageSender, BotInput, Command, Event as AgentEvent, Status,
};
use mh_protocol::chat::{ActivityKind, ChiefActivity, Event as ChatEvent, Role};
use mh_runtime::Options;
use rusqlite::Connection;
use serde_json::{Value, json};
use support::{World, options};

fn init_opencode_db(path: &Path) -> Connection {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
        CREATE TABLE session_v2 (
            id TEXT PRIMARY KEY,
            parent_id TEXT,
            title TEXT,
            time_created INTEGER NOT NULL,
            time_updated INTEGER NOT NULL,
            time_busy INTEGER,
            time_idle INTEGER,
            idle_outcome TEXT
        );
        CREATE TABLE session_message (
            id TEXT PRIMARY KEY,
            session_id TEXT NOT NULL,
            type TEXT NOT NULL,
            seq INTEGER NOT NULL,
            time_created INTEGER NOT NULL,
            time_updated INTEGER NOT NULL,
            data TEXT NOT NULL
        );
        CREATE TABLE session_part (
            message_id TEXT NOT NULL,
            session_id TEXT NOT NULL,
            ordinal INTEGER NOT NULL,
            type TEXT NOT NULL,
            call_id TEXT,
            time_created INTEGER NOT NULL,
            time_updated INTEGER NOT NULL,
            data TEXT NOT NULL,
            PRIMARY KEY (message_id, ordinal)
        );
        CREATE TABLE automation (
            id TEXT PRIMARY KEY,
            session_id TEXT,
            status TEXT NOT NULL DEFAULT 'active'
        );",
    )
    .unwrap();
    conn
}

#[allow(clippy::too_many_arguments)]
fn upsert_session(
    conn: &Connection,
    id: &str,
    parent_id: Option<&str>,
    title: Option<&str>,
    time_created: i64,
    time_busy: Option<i64>,
    time_idle: Option<i64>,
    outcome: Option<&str>,
) {
    conn.execute(
        "INSERT OR REPLACE INTO session_v2 (id, parent_id, title, time_created, time_updated, time_busy, time_idle, idle_outcome)
         VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7)",
        rusqlite::params![id, parent_id, title, time_created, time_busy, time_idle, outcome],
    )
    .unwrap();
}

fn insert_msg(conn: &Connection, id: &str, session_id: &str, kind: &str, seq: i64, data: Value) {
    conn.execute(
        "INSERT INTO session_message (id, session_id, type, seq, time_created, time_updated, data)
         VALUES (?1, ?2, ?3, ?4, 1000, 1000, ?5)",
        rusqlite::params![id, session_id, kind, seq, data.to_string()],
    )
    .unwrap();
}

fn insert_part(
    conn: &Connection,
    message_id: &str,
    session_id: &str,
    ordinal: i64,
    kind: &str,
    data: Value,
) {
    conn.execute(
        "INSERT INTO session_part (message_id, session_id, ordinal, type, call_id, time_created, time_updated, data)
         VALUES (?1, ?2, ?3, ?4, NULL, 1000, 1000, ?5)",
        rusqlite::params![message_id, session_id, ordinal, kind, data.to_string()],
    )
    .unwrap();
}

fn enable_opencode(state: &mut mh_protocol::WorkspaceState) {
    state.settings.chief.provider = "opencode".to_owned();
    for provider in &mut state.settings.providers {
        if provider.id == "opencode" {
            provider.enabled = true;
        }
    }
}

async fn child(world: &World, parent_id: &str, status: Status) -> Agent {
    world
        .until("child subagent status", |state| {
            state
                .agents
                .subagents(parent_id)
                .find(|c| c.status == status)
                .cloned()
        })
        .await
}

#[tokio::test]
async fn opencode_background_subagent_stays_running_and_spontaneous_acp_turn_delivers_reply() {
    let db_dir = tempfile::tempdir().unwrap();
    let db_path = db_dir.path().join("opencode.db");
    let conn = init_opencode_db(&db_path);

    let opts = Options {
        opencode_db: Some(db_path.clone()),
        opencode_poll: Duration::from_millis(25),
        follow_up_wait: Duration::from_millis(80),
        ..options()
    };
    let world = World::with("resume", opts, enable_opencode).await;

    let task = "!oc_spawn tooluse_mac ses_c1 Full campaign test on Mac
!say Launched background subagent.
!answer
!until act
!oc_child_act ses_c1 xcodebuild test
!until done
!oc_child_done ses_c1 completed
!until wake
!oc_spontaneous msg_spont_1 La partida completa pasó.
!until never";
    let agent = world.dispatch(task).await;

    // Parent launch turn ends, but background subagent MUST stay Running (not Done in 0-5s).
    let parent_done = world.agent(&agent.id, Status::Done).await;
    assert_eq!(parent_done.answer, "Launched background subagent.");

    // Verify initialize advertised opencode/child-session-updates capability.
    let inits = world.requests("initialize");
    assert!(
        inits.iter().any(|req| {
            req["clientCapabilities"]["_meta"]["opencode/child-session-updates"] == true
        }),
        "missing opencode/child-session-updates client capability in {inits:?}"
    );

    let running_child = child(&world, &agent.id, Status::Running).await;
    assert!(
        running_child.task.contains("Full campaign test on Mac"),
        "unexpected child task: {}",
        running_child.task
    );
    assert_eq!(world.state().agents.subagents(&agent.id).count(), 1);

    // Child streams live activity while parent rests.
    world.reach("act");
    world
        .until("child live activity", |state| {
            state
                .agents
                .subagents(&agent.id)
                .find(|c| {
                    c.activity
                        == Some(ChiefActivity {
                            kind: ActivityKind::Running,
                            target: Some("xcodebuild".to_owned()),
                        })
                })
                .map(|_| ())
        })
        .await;

    // Child finishes -> transitions from Running to Done.
    world.reach("done");
    let done_child = child(&world, &agent.id, Status::Done).await;
    assert_eq!(done_child.id, running_child.id);

    // Now the parent starts a spontaneous ACP turn (no _claude/sdkMessage).
    let mut events = world.hub.subscribe();
    let session_id = world.record(&agent.id)["session"]
        .as_str()
        .unwrap()
        .to_owned();
    upsert_session(
        &conn,
        &session_id,
        None,
        None,
        1000,
        Some(200),
        Some(100),
        None,
    );
    world.reach("wake");

    // Parent must appear Running while the spontaneous turn runs.
    world
        .until("parent active during spontaneous turn", |state| {
            state
                .agents
                .agents
                .iter()
                .find(|a| a.id == agent.id && a.status == Status::Running)
                .map(|_| ())
        })
        .await;

    // Also mirror the exact same assistant message into opencode.db and mark idle ->
    // spontaneous turn completes cleanly and DB observer must NOT duplicate it!
    insert_msg(
        &conn,
        "msg_syn_1",
        &session_id,
        "synthetic",
        10,
        json!({"metadata": {"source": "subagent"}, "text": "<background-result>ok</background-result>"}),
    );
    insert_msg(
        &conn,
        "msg_spont_1",
        &session_id,
        "assistant",
        11,
        json!({"time": {"completed": 250}}),
    );
    insert_part(
        &conn,
        "msg_spont_1",
        &session_id,
        0,
        "text",
        json!({"type": "text", "text": "La partida completa pasó."}),
    );
    insert_msg(
        &conn,
        "msg_idle_1",
        &session_id,
        "idle",
        12,
        json!({"outcome": "succeeded"}),
    );
    upsert_session(
        &conn,
        &session_id,
        None,
        None,
        1000,
        Some(200),
        Some(300),
        Some("succeeded"),
    );

    world
        .until("spontaneous reply delivered", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == agent.id)?;
            (a.status == Status::Done && a.answer == "La partida completa pasó.").then_some(())
        })
        .await;

    // Wait a couple poll ticks to prove zero duplicates from opencode.db.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let final_agent = world
        .state()
        .agents
        .agents
        .into_iter()
        .find(|a| a.id == agent.id)
        .unwrap();
    let reply_count = final_agent
        .messages
        .iter()
        .filter(|m| {
            m.sender == AgentMessageSender::Agent && m.text.contains("La partida completa pasó.")
        })
        .count();
    assert_eq!(
        reply_count, 1,
        "expected 1 reply, got {:?}",
        final_agent.messages
    );
    assert!(
        final_agent
            .messages
            .iter()
            .all(|m| !m.text.contains("<background-result>")),
        "internal <background-result> leaked into messages: {:?}",
        final_agent.messages
    );
    assert!(
        world
            .transcript(&agent.id)
            .iter()
            .any(|l| l == "La partida completa pasó."),
        "missing from transcript: {:?}",
        world.transcript(&agent.id)
    );
    // Confirm an AgentMessageUpserted event was emitted for the spontaneous turn.
    let mut saw_msg_event = false;
    while let Ok(ev) = events.try_recv() {
        if let AnyEvent::Agents(AgentEvent::AgentMessageUpserted {
            agent: aid,
            message,
        }) = &ev.1
            && *aid == agent.id
            && message.sender == AgentMessageSender::Agent
            && message.text.contains("La partida completa pasó.")
        {
            saw_msg_event = true;
        }
    }
    assert!(
        saw_msg_event,
        "expected AgentMessageUpserted for spontaneous reply"
    );
}

#[tokio::test]
async fn opencode_automation_self_initiated_turns_appear_in_order_after_idle_stop() {
    let db_dir = tempfile::tempdir().unwrap();
    let db_path = db_dir.path().join("opencode.db");
    let conn = init_opencode_db(&db_path);

    let opts = Options {
        opencode_db: Some(db_path.clone()),
        opencode_poll: Duration::from_millis(25),
        idle_stop: Duration::from_millis(40),
        ..options()
    };
    let world = World::with("resume", opts, enable_opencode).await;

    world
        .agents(Command::UpsertBot(Box::new(BotInput {
            id: None,
            name: "DeadDrop".to_owned(),
            folder: "shield".to_owned(),
            provider: "opencode".to_owned(),
            model: None,
            effort: None,
            role: "QA".to_owned(),
            instructions: String::new(),
            shape: String::new(),
            color: String::new(),
            expression: String::new(),
            soul: String::new(),
            notifications: true,
            paused: Some(false),
            ..Default::default()
        })))
        .await
        .unwrap();
    let bot = world
        .state()
        .agents
        .bots()
        .find(|b| b.name == "DeadDrop")
        .unwrap()
        .clone();

    world
        .agents(Command::SendMessage {
            agent: bot.id.clone(),
            text: "!say Initial reply.".to_owned(),
            attachments: Vec::new(),
            reply_to: None,
        })
        .await
        .unwrap();
    world
        .until("bot initial reply", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == bot.id)?;
            (a.status == Status::Done && a.answer == "Initial reply.").then_some(())
        })
        .await;

    // Wait past idle_stop so the ACP process is dropped (simulating no active ACP stream).
    tokio::time::sleep(Duration::from_millis(80)).await;
    let session_id = world.record(&bot.id)["session"]
        .as_str()
        .unwrap()
        .to_owned();

    // Seed the initial owner turn + an IN-PROGRESS automation turn into opencode.db.
    upsert_session(
        &conn,
        &session_id,
        None,
        None,
        1000,
        Some(500),
        Some(100),
        None,
    );
    insert_msg(
        &conn,
        "m_u1",
        &session_id,
        "user",
        1,
        json!({"text": "start"}),
    );
    insert_msg(
        &conn,
        "m_a1",
        &session_id,
        "assistant",
        2,
        json!({"time": {"completed": 100}}),
    );
    insert_part(
        &conn,
        "m_a1",
        &session_id,
        0,
        "text",
        json!({"type": "text", "text": "Initial reply."}),
    );
    insert_msg(
        &conn,
        "m_i1",
        &session_id,
        "idle",
        3,
        json!({"outcome": "succeeded"}),
    );
    insert_msg(
        &conn,
        "m_s1",
        &session_id,
        "synthetic",
        4,
        json!({"metadata": {"source": "automation"}, "text": "INTERNAL AUTOMATION PROMPT 1"}),
    );
    insert_msg(
        &conn,
        "m_a2",
        &session_id,
        "assistant",
        5,
        json!({"time": {"created": 500}}),
    );
    insert_part(
        &conn,
        "m_a2",
        &session_id,
        0,
        "tool",
        json!({"type": "tool", "name": "bash", "state": {"input": {"command": "git status"}}}),
    );

    // Bot must flip to Running with live activity while the automation executes.
    world
        .until("bot running during automation", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == bot.id)?;
            (a.status == Status::Running
                && a.activity
                    == Some(ChiefActivity {
                        kind: ActivityKind::Running,
                        target: Some("git status".to_owned()),
                    }))
            .then_some(())
        })
        .await;

    // Subscribe right before completion to verify the exact notification event sequence.
    let mut events = world.hub.subscribe();

    // Complete turn 1 (without intervening idle) + turn 2 (with idle), reproducing Dead Drop's exact DB pattern!
    conn.execute(
        "UPDATE session_message SET data = ?1 WHERE id = 'm_a2'",
        [json!({"time": {"created": 500, "completed": 600}}).to_string()],
    )
    .unwrap();
    insert_part(
        &conn,
        "m_a2",
        &session_id,
        1,
        "text",
        json!({"type": "text", "text": "La partida completa pasó."}),
    );
    insert_msg(
        &conn,
        "m_s2",
        &session_id,
        "synthetic",
        6,
        json!({"metadata": {"source": "automation"}, "text": "INTERNAL AUTOMATION PROMPT 2"}),
    );
    insert_msg(
        &conn,
        "m_a3",
        &session_id,
        "assistant",
        7,
        json!({"time": {"completed": 700}}),
    );
    insert_part(
        &conn,
        "m_a3",
        &session_id,
        0,
        "text",
        json!({"type": "text", "text": "Primer tramo superado."}),
    );
    insert_msg(
        &conn,
        "m_i2",
        &session_id,
        "idle",
        8,
        json!({"outcome": "succeeded"}),
    );
    upsert_session(
        &conn,
        &session_id,
        None,
        None,
        1000,
        Some(500),
        Some(800),
        Some("succeeded"),
    );

    world
        .until("both automation replies delivered", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == bot.id)?;
            (a.status == Status::Done && a.answer == "Primer tramo superado.").then_some(())
        })
        .await;

    tokio::time::sleep(Duration::from_millis(80)).await;
    let final_bot = world
        .state()
        .agents
        .agents
        .into_iter()
        .find(|a| a.id == bot.id)
        .unwrap();
    let agent_texts: Vec<&str> = final_bot
        .messages
        .iter()
        .filter(|m| m.sender == AgentMessageSender::Agent)
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(
        agent_texts,
        vec![
            "Initial reply.",
            "La partida completa pasó.",
            "Primer tramo superado.",
        ]
    );
    // Internal prompts must NEVER appear as owner messages!
    assert!(
        final_bot
            .messages
            .iter()
            .all(|m| { !m.text.contains("INTERNAL AUTOMATION PROMPT") }),
        "internal automation prompt leaked: {:?}",
        final_bot.messages
    );
    assert_eq!(
        world.transcript(&bot.id),
        vec![
            "!say Initial reply.",
            "Initial reply.",
            "La partida completa pasó.",
            "Primer tramo superado.",
        ]
    );

    // Verify notification events (AgentMessageUpserted + settled AgentUpserted) for both turns.
    let mut upserted_msgs = Vec::new();
    let mut settled_count = 0usize;
    while let Ok(ev) = events.try_recv() {
        match &ev.1 {
            AnyEvent::Agents(AgentEvent::AgentMessageUpserted {
                agent: aid,
                message,
            }) if *aid == bot.id && message.sender == AgentMessageSender::Agent => {
                upserted_msgs.push(message.text.clone());
            }
            AnyEvent::Agents(AgentEvent::AgentUpserted(a))
                if a.id == bot.id && a.status == Status::Done =>
            {
                settled_count += 1;
            }
            _ => {}
        }
    }
    assert_eq!(
        upserted_msgs,
        vec!["La partida completa pasó.", "Primer tramo superado."]
    );
    assert!(
        settled_count >= 2,
        "expected 2 settled upserts, got {settled_count}"
    );
}

#[tokio::test]
async fn opencode_chief_self_initiated_turn_shows_busy_delivers_reply_and_hides_synthetic_prompt() {
    let db_dir = tempfile::tempdir().unwrap();
    let db_path = db_dir.path().join("opencode.db");
    let conn = init_opencode_db(&db_path);

    let opts = Options {
        opencode_db: Some(db_path.clone()),
        opencode_poll: Duration::from_millis(25),
        ..options()
    };
    let world = World::with("resume", opts, enable_opencode).await;

    world.send("!say Ready.").await;
    world
        .until("chief initial reply", |state| {
            (!state.chat.chief_busy
                && state
                    .chat
                    .messages
                    .last()
                    .is_some_and(|m| m.role == Role::Chief && m.text == "Ready."))
            .then_some(())
        })
        .await;

    let session_id = world.record("chief")["session"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut events = world.hub.subscribe();

    // Start self-initiated Chief automation turn.
    upsert_session(
        &conn,
        &session_id,
        None,
        None,
        1000,
        Some(300),
        Some(100),
        None,
    );
    insert_msg(
        &conn,
        "cm_s1",
        &session_id,
        "synthetic",
        10,
        json!({"metadata": {"source": "automation"}, "text": "INTERNAL CHIEF CRON"}),
    );
    insert_msg(
        &conn,
        "cm_a1",
        &session_id,
        "assistant",
        11,
        json!({"time": {"created": 300}}),
    );
    insert_part(
        &conn,
        "cm_a1",
        &session_id,
        0,
        "reasoning",
        json!({"type": "reasoning", "text": "checking"}),
    );

    world
        .until("chief busy during automation", |state| {
            state.chat.chief_busy.then_some(())
        })
        .await;

    // Finish Chief automation turn.
    conn.execute(
        "UPDATE session_message SET data = ?1 WHERE id = 'cm_a1'",
        [json!({"time": {"created": 300, "completed": 400}}).to_string()],
    )
    .unwrap();
    insert_part(
        &conn,
        "cm_a1",
        &session_id,
        1,
        "text",
        json!({"type": "text", "text": "Resumen automático listo."}),
    );
    insert_msg(
        &conn,
        "cm_i1",
        &session_id,
        "idle",
        12,
        json!({"outcome": "succeeded"}),
    );
    upsert_session(
        &conn,
        &session_id,
        None,
        None,
        1000,
        Some(300),
        Some(500),
        Some("succeeded"),
    );

    world
        .until("chief automation reply", |state| {
            (!state.chat.chief_busy
                && state.chat.messages.last().is_some_and(|m| {
                    m.role == Role::Chief && m.text == "Resumen automático listo."
                }))
            .then_some(())
        })
        .await;

    let msgs = world.state().chat.messages;
    assert!(
        msgs.iter().all(|m| !m.text.contains("INTERNAL CHIEF CRON")),
        "synthetic prompt leaked into Chief chat: {msgs:?}"
    );
    // Verify MessageUpserted emitted twice (live + settled) so mh-push Watch fires Notice::Reply.
    let mut chief_upserts = 0usize;
    while let Ok(ev) = events.try_recv() {
        if let AnyEvent::Chat(ChatEvent::MessageUpserted(m)) = &ev.1
            && m.role == Role::Chief
            && m.text == "Resumen automático listo."
        {
            chief_upserts += 1;
        }
    }
    assert_eq!(chief_upserts, 2);
}

#[tokio::test]
async fn opencode_restart_resumes_worker_with_active_automation_and_running_child() {
    let db_dir = tempfile::tempdir().unwrap();
    let db_path = db_dir.path().join("opencode.db");
    let conn = init_opencode_db(&db_path);

    let opts = Options {
        opencode_db: Some(db_path.clone()),
        opencode_poll: Duration::from_millis(25),
        idle_stop: Duration::from_millis(40),
        ..options()
    };
    let world = World::with("resume", opts, enable_opencode).await;
    let agent = world.dispatch("!say Setup done.").await;
    world.agent(&agent.id, Status::Done).await;

    let session_id = world.record(&agent.id)["session"]
        .as_str()
        .unwrap()
        .to_owned();
    upsert_session(
        &conn,
        &session_id,
        None,
        None,
        1000,
        Some(100),
        Some(200),
        Some("succeeded"),
    );
    upsert_session(
        &conn,
        "ses_bg_child",
        Some(&session_id),
        Some("Close-ups chapters 5 and 6"),
        2000,
        Some(300),
        None,
        None,
    );
    conn.execute(
        "INSERT INTO automation (id, session_id, status) VALUES ('aut_1', ?1, 'active')",
        [&session_id],
    )
    .unwrap();

    // Restart daemon while parent is Status::Done.
    let world = world.restart(|_| {}).await;

    // Resumed worker must observe the running child from opencode.db.
    let running = child(&world, &agent.id, Status::Running).await;
    assert_eq!(running.task, "Close-ups chapters 5 and 6");

    // Child finishes and automation emits a reply.
    upsert_session(
        &conn,
        "ses_bg_child",
        Some(&session_id),
        Some("Close-ups chapters 5 and 6"),
        2000,
        Some(300),
        Some(400),
        Some("succeeded"),
    );
    insert_msg(
        &conn,
        "m_r_s1",
        &session_id,
        "synthetic",
        20,
        json!({"metadata": {"source": "automation"}, "text": "post-restart check"}),
    );
    insert_msg(
        &conn,
        "m_r_a1",
        &session_id,
        "assistant",
        21,
        json!({"time": {"completed": 450}}),
    );
    insert_part(
        &conn,
        "m_r_a1",
        &session_id,
        0,
        "text",
        json!({"type": "text", "text": "Post-restart automation delivered."}),
    );
    insert_msg(
        &conn,
        "m_r_i1",
        &session_id,
        "idle",
        22,
        json!({"outcome": "succeeded"}),
    );

    child(&world, &agent.id, Status::Done).await;
    world
        .until("post-restart automation reply", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == agent.id)?;
            (a.status == Status::Done && a.answer == "Post-restart automation delivered.")
                .then_some(())
        })
        .await;
}

#[tokio::test]
async fn opencode_upgrade_baseline_never_replays_old_history_or_old_done_children() {
    let db_dir = tempfile::tempdir().unwrap();
    let db_path = db_dir.path().join("opencode.db");
    let conn = init_opencode_db(&db_path);

    let opts = Options {
        opencode_db: Some(db_path.clone()),
        opencode_poll: Duration::from_millis(25),
        idle_stop: Duration::from_millis(40),
        ..options()
    };
    let world = World::with("resume", opts, enable_opencode).await;
    let agent = world.dispatch("!say Ready.").await;
    world.agent(&agent.id, Status::Done).await;

    let session_id = world.record(&agent.id)["session"]
        .as_str()
        .unwrap()
        .to_owned();
    let session_file = world
        .data()
        .join("sessions")
        .join(&agent.id)
        .join("session.json");

    // Simulate pre-upgrade session.json (no opencode_last_seq / opencode_observed_since_ms)
    // and historical synthetic turns + old finished children already in opencode.db
    // after the old runtime stops and before the upgraded runtime boots.
    let world = world
        .restart(|_| {
            upsert_session(
                &conn,
                &session_id,
                None,
                None,
                1000,
                Some(100),
                Some(200),
                Some("succeeded"),
            );
            upsert_session(
                &conn,
                "ses_old_done_child",
                Some(&session_id),
                Some("Old historical subagent"),
                1000,
                Some(100),
                Some(150),
                Some("succeeded"),
            );
            insert_msg(
                &conn,
                "m_old_s",
                &session_id,
                "synthetic",
                50,
                json!({"metadata": {"source": "automation"}}),
            );
            insert_msg(
                &conn,
                "m_old_a",
                &session_id,
                "assistant",
                51,
                json!({"time": {"completed": 190}}),
            );
            insert_part(
                &conn,
                "m_old_a",
                &session_id,
                0,
                "text",
                json!({"type": "text", "text": "OLD HISTORICAL TURN"}),
            );
            insert_msg(
                &conn,
                "m_old_i",
                &session_id,
                "idle",
                52,
                json!({"outcome": "succeeded"}),
            );
            conn.execute(
                "INSERT INTO automation (id, session_id, status) VALUES ('aut_hist', ?1, 'active')",
                [&session_id],
            )
            .unwrap();

            let mut rec: Value =
                serde_json::from_slice(&std::fs::read(&session_file).unwrap()).unwrap();
            rec.as_object_mut().unwrap().remove("opencode_last_seq");
            rec.as_object_mut()
                .unwrap()
                .remove("opencode_observed_since_ms");
            std::fs::write(&session_file, serde_json::to_vec_pretty(&rec).unwrap()).unwrap();
        })
        .await;

    // Wait a few poll ticks to establish baseline.
    tokio::time::sleep(Duration::from_millis(120)).await;
    let state = world.state();
    assert_eq!(state.agents.subagents(&agent.id).count(), 0);
    let current = state
        .agents
        .agents
        .iter()
        .find(|a| a.id == agent.id)
        .unwrap();
    assert!(
        current
            .messages
            .iter()
            .all(|m| !m.text.contains("OLD HISTORICAL TURN")),
        "historical turn was replayed: {:?}",
        current.messages
    );

    // Now a brand-new automation turn fires after upgrade -> MUST be delivered!
    insert_msg(
        &conn,
        "m_new_s",
        &session_id,
        "synthetic",
        53,
        json!({"metadata": {"source": "automation"}}),
    );
    insert_msg(
        &conn,
        "m_new_a",
        &session_id,
        "assistant",
        54,
        json!({"time": {"completed": 900}}),
    );
    insert_part(
        &conn,
        "m_new_a",
        &session_id,
        0,
        "text",
        json!({"type": "text", "text": "Brand new post-upgrade turn."}),
    );
    insert_msg(
        &conn,
        "m_new_i",
        &session_id,
        "idle",
        55,
        json!({"outcome": "succeeded"}),
    );

    world
        .until("new post-upgrade turn delivered", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == agent.id)?;
            (a.answer == "Brand new post-upgrade turn.").then_some(())
        })
        .await;
}

#[tokio::test]
async fn opencode_idle_compaction_keeps_session_alive_for_active_automation_and_identical_replies()
{
    let db_dir = tempfile::tempdir().unwrap();
    let db_path = db_dir.path().join("opencode.db");
    let conn = init_opencode_db(&db_path);

    let opts = Options {
        opencode_db: Some(db_path.clone()),
        opencode_poll: Duration::from_millis(25),
        idle_stop: Duration::from_millis(30),
        compact_after: Duration::from_millis(40),
        compact_min_messages: 2,
        ..options()
    };
    let world = World::with("resume", opts, enable_opencode).await;
    let agent = world.dispatch("!say Initial check.").await;
    world.agent(&agent.id, Status::Done).await;

    let session_id = world.record(&agent.id)["session"]
        .as_str()
        .unwrap()
        .to_owned();
    upsert_session(
        &conn,
        &session_id,
        None,
        None,
        1000,
        Some(100),
        Some(200),
        Some("succeeded"),
    );
    conn.execute(
        "INSERT INTO automation (id, session_id, status) VALUES ('aut_keep', ?1, 'active')",
        [&session_id],
    )
    .unwrap();

    // Wait well past both `idle_stop` and `compact_after`; session must NOT be compacted away.
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(
        world.record(&agent.id)["session"].as_str(),
        Some(session_id.as_str())
    );

    // Emit two consecutive periodic automation turns with IDENTICAL text ("All checks passed.").
    insert_msg(
        &conn,
        "m_id_s1",
        &session_id,
        "synthetic",
        10,
        json!({"metadata": {"source": "automation"}}),
    );
    insert_msg(
        &conn,
        "m_id_a1",
        &session_id,
        "assistant",
        11,
        json!({"time": {"completed": 300}}),
    );
    insert_part(
        &conn,
        "m_id_a1",
        &session_id,
        0,
        "text",
        json!({"type": "text", "text": "All checks passed."}),
    );
    insert_msg(
        &conn,
        "m_id_i1",
        &session_id,
        "idle",
        12,
        json!({"outcome": "succeeded"}),
    );

    world
        .until("first identical automation reply", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == agent.id)?;
            (a.messages
                .iter()
                .filter(|m| m.sender == AgentMessageSender::Agent && m.text == "All checks passed.")
                .count()
                == 1)
                .then_some(())
        })
        .await;

    insert_msg(
        &conn,
        "m_id_s2",
        &session_id,
        "synthetic",
        13,
        json!({"metadata": {"source": "automation"}}),
    );
    insert_msg(
        &conn,
        "m_id_a2",
        &session_id,
        "assistant",
        14,
        json!({"time": {"completed": 400}}),
    );
    insert_part(
        &conn,
        "m_id_a2",
        &session_id,
        0,
        "text",
        json!({"type": "text", "text": "All checks passed."}),
    );
    insert_msg(
        &conn,
        "m_id_i2",
        &session_id,
        "idle",
        15,
        json!({"outcome": "succeeded"}),
    );

    world
        .until("second identical automation reply", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == agent.id)?;
            (a.messages
                .iter()
                .filter(|m| m.sender == AgentMessageSender::Agent && m.text == "All checks passed.")
                .count()
                == 2)
                .then_some(())
        })
        .await;
}

#[tokio::test]
async fn opencode_failed_chief_automation_emits_error_message() {
    let db_dir = tempfile::tempdir().unwrap();
    let db_path = db_dir.path().join("opencode.db");
    let conn = init_opencode_db(&db_path);

    let opts = Options {
        opencode_db: Some(db_path.clone()),
        opencode_poll: Duration::from_millis(25),
        ..options()
    };
    let world = World::with("resume", opts, enable_opencode).await;
    world.send("!say Ready.").await;
    world
        .until("chief ready", |state| {
            (!state.chat.chief_busy
                && state
                    .chat
                    .messages
                    .last()
                    .is_some_and(|m| m.role == Role::Chief && m.text == "Ready."))
            .then_some(())
        })
        .await;

    let session_id = world.record("chief")["session"]
        .as_str()
        .unwrap()
        .to_owned();
    upsert_session(
        &conn,
        &session_id,
        None,
        None,
        1000,
        Some(200),
        Some(300),
        Some("failed"),
    );
    insert_msg(
        &conn,
        "cf_s1",
        &session_id,
        "synthetic",
        20,
        json!({"metadata": {"source": "automation"}}),
    );
    insert_msg(
        &conn,
        "cf_a1",
        &session_id,
        "assistant",
        21,
        json!({"time": {"completed": 250}}),
    );
    insert_msg(
        &conn,
        "cf_i1",
        &session_id,
        "idle",
        22,
        json!({"outcome": "failed"}),
    );

    world
        .until("chief error message from failed automation", |state| {
            state
                .chat
                .messages
                .last()
                .filter(|m| m.role == Role::Chief && m.error.is_some())
                .map(|_| ())
        })
        .await;
}
