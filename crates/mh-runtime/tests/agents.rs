mod support;

use std::collections::HashSet;
use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;

use mh_core::Hub;
use mh_protocol::agents::{
    AGENT_SHAPES, Command, Event, EvidenceRequest, GateFact, GateRequest, Inspector, LineKind,
    ShotFile, Status,
};
use mh_protocol::{Event as AnyEvent, WorkspaceState};
use mh_runtime::Options;
use support::{World, git, options};

const PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 1,
    0x86, 0, 0, 3, 0x4c, 8, 6, 0, 0, 0,
];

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
    assert_eq!(
        opened["systemPrompt"]["content"][0]["text"],
        "Usa RLS en cada tabla."
    );
    let cwd = opened["cwd"].as_str().unwrap();
    assert!(cwd.contains("worktrees/shield/") && cwd.ends_with(&agent.id));
    assert!(std::path::Path::new(cwd).join("where.txt").is_file());
    assert!(!world.repo().join("where.txt").exists());
    assert!(git(&world.repo(), &["branch"]).contains("mh/run-pwd"));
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
    assert_eq!(own[1]["headers"][0]["value"], "Bearer secret");
}

fn known_shapes(state: &WorkspaceState) -> HashSet<String> {
    let shapes = state.agents.agents.iter().map(|a| a.avatar.shape.clone());
    shapes
        .filter(|shape| AGENT_SHAPES.contains(&shape.as_str()))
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
    assert_eq!(stopped.output, "Detenido");
    world
        .until("the provider to hear it", |_| {
            (!world.requests("session/cancel").is_empty()).then_some(())
        })
        .await;
}

async fn gated(world: &World) -> mh_protocol::agents::Agent {
    let agent = world
        .dispatch("!run printf 'using (org);\\nkeep\\n' > policy.sql\n!run echo x > other.txt\n!say Falta tu aprobación.")
        .await;
    world.agent(&agent.id, Status::Done).await;
    world
        .agents(Command::OpenGate(Box::new(GateRequest {
            agent: agent.id.clone(),
            title: "Políticas RLS".to_owned(),
            summary: "Activa RLS".to_owned(),
            facts: vec![GateFact {
                text: "1 política".to_owned(),
                warn: false,
            }],
            paths: vec!["policy.sql".to_owned()],
        })))
        .await
        .unwrap();
    world.agent(&agent.id, Status::Gate).await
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
        "Aprobado: Políticas RLS. Puedes continuar."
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
    empty.paths = vec!["README.md".to_owned()];
    let refused = world.agents(Command::OpenGate(empty)).await;
    assert!(
        refused
            .unwrap_err()
            .to_string()
            .contains("no tienen cambios")
    );
    let prompts = world.prompts().len();
    for gate in [first.gate_id(), None] {
        let approval = Command::ApproveGate {
            agent: first.id.clone(),
            gate: gate.clone(),
        };
        let refused = world.agents(approval).await.unwrap_err().to_string();
        assert!(refused.contains("Borrar tabla"), "{refused}");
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

#[tokio::test]
async fn a_decision_without_a_gate_is_only_for_a_pull_request_or_evidence() {
    let world = World::new("resume").await;
    let agent = world.dispatch("!say Listo.").await;
    world.agent(&agent.id, Status::Done).await;
    let approve = Command::ApproveGate {
        agent: agent.id.clone(),
        gate: None,
    };
    let change = Command::RequestChanges {
        agent: agent.id.clone(),
        gate: None,
        note: "Prueba a 390px.".to_owned(),
    };
    for refused in [approve.clone(), change.clone()] {
        assert!(world.agents(refused).await.is_err());
    }
    world
        .agents(Command::AttachEvidence(evidence(&world, &agent.id)))
        .await
        .unwrap();
    for (accepted, prompt) in [
        (change, "Prueba a 390px."),
        (approve, "Aprobado: Checkout. Puedes continuar."),
    ] {
        world.agents(accepted).await.unwrap();
        world
            .until("the note to arrive", |_| {
                (world.prompts().last().map(String::as_str) == Some(prompt)).then_some(())
            })
            .await;
    }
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

async fn decided_mid_turn(world: &World) -> (String, std::path::PathBuf) {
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
    let gate = world.agent(&agent.id, Status::Gate).await.gate_id();
    world
        .agents(Command::ApproveGate {
            agent: agent.id.clone(),
            gate,
        })
        .await
        .unwrap();
    (agent.id, flag)
}

const APPROVED: &str = "Aprobado: Borrar tabla. Puedes continuar.";

#[tokio::test]
async fn a_decision_made_before_the_turn_ends_is_not_shown_as_finished_until_it_is_done() {
    let world = World::new("resume").await;
    let mut events = world.hub.subscribe();
    let (id, flag) = decided_mid_turn(&world).await;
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
async fn a_decision_made_before_a_restart_reaches_the_agent_after_it() {
    let world = World::new("resume").await;
    let (id, flag) = decided_mid_turn(&world).await;
    let world = world.restart(|_| {}).await;
    std::fs::write(&flag, "").unwrap();
    world.agent(&id, Status::Done).await;
    assert_eq!(world.prompts()[1..], ["Continúa.", APPROVED]);
}

#[tokio::test]
async fn a_task_cut_before_it_reached_the_provider_starts_after_the_restart() {
    let world = World::new("resume,hold").await;
    let agent = world.dispatch("línea uno\nlínea dos").await;
    world.asked("session/new").await;
    let world = world.restart(|_| {}).await;
    world.open_the_provider();
    world.agent(&agent.id, Status::Done).await;
    assert_eq!(
        world.prompts(),
        ["Usa RLS en cada tabla.\n\nlínea uno\nlínea dos"]
    );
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
    exists(&world, world.repo().join(".git/refs/heads/mh")).await;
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
            r#"{{"number":219,"title":"Webhook","url":"u","headRefName":"mh/x","baseRefName":"main",
            "additions":1,"deletions":0,"mergeable":"MERGEABLE","updatedAt":"2026-12-21T20:00:00Z",
            "statusCheckRollup":[{{"conclusion":"{result}"}}]}}"#
        );
        std::fs::write(&reply, text).unwrap();
    };
    checks("");
    let mut quick = with_program(bin.path(), "gh", &format!("cat '{}'", reply.display()));
    quick.checks_every = std::time::Duration::from_millis(50);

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
    assert_eq!(world.prompts().pop().unwrap(), "Continúa.");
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
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the clean worktree is removed");
    assert!(trees.join(&dirty.id).join("new.txt").is_file());
}

#[tokio::test]
async fn a_folder_without_git_fails_with_the_reason() {
    let plain = tempfile::tempdir().unwrap();
    let path = plain.path().display().to_string();
    let world = World::with("resume", options(), |state| {
        state.settings.projects[0].path = path;
    })
    .await;
    let agent = world.dispatch("x").await;
    let failed = world.agent(&agent.id, Status::Failed).await;
    assert!(failed.output.len() > 10);
    assert!(matches!(
        failed.inspector,
        Some(Inspector::Task { note }) if note.contains("no es un repositorio Git")
    ));
}
