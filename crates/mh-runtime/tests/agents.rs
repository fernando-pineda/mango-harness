mod support;

use std::collections::HashSet;
use std::fs::Permissions;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use mh_core::{Hub, Sender};
use mh_protocol::agents::{
    Agent, AgentAvatar, Command, Event, EvidenceRequest, FOLD_SHAPES, GateRequest, Inspector,
    LineKind, ShotFile, Status,
};
use mh_protocol::{Event as AnyEvent, WorkspaceState};
use mh_runtime::{Options, Told};
use support::{PNG, World, gated, git, options};

#[tokio::test]
async fn an_agent_works_in_its_own_worktree_with_the_project_instructions() {
    let world = World::new("resume,system").await;
    let agent = world.dispatch("!run pwd > where.txt\n!say Listo.").await;
    assert_eq!(agent.status, Status::Planning);
    let done = world.agent(&agent.id, Status::Done).await;
    assert!(done.finished_at.is_some());
    assert_eq!(
        done.inspector,
        Some(Inspector::Task {
            note: "Listo.".to_owned()
        })
    );

    let opened = &world.requests("session/new")[0];
    let system_text = opened["systemPrompt"]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(
        system_text.starts_with("Mango Harness is the single source of truth for this session."),
        "{system_text}"
    );
    assert!(
        system_text.contains("# Project #shield\n\nUsa RLS en cada tabla."),
        "{system_text}"
    );
    assert!(
        system_text.contains("mh memories add '#shield'"),
        "{system_text}"
    );
    assert!(
        system_text.contains("Publish a concise plan of your steps"),
        "{system_text}"
    );
    let cwd = opened["cwd"].as_str().unwrap();
    assert!(cwd.contains("worktrees/shield/") && cwd.ends_with(&agent.id));
    assert!(std::path::Path::new(cwd).join("where.txt").is_file());
    assert!(!world.repo().join("where.txt").exists());
    let branches = git(&world.repo(), &["branch"]);
    assert!(branches.contains("work/run-pwd"), "{branches}");
    assert!(!branches.contains("mh/"), "{branches}");
    assert!(!branches.contains("mango-harness"), "{branches}");
}

#[tokio::test]
async fn worktree_branches_sanitize_forbidden_terms_and_dismiss_cleans_up() {
    let world = World::new("resume").await;
    let agent = world
        .dispatch("Fix mh-runtime for mango-harness\n!say Listo.")
        .await;
    world.agent(&agent.id, Status::Done).await;

    let branches = git(&world.repo(), &["branch"]);
    assert!(
        branches.contains("work/fix-runtime-for-"),
        "expected neutral work/ branch, got: {branches}"
    );
    assert!(!branches.contains("mh"), "{branches}");
    assert!(!branches.contains("mango-harness"), "{branches}");

    let worktree = world.data().join("worktrees/shield").join(&agent.id);
    assert!(worktree.is_dir());
    world
        .agents(Command::Dismiss {
            agent: agent.id.clone(),
        })
        .await
        .unwrap();
    tokio::time::timeout(support::LIMIT, async {
        while worktree.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the clean worktree is removed");
}

#[tokio::test]
async fn an_agent_gets_the_gateway_and_its_own_browser_and_the_chief_only_the_gateway() {
    let world = World::with("resume", options(), |state| {
        state.browser.mcp = Some("/v1/browser/{agent}/mcp".to_owned());
    })
    .await;
    world.ask("hola").await;
    let agent = world.dispatch("one").await;
    world.agent(&agent.id, Status::Done).await;
    let opened = world.requests("session/new");
    let servers = |at: usize| opened[at]["mcpServers"].as_array().unwrap().clone();
    assert_eq!(servers(0).len(), 1);
    let own = servers(1);
    assert_eq!(own[0]["url"], support::GATEWAY);
    assert_eq!(
        own[1]["url"],
        format!("http://127.0.0.1:4871/v1/browser/{}/mcp", agent.id)
    );
    let token = world.hub.token(&agent.id).unwrap();
    assert_eq!(own[1]["headers"][0]["value"], format!("Bearer {token}"));
}

fn known_shapes(state: &WorkspaceState) -> HashSet<String> {
    let shapes = state.agents.agents.iter().map(|a| a.avatar.shape.clone());
    shapes
        .filter(|shape| AgentAvatar::is_known_shape(shape))
        .collect()
}

#[tokio::test]
async fn an_agent_stored_with_an_unknown_avatar_gets_one_the_clients_draw() {
    let world = World::new("resume").await;
    let ids = [
        world.dispatch("!say a").await.id,
        world.dispatch("!say b").await.id,
        world.dispatch("!say c").await.id,
    ];
    for id in &ids {
        world.agent(id, Status::Done).await;
    }
    let kept = world.state().agents.agents[0].avatar.clone();
    let world = world
        .restart(|state| {
            for agent in &mut state.agents.agents[1..] {
                agent.avatar.shape = "bean".to_owned();
            }
        })
        .await;
    let state = world.state();
    assert_eq!(state.agents.agents[0].avatar, kept);
    assert_eq!(known_shapes(&state).len(), 3);
}

#[tokio::test]
async fn live_agents_never_share_a_name_and_the_chief_message_shows_the_route() {
    let world = World::new("resume").await;
    world.ask("hola").await;
    for task in ["a", "b", "c"] {
        world
            .agents(Command::Dispatch {
                project: "shield".to_owned(),
                task: task.to_owned(),
                provider: Some("google".to_owned()),
                model: None,
                effort: None,
                agent_profile: None,
                name: None,
                avatar: None,
                parent: Some("chief".to_owned()),
            })
            .await
            .unwrap();
    }
    let state = world.state();
    assert_eq!(known_shapes(&state).len(), 3);
    let mut names: Vec<_> = state.agents.agents.iter().map(|a| a.name.clone()).collect();
    let ids: Vec<_> = state.agents.agents.iter().map(|a| a.id.clone()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 3);
    assert!(
        state
            .agents
            .agents
            .iter()
            .all(|a| a.parent.is_none() && a.provider == "google")
    );
    assert_eq!(state.chat.messages[1].routed, ids);
}

#[tokio::test]
async fn a_bad_dispatch_is_refused_and_leaves_no_agent() {
    let world = World::new("resume").await;
    for (project, task, provider) in [
        ("@shield", "x", None),
        ("#other", "x", None),
        ("#shield", "  ", None),
        ("#shield", "x", Some("unknown")),
    ] {
        let refused = world
            .agents(Command::Dispatch {
                project: project.to_owned(),
                task: task.to_owned(),
                provider: provider.map(str::to_owned),
                model: None,
                effort: None,
                agent_profile: None,
                name: None,
                avatar: None,
                parent: None,
            })
            .await;
        assert!(refused.is_err(), "{project} {task}");
    }
    assert!(world.state().agents.agents.is_empty());
}

#[tokio::test]
async fn a_plan_moves_the_progress_and_subagents_nest_under_their_agent() {
    let world = World::new("resume").await;
    let agent = world.dispatch("!plan 1 4\n!subagent Gradle\n!wait").await;
    let running = world.agent(&agent.id, Status::Running).await;
    assert_eq!(
        (running.progress, running.output.as_str()),
        (Some(25), "25%")
    );
    assert_eq!(running.plan.len(), 4);
    assert_eq!(running.plan[0].title, "step 0");
    assert_eq!(
        running.plan[0].status,
        mh_protocol::agents::PlanStepStatus::Completed
    );
    assert_eq!(
        running.plan[1].status,
        mh_protocol::agents::PlanStepStatus::Pending
    );
    let child = world
        .until("the subagent", |state| {
            state
                .agents
                .subagents(&agent.id)
                .find(|child| child.status == Status::Done)
                .cloned()
        })
        .await;
    assert_eq!(child.task, "Gradle");
    assert_ne!(child.name, agent.name);

    world
        .agents(Command::Stop {
            agent: agent.name.clone(),
        })
        .await
        .unwrap();
    let stopped = world.agent(&agent.id, Status::Failed).await;
    assert_eq!(stopped.output, "Stopped");
    world
        .until("the provider to hear it", |_| {
            (!world.requests("session/cancel").is_empty()).then_some(())
        })
        .await;
}

#[tokio::test]
async fn a_gate_shows_the_old_and_new_lines_and_approval_continues_the_session() {
    let world = World::new("resume").await;
    let agent = gated(&world).await;
    assert_eq!(agent.output, "Políticas RLS");
    let Some(Inspector::Gate(gate)) = &agent.inspector else {
        panic!("no gate: {agent:?}");
    };
    assert_eq!(gate.files.len(), 1);
    let lines: Vec<_> = gate.files[0]
        .lines
        .iter()
        .map(|line| (line.kind, line.text.as_str()))
        .collect();
    assert_eq!(
        lines[1..],
        [
            (LineKind::Del, "using (true);"),
            (LineKind::Add, "using (org);"),
            (LineKind::Context, "keep"),
        ]
    );
    world
        .agents(Command::ApproveGate {
            agent: agent.id.clone(),
            gate: agent.gate_id(),
        })
        .await
        .unwrap();
    world.agent(&agent.id, Status::Done).await;
    assert_eq!(
        world.prompts().pop().unwrap(),
        "Approved: Políticas RLS. You can continue."
    );
    assert_eq!(world.requests("session/new").len(), 1);
    assert!(
        world
            .agents(Command::ApproveGate {
                agent: agent.id,
                gate: None
            })
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_decision_on_an_older_gate_is_refused_and_the_newer_one_stays_open() {
    let world = World::new("resume").await;
    let first = gated(&world).await;
    let open = |title: &str| {
        Command::OpenGate(Box::new(GateRequest {
            agent: first.id.clone(),
            title: title.to_owned(),
            summary: String::new(),
            facts: Vec::new(),
            paths: Vec::new(),
        }))
    };
    world.agents(open("Borrar tabla")).await.unwrap();
    let Command::OpenGate(mut empty) = open("Sin cambios") else {
        unreachable!();
    };
    empty.paths = vec!["/etc/hostname".to_owned()];
    let outside = world.agents(Command::OpenGate(empty.clone())).await;
    let outside = outside.unwrap_err().to_string();
    assert!(outside.contains("inside your worktree"), "{outside}");
    empty.paths = vec!["README.md".to_owned()];
    let refused = world.agents(Command::OpenGate(empty)).await;
    assert!(refused.unwrap_err().to_string().contains("have no changes"));
    let prompts = world.prompts().len();
    for gate in [first.gate_id(), None] {
        let approval = Command::ApproveGate {
            agent: first.id.clone(),
            gate: gate.clone(),
        };
        let refused = world.agents(approval).await.unwrap_err().to_string();
        assert!(refused.contains("the gate that is open now"), "{refused}");
        let changes = Command::RequestChanges {
            agent: first.id.clone(),
            gate,
            note: "no".to_owned(),
        };
        assert!(world.agents(changes).await.is_err());
    }
    let now = world.state().agents.agents[0].clone();
    assert_eq!(
        (now.status, now.output.as_str()),
        (Status::Gate, "Borrar tabla")
    );
    assert_eq!(world.prompts().len(), prompts);
}

fn approve(agent: &str) -> Command {
    Command::ApproveGate {
        agent: agent.to_owned(),
        gate: None,
    }
}

fn write(agent: &str, note: &str) -> Command {
    Command::RequestChanges {
        agent: agent.to_owned(),
        gate: None,
        note: note.to_owned(),
    }
}

async fn answered(world: &World, answer: &str) -> Agent {
    world
        .until(answer, |state| {
            let agent = &state.agents.agents[0];
            (agent.status == Status::Done && agent.answer == answer).then(|| agent.clone())
        })
        .await
}

fn group(id: &str, members: &[&str], chief: Option<&str>) -> Command {
    Command::UpsertGroup {
        id: Some(id.to_owned()),
        name: "Mango Harness".to_owned(),
        members: members.iter().map(|m| (*m).to_owned()).collect(),
        chief: chief.map(str::to_owned),
        rules: None,
        project: None,
        is_bot_group: true,
        notifications: None,
    }
}

fn group_send(group: &str, text: &str) -> Command {
    Command::SendGroupMessage {
        group: group.to_owned(),
        text: text.to_owned(),
        attachments: Vec::new(),
        reply_to: None,
    }
}

#[tokio::test]
async fn non_bot_groups_are_refused_on_upsert_and_send() {
    let world = World::new("resume").await;
    let refused = world
        .agents(Command::UpsertGroup {
            id: Some("legacy-crew".to_owned()),
            name: "Legacy Crew".to_owned(),
            members: vec!["builder".to_owned()],
            chief: Some("builder".to_owned()),
            rules: None,
            project: None,
            is_bot_group: false,
            notifications: None,
        })
        .await
        .unwrap_err()
        .to_string();
    assert!(refused.to_lowercase().contains("bot group"), "{refused}");
    assert!(world.state().agents.groups.is_empty());

    // Even if a legacy non-bot group exists in persisted state, sending to it is refused,
    // while removing it remains allowed for cleanup.
    let world = world
        .restart(|state| {
            state.agents.groups.push(mh_protocol::agents::Group {
                id: "legacy-crew".to_owned(),
                name: "Legacy Crew".to_owned(),
                members: vec!["builder".to_owned()],
                chief: Some("builder".to_owned()),
                rules: String::new(),
                project: None,
                is_bot_group: false,
                notifications: true,
                pinned: false,
                created_at: 1,
                updated_at: 1,
                messages: Vec::new(),
                total_messages: 0,
                has_more_messages: false,
            });
        })
        .await;
    let send_err = world
        .agents(group_send("legacy-crew", "hello"))
        .await
        .unwrap_err()
        .to_string();
    assert!(send_err.to_lowercase().contains("bot group"), "{send_err}");
    world
        .agents(Command::RemoveGroup {
            id: "legacy-crew".to_owned(),
        })
        .await
        .unwrap();
    assert!(world.state().agents.groups.is_empty());
}

#[tokio::test]
async fn saving_bot_groups_checks_the_chief_and_keeps_it_for_old_clients() {
    let world = World::new("resume").await;
    let refused = world
        .agents(group("mango", &["builder", "reviewer"], Some("architect")))
        .await
        .unwrap_err()
        .to_string();
    assert!(refused.contains("Group Chief"), "{refused}");
    world
        .agents(group("mango", &["builder", "reviewer"], Some("builder")))
        .await
        .unwrap();
    let chief = |state: &WorkspaceState| {
        state
            .agents
            .groups
            .iter()
            .find(|g| g.id == "mango")
            .and_then(|g| g.chief.clone())
    };
    assert_eq!(chief(&world.state()).as_deref(), Some("builder"));
    let old_client = Command::UpsertGroup {
        id: Some("mango".to_owned()),
        name: "Mango Harness".to_owned(),
        members: vec!["builder".to_owned(), "reviewer".to_owned()],
        chief: None,
        rules: None,
        project: None,
        is_bot_group: true,
        notifications: None,
    };
    world.agents(old_client).await.unwrap();
    assert_eq!(chief(&world.state()).as_deref(), Some("builder"));
    let removed = Command::UpsertGroup {
        id: Some("mango".to_owned()),
        name: "Mango Harness".to_owned(),
        members: vec!["reviewer".to_owned()],
        chief: None,
        rules: None,
        project: None,
        is_bot_group: true,
        notifications: None,
    };
    world.agents(removed).await.unwrap();
    assert_eq!(chief(&world.state()), None);
}

#[tokio::test]
async fn an_agent_takes_live_notes_while_working_and_only_a_result_is_approved() {
    let world = World::new("resume").await;
    let id = world.dispatch("!say ¿Bajo el precio?\n!wait").await.id;
    world
        .until("the agent to work", |_| {
            (!world.prompts().is_empty()).then_some(())
        })
        .await;
    world
        .agents(write(&id, "Nota en vivo.\n!wait"))
        .await
        .unwrap();
    world
        .agents_as_the_chief(write(&id, "Nota del Chief en vivo.\n!wait"))
        .await
        .unwrap();
    world
        .until("the steered live note to start", |_| {
            world
                .prompts()
                .iter()
                .any(|p| p.contains("Nota del Chief en vivo."))
                .then_some(())
        })
        .await;
    world
        .agents(Command::Stop { agent: id.clone() })
        .await
        .unwrap();
    world.agent(&id, Status::Failed).await;

    for (note, answer) in [("Sí.", "got: Sí."), ("Y el IVA.", "got: Y el IVA.")] {
        assert!(world.agents(approve(&id)).await.is_err());
        world.agents(write(&id, note)).await.unwrap();
        answered(&world, answer).await;
        assert_eq!(world.prompts().pop().unwrap(), note);
    }
    world.ask("dile que gracias").await;
    let thanks = world.agents_as_the_chief(write(&id, "Gracias.")).await;
    thanks.unwrap();
    answered(&world, "got: Gracias.").await;
    assert_eq!(world.requests("session/new").len(), 2);
}

#[tokio::test]
async fn a_live_message_steers_a_running_turn_immediately_without_waiting_for_it_to_end() {
    let world = World::new("resume").await;
    let id = world.dispatch("!say Parcial.\n!wait").await.id;
    world
        .until("partial text during the blocked turn", |state| {
            let agent = state.agents.agents.iter().find(|a| a.id == id)?;
            agent
                .messages
                .iter()
                .any(|m| {
                    m.sender == mh_protocol::agents::AgentMessageSender::Agent
                        && m.text.contains("Parcial.")
                })
                .then_some(())
        })
        .await;

    world
        .agents(Command::SendMessage {
            agent: id.clone(),
            text: "Cambia de rumbo ahora.".to_owned(),
            attachments: Vec::new(),
            reply_to: None,
        })
        .await
        .unwrap();

    answered(&world, "got: Cambia de rumbo ahora.").await;
    assert_eq!(world.requests("session/new").len(), 1);
    assert_eq!(
        world.prompts().last().map(String::as_str),
        Some("Cambia de rumbo ahora.")
    );
    let transcript = world.transcript(&id);
    assert!(
        transcript.iter().any(|line| line.contains("Parcial.")),
        "partial context should be preserved across steer: {transcript:?}"
    );
}

fn told(world: &World, note: &str) -> usize {
    let prompts = world.prompts();
    prompts.iter().filter(|prompt| *prompt == note).count()
}

#[tokio::test]
async fn a_told_note_grows_while_it_waits_and_arrives_once() {
    let world = World::new("resume").await;
    let id = world.dispatch("!until go\n!say Listo.").await.id;
    world
        .until("the agent to work", |_| {
            (!world.prompts().is_empty()).then_some(())
        })
        .await;
    let tell = |text| world.runtime.tell(&id, "journey-1", text);
    assert_eq!(tell("uno").unwrap(), Told::Waiting);
    assert_eq!(tell("uno y dos").unwrap(), Told::Waiting);
    world.reach("go");
    answered(&world, "got: uno y dos").await;
    assert_eq!(tell("uno, dos y tres").unwrap(), Told::Settled);

    let world = world.restart(|_| {}).await;
    let tell = |note, text| world.runtime.tell(&id, note, text);
    assert_eq!(tell("journey-1", "uno y dos").unwrap(), Told::Settled);
    assert_eq!(tell("journey-2", "tres").unwrap(), Told::Waiting);
    answered(&world, "got: tres").await;
    assert_eq!(world.prompts().len(), 3);
    assert_eq!(world.requests("session/new").len(), 1);
}

#[tokio::test]
async fn a_told_note_that_waits_survives_a_restart_but_not_a_stop() {
    let world = World::new("resume").await;
    let id = world.dispatch("!run true\n!wait").await.id;
    world.agent(&id, Status::Running).await;
    let tell = |text| world.runtime.tell(&id, "journey-1", text);
    assert_eq!(tell("uno").unwrap(), Told::Waiting);

    let world = world.restart(|_| {}).await;
    let tell = |note, text| world.runtime.tell(&id, note, text);
    answered(&world, "got: uno").await;
    assert_eq!(tell("journey-1", "uno").unwrap(), Told::Settled);
    assert_eq!(told(&world, "uno"), 1);

    assert_eq!(tell("journey-2", "!wait").unwrap(), Told::Waiting);
    world
        .until("the second note", |_| {
            (told(&world, "!wait") == 1).then_some(())
        })
        .await;
    assert_eq!(tell("journey-3", "tres").unwrap(), Told::Waiting);
    world
        .agents(Command::Stop { agent: id.clone() })
        .await
        .unwrap();
    assert_eq!(tell("journey-3", "tres").unwrap(), Told::Settled);
    world.agent(&id, Status::Failed).await;
}

#[tokio::test]
async fn a_told_note_never_decides_a_gate() {
    let world = World::new("resume").await;
    let agent = gated(&world).await;
    let refused = |agent: &str, text| {
        let refusal = world.runtime.tell(agent, "journey-1", text).unwrap_err();
        format!("{refusal:?}")
    };
    assert_eq!(refused(&agent.id, "uno"), "OpenGate");
    assert_eq!(refused(&agent.id, " "), "EmptyNote");
    assert_eq!(refused("nobody", "uno"), "NoAgent");
    assert_eq!(
        world.agent(&agent.id, Status::Gate).await.gate_id(),
        agent.gate_id()
    );
}

async fn gate_while_notes_wait(world: &World, notes: &[&str]) -> Agent {
    let id = world.dispatch("!until go\n!say Espero.").await.id;
    world
        .until("the agent to work", |_| {
            (!world.prompts().is_empty()).then_some(())
        })
        .await;
    for note in notes {
        let told = world.runtime.tell(&id, &format!("journey-{note}"), note);
        assert_eq!(told.unwrap(), Told::Waiting);
    }
    open_gate(world, &id).await;
    let mut events = world.hub.subscribe();
    world.reach("go");
    let mut said_and_settled = 0;
    while said_and_settled < 2 {
        let event = tokio::time::timeout(Duration::from_secs(10), events.recv()).await;
        if let AnyEvent::Agents(Event::AgentUpserted(agent)) = &event.unwrap().unwrap().1 {
            said_and_settled += usize::from(agent.answer == "Espero.");
        }
    }
    assert_eq!(world.transcript(&id).len(), 2);
    world.agent(&id, Status::Gate).await
}

async fn at_rest() {
    let (rested, rest) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if rest.recv_timeout(Duration::from_secs(10)).is_err() {
            let _ = std::io::stderr().write_all(b"something keeps running\n");
            std::process::exit(101);
        }
    });
    tokio::time::pause();
    tokio::time::sleep(Duration::from_secs(1)).await;
    tokio::time::resume();
    rested.send(()).unwrap();
}

#[tokio::test]
async fn a_note_that_waits_never_passes_for_the_decision_on_a_gate() {
    let world = World::new("resume").await;
    let agent = gate_while_notes_wait(&world, &["se ve bien, sigue"]).await;
    let gate = agent.gate_id();
    let id = agent.id;
    world
        .agents(Command::ApproveGate {
            agent: id.clone(),
            gate,
        })
        .await
        .unwrap();
    answered(&world, "got: se ve bien, sigue").await;
    assert_eq!(world.prompts()[1..], [APPROVED, "se ve bien, sigue"]);
}

#[tokio::test]
async fn requested_changes_go_ahead_of_the_notes_that_wait() {
    let world = World::new("resume").await;
    let agent = gate_while_notes_wait(&world, &["se ve bien, sigue"]).await;
    let change = "Falta el respaldo.";
    world
        .agents(Command::RequestChanges {
            agent: agent.id.clone(),
            gate: agent.gate_id(),
            note: change.to_owned(),
        })
        .await
        .unwrap();
    answered(&world, "got: se ve bien, sigue").await;
    assert_eq!(world.prompts()[1..], [change, "se ve bien, sigue"]);
}

#[tokio::test]
async fn notes_wait_at_rest_while_a_gate_is_open_also_after_a_restart() {
    let world = World::new("resume").await;
    let agent = gate_while_notes_wait(&world, &["uno", "dos"]).await;
    let world = world.restart(|_| {}).await;
    at_rest().await;
    assert_eq!(world.transcript(&agent.id).len(), 2);
    assert_eq!(world.state().agents.agents[0].status, Status::Gate);
    world
        .agents(Command::ApproveGate {
            agent: agent.id.clone(),
            gate: agent.gate_id(),
        })
        .await
        .unwrap();
    answered(&world, "got: dos").await;
    assert_eq!(world.prompts()[1..], [APPROVED, "uno", "dos"]);
}

#[tokio::test]
async fn an_agent_cut_with_its_gate_open_waits_for_the_decision() {
    let world = World::new("resume").await;
    let id = world.dispatch("!run true\n!wait").await.id;
    world.agent(&id, Status::Running).await;
    open_gate(&world, &id).await;
    let world = world
        .restart(|state| state.agents.agents[0].status = Status::Running)
        .await;
    world.agent(&id, Status::Gate).await;
    at_rest().await;
    assert_eq!(world.transcript(&id).len(), 1);
}

#[tokio::test]
async fn an_approval_lasts_until_a_new_note_or_a_new_result() {
    let world = World::new("resume").await;
    let id = world.dispatch("!say Listo.").await.id;
    answered(&world, "Listo.").await;
    let shown = || world.agents(Command::AttachEvidence(evidence(&world, &id)));
    let approved = || world.state().agents.agents[0].approved;

    shown().await.unwrap();
    assert!(!approved());
    world.agents(approve(&id)).await.unwrap();
    assert!(approved());
    let done = answered(&world, "got: Approved: Checkout. You can continue.").await;
    assert!(done.approved);

    let world = world.restart(|_| {}).await;
    let approved = || world.state().agents.agents[0].approved;
    assert!(approved());
    world.agents(write(&id, "Prueba a 390px.")).await.unwrap();
    assert!(!approved());
    answered(&world, "got: Prueba a 390px.").await;

    world.agents(approve(&id)).await.unwrap();
    assert!(approved());
    let again = Command::AttachEvidence(evidence(&world, &id));
    world.agents(again).await.unwrap();
    assert!(!approved());
}

#[tokio::test]
async fn the_whole_last_message_shows_next_to_the_evidence_and_after_a_restart() {
    let world = World::new("resume").await;
    let long = "`GET /../server.js` sale de `public/`. ".repeat(40);
    let long = long.trim();
    let task = format!("!say Voy a leer server.js.\n!run true\n!say {long}");
    let id = world.dispatch(&task).await.id;
    let done = answered(&world, long).await;
    let line = world.transcript(&id).pop().unwrap();
    assert_eq!(line, format!("Voy a leer server.js.{long}"));
    let Some(Inspector::Task { note }) = done.inspector else {
        panic!("no note");
    };
    assert_eq!(note.chars().count(), 603);
    world
        .agents(Command::AttachEvidence(evidence(&world, &id)))
        .await
        .unwrap();
    let world = world.restart(|_| {}).await;
    let shown = answered(&world, long).await;
    assert!(matches!(shown.inspector, Some(Inspector::Visual(_))));
}

#[tokio::test]
async fn requested_changes_reach_that_session_word_for_word_even_after_a_restart() {
    let world = World::new("resume").await;
    let agent = gated(&world).await;
    let world = world.restart(|_| {}).await;
    let note = "Falta política explícita de DELETE solo para admin.";
    world
        .agents(Command::RequestChanges {
            agent: agent.name.clone(),
            gate: agent.gate_id(),
            note: note.to_owned(),
        })
        .await
        .unwrap();
    let after = world.agent(&agent.id, Status::Done).await;
    assert!(matches!(after.inspector, Some(Inspector::Task { .. })));
    assert_eq!(world.prompts().pop().unwrap(), note);
    assert_eq!(world.requests("session/resume").len(), 1);
}

#[tokio::test]
async fn a_gate_opened_while_working_stays_open_when_the_turn_ends() {
    let world = World::new("resume").await;
    let flag = world.dir.path().join("go");
    let task = format!(
        "!run while [ ! -f '{}' ]; do sleep 0.02; done\n!say fin",
        flag.display()
    );
    let agent = world.dispatch(&task).await;
    world.agent(&agent.id, Status::Running).await;
    world
        .agents(Command::OpenGate(Box::new(GateRequest {
            agent: agent.id.clone(),
            title: "Borrar tabla".to_owned(),
            summary: String::new(),
            facts: Vec::new(),
            paths: Vec::new(),
        })))
        .await
        .unwrap();
    std::fs::write(&flag, "").unwrap();
    let noted = world
        .until("the turn to end", |state| {
            let agent = state.agents.agents.iter().find(|a| a.id == agent.id)?;
            let papers = world
                .data()
                .join("sessions")
                .join(&agent.id)
                .join("agent.json");
            let ended = std::fs::read_to_string(papers)
                .ok()?
                .contains("\"note\": \"fin\"");
            ended.then(|| agent.clone())
        })
        .await;
    assert_eq!((noted.status, noted.finished_at), (Status::Gate, None));
}

async fn open_gate(world: &World, agent: &str) {
    world
        .agents(Command::OpenGate(Box::new(GateRequest {
            agent: agent.to_owned(),
            title: "Borrar tabla".to_owned(),
            summary: String::new(),
            facts: Vec::new(),
            paths: Vec::new(),
        })))
        .await
        .unwrap();
}

async fn decided_mid_turn(world: &World, change: Option<&str>) -> (String, std::path::PathBuf) {
    let flag = world.dir.path().join("go");
    let task = format!(
        "!run while [ ! -f '{}' ]; do sleep 0.02; done\n!say fin",
        flag.display()
    );
    let agent = world.dispatch(&task).await;
    world.agent(&agent.id, Status::Running).await;
    open_gate(world, &agent.id).await;
    let gate = world.agent(&agent.id, Status::Gate).await.gate_id();
    world
        .agents(decision(&agent.id, gate, change))
        .await
        .unwrap();
    (agent.id, flag)
}

fn decision(agent: &str, gate: Option<String>, change: Option<&str>) -> Command {
    let agent = agent.to_owned();
    match change.map(str::to_owned) {
        Some(note) => Command::RequestChanges { agent, gate, note },
        None => Command::ApproveGate { agent, gate },
    }
}

async fn decided_at_rest(world: &World, change: Option<&str>, answer: &str) -> String {
    let id = world.dispatch("!say Listo.").await.id;
    answered(world, "Listo.").await;
    open_gate(world, &id).await;
    let gate = world.agent(&id, Status::Gate).await.gate_id();
    world.script(answer);
    let decision = decision(&id, gate, change);
    world.agents(decision).await.unwrap();
    id
}

const APPROVED: &str = "Approved: Borrar tabla. You can continue.";

#[tokio::test]
async fn a_decision_made_before_the_turn_ends_is_not_shown_as_finished_until_it_is_done() {
    let world = World::new("resume").await;
    let mut events = world.hub.subscribe();
    let (id, flag) = decided_mid_turn(&world, None).await;
    std::fs::write(&flag, "").unwrap();
    world.agent(&id, Status::Done).await;
    assert_eq!(world.prompts().pop().unwrap(), APPROVED);
    let mut finished = 0;
    while let Ok(event) = events.try_recv() {
        if let AnyEvent::Agents(Event::AgentUpserted(agent)) = &event.1 {
            finished += usize::from(agent.status == Status::Done);
        }
    }
    assert_eq!(finished, 1);
}

#[tokio::test]
async fn a_decision_made_before_a_restart_is_the_first_thing_the_agent_hears() {
    let change = "Falta el respaldo.";
    for (asked, heard) in [(None, APPROVED), (Some(change), change)] {
        let world = World::new("resume").await;
        let (id, flag) = decided_mid_turn(&world, asked).await;
        let world = world.restart(|_| {}).await;
        std::fs::write(&flag, "").unwrap();
        world.agent(&id, Status::Done).await;
        assert_eq!(world.prompts()[1..], [heard]);
    }
}

const CLOSED: &str = "The gate \"Borrar tabla\" was closed before you acted on a decision. No earlier message approves it, and this one does not either.\n\n";

#[tokio::test]
async fn a_note_that_waited_for_a_failed_turn_says_that_its_gate_was_closed() {
    let world = World::new("resume").await;
    let id = world.dispatch("!until go\n!refuse no quota").await.id;
    world
        .until("the agent to work", |_| {
            (!world.prompts().is_empty()).then_some(())
        })
        .await;
    let tell = |note, text| world.runtime.tell(&id, note, text).unwrap();
    assert_eq!(tell("journey-1", "se ve bien, sigue"), Told::Waiting);
    open_gate(&world, &id).await;
    world.reach("go");
    answered(&world, &format!("got: {CLOSED}se ve bien, sigue")).await;
    assert_eq!(tell("journey-2", "y el título"), Told::Waiting);
    answered(&world, "got: y el título").await;
    let told = format!("{CLOSED}se ve bien, sigue");
    assert_eq!(world.prompts()[1..], [told.as_str(), "y el título"]);
    assert_eq!(world.requests("session/new").len(), 1);
}

async fn stopped_at_its_gate(world: &World) -> String {
    let id = world.dispatch("!say Listo.").await.id;
    answered(world, "Listo.").await;
    open_gate(world, &id).await;
    let stop = Command::Stop { agent: id.clone() };
    world.agents(stop).await.unwrap();
    world.agent(&id, Status::Failed).await;
    id
}

#[tokio::test]
async fn whatever_comes_after_a_stopped_gate_says_that_it_does_not_approve_it() {
    for restarts in [false, true] {
        for road in ["tell", "note", "voice"] {
            let mut world = World::new("resume,audio").await;
            let id = stopped_at_its_gate(&world).await;
            if restarts {
                world = world.restart(|_| {}).await;
            }
            let said = match road {
                "tell" => {
                    let told = world.runtime.tell(&id, "journey-1", "sigue");
                    assert_eq!(told.unwrap(), Told::Waiting);
                    "sigue"
                }
                "note" => {
                    world.agents(write(&id, "sigue")).await.unwrap();
                    "sigue"
                }
                _ => {
                    let voice = Command::RequestChangesAudio {
                        agent: id.clone(),
                        gate: None,
                        mime: "audio/wav".to_owned(),
                        data_b64: "UklGRg==".to_owned(),
                        reply_to: None,
                    };
                    world.agents(voice).await.unwrap();
                    "arregla el onboarding"
                }
            };
            answered(&world, &format!("got: {CLOSED}{said}")).await;
            world.agents(write(&id, "otra")).await.unwrap();
            answered(&world, "got: otra").await;
        }
    }
}

#[tokio::test]
async fn a_closed_gate_is_forgotten_only_when_the_agent_has_answered() {
    let world = World::new("resume,hold").await;
    world.open_the_provider();
    let id = stopped_at_its_gate(&world).await;
    let world = world.restart(|_| {}).await;
    world.hold_the_provider();
    world.agents(write(&id, "sigue")).await.unwrap();
    world.asked("session/resume").await;
    let world = world.restart(|_| {}).await;
    world.open_the_provider();
    answered(&world, &format!("got: {CLOSED}sigue")).await;
    assert_eq!(world.prompts().len(), 2);

    let world = World::new("resume").await;
    let id = stopped_at_its_gate(&world).await;
    let refused = write(&id, "!refuse no quota");
    world.agents(refused).await.unwrap();
    world.agent(&id, Status::Failed).await;
    world.agents(write(&id, "sigue")).await.unwrap();
    answered(&world, &format!("got: {CLOSED}sigue")).await;
}

async fn after_a_decision_that_failed(answer: &str, line: &str) {
    let change = Some("No, falta el respaldo.");
    for (change, restarts) in [(None, false), (None, true), (change, false), (change, true)] {
        let mut world = World::new("resume").await;
        let id = decided_at_rest(&world, change, answer).await;
        world.agent(&id, Status::Failed).await;
        world.script("");
        if restarts {
            world = world.restart(|_| {}).await;
        }
        world.agents(write(&id, "ya, sigue")).await.unwrap();
        answered(&world, &format!("got: {line}ya, sigue")).await;
    }
}

#[tokio::test]
async fn a_decision_that_the_provider_refused_leaves_the_gate_undecided() {
    after_a_decision_that_failed("!refuse no quota", CLOSED).await;
}

#[tokio::test]
async fn the_words_of_the_refusal_are_not_a_sign_of_the_agent() {
    let refused = "!busy\n!notice No tools.\n!say no quota\n!result error no quota\n!idle\n!refuse Internal error: no quota";
    after_a_decision_that_failed(refused, CLOSED).await;
}

#[tokio::test]
async fn a_limit_that_asks_to_sign_in_is_not_a_sign_of_the_agent() {
    let banner = "!busy\n!say You've hit your limit · run /login to switch accounts\n!result error You've hit your limit\n!idle\n!signin";
    for refused in [banner, "!signin"] {
        after_a_decision_that_failed(refused, CLOSED).await;
    }
}

#[tokio::test]
async fn a_message_that_the_model_declined_is_not_heard() {
    after_a_decision_that_failed("!say I cannot help.\n!decline", CLOSED).await;
}

#[tokio::test]
async fn a_decision_counts_when_the_agent_used_a_tool_before_it_failed() {
    after_a_decision_that_failed("!run true\n!refuse no quota", "").await;
}

#[tokio::test]
async fn a_decision_counts_when_the_agent_spoke_before_it_failed() {
    after_a_decision_that_failed("!say Voy.\n!say no quota\n!refuse no quota", "").await;
}

#[tokio::test]
async fn a_restart_gives_a_decision_again_unless_the_agent_had_acted_on_it() {
    for (work, heard) in [("", APPROVED), ("!run true\n", "Continue.")] {
        let world = World::new("resume").await;
        let answer = format!("{work}!until never");
        let id = decided_at_rest(&world, None, &answer).await;
        let papers = world.data().join("sessions").join(&id).join("agent.json");
        world
            .until("the agent to have the decision", |_| {
                let papers = std::fs::read(&papers).unwrap();
                let papers: serde_json::Value = serde_json::from_slice(&papers).unwrap();
                let waits = !papers["asked"].is_null();
                (world.prompts().len() == 2 && waits == work.is_empty()).then_some(())
            })
            .await;
        world.script("");
        let world = world.restart(|_| {}).await;
        answered(&world, &format!("got: {heard}")).await;
        assert_eq!(world.prompts()[2..], [heard]);
    }
}

#[tokio::test]
async fn a_restart_while_the_provider_opens_does_not_deny_an_approval() {
    let world = World::new("resume,hold").await;
    world.open_the_provider();
    let id = world.dispatch("!say Listo.").await.id;
    answered(&world, "Listo.").await;
    open_gate(&world, &id).await;
    let gate = world.agent(&id, Status::Gate).await.gate_id();
    let world = world.restart(|_| {}).await;
    world.hold_the_provider();
    world.agents(decision(&id, gate, None)).await.unwrap();
    world
        .until("the approval to be kept", |_| {
            let kept = world.transcript(&id);
            (kept.last().map(String::as_str) == Some(APPROVED)).then_some(())
        })
        .await;
    let world = world.restart(|_| {}).await;
    world.open_the_provider();
    answered(&world, &format!("got: {APPROVED}")).await;
    assert_eq!(world.prompts()[1..], [APPROVED]);
}

#[tokio::test]
async fn work_that_began_before_a_decision_is_not_a_sign_of_it() {
    let world = World::new("resume").await;
    let task = "!busy\n!say Listo.\n!result\n!answer\n!idle\n!until more\n!busy\n!say Sigo.\n!result\n!until never";
    let id = world.dispatch(task).await.id;
    answered(&world, "Listo.").await;
    open_gate(&world, &id).await;
    let gate = world.agent(&id, Status::Gate).await.gate_id();
    world.reach("more");
    world
        .until("the agent to go on by itself", |state| {
            (state.agents.agents[0].answer == "Sigo.").then_some(())
        })
        .await;
    world.script("!run true\n!refuse no quota");
    let denied = decision(&id, gate, Some("No, falta el respaldo."));
    world.agents(denied).await.unwrap();
    world.agent(&id, Status::Failed).await;
    world.script("");
    world.agents(write(&id, "ya, sigue")).await.unwrap();
    answered(&world, &format!("got: {CLOSED}ya, sigue")).await;
}

#[tokio::test]
async fn a_gate_that_is_asked_again_after_it_closed_is_remembered_again() {
    let world = World::new("resume").await;
    let id = stopped_at_its_gate(&world).await;
    let again = write(&id, "!until asked\n!say Otra vez.");
    world.agents(again).await.unwrap();
    world
        .until("the note to arrive", |_| {
            (world.prompts().len() == 2).then_some(())
        })
        .await;
    open_gate(&world, &id).await;
    world.reach("asked");
    world
        .until("the turn to end", |_| {
            (world.record(&id)["in_flight"] == false).then_some(())
        })
        .await;
    let stop = Command::Stop { agent: id.clone() };
    world.agents(stop).await.unwrap();
    world.agent(&id, Status::Failed).await;
    world.agents(write(&id, "sigue")).await.unwrap();
    answered(&world, &format!("got: {CLOSED}sigue")).await;
}

#[tokio::test]
async fn a_decision_that_a_stop_dropped_leaves_the_gate_undecided() {
    let world = World::new("resume").await;
    let (id, flag) = decided_mid_turn(&world, None).await;
    let stop = Command::Stop { agent: id.clone() };
    world.agents(stop).await.unwrap();
    std::fs::write(&flag, "").unwrap();
    world.agent(&id, Status::Failed).await;
    world.agents(write(&id, "sigue")).await.unwrap();
    answered(&world, &format!("got: {CLOSED}sigue")).await;
}

#[tokio::test]
async fn a_task_cut_before_it_reached_the_provider_starts_after_the_restart() {
    let world = World::new("resume,hold").await;
    let agent = world.dispatch("línea uno\nlínea dos").await;
    world.asked("session/new").await;
    let world = world.restart(|_| {}).await;
    world.open_the_provider();
    world.agent(&agent.id, Status::Done).await;
    let prompts = world.prompts();
    assert_eq!(prompts.len(), 1);
    assert!(
        prompts[0].starts_with("Mango Harness is the single source of truth for this session.")
    );
    assert!(prompts[0].contains("# Project #shield\n\nUsa RLS en cada tabla."));
    assert!(prompts[0].contains("Publish a concise plan of your steps"));
    assert!(prompts[0].ends_with("\n\nlínea uno\nlínea dos"));
}

#[tokio::test]
async fn a_stopped_agent_stays_stopped_and_still_takes_a_later_note() {
    let world = World::new("resume,hold").await;
    let agent = world.dispatch("!plan 1 2\n!say no debe correr").await;
    world.asked("session/new").await;
    world
        .agents(Command::AttachEvidence(evidence(&world, &agent.id)))
        .await
        .unwrap();
    world
        .agents(Command::Stop {
            agent: agent.id.clone(),
        })
        .await
        .unwrap();
    world.agent(&agent.id, Status::Failed).await;
    world.open_the_provider();
    world
        .agents(Command::RequestChanges {
            agent: agent.id.clone(),
            gate: None,
            note: "Solo el título.".to_owned(),
        })
        .await
        .unwrap();
    world.agent(&agent.id, Status::Done).await;
    assert_eq!(world.prompts().len(), 1);
    assert!(world.prompts()[0].ends_with("Solo el título."));
}

fn with_program(bin: &std::path::Path, name: &str, script: &str) -> Options {
    let program = bin.join(name);
    std::fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut options = options();
    for (key, value) in options.env.iter_mut().flatten() {
        if key == "PATH" {
            *value = format!("{}:{value}", bin.display());
        }
    }
    options
}

fn slow_worktrees(bin: &std::path::Path) -> Options {
    let path = std::env::var_os("PATH").unwrap();
    let git = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    let script = format!(
        "case \"$*\" in *'worktree add'*) touch '{0}/adding'; while [ ! -f '{0}/go' ]; do sleep 0.02; done;; esac\nexec '{1}' \"$@\"",
        bin.display(),
        git.display()
    );
    with_program(bin, "git", &script)
}

async fn exists(world: &World, path: std::path::PathBuf) {
    world
        .until("the file", |_| path.exists().then_some(()))
        .await;
}

#[tokio::test]
async fn a_task_cut_while_its_worktree_is_made_runs_after_the_restart() {
    let bin = tempfile::tempdir().unwrap();
    let world = World::with("resume,system", slow_worktrees(bin.path()), |_| {}).await;
    let agent = world.dispatch("línea uno\nlínea dos").await;
    exists(&world, bin.path().join("adding")).await;
    let world = world.restart(|_| {}).await;
    std::fs::write(bin.path().join("go"), "").unwrap();
    world.agent(&agent.id, Status::Done).await;
    assert_eq!(world.prompts(), ["línea uno\nlínea dos"]);
}

async fn dismiss(world: &World, id: &str) {
    let agent = id.to_owned();
    world.agents(Command::Dismiss { agent }).await.unwrap();
}

async fn gone(world: &World, id: &str) {
    let tree = world.data().join("worktrees/shield").join(id);
    world
        .until("its worktree to be removed", |_| {
            (!tree.exists()).then_some(())
        })
        .await;
    assert!(world.state().agents.agents.is_empty());
}

#[tokio::test]
async fn an_agent_dismissed_before_its_worktree_exists_never_runs() {
    let bin = tempfile::tempdir().unwrap();
    let world = World::with("resume", slow_worktrees(bin.path()), |_| {}).await;
    let agent = world.dispatch("uno").await;
    exists(&world, bin.path().join("adding")).await;
    dismiss(&world, &agent.id).await;
    std::fs::write(bin.path().join("go"), "").unwrap();
    exists(&world, world.repo().join(".git/refs/heads/work")).await;
    gone(&world, &agent.id).await;
    assert!(world.requests("initialize").is_empty());
}

#[tokio::test]
async fn an_agent_dismissed_while_it_works_never_comes_back_with_its_subagents() {
    let world = World::new("resume").await;
    let agent = world.dispatch("!child Gradle\n!run true\n!stubborn").await;
    world
        .until("the subagent", |state| {
            state.agents.subagents(&agent.id).next().map(|_| ())
        })
        .await;
    world.agent(&agent.id, Status::Running).await;
    dismiss(&world, &agent.id).await;
    gone(&world, &agent.id).await;
    let note = Command::RequestChanges {
        agent: agent.id,
        gate: None,
        note: "x".to_owned(),
    };
    assert!(world.agents(note).await.is_err());
}

#[tokio::test]
async fn what_a_stopped_turn_still_does_never_reaches_the_panel() {
    let world = World::new("resume").await;
    let agent = world.dispatch("!run true\n!stubborn").await;
    world.agent(&agent.id, Status::Running).await;
    world
        .agents(Command::AttachEvidence(evidence(&world, &agent.id)))
        .await
        .unwrap();
    world.asked("session/prompt").await;
    let mut events = world.hub.subscribe();
    let id = agent.id.clone();
    world
        .agents(Command::Stop { agent: id.clone() })
        .await
        .unwrap();
    world
        .agents(Command::RequestChanges {
            agent: id.clone(),
            gate: None,
            note: "sigue".to_owned(),
        })
        .await
        .unwrap();
    world.agent(&id, Status::Done).await;
    assert_eq!(world.requests("session/cancel").len(), 1);
    while let Ok(event) = events.try_recv() {
        let progress = match &event.1 {
            AnyEvent::Agents(Event::AgentUpserted(agent)) => agent.progress,
            AnyEvent::Agents(Event::AgentProgress { progress, .. }) => *progress,
            _ => None,
        };
        assert_eq!(progress, None, "{event:?}");
    }
}

#[tokio::test]
async fn a_decision_that_cannot_be_saved_is_refused_and_the_gate_stays_open() {
    let world = World::new("resume").await;
    let agent = gated(&world).await;
    let papers = world.data().join("sessions").join(&agent.id);
    let writable = |mode| std::fs::set_permissions(&papers, Permissions::from_mode(mode)).unwrap();
    writable(0o500);
    let approve = Command::ApproveGate {
        agent: agent.id.clone(),
        gate: agent.gate_id(),
    };
    assert!(world.agents(approve.clone()).await.is_err());
    assert_eq!(world.state().agents.agents[0].status, Status::Gate);
    writable(0o700);
    world.agents(approve).await.unwrap();
    world.agent(&agent.id, Status::Done).await;
}

#[tokio::test]
async fn a_pull_request_shows_its_diff_and_its_checks_keep_updating_after_a_restart() {
    let bin = tempfile::tempdir().unwrap();
    let reply = bin.path().join("reply.json");
    let checks = |result: &str| {
        let text = format!(
            r#"{{"number":219,"title":"Webhook","url":"u","headRefName":"work/webhook","baseRefName":"main",
            "additions":1,"deletions":0,"mergeable":"MERGEABLE","updatedAt":"2026-12-21T20:00:00Z",
            "statusCheckRollup":[{{"conclusion":"{result}"}}]}}"#
        );
        std::fs::write(&reply, text).unwrap();
    };
    checks("");
    let mut quick = with_program(bin.path(), "gh", &format!("cat '{}'", reply.display()));
    quick.checks_every = Duration::from_millis(50);

    let world = World::with("resume", quick, |_| {}).await;
    let commit = "git add . && git -c user.name=T -c user.email=t@example.com commit -qm x";
    let task = format!("!run echo hola > saludo.txt && {commit}\n!say Listo.");
    let agent = world.dispatch(&task).await;
    let shown = world.agent(&agent.id, Status::Done).await;
    let Some(Inspector::Pr(pr)) = shown.inspector else {
        panic!("no pull request: {shown:?}");
    };
    assert_eq!((pr.number, pr.checks_passed, pr.checks_total), (219, 0, 1));
    assert_eq!(pr.files.len(), 1);
    assert_eq!(pr.files[0].path, "saludo.txt");

    world.agents(approve(&agent.id)).await.unwrap();
    answered(&world, "got: Approved: PR #219. You can continue.").await;
    let world = world.restart(|_| {}).await;
    checks("SUCCESS");
    world
        .until("the check to pass", |state| {
            match &state.agents.agents[0].inspector {
                Some(Inspector::Pr(pr)) if pr.checks_passed == 1 => Some(()),
                _ => None,
            }
        })
        .await;
    assert!(world.state().agents.agents[0].approved);

    world.script(&format!("!run echo más > otro.txt && {commit}\n!say Otro."));
    world.agents(approve(&agent.id)).await.unwrap();
    assert!(!answered(&world, "Otro.").await.approved);
}

fn evidence(world: &World, agent: &str) -> Box<EvidenceRequest> {
    let shot = world.dir.path().join("after.png");
    std::fs::write(&shot, PNG).unwrap();
    Box::new(EvidenceRequest {
        agent: agent.to_owned(),
        title: "Checkout".to_owned(),
        summary: String::new(),
        before: None,
        after: ShotFile {
            file: shot.display().to_string(),
            label: String::new(),
            caption: String::new(),
        },
        notes: Vec::new(),
    })
}

#[tokio::test]
async fn reports_and_evidence_show_in_the_panel_and_the_image_is_served() {
    let world = World::new("resume").await;
    let agent = world.dispatch("!wait").await;
    let shot = world.dir.path().join("after.png");
    std::fs::write(&shot, PNG).unwrap();
    world
        .agents(Command::Report {
            agent: agent.id.clone(),
            progress: Some(140),
            output: Some("casi  listo".to_owned()),
        })
        .await
        .unwrap();
    assert_eq!(world.state().agents.agents[0].progress, Some(100));
    let evidence = |file: &std::path::Path| {
        Command::AttachEvidence(Box::new(EvidenceRequest {
            agent: agent.id.clone(),
            title: "Checkout a 390px".to_owned(),
            summary: "Sin overflow".to_owned(),
            before: None,
            after: ShotFile {
                file: file.display().to_string(),
                label: "0px".to_owned(),
                caption: "CTA completo".to_owned(),
            },
            notes: Vec::new(),
        }))
    };
    world.agents(evidence(&shot)).await.unwrap();
    let shown = world.state().agents.agents[0].clone();
    let Some(Inspector::Visual(visual)) = shown.inspector else {
        panic!("no evidence");
    };
    assert_eq!((visual.after.width, visual.after.height), (390, 844));
    let stored = world.data().join("evidence").join(&agent.id);
    let name = visual.after.path.rsplit('/').next().unwrap();
    assert_eq!(std::fs::read(stored.join(name)).unwrap(), PNG);

    let text = world.dir.path().join("notes.png");
    std::fs::write(&text, "not an image").unwrap();
    assert!(world.agents(evidence(&text)).await.is_err());
}

#[tokio::test]
async fn an_agent_cut_by_a_restart_continues_in_its_session() {
    let world = World::new("resume").await;
    let agent = world.dispatch("!run true\n!wait").await;
    world
        .until("the agent to work", |_| {
            (!world.prompts().is_empty()).then_some(())
        })
        .await;
    world.agent(&agent.id, Status::Running).await;
    let world = world.restart(|_| {}).await;
    world.agent(&agent.id, Status::Done).await;
    assert_eq!(world.prompts().pop().unwrap(), "Continue.");
    assert_eq!(world.requests("session/new").len(), 1);
}

#[tokio::test]
async fn dismiss_removes_a_clean_worktree_and_keeps_one_with_unsaved_work() {
    let world = World::new("resume").await;
    let clean = world.dispatch("nothing").await;
    let dirty = world.dispatch("!run echo x > new.txt").await;
    for agent in [&clean, &dirty] {
        world.agent(&agent.id, Status::Done).await;
        world
            .agents(Command::Dismiss {
                agent: agent.id.clone(),
            })
            .await
            .unwrap();
    }
    assert!(world.state().agents.agents.is_empty());
    let trees = world.data().join("worktrees/shield");
    tokio::time::timeout(support::LIMIT, async {
        while trees.join(&clean.id).exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the clean worktree is removed");
    assert!(trees.join(&dirty.id).join("new.txt").is_file());
}

#[tokio::test]
async fn a_repository_without_commits_is_worked_on_in_its_own_folder_and_never_removed() {
    let folder = tempfile::tempdir().unwrap();
    let main = folder.path().join("main");
    std::fs::create_dir(&main).unwrap();
    git(&main, &["init", "--quiet", "--initial-branch=main"]);
    git(
        &main,
        &["worktree", "add", "--quiet", "--orphan", "../shop"],
    );
    let shop = folder.path().join("shop");
    std::fs::write(shop.join("notes.md"), "mine\n").unwrap();
    let path = shop.display().to_string();
    let world = World::with("resume", options(), |state| {
        state.settings.projects[0].path = path.clone();
    })
    .await;
    let agent = world.dispatch("!say Listo.").await;
    world.agent(&agent.id, Status::Done).await;
    assert_eq!(world.requests("session/new")[0]["cwd"], path);

    let open = |paths: &[&str]| {
        Command::OpenGate(Box::new(GateRequest {
            agent: agent.id.clone(),
            title: "Primer archivo".to_owned(),
            summary: String::new(),
            facts: Vec::new(),
            paths: paths.iter().map(|path| (*path).to_owned()).collect(),
        }))
    };
    let untouched = world.agents(open(&["notes.md"])).await.unwrap_err();
    assert!(
        untouched.to_string().contains("have no changes"),
        "{untouched}"
    );
    for committed in [false, true] {
        std::fs::write(shop.join("index.html"), "hola\n").unwrap();
        if committed {
            git(&shop, &["add", "."]);
            git(&shop, &["commit", "--quiet", "-m", "first"]);
        }
        world.agents(open(&[])).await.unwrap();
        let gate = world.agent(&agent.id, Status::Gate).await;
        let Some(Inspector::Gate(gate)) = gate.inspector else {
            panic!("no gate: {:?}", gate.inspector);
        };
        assert_eq!((gate.files.len(), gate.files[0].additions), (1, 1));
    }

    let later = world.dispatch("!say Listo.").await;
    world.agent(&later.id, Status::Done).await;
    let own = world.data().join("worktrees/shield").join(&later.id);
    assert!(own.join("index.html").is_file());
    for agent in [agent.id, later.id] {
        world.agents(Command::Dismiss { agent }).await.unwrap();
    }
    world
        .until("the worktree to be removed", |_| {
            (!own.exists()).then_some(())
        })
        .await;
    world.stop().await;
    assert!(shop.join("index.html").is_file());
}

#[tokio::test]
async fn a_folder_without_git_runs_in_place_and_handles_git_only_commands_cleanly() {
    let plain = tempfile::tempdir().unwrap();
    let keep = plain.path().join("notes.txt");
    std::fs::write(&keep, "keep me").unwrap();
    let path = plain.path().display().to_string();
    let world = World::with("resume", options(), |state| {
        state.settings.projects[0].path = path;
    })
    .await;
    let agent = world.dispatch("!say Ready in non-git folder.").await;
    let done = world.agent(&agent.id, Status::Done).await;
    assert_eq!(done.answer, "Ready in non-git folder.");

    // Opening a gate with or without paths succeeds with empty diffs (no Git failure)
    world
        .agents(Command::OpenGate(Box::new(GateRequest {
            agent: agent.id.clone(),
            title: "Confirm non-git action".into(),
            summary: "Check before applying".into(),
            facts: Vec::new(),
            paths: vec!["notes.txt".into()],
        })))
        .await
        .unwrap();
    let gated = world.agent(&agent.id, Status::Gate).await;
    assert!(matches!(
        gated.inspector,
        Some(Inspector::Gate(gate)) if gate.files.is_empty()
    ));

    // AttachPr returns a clean refusal without crashing
    assert!(
        world
            .agents(Command::AttachPr {
                agent: agent.id.clone(),
            })
            .await
            .is_err()
    );

    // Dismissing leaves the non-Git project folder and its files untouched
    world
        .agents(Command::Dismiss {
            agent: agent.id.clone(),
        })
        .await
        .unwrap();
    assert!(keep.is_file());
    assert_eq!(std::fs::read_to_string(&keep).unwrap(), "keep me");
}

#[tokio::test]
async fn a_stop_while_the_pull_request_is_read_also_ends_a_forgotten_server() {
    let bin = tempfile::tempdir().unwrap();
    let script = format!(
        "touch '{0}/reading'; while [ ! -f '{0}/go' ]; do sleep 0.02; done",
        bin.path().display()
    );
    let options = Options {
        command_wait: Duration::ZERO,
        ..with_program(bin.path(), "gh", &script)
    };
    let world = World::with("resume", options, |_| {}).await;
    let task = "!busy\n!tasks server\n!say Listo.\n!result\n!answer\n!idle\n!until never";
    let id = world.dispatch(task).await.id;
    exists(&world, bin.path().join("reading")).await;
    let session = world.record(&id)["session"].as_str().unwrap().to_owned();
    world
        .agents(Command::Stop { agent: id.clone() })
        .await
        .unwrap();
    std::fs::write(bin.path().join("go"), "").unwrap();
    world.gone(session.split('-').next().unwrap()).await;
    assert_eq!(world.state().agents.agents[0].status, Status::Failed);
}

#[tokio::test]
async fn invoke_subagent_tool_calls_nest_and_settle_as_subagents() {
    let world = World::new("resume").await;
    let script = "\
!toolsub start invoke_subagent c1 Codebase Researcher
!toolsub progress c1
!toolsub done c1
!toolsub start task c2 Audit SQL
!toolsub fail c2
!toolsub start invoke_subagent c3 Hanging Worker
!say Listo.";
    let agent = world.dispatch(script).await;
    world.agent(&agent.id, Status::Done).await;

    let state = world.state();
    let children: Vec<_> = state.agents.subagents(&agent.id).collect();
    assert_eq!(children.len(), 3, "{children:?}");

    let find = |task: &str| {
        children
            .iter()
            .find(|child| child.task == task)
            .unwrap_or_else(|| panic!("missing child {task}: {children:?}"))
    };
    let done_child = find("Codebase Researcher · work");
    assert_eq!(done_child.status, Status::Done);
    assert!(done_child.finished_at.is_some());
    assert_eq!(done_child.parent.as_deref(), Some(agent.id.as_str()));

    let failed_child = find("Audit SQL");
    assert_eq!(failed_child.status, Status::Failed);
    assert!(failed_child.finished_at.is_some());

    let released_child = find("Hanging Worker · work");
    assert_eq!(released_child.status, Status::Done);
    assert!(released_child.finished_at.is_some());
}

#[tokio::test]
async fn hanging_synthetic_subagent_fails_when_parent_is_stopped() {
    let world = World::new("resume").await;
    let agent = world
        .dispatch("!toolsub start invoke_subagent c1 Deep Search\n!wait")
        .await;
    let running_child = world
        .until("running synthetic subagent", |state| {
            state
                .agents
                .subagents(&agent.id)
                .find(|child| child.task == "Deep Search · work" && child.status == Status::Running)
                .cloned()
        })
        .await;
    assert_eq!(running_child.parent.as_deref(), Some(agent.id.as_str()));

    world
        .agents(Command::Stop {
            agent: agent.id.clone(),
        })
        .await
        .unwrap();
    world.agent(&agent.id, Status::Failed).await;

    let child = world
        .until("failed synthetic subagent", |state| {
            state
                .agents
                .subagents(&agent.id)
                .find(|child| child.id == running_child.id && child.status == Status::Failed)
                .cloned()
        })
        .await;
    assert!(child.finished_at.is_some());
}

#[tokio::test]
async fn finished_deployed_agents_auto_archive_and_stay_resumable_and_dismissible() {
    let world = World::new("resume").await;
    let agent = world.dispatch("!say All done.").await;
    let done = world.agent(&agent.id, Status::Done).await;
    assert!(done.archived);
    assert!(!done.recovered);
    assert!(!done.is_active_in_panel());
    assert!(done.finished_at.is_some());
    assert_eq!(done.answer, "All done.");

    // Recovering without text brings the finished agent back into the active panel.
    world
        .agents(Command::Resume {
            agent: agent.id.clone(),
            text: None,
        })
        .await
        .unwrap();
    let recovered = world
        .state()
        .agents
        .agents
        .iter()
        .find(|a| a.id == agent.id)
        .cloned()
        .unwrap();
    assert!(!recovered.archived);
    assert!(recovered.recovered);
    assert!(recovered.is_active_in_panel());

    // Explicit dismiss removes the agent from workspace state altogether.
    world
        .agents(Command::Dismiss {
            agent: agent.id.clone(),
        })
        .await
        .unwrap();
    assert!(world.state().agents.agents.is_empty());
}

#[tokio::test]
async fn real_subagent_activity_streams_and_clears_on_completion() {
    let world = World::new("resume").await;
    let agent = world
        .dispatch("!realsub sub-act running Reviewer\n!subact sub-act /repo/src/auth.rs\n!wait")
        .await;
    let child = world
        .until("subagent with live activity", |state| {
            state
                .agents
                .subagents(&agent.id)
                .find(|c| c.task == "Reviewer" && c.activity.is_some())
                .cloned()
        })
        .await;
    assert_eq!(
        child.activity.as_ref().and_then(|a| a.target.as_deref()),
        Some("auth.rs")
    );
    world
        .agents(Command::Stop {
            agent: agent.id.clone(),
        })
        .await
        .unwrap();
    let settled = world
        .until("subagent activity cleared", |state| {
            state
                .agents
                .subagents(&agent.id)
                .find(|c| c.id == child.id && c.status == Status::Failed && c.activity.is_none())
                .cloned()
        })
        .await;
    assert!(settled.finished_at.is_some());
}

#[tokio::test]
async fn synthetic_and_real_subagent_updates_never_duplicate_children() {
    let world = World::new("resume").await;
    let script = "\
!toolsub start invoke_subagent same-1 SameId
!realsub same-1 running SameId
!realsub same-1 done
!toolsub done same-1
!toolsub start task diff-tool DiffId
!realsub diff-ses running DiffId
!realsub diff-ses done
!toolsub done diff-tool
!realsub real-first running RealFirst
!toolsub start subagent tool-after RealFirst
!realsub real-first done
!toolsub done tool-after
!say Listo.";
    let agent = world.dispatch(script).await;
    world.agent(&agent.id, Status::Done).await;

    let state = world.state();
    let mut children: Vec<_> = state
        .agents
        .subagents(&agent.id)
        .map(|child| (child.task.as_str(), child.status))
        .collect();
    children.sort_by_key(|(task, _)| *task);
    assert_eq!(
        children,
        vec![
            ("DiffId", Status::Done),
            ("RealFirst", Status::Done),
            ("SameId", Status::Done),
        ]
    );
}

#[tokio::test]
async fn bot_lifecycle_memory_and_scheduled_task_execution() {
    let world = World::new("resume").await;

    world
        .agents(Command::UpsertBot(Box::new(
            mh_protocol::agents::BotInput {
                id: Some("bot-sol".into()),
                name: "Sol".into(),
                role: "Growth analyst".into(),
                folder: "shield".into(),
                provider: "anthropic".into(),
                model: Some("claude-sonnet-4.5".into()),
                effort: Some("high".into()),
                shape: "flower".into(),
                color: "#b494f0".into(),
                expression: "neutral".into(),
                soul: "Concise and analytical.".into(),
                instructions: "Track metrics.".into(),
                notifications: true,
                paused: None,
                ..Default::default()
            },
        )))
        .await
        .unwrap();

    let state = world.state();
    assert_eq!(state.agents.bots().count(), 1);
    assert_eq!(state.agents.top_level().count(), 0);

    // Add & update memory
    world
        .agents(Command::UpsertBotMemory {
            bot: "bot-sol".into(),
            id: Some("mem-1".into()),
            text: "Exclude QA signups.".into(),
            source: Some(mh_protocol::agents::MemorySource::Owner),
            category: None,
            from_agent: None,
        })
        .await
        .unwrap();
    assert_eq!(
        world
            .state()
            .agents
            .bots()
            .next()
            .unwrap()
            .bot
            .as_ref()
            .unwrap()
            .memories
            .len(),
        1
    );

    // Direct message to bot runs persistent session in place
    world
        .agents(Command::SendMessage {
            agent: "bot-sol".into(),
            text: "!say Metrics look steady.".into(),
            attachments: Vec::new(),
            reply_to: None,
        })
        .await
        .unwrap();
    world
        .until("bot reply", |state| {
            let bot = state.agents.bots().find(|b| b.id == "bot-sol")?;
            bot.messages
                .iter()
                .any(|m| {
                    m.sender == mh_protocol::agents::AgentMessageSender::Agent
                        && m.text.contains("Metrics look steady.")
                })
                .then_some(())
        })
        .await;

    // Create & run scheduled task now
    world
        .agents(Command::UpsertScheduledTask(Box::new(
            mh_protocol::agents::ScheduledTaskInput {
                id: Some("task-sol-daily".into()),
                name: "Morning recap".into(),
                prompt: "!say Daily funnel up 12%.".into(),
                target: mh_protocol::agents::TaskTarget::Bot {
                    bot_id: "bot-sol".into(),
                },
                agent_profile: None,
                schedule: mh_protocol::agents::TaskSchedule::default(),
                enabled: true,
                notify: true,
            },
        )))
        .await
        .unwrap();
    world
        .agents(Command::RunScheduledTaskNow {
            id: "task-sol-daily".into(),
        })
        .await
        .unwrap();
    world
        .until(
            "scheduled task completes with notice and run record",
            |state| {
                let task = state
                    .agents
                    .scheduled_tasks
                    .iter()
                    .find(|t| t.id == "task-sol-daily")?;
                let run = task.runs.first()?;
                (run.status == mh_protocol::agents::RunStatus::Done
                    && run.excerpt.contains("Daily funnel up 12%."))
                .then_some(())
            },
        )
        .await;
    let bot = world
        .state()
        .agents
        .bots()
        .find(|b| b.id == "bot-sol")
        .unwrap()
        .clone();
    assert!(
        bot.messages.iter().any(|m| m.scheduled_run.is_some()),
        "scheduled run notice should appear in bot chat"
    );

    // Monthly multi-day task validates days (1..=31) and preserves configured days sorted/deduped
    let bad_monthly_err = world
        .agents(Command::UpsertScheduledTask(Box::new(
            mh_protocol::agents::ScheduledTaskInput {
                id: Some("task-bad-monthly".into()),
                name: "Bad monthly".into(),
                prompt: "Run".into(),
                target: mh_protocol::agents::TaskTarget::Bot {
                    bot_id: "bot-sol".into(),
                },
                agent_profile: None,
                schedule: mh_protocol::agents::TaskSchedule {
                    preset: mh_protocol::agents::SchedulePreset::Monthly,
                    days: vec![0, 32],
                    ..Default::default()
                },
                enabled: true,
                notify: true,
            },
        )))
        .await
        .unwrap_err();
    assert!(
        bad_monthly_err.to_string().contains("1 and 31"),
        "{bad_monthly_err}"
    );
    let bad_weekday_err = world
        .agents(Command::UpsertScheduledTask(Box::new(
            mh_protocol::agents::ScheduledTaskInput {
                id: Some("task-bad-weekday".into()),
                name: "Bad weekday".into(),
                prompt: "Run".into(),
                target: mh_protocol::agents::TaskTarget::Bot {
                    bot_id: "bot-sol".into(),
                },
                agent_profile: None,
                schedule: mh_protocol::agents::TaskSchedule {
                    preset: mh_protocol::agents::SchedulePreset::Weekly,
                    days: vec![7],
                    ..Default::default()
                },
                enabled: true,
                notify: true,
            },
        )))
        .await
        .unwrap_err();
    assert!(
        bad_weekday_err.to_string().contains("0 and 6"),
        "{bad_weekday_err}"
    );
    world
        .agents(Command::UpsertScheduledTask(Box::new(
            mh_protocol::agents::ScheduledTaskInput {
                id: Some("task-sol-payroll".into()),
                name: "Payroll".into(),
                prompt: "!say Payroll checked.".into(),
                target: mh_protocol::agents::TaskTarget::Bot {
                    bot_id: "bot-sol".into(),
                },
                agent_profile: None,
                schedule: mh_protocol::agents::TaskSchedule {
                    preset: mh_protocol::agents::SchedulePreset::Monthly,
                    days: vec![30, 15, 30],
                    hour: 9,
                    minute: 0,
                    interval_hours: None,
                    window_start_hour: None,
                    window_end_hour: None,
                    timezone: "America/Mexico_City".into(),
                },
                enabled: true,
                notify: true,
            },
        )))
        .await
        .unwrap();
    let payroll = world
        .state()
        .agents
        .scheduled_tasks
        .iter()
        .find(|t| t.id == "task-sol-payroll")
        .unwrap()
        .clone();
    assert_eq!(payroll.schedule.days, vec![15, 30]);
    assert!(payroll.next_run_at.is_some());

    // Pause bot -> direct messages refused
    world
        .agents(Command::SetBotPaused {
            id: "bot-sol".into(),
            paused: true,
        })
        .await
        .unwrap();
    assert!(
        world
            .agents(Command::SendMessage {
                agent: "bot-sol".into(),
                text: "Hello?".into(),
                attachments: Vec::new(),
                reply_to: None,
            })
            .await
            .is_err()
    );

    // Remove memory & task & bot
    world
        .agents(Command::RemoveBotMemory {
            bot: "bot-sol".into(),
            id: "mem-1".into(),
        })
        .await
        .unwrap();
    world
        .agents(Command::RemoveScheduledTask {
            id: "task-sol-daily".into(),
        })
        .await
        .unwrap();
    world
        .agents(Command::RemoveBot {
            id: "bot-sol".into(),
        })
        .await
        .unwrap();
    assert_eq!(world.state().agents.bots().count(), 0);
}

#[tokio::test]
async fn bot_group_mentions_no_reply_and_supervisor_wake() {
    let world = World::new("resume").await;

    for (id, name) in [("bot-sol", "Sol"), ("bot-vera", "Vera")] {
        world
            .agents(Command::UpsertBot(Box::new(
                mh_protocol::agents::BotInput {
                    id: Some(id.into()),
                    name: name.into(),
                    role: "Analyst".into(),
                    folder: "shield".into(),
                    provider: "anthropic".into(),
                    model: None,
                    effort: None,
                    shape: "flower".into(),
                    color: "#b494f0".into(),
                    expression: "neutral".into(),
                    soul: String::new(),
                    instructions: String::new(),
                    notifications: true,
                    paused: None,
                    ..Default::default()
                },
            )))
            .await
            .unwrap();
    }

    world
        .agents(Command::UpsertGroup {
            id: Some("growth".into()),
            name: "Growth".into(),
            members: vec!["bot-sol".into(), "bot-vera".into()],
            chief: Some("bot-vera".into()),
            rules: Some("Only mentioned bots reply.".into()),
            project: Some("shield".into()),
            is_bot_group: true,
            notifications: Some(true),
        })
        .await
        .unwrap();

    // Mention only @Sol; Sol replies and then supervisor Vera wakes once.
    world
        .agents(group_send("growth", "@Sol\n!say Sol report ready."))
        .await
        .unwrap();

    world
        .until("Sol replied and supervisor Vera woke once", |state| {
            let grp = state.agents.bot_groups().find(|g| g.id == "growth")?;
            let sol_replied = grp.messages.iter().any(|m| {
                matches!(
                    &m.sender,
                    mh_protocol::agents::GroupSender::Agent { id, .. } if id == "bot-sol"
                ) && m.text.contains("Sol report ready.")
            });
            let vera_woke = grp.messages.iter().any(|m| {
                matches!(
                    &m.sender,
                    mh_protocol::agents::GroupSender::Agent { id, .. } if id == "bot-vera"
                )
            });
            (sol_replied && vera_woke).then_some(())
        })
        .await;

    // Mention @Sol with [NO_REPLY] followed by a normal reply to deterministically ensure
    // the [NO_REPLY] turn completed and was suppressed from group chat.
    let before = world
        .state()
        .agents
        .bot_groups()
        .find(|g| g.id == "growth")
        .unwrap()
        .messages
        .len();
    world
        .agents(group_send("growth", "@Sol\n!say [NO_REPLY]"))
        .await
        .unwrap();
    world
        .agents(group_send(
            "growth",
            "@Sol\n!say Follow-up after silent turn.",
        ))
        .await
        .unwrap();
    world
        .until("Follow-up reply posted after silent turn", |state| {
            let grp = state.agents.bot_groups().find(|g| g.id == "growth")?;
            grp.messages[before..]
                .iter()
                .any(|m| {
                    matches!(
                        &m.sender,
                        mh_protocol::agents::GroupSender::Agent { id, .. } if id == "bot-sol"
                    ) && m.text.contains("Follow-up after silent turn.")
                })
                .then_some(())
        })
        .await;
    let grp = world
        .state()
        .agents
        .bot_groups()
        .find(|g| g.id == "growth")
        .unwrap()
        .clone();
    assert!(
        !grp.messages[before..].iter().any(|m| {
            !matches!(m.sender, mh_protocol::agents::GroupSender::Owner)
                && m.text.contains("[NO_REPLY]")
        }),
        "[NO_REPLY] must be suppressed from group chat"
    );

    // Removing a bot strips it from bot group members and supervisor
    world
        .agents(Command::RemoveBot {
            id: "bot-vera".into(),
        })
        .await
        .unwrap();
    let updated_grp = world
        .state()
        .agents
        .bot_groups()
        .find(|g| g.id == "growth")
        .unwrap()
        .clone();
    assert!(!updated_grp.members.contains(&"bot-vera".to_owned()));
    assert_eq!(updated_grp.chief, None);
}

#[tokio::test]
async fn bots_reordering_pinned_isolation_and_group_assignment_stay_consistent() {
    use mh_protocol::agents::{
        BotInput, BotListItem, SchedulePreset, ScheduledTaskInput, TaskSchedule, TaskTarget,
    };

    let world = World::new("resume").await;
    let mk_bot = |id: &str, name: &str| {
        Command::UpsertBot(Box::new(BotInput {
            id: Some(id.into()),
            name: name.into(),
            role: "Helper".into(),
            folder: "shield".into(),
            provider: "anthropic".into(),
            model: None,
            effort: None,
            shape: "flower".into(),
            color: "#b494f0".into(),
            expression: "neutral".into(),
            soul: String::new(),
            instructions: String::new(),
            notifications: true,
            paused: Some(false),
            ..Default::default()
        }))
    };
    for (id, name) in [
        ("bot-a", "Alpha"),
        ("bot-b", "Beta"),
        ("bot-c", "Gamma"),
        ("bot-d", "Delta"),
    ] {
        world.agents(mk_bot(id, name)).await.unwrap();
    }

    // Create two bot groups: grp-1 (pinned) and grp-2 (unpinned)
    world
        .agents(Command::UpsertGroup {
            id: Some("grp-1".into()),
            name: "Group One".into(),
            members: vec!["bot-a".into(), "bot-b".into()],
            chief: Some("bot-a".into()),
            rules: None,
            project: Some("shield".into()),
            is_bot_group: true,
            notifications: Some(true),
        })
        .await
        .unwrap();
    world
        .agents(Command::SetGroupPinned {
            id: "grp-1".into(),
            pinned: true,
        })
        .await
        .unwrap();
    world
        .agents(Command::SetBotPinned {
            id: "bot-c".into(),
            pinned: true,
        })
        .await
        .unwrap();
    world
        .agents(Command::UpsertGroup {
            id: Some("grp-2".into()),
            name: "Group Two".into(),
            members: Vec::new(),
            chief: None,
            rules: None,
            project: Some("shield".into()),
            is_bot_group: true,
            notifications: Some(true),
        })
        .await
        .unwrap();

    // Reorder within pinned: persists pinned_bots_order cleanly without touching unpinned
    world
        .agents(Command::ReorderBots {
            pinned: true,
            items: vec![
                BotListItem::Bot { id: "bot-c".into() },
                BotListItem::Group { id: "grp-1".into() },
            ],
        })
        .await
        .unwrap();
    assert_eq!(
        world.state().agents.pinned_bots_order,
        vec![
            BotListItem::Bot { id: "bot-c".into() },
            BotListItem::Group { id: "grp-1".into() },
        ]
    );
    // Activity-based ordering puts the item with the most recent activity first;
    // grp-1 was pinned after bot-c was created so its updated_at >= bot-c.started_at.
    let pinned_items = world.state().agents.ordered_bot_items(true);
    assert_eq!(pinned_items.len(), 2);
    assert!(pinned_items.contains(&BotListItem::Bot { id: "bot-c".into() }));
    assert!(pinned_items.contains(&BotListItem::Group { id: "grp-1".into() }));

    // Reordering across pinned/unpinned MUST fail
    let cross = world
        .agents(Command::ReorderBots {
            pinned: false,
            items: vec![
                BotListItem::Bot { id: "bot-c".into() },
                BotListItem::Bot { id: "bot-d".into() },
            ],
        })
        .await;
    assert!(cross.is_err(), "cross-section reorder must be refused");

    // Reorder within unpinned: persists unpinned_bots_order while pinned_bots_order stays intact
    world
        .agents(Command::ReorderBots {
            pinned: false,
            items: vec![
                BotListItem::Bot { id: "bot-d".into() },
                BotListItem::Group { id: "grp-2".into() },
            ],
        })
        .await
        .unwrap();
    assert_eq!(
        world.state().agents.unpinned_bots_order,
        vec![
            BotListItem::Bot { id: "bot-d".into() },
            BotListItem::Group { id: "grp-2".into() },
        ]
    );
    assert_eq!(
        world.state().agents.pinned_bots_order,
        vec![
            BotListItem::Bot { id: "bot-c".into() },
            BotListItem::Group { id: "grp-1".into() },
        ]
    );
    let unpinned_items = world.state().agents.ordered_bot_items(false);
    assert_eq!(unpinned_items.len(), 2);
    assert!(unpinned_items.contains(&BotListItem::Bot { id: "bot-d".into() }));
    assert!(unpinned_items.contains(&BotListItem::Group { id: "grp-2".into() }));

    // Assign loose bot-d into grp-1 at position 0, then reorder members
    world
        .agents(Command::AssignBotToGroup {
            bot: "bot-d".into(),
            group: "grp-1".into(),
            position: Some(0),
        })
        .await
        .unwrap();
    let grp1 = world
        .state()
        .agents
        .bot_groups()
        .find(|g| g.id == "grp-1")
        .unwrap()
        .clone();
    assert_eq!(grp1.members, ["bot-d", "bot-a", "bot-b"]);

    world
        .agents(Command::ReorderGroupMembers {
            group: "grp-1".into(),
            members: vec!["bot-b".into(), "bot-a".into(), "bot-d".into()],
        })
        .await
        .unwrap();
    let grp1 = world
        .state()
        .agents
        .bot_groups()
        .find(|g| g.id == "grp-1")
        .unwrap()
        .clone();
    assert_eq!(grp1.members, ["bot-b", "bot-a", "bot-d"]);

    // Add a sole-assignee task for bot-a and a shared task for [bot-a, bot-b]
    let schedule = TaskSchedule {
        preset: SchedulePreset::Daily,
        days: vec![0, 1, 2, 3, 4, 5, 6],
        hour: 9,
        minute: 0,
        interval_hours: None,
        window_start_hour: None,
        window_end_hour: None,
        timezone: "CDMX".into(),
    };
    world
        .agents(Command::UpsertScheduledTask(Box::new(ScheduledTaskInput {
            id: Some("task-sole".into()),
            name: "Alpha recap".into(),
            prompt: "Recap".into(),
            target: TaskTarget::Group {
                group_id: "grp-1".into(),
                assignees: vec!["bot-a".into()],
            },
            agent_profile: None,
            schedule: schedule.clone(),
            enabled: true,
            notify: true,
        })))
        .await
        .unwrap();
    world
        .agents(Command::UpsertScheduledTask(Box::new(ScheduledTaskInput {
            id: Some("task-shared".into()),
            name: "Pair sync".into(),
            prompt: "Sync".into(),
            target: TaskTarget::Group {
                group_id: "grp-1".into(),
                assignees: vec!["bot-a".into(), "bot-b".into()],
            },
            agent_profile: None,
            schedule,
            enabled: true,
            notify: true,
        })))
        .await
        .unwrap();

    // Remove bot-a (Supervisor + sole assignee + shared assignee) -> state stays consistent
    world
        .agents(Command::RemoveBotFromGroup {
            bot: "bot-a".into(),
            group: "grp-1".into(),
        })
        .await
        .unwrap();
    let state = world.state();
    let grp1 = state.agents.bot_groups().find(|g| g.id == "grp-1").unwrap();
    assert_eq!(grp1.members, ["bot-b", "bot-d"]);
    assert_eq!(grp1.chief, None);
    let sole = state
        .agents
        .scheduled_tasks
        .iter()
        .find(|t| t.id == "task-sole")
        .unwrap();
    assert!(
        !sole.enabled,
        "sole-assignee task must pause when bot leaves"
    );
    assert_eq!(sole.next_run_at, None);
    assert!(matches!(
        &sole.target,
        TaskTarget::Group { assignees, .. } if assignees.is_empty()
    ));
    let shared = state
        .agents
        .scheduled_tasks
        .iter()
        .find(|t| t.id == "task-shared")
        .unwrap();
    assert!(
        shared.enabled,
        "shared task stays enabled for remaining assignee"
    );
    assert!(matches!(
        &shared.target,
        TaskTarget::Group { assignees, .. } if assignees == &["bot-b"]
    ));

    // Assigning bot-d already pruned it from unpinned_bots_order
    assert!(
        !state
            .agents
            .unpinned_bots_order
            .contains(&BotListItem::Bot { id: "bot-d".into() })
    );

    // Unpinning bot-c prunes it from pinned_bots_order
    world
        .agents(Command::SetBotPinned {
            id: "bot-c".into(),
            pinned: false,
        })
        .await
        .unwrap();
    assert!(
        !world
            .state()
            .agents
            .pinned_bots_order
            .contains(&BotListItem::Bot { id: "bot-c".into() })
    );

    // Group-wide task pauses when last member leaves
    world
        .agents(Command::AssignBotToGroup {
            bot: "bot-c".into(),
            group: "grp-2".into(),
            position: None,
        })
        .await
        .unwrap();
    let grp2_sched = TaskSchedule {
        preset: SchedulePreset::Daily,
        days: vec![0, 1, 2, 3, 4, 5, 6],
        hour: 10,
        minute: 0,
        interval_hours: None,
        window_start_hour: None,
        window_end_hour: None,
        timezone: "CDMX".into(),
    };
    world
        .agents(Command::UpsertScheduledTask(Box::new(ScheduledTaskInput {
            id: Some("task-grp2-all".into()),
            name: "All hands".into(),
            prompt: "Check in".into(),
            target: TaskTarget::Group {
                group_id: "grp-2".into(),
                assignees: Vec::new(),
            },
            agent_profile: None,
            schedule: grp2_sched,
            enabled: true,
            notify: true,
        })))
        .await
        .unwrap();
    world
        .agents(Command::RemoveBotFromGroup {
            bot: "bot-c".into(),
            group: "grp-2".into(),
        })
        .await
        .unwrap();
    let grp2_task = world
        .state()
        .agents
        .scheduled_tasks
        .iter()
        .find(|t| t.id == "task-grp2-all")
        .unwrap()
        .clone();
    assert!(
        !grp2_task.enabled,
        "last-member removal must pause group-wide task"
    );
    assert_eq!(grp2_task.next_run_at, None);

    // RemoveBot also pauses sole-assignee tasks cleanly (bot-b is sole remaining assignee of task-shared)
    world
        .agents(Command::RemoveBot { id: "bot-b".into() })
        .await
        .unwrap();
    let after_del = world
        .state()
        .agents
        .scheduled_tasks
        .iter()
        .find(|t| t.id == "task-shared")
        .unwrap()
        .clone();
    assert!(
        !after_del.enabled,
        "RemoveBot must pause a task when its sole remaining assignee is deleted"
    );
    assert_eq!(after_del.next_run_at, None);
}

#[tokio::test]
async fn bot_supervisor_sends_group_message_wakes_mentioned_bots_and_gets_closing() {
    let world = World::new("resume").await;
    for (id, name, role) in [
        ("bot-nora", "Nora", "Supervisor"),
        ("bot-teo", "Teo", "Copy"),
        ("bot-pulso", "Pulso", "Analytics"),
        ("bot-enlace", "Enlace", "Distribution"),
    ] {
        world
            .agents(Command::UpsertBot(Box::new(
                mh_protocol::agents::BotInput {
                    id: Some(id.into()),
                    name: name.into(),
                    role: role.into(),
                    folder: "shield".into(),
                    provider: "google".into(),
                    model: None,
                    effort: None,
                    shape: "flower".into(),
                    color: "#b494f0".into(),
                    expression: "neutral".into(),
                    soul: String::new(),
                    instructions: String::new(),
                    notifications: true,
                    paused: None,
                    ..Default::default()
                },
            )))
            .await
            .unwrap();
    }

    world
        .agents(Command::UpsertGroup {
            id: Some("nougat-contenido".into()),
            name: "Nougat Contenido".into(),
            members: vec![
                "bot-nora".into(),
                "bot-teo".into(),
                "bot-pulso".into(),
                "bot-enlace".into(),
            ],
            chief: Some("bot-nora".into()),
            rules: Some("Coordinate weekly content.".into()),
            project: Some("shield".into()),
            is_bot_group: true,
            notifications: Some(true),
        })
        .await
        .unwrap();

    // Verify protocol membership recognizes Nora as Group Chief/Supervisor despite bot.group == None.
    let snapshot = world.state();
    let group = snapshot
        .agents
        .bot_groups()
        .find(|g| g.id == "nougat-contenido")
        .unwrap();
    let nora = snapshot
        .agents
        .agents
        .iter()
        .find(|a| a.id == "bot-nora")
        .unwrap();
    assert_eq!(nora.group, None);
    assert!(snapshot.agents.agent_in_group(group, nora));
    assert!(snapshot.agents.agent_is_group_chief(nora, group));
    assert_eq!(
        snapshot
            .agents
            .group_chief_for(group)
            .map(|a| a.id.as_str()),
        Some("bot-nora")
    );

    // Nora sends a group message mentioning @Teo, @Pulso, and @Enlace.
    world
        .agents_from(
            Sender::Agent("bot-nora".into()),
            group_send(
                "nougat-contenido",
                "@Teo @Pulso @Enlace revisen plan-semanal.md\n!say Entendido Nora.",
            ),
        )
        .await
        .unwrap();

    world
        .until(
            "Teo, Pulso, and Enlace replied and Nora received the supervisor closing",
            |state| {
                let grp = state
                    .agents
                    .bot_groups()
                    .find(|g| g.id == "nougat-contenido")?;
                let replied = |bot_id: &str| {
                    grp.messages.iter().any(|m| {
                        matches!(
                            &m.sender,
                            mh_protocol::agents::GroupSender::Agent { id, .. } if id == bot_id
                        ) && m.text.contains("Entendido Nora.")
                    })
                };
                let nora_msgs = grp
                    .messages
                    .iter()
                    .filter(|m| {
                        matches!(
                            &m.sender,
                            mh_protocol::agents::GroupSender::Agent { id, .. } if id == "bot-nora"
                        )
                    })
                    .count();
                // Nora's initial SendGroupMessage + Nora's supervisor closing reply = >= 2.
                (replied("bot-teo")
                    && replied("bot-pulso")
                    && replied("bot-enlace")
                    && nora_msgs >= 2)
                    .then_some(())
            },
        )
        .await;

    // Verify Nora's closing prompt actually contained the supervisor closing header and member replies.
    assert!(
        world.prompts().iter().any(|p| {
            p.contains("Supervisor closing")
                && p.contains("Teo")
                && p.contains("Pulso")
                && p.contains("Enlace")
        }),
        "Nora must receive the supervisor closing prompt with all member replies"
    );

    // Nora posting a plain status note without mentioning other members must NOT broadcast or self-loop.
    let prompts_before = world.prompts().len();
    world
        .agents_from(
            Sender::Agent("bot-nora".into()),
            group_send(
                "nougat-contenido",
                "Plan guardado; @Nora cierra la ronda sin pendientes.",
            ),
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(
        world.prompts().len(),
        prompts_before,
        "supervisor message without mentioning other members must not wake bots or self-loop"
    );
}

#[tokio::test]
async fn omitting_agent_profile_never_falls_back_to_unrelated_saved_profile_and_uses_task_identity()
{
    let world = World::with("resume,system", options(), |state| {
        state.settings.agents = vec![
            mh_protocol::settings::AgentProfile {
                id: "lyddia".into(),
                name: "Lyddia".into(),
                avatar: mh_protocol::settings::Avatar {
                    expression: "happy".into(),
                    shape: "heart".into(),
                    color: "#f094d0".into(),
                },
                provider: "anthropic".into(),
                model: "claude-sonnet-4-5".into(),
                effort: "high".into(),
                instructions: "LYDDIA_ONLY_SECRET_INSTRUCTION".into(),
                default_project: Some("lyddia".into()),
            },
            mh_protocol::settings::AgentProfile {
                id: "shield-default".into(),
                name: "Shield Profile".into(),
                avatar: mh_protocol::settings::Avatar {
                    expression: "calm".into(),
                    shape: "pocket".into(),
                    color: "#8fb3f5".into(),
                },
                provider: "anthropic".into(),
                model: "claude-sonnet-4-5".into(),
                effort: "high".into(),
                instructions: "SHIELD_PROFILE_ONLY_INSTRUCTION".into(),
                default_project: Some("shield".into()),
            },
        ];
    })
    .await;

    // 1. Dispatch two concurrent tasks WITHOUT --agent: neither may grab Lyddia or Shield Profile.
    world
        .agents(Command::Dispatch {
            project: "shield".into(),
            task: "Task 1/11: Audit RLS policies for invoices\n!say Done.".into(),
            provider: None,
            model: None,
            effort: None,
            agent_profile: None,
            name: None,
            avatar: None,
            parent: Some("chief".into()),
        })
        .await
        .unwrap();
    world
        .agents(Command::Dispatch {
            project: "shield".into(),
            task: "Task 2/11: Polish dark sidebar footer layout\n!say Done.".into(),
            provider: None,
            model: None,
            effort: None,
            agent_profile: None,
            name: None,
            avatar: None,
            parent: Some("chief".into()),
        })
        .await
        .unwrap();

    let agents = world.state().agents.agents;
    assert_eq!(agents.len(), 2);
    for agent in &agents {
        assert_eq!(agent.profile_id, None);
        assert_ne!(agent.name, "Lyddia");
        assert_ne!(agent.name, "Shield Profile");
        assert!(
            FOLD_SHAPES.contains(&agent.avatar.shape.as_str()),
            "expected Fold shape, got {:?}",
            agent.avatar
        );
        assert!(agent.avatar.expression.is_some(), "{:?}", agent.avatar);
    }
    assert_eq!(agents[0].name, "Audit RLS Policies");
    assert_eq!(agents[1].name, "Polish Dark Sidebar");
    assert_ne!(agents[0].avatar.shape, agents[1].avatar.shape);

    for a in &agents {
        world.agent(&a.id, Status::Done).await;
    }
    for req in world.requests("session/new") {
        let system = req["systemPrompt"]["content"][0]["text"]
            .as_str()
            .unwrap_or("");
        assert!(
            !system.contains("LYDDIA_ONLY_SECRET_INSTRUCTION"),
            "{system}"
        );
        assert!(
            !system.contains("SHIELD_PROFILE_ONLY_INSTRUCTION"),
            "{system}"
        );
    }

    // 2. Explicit --name and --avatar overrides are honored.
    world
        .agents(Command::Dispatch {
            project: "shield".into(),
            task: "Refactor webhook retries\n!say Done.".into(),
            provider: None,
            model: None,
            effort: None,
            agent_profile: None,
            name: Some("Webhook Retries".into()),
            avatar: Some(Box::new(AgentAvatar {
                shape: "star".into(),
                color: "#f29191".into(),
                expression: Some("excited".into()),
            })),
            parent: Some("chief".into()),
        })
        .await
        .unwrap();
    let custom = world
        .state()
        .agents
        .agents
        .into_iter()
        .find(|a| a.name == "Webhook Retries")
        .expect("custom-named agent deployed");
    assert_eq!(custom.profile_id, None);
    assert_eq!(custom.avatar.shape, "star");
    assert_eq!(custom.avatar.color, "#f29191");
    assert_eq!(custom.avatar.expression.as_deref(), Some("excited"));
    world.agent(&custom.id, Status::Done).await;

    // 3. Explicit legacy agent_profile is ignored (saved agents removed) while
    // --name and --avatar overrides still apply and profile instructions stay unused.
    world
        .agents(Command::Dispatch {
            project: "shield".into(),
            task: "Audit Lyddia funnel\n!say Done.".into(),
            provider: None,
            model: None,
            effort: None,
            agent_profile: Some("lyddia".into()),
            name: Some("Lyddia Funnel".into()),
            avatar: Some(Box::new(AgentAvatar {
                shape: "diamond".into(),
                color: "#91dcf2".into(),
                expression: Some("focused".into()),
            })),
            parent: Some("chief".into()),
        })
        .await
        .unwrap();
    let combined = world
        .state()
        .agents
        .agents
        .into_iter()
        .find(|a| a.name == "Lyddia Funnel")
        .expect("profile + avatar override agent deployed");
    assert_eq!(combined.profile_id, None);
    assert_eq!(combined.avatar.shape, "diamond");
    assert_eq!(combined.avatar.color, "#91dcf2");
    assert_eq!(combined.avatar.expression.as_deref(), Some("focused"));
    world.agent(&combined.id, Status::Done).await;
    assert!(
        world.requests("session/new").iter().all(|req| {
            !req["systemPrompt"]["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .contains("LYDDIA_ONLY_SECRET_INSTRUCTION")
        }),
        "legacy saved profile instructions must never be injected"
    );
}

fn make_bot_cmd(id: &str, name: &str) -> Command {
    Command::UpsertBot(Box::new(mh_protocol::agents::BotInput {
        id: Some(id.into()),
        name: name.into(),
        role: "Orchestrator".into(),
        folder: "shield".into(),
        provider: "google".into(),
        model: None,
        effort: None,
        shape: "flower".into(),
        color: "#b494f0".into(),
        expression: "neutral".into(),
        soul: String::new(),
        instructions: String::new(),
        notifications: true,
        paused: Some(false),
        ..Default::default()
    }))
}

#[tokio::test]
async fn bot_dispatches_agent_and_wakes_once_on_done_without_looping() {
    let world = World::new("resume").await;
    world.agents(make_bot_cmd("bot-ops", "Ops")).await.unwrap();

    // Dispatch from bot identity without explicit parent (tests Sender::Agent -> parent fallback).
    world
        .agents_from(
            Sender::Agent("bot-ops".into()),
            Command::Dispatch {
                project: "shield".into(),
                task: "Audit balances\n!say All balances verified cleanly.".into(),
                provider: None,
                model: None,
                effort: None,
                agent_profile: None,
                parent: None,

                avatar: None,
                name: None,
            },
        )
        .await
        .unwrap();

    let deployed = world
        .state()
        .agents
        .agents
        .iter()
        .find(|a| !a.is_bot())
        .cloned()
        .expect("deployed agent created");
    assert_eq!(
        deployed.parent.as_deref(),
        Some("bot-ops"),
        "bot-dispatched agent must record orchestrating bot as parent"
    );

    world.agent(&deployed.id, Status::Done).await;

    // Parent bot should receive the structured completion notice, wake up, and settle Done.
    world
        .until(
            "parent bot receives completion notice and replies",
            |state| {
                let bot = state.agents.bots().find(|b| b.id == "bot-ops")?;
                let has_notice = bot.messages.iter().any(|m| {
                    m.agent_completion
                        .as_ref()
                        .is_some_and(|n| n.agent_id == deployed.id)
                });
                let has_reply = bot
                    .messages
                    .iter()
                    .any(|m| m.sender == mh_protocol::agents::AgentMessageSender::Agent);
                (has_notice && has_reply && bot.status == Status::Done).then_some(())
            },
        )
        .await;

    let bot = world
        .state()
        .agents
        .bots()
        .find(|b| b.id == "bot-ops")
        .unwrap()
        .clone();
    let notices: Vec<_> = bot
        .messages
        .iter()
        .filter_map(|m| m.agent_completion.as_ref())
        .collect();
    assert_eq!(notices.len(), 1, "expected exactly one completion notice");
    let notice = notices[0];
    assert_eq!(notice.agent_id, deployed.id);
    assert_eq!(notice.agent_name, deployed.name);
    assert_eq!(notice.folder, "shield");
    assert_eq!(notice.task, "Audit balances");
    assert_eq!(notice.status, mh_protocol::agents::RunStatus::Done);
    assert!(notice.duration_ms.is_some());
    assert!(
        notice.summary.contains("All balances verified cleanly."),
        "summary: {}",
        notice.summary
    );

    // Must not pollute bot chat with an Owner message.
    assert!(
        !bot.messages
            .iter()
            .any(|m| m.sender == mh_protocol::agents::AgentMessageSender::Owner),
        "completion notice must not appear as an owner message"
    );

    // Parent bot prompt must contain structured completion details.
    let wake_prompts: Vec<_> = world
        .prompts()
        .into_iter()
        .filter(|p| p.contains("[Deployed agent finished]"))
        .collect();
    assert_eq!(wake_prompts.len(), 1, "parent bot must wake exactly once");
    let prompt = &wake_prompts[0];
    assert!(prompt.contains(&deployed.id), "{prompt}");
    assert!(prompt.contains(&deployed.name), "{prompt}");
    assert!(prompt.contains("#shield"), "{prompt}");
    assert!(prompt.contains("Audit balances"), "{prompt}");
    assert!(prompt.contains("Status: done"), "{prompt}");
    assert!(prompt.contains("Duration:"), "{prompt}");
    assert!(
        prompt.contains("All balances verified cleanly."),
        "{prompt}"
    );

    // Ensure no infinite wakeup loop after the parent bot finishes its own turn.
    tokio::time::sleep(Duration::from_millis(150)).await;
    let wake_prompts_after: Vec<_> = world
        .prompts()
        .into_iter()
        .filter(|p| p.contains("[Deployed agent finished]"))
        .collect();
    assert_eq!(
        wake_prompts_after.len(),
        1,
        "parent bot finishing its review turn must not trigger a wakeup loop"
    );
}

#[tokio::test]
async fn bot_dispatches_agent_and_wakes_once_on_failure() {
    let world = World::new("resume").await;
    world.agents(make_bot_cmd("bot-ops", "Ops")).await.unwrap();

    world
        .agents_from(
            Sender::Agent("bot-ops".into()),
            Command::Dispatch {
                project: "shield".into(),
                task: "Sync ledger\n!refuse billing quota exceeded".into(),
                provider: None,
                model: None,
                effort: None,
                agent_profile: None,
                parent: Some("bot-ops".into()),

                avatar: None,
                name: None,
            },
        )
        .await
        .unwrap();

    let deployed = world
        .state()
        .agents
        .agents
        .iter()
        .find(|a| !a.is_bot())
        .cloned()
        .expect("deployed agent created");
    world.agent(&deployed.id, Status::Failed).await;

    world
        .until("parent bot receives failure notice and wakes", |state| {
            let bot = state.agents.bots().find(|b| b.id == "bot-ops")?;
            let has_notice = bot.messages.iter().any(|m| {
                m.agent_completion.as_ref().is_some_and(|n| {
                    n.agent_id == deployed.id && n.status == mh_protocol::agents::RunStatus::Failed
                })
            });
            let has_reply = bot
                .messages
                .iter()
                .any(|m| m.sender == mh_protocol::agents::AgentMessageSender::Agent);
            (has_notice && has_reply && bot.status == Status::Done).then_some(())
        })
        .await;

    let bot = world
        .state()
        .agents
        .bots()
        .find(|b| b.id == "bot-ops")
        .unwrap()
        .clone();
    let notices: Vec<_> = bot
        .messages
        .iter()
        .filter_map(|m| m.agent_completion.as_ref())
        .collect();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].status, mh_protocol::agents::RunStatus::Failed);
    assert!(!notices[0].summary.is_empty());

    let wake_prompts: Vec<_> = world
        .prompts()
        .into_iter()
        .filter(|p| p.contains("[Deployed agent finished]"))
        .collect();
    assert_eq!(wake_prompts.len(), 1);
    assert!(
        wake_prompts[0].contains("Status: failed"),
        "{}",
        wake_prompts[0]
    );
    assert!(wake_prompts[0].contains("Error:"), "{}", wake_prompts[0]);
}

#[tokio::test]
async fn owner_stopping_agent_does_not_wake_parent_bot() {
    let world = World::new("resume").await;
    world.agents(make_bot_cmd("bot-ops", "Ops")).await.unwrap();

    world
        .agents_from(
            Sender::Agent("bot-ops".into()),
            Command::Dispatch {
                project: "shield".into(),
                task: "Long job\n!wait".into(),
                provider: None,
                model: None,
                effort: None,
                agent_profile: None,
                parent: Some("bot-ops".into()),

                avatar: None,
                name: None,
            },
        )
        .await
        .unwrap();

    let deployed = world
        .state()
        .agents
        .agents
        .iter()
        .find(|a| !a.is_bot())
        .cloned()
        .expect("deployed agent created");
    world
        .until("deployed agent running", |_| {
            world.prompts().last()?.ends_with("!wait").then_some(())
        })
        .await;

    world
        .agents(Command::Stop {
            agent: deployed.id.clone(),
        })
        .await
        .unwrap();
    world.agent(&deployed.id, Status::Failed).await;

    tokio::time::sleep(Duration::from_millis(150)).await;
    let bot = world
        .state()
        .agents
        .bots()
        .find(|b| b.id == "bot-ops")
        .unwrap()
        .clone();
    assert!(
        !bot.messages.iter().any(|m| m.agent_completion.is_some()),
        "owner-stopped agent must not emit completion notice to parent bot"
    );
    assert!(
        !world
            .prompts()
            .iter()
            .any(|p| p.contains("[Deployed agent finished]")),
        "owner-stopped agent must not wake parent bot"
    );
}

#[tokio::test]
async fn paused_parent_bot_does_not_wake_or_crash_on_agent_finish() {
    let world = World::new("resume").await;
    world.agents(make_bot_cmd("bot-ops", "Ops")).await.unwrap();

    let flag = world.dir.path().join("release-paused-test");
    let task = format!(
        "Paused test\n!run while [ ! -f '{}' ]; do sleep 0.02; done\n!say Completed while paused.",
        flag.display()
    );
    world
        .agents_from(
            Sender::Agent("bot-ops".into()),
            Command::Dispatch {
                project: "shield".into(),
                task,
                provider: None,
                model: None,
                effort: None,
                agent_profile: None,
                parent: Some("bot-ops".into()),

                avatar: None,
                name: None,
            },
        )
        .await
        .unwrap();

    let deployed = world
        .state()
        .agents
        .agents
        .iter()
        .find(|a| !a.is_bot())
        .cloned()
        .expect("deployed agent created");
    world.agent(&deployed.id, Status::Running).await;

    world
        .agents(Command::SetBotPaused {
            id: "bot-ops".into(),
            paused: true,
        })
        .await
        .unwrap();

    std::fs::write(&flag, "").unwrap();
    world.agent(&deployed.id, Status::Done).await;

    tokio::time::sleep(Duration::from_millis(150)).await;
    let bot = world
        .state()
        .agents
        .bots()
        .find(|b| b.id == "bot-ops")
        .unwrap()
        .clone();
    assert!(bot.is_bot_paused());
    assert!(
        !bot.messages.iter().any(|m| m.agent_completion.is_some()),
        "paused parent bot must not receive completion notice"
    );
    assert!(
        !world
            .prompts()
            .iter()
            .any(|p| p.contains("[Deployed agent finished]")),
        "paused parent bot must not wake"
    );
}

#[tokio::test]
async fn restart_after_agent_finish_does_not_duplicate_parent_bot_wakeup() {
    let world = World::new("resume").await;
    world.agents(make_bot_cmd("bot-ops", "Ops")).await.unwrap();

    world
        .agents_from(
            Sender::Agent("bot-ops".into()),
            Command::Dispatch {
                project: "shield".into(),
                task: "Idempotent job\n!say Done once.".into(),
                provider: None,
                model: None,
                effort: None,
                agent_profile: None,
                parent: Some("bot-ops".into()),

                avatar: None,
                name: None,
            },
        )
        .await
        .unwrap();

    let deployed = world
        .state()
        .agents
        .agents
        .iter()
        .find(|a| !a.is_bot())
        .cloned()
        .expect("deployed agent created");
    world.agent(&deployed.id, Status::Done).await;

    world
        .until("first wakeup completes", |state| {
            let bot = state.agents.bots().find(|b| b.id == "bot-ops")?;
            let has_notice = bot.messages.iter().any(|m| m.agent_completion.is_some());
            let has_reply = bot
                .messages
                .iter()
                .any(|m| m.sender == mh_protocol::agents::AgentMessageSender::Agent);
            (has_notice && has_reply && bot.status == Status::Done).then_some(())
        })
        .await;

    // Simulate a daemon restart where the finished agent's state is still Done (or even stale Running).
    let world = world
        .restart(|state| {
            if let Some(ag) = state.agents.agents.iter_mut().find(|a| a.id == deployed.id) {
                ag.status = Status::Running;
            }
        })
        .await;
    world.agent(&deployed.id, Status::Done).await;

    tokio::time::sleep(Duration::from_millis(150)).await;
    let bot = world
        .state()
        .agents
        .bots()
        .find(|b| b.id == "bot-ops")
        .unwrap()
        .clone();
    let notice_count = bot
        .messages
        .iter()
        .filter(|m| m.agent_completion.is_some())
        .count();
    assert_eq!(
        notice_count, 1,
        "restart replay must not emit a duplicate completion notice"
    );
    let wake_prompts: Vec<_> = world
        .prompts()
        .into_iter()
        .filter(|p| p.contains("[Deployed agent finished]"))
        .collect();
    assert_eq!(
        wake_prompts.len(),
        1,
        "restart replay must not wake parent bot a second time"
    );
}

#[tokio::test]
async fn non_bot_parent_agent_is_not_auto_woken_on_child_finish() {
    let world = World::new("resume").await;
    let parent = world.dispatch("!say Parent finished.").await;
    world.agent(&parent.id, Status::Done).await;

    world
        .agents_from(
            Sender::Agent(parent.id.clone()),
            Command::Dispatch {
                project: "shield".into(),
                task: "Nested child\n!say Child finished.".into(),
                provider: None,
                model: None,
                effort: None,
                agent_profile: None,
                parent: Some(parent.id.clone()),

                avatar: None,
                name: None,
            },
        )
        .await
        .unwrap();

    let child = world
        .state()
        .agents
        .agents
        .iter()
        .find(|a| a.parent.as_deref() == Some(parent.id.as_str()))
        .cloned()
        .expect("child agent created");
    world.agent(&child.id, Status::Done).await;

    tokio::time::sleep(Duration::from_millis(150)).await;
    let parent_after = world
        .state()
        .agents
        .agents
        .iter()
        .find(|a| a.id == parent.id)
        .unwrap()
        .clone();
    assert!(
        !parent_after
            .messages
            .iter()
            .any(|m| m.agent_completion.is_some()),
        "non-bot deployed agent must not receive bot completion wakeup notice"
    );
}

#[tokio::test]
async fn agent_completion_queues_without_interrupting_active_bot_scheduled_task() {
    let world = World::new("resume").await;
    world.agents(make_bot_cmd("bot-ops", "Ops")).await.unwrap();

    let bot_flag = world.dir.path().join("release-bot-task");
    let agent_flag = world.dir.path().join("release-child-agent");
    world
        .agents(Command::UpsertScheduledTask(Box::new(
            mh_protocol::agents::ScheduledTaskInput {
                id: Some("task-ops-check".into()),
                name: "Scheduled check".into(),
                prompt: format!(
                    "!run while [ ! -f '{}' ]; do sleep 0.02; done\n!say Scheduled check succeeded.",
                    bot_flag.display()
                ),
                target: mh_protocol::agents::TaskTarget::Bot {
                    bot_id: "bot-ops".into(),
                },
                agent_profile: None,
                schedule: mh_protocol::agents::TaskSchedule::default(),
                enabled: true,
                notify: true,
            },
        )))
        .await
        .unwrap();

    world
        .agents(Command::RunScheduledTaskNow {
            id: "task-ops-check".into(),
        })
        .await
        .unwrap();
    world.agent("bot-ops", Status::Running).await;

    world
        .agents_from(
            Sender::Agent("bot-ops".into()),
            Command::Dispatch {
                project: "shield".into(),
                task: format!(
                    "Background audit\n!run while [ ! -f '{}' ]; do sleep 0.02; done\n!say Audit done.",
                    agent_flag.display()
                ),
                provider: None,
                model: None,
                effort: None,
                agent_profile: None,
                parent: Some("bot-ops".into()),

                avatar: None,
                name: None,
            },
        )
        .await
        .unwrap();
    let deployed = world
        .state()
        .agents
        .agents
        .iter()
        .find(|a| !a.is_bot())
        .cloned()
        .expect("deployed agent created");
    world.agent(&deployed.id, Status::Running).await;

    // Finish child agent while parent bot's scheduled task is still mid-turn.
    std::fs::write(&agent_flag, "").unwrap();
    world.agent(&deployed.id, Status::Done).await;
    world
        .until("completion notice queued on parent bot", |state| {
            let bot = state.agents.bots().find(|b| b.id == "bot-ops")?;
            bot.messages
                .iter()
                .any(|m| m.agent_completion.is_some())
                .then_some(())
        })
        .await;

    // Now let the scheduled task finish cleanly; it must complete as Done (not Interrupted),
    // and then the parent bot must process the queued completion prompt.
    std::fs::write(&bot_flag, "").unwrap();
    world
        .until(
            "scheduled task completes Done and parent bot processes queued completion prompt",
            |state| {
                let task = state
                    .agents
                    .scheduled_tasks
                    .iter()
                    .find(|t| t.id == "task-ops-check")?;
                let run = task.runs.first()?;
                let bot = state.agents.bots().find(|b| b.id == "bot-ops")?;
                let handled = world
                    .prompts()
                    .iter()
                    .any(|p| p.contains("[Deployed agent finished]"));
                (run.status == mh_protocol::agents::RunStatus::Done
                    && handled
                    && bot.status == Status::Done)
                    .then_some(())
            },
        )
        .await;
}

#[tokio::test]
async fn dispatch_ignores_legacy_saved_agent_profiles_and_deploys_dynamically() {
    let world = World::new("done").await;
    // Seed a legacy saved agent profile in settings.agents (wire/store compat).
    world.hub.emit(AnyEvent::Settings(
        mh_protocol::settings::Event::AgentUpserted(Box::new(
            mh_protocol::settings::AgentProfile {
                id: "legacy-reviewer".into(),
                name: "Legacy Reviewer".into(),
                avatar: mh_protocol::settings::Avatar {
                    expression: "thinking".into(),
                    shape: "shield".into(),
                    color: "menta".into(),
                },
                provider: "other-missing-provider".into(),
                model: "legacy-model".into(),
                effort: "low".into(),
                instructions: "LEGACY_PROFILE_SECRET_INSTRUCTIONS".into(),
                default_project: Some("shield".into()),
            },
        )),
    ));

    // 1. Dispatch without agent_profile must NOT auto-pick the matching default_project profile.
    world
        .agents(Command::Dispatch {
            project: "shield".into(),
            task: "Fix auth redirect".into(),
            provider: None,
            model: None,
            effort: None,
            agent_profile: None,
            parent: Some("chief".into()),

            avatar: None,
            name: None,
        })
        .await
        .unwrap();

    // 2. Dispatch from a legacy client passing agent_profile must ignore it gracefully.
    world
        .agents(Command::Dispatch {
            project: "shield".into(),
            task: "Audit billing retries".into(),
            provider: None,
            model: None,
            effort: None,
            agent_profile: Some("legacy-reviewer".into()),
            parent: Some("chief".into()),

            avatar: None,
            name: None,
        })
        .await
        .unwrap();

    world
        .until("both dynamically dispatched agents finish", |state| {
            let done = state
                .agents
                .agents
                .iter()
                .filter(|a| a.bot.is_none() && a.status == Status::Done)
                .count();
            (done == 2).then_some(())
        })
        .await;

    let deployed: Vec<_> = world
        .state()
        .agents
        .agents
        .into_iter()
        .filter(|a| a.bot.is_none())
        .collect();
    assert_eq!(deployed.len(), 2);
    for agent in &deployed {
        assert_eq!(agent.profile_id, None, "must not attach legacy profile_id");
        assert_ne!(agent.name, "Legacy Reviewer");
        assert_ne!(agent.provider, "other-missing-provider");
        assert_ne!(agent.model.as_deref(), Some("legacy-model"));
    }
    assert!(
        world
            .prompts()
            .iter()
            .all(|p| !p.contains("LEGACY_PROFILE_SECRET_INSTRUCTIONS")),
        "legacy saved agent profile instructions must not be injected"
    );
}

#[tokio::test]
async fn bot_send_message_reply_to_persists_clean_text_quotes_prompt_and_handles_missing_target() {
    let world = World::new("resume").await;
    world
        .agents(Command::UpsertBot(Box::new(
            mh_protocol::agents::BotInput {
                id: Some("bot-sol".into()),
                name: "Sol".into(),
                role: "Analyst".into(),
                folder: "shield".into(),
                provider: "google".into(),
                shape: "flower".into(),
                color: "#b494f0".into(),
                expression: "neutral".into(),
                notifications: true,
                ..Default::default()
            },
        )))
        .await
        .unwrap();

    world
        .agents(Command::SendMessage {
            agent: "bot-sol".into(),
            text: "!say Metrics look steady.".into(),
            attachments: Vec::new(),
            reply_to: None,
        })
        .await
        .unwrap();
    world
        .until("sol initial reply", |state| {
            let bot = state.agents.bots().find(|b| b.id == "bot-sol")?;
            (bot.status == Status::Done
                && bot.messages.iter().any(|m| {
                    m.sender == mh_protocol::agents::AgentMessageSender::Agent
                        && m.text.contains("Metrics look steady.")
                }))
            .then_some(())
        })
        .await;

    let sol_reply_id = world
        .state()
        .agents
        .bots()
        .find(|b| b.id == "bot-sol")
        .unwrap()
        .messages
        .iter()
        .find(|m| {
            m.sender == mh_protocol::agents::AgentMessageSender::Agent
                && m.text.contains("Metrics look steady.")
        })
        .unwrap()
        .id
        .clone();

    // Valid reply_to persists on AgentMessage, keeps text clean, and quotes in model prompt.
    world
        .agents(Command::SendMessage {
            agent: "bot-sol".into(),
            text: "Drill into cohort retention.".into(),
            attachments: Vec::new(),
            reply_to: Some(sol_reply_id.clone()),
        })
        .await
        .unwrap();
    world
        .until("sol reply to quoted message", |state| {
            let bot = state.agents.bots().find(|b| b.id == "bot-sol")?;
            (bot.status == Status::Done
                && bot
                    .messages
                    .iter()
                    .any(|m| m.text == "Drill into cohort retention.")
                && bot.messages.len() >= 4)
                .then_some(())
        })
        .await;

    let bot = world
        .state()
        .agents
        .bots()
        .find(|b| b.id == "bot-sol")
        .unwrap()
        .clone();
    let owner_reply = bot
        .messages
        .iter()
        .find(|m| m.text == "Drill into cohort retention.")
        .unwrap();
    assert_eq!(owner_reply.reply_to.as_deref(), Some(sol_reply_id.as_str()));
    assert!(!owner_reply.text.contains("[Replying to"));
    assert_eq!(
        world.prompts().last().map(String::as_str),
        Some("[Replying to Sol: \"Metrics look steady.\"]\n\nDrill into cohort retention.")
    );

    // Missing/deleted reply_to succeeds gracefully with reply_to = None and no quote prefix.
    world
        .agents(Command::SendMessage {
            agent: "bot-sol".into(),
            text: "Follow up without target.".into(),
            attachments: Vec::new(),
            reply_to: Some("missing-msg-id".into()),
        })
        .await
        .unwrap();
    world
        .until("sol reply after missing target", |state| {
            let bot = state.agents.bots().find(|b| b.id == "bot-sol")?;
            (bot.status == Status::Done
                && bot
                    .messages
                    .iter()
                    .any(|m| m.text == "Follow up without target.")
                && bot.messages.len() >= 6)
                .then_some(())
        })
        .await;

    let bot = world
        .state()
        .agents
        .bots()
        .find(|b| b.id == "bot-sol")
        .unwrap()
        .clone();
    let missing_reply = bot
        .messages
        .iter()
        .find(|m| m.text == "Follow up without target.")
        .unwrap();
    assert_eq!(missing_reply.reply_to, None);
    assert_eq!(
        world.prompts().last().map(String::as_str),
        Some("Follow up without target.")
    );
}

#[tokio::test]
async fn bot_group_reply_to_quotes_routes_to_replied_member_and_handles_missing_target() {
    let world = World::new("resume").await;
    for (id, name, role) in [
        ("bot-nora", "Nora", "Supervisor"),
        ("bot-teo", "Teo", "Copy"),
    ] {
        world
            .agents(Command::UpsertBot(Box::new(
                mh_protocol::agents::BotInput {
                    id: Some(id.into()),
                    name: name.into(),
                    role: role.into(),
                    folder: "shield".into(),
                    provider: "google".into(),
                    shape: "flower".into(),
                    color: "#b494f0".into(),
                    expression: "neutral".into(),
                    notifications: true,
                    ..Default::default()
                },
            )))
            .await
            .unwrap();
    }
    world
        .agents(Command::UpsertGroup {
            id: Some("grp-reply".into()),
            name: "Reply Team".into(),
            members: vec!["bot-nora".into(), "bot-teo".into()],
            chief: Some("bot-nora".into()),
            rules: Some("Keep replies concise.".into()),
            project: Some("shield".into()),
            is_bot_group: true,
            notifications: Some(true),
        })
        .await
        .unwrap();

    world
        .agents(Command::SendGroupMessage {
            group: "grp-reply".into(),
            text: "@Teo draft outline\n!say Outline ready.".into(),
            attachments: Vec::new(),
            reply_to: None,
        })
        .await
        .unwrap();
    world
        .until("teo initial group reply and nora closing", |state| {
            let grp = state.agents.bot_groups().find(|g| g.id == "grp-reply")?;
            let teo_done = grp.messages.iter().any(|m| {
                matches!(
                    &m.sender,
                    mh_protocol::agents::GroupSender::Agent { id, .. } if id == "bot-teo"
                ) && m.text.contains("Outline ready.")
            });
            let nora_done = grp.messages.iter().any(|m| {
                matches!(
                    &m.sender,
                    mh_protocol::agents::GroupSender::Agent { id, .. } if id == "bot-nora"
                )
            });
            (teo_done && nora_done).then_some(())
        })
        .await;

    let teo_msg_id = world
        .state()
        .agents
        .bot_groups()
        .find(|g| g.id == "grp-reply")
        .unwrap()
        .messages
        .iter()
        .find(|m| {
            matches!(
                &m.sender,
                mh_protocol::agents::GroupSender::Agent { id, .. } if id == "bot-teo"
            ) && m.text.contains("Outline ready.")
        })
        .unwrap()
        .id
        .clone();

    // Valid reply_to with no @mention routes to Teo, quotes Teo, persists reply_to cleanly,
    // and wakes Nora for the supervisor closing turn afterwards.
    let prompts_before = world.prompts().len();
    world
        .agents(Command::SendGroupMessage {
            group: "grp-reply".into(),
            text: "Shorten section two.\n!say Shortened.".into(),
            attachments: Vec::new(),
            reply_to: Some(teo_msg_id.clone()),
        })
        .await
        .unwrap();
    world
        .until(
            "teo replied to quoted group message and nora closed",
            |state| {
                let grp = state.agents.bot_groups().find(|g| g.id == "grp-reply")?;
                let teo_msgs = grp
                    .messages
                    .iter()
                    .filter(|m| {
                        matches!(
                            &m.sender,
                            mh_protocol::agents::GroupSender::Agent { id, .. } if id == "bot-teo"
                        ) && m.text.contains("Shortened.")
                    })
                    .count();
                let nora_msgs = grp
                    .messages
                    .iter()
                    .filter(|m| {
                        matches!(
                            &m.sender,
                            mh_protocol::agents::GroupSender::Agent { id, .. } if id == "bot-nora"
                        )
                    })
                    .count();
                (teo_msgs >= 1 && nora_msgs >= 2).then_some(())
            },
        )
        .await;

    let grp = world
        .state()
        .agents
        .bot_groups()
        .find(|g| g.id == "grp-reply")
        .unwrap()
        .clone();
    let owner_reply = grp
        .messages
        .iter()
        .find(|m| {
            matches!(m.sender, mh_protocol::agents::GroupSender::Owner)
                && m.text == "Shorten section two.\n!say Shortened."
        })
        .unwrap();
    assert_eq!(owner_reply.reply_to.as_deref(), Some(teo_msg_id.as_str()));
    let new_prompts = world.prompts();
    let reply_prompts = &new_prompts[prompts_before..];
    assert!(
        reply_prompts.iter().any(|p| {
            p.contains("[Bot group: Reply Team]")
                && p.contains("[Replying to Teo: \"Outline ready.\"]\n\nShorten section two.")
        }),
        "expected quoted reply prompt routed to Teo, got: {reply_prompts:?}"
    );
    assert!(
        reply_prompts
            .iter()
            .any(|p| p.contains("Supervisor closing") && p.contains("Shortened.")),
        "expected supervisor closing after replied-to bot finished: {reply_prompts:?}"
    );

    // Missing/deleted reply_to succeeds gracefully with reply_to = None and no quote prefix.
    let prompts_before_missing = world.prompts().len();
    world
        .agents(Command::SendGroupMessage {
            group: "grp-reply".into(),
            text: "General status check.\n!say All steady.".into(),
            attachments: Vec::new(),
            reply_to: Some("deleted-group-msg".into()),
        })
        .await
        .unwrap();
    world
        .until("nora handled message with missing reply_to", |state| {
            let grp = state.agents.bot_groups().find(|g| g.id == "grp-reply")?;
            let nora_msgs = grp
                .messages
                .iter()
                .filter(|m| {
                    matches!(
                        &m.sender,
                        mh_protocol::agents::GroupSender::Agent { id, .. } if id == "bot-nora"
                    ) && m.text.contains("All steady.")
                })
                .count();
            (nora_msgs >= 1).then_some(())
        })
        .await;

    let grp = world
        .state()
        .agents
        .bot_groups()
        .find(|g| g.id == "grp-reply")
        .unwrap()
        .clone();
    let missing_reply = grp
        .messages
        .iter()
        .find(|m| {
            matches!(m.sender, mh_protocol::agents::GroupSender::Owner)
                && m.text == "General status check.\n!say All steady."
        })
        .unwrap();
    assert_eq!(missing_reply.reply_to, None);
    let after_missing = world.prompts();
    let missing_prompts = &after_missing[prompts_before_missing..];
    assert!(
        missing_prompts
            .iter()
            .any(|p| { p.contains("General status check.") && !p.contains("[Replying to ") }),
        "expected unquoted prompt for missing reply_to, got: {missing_prompts:?}"
    );
}

#[tokio::test]
async fn deployed_agent_done_wakes_parent_bot_auto_archives_and_preserves_dirty_worktree_for_resume()
 {
    let world = World::new("resume").await;
    world.agents(make_bot_cmd("bot-ops", "Ops")).await.unwrap();

    world
        .agents_from(
            Sender::Agent("bot-ops".into()),
            Command::Dispatch {
                project: "shield".into(),
                task: "Create draft patch\n!run echo draft > dirty.txt\n!say Draft ready.".into(),
                provider: None,
                model: None,
                effort: None,
                agent_profile: None,
                parent: None,
                avatar: None,
                name: None,
            },
        )
        .await
        .unwrap();

    let deployed = world
        .state()
        .agents
        .agents
        .iter()
        .find(|a| !a.is_bot())
        .cloned()
        .expect("deployed agent created");

    let done = world.agent(&deployed.id, Status::Done).await;
    assert!(done.archived, "finished deployed agent must auto-archive");
    assert!(!done.recovered);
    assert!(!done.is_active_in_panel());
    assert_eq!(done.answer, "Draft ready.");

    // Parent bot completion wakeup still fires AND the persistent bot itself is never archived.
    world
        .until(
            "parent bot receives completion notice and stays active",
            |state| {
                let bot = state.agents.bots().find(|b| b.id == "bot-ops")?;
                let has_notice = bot.messages.iter().any(|m| {
                    m.agent_completion
                        .as_ref()
                        .is_some_and(|n| n.agent_id == deployed.id)
                });
                let has_reply = bot
                    .messages
                    .iter()
                    .any(|m| m.sender == mh_protocol::agents::AgentMessageSender::Agent);
                (has_notice && has_reply && bot.status == Status::Done).then_some(())
            },
        )
        .await;
    let bot = world
        .state()
        .agents
        .bots()
        .find(|b| b.id == "bot-ops")
        .cloned()
        .unwrap();
    assert!(!bot.archived, "persistent bot must never auto-archive");
    assert!(bot.is_active_in_panel());

    // Dirty worktree and uncommitted edits MUST stay intact on disk.
    let worktree = world.data().join("worktrees/shield").join(&deployed.id);
    assert!(
        worktree.join("dirty.txt").is_file(),
        "auto-archive must preserve dirty worktree at {}",
        worktree.display()
    );

    // Resuming with follow-up text reuses the same worktree, finishes Done, and auto-archives again.
    world
        .agents(Command::Resume {
            agent: deployed.id.clone(),
            text: Some("!run test -f dirty.txt\n!say Follow-up complete.".into()),
        })
        .await
        .unwrap();
    let resumed_done = world
        .until(
            "resumed agent finishes follow-up and re-archives",
            |state| {
                let a = state.agents.agents.iter().find(|a| a.id == deployed.id)?;
                (a.status == Status::Done && a.answer == "Follow-up complete.").then_some(a.clone())
            },
        )
        .await;
    assert!(resumed_done.archived);
    assert!(!resumed_done.recovered);
    assert!(!resumed_done.is_active_in_panel());
    assert!(worktree.join("dirty.txt").is_file());
}

#[tokio::test]
async fn deployed_agent_failed_and_stopped_auto_archive_while_open_gate_stays_active() {
    let world = World::new("resume").await;

    // 1. Failed deployed agent auto-archives.
    let failing = world.dispatch("!refuse provider error").await;
    let failed = world.agent(&failing.id, Status::Failed).await;
    assert!(failed.archived);
    assert!(!failed.is_active_in_panel());

    // 2. Stopped deployed agent auto-archives.
    let running = world.dispatch("!wait").await;
    world
        .until("running agent started turn", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == running.id)?;
            a.activity.is_some().then_some(())
        })
        .await;
    world
        .agents(Command::Stop {
            agent: running.id.clone(),
        })
        .await
        .unwrap();
    let stopped = world.agent(&running.id, Status::Failed).await;
    assert!(stopped.archived);
    assert!(!stopped.is_active_in_panel());

    // 3. Agent with open Gate stays active in panel even after its turn settles, until approved and finished.
    let gated = world
        .dispatch(
            "!run echo hi > gate.txt\n!say Opened gate.\n!until gate_opened\n!say Waiting at gate.",
        )
        .await;
    world
        .until("gated agent wrote file and reached latch", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == gated.id)?;
            a.messages
                .iter()
                .any(|m| {
                    m.sender == mh_protocol::agents::AgentMessageSender::Agent
                        && m.text.contains("Opened gate.")
                })
                .then_some(())
        })
        .await;
    world
        .agents(Command::OpenGate(Box::new(GateRequest {
            agent: gated.id.clone(),
            title: "Review migration".into(),
            summary: "Needs owner approval".into(),
            facts: Vec::new(),
            paths: Vec::new(),
        })))
        .await
        .unwrap();
    world.reach("gate_opened");
    let at_gate = world
        .until("turn settled at open gate", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == gated.id)?;
            (a.status == Status::Gate && a.activity.is_none()).then_some(a.clone())
        })
        .await;
    assert!(!at_gate.archived, "open gate must stay active in panel");
    assert!(at_gate.is_active_in_panel());

    // Approve gate -> agent finishes Done -> auto-archives.
    world.script("!say Gate approved and done.");
    world
        .agents(Command::ApproveGate {
            agent: gated.id.clone(),
            gate: at_gate.gate_id(),
        })
        .await
        .unwrap();
    let after_gate = world.agent(&gated.id, Status::Done).await;
    assert!(after_gate.archived);
    assert!(!after_gate.is_active_in_panel());
}

#[tokio::test]
async fn parent_deployed_agent_waits_for_active_child_before_auto_archiving() {
    let world = World::new("resume").await;
    let parent = world
        .dispatch("!say Parent waiting.\n!until release_parent\n!say Parent done early.")
        .await;
    world
        .until("parent started waiting on latch", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == parent.id)?;
            a.messages
                .iter()
                .any(|m| {
                    m.sender == mh_protocol::agents::AgentMessageSender::Agent
                        && m.text.contains("Parent waiting.")
                })
                .then_some(())
        })
        .await;

    // Spawn a child deployed agent under `parent` that stays active.
    world
        .agents_from(
            Sender::Agent(parent.id.clone()),
            Command::Dispatch {
                project: "shield".into(),
                task: "!wait".into(),
                provider: None,
                model: None,
                effort: None,
                agent_profile: None,
                parent: Some(parent.id.clone()),
                avatar: None,
                name: None,
            },
        )
        .await
        .unwrap();
    let child = world
        .state()
        .agents
        .agents
        .iter()
        .find(|a| a.parent.as_deref() == Some(parent.id.as_str()))
        .cloned()
        .expect("child agent created");
    world
        .until("child started turn", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == child.id)?;
            a.activity.is_some().then_some(())
        })
        .await;

    // Parent finishes Done while child is still active -> parent MUST stay open.
    world.reach("release_parent");
    let parent_done = world.agent(&parent.id, Status::Done).await;
    assert!(
        !parent_done.archived && parent_done.is_active_in_panel(),
        "parent must remain unarchived while child is still running"
    );

    // Once child finishes (stopped), both child and parent auto-archive cleanly.
    world
        .agents(Command::Stop {
            agent: child.id.clone(),
        })
        .await
        .unwrap();
    let child_failed = world.agent(&child.id, Status::Failed).await;
    assert!(child_failed.archived);

    let parent_archived = world
        .until("parent auto-archives after last child finishes", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == parent.id)?;
            (a.archived && !a.is_active_in_panel()).then_some(a.clone())
        })
        .await;
    assert!(parent_archived.archived);
    assert!(!parent_archived.is_active_in_panel());
}

#[tokio::test]
async fn boot_reconcile_sweep_archives_piled_up_finished_agents_and_preserves_bots_gates_recovered_and_worktrees()
 {
    let world = World::new("resume").await;
    world.agents(make_bot_cmd("bot-ops", "Ops")).await.unwrap();

    // Create finished deployed agents (one with dirty worktree, one failed, one explicitly recovered)
    // and one agent with an open gate.
    let done_dirty = world
        .dispatch("!run echo keep-me > keep.txt\n!say Done dirty.")
        .await;
    let done_dirty = world.agent(&done_dirty.id, Status::Done).await;

    let failed_old = world.dispatch("!refuse old failure").await;
    let failed_old = world.agent(&failed_old.id, Status::Failed).await;

    let recovered_old = world.dispatch("!say Recovered work.").await;
    world.agent(&recovered_old.id, Status::Done).await;
    world
        .agents(Command::Resume {
            agent: recovered_old.id.clone(),
            text: None,
        })
        .await
        .unwrap();

    let gated = world.dispatch("!run echo g > g.txt\n!wait").await;
    world
        .until("gated agent started turn", |state| {
            let a = state.agents.agents.iter().find(|a| a.id == gated.id)?;
            a.activity.is_some().then_some(())
        })
        .await;
    world
        .agents(Command::OpenGate(Box::new(GateRequest {
            agent: gated.id.clone(),
            title: "Keep open across boot".into(),
            summary: "Pending review".into(),
            facts: Vec::new(),
            paths: Vec::new(),
        })))
        .await
        .unwrap();
    world.agent(&gated.id, Status::Gate).await;

    // Simulate pre-upgrade piled-up state where finished deployed agents had archived = false.
    for mut legacy in [done_dirty.clone(), failed_old.clone()] {
        legacy.archived = false;
        legacy.recovered = false;
        world.hub.emit(mh_protocol::Event::Agents(
            mh_protocol::agents::Event::AgentUpserted(Box::new(legacy)),
        ));
    }
    assert!(
        !world
            .state()
            .agents
            .agents
            .iter()
            .find(|a| a.id == done_dirty.id)
            .unwrap()
            .archived
    );

    // Restart daemon -> boot sweep reconciles piled-up finished agents.
    let world = world.restart(|_| {}).await;
    let agents = &world.state().agents.agents;
    let find = |id: &str| agents.iter().find(|a| a.id == id).cloned().unwrap();

    let swept_done = find(&done_dirty.id);
    assert!(swept_done.archived && !swept_done.is_active_in_panel());
    let swept_failed = find(&failed_old.id);
    assert!(swept_failed.archived && !swept_failed.is_active_in_panel());

    // Dirty worktree is preserved untouched after boot sweep.
    let worktree = world.data().join("worktrees/shield").join(&done_dirty.id);
    assert!(worktree.join("keep.txt").is_file());

    // Persistent bot, open gate, and explicitly recovered agent stay active.
    let bot = find("bot-ops");
    assert!(bot.is_bot() && !bot.archived && bot.is_active_in_panel());
    let gate_after = find(&gated.id);
    assert_eq!(gate_after.status, Status::Gate);
    assert!(!gate_after.archived && gate_after.is_active_in_panel());
    let recovered_after = find(&recovered_old.id);
    assert!(
        !recovered_after.archived
            && recovered_after.recovered
            && recovered_after.is_active_in_panel()
    );
}

#[tokio::test]
async fn zenith_pre_tool_and_final_reply_persists_single_message_across_providers() {
    use mh_protocol::Event;
    use mh_protocol::agents::{AgentMessageSender, BotInput, Event as AgentEvent};

    let world = World::with("resume", options(), |state| {
        for provider in &mut state.settings.providers {
            provider.enabled = true;
        }
    })
    .await;
    let mut events = world.hub.subscribe();
    let pre = "Sí, dame un segundo y confirmo el estado real en el repo.";
    let final_reply =
        "Sí 🙌 Nos quedamos en el PR #2 (`4c5d0f2`, 30 dic, 2 a.m.): todo verificado.";

    for provider in ["anthropic", "google", "openai", "opencode", "zcode"] {
        let bot_id = format!("bot-zenith-{provider}");
        world
            .agents(Command::UpsertBot(Box::new(BotInput {
                id: Some(bot_id.clone()),
                name: format!("Zenith {provider}"),
                role: "Operations".into(),
                folder: "shield".into(),
                provider: provider.into(),
                model: None,
                effort: None,
                shape: "flower".into(),
                color: "#b494f0".into(),
                expression: "neutral".into(),
                soul: String::new(),
                instructions: String::new(),
                notifications: true,
                paused: Some(false),
                ..Default::default()
            })))
            .await
            .unwrap();

        let prompt = "Hola, ¿recuerdas en qué nos quedamos?\n!say_id msg1_a Sí, dame un segundo \n!say_id msg1_a y confirmo el estado real en el repo.\n!run true\n!say_id msg2_a Sí 🙌 Nos quedamos en el PR #2 (\n!say_id msg2_a `4c5d0f2`, 30 dic, 2 a.m.): todo verificado.".to_owned();
        world
            .agents(Command::SendMessage {
                agent: bot_id.clone(),
                text: prompt,
                attachments: Vec::new(),
                reply_to: None,
            })
            .await
            .unwrap();

        let done = world.agent(&bot_id, Status::Done).await;
        let bot_msgs: Vec<_> = done
            .messages
            .iter()
            .filter(|m| m.sender == AgentMessageSender::Agent)
            .collect();
        assert_eq!(
            bot_msgs.len(),
            1,
            "provider {provider} must persist exactly one assistant message, got: {bot_msgs:?}"
        );
        assert_eq!(bot_msgs[0].text, format!("{pre}\n\n{final_reply}"));
        assert_eq!(done.answer, final_reply);
    }

    let mut upsert_counts: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    let mut append_counts: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    while let Ok(entry) = events.try_recv() {
        match &entry.1 {
            Event::Agents(AgentEvent::AgentMessageUpserted { agent, message })
                if message.sender == AgentMessageSender::Agent =>
            {
                *upsert_counts.entry(agent.clone()).or_default() += 1;
            }
            Event::Agents(AgentEvent::AgentTextAppended { agent, .. }) => {
                *append_counts.entry(agent.clone()).or_default() += 1;
            }
            _ => {}
        }
    }
    for provider in ["anthropic", "google", "openai", "opencode", "zcode"] {
        let bot_id = format!("bot-zenith-{provider}");
        assert_eq!(
            upsert_counts.get(&bot_id).copied().unwrap_or(0),
            1,
            "provider {provider} emitted duplicate AgentMessageUpserted"
        );
        assert!(
            append_counts.get(&bot_id).copied().unwrap_or(0) >= 3,
            "provider {provider} should stream deltas onto the single message"
        );
    }
}

#[tokio::test]
async fn bot_mid_turn_completion_notice_does_not_clone_streamed_reply() {
    use mh_protocol::agents::{AgentMessageSender, BotInput};

    let world = World::new("resume").await;
    world
        .agents(Command::UpsertBot(Box::new(BotInput {
            id: Some("bot-parent".into()),
            name: "Parent".into(),
            role: "Lead".into(),
            folder: "shield".into(),
            provider: "anthropic".into(),
            model: None,
            effort: None,
            shape: "flower".into(),
            color: "#b494f0".into(),
            expression: "neutral".into(),
            soul: String::new(),
            instructions: String::new(),
            notifications: true,
            paused: Some(false),
            ..Default::default()
        })))
        .await
        .unwrap();

    let gate = world.dir.path().join("release-parent");
    world
        .agents(Command::SendMessage {
            agent: "bot-parent".into(),
            text: format!(
                "!say_id p1 Checking status.\n!run while [ ! -f '{}' ]; do sleep 0.02; done\n!say_id p2 All checks green.",
                gate.display()
            ),
            attachments: Vec::new(),
            reply_to: None,
        })
        .await
        .unwrap();

    world
        .until("parent bot streamed pre-tool text", |state| {
            let bot = state.agents.bots().find(|b| b.id == "bot-parent")?;
            bot.messages
                .iter()
                .any(|m| {
                    m.sender == AgentMessageSender::Agent && m.text.contains("Checking status.")
                })
                .then_some(())
        })
        .await;

    // Dispatch and finish a child deployed agent while the parent bot is mid-turn,
    // inserting an AgentCompletionNotice after the parent's streaming message.
    world
        .agents_from(
            Sender::Agent("bot-parent".into()),
            Command::Dispatch {
                project: "shield".into(),
                task: "!say_id c1 Inspecting...\n!run true\n!say_id c2 Child task done.".into(),
                provider: Some("anthropic".into()),
                model: None,
                effort: None,
                agent_profile: None,
                parent: Some("bot-parent".into()),
                avatar: None,
                name: None,
            },
        )
        .await
        .unwrap();

    let child_id = world
        .until("child dispatched and completed", |state| {
            let child = state
                .agents
                .agents
                .iter()
                .find(|a| a.parent.as_deref() == Some("bot-parent") && !a.is_bot())?;
            (child.status == Status::Done).then(|| child.id.clone())
        })
        .await;

    world
        .until("parent received mid-turn completion notice", |state| {
            let bot = state.agents.bots().find(|b| b.id == "bot-parent")?;
            bot.messages
                .iter()
                .any(|m| {
                    m.agent_completion
                        .as_ref()
                        .is_some_and(|c| c.agent_id == child_id)
                })
                .then_some(())
        })
        .await;

    std::fs::write(&gate, "go").unwrap();
    let parent = world.agent("bot-parent", Status::Done).await;

    let first_turn_msgs: Vec<_> = parent
        .messages
        .iter()
        .filter(|m| m.sender == AgentMessageSender::Agent && m.text.contains("All checks green."))
        .collect();
    assert_eq!(
        first_turn_msgs.len(),
        1,
        "mid-turn AgentCompletionNotice must not cause cloned assistant message: {first_turn_msgs:?}"
    );
    assert_eq!(
        first_turn_msgs[0].text,
        "Checking status.\n\nAll checks green."
    );

    let child = world
        .state()
        .agents
        .agents
        .iter()
        .find(|a| a.id == child_id)
        .unwrap()
        .clone();
    let child_agent_msgs: Vec<_> = child
        .messages
        .iter()
        .filter(|m| m.sender == AgentMessageSender::Agent)
        .collect();
    assert_eq!(
        child_agent_msgs.len(),
        1,
        "deployed agent must persist a single message without cloning: {child_agent_msgs:?}"
    );
    assert_eq!(
        child_agent_msgs[0].text,
        "Inspecting...\n\nChild task done."
    );
    assert_eq!(child.answer, "Child task done.");

    let completion_notices = parent
        .messages
        .iter()
        .filter(|m| {
            m.agent_completion
                .as_ref()
                .is_some_and(|c| c.agent_id == child_id)
        })
        .count();
    assert_eq!(completion_notices, 1, "parent bot must wake once per child");
}

#[tokio::test]
async fn bot_background_multi_turn_preserves_distinct_messages_without_cloning() {
    use mh_protocol::agents::{AgentMessageSender, BotInput};

    let world = World::new("resume").await;
    world
        .agents(Command::UpsertBot(Box::new(BotInput {
            id: Some("bot-bg".into()),
            name: "Builder".into(),
            role: "CI".into(),
            folder: "shield".into(),
            provider: "anthropic".into(),
            model: None,
            effort: None,
            shape: "flower".into(),
            color: "#b494f0".into(),
            expression: "neutral".into(),
            soul: String::new(),
            instructions: String::new(),
            notifications: true,
            paused: Some(false),
            ..Default::default()
        })))
        .await
        .unwrap();

    // Two distinct answered segments inside one Claude background-work turn:
    // Step::Said after segment 1 must split cleanly into two distinct messages
    // without concatenating them and without cloning segment 2.
    let prompt = [
        "!busy",
        "!tasks build1",
        "!say_id seg1 Starting background build.",
        "!result ok Starting background build.",
        "!answer",
        "!wakes",
        "!say_id seg2 Build succeeded cleanly.",
        "!result ok Build succeeded cleanly.",
        "!idle",
    ]
    .join("\n");

    world
        .agents(Command::SendMessage {
            agent: "bot-bg".into(),
            text: prompt,
            attachments: Vec::new(),
            reply_to: None,
        })
        .await
        .unwrap();

    let done = world.agent("bot-bg", Status::Done).await;
    let replies: Vec<&str> = done
        .messages
        .iter()
        .filter(|m| m.sender == AgentMessageSender::Agent)
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(
        replies,
        vec!["Starting background build.", "Build succeeded cleanly."],
        "genuine multi-message background turn must stay distinct and unclonable"
    );
}

#[tokio::test]
async fn bot_group_pre_tool_reply_and_no_reply_do_not_clone_or_leak() {
    use mh_protocol::agents::{AgentMessageSender, BotInput, GroupSender};

    let world = World::new("resume").await;
    for (id, name) in [("bot-sol", "Sol"), ("bot-vera", "Vera")] {
        world
            .agents(Command::UpsertBot(Box::new(BotInput {
                id: Some(id.into()),
                name: name.into(),
                role: "Analyst".into(),
                folder: "shield".into(),
                provider: "anthropic".into(),
                model: None,
                effort: None,
                shape: "flower".into(),
                color: "#b494f0".into(),
                expression: "neutral".into(),
                soul: String::new(),
                instructions: String::new(),
                notifications: true,
                paused: Some(false),
                ..Default::default()
            })))
            .await
            .unwrap();
    }

    world
        .agents(Command::UpsertGroup {
            id: Some("growth".into()),
            name: "Growth".into(),
            members: vec!["bot-sol".into(), "bot-vera".into()],
            chief: Some("bot-vera".into()),
            rules: Some("Only mentioned bots reply.".into()),
            project: Some("shield".into()),
            is_bot_group: true,
            notifications: Some(true),
        })
        .await
        .unwrap();

    // 1. Member Sol runs pre-tool + tool + final reply; supervisor Vera wakes once and replies.
    world
        .agents(group_send(
            "growth",
            "@Sol\n!say_id m1 Checking metrics...\n!run true\n!say_id m2 Sol report ready.",
        ))
        .await
        .unwrap();

    world
        .until("Sol replied and Vera woke once", |state| {
            let grp = state.agents.bot_groups().find(|g| g.id == "growth")?;
            let sol_ok = grp.messages.iter().any(|m| {
                matches!(&m.sender, GroupSender::Agent { id, .. } if id == "bot-sol")
                    && m.text == "Sol report ready."
            });
            let vera_ok = grp
                .messages
                .iter()
                .any(|m| matches!(&m.sender, GroupSender::Agent { id, .. } if id == "bot-vera"));
            (sol_ok && vera_ok).then_some(())
        })
        .await;

    let state = world.state();
    let grp = state
        .agents
        .bot_groups()
        .find(|g| g.id == "growth")
        .unwrap();
    let sol_group_msgs: Vec<_> = grp
        .messages
        .iter()
        .filter(|m| matches!(&m.sender, GroupSender::Agent { id, .. } if id == "bot-sol"))
        .collect();
    assert_eq!(sol_group_msgs.len(), 1);
    assert_eq!(sol_group_msgs[0].text, "Sol report ready.");

    let sol_dm_msgs: Vec<_> = state
        .agents
        .bots()
        .find(|b| b.id == "bot-sol")
        .unwrap()
        .messages
        .iter()
        .filter(|m| m.sender == AgentMessageSender::Agent)
        .collect();
    assert_eq!(
        sol_dm_msgs.len(),
        1,
        "Sol DM must contain a single clean mirrored reply without cloning: {sol_dm_msgs:?}"
    );
    assert_eq!(sol_dm_msgs[0].text, "Sol report ready.");

    // 2. Member Sol runs pre-tool text + tool + [NO_REPLY]; must not leak to group or Sol DM.
    let before_group_len = grp.messages.len();
    world
        .agents(group_send(
            "growth",
            "@Sol\n!say_id m3 Checking silently...\n!run true\n!say_id m4 [NO_REPLY]",
        ))
        .await
        .unwrap();
    world
        .agents(group_send(
            "growth",
            "@Sol\n!say_id m5 Follow-up confirmed.",
        ))
        .await
        .unwrap();

    world
        .until("Sol posted follow-up after silent pre-tool turn", |state| {
            let grp = state.agents.bot_groups().find(|g| g.id == "growth")?;
            grp.messages[before_group_len..]
                .iter()
                .any(|m| {
                    matches!(&m.sender, GroupSender::Agent { id, .. } if id == "bot-sol")
                        && m.text == "Follow-up confirmed."
                })
                .then_some(())
        })
        .await;

    let state = world.state();
    let grp = state
        .agents
        .bot_groups()
        .find(|g| g.id == "growth")
        .unwrap();
    assert!(
        !grp.messages[before_group_len..].iter().any(|m| {
            matches!(&m.sender, GroupSender::Agent { id, .. } if id == "bot-sol")
                && (m.text.contains("[NO_REPLY]") || m.text.contains("Checking silently"))
        }),
        "pre-tool + [NO_REPLY] must never post to group chat"
    );
    let sol_dm = state.agents.bots().find(|b| b.id == "bot-sol").unwrap();
    assert!(
        !sol_dm
            .messages
            .iter()
            .any(|m| m.text.contains("[NO_REPLY]") || m.text.contains("Checking silently")),
        "pre-tool + [NO_REPLY] must never leak into bot DM chat: {:?}",
        sol_dm.messages
    );
}
