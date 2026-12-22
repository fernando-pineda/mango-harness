mod owner;
mod site;
mod world;

use mh_protocol::agents::{self, Agent, Gate, Inspector, LineKind, Status};
use mh_protocol::browser::{self, Controller};
use mh_protocol::{Command, WorkspaceState, chat};
use owner::Owner;
use world::World;

const REQUEST: &str = r##"Publish the policy of #shield
!run mh dispatch '#shield' "$(printf '!run publish\n!say Ready for you')"
!say On it"##;
const CHANGES: &str = "Say it again
!run amend
!say Done again";

fn agent<'a>(state: &'a WorkspaceState, id: &str) -> &'a Agent {
    let mut agents = state.agents.agents.iter();
    agents.find(|agent| agent.id == id).unwrap()
}

fn says(state: &WorkspaceState, id: &str, words: &str) -> Option<()> {
    agent(state, id).output.starts_with(words).then_some(())
}

fn gate(state: &WorkspaceState, id: &str) -> Option<Gate> {
    match agent(state, id) {
        Agent {
            status: Status::Gate,
            inspector: Some(Inspector::Gate(gate)),
            ..
        } => Some(gate.clone()),
        _ => None,
    }
}

fn added(gate: &Gate) -> Vec<&str> {
    let lines = gate.files.iter().flat_map(|file| &file.lines);
    lines
        .filter(|line| line.kind == LineKind::Add)
        .map(|line| line.text.as_str())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Xvfb, Chromium, voxl and the programs that scripts/journey.sh builds"]
async fn a_task_goes_from_the_chat_to_its_approval_across_a_restart() {
    let mut world = World::new(&site::open().await);
    world.start();
    let mut owner = Owner::connect(&world.endpoint);
    for command in world.settings() {
        owner.sets(command);
    }

    owner.send(Command::Chat(chat::Command::Send {
        text: REQUEST.into(),
        reply_to: None,
        attachments: Vec::new(),
    }));
    let id = owner.sees("the Chief assigns the task", |state| {
        let answer = state.chat.messages.last()?;
        let answered = answer.text == "On it" && !state.chat.chief_busy;
        answer.routed.first().filter(|_| answered).cloned()
    });
    let screen = owner.watches(&id);
    screen.shows("the draft is on the screen", site::DRAFT);
    owner.sees("the agent waits for the owner", |state| {
        says(state, &id, "The draft is open")
    });

    owner.send(Command::Browser(browser::Command::TakeControl {
        agent: id.clone(),
    }));
    owner.sees("the owner has control", |state| {
        let session = state.browser.session(&id)?;
        (session.controller == Controller::Owner).then_some(())
    });
    screen.click(site::NAME_FIELD);
    screen.enter("mango");
    screen.shows("the owner signs", site::SIGNED);
    owner.sees("the agent cannot click meanwhile", |state| {
        says(state, &id, "the owner has control")
    });
    owner.send(Command::Browser(browser::Command::ReleaseControl {
        agent: id.clone(),
    }));
    screen.shows("the agent publishes", site::PUBLISHED);
    let (first, before) = owner.sees("the gate opens", |state| {
        Some((gate(state, &id)?, state.clone()))
    });
    assert_eq!(added(&first), ["-- Published by mango"]);

    drop((screen, owner));
    world.stop();
    world.start();
    let mut owner = Owner::connect(&world.endpoint);
    let after = owner.sees("the daemon is back", |state| {
        (!state.agents.agents.is_empty()).then(|| state.clone())
    });
    assert_eq!(after.chat, before.chat);
    assert_eq!(after.settings, before.settings);
    assert_eq!(gate(&after, &id).as_ref(), Some(&first));
    assert_eq!(after.browser.sessions, []);

    owner.send(Command::Agents(agents::Command::RequestChanges {
        agent: id.clone(),
        gate: Some(first.id.clone()),
        note: CHANGES.into(),
    }));
    let screen = owner.watches(&id);
    screen.shows("the agent is back on the page", site::PUBLISHED);
    let second = owner.sees("the agent asks again", |state| {
        gate(state, &id).filter(|gate| gate.id != first.id)
    });
    assert_eq!(
        added(&second),
        ["-- Published by mango", "-- Again, Published by mango"]
    );
    owner.send(Command::Agents(agents::Command::ApproveGate {
        agent: id.clone(),
        gate: Some(second.id),
    }));
    owner.sees("the agent hears the approval and ends", |state| {
        let agent = agent(state, &id);
        let Some(Inspector::Task { note }) = &agent.inspector else {
            return None;
        };
        let heard = note.contains(&second.title);
        (agent.status == Status::Done && heard).then_some(())
    });
    owner.send(Command::Browser(browser::Command::Close {
        agent: id.clone(),
    }));
    owner.sees("the live browser leaves the agent's row", |state| {
        state.browser.sessions.is_empty().then_some(())
    });
    world.stop();
}
