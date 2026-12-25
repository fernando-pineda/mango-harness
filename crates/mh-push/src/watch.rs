use std::collections::{BTreeSet, HashMap, HashSet};

use mh_protocol::agents::{self, Agent, Gate, Inspector, Status};
use mh_protocol::chat::{self, Message, Role};
use mh_protocol::{AgentId, Event, MessageId, UnixMs, WorkspaceState};

pub const PATIENCE_MS: i64 = 60_000;

pub type GateKey = (AgentId, String);

#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    Gate(Box<Agent>),
    Reply(Message),
}

#[derive(Default)]
pub struct Watch {
    live: Option<Message>,
    ended: Option<MessageId>,
    seen: HashSet<GateKey>,
    held: HashMap<GateKey, UnixMs>,
}

impl Notice {
    pub fn id(&self) -> String {
        match self {
            Self::Gate(agent) => {
                let gate = open_gate(agent).map_or("", |gate| &gate.id);
                format!("{}/{gate}", agent.id)
            }
            Self::Reply(message) => message.id.clone(),
        }
    }

    pub fn gate(&self) -> Option<GateKey> {
        match self {
            Self::Gate(agent) => gate_key(agent),
            Self::Reply(_) => None,
        }
    }
}

pub fn gate_key(agent: &Agent) -> Option<GateKey> {
    open_gate(agent).map(|gate| (agent.id.clone(), gate.id.clone()))
}

pub fn open_gate(agent: &Agent) -> Option<&Gate> {
    match &agent.inspector {
        Some(Inspector::Gate(gate)) if agent.status == Status::Gate => Some(gate),
        _ => None,
    }
}

pub fn is_gate_open(state: &WorkspaceState, key: &GateKey) -> bool {
    state
        .agents
        .agents
        .iter()
        .any(|agent| agent.id == key.0 && open_gate(agent).is_some_and(|gate| gate.id == key.1))
}

fn reply(ended: Message, owner_is_here: bool) -> Option<Notice> {
    let says_something = ended.error.is_some() || !ended.text.trim().is_empty();
    (says_something && !owner_is_here).then_some(Notice::Reply(ended))
}

impl Watch {
    pub fn new(state: &WorkspaceState, told: &BTreeSet<GateKey>, now: UnixMs) -> Self {
        let mut watch = Self::default();
        watch.listen_again(&state.chat);
        watch.seen.extend(told.iter().cloned());
        for agent in &state.agents.agents {
            if let Some(gate) = open_gate(agent) {
                let key = (agent.id.clone(), gate.id.clone());
                let until = gate.requested_at + PATIENCE_MS;
                if until > now && !told.contains(&key) {
                    watch.held.insert(key.clone(), until);
                }
                watch.seen.insert(key);
            }
        }
        watch
    }

    pub fn catch_up(
        &mut self,
        state: &WorkspaceState,
        owner_is_here: bool,
        now: UnixMs,
    ) -> Vec<Notice> {
        let open: HashSet<GateKey> = state.agents.agents.iter().filter_map(gate_key).collect();
        self.held.retain(|key, _| open.contains(key));
        let ended = self.ended.take();
        self.listen_again(&state.chat);
        let missed = (state.chat.messages.iter())
            .rfind(|message| self.ended != ended && self.ended.as_ref() == Some(&message.id))
            .and_then(|message| reply(message.clone(), owner_is_here));
        let agents = state.agents.agents.iter();
        missed
            .into_iter()
            .chain(agents.filter_map(|agent| self.agent(agent, owner_is_here, now)))
            .collect()
    }

    pub fn event(&mut self, event: &Event, owner_is_here: bool, now: UnixMs) -> Option<Notice> {
        match event {
            Event::Chat(event) => reply(self.chat(event)?, owner_is_here),
            Event::Agents(agents::Event::AgentUpserted(agent)) => {
                self.agent(agent, owner_is_here, now)
            }
            Event::Agents(agents::Event::AgentRemoved { id }) => {
                self.seen.retain(|(agent, _)| agent != id);
                self.held.retain(|(agent, _), _| agent != id);
                None
            }
            _ => None,
        }
    }

    pub fn next(&self) -> Option<UnixMs> {
        self.held.values().min().copied()
    }

    pub fn held_gates(&self) -> BTreeSet<GateKey> {
        self.held.keys().cloned().collect()
    }

    pub fn due(&mut self, state: &WorkspaceState, now: UnixMs) -> Vec<Notice> {
        let due: Vec<GateKey> = self
            .held
            .extract_if(|_, until| *until <= now)
            .map(|(key, _)| key)
            .collect();
        let agents = state.agents.agents.iter();
        agents
            .filter(|agent| {
                open_gate(agent).is_some_and(|gate| {
                    due.iter()
                        .any(|(id, asked)| *id == agent.id && *asked == gate.id)
                })
            })
            .map(|agent| Notice::Gate(Box::new(agent.clone())))
            .collect()
    }

    fn agent(&mut self, agent: &Agent, owner_is_here: bool, now: UnixMs) -> Option<Notice> {
        let current = gate_key(agent);
        self.held.retain(|(aid, gid), _| {
            *aid != agent.id || current.as_ref() == Some(&(aid.clone(), gid.clone()))
        });
        let key = current?;
        if !self.seen.insert(key.clone()) {
            return None;
        }
        if owner_is_here {
            self.held.insert(key, now + PATIENCE_MS);
            return None;
        }
        Some(Notice::Gate(Box::new(agent.clone())))
    }

    fn listen_again(&mut self, chat: &chat::State) {
        let last = chat.messages.iter().rfind(|m| m.role == Role::Chief);
        if chat.chief_busy {
            self.live = last.cloned();
        } else {
            self.live = None;
            self.ended = last.map(|m| m.id.clone());
        }
    }

    fn chat(&mut self, event: &chat::Event) -> Option<Message> {
        match event {
            chat::Event::MessageUpserted(m) if m.role == Role::Chief => {
                if self.ended.as_ref() == Some(&m.id) {
                    return None;
                }
                if m.error.is_none() && self.live.as_ref() != Some(m) {
                    self.live = Some(m.clone());
                    return None;
                }
                self.live = None;
                self.ended = Some(m.id.clone());
                Some(m.clone())
            }
            chat::Event::TextAppended { id, text } => {
                if let Some(live) = self.live.as_mut().filter(|live| live.id == *id) {
                    live.text.push_str(text);
                }
                None
            }
            chat::Event::ChiefBusy(false) => {
                self.live = None;
                None
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: UnixMs = 1_000_000;

    fn chief(id: &str, text: &str) -> Message {
        Message {
            id: id.into(),
            role: Role::Chief,
            text: text.into(),
            at: NOW,
            routed: Vec::new(),
            reply_to: None,
            audio: None,
            error: None,
            attachments: Vec::new(),
        }
    }

    fn upserted(message: &Message) -> Event {
        Event::Chat(chat::Event::MessageUpserted(message.clone()))
    }

    fn streamed(watch: &mut Watch, id: &str) -> Message {
        let more = Event::Chat(chat::Event::TextAppended {
            id: id.into(),
            text: " en marcha".into(),
        });
        for event in [
            Event::Chat(chat::Event::ChiefBusy(true)),
            upserted(&chief(id, "Van")),
            more,
        ] {
            assert_eq!(watch.event(&event, false, NOW), None);
        }
        chief(id, "Van en marcha")
    }

    fn gated() -> (WorkspaceState, Agent) {
        let state = mh_fixtures::demo();
        let agents = state.agents.agents.iter();
        let agent = agents.clone().find(|a| open_gate(a).is_some()).unwrap();
        let agent = agent.clone();
        (state, agent)
    }

    fn opened(agent: &Agent) -> Event {
        Event::Agents(agents::Event::AgentUpserted(Box::new(agent.clone())))
    }

    #[test]
    fn a_finished_reply_is_told_once() {
        let mut watch = Watch::default();
        let whole = streamed(&mut watch, "m1");
        let told = watch.event(&upserted(&whole), false, NOW);
        assert_eq!(told, Some(Notice::Reply(whole.clone())));
        let mut routed = whole;
        routed.routed.push("nori".into());
        assert_eq!(watch.event(&upserted(&routed), false, NOW), None);
        assert_eq!(watch.event(&upserted(&routed), false, NOW), None);
    }

    #[test]
    fn a_reply_that_names_agents_halfway_is_not_finished() {
        let mut watch = Watch::default();
        let mut whole = streamed(&mut watch, "m1");
        whole.routed.push("nori".into());
        assert_eq!(watch.event(&upserted(&whole), false, NOW), None);
        assert!(watch.event(&upserted(&whole), false, NOW).is_some());
    }

    #[test]
    fn a_stopped_reply_is_not_told() {
        let mut watch = Watch::default();
        streamed(&mut watch, "m1");
        let idle = Event::Chat(chat::Event::ChiefBusy(false));
        assert_eq!(watch.event(&idle, false, NOW), None);
    }

    #[test]
    fn a_failure_is_told_even_without_text() {
        let mut watch = Watch::default();
        let failed = Message {
            error: Some("sin cuota".into()),
            ..chief("m1", "")
        };
        let told = watch.event(&upserted(&failed), false, NOW);
        assert_eq!(told, Some(Notice::Reply(failed)));
    }

    #[test]
    fn a_reply_the_owner_is_watching_is_not_told_later() {
        let mut watch = Watch::default();
        let whole = streamed(&mut watch, "m1");
        assert_eq!(watch.event(&upserted(&whole), true, NOW), None);
        assert_eq!(watch.event(&upserted(&whole), false, NOW), None);
    }

    #[test]
    fn a_reply_cut_by_a_restart_is_told_when_it_ends() {
        let mut state = WorkspaceState::default();
        state.chat.chief_busy = true;
        state.chat.messages.push(chief("m1", "Van"));
        let mut watch = Watch::new(&state, &BTreeSet::new(), NOW);
        let more = Event::Chat(chat::Event::TextAppended {
            id: "m1".into(),
            text: " en marcha".into(),
        });
        assert_eq!(watch.event(&more, false, NOW), None);
        let whole = chief("m1", "Van en marcha");
        assert!(watch.event(&upserted(&whole), false, NOW).is_some());
    }

    #[test]
    fn a_gate_is_told_once_when_the_owner_is_away() {
        let (_, agent) = gated();
        let mut watch = Watch::default();
        let told = watch.event(&opened(&agent), false, NOW);
        assert_eq!(told, Some(Notice::Gate(Box::new(agent.clone()))));
        assert_eq!(watch.event(&opened(&agent), false, NOW), None);
        assert_eq!(watch.next(), None);
    }

    #[test]
    fn a_gate_the_owner_leaves_open_for_a_minute_is_told_anyway() {
        let (state, agent) = gated();
        let mut watch = Watch::default();
        assert_eq!(watch.event(&opened(&agent), true, NOW), None);
        assert_eq!(watch.next(), Some(NOW + PATIENCE_MS));
        assert_eq!(watch.due(&state, NOW + PATIENCE_MS - 1), []);
        let told = watch.due(&state, NOW + PATIENCE_MS);
        assert_eq!(told, [Notice::Gate(Box::new(agent))]);
        assert_eq!(watch.next(), None);
    }

    #[test]
    fn an_answered_gate_is_not_told() {
        let (mut state, agent) = gated();
        let mut watch = Watch::default();
        watch.event(&opened(&agent), true, NOW);
        let answered = state.agents.agents.iter_mut().find(|a| a.id == agent.id);
        answered.unwrap().status = Status::Running;
        assert_eq!(watch.due(&state, NOW + PATIENCE_MS), []);
    }

    #[test]
    fn a_restart_keeps_the_minute_of_a_recent_gate_and_forgets_older_ones() {
        let (state, agent) = gated();
        let asked = open_gate(&agent).unwrap().requested_at;
        let untold = BTreeSet::new();
        assert_eq!(
            Watch::new(&state, &untold, asked + 1).next(),
            Some(asked + PATIENCE_MS)
        );
        let mut late = Watch::new(&state, &untold, asked + PATIENCE_MS);
        assert_eq!(late.next(), None);
        assert_eq!(late.event(&opened(&agent), false, NOW), None);
    }

    #[test]
    fn a_restart_does_not_repeat_a_gate_already_told() {
        let (state, agent) = gated();
        let asked = open_gate(&agent).unwrap().requested_at;
        let told = BTreeSet::from([gate_key(&agent).unwrap()]);
        let mut watch = Watch::new(&state, &told, asked + 1);
        assert_eq!(watch.next(), None);
        assert_eq!(watch.event(&opened(&agent), false, NOW), None);
    }

    #[test]
    fn a_gap_in_the_events_does_not_lose_a_reply() {
        let mut state = WorkspaceState::default();
        state.chat.messages.push(chief("m1", "Listo"));
        let mut watch = Watch::new(&state, &BTreeSet::new(), NOW);
        assert_eq!(watch.catch_up(&state, false, NOW), []);
        let whole = chief("m2", "Van en marcha");
        state.chat.messages.push(whole.clone());
        let told = watch.catch_up(&state, false, NOW);
        assert_eq!(told, [Notice::Reply(whole.clone())]);
        assert_eq!(watch.event(&upserted(&whole), false, NOW), None);
        state.chat.messages.push(chief("m3", "Visto"));
        assert_eq!(watch.catch_up(&state, true, NOW), []);
        assert_eq!(watch.catch_up(&state, false, NOW), []);
    }

    #[test]
    fn a_gap_in_the_events_does_not_lose_a_gate() {
        let (state, agent) = gated();
        let mut watch = Watch::default();
        watch.listen_again(&state.chat);
        let told = watch.catch_up(&state, false, NOW);
        assert_eq!(told, [Notice::Gate(Box::new(agent))]);
        assert_eq!(watch.catch_up(&state, false, NOW), []);
    }

    #[test]
    fn closing_a_held_gate_immediately_clears_its_timer() {
        let (_, agent) = gated();
        let mut watch = Watch::default();
        assert_eq!(watch.event(&opened(&agent), true, NOW), None);
        assert_eq!(watch.next(), Some(NOW + PATIENCE_MS));

        let mut closed = agent.clone();
        closed.status = Status::Running;
        closed.inspector = None;
        assert_eq!(watch.event(&opened(&closed), true, NOW + 1_000), None);
        assert_eq!(watch.next(), None);
        assert!(watch.held_gates().is_empty());
        // Even a stale replay of the same gate must never notify again.
        assert_eq!(watch.event(&opened(&agent), false, NOW + 2_000), None);
    }

    #[test]
    fn catch_up_drops_held_timers_for_resolved_gates() {
        let (mut state, agent) = gated();
        let mut watch = Watch::default();
        watch.listen_again(&state.chat);
        assert_eq!(watch.event(&opened(&agent), true, NOW), None);
        assert_eq!(watch.next(), Some(NOW + PATIENCE_MS));

        let resolved = state
            .agents
            .agents
            .iter_mut()
            .find(|a| a.id == agent.id)
            .unwrap();
        resolved.status = Status::Done;
        resolved.inspector = None;
        assert_eq!(watch.catch_up(&state, false, NOW + 1_000), []);
        assert_eq!(watch.next(), None);
    }
}
