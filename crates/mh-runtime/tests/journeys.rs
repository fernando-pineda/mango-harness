mod support;

use mh_core::Hub;
use mh_protocol::Event as AnyEvent;
use mh_protocol::agents::{Command, GateRequest, Status};
use mh_protocol::journeys::{Comment, Event, Journey, JourneyStatus, Platform, Reply, Screen};
use support::{World, gated};

fn comment(id: &str, body: &str) -> Comment {
    Comment {
        id: id.to_owned(),
        screen: "form".to_owned(),
        pin_x: 0.5,
        pin_y: 0.25,
        author: String::new(),
        body: body.to_owned(),
        at: 0,
        resolved: false,
        replies: Vec::new(),
        by_agent: false,
    }
}

fn reply(body: &str, by_agent: bool) -> Reply {
    Reply {
        author: String::new(),
        body: body.to_owned(),
        at: 0,
        by_agent,
    }
}

fn show(world: &World, id: &str, publisher: Option<&str>, comments: &[Comment]) {
    world
        .hub
        .emit(AnyEvent::Journeys(Event::JourneyUpserted(Journey {
            id: id.to_owned(),
            title: "Sign in".to_owned(),
            platform: Platform::Mobile,
            status: JourneyStatus::Review,
            updated_at: 0,
            screens: vec![Screen {
                id: "form".to_owned(),
                title: "Form".to_owned(),
                subtitle: String::new(),
                dark: None,
                light: None,
                next_label: None,
            }],
            comments: comments.to_vec(),
            published_by: publisher.map(str::to_owned),
        })));
}

async fn prompted(world: &World, turns: usize) -> String {
    world
        .until("the turn to end", |state| {
            let done = state.agents.agents[0].status == Status::Done;
            (done && world.prompts().len() >= turns).then_some(())
        })
        .await;
    assert_eq!(world.prompts().len(), turns);
    world.prompts().pop().unwrap()
}

fn heard(world: &World, text: &str) -> usize {
    let prompts = world.prompts();
    prompts.iter().filter(|it| it.contains(text)).count()
}

async fn waiting(world: &World, comment: &str) {
    let notes = world.data().join("journey-notes.json");
    world
        .until("the comment to wait", |_| {
            let kept = std::fs::read_to_string(&notes).unwrap_or_default();
            kept.contains(comment).then_some(())
        })
        .await;
}

#[tokio::test]
async fn a_comment_goes_to_the_session_of_the_agent_that_published() {
    let world = World::new("resume").await;
    let id = world.dispatch("!say Listo.").await.id;
    world.agent(&id, Status::Done).await;
    show(
        &world,
        "sign-in",
        Some(&id),
        &[comment("c-1", "Bigger button")],
    );
    assert_eq!(
        prompted(&world, 2).await,
        "Comments of the owner on the journey \"Sign in\" (sign-in):\n\n\
         c-1  screen form (Form), 50% from the left, 25% from the top\nBigger button\n\n\
         Answer with: mh journey reply sign-in COMMENT \"text\"\n\
         Close what is done with: mh journey resolve sign-in COMMENT"
    );
    assert_eq!(world.requests("session/new").len(), 1);
}

#[tokio::test]
async fn comments_in_a_row_wake_the_agent_once() {
    let world = World::new("resume").await;
    let id = world.dispatch("!until go\n!say Listo.").await.id;
    world.asked("session/prompt").await;
    let all = ["one", "two", "three"].map(|body| comment(&format!("c-{body}"), body));
    for upto in 1..=all.len() {
        show(&world, "sign-in", Some(&id), &all[..upto]);
        waiting(&world, &all[upto - 1].id).await;
    }
    world.reach("go");
    let told = prompted(&world, 2).await;
    for comment in &all {
        assert_eq!(told.matches(&comment.id).count(), 1, "{told}");
    }
}

#[tokio::test]
async fn a_comment_arrives_once_and_the_agent_never_hears_itself() {
    let world = World::new("resume").await;
    let id = world.dispatch("!say Listo.").await.id;
    world.agent(&id, Status::Done).await;
    let mut asked = comment("c-1", "Bigger button");
    show(&world, "sign-in", Some(&id), &[asked.clone()]);
    prompted(&world, 2).await;

    asked.replies.push(reply("Done, 48 px", true));
    let own = Comment {
        by_agent: true,
        ..comment("c-2", "My own note")
    };
    show(&world, "sign-in", Some(&id), &[asked.clone(), own.clone()]);
    let world = world.restart(|_| {}).await;
    asked.replies.push(reply("Now it is too big", false));
    show(&world, "sign-in", Some(&id), &[asked, own]);
    let told = prompted(&world, 3).await;
    assert!(told.contains("c-1  reply, screen form"), "{told}");
    assert!(told.contains("Now it is too big"), "{told}");
    for old in ["Bigger button", "48 px", "My own note"] {
        assert!(!told.contains(old), "{told}");
    }
}

#[tokio::test]
async fn a_comment_that_waits_survives_a_restart() {
    let world = World::new("resume").await;
    let id = world.dispatch("!run true\n!wait").await.id;
    world.asked("session/prompt").await;
    show(
        &world,
        "sign-in",
        Some(&id),
        &[comment("c-1", "Bigger button")],
    );
    waiting(&world, "c-1").await;
    let world = world.restart(|_| {}).await;
    world
        .until("the comment to arrive", |state| {
            let done = state.agents.agents[0].status == Status::Done;
            (done && heard(&world, "Bigger button") > 0).then_some(())
        })
        .await;
    assert_eq!(heard(&world, "Bigger button"), 1);
    show(
        &world,
        "sign-in",
        Some(&id),
        &[
            comment("c-1", "Bigger button"),
            comment("c-2", "Wrong logo"),
        ],
    );
    let before = world.prompts().len();
    let told = prompted(&world, before + 1).await;
    assert!(
        told.contains("Wrong logo") && !told.contains("Bigger button"),
        "{told}"
    );
}

async fn passed_by(world: &World, other: &str, comments: &[Comment]) {
    show(world, "sign-up", Some(other), comments);
    let last = &comments.last().unwrap().id;
    world
        .until("the other agent to hear", |_| {
            (heard(world, last) == 1).then_some(())
        })
        .await;
}

#[tokio::test]
async fn a_comment_waits_for_the_decision_on_a_gate() {
    let world = World::new("resume").await;
    let agent = gated(&world).await;
    let other = world.dispatch("!say Listo.").await.id;
    world.agent(&other, Status::Done).await;
    show(
        &world,
        "sign-in",
        Some(&agent.id),
        &[comment("c-1", "Bigger button")],
    );
    passed_by(&world, &other, &[comment("c-2", "Wrong logo")]).await;
    assert_eq!(heard(&world, "Bigger button"), 0);
    let gate = world.agent(&agent.id, Status::Gate).await.gate_id();
    assert_eq!(gate, agent.gate_id());
    world
        .agents(Command::ApproveGate {
            agent: agent.id.clone(),
            gate,
        })
        .await
        .unwrap();
    world
        .until("the comment to arrive", |_| {
            (heard(&world, "Bigger button") == 1).then_some(())
        })
        .await;
}

#[tokio::test]
async fn comments_around_a_gate_go_after_the_decision_also_after_a_restart() {
    let world = World::new("resume").await;
    let id = world
        .dispatch("!until go\n!say Falta tu aprobación.")
        .await
        .id;
    world.asked("session/prompt").await;
    let mut asked = vec![comment("c-1", "Looks good, go on")];
    show(&world, "sign-in", Some(&id), &asked);
    waiting(&world, "c-1").await;
    let gate = GateRequest {
        agent: id.clone(),
        title: "Drop a table".to_owned(),
        summary: String::new(),
        facts: Vec::new(),
        paths: Vec::new(),
    };
    world
        .agents(Command::OpenGate(Box::new(gate)))
        .await
        .unwrap();
    asked.push(comment("c-2", "Bigger button"));
    show(&world, "sign-in", Some(&id), &asked);
    waiting(&world, "c-2").await;
    world.reach("go");

    let world = world.restart(|_| {}).await;
    let gate = world.agent(&id, Status::Gate).await.gate_id();
    assert_eq!(heard(&world, "c-1") + heard(&world, "c-2"), 0);
    world
        .agents(Command::ApproveGate { agent: id, gate })
        .await
        .unwrap();
    world
        .until("both comments to arrive", |state| {
            let done = state.agents.agents[0].status == Status::Done;
            (done && heard(&world, "c-1") > 0 && heard(&world, "c-2") > 0).then_some(())
        })
        .await;
    let prompts = world.prompts();
    let at = |text: &str| prompts.iter().position(|prompt| prompt.contains(text));
    assert!(at("Approved: ") < at("Looks good, go on"), "{prompts:?}");
    assert!(at("Approved: ") < at("Bigger button"), "{prompts:?}");
    for text in ["Looks good, go on", "Bigger button"] {
        assert_eq!(heard(&world, text), 1, "{prompts:?}");
    }
}

#[tokio::test]
async fn a_comment_never_starts_an_agent_stopped_at_its_gate() {
    let world = World::new("resume").await;
    let agent = gated(&world).await.id;
    let other = world.dispatch("!say Listo.").await.id;
    world.agent(&other, Status::Done).await;
    let mut asked = vec![comment("c-1", "Bigger button")];
    let mut passing = vec![comment("c-2", "Wrong logo")];
    show(&world, "sign-in", Some(&agent), &asked);
    passed_by(&world, &other, &passing).await;
    let stop = Command::Stop {
        agent: agent.clone(),
    };
    world.agents(stop).await.unwrap();
    passing.push(comment("c-3", "Wrong title"));
    passed_by(&world, &other, &passing).await;
    world.agent(&agent, Status::Failed).await;
    assert_eq!(heard(&world, "Bigger button"), 0);

    asked.push(comment("c-4", "Go on with both"));
    show(&world, "sign-in", Some(&agent), &asked);
    world.agent(&agent, Status::Done).await;
    let prompts = world.prompts();
    let told = prompts.last().unwrap();
    assert!(
        told.contains("Bigger button") && told.contains("Go on with both"),
        "{told}"
    );
}

#[tokio::test]
async fn a_comment_resolved_while_it_waits_is_not_lost() {
    let world = World::new("resume").await;
    let id = world.dispatch("!until go\n!say Listo.").await.id;
    world.asked("session/prompt").await;
    let mut first = comment("c-1", "Bigger button");
    show(&world, "sign-in", Some(&id), &[first.clone()]);
    waiting(&world, "c-1").await;
    first.resolved = true;
    show(
        &world,
        "sign-in",
        Some(&id),
        &[first, comment("c-2", "Wrong logo")],
    );
    waiting(&world, "c-2").await;
    world.reach("go");
    let told = prompted(&world, 2).await;
    assert!(
        told.contains("Bigger button") && told.contains("Wrong logo"),
        "{told}"
    );
}

#[tokio::test]
async fn comments_older_than_the_delivery_wake_nobody() {
    let world = World::new("resume").await;
    let id = world.dispatch("!say Listo.").await.id;
    world.agent(&id, Status::Done).await;
    let old = comment("c-1", "From before");
    show(&world, "sign-in", None, std::slice::from_ref(&old));
    assert!(!world.data().join("journey-notes.json").exists());
    let world = world.restart(|_| {}).await;
    show(
        &world,
        "sign-in",
        Some(&id),
        &[old, comment("c-2", "Wrong logo")],
    );
    let told = prompted(&world, 2).await;
    assert!(
        told.contains("Wrong logo") && !told.contains("From before"),
        "{told}"
    );
}

#[tokio::test]
async fn nobody_is_told_without_an_agent_that_published() {
    let world = World::new("resume").await;
    let id = world.dispatch("!say Listo.").await.id;
    world.agent(&id, Status::Done).await;
    let lost = [comment("c-1", "For nobody")];
    let mut resolved = comment("c-2", "Already closed");
    resolved.resolved = true;
    show(&world, "of-the-owner", None, &lost);
    show(&world, "of-the-chief", Some("chief"), &lost);
    show(&world, "of-a-removed-one", Some("gone-1"), &lost);
    show(
        &world,
        "sign-in",
        Some(&id),
        &[resolved, comment("c-3", "Bigger button")],
    );
    let told = prompted(&world, 2).await;
    assert!(told.contains("Bigger button"), "{told}");
    assert!(!told.contains("Already closed"), "{told}");
    assert_eq!(world.state().journeys.journeys[0].comments, lost);
}
