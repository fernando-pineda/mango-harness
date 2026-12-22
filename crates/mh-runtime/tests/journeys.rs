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
        screens: Vec::new(),
        pin_x: 0.5,
        pin_y: 0.25,
        bulk: false,
        author: String::new(),
        body: body.to_owned(),
        at: 0,
        resolved: false,
        replies: Vec::new(),
        by_agent: false,
        delivered: false,
    }
}

fn reply(body: &str, by_agent: bool) -> Reply {
    Reply {
        author: String::new(),
        body: body.to_owned(),
        at: 0,
        by_agent,
        delivered: by_agent,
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
            screens: vec![
                Screen {
                    id: "form".to_owned(),
                    title: "Form".to_owned(),
                    subtitle: String::new(),
                    dark: None,
                    light: None,
                    next_label: None,
                    dark_size: None,
                    light_size: None,
                },
                Screen {
                    id: "done".to_owned(),
                    title: "Done".to_owned(),
                    subtitle: String::new(),
                    dark: None,
                    light: None,
                    next_label: None,
                    dark_size: None,
                    light_size: None,
                },
            ],
            branches: Vec::new(),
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

#[tokio::test]
async fn comments_wait_until_sent_in_one_batch_to_the_publishing_agent() {
    let world = World::new("resume").await;
    let id = world.dispatch("!say Listo.").await.id;
    world.agent(&id, Status::Done).await;
    let mut bulk = comment("c-2", "Align headers across both");
    bulk.bulk = true;
    bulk.screens = vec!["form".to_owned(), "done".to_owned()];
    show(
        &world,
        "sign-in",
        Some(&id),
        &[comment("c-1", "Bigger button"), bulk],
    );
    assert_eq!(world.prompts().len(), 1);

    world.send_journey_comments("sign-in").await.unwrap();
    assert_eq!(
        prompted(&world, 2).await,
        "Comments of the owner on the journey \"Sign in\" (sign-in):\n\n\
         c-1  screen form (Form), 50% from the left, 25% from the top\nBigger button\n\n\
         c-2  screens: form (Form), done (Done)\nAlign headers across both\n\n\
         Answer with: mh journey reply sign-in COMMENT \"text\"\n\
         Close what is done with: mh journey resolve sign-in COMMENT"
    );
    assert_eq!(world.requests("session/new").len(), 1);
    assert_eq!(
        world.state().journeys.journeys[0].pending_owner_updates(),
        0
    );
    assert!(world.send_journey_comments("sign-in").await.is_err());
}

#[tokio::test]
async fn comments_on_a_chief_journey_go_directly_to_the_chief() {
    let world = World::new("resume").await;
    world.script("!say Hecho.");
    show(
        &world,
        "sign-in",
        Some("chief"),
        &[comment("c-1", "Shorter title")],
    );
    assert!(world.state().chat.messages.is_empty());

    world.send_journey_comments("sign-in").await.unwrap();
    world.idle().await;
    let state = world.state();
    let owner_msg = state
        .chat
        .messages
        .iter()
        .find(|m| m.role == mh_protocol::chat::Role::Owner)
        .expect("chief received owner batch");
    assert!(
        owner_msg.text.contains("Shorter title"),
        "{}",
        owner_msg.text
    );
    assert_eq!(
        world.state().journeys.journeys[0].pending_owner_updates(),
        0
    );
}

#[tokio::test]
async fn a_reply_is_sent_only_when_explicitly_delivered_and_agent_never_hears_itself() {
    let world = World::new("resume").await;
    let id = world.dispatch("!say Listo.").await.id;
    world.agent(&id, Status::Done).await;
    let mut asked = comment("c-1", "Bigger button");
    show(&world, "sign-in", Some(&id), &[asked.clone()]);
    world.send_journey_comments("sign-in").await.unwrap();
    prompted(&world, 2).await;

    asked.delivered = true;
    asked.replies.push(reply("Done, 48 px", true));
    let own = Comment {
        by_agent: true,
        delivered: true,
        ..comment("c-2", "My own note")
    };
    show(&world, "sign-in", Some(&id), &[asked.clone(), own.clone()]);
    assert!(world.send_journey_comments("sign-in").await.is_err());

    let world = world.restart(|_| {}).await;
    asked.replies.push(reply("Now it is too big", false));
    show(&world, "sign-in", Some(&id), &[asked, own]);
    world.send_journey_comments("sign-in").await.unwrap();
    let told = prompted(&world, 3).await;
    assert!(told.contains("c-1  reply, screen form"), "{told}");
    assert!(told.contains("Now it is too big"), "{told}");
    for old in ["Bigger button", "48 px", "My own note"] {
        assert!(!told.contains(old), "{told}");
    }
}

#[tokio::test]
async fn sent_comments_wait_for_the_decision_on_a_gate_and_survive_restart() {
    let world = World::new("resume").await;
    let agent = gated(&world).await;
    show(
        &world,
        "sign-in",
        Some(&agent.id),
        &[comment("c-1", "Bigger button")],
    );
    world.send_journey_comments("sign-in").await.unwrap();
    assert_eq!(heard(&world, "Bigger button"), 0);
    assert_eq!(
        world.state().journeys.journeys[0].pending_owner_updates(),
        0
    );

    let world = world.restart(|_| {}).await;
    let gate = world.agent(&agent.id, Status::Gate).await.gate_id();
    assert_eq!(heard(&world, "Bigger button"), 0);
    world
        .agents(Command::ApproveGate {
            agent: agent.id.clone(),
            gate,
        })
        .await
        .unwrap();
    world
        .until("the queued batch to arrive", |state| {
            let done = state.agents.agents[0].status == Status::Done;
            (done && heard(&world, "Bigger button") == 1).then_some(())
        })
        .await;
    let prompts = world.prompts();
    let at = |text: &str| prompts.iter().position(|prompt| prompt.contains(text));
    assert!(at("Approved: ") < at("Bigger button"), "{prompts:?}");
}

#[tokio::test]
async fn sending_to_a_removed_agent_refuses_cleanly() {
    let world = World::new("resume").await;
    let lost = [comment("c-1", "For nobody")];
    show(&world, "of-a-removed-one", Some("gone-1"), &lost);
    let err = world
        .send_journey_comments("of-a-removed-one")
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("agent"), "{err}");
    assert_eq!(
        world.state().journeys.journeys[0].pending_owner_updates(),
        1
    );
}

#[tokio::test]
async fn sending_ignores_already_resolved_comments() {
    let world = World::new("resume").await;
    let id = world.dispatch("!say Listo.").await.id;
    world.agent(&id, Status::Done).await;
    let mut resolved = comment("c-1", "Already closed");
    resolved.resolved = true;
    show(
        &world,
        "sign-in",
        Some(&id),
        &[resolved, comment("c-2", "Still open")],
    );
    world.send_journey_comments("sign-in").await.unwrap();
    let told = prompted(&world, 2).await;
    assert!(told.contains("Still open"), "{told}");
    assert!(!told.contains("Already closed"), "{told}");
}

#[tokio::test]
async fn gate_opened_while_agent_works_still_orders_sent_comments_after_decision() {
    let world = World::new("resume").await;
    let id = world
        .dispatch("!until go\n!say Falta tu aprobación.")
        .await
        .id;
    world.asked("session/prompt").await;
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
    show(
        &world,
        "sign-in",
        Some(&id),
        &[comment("c-1", "Bigger button")],
    );
    world.send_journey_comments("sign-in").await.unwrap();
    world.reach("go");
    let gate = world.agent(&id, Status::Gate).await.gate_id();
    assert_eq!(heard(&world, "Bigger button"), 0);
    world
        .agents(Command::ApproveGate { agent: id, gate })
        .await
        .unwrap();
    world
        .until("the comment to arrive", |state| {
            let done = state.agents.agents[0].status == Status::Done;
            (done && heard(&world, "Bigger button") == 1).then_some(())
        })
        .await;
}
