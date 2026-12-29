mod support;

use mh_core::Hub;
use mh_protocol::agents::{Command, Status};
use mh_protocol::{Event, chat, settings};
use support::{World, gated};

fn speak_spanish(world: &World) {
    let mut general = world.state().settings.general;
    general.language = "es".to_owned();
    world
        .hub
        .emit(Event::Settings(settings::Event::General(general)));
}

fn empty_task() -> Command {
    Command::Dispatch {
        project: "#shield".to_owned(),
        task: " ".to_owned(),
        provider: None,
        model: None,
        effort: None,
        agent_profile: None,
        name: None,
        avatar: None,
        parent: None,
    }
}

#[tokio::test]
async fn a_refusal_speaks_to_the_owner_in_their_language_and_to_an_agent_in_english() {
    let world = World::new("resume").await;
    let to_owner = world.agents(empty_task()).await.unwrap_err();
    assert_eq!(to_owner.to_string(), "the task is empty");
    speak_spanish(&world);
    let to_owner = world.agents(empty_task()).await.unwrap_err();
    assert_eq!(to_owner.to_string(), "la tarea está vacía");
    let to_chief = world.agents_as_the_chief(empty_task()).await.unwrap_err();
    assert_eq!(to_chief.to_string(), "the task is empty");
    let empty_chat = world
        .chat_as_the_chief(chat::Command::Send {
            text: " ".to_owned(),
            reply_to: None,
            attachments: Vec::new(),
        })
        .await;
    assert_eq!(empty_chat.unwrap_err().to_string(), "the message is empty");
}

#[tokio::test]
async fn what_the_owner_sees_follows_their_language_and_what_an_agent_reads_is_english() {
    let world = World::new("resume").await;
    speak_spanish(&world);
    let crashed = world.ask("!crash").await;
    assert_eq!(
        crashed.error.as_deref(),
        Some("el proveedor se detuvo antes de terminar")
    );
    let working = world.dispatch("!wait").await.id;
    let waits = |_: &_| world.prompts().last()?.ends_with("!wait").then_some(());
    world.until("the agent to work", waits).await;
    let agent = working.clone();
    world.agents(Command::Stop { agent }).await.unwrap();
    assert_eq!(
        world.agent(&working, Status::Failed).await.output,
        "Detenido"
    );

    let agent = gated(&world).await;
    let approve = Command::ApproveGate {
        agent: agent.id.clone(),
        gate: agent.gate_id(),
    };
    world.agents(approve).await.unwrap();
    world.agent(&agent.id, Status::Done).await;
    assert_eq!(
        world.prompts().pop().unwrap(),
        "Approved: Políticas RLS. You can continue."
    );
}
