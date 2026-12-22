mod support;

use std::time::Duration;

use mh_core::Hub;
use mh_protocol::agents::{Agent, Command, Event as AgentEvent, GateRequest, Inspector, Status};
use mh_protocol::settings::Event as SettingsEvent;
use mh_protocol::{Event as AnyEvent, chat};
use mh_runtime::Options;
use support::{World, alive, options};

const TWO_SUBAGENTS: &str = "!busy
!child A
!tasks A
!child B
!tasks A B
!say Both subagents are running.
!result
!answer
!until a
!grown A
!tasks B
!say A reported.
!result
!result empty
!until b
!grown B
!tasks
!until closing
!run echo joined > revision.md
!say The review is in revision.md.
!result
!idle";

const A_COMMAND: &str = "!busy
!tasks build
!say The build started.
!result
!answer
!idle
!until built
!tasks
!busy
!say The build passed.
!result
!idle";

const A_SERVER: &str = "!busy
!tasks server
!say The site is ready.
!result
!answer
!idle
!until later
!busy
!say The server restarted.
!result
!idle";

fn impatient() -> Options {
    Options {
        command_wait: Duration::from_millis(50),
        idle_stop: Duration::ZERO,
        ..options()
    }
}

fn provider(world: &World, key: &str) -> String {
    let session = world.record(key)["session"].as_str().unwrap().to_owned();
    session.split('-').next().unwrap().to_owned()
}

fn note(agent: &Agent) -> &str {
    match &agent.inspector {
        Some(Inspector::Task { note, .. }) => note,
        other => panic!("no note in {other:?}"),
    }
}

fn follow_up(agent: &Agent, note: &str) -> Command {
    Command::RequestChanges {
        agent: agent.id.clone(),
        gate: None,
        note: note.to_owned(),
    }
}

async fn said(world: &World, key: &str, text: &str) {
    world
        .until(text, |_| {
            let lines = world.transcript(key);
            lines.iter().any(|line| line == text).then_some(())
        })
        .await;
}

async fn child(world: &World, agent: &Agent, task: &str, status: Status) -> (Agent, Agent) {
    world
        .until(task, |state| {
            let agents = &state.agents;
            let mut children = agents.subagents(&agent.id);
            let child = children.find(|child| child.task == task && child.status == status)?;
            let parent = agents.agents.iter().find(|a| a.id == agent.id)?;
            Some((child.clone(), parent.clone()))
        })
        .await
}

async fn chief_says(world: &World, text: &str) -> bool {
    world
        .until(text, |state| {
            let last = state.chat.messages.last()?;
            (last.text == text).then_some(state.chat.chief_busy)
        })
        .await
}

#[tokio::test]
async fn an_agent_runs_until_its_subagents_and_its_own_last_turn_end() {
    let world = World::new("resume").await;
    let agent = world.dispatch(TWO_SUBAGENTS).await;
    said(&world, &agent.id, "Both subagents are running.").await;
    let (_, parent) = child(&world, &agent, "B", Status::Running).await;
    assert_eq!(parent.status, Status::Running);

    world.reach("a");
    let (_, parent) = child(&world, &agent, "A", Status::Done).await;
    assert_eq!(parent.status, Status::Running);
    let (_, parent) = child(&world, &agent, "B", Status::Running).await;
    assert_eq!(parent.status, Status::Running);
    said(&world, &agent.id, "A reported.").await;

    world.reach("b");
    let (_, parent) = child(&world, &agent, "B", Status::Done).await;
    assert_eq!(parent.status, Status::Running);
    assert_eq!(world.record(&agent.id)["in_flight"], true);

    world.reach("closing");
    let done = world.agent(&agent.id, Status::Done).await;
    assert_eq!(note(&done), "The review is in revision.md.");
    assert_eq!(
        world.transcript(&agent.id)[1..],
        [
            "Both subagents are running.",
            "A reported.",
            "The review is in revision.md."
        ]
    );
    let record = world.record(&agent.id);
    assert_eq!(
        (&record["in_flight"], &record["background"]),
        (&false.into(), &false.into())
    );
    assert_eq!(world.prompts().len(), 1);
}

#[tokio::test]
async fn a_command_left_in_the_background_keeps_the_agent_running() {
    let world = World::new("resume").await;
    let agent = world.dispatch(A_COMMAND).await;
    said(&world, &agent.id, "The build started.").await;
    let running = world.agent(&agent.id, Status::Running).await;
    assert_eq!(note(&running), "The build started.");
    world.reach("built");
    let done = world.agent(&agent.id, Status::Done).await;
    assert_eq!(note(&done), "The build passed.");
}

#[tokio::test]
async fn background_work_that_ends_without_another_turn_still_ends_the_task() {
    let mut options = options();
    options.follow_up_wait = Duration::from_millis(50);
    let world = World::with("resume", options, |_| {}).await;
    let task = "!busy\n!tasks server\n!say Ready.\n!result\n!answer\n!idle\n!tasks";
    let agent = world.dispatch(task).await;
    let done = world.agent(&agent.id, Status::Done).await;
    assert_eq!(note(&done), "Ready.");
}

#[tokio::test]
async fn a_watcher_that_is_no_work_does_not_keep_the_agent_running() {
    let world = World::new("resume").await;
    let task = "!busy\n!tasks ambient\n!say Ready.\n!result\n!answer\n!idle\n!until never";
    let agent = world.dispatch(task).await;
    world.agent(&agent.id, Status::Done).await;
}

#[tokio::test]
async fn a_restart_with_subagents_at_work_tells_the_agent_and_never_says_done() {
    let world = World::new("resume").await;
    let agent = world.dispatch(TWO_SUBAGENTS).await;
    said(&world, &agent.id, "Both subagents are running.").await;
    let record = world.record(&agent.id);
    assert_eq!(
        (&record["in_flight"], &record["background"]),
        (&true.into(), &true.into())
    );
    let provider = record["session"]
        .as_str()
        .unwrap()
        .split('-')
        .next()
        .unwrap();
    assert!(alive(provider));

    let mut events = world.hub.subscribe();
    world.script("!until resumed");
    let world = world.restart(|_| {}).await;
    world.gone(provider).await;
    world
        .until("the agent to be told", |_| {
            (world.prompts().len() == 2).then_some(())
        })
        .await;
    let told = world.prompts().pop().unwrap();
    assert!(told.contains("were stopped before they ended"), "{told}");
    assert!(told.ends_with("Continue."), "{told}");
    assert_eq!(world.requests("session/resume").len(), 1);
    child(&world, &agent, "A", Status::Failed).await;
    world.agent(&agent.id, Status::Running).await;
    while let Ok(event) = events.try_recv() {
        let AnyEvent::Agents(AgentEvent::AgentUpserted(seen)) = &event.1 else {
            continue;
        };
        assert!(seen.id != agent.id || seen.status != Status::Done);
    }

    world.reach("resumed");
    world.agent(&agent.id, Status::Done).await;
    assert_eq!(world.record(&agent.id)["background"], false);
}

#[tokio::test]
async fn stop_ends_what_the_agent_left_in_the_background() {
    let world = World::new("resume").await;
    let task = "!spawn bash -c 'set -m; sleep 300 & echo $! > tool.pid; wait'
!busy
!child A
!tasks A tool
!say Working.
!result
!answer
!until never";
    let agent = world.dispatch(task).await;
    said(&world, &agent.id, "Working.").await;
    let folder = world.data().join("worktrees/shield").join(&agent.id);
    let tool = world
        .until("the command to run in its own group", |_| {
            let pid = std::fs::read_to_string(folder.join("tool.pid")).ok()?;
            pid.ends_with('\n').then(|| pid.trim().to_owned())
        })
        .await;
    let session = world.record(&agent.id)["session"]
        .as_str()
        .unwrap()
        .to_owned();
    let provider = session.split('-').next().unwrap();
    assert!(alive(&tool) && alive(provider));

    let stop = Command::Stop {
        agent: agent.id.clone(),
    };
    world.agents(stop).await.unwrap();
    assert_eq!(
        world.agent(&agent.id, Status::Failed).await.output,
        "Stopped"
    );
    child(&world, &agent, "A", Status::Failed).await;
    world.gone(&tool).await;
    world.gone(provider).await;
    assert_eq!(world.record(&agent.id)["in_flight"], false);
}

#[tokio::test]
async fn silence_ends_a_stuck_agent_but_not_one_whose_work_goes_on() {
    let mut options = options();
    options.turn_idle_timeout = Duration::from_secs(1);
    let world = World::with("resume", options, |_| {}).await;
    let busy = world.dispatch(A_COMMAND).await;
    said(&world, &busy.id, "The build started.").await;
    let stuck = world.dispatch("!busy\n!until never").await;
    let failed = world.agent(&stuck.id, Status::Failed).await;
    assert_eq!(note(&failed), "the provider stopped answering");
    world.agent(&busy.id, Status::Running).await;
    world.reach("built");
    world.agent(&busy.id, Status::Done).await;
}

#[tokio::test]
async fn background_work_that_never_ends_fails_with_its_reason() {
    let mut options = options();
    options.background_timeout = Duration::from_secs(1);
    let world = World::with("resume", options, |_| {}).await;
    let agent = world.dispatch(TWO_SUBAGENTS).await;
    let failed = world.agent(&agent.id, Status::Failed).await;
    assert_eq!(note(&failed), "the work left in the background never ended");
    assert_eq!(failed.answer, "Both subagents are running.");
}

#[tokio::test]
async fn a_forgotten_server_ends_the_task_and_stays_alive() {
    let world = World::with("resume", impatient(), |_| {}).await;
    let agent = world.dispatch(A_SERVER).await;
    let done = world.agent(&agent.id, Status::Done).await;
    assert_eq!(done.answer, "The site is ready.");
    assert!(alive(&provider(&world, &agent.id)) && world.hub.keeps(&agent.id));

    world
        .agents(follow_up(&agent, "Cambia el título."))
        .await
        .unwrap();
    said(&world, &agent.id, "got: Cambia el título.").await;
    world.agent(&agent.id, Status::Done).await;

    world.reach("later");
    world
        .until("the turn of its own", |state| {
            let agent = &state.agents.agents[0];
            let ended = agent.status == Status::Done;
            (ended && agent.answer == "The server restarted.").then_some(())
        })
        .await;
    assert_eq!(world.requests("initialize").len(), 1);
}

#[tokio::test]
async fn the_process_of_a_forgotten_server_closes_in_silence() {
    let options = Options {
        background_timeout: Duration::from_secs(1),
        ..impatient()
    };
    let world = World::with("resume", options, |_| {}).await;
    let agent = world.dispatch(A_SERVER).await;
    let done = world.agent(&agent.id, Status::Done).await;
    world.gone(&provider(&world, &agent.id)).await;
    assert_eq!(world.state().agents.agents, [done]);
    assert!(!world.hub.keeps(&agent.id));

    world
        .agents(follow_up(&agent, "¿Sigue arriba?"))
        .await
        .unwrap();
    said(&world, &agent.id, "¿Sigue arriba?").await;
    world.agent(&agent.id, Status::Done).await;
    let told = world.prompts().pop().unwrap();
    assert!(told.contains("were stopped before they ended"), "{told}");
}

#[tokio::test]
async fn a_forgotten_command_that_ends_in_silence_changes_nothing() {
    let options = Options {
        idle_stop: Duration::from_secs(600),
        follow_up_wait: Duration::from_millis(50),
        ..impatient()
    };
    let world = World::with("resume", options, |_| {}).await;
    let task = "!busy\n!tasks build\n!say Ready.\n!result\n!answer\n!idle\n!until built\n!tasks";
    let agent = world.dispatch(task).await;
    let done = world.agent(&agent.id, Status::Done).await;
    assert_eq!(world.record(&agent.id)["background"], true);
    let mut events = world.hub.subscribe();
    world.reach("built");
    world
        .until("the command to end", |_| {
            (world.record(&agent.id)["background"] == false).then_some(())
        })
        .await;
    world
        .until("an update to be free to install", |_| {
            (!world.hub.keeps(&agent.id)).then_some(())
        })
        .await;
    assert!(events.try_recv().is_err());
    assert_eq!(world.state().agents.agents, [done]);
}

#[tokio::test]
async fn an_update_knows_of_a_command_before_the_turn_is_over() {
    let world = World::new("resume").await;
    let agent = world.dispatch(A_SERVER).await;
    world
        .until("the command to be known", |_| {
            world.hub.keeps(&agent.id).then_some(())
        })
        .await;
    assert_eq!(world.state().agents.agents[0].status, Status::Running);
}

#[tokio::test]
async fn an_update_waits_while_the_agent_thinks_after_its_command_ended() {
    let options = Options {
        idle_stop: Duration::from_secs(600),
        follow_up_wait: Duration::ZERO,
        ..impatient()
    };
    let world = World::with("resume", options, |_| {}).await;
    let task = A_COMMAND.replace("!tasks\n!busy", "!wakes\n!until speaks");
    let agent = world.dispatch(&task).await;
    world.agent(&agent.id, Status::Done).await;
    world.reach("built");
    world
        .until("the command to end", |_| {
            (world.record(&agent.id)["background"] == false).then_some(())
        })
        .await;
    world.reach("speaks");
    world
        .until("an update to be free to install", |_| {
            (!world.hub.keeps(&agent.id)).then_some(())
        })
        .await;
    let then = world.hub.state_when_let_go();
    assert_eq!(then.agents.agents[0].answer, "The build passed.");
}

#[tokio::test]
async fn an_update_also_waits_for_what_the_agent_says_when_its_command_ends() {
    let world = World::with("resume", impatient(), |_| {}).await;
    let task = A_COMMAND.replace("!tasks\n!busy", "!tasks\n!until speaks\n!busy");
    let agent = world.dispatch(&task).await;
    world.agent(&agent.id, Status::Done).await;
    world.reach("built");
    world
        .until("the command to end", |_| {
            (world.record(&agent.id)["background"] == false).then_some(())
        })
        .await;
    assert!(world.hub.keeps(&agent.id));
    world.reach("speaks");
    world
        .until("the closing answer", |state| {
            let agent = &state.agents.agents[0];
            let ended = agent.status == Status::Done;
            (ended && agent.answer == "The build passed.").then_some(())
        })
        .await;
    assert!(!world.hub.keeps(&agent.id));
    assert_eq!(world.requests("initialize").len(), 1);
}

#[tokio::test]
async fn only_a_command_stops_counting_and_never_a_subagent() {
    let options = Options {
        command_wait: Duration::ZERO,
        ..options()
    };
    let world = World::with("resume", options, |_| {}).await;
    let mut events = world.hub.subscribe();
    let task = TWO_SUBAGENTS.replace("!tasks A B", "!tasks A B server");
    let task = task.replace("!tasks B\n", "!tasks B server\n");
    let task = task.replacen("!answer", "!answer\n!idle", 1);
    let task = task.replace("!until a", "!until a\n!busy");
    let agent = world.dispatch(&task).await;
    for (point, line) in [
        ("a", "Both subagents are running."),
        ("b", "A reported."),
        ("closing", "A reported."),
    ] {
        said(&world, &agent.id, line).await;
        world.reach(point);
    }
    let done = world.agent(&agent.id, Status::Done).await;
    assert_eq!(done.answer, "The review is in revision.md.");
    while let Ok(event) = events.try_recv() {
        if let AnyEvent::Agents(AgentEvent::AgentUpserted(seen)) = &event.1
            && (&seen.id, seen.status) == (&agent.id, Status::Done)
        {
            assert_eq!(seen.answer, "The review is in revision.md.");
        }
    }
}

#[tokio::test]
async fn a_forgotten_server_does_not_keep_the_chief_busy() {
    let world = World::with("resume", impatient(), |_| {}).await;
    assert_eq!(world.ask(A_SERVER).await.text, "The site is ready.");
    assert!(world.hub.keeps("chief"));
    assert_eq!(world.ask("hola").await.text, "got: hola");
    world.reach("later");
    chief_says(&world, "The server restarted.").await;
    world.idle().await;
    assert_eq!(world.requests("initialize").len(), 1);
}

#[tokio::test]
async fn a_failure_in_the_last_turn_of_its_own_is_not_a_finished_task() {
    let world = World::new("resume").await;
    let task = "!busy\n!tasks a\n!say Working.\n!result\n!answer\n!idle\n!tasks\n!busy\n!result error API Error: overloaded\n!idle";
    let agent = world.dispatch(task).await;
    let failed = world.agent(&agent.id, Status::Failed).await;
    assert_eq!(
        note(&failed),
        "the provider refused the request: API Error: overloaded"
    );
}

#[tokio::test]
async fn a_provider_that_dies_cuts_a_subagent_but_not_an_answer() {
    let world = World::new("resume").await;
    let task = "!busy\n!tasks A\n!say Working.\n!result\n!answer\n!idle\n!crash";
    let agent = world.dispatch(task).await;
    let failed = world.agent(&agent.id, Status::Failed).await;
    assert_eq!(note(&failed), "the provider stopped before it finished");
    let agent = world
        .dispatch(&task.replace("!tasks A", "!tasks server"))
        .await;
    let done = world.agent(&agent.id, Status::Done).await;
    assert_eq!(done.answer, "Working.");
}

#[tokio::test]
async fn an_approval_reaches_the_agent_while_its_subagents_work() {
    let world = World::new("resume").await;
    let agent = world.dispatch(TWO_SUBAGENTS).await;
    said(&world, &agent.id, "Both subagents are running.").await;
    let gate = GateRequest {
        agent: agent.id.clone(),
        title: "RLS".to_owned(),
        summary: String::new(),
        facts: Vec::new(),
        paths: Vec::new(),
    };
    world
        .agents(Command::OpenGate(Box::new(gate)))
        .await
        .unwrap();
    let waiting = world.agent(&agent.id, Status::Gate).await;
    let Some(Inspector::Gate(gate)) = waiting.inspector else {
        panic!("no gate");
    };
    let approve = Command::ApproveGate {
        agent: agent.id.clone(),
        gate: Some(gate.id),
    };
    world.agents(approve).await.unwrap();
    let approved = "Approved: RLS. You can continue.";
    said(&world, &agent.id, &format!("got: {approved}")).await;
    let (_, parent) = child(&world, &agent, "B", Status::Running).await;
    assert_eq!(parent.status, Status::Running);
    assert_eq!(world.prompts()[1..], [approved]);
    assert_eq!(world.requests("session/new").len(), 1);

    for point in ["a", "b", "closing"] {
        world.reach(point);
    }
    let done = world.agent(&agent.id, Status::Done).await;
    assert_eq!(note(&done), "The review is in revision.md.");
    assert!(world.requests("session/resume").is_empty());
}

#[tokio::test]
async fn the_chief_is_busy_while_its_work_goes_on_and_says_how_it_ended() {
    let world = World::new("resume").await;
    world.send(A_COMMAND).await;
    said(&world, "chief", "The build started.").await;
    assert!(chief_says(&world, "The build started.").await);

    world.send("¿cómo va?").await;
    assert!(chief_says(&world, "got: ¿cómo va?").await);
    assert_eq!(world.requests("session/new").len(), 1);

    world.reach("built");
    assert_eq!(world.idle().await.text, "The build passed.");
    let texts: Vec<_> = world.state().chat.messages;
    let texts: Vec<_> = texts.iter().map(|m| (m.text.as_str(), &m.error)).collect();
    assert_eq!(
        texts[1..],
        [
            ("The build started.", &None),
            ("¿cómo va?", &None),
            ("got: ¿cómo va?", &None),
            ("The build passed.", &None),
        ]
    );
}

#[tokio::test]
async fn stop_ends_what_the_chief_left_in_the_background() {
    let world = World::new("resume").await;
    world.send(A_COMMAND).await;
    said(&world, "chief", "The build started.").await;
    let session = world.record("chief")["session"]
        .as_str()
        .unwrap()
        .to_owned();
    world.chat(chat::Command::Stop).await;
    assert_eq!(world.idle().await.text, "The build started.");
    world.gone(session.split('-').next().unwrap()).await;
    world.ask("sigue").await;
    let told = world.prompts().pop().unwrap();
    assert!(told.contains("were stopped before they ended"), "{told}");
}

#[tokio::test]
async fn messages_that_wait_together_are_all_answered_before_the_work_ends() {
    let world = World::new("resume").await;
    world.send(A_COMMAND).await;
    said(&world, "chief", "The build started.").await;
    world.send("!until asked\n!say uno").await;
    world
        .until("the first of them", |_| {
            (world.prompts().len() == 2).then_some(())
        })
        .await;
    world.send("dos").await;
    world.send("tres").await;
    world.reach("asked");
    assert!(chief_says(&world, "got: tres").await);
    world.reach("built");
    assert_eq!(world.idle().await.text, "The build passed.");
    assert_eq!(world.prompts().len(), 4);
}

#[tokio::test]
async fn a_broken_setting_fails_one_message_and_not_the_work() {
    let world = World::new("resume").await;
    world.send(A_COMMAND).await;
    said(&world, "chief", "The build started.").await;
    let mut rules = world.state().settings.rules;
    rules.skill_enabled = true;
    rules.skill_path = world.repo().display().to_string();
    world
        .hub
        .emit(AnyEvent::Settings(SettingsEvent::Rules(rules)));
    world.send("hola").await;
    world
        .until("the reason", |state| {
            state.chat.messages.last()?.error.clone()
        })
        .await;
    world.reach("built");
    assert_eq!(world.idle().await.text, "The build passed.");
    assert_eq!(world.state().chat.messages.len(), 5);
}

#[tokio::test]
async fn new_settings_wait_for_the_work_in_the_background() {
    let world = World::new("resume,system").await;
    world.send(A_COMMAND).await;
    said(&world, "chief", "The build started.").await;
    let mut chief = world.state().settings.chief;
    chief.instructions = "Sé breve.".to_owned();
    world
        .hub
        .emit(AnyEvent::Settings(SettingsEvent::Chief(chief)));
    world.send("hola").await;
    assert!(chief_says(&world, "got: hola").await);
    assert_eq!(world.requests("session/resume").len(), 0);
    world.reach("built");
    assert_eq!(world.idle().await.text, "The build passed.");
    world.ask("y ahora").await;
    assert_eq!(world.requests("session/resume").len(), 1);
}

#[tokio::test]
async fn after_a_restart_the_chief_goes_on_in_a_message_of_its_own() {
    let world = World::new("resume").await;
    world.send(A_COMMAND).await;
    said(&world, "chief", "The build started.").await;
    world.script("!say I check it again.");
    let world = world.restart(|_| {}).await;
    assert_eq!(world.idle().await.text, "I check it again.");
    assert_eq!(world.state().chat.messages[1].text, "The build started.");
}

#[tokio::test]
async fn a_turn_that_the_chief_starts_by_itself_shows_in_the_chat() {
    let world = World::new("resume").await;
    let task = "!busy\n!say I will remind you.\n!result\n!answer\n!idle\n!until later\n!busy\n!say It is time.\n!until end\n!result\n!idle";
    assert_eq!(world.ask(task).await.text, "I will remind you.");
    world.reach("later");
    assert!(chief_says(&world, "It is time.").await);
    world.reach("end");
    let reply = world.idle().await;
    assert_eq!((reply.text.as_str(), reply.error), ("It is time.", None));
    assert_eq!(
        world.transcript("chief")[1..],
        ["I will remind you.", "It is time."]
    );
}

#[tokio::test]
async fn an_agent_that_starts_a_turn_by_itself_is_running_again() {
    let world = World::new("resume").await;
    let task = "!busy\n!say Done for now.\n!result\n!answer\n!idle\n!until later\n!busy\n!say One more thing.\n!until end\n!result\n!idle";
    let agent = world.dispatch(task).await;
    world.agent(&agent.id, Status::Done).await;
    world.reach("later");
    let running = world.agent(&agent.id, Status::Running).await;
    assert_eq!(running.finished_at, None);
    world.reach("end");
    let done = world.agent(&agent.id, Status::Done).await;
    assert_eq!(note(&done), "One more thing.");
}
