use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;

use mh_core::Sender;
use mh_protocol::agents::Status;
use mh_protocol::journeys::{self, Comment, Journey};
use mh_protocol::{Event, agents};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;

use crate::error::Refusal;
use crate::thread::write_atomic;
use crate::{CHIEF, Runtime, lock, now_ms, unique};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct QueuedBatch {
    id: String,
    journey: String,
    agent: String,
    text: String,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Queue {
    batches: Vec<QueuedBatch>,
}

struct Words {
    text: String,
}

impl Runtime {
    pub fn send_journey_comments(
        self: &Arc<Self>,
        sender: &Sender,
        journey_id: &str,
    ) -> Result<(), Refusal> {
        if *sender != Sender::Owner {
            return Err(Refusal::OnlyOwnerWrites);
        }
        let state = self.host.ctx.hub.snapshot();
        let mut journey = state
            .journeys
            .journeys
            .iter()
            .find(|j| j.id == journey_id)
            .cloned()
            .ok_or(Refusal::NoJourney)?;

        let words = pending_owner_words(&journey);
        if words.is_empty() {
            return Err(Refusal::NoPendingComments);
        }

        let text = message(&journey, &words);
        match journey.published_by.as_deref() {
            None | Some(CHIEF) => {
                self.tell_chief(text)?;
            }
            Some(agent_id) => {
                let agent = state
                    .agents
                    .agents
                    .iter()
                    .find(|a| a.id == agent_id)
                    .ok_or(Refusal::NoAgent)?;
                let batch_id = unique("jc");
                match self.tell(&agent.id, &batch_id, &text) {
                    Ok(_) => {}
                    Err(Refusal::OpenGate) => {
                        let _guard = lock(&self.journey_queue);
                        let mut queue = self.load_queue();
                        queue.batches.push(QueuedBatch {
                            id: batch_id,
                            journey: journey.id.clone(),
                            agent: agent.id.clone(),
                            text,
                        });
                        self.save_queue(&queue);
                    }
                    Err(refusal) => return Err(refusal),
                }
            }
        }

        for comment in &mut journey.comments {
            if comment.resolved {
                continue;
            }
            if !comment.by_agent && !comment.delivered {
                comment.delivered = true;
            }
            for reply in &mut comment.replies {
                if !reply.by_agent && !reply.delivered {
                    reply.delivered = true;
                }
            }
        }
        journey.updated_at = now_ms();
        self.host
            .ctx
            .hub
            .emit(Event::Journeys(journeys::Event::JourneyUpserted(journey)));
        Ok(())
    }

    pub(crate) fn deliver_comments(self: Arc<Self>) -> impl Future<Output = ()> {
        let mut events = self.host.ctx.hub.subscribe();
        async move {
            loop {
                let held = self.drain_queued_batches();
                loop {
                    match events.recv().await {
                        Ok(event) => match &event.1 {
                            Event::Agents(agents::Event::AgentUpserted(_)) if held => break,
                            Event::Agents(agents::Event::AgentRemoved { .. }) if held => break,
                            Event::Journeys(_) => break,
                            _ => {}
                        },
                        Err(RecvError::Lagged(_)) => break,
                        Err(RecvError::Closed) => return,
                    }
                }
            }
        }
    }

    fn drain_queued_batches(self: &Arc<Self>) -> bool {
        let _guard = lock(&self.journey_queue);
        let mut queue = self.load_queue();
        if queue.batches.is_empty() {
            return false;
        }
        let before = queue.clone();
        let state = self.host.ctx.hub.snapshot();
        let mut kept = Vec::new();
        for batch in queue.batches.drain(..) {
            let Some(agent) = state.agents.agents.iter().find(|a| a.id == batch.agent) else {
                continue;
            };
            if agent.status == Status::Failed {
                continue;
            }
            match self.tell(&agent.id, &batch.id, &batch.text) {
                Ok(_) => {}
                Err(Refusal::OpenGate) => kept.push(batch),
                Err(refusal) => {
                    tracing::debug!(?refusal, agent = agent.id, "queued journey batch waits");
                    kept.push(batch);
                }
            }
        }
        queue.batches = kept;
        if queue != before {
            self.save_queue(&queue);
        }
        !queue.batches.is_empty()
    }

    fn queue_file(&self) -> PathBuf {
        self.host.ctx.data_dir.join("journey-notes.json")
    }

    fn load_queue(&self) -> Queue {
        let read = std::fs::read(self.queue_file());
        match read.and_then(|bytes| Ok(serde_json::from_slice::<Queue>(&bytes)?)) {
            Ok(queue) => queue,
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    tracing::debug!(%error, "ignoring legacy or unreadable journey-notes.json");
                }
                Queue::default()
            }
        }
    }

    fn save_queue(&self, queue: &Queue) {
        let bytes = serde_json::to_vec_pretty(queue).expect("a queue is plain data");
        if let Err(error) = write_atomic(&self.queue_file(), &bytes) {
            tracing::warn!(%error, "cannot save queued journey comments");
        }
    }
}

fn describe_place(journey: &Journey, comment: &Comment) -> String {
    let targets = comment.target_screens();
    if comment.bulk || targets.len() > 1 {
        let names: Vec<String> = targets
            .into_iter()
            .map(|id| match journey.screens.iter().find(|s| s.id == id) {
                Some(screen) => format!("{} ({})", screen.id, screen.title),
                None => format!("{id} (no longer in the journey)"),
            })
            .collect();
        return format!("screens: {}", names.join(", "));
    }
    match journey.screens.iter().find(|s| s.id == comment.screen) {
        Some(screen) => format!(
            "screen {} ({}), {:.0}% from the left, {:.0}% from the top",
            screen.id,
            screen.title,
            comment.pin_x * 100.0,
            comment.pin_y * 100.0
        ),
        None => format!("screen {}, no longer in the journey", comment.screen),
    }
}

fn pending_owner_words(journey: &Journey) -> Vec<Words> {
    let mut found = Vec::new();
    for comment in &journey.comments {
        if comment.resolved {
            continue;
        }
        let place = describe_place(journey, comment);
        if !comment.by_agent && !comment.delivered {
            found.push(Words {
                text: format!("{}  {place}\n{}", comment.id, comment.body),
            });
        }
        for reply in &comment.replies {
            if !reply.by_agent && !reply.delivered {
                found.push(Words {
                    text: format!("{}  reply, {place}\n{}", comment.id, reply.body),
                });
            }
        }
    }
    found
}

fn message(journey: &Journey, words: &[Words]) -> String {
    let id = &journey.id;
    let head = format!(
        "Comments of the owner on the journey \"{}\" ({id}):",
        journey.title
    );
    let answer = format!(
        "Answer with: mh journey reply {id} COMMENT \"text\"\n\
         Close what is done with: mh journey resolve {id} COMMENT"
    );
    let texts = words.iter().map(|words| words.text.clone());
    std::iter::once(head)
        .chain(texts)
        .chain([answer])
        .collect::<Vec<_>>()
        .join("\n\n")
}
