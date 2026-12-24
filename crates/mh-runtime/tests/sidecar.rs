mod support;

use std::time::Duration;

use mh_protocol::agents::{self, Status};
use mh_protocol::chat::Role;
use mh_runtime::live_sessions;

use support::{World, alive};

#[tokio::test(flavor = "multi_thread")]
async fn chief_survives_detach_restart_mid_turn_with_same_pid_and_no_gaps() {
    let world = World::new("").await;
    world.send("!say part-one \n!until go\n!say part-two").await;

    world
        .until("first chunk streamed", |state| {
            state
                .chat
                .messages
                .iter()
                .find(|m| m.role == Role::Chief && m.text.contains("part-one"))
                .cloned()
        })
        .await;

    let rules_before = world.requests("rules");
    assert_eq!(rules_before.len(), 1);
    let pid = rules_before[0]["pid"].as_str().unwrap().to_owned();
    assert!(alive(&pid));

    // Detach the runtime while Chief is mid-turn.
    let (dir, hub, options) = world.detach_into_parts().await;
    assert!(alive(&pid), "provider must stay alive after detach");

    // Let the provider finish the turn WHILE no runtime is attached.
    std::fs::write(dir.path().join("fake/go"), "").unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;

    // Boot a fresh runtime on the same data_dir + state.
    let world = World::resume_from_parts(dir, hub, options).await;
    let answer = world.idle().await;
    assert_eq!(answer.text, "part-one part-two");
    assert_eq!(answer.error, None);

    // Only one Chief message bubble should exist, one provider process, one prompt (no Continue.).
    let chief_msgs: Vec<_> = world
        .state()
        .chat
        .messages
        .into_iter()
        .filter(|m| m.role == Role::Chief)
        .collect();
    assert_eq!(chief_msgs.len(), 1, "{chief_msgs:?}");
    assert_eq!(world.requests("rules").len(), 1);
    assert_eq!(world.prompts().len(), 1);

    // A follow-up message reuses the exact same live provider process.
    let second = world.ask("!say follow-up").await;
    assert_eq!(second.text, "follow-up");
    assert_eq!(world.requests("rules").len(), 1);
    assert!(alive(&pid));

    world.stop().await;
    world.gone(&pid).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn deployed_agent_and_running_subagent_survive_detach_restart() {
    let world = World::new("").await;
    let agent = world
        .dispatch("!child scanner\n!say before-\n!until go\n!grown scanner\n!say after")
        .await;

    // Wait for the child subagent to appear as Running and initial text to stream.
    let child_id = world
        .until("running subagent and first chunk", |state| {
            let parent = state.agents.agents.iter().find(|a| a.id == agent.id)?;
            if !parent.messages.iter().any(|m| m.text.contains("before-")) {
                return None;
            }
            state
                .agents
                .agents
                .iter()
                .find(|a| {
                    a.parent.as_deref() == Some(agent.id.as_str()) && a.status == Status::Running
                })
                .map(|a| a.id.clone())
        })
        .await;

    let pid = world.requests("rules")[0]["pid"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(alive(&pid));

    let (dir, hub, options) = world.detach_into_parts().await;
    assert!(alive(&pid));

    // Complete subagent and turn while detached.
    std::fs::write(dir.path().join("fake/go"), "").unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;

    let world = World::resume_from_parts(dir, hub, options).await;
    let done_parent = world.agent(&agent.id, Status::Done).await;
    assert_eq!(done_parent.answer, "before-after");

    let done_child = world.agent(&child_id, Status::Done).await;
    assert_eq!(done_child.status, Status::Done);
    assert_ne!(done_child.output, "Interrupted");

    // Verify no Continue. prompt was sent and same provider process handled the whole turn.
    assert_eq!(world.requests("rules").len(), 1);
    assert_eq!(world.prompts().len(), 1);

    // Dismissing cleans up the sidecar and provider process.
    world
        .agents(agents::Command::Dismiss {
            agent: agent.id.clone(),
        })
        .await
        .unwrap();
    world.gone(&pid).await;
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn slack_no_send_enforced_autonomously_while_detached() {
    let world = World::new("quits").await;
    world
        .send("!say starting\n!until go\n!ask slack_send_message")
        .await;

    world
        .until("starting streamed", |state| {
            state
                .chat
                .messages
                .iter()
                .find(|m| m.role == Role::Chief && m.text.contains("starting"))
                .cloned()
        })
        .await;

    let (dir, hub, options) = world.detach_into_parts().await;

    // Trigger the slack_send_message permission request while NO runtime is attached.
    std::fs::write(dir.path().join("fake/go"), "").unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;

    let world = World::resume_from_parts(dir, hub, options).await;
    let answer = world.idle().await;
    let error = answer.error.expect("Slack refusal must be surfaced");
    assert!(
        error.contains("Slack")
            || error.contains("slack")
            || error.contains("refused")
            || error.contains("stopped"),
        "unexpected error wording: {error}"
    );
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ring_buffer_overflow_while_detached_still_delivers_pinned_response() {
    let world = World::new("").await;
    world
        .send("!say head\n!until go\n!flood 8500\n!say tail")
        .await;

    world
        .until("head streamed", |state| {
            state
                .chat
                .messages
                .iter()
                .find(|m| m.role == Role::Chief && m.text.contains("head"))
                .cloned()
        })
        .await;

    let (dir, hub, options) = world.detach_into_parts().await;

    // Overflow the 8192-event ring buffer and finish the turn while detached.
    std::fs::write(dir.path().join("fake/go"), "").unwrap();
    let data = dir.path().join("data");
    // Wait until the sidecar finishes the in-flight request (in_flight == 0).
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let sessions = live_sessions(&data);
        if sessions
            .iter()
            .any(|s| s.key == "chief" && s.in_flight == 0 && s.tail_seq > 8500)
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for sidecar flood: {sessions:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let world = World::resume_from_parts(dir, hub, options).await;
    let answer = world.idle().await;
    assert_eq!(answer.error, None);
    assert!(
        answer.text.contains("tail"),
        "expected tail after overflow, got: {:?}",
        answer.text
    );
    world.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn hard_stop_kills_sidecar_and_provider_tree() {
    let world = World::new("").await;
    let answer = world.ask("!say alive").await;
    assert_eq!(answer.text, "alive");

    let sessions = live_sessions(&world.data());
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].key, "chief");
    assert!(sessions[0].alive);
    assert!(sessions[0].attached);

    let pid = world.requests("rules")[0]["pid"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(alive(&pid));

    world.stop().await;
    world.gone(&pid).await;
    assert!(live_sessions(&world.data()).is_empty());
}
