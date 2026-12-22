use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;

use mh_protocol::agents::{Agent, Status};
use mh_protocol::journeys::Journey;
use mh_protocol::{Event, WorkspaceState, agents};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;

use crate::Runtime;
use crate::agents::Told;
use crate::thread::write_atomic;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Mail {
    told: BTreeSet<String>,
    note: Option<Note>,
    held: Vec<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Note {
    id: String,
    words: Vec<String>,
}

type Ledger = BTreeMap<String, Mail>;

struct Words {
    id: String,
    resolved: bool,
    text: String,
}

impl Runtime {
    pub(crate) fn deliver_comments(self: Arc<Self>) -> impl Future<Output = ()> {
        let mut events = self.host.ctx.hub.subscribe();
        let mut ledger = self.ledger();
        async move {
            loop {
                let held = self.deliver(&mut ledger);
                loop {
                    match events.recv().await {
                        Ok(event) => match &event.1 {
                            Event::Journeys(_) => break,
                            Event::Agents(agents::Event::AgentUpserted(_)) if held => break,
                            _ => {}
                        },
                        Err(RecvError::Lagged(_)) => break,
                        Err(RecvError::Closed) => return,
                    }
                }
            }
        }
    }

    fn deliver(self: &Arc<Self>, ledger: &mut Ledger) -> bool {
        let state = self.host.ctx.hub.snapshot();
        let before = ledger.clone();
        let journeys = &state.journeys.journeys;
        ledger.retain(|id, _| journeys.iter().any(|journey| journey.id == *id));
        for journey in journeys {
            let Some(agent) = publisher(&state, journey) else {
                continue;
            };
            let mut mail = ledger.remove(&journey.id).unwrap_or_default();
            self.hand(agent, journey, &mut mail);
            if mail != Mail::default() {
                ledger.insert(journey.id.clone(), mail);
            }
        }
        if *ledger != before {
            self.keep(ledger);
        }
        ledger.values().any(|mail| !mail.held.is_empty())
    }

    fn hand(self: &Arc<Self>, agent: &Agent, journey: &Journey, mail: &mut Mail) {
        loop {
            let waits = |id: &String| mail.note.as_ref().is_some_and(|it| it.words.contains(id));
            let words: Vec<_> = owner_words(journey)
                .into_iter()
                .filter(|words| !mail.told.contains(&words.id))
                .filter(|words| !words.resolved || waits(&words.id))
                .collect();
            let ids: Vec<_> = words.iter().map(|words| words.id.clone()).collect();
            let Some(first) = ids.first() else {
                mail.held.clear();
                return;
            };
            let ended = agent.status == Status::Failed;
            if mail.note.as_ref().is_some_and(|note| note.words == ids)
                || ended && ids.iter().all(|id| mail.held.contains(id))
            {
                return;
            }
            let id = mail.note.as_ref().map_or(first, |note| &note.id).clone();
            match self.tell(&agent.id, &id, &message(journey, &words)) {
                Ok(Told::Waiting) => {
                    mail.note = Some(Note { id, words: ids });
                    mail.held.clear();
                    return;
                }
                Ok(Told::Settled) => {
                    let note = mail.note.take();
                    mail.told
                        .extend(note.map_or_else(|| vec![id], |note| note.words));
                }
                Err(refusal) => {
                    tracing::debug!(?refusal, agent = agent.id, "a journey comment waits");
                    mail.held = ids;
                    return;
                }
            }
        }
    }

    fn notebook(&self) -> PathBuf {
        self.host.ctx.data_dir.join("journey-notes.json")
    }

    fn ledger(&self) -> Ledger {
        let read = std::fs::read(self.notebook());
        let error = match read.and_then(|bytes| Ok(serde_json::from_slice(&bytes)?)) {
            Ok(ledger) => return ledger,
            Err(error) => error,
        };
        if error.kind() != ErrorKind::NotFound {
            tracing::warn!(%error, "cannot read the delivered comments");
        }
        let journeys = self.host.ctx.hub.snapshot().journeys.journeys;
        let old = journeys.iter().map(|journey| {
            let told = owner_words(journey).into_iter().map(|words| words.id);
            let mail = Mail {
                told: told.collect(),
                ..Mail::default()
            };
            (journey.id.clone(), mail)
        });
        old.collect()
    }

    fn keep(&self, ledger: &Ledger) {
        let bytes = serde_json::to_vec_pretty(ledger).expect("a ledger is plain data");
        if let Err(error) = write_atomic(&self.notebook(), &bytes) {
            tracing::warn!(%error, "cannot save the delivered comments");
        }
    }
}

fn publisher<'a>(state: &'a WorkspaceState, journey: &Journey) -> Option<&'a Agent> {
    let publisher = journey.published_by.as_ref()?;
    let mut agents = state.agents.agents.iter();
    agents.find(|agent| agent.id == *publisher)
}

fn owner_words(journey: &Journey) -> Vec<Words> {
    let mut found = Vec::new();
    for comment in &journey.comments {
        let mut screens = journey.screens.iter();
        let place = match screens.find(|screen| screen.id == comment.screen) {
            Some(screen) => format!(
                "screen {} ({}), {:.0}% from the left, {:.0}% from the top",
                screen.id,
                screen.title,
                comment.pin_x * 100.0,
                comment.pin_y * 100.0
            ),
            None => format!("screen {}, no longer in the journey", comment.screen),
        };
        let resolved = comment.resolved;
        if !comment.by_agent {
            found.push(Words {
                id: comment.id.clone(),
                resolved,
                text: format!("{}  {place}\n{}", comment.id, comment.body),
            });
        }
        for (at, reply) in comment.replies.iter().enumerate() {
            if !reply.by_agent {
                found.push(Words {
                    id: format!("{}/{at}", comment.id),
                    resolved,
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
