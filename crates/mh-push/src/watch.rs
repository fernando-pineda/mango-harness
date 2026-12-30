use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use mh_protocol::agents::{
    self, Agent, AgentMessage, AgentMessageSender, Gate, Group, GroupMessage, GroupSender,
    Inspector, Status, TaskTarget,
};
use mh_protocol::chat::{self, Message, Role};
use mh_protocol::{AgentId, Event, GroupId, MessageId, UnixMs, WorkspaceState};

pub const PATIENCE_MS: i64 = 60_000;
const SEEN_CAP: usize = 128;

pub type GateKey = (AgentId, String);

#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    Gate(Box<Agent>),
    Reply(Message),
    BotReply {
        bot: Box<Agent>,
        message: AgentMessage,
    },
    GroupReply {
        group: Box<Group>,
        bot: Box<Agent>,
        message: GroupMessage,
    },
}

#[derive(Default)]
struct SeenIds {
    order: VecDeque<MessageId>,
    set: HashSet<MessageId>,
}

impl SeenIds {
    fn insert(&mut self, id: MessageId) -> bool {
        if !self.set.insert(id.clone()) {
            return false;
        }
        self.order.push_back(id);
        while self.order.len() > SEEN_CAP {
            if let Some(oldest) = self.order.pop_front() {
                self.set.remove(&oldest);
            }
        }
        true
    }

    fn contains(&self, id: &str) -> bool {
        self.set.contains(id)
    }
}

#[derive(Default)]
pub struct Watch {
    live: Option<Message>,
    ended: Option<MessageId>,
    seen: HashSet<GateKey>,
    held: HashMap<GateKey, UnixMs>,
    bots_seeded: bool,
    known_bots: HashSet<AgentId>,
    known_bot_groups: HashSet<GroupId>,
    live_bots: HashMap<AgentId, AgentMessage>,
    seen_bots: HashMap<AgentId, SeenIds>,
    seen_groups: HashMap<GroupId, SeenIds>,
}

impl Notice {
    pub fn id(&self) -> String {
        match self {
            Self::Gate(agent) => {
                let gate = open_gate(agent).map_or("", |gate| &gate.id);
                format!("{}/{gate}", agent.id)
            }
            Self::Reply(message) => message.id.clone(),
            Self::BotReply { bot, message } => format!("bot/{}/{}", bot.id, message.id),
            Self::GroupReply { group, message, .. } => {
                format!("bot-group/{}/{}", group.id, message.id)
            }
        }
    }

    pub fn gate(&self) -> Option<GateKey> {
        match self {
            Self::Gate(agent) => gate_key(agent),
            Self::Reply(_) | Self::BotReply { .. } | Self::GroupReply { .. } => None,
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

pub fn is_no_reply(text: &str) -> bool {
    let trimmed = text.trim().trim_end_matches(['.', '!']).trim();
    trimmed.eq_ignore_ascii_case("[NO_REPLY]") || trimmed.eq_ignore_ascii_case("NO_REPLY")
}

fn reply(ended: Message, owner_is_here: bool) -> Option<Notice> {
    let says_something = ended.error.is_some() || !ended.text.trim().is_empty();
    (says_something && !owner_is_here).then_some(Notice::Reply(ended))
}

fn has_meaningful_body(text: &str, error: Option<&str>) -> bool {
    if error.is_some() {
        return true;
    }
    let trimmed = text.trim();
    if trimmed.is_empty() || is_no_reply(trimmed) {
        return false;
    }
    !trimmed.rsplit("\n\n").next().is_some_and(is_no_reply)
}

fn is_mirrored_group_text(direct: &str, group: &str) -> bool {
    let direct = direct.trim();
    let group = group.trim();
    if direct == group {
        return true;
    }
    if group.is_empty() {
        return false;
    }
    direct.strip_suffix(group).is_some_and(|prefix| {
        prefix.ends_with("\n\n")
            || prefix.ends_with('\n')
            || (group.len() >= 12 && prefix.ends_with(['.', '!', '?', ':']))
    })
}

fn group_member_bots<'a>(group: &Group, state: &'a agents::State) -> Vec<&'a Agent> {
    let mut bots = Vec::new();
    for agent in state.bots() {
        if group.matches_member(agent) && !bots.iter().any(|b: &&Agent| b.id == agent.id) {
            bots.push(agent);
        }
    }
    bots
}

fn active_supervisor<'a>(group: &Group, state: &'a agents::State) -> Option<&'a Agent> {
    let chief = group.chief.as_deref()?;
    state.bots().find(|bot| {
        !bot.is_bot_paused()
            && (bot.id == chief
                || bot.profile_id.as_deref() == Some(chief)
                || bot.name.eq_ignore_ascii_case(chief))
    })
}

fn is_mention_boundary(rest: &str) -> bool {
    match rest.chars().next() {
        None => true,
        Some(c) => {
            c.is_whitespace()
                || matches!(c, ',' | ':' | ';' | '.' | '!' | '?' | '-' | '/' | ')' | ']')
        }
    }
}

pub fn is_internal_bot_message(
    text: &str,
    group: &Group,
    sender_id: &str,
    agents: &agents::State,
) -> bool {
    let trimmed = text.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("[internal]")
        || lower.starts_with("[handoff]")
        || lower.starts_with("[bot group:")
    {
        return true;
    }
    let Some(after_at) = trimmed.strip_prefix('@') else {
        return false;
    };
    let after_lower = after_at.to_ascii_lowercase();
    let mut targets: Vec<String> = Vec::new();
    for bot in group_member_bots(group, agents) {
        if bot.id == sender_id {
            continue;
        }
        if !bot.name.trim().is_empty() {
            targets.push(bot.name.trim().to_ascii_lowercase());
        }
        if !bot.id.trim().is_empty() {
            targets.push(bot.id.trim().to_ascii_lowercase());
        }
    }
    targets.sort_by_key(|t| std::cmp::Reverse(t.len()));
    targets.iter().any(|target| {
        after_lower
            .strip_prefix(target.as_str())
            .is_some_and(is_mention_boundary)
    })
}

fn latest_bot_scheduled_task<'a>(
    bot: &Agent,
    message_id: &str,
    state: &'a agents::State,
) -> Option<&'a agents::ScheduledTask> {
    let mut before = false;
    for msg in bot.messages.iter().rev() {
        if !before {
            if msg.id == message_id {
                before = true;
            }
            continue;
        }
        if msg.sender == AgentMessageSender::Owner || msg.agent_completion.is_some() {
            return None;
        }
        if let Some(notice) = &msg.scheduled_run {
            return state
                .scheduled_tasks
                .iter()
                .find(|task| task.id == notice.task_id);
        }
    }
    None
}

fn latest_group_scheduled_task<'a>(
    group: &Group,
    message_id: &str,
    state: &'a agents::State,
) -> Option<&'a agents::ScheduledTask> {
    let mut before = false;
    for msg in group.messages.iter().rev() {
        if !before {
            if msg.id == message_id {
                before = true;
            }
            continue;
        }
        if matches!(msg.sender, GroupSender::Owner) {
            return None;
        }
        if let Some(notice) = &msg.scheduled_run {
            return state
                .scheduled_tasks
                .iter()
                .find(|task| task.id == notice.task_id);
        }
    }
    None
}

fn task_excludes_supervisor(task: &agents::ScheduledTask, supervisor: &Agent) -> bool {
    let TaskTarget::Group { assignees, .. } = &task.target else {
        return false;
    };
    !assignees.is_empty()
        && !assignees
            .iter()
            .any(|a| a == &supervisor.id || a.eq_ignore_ascii_case(&supervisor.name))
}

fn bot_should_notify(bot: &Agent, message: &AgentMessage, state: &WorkspaceState) -> bool {
    let Some(cfg) = &bot.bot else {
        return false;
    };
    if !cfg.notifications {
        return false;
    }
    if message.sender != AgentMessageSender::Agent
        || message.scheduled_run.is_some()
        || message.agent_completion.is_some()
    {
        return false;
    }
    if !has_meaningful_body(&message.text, message.error.as_deref()) {
        return false;
    }
    if latest_bot_scheduled_task(bot, &message.id, &state.agents).is_some_and(|task| !task.notify) {
        return false;
    }
    true
}

fn group_should_notify(
    group: &Group,
    bot: &Agent,
    message: &GroupMessage,
    state: &WorkspaceState,
) -> bool {
    if !group.is_bot_group || !group.notifications {
        return false;
    }
    let Some(cfg) = &bot.bot else {
        return false;
    };
    if !cfg.notifications || message.scheduled_run.is_some() {
        return false;
    }
    if !has_meaningful_body(&message.text, message.error.as_deref()) {
        return false;
    }
    if is_internal_bot_message(&message.text, group, &bot.id, &state.agents) {
        return false;
    }
    let scheduled = latest_group_scheduled_task(group, &message.id, &state.agents);
    if scheduled.is_some_and(|task| !task.notify) {
        return false;
    }
    if let Some(supervisor) = active_supervisor(group, &state.agents)
        && bot.id != supervisor.id
    {
        let assigned_without_supervisor =
            scheduled.is_some_and(|task| task_excludes_supervisor(task, supervisor));
        if !assigned_without_supervisor {
            return false;
        }
    }
    true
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
        watch.seed_bots(state);
        watch
    }

    fn seed_bots(&mut self, state: &WorkspaceState) {
        self.known_bots.clear();
        for agent in state.agents.bots() {
            self.known_bots.insert(agent.id.clone());
            let seen = self.seen_bots.entry(agent.id.clone()).or_default();
            if let Some(last) = agent.messages.iter().rfind(|m| {
                m.sender == AgentMessageSender::Agent
                    && m.scheduled_run.is_none()
                    && m.agent_completion.is_none()
            }) {
                seen.insert(last.id.clone());
            }
        }
        self.known_bot_groups.clear();
        for group in state.agents.bot_groups() {
            self.known_bot_groups.insert(group.id.clone());
            let seen = self.seen_groups.entry(group.id.clone()).or_default();
            if let Some(last) = group.messages.iter().rfind(|m| {
                matches!(m.sender, GroupSender::Agent { .. }) && m.scheduled_run.is_none()
            }) {
                seen.insert(last.id.clone());
            }
        }
        self.bots_seeded = true;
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
        let mut notices: Vec<Notice> = (state.chat.messages.iter())
            .rfind(|message| self.ended != ended && self.ended.as_ref() == Some(&message.id))
            .and_then(|message| reply(message.clone(), owner_is_here))
            .into_iter()
            .collect();

        if !self.bots_seeded {
            self.seed_bots(state);
            for agent in &state.agents.agents {
                if let Some(gate) = self.agent_gate(agent, owner_is_here, now) {
                    notices.push(gate);
                }
            }
            return notices;
        }

        self.known_bots = state.agents.bots().map(|b| b.id.clone()).collect();
        self.known_bot_groups = state.agents.bot_groups().map(|g| g.id.clone()).collect();
        self.live_bots.retain(|id, _| self.known_bots.contains(id));
        self.seen_bots.retain(|id, _| self.known_bots.contains(id));
        self.seen_groups
            .retain(|id, _| self.known_bot_groups.contains(id));

        let mut group_texts_by_bot: HashMap<AgentId, Vec<String>> = HashMap::new();
        for group in state.agents.bot_groups() {
            let seen = self.seen_groups.entry(group.id.clone()).or_default();
            let start = group
                .messages
                .iter()
                .rposition(|m| seen.contains(&m.id))
                .map_or(0, |idx| idx + 1);
            for msg in &group.messages[start..] {
                let GroupSender::Agent { id: bot_id, .. } = &msg.sender else {
                    continue;
                };
                if msg.scheduled_run.is_some() || !seen.insert(msg.id.clone()) {
                    continue;
                }
                if !msg.text.trim().is_empty() {
                    group_texts_by_bot
                        .entry(bot_id.clone())
                        .or_default()
                        .push(msg.text.trim().to_owned());
                }
                if owner_is_here {
                    continue;
                }
                if let Some(bot) = state.agents.agents.iter().find(|a| a.id == *bot_id)
                    && group_should_notify(group, bot, msg, state)
                {
                    notices.push(Notice::GroupReply {
                        group: Box::new(group.clone()),
                        bot: Box::new(bot.clone()),
                        message: msg.clone(),
                    });
                }
            }
        }

        for agent in &state.agents.agents {
            if let Some(gate) = self.agent_gate(agent, owner_is_here, now) {
                notices.push(gate);
            }
            if !agent.is_bot() || !matches!(agent.status, Status::Done | Status::Failed) {
                continue;
            }
            self.live_bots.remove(&agent.id);
            let seen = self.seen_bots.entry(agent.id.clone()).or_default();
            let start = agent
                .messages
                .iter()
                .rposition(|m| seen.contains(&m.id))
                .map_or(0, |idx| idx + 1);
            let mirrored = group_texts_by_bot.get(&agent.id);
            for msg in &agent.messages[start..] {
                if msg.sender != AgentMessageSender::Agent
                    || msg.scheduled_run.is_some()
                    || msg.agent_completion.is_some()
                    || !seen.insert(msg.id.clone())
                {
                    continue;
                }
                if owner_is_here {
                    continue;
                }
                if mirrored
                    .is_some_and(|texts| texts.iter().any(|t| is_mirrored_group_text(&msg.text, t)))
                {
                    continue;
                }
                if bot_should_notify(agent, msg, state) {
                    notices.push(Notice::BotReply {
                        bot: Box::new(agent.clone()),
                        message: msg.clone(),
                    });
                }
            }
        }
        notices
    }

    pub fn event(
        &mut self,
        event: &Event,
        owner_is_here: bool,
        now: UnixMs,
        snapshot: impl FnOnce() -> WorkspaceState,
    ) -> Option<Notice> {
        match event {
            Event::Chat(event) => reply(self.chat(event)?, owner_is_here),
            Event::Agents(agents::Event::AgentUpserted(agent)) => {
                if let Some(gate) = self.agent_gate(agent, owner_is_here, now) {
                    return Some(gate);
                }
                if agent.is_bot() {
                    self.known_bots.insert(agent.id.clone());
                    let settled_turn = agent.status == Status::Done
                        || (agent.status == Status::Running && agent.activity.is_none());
                    if settled_turn {
                        let msg = self.live_bots.remove(&agent.id)?;
                        self.seen_bots
                            .entry(agent.id.clone())
                            .or_default()
                            .insert(msg.id.clone());
                        if owner_is_here {
                            return None;
                        }
                        let state = snapshot();
                        let current = state
                            .agents
                            .agents
                            .iter()
                            .find(|a| a.id == agent.id)
                            .unwrap_or(agent);
                        if bot_should_notify(current, &msg, &state) {
                            return Some(Notice::BotReply {
                                bot: Box::new(current.clone()),
                                message: msg,
                            });
                        }
                    } else if agent.status == Status::Failed {
                        self.live_bots.remove(&agent.id);
                    }
                } else {
                    self.known_bots.remove(&agent.id);
                    self.live_bots.remove(&agent.id);
                    self.seen_bots.remove(&agent.id);
                }
                None
            }
            Event::Agents(agents::Event::GroupUpserted(group)) => {
                if group.is_bot_group {
                    self.known_bot_groups.insert(group.id.clone());
                } else {
                    self.known_bot_groups.remove(&group.id);
                    self.seen_groups.remove(&group.id);
                }
                None
            }
            Event::Agents(agents::Event::AgentMessageUpserted { agent, message }) => {
                if !self.known_bots.contains(agent)
                    || message.sender != AgentMessageSender::Agent
                    || message.scheduled_run.is_some()
                    || message.agent_completion.is_some()
                {
                    return None;
                }
                if self
                    .seen_bots
                    .get(agent)
                    .is_some_and(|seen| seen.contains(&message.id))
                {
                    return None;
                }
                if message.error.is_some() {
                    self.live_bots.remove(agent);
                    self.seen_bots
                        .entry(agent.clone())
                        .or_default()
                        .insert(message.id.clone());
                    if owner_is_here {
                        return None;
                    }
                    let state = snapshot();
                    let bot = state.agents.agents.iter().find(|a| a.id == *agent)?;
                    if bot_should_notify(bot, message, &state) {
                        return Some(Notice::BotReply {
                            bot: Box::new(bot.clone()),
                            message: (**message).clone(),
                        });
                    }
                    return None;
                }
                self.live_bots.insert(agent.clone(), (**message).clone());
                None
            }
            Event::Agents(agents::Event::AgentTextAppended { agent, id, text }) => {
                if !self.known_bots.contains(agent) {
                    return None;
                }
                if let Some(live) = self.live_bots.get_mut(agent).filter(|m| m.id == *id) {
                    live.text.push_str(text);
                }
                None
            }
            Event::Agents(agents::Event::GroupMessageUpserted { group, message }) => {
                if !self.known_bot_groups.contains(group) {
                    return None;
                }
                let GroupSender::Agent { id: bot_id, .. } = &message.sender else {
                    return None;
                };
                if message.scheduled_run.is_some() {
                    return None;
                }
                // Suppress mirrored direct-chat notification when the live direct buffer
                // matches the text posted to the group (including multi-segment pre-tool + final).
                let is_mirror = self
                    .live_bots
                    .get(bot_id)
                    .is_some_and(|live| is_mirrored_group_text(&live.text, &message.text));
                if is_mirror && let Some(live) = self.live_bots.remove(bot_id) {
                    self.seen_bots
                        .entry(bot_id.clone())
                        .or_default()
                        .insert(live.id);
                }
                if !self
                    .seen_groups
                    .entry(group.clone())
                    .or_default()
                    .insert(message.id.clone())
                {
                    return None;
                }
                if owner_is_here {
                    return None;
                }
                let state = snapshot();
                let found_group = state.agents.groups.iter().find(|g| g.id == *group)?;
                let found_bot = state.agents.agents.iter().find(|a| a.id == *bot_id)?;
                if group_should_notify(found_group, found_bot, message, &state) {
                    return Some(Notice::GroupReply {
                        group: Box::new(found_group.clone()),
                        bot: Box::new(found_bot.clone()),
                        message: (**message).clone(),
                    });
                }
                None
            }
            Event::Agents(agents::Event::AgentRemoved { id }) => {
                self.seen.retain(|(agent, _)| agent != id);
                self.held.retain(|(agent, _), _| agent != id);
                self.known_bots.remove(id);
                self.live_bots.remove(id);
                self.seen_bots.remove(id);
                None
            }
            Event::Agents(agents::Event::GroupRemoved { id }) => {
                self.known_bot_groups.remove(id);
                self.seen_groups.remove(id);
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

    fn agent_gate(&mut self, agent: &Agent, owner_is_here: bool, now: UnixMs) -> Option<Notice> {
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
    use mh_protocol::agents::{
        AgentAvatar, BotConfig, RunStatus, SchedulePreset, ScheduledRunNotice, ScheduledTask,
        TaskSchedule,
    };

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

    fn bot(id: &str, name: &str, notifications: bool) -> Agent {
        Agent {
            id: id.into(),
            name: name.into(),
            folder: "ops".into(),
            provider: "anthropic".into(),
            model: None,
            effort: None,
            task: "Ops".into(),
            status: Status::Running,
            started_at: NOW,
            finished_at: None,
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: AgentAvatar {
                shape: "star".into(),
                color: "#f29191".into(),
                expression: None,
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            archived: false,
            recovered: false,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
            tool_count: 0,
            thinking_count: 0,
            activity_rev: 0,
            bot: Some(BotConfig {
                role: "Operations".into(),
                expression: "neutral".into(),
                notifications,
                ..BotConfig::default()
            }),
        }
    }

    fn bot_group(
        id: &str,
        name: &str,
        members: &[&str],
        chief: Option<&str>,
        notify: bool,
    ) -> Group {
        Group {
            id: id.into(),
            name: name.into(),
            members: members.iter().map(|s| (*s).to_owned()).collect(),
            chief: chief.map(ToOwned::to_owned),
            rules: String::new(),
            project: Some("growth".into()),
            is_bot_group: true,
            notifications: notify,
            pinned: false,
            created_at: NOW,
            updated_at: NOW,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        }
    }

    fn bot_msg(id: &str, text: &str, error: Option<&str>) -> AgentMessage {
        AgentMessage {
            id: id.into(),
            sender: AgentMessageSender::Agent,
            text: text.into(),
            at: NOW,
            attachments: Vec::new(),
            error: error.map(ToOwned::to_owned),
            scheduled_run: None,
            agent_completion: None,
            reply_to: None,
        }
    }

    fn group_msg(id: &str, sender: &Agent, text: &str) -> GroupMessage {
        GroupMessage {
            id: id.into(),
            sender: GroupSender::Agent {
                id: sender.id.clone(),
                name: sender.name.clone(),
                folder: sender.folder.clone(),
                avatar: sender.avatar.clone(),
            },
            text: text.into(),
            at: NOW,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,
            reply_to: None,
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
            assert_eq!(
                watch.event(&event, false, NOW, WorkspaceState::default),
                None
            );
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
        let told = watch.event(&upserted(&whole), false, NOW, WorkspaceState::default);
        assert_eq!(told, Some(Notice::Reply(whole.clone())));
        let mut routed = whole;
        routed.routed.push("nori".into());
        assert_eq!(
            watch.event(&upserted(&routed), false, NOW, WorkspaceState::default),
            None
        );
        assert_eq!(
            watch.event(&upserted(&routed), false, NOW, WorkspaceState::default),
            None
        );
    }

    #[test]
    fn a_reply_that_names_agents_halfway_is_not_finished() {
        let mut watch = Watch::default();
        let mut whole = streamed(&mut watch, "m1");
        whole.routed.push("nori".into());
        assert_eq!(
            watch.event(&upserted(&whole), false, NOW, WorkspaceState::default),
            None
        );
        assert!(
            watch
                .event(&upserted(&whole), false, NOW, WorkspaceState::default)
                .is_some()
        );
    }

    #[test]
    fn a_stopped_reply_is_not_told() {
        let mut watch = Watch::default();
        streamed(&mut watch, "m1");
        let idle = Event::Chat(chat::Event::ChiefBusy(false));
        assert_eq!(
            watch.event(&idle, false, NOW, WorkspaceState::default),
            None
        );
    }

    #[test]
    fn a_failure_is_told_even_without_text() {
        let mut watch = Watch::default();
        let failed = Message {
            error: Some("sin cuota".into()),
            ..chief("m1", "")
        };
        let told = watch.event(&upserted(&failed), false, NOW, WorkspaceState::default);
        assert_eq!(told, Some(Notice::Reply(failed)));
    }

    #[test]
    fn a_reply_the_owner_is_watching_is_not_told_later() {
        let mut watch = Watch::default();
        let whole = streamed(&mut watch, "m1");
        assert_eq!(
            watch.event(&upserted(&whole), true, NOW, WorkspaceState::default),
            None
        );
        assert_eq!(
            watch.event(&upserted(&whole), false, NOW, WorkspaceState::default),
            None
        );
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
        assert_eq!(
            watch.event(&more, false, NOW, WorkspaceState::default),
            None
        );
        let whole = chief("m1", "Van en marcha");
        assert!(
            watch
                .event(&upserted(&whole), false, NOW, WorkspaceState::default)
                .is_some()
        );
    }

    #[test]
    fn a_gate_is_told_once_when_the_owner_is_away() {
        let (_, agent) = gated();
        let mut watch = Watch::default();
        let told = watch.event(&opened(&agent), false, NOW, WorkspaceState::default);
        assert_eq!(told, Some(Notice::Gate(Box::new(agent.clone()))));
        assert_eq!(
            watch.event(&opened(&agent), false, NOW, WorkspaceState::default),
            None
        );
        assert_eq!(watch.next(), None);
    }

    #[test]
    fn a_gate_the_owner_leaves_open_for_a_minute_is_told_anyway() {
        let (state, agent) = gated();
        let mut watch = Watch::default();
        assert_eq!(
            watch.event(&opened(&agent), true, NOW, WorkspaceState::default),
            None
        );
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
        watch.event(&opened(&agent), true, NOW, WorkspaceState::default);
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
        assert_eq!(
            late.event(&opened(&agent), false, NOW, WorkspaceState::default),
            None
        );
    }

    #[test]
    fn a_restart_does_not_repeat_a_gate_already_told() {
        let (state, agent) = gated();
        let asked = open_gate(&agent).unwrap().requested_at;
        let told = BTreeSet::from([gate_key(&agent).unwrap()]);
        let mut watch = Watch::new(&state, &told, asked + 1);
        assert_eq!(watch.next(), None);
        assert_eq!(
            watch.event(&opened(&agent), false, NOW, WorkspaceState::default),
            None
        );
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
        assert_eq!(
            watch.event(&upserted(&whole), false, NOW, WorkspaceState::default),
            None
        );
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
        assert_eq!(
            watch.event(&opened(&agent), true, NOW, WorkspaceState::default),
            None
        );
        assert_eq!(watch.next(), Some(NOW + PATIENCE_MS));

        let mut closed = agent.clone();
        closed.status = Status::Running;
        closed.inspector = None;
        assert_eq!(
            watch.event(&opened(&closed), true, NOW + 1_000, WorkspaceState::default),
            None
        );
        assert_eq!(watch.next(), None);
        assert!(watch.held_gates().is_empty());
        assert_eq!(
            watch.event(&opened(&agent), false, NOW + 2_000, WorkspaceState::default),
            None
        );
    }

    #[test]
    fn catch_up_drops_held_timers_for_resolved_gates() {
        let (mut state, agent) = gated();
        let mut watch = Watch::default();
        watch.listen_again(&state.chat);
        assert_eq!(
            watch.event(&opened(&agent), true, NOW, WorkspaceState::default),
            None
        );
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

    #[test]
    fn direct_bot_reply_notifies_when_away_and_respects_toggle_and_no_reply() {
        let mut state = WorkspaceState::default();
        let ops = bot("bot-ops", "Ops", true);
        state.agents.agents.push(ops.clone());
        let mut watch = Watch::new(&state, &BTreeSet::new(), NOW);

        let chunk1 = Event::Agents(agents::Event::AgentMessageUpserted {
            agent: "bot-ops".into(),
            message: Box::new(bot_msg("am-1", "Pay Olmo ", None)),
        });
        let chunk2 = Event::Agents(agents::Event::AgentTextAppended {
            agent: "bot-ops".into(),
            id: "am-1".into(),
            text: "Paper $4,820?".into(),
        });
        state.apply(&chunk1);
        state.apply(&chunk2);
        assert_eq!(watch.event(&chunk1, false, NOW, || state.clone()), None);
        assert_eq!(watch.event(&chunk2, false, NOW, || state.clone()), None);

        let mut done = ops.clone();
        done.status = Status::Done;
        let finish = opened(&done);
        state.apply(&finish);
        let notice = watch.event(&finish, false, NOW, || state.clone());
        match notice {
            Some(Notice::BotReply { bot, message }) => {
                assert_eq!(bot.id, "bot-ops");
                assert_eq!(message.text, "Pay Olmo Paper $4,820?");
            }
            other => panic!("expected BotReply, got {other:?}"),
        }

        // [NO_REPLY] is ignored.
        let silent = Event::Agents(agents::Event::AgentMessageUpserted {
            agent: "bot-ops".into(),
            message: Box::new(bot_msg("am-2", "[NO_REPLY]", None)),
        });
        state.apply(&silent);
        assert_eq!(watch.event(&silent, false, NOW, || state.clone()), None);
        assert_eq!(watch.event(&finish, false, NOW, || state.clone()), None);

        // Muted bot does not notify.
        state.agents.agents[0].bot.as_mut().unwrap().notifications = false;
        let muted = Event::Agents(agents::Event::AgentMessageUpserted {
            agent: "bot-ops".into(),
            message: Box::new(bot_msg("am-3", "Ping", None)),
        });
        state.apply(&muted);
        assert_eq!(watch.event(&muted, false, NOW, || state.clone()), None);
        let mut muted_done = state.agents.agents[0].clone();
        muted_done.status = Status::Done;
        assert_eq!(
            watch.event(&opened(&muted_done), false, NOW, || state.clone()),
            None
        );
    }

    #[test]
    fn direct_bot_reply_is_suppressed_while_owner_is_present() {
        let mut state = WorkspaceState::default();
        let ops = bot("bot-ops", "Ops", true);
        state.agents.agents.push(ops.clone());
        let mut watch = Watch::new(&state, &BTreeSet::new(), NOW);

        let msg = Event::Agents(agents::Event::AgentMessageUpserted {
            agent: "bot-ops".into(),
            message: Box::new(bot_msg("am-1", "Pay Olmo Paper $4,820?", None)),
        });
        state.apply(&msg);
        assert_eq!(watch.event(&msg, true, NOW, || state.clone()), None);

        let mut done = ops;
        done.status = Status::Done;
        let finish = opened(&done);
        state.apply(&finish);
        assert_eq!(watch.event(&finish, true, NOW, || state.clone()), None);
        // Must not fire later after owner leaves.
        assert_eq!(watch.event(&finish, false, NOW, || state.clone()), None);
    }

    #[test]
    fn supervised_bot_group_notifies_supervisor_and_ignores_internal_noise() {
        let mut state = WorkspaceState::default();
        let luna = bot("bot-luna", "Luna", true);
        let designer = bot("bot-design", "Designer", true);
        let group = bot_group(
            "grp-mkt",
            "Marketing",
            &["bot-luna", "bot-design"],
            Some("bot-luna"),
            true,
        );
        state.agents.agents.push(luna.clone());
        state.agents.agents.push(designer.clone());
        state.agents.groups.push(group);
        let mut watch = Watch::new(&state, &BTreeSet::new(), NOW);

        // 1. Supervisor delegating to another bot (@Designer ...) -> internal noise, suppressed.
        let delegate = Event::Agents(agents::Event::GroupMessageUpserted {
            group: "grp-mkt".into(),
            message: Box::new(group_msg("gm-1", &luna, "@Designer genera el brief PDF")),
        });
        state.apply(&delegate);
        assert_eq!(watch.event(&delegate, false, NOW, || state.clone()), None);

        // 2. Non-supervisor member posting intermediate draft -> suppressed in supervised group.
        let member_stream = Event::Agents(agents::Event::AgentMessageUpserted {
            agent: "bot-design".into(),
            message: Box::new(bot_msg("am-d1", "Aquí va el borrador", None)),
        });
        let member_post = Event::Agents(agents::Event::GroupMessageUpserted {
            group: "grp-mkt".into(),
            message: Box::new(group_msg("gm-2", &designer, "Aquí va el borrador")),
        });
        state.apply(&member_stream);
        state.apply(&member_post);
        assert_eq!(
            watch.event(&member_stream, false, NOW, || state.clone()),
            None
        );
        assert_eq!(
            watch.event(&member_post, false, NOW, || state.clone()),
            None
        );
        // Settling Designer after posting to group must NOT trigger a direct-bot push either.
        let mut designer_done = designer.clone();
        designer_done.status = Status::Done;
        let designer_finish = opened(&designer_done);
        state.apply(&designer_finish);
        assert_eq!(
            watch.event(&designer_finish, false, NOW, || state.clone()),
            None
        );

        // 3. Supervisor closing with [NO_REPLY] -> suppressed.
        let sup_silent = Event::Agents(agents::Event::GroupMessageUpserted {
            group: "grp-mkt".into(),
            message: Box::new(group_msg("gm-3", &luna, "[NO_REPLY]")),
        });
        state.apply(&sup_silent);
        assert_eq!(watch.event(&sup_silent, false, NOW, || state.clone()), None);

        // 4. Supervisor announcing PDF brief ready -> notifies!
        let sup_stream = Event::Agents(agents::Event::AgentMessageUpserted {
            agent: "bot-luna".into(),
            message: Box::new(bot_msg(
                "am-l1",
                "El brief PDF de @Designer está listo para revisar",
                None,
            )),
        });
        let sup_ready = Event::Agents(agents::Event::GroupMessageUpserted {
            group: "grp-mkt".into(),
            message: Box::new(group_msg(
                "gm-4",
                &luna,
                "El brief PDF de @Designer está listo para revisar",
            )),
        });
        state.apply(&sup_stream);
        state.apply(&sup_ready);
        assert_eq!(watch.event(&sup_stream, false, NOW, || state.clone()), None);
        let notice = watch.event(&sup_ready, false, NOW, || state.clone());
        match notice {
            Some(Notice::GroupReply {
                group,
                bot,
                message,
            }) => {
                assert_eq!(group.id, "grp-mkt");
                assert_eq!(bot.id, "bot-luna");
                assert_eq!(
                    message.text,
                    "El brief PDF de @Designer está listo para revisar"
                );
            }
            other => panic!("expected GroupReply, got {other:?}"),
        }
        // Settling Luna right after group post must NOT double-notify as direct bot reply.
        let mut luna_done = luna.clone();
        luna_done.status = Status::Done;
        let luna_finish = opened(&luna_done);
        state.apply(&luna_finish);
        assert_eq!(
            watch.event(&luna_finish, false, NOW, || state.clone()),
            None
        );

        // 5. Group notifications toggle off -> suppresses supervisor too.
        state.agents.groups[0].notifications = false;
        let muted_group = Event::Agents(agents::Event::GroupMessageUpserted {
            group: "grp-mkt".into(),
            message: Box::new(group_msg("gm-5", &luna, "Nuevo brief listo")),
        });
        state.apply(&muted_group);
        assert_eq!(
            watch.event(&muted_group, false, NOW, || state.clone()),
            None
        );
    }

    #[test]
    fn unsupervised_group_and_scheduled_task_notify_flags_work() {
        let mut state = WorkspaceState::default();
        let sol = bot("bot-sol", "Sol", true);
        let kira = bot("bot-kira", "Kira", true);
        let group = bot_group("grp-alerts", "Alerts", &["bot-sol", "bot-kira"], None, true);
        state.agents.agents.push(sol.clone());
        state.agents.agents.push(kira.clone());
        state.agents.groups.push(group);
        state.agents.scheduled_tasks.push(ScheduledTask {
            id: "task-quiet".into(),
            name: "Quiet check".into(),
            prompt: "Check".into(),
            target: TaskTarget::Group {
                group_id: "grp-alerts".into(),
                assignees: vec!["bot-sol".into()],
            },
            agent_profile: None,
            schedule: TaskSchedule {
                preset: SchedulePreset::Daily,
                ..TaskSchedule::default()
            },
            enabled: true,
            notify: false,
            next_run_at: None,
            last_run_at: None,
            runs: Vec::new(),
            created_at: NOW,
            updated_at: NOW,
        });
        let mut watch = Watch::new(&state, &BTreeSet::new(), NOW);

        // Unsupervised group: normal member reply notifies.
        let alert = Event::Agents(agents::Event::GroupMessageUpserted {
            group: "grp-alerts".into(),
            message: Box::new(group_msg("gm-1", &kira, "Conversion dropped 18%")),
        });
        state.apply(&alert);
        assert!(matches!(
            watch.event(&alert, false, NOW, || state.clone()),
            Some(Notice::GroupReply { .. })
        ));

        // Scheduled task with notify=false suppresses its reply.
        let run_notice = Event::Agents(agents::Event::GroupMessageUpserted {
            group: "grp-alerts".into(),
            message: Box::new(GroupMessage {
                id: "rn-1".into(),
                sender: GroupSender::Chief,
                text: String::new(),
                at: NOW + 1,
                attachments: Vec::new(),
                error: None,
                scheduled_run: Some(ScheduledRunNotice {
                    task_id: "task-quiet".into(),
                    task_name: "Quiet check".into(),
                    run_id: "run-1".into(),
                    at: NOW + 1,
                    status: RunStatus::Running,
                }),
                reply_to: None,
            }),
        });
        state.apply(&run_notice);
        assert_eq!(watch.event(&run_notice, false, NOW, || state.clone()), None);
        let quiet_reply = Event::Agents(agents::Event::GroupMessageUpserted {
            group: "grp-alerts".into(),
            message: Box::new(group_msg("gm-2", &sol, "All metrics steady")),
        });
        state.apply(&quiet_reply);
        assert_eq!(
            watch.event(&quiet_reply, false, NOW, || state.clone()),
            None
        );
    }

    #[test]
    fn catch_up_recovers_new_bot_and_group_replies_without_replaying_history() {
        let mut state = WorkspaceState::default();
        let mut ops = bot("bot-ops", "Ops", true);
        ops.status = Status::Done;
        ops.messages.push(bot_msg("am-old", "Old message", None));
        let mut luna = bot("bot-luna", "Luna", true);
        luna.status = Status::Done;
        let mut group = bot_group(
            "grp-growth",
            "Growth",
            &["bot-luna"],
            Some("bot-luna"),
            true,
        );
        group
            .messages
            .push(group_msg("gm-old", &luna, "Old group update"));
        state.agents.agents.push(ops);
        state.agents.agents.push(luna.clone());
        state.agents.groups.push(group);

        let mut watch = Watch::new(&state, &BTreeSet::new(), NOW);
        // Existing history must never be replayed.
        assert_eq!(watch.catch_up(&state, false, NOW), []);

        // New direct bot reply and group reply arrive during a broadcast lag.
        state.agents.agents[0]
            .messages
            .push(bot_msg("am-new", "Invoice ready", None));
        state.agents.agents[1]
            .messages
            .push(bot_msg("am-mirror", "Brief PDF ready", None));
        state.agents.groups[0]
            .messages
            .push(group_msg("gm-new", &luna, "Brief PDF ready"));

        let caught = watch.catch_up(&state, false, NOW);
        assert_eq!(caught.len(), 2);
        assert!(caught.iter().any(|n| matches!(
            n,
            Notice::BotReply { bot, message } if bot.id == "bot-ops" && message.id == "am-new"
        )));
        assert!(caught.iter().any(|n| matches!(
            n,
            Notice::GroupReply { group, bot, message }
                if group.id == "grp-growth" && bot.id == "bot-luna" && message.id == "gm-new"
        )));
        // Second catch_up does not duplicate.
        assert_eq!(watch.catch_up(&state, false, NOW), []);
    }

    #[test]
    fn non_bots_never_buffer_or_snapshot_and_direct_turn_survives_group_handoff_and_queued_notes() {
        let mut state = WorkspaceState::default();
        let mut deployed = bot("agent-nori", "Nori", true);
        deployed.bot = None;
        let ops = bot("bot-ops", "Ops", true);
        let designer = bot("bot-design", "Designer", true);
        let bot_grp = bot_group(
            "grp-mkt",
            "Marketing",
            &["bot-ops", "bot-design"],
            Some("bot-ops"),
            true,
        );
        let mut deployed_grp =
            bot_group("grp-dev", "Dev", &["agent-nori"], Some("agent-nori"), true);
        deployed_grp.is_bot_group = false;
        state.agents.agents.push(deployed.clone());
        state.agents.agents.push(ops.clone());
        state.agents.agents.push(designer);
        state.agents.groups.push(bot_grp);
        state.agents.groups.push(deployed_grp);

        let mut watch = Watch::new(&state, &BTreeSet::new(), NOW);

        // 1. Deployed (non-bot) agent & non-bot group must never snapshot or leak into maps.
        let mut snapshots = 0usize;
        let non_bot_msg = Event::Agents(agents::Event::AgentMessageUpserted {
            agent: "agent-nori".into(),
            message: Box::new(bot_msg("am-nori", "working", Some("err"))),
        });
        assert_eq!(
            watch.event(&non_bot_msg, false, NOW, || {
                snapshots += 1;
                state.clone()
            }),
            None
        );
        let non_bot_group_msg = Event::Agents(agents::Event::GroupMessageUpserted {
            group: "grp-dev".into(),
            message: Box::new(group_msg("gm-dev", &deployed, "deploying")),
        });
        assert_eq!(
            watch.event(&non_bot_group_msg, false, NOW, || {
                snapshots += 1;
                state.clone()
            }),
            None
        );
        assert_eq!(snapshots, 0);
        assert!(watch.live_bots.is_empty());
        assert!(!watch.seen_bots.contains_key("agent-nori"));
        assert!(!watch.seen_groups.contains_key("grp-dev"));

        // 2. Direct bot turn calls `mh group send` with unrelated text, then settles while another
        //    queued note keeps status = Running (activity = None) -> direct reply still notifies!
        let direct_stream = Event::Agents(agents::Event::AgentMessageUpserted {
            agent: "bot-ops".into(),
            message: Box::new(bot_msg(
                "am-direct",
                "I asked Designer and will follow up",
                None,
            )),
        });
        state.apply(&direct_stream);
        assert_eq!(
            watch.event(&direct_stream, false, NOW, || state.clone()),
            None
        );

        let handoff = Event::Agents(agents::Event::GroupMessageUpserted {
            group: "grp-mkt".into(),
            message: Box::new(group_msg("gm-handoff", &ops, "@Designer please export PDF")),
        });
        state.apply(&handoff);
        assert_eq!(watch.event(&handoff, false, NOW, || state.clone()), None);

        let mut settled_with_pending = ops.clone();
        settled_with_pending.status = Status::Running;
        settled_with_pending.activity = None;
        let settle_evt = opened(&settled_with_pending);
        state.apply(&settle_evt);
        match watch.event(&settle_evt, false, NOW, || state.clone()) {
            Some(Notice::BotReply { bot, message }) => {
                assert_eq!(bot.id, "bot-ops");
                assert_eq!(message.id, "am-direct");
            }
            other => panic!("expected BotReply, got {other:?}"),
        }

        // 3. catch_up recovers a real group alert even when followed by [NO_REPLY] in the same lag.
        state.agents.groups[0]
            .messages
            .push(group_msg("gm-alert", &ops, "PDF ready to review"));
        state.agents.groups[0]
            .messages
            .push(group_msg("gm-silent", &ops, "[NO_REPLY]"));
        let caught = watch.catch_up(&state, false, NOW);
        assert_eq!(caught.len(), 1);
        assert!(matches!(
            &caught[0],
            Notice::GroupReply { message, .. } if message.id == "gm-alert"
        ));
    }

    #[test]
    fn self_initiated_bot_and_chief_replies_trigger_notifications() {
        let mut state = WorkspaceState::default();
        let mut ops = bot("bot-ops", "Ops", true);
        ops.status = Status::Done;
        state.agents.agents.push(ops.clone());

        let mut watch = Watch::new(&state, &BTreeSet::new(), NOW);

        // Self-initiated bot turn (e.g. OpenCode automation): Running -> AgentMessageUpserted -> Done
        let mut running = ops.clone();
        running.status = Status::Running;
        let e_run = opened(&running);
        state.apply(&e_run);
        assert_eq!(watch.event(&e_run, false, NOW, || state.clone()), None);

        let e_msg = Event::Agents(agents::Event::AgentMessageUpserted {
            agent: "bot-ops".into(),
            message: Box::new(bot_msg("am-auto-1", "Primer tramo superado.", None)),
        });
        state.apply(&e_msg);
        assert_eq!(watch.event(&e_msg, false, NOW, || state.clone()), None);

        let mut done = ops.clone();
        done.status = Status::Done;
        let e_done = opened(&done);
        state.apply(&e_done);
        match watch.event(&e_done, false, NOW, || state.clone()) {
            Some(Notice::BotReply { bot, message }) => {
                assert_eq!(bot.id, "bot-ops");
                assert_eq!(message.text, "Primer tramo superado.");
            }
            other => panic!("expected BotReply, got {other:?}"),
        }

        // Self-initiated Chief turn: ChiefBusy(true) -> MessageUpserted (live) -> MessageUpserted (settled) -> ChiefBusy(false)
        let chief_msg = chief("m-auto-1", "La partida completa pasó.");
        let c_busy = Event::Chat(chat::Event::ChiefBusy(true));
        let c_live = Event::Chat(chat::Event::MessageUpserted(chief_msg.clone()));
        let c_final = Event::Chat(chat::Event::MessageUpserted(chief_msg.clone()));
        let c_idle = Event::Chat(chat::Event::ChiefBusy(false));
        assert_eq!(watch.event(&c_busy, false, NOW, || state.clone()), None);
        assert_eq!(watch.event(&c_live, false, NOW, || state.clone()), None);
        assert_eq!(
            watch.event(&c_final, false, NOW, || state.clone()),
            Some(Notice::Reply(chief_msg))
        );
        assert_eq!(watch.event(&c_idle, false, NOW, || state.clone()), None);
    }

    #[test]
    fn agent_completion_notice_does_not_push_but_bot_followup_reply_does() {
        let mut state = WorkspaceState::default();
        let mut ops = bot("bot-ops", "Ops", true);
        ops.status = Status::Done;
        // Include an older notify=false scheduled task notice to ensure completion replies
        // are not suppressed by earlier silent scheduled runs.
        state.agents.scheduled_tasks.push(ScheduledTask {
            id: "task-quiet".into(),
            name: "Quiet check".into(),
            prompt: "check".into(),
            target: TaskTarget::Bot {
                bot_id: "bot-ops".into(),
            },
            agent_profile: None,
            schedule: TaskSchedule {
                preset: SchedulePreset::Daily,
                ..Default::default()
            },
            enabled: true,
            notify: false,
            next_run_at: None,
            last_run_at: None,
            runs: Vec::new(),
            created_at: NOW - 10,
            updated_at: NOW - 10,
        });
        ops.messages.push(AgentMessage {
            id: "rn-quiet".into(),
            sender: AgentMessageSender::Chief,
            text: String::new(),
            at: NOW - 5,
            attachments: Vec::new(),
            error: None,
            scheduled_run: Some(ScheduledRunNotice {
                task_id: "task-quiet".into(),
                task_name: "Quiet check".into(),
                run_id: "run-q".into(),
                at: NOW - 5,
                status: RunStatus::Done,
            }),
            agent_completion: None,
            reply_to: None,
        });
        state.agents.agents.push(ops.clone());

        let mut watch = Watch::new(&state, &BTreeSet::new(), NOW);

        // Even if a completion notice had sender=Agent, it must not trigger a push.
        let notice_event = Event::Agents(agents::Event::AgentMessageUpserted {
            agent: "bot-ops".into(),
            message: Box::new(AgentMessage {
                id: "ac-1".into(),
                sender: AgentMessageSender::Agent,
                text: String::new(),
                at: NOW + 1,
                attachments: Vec::new(),
                error: None,
                scheduled_run: None,
                agent_completion: Some(agents::AgentCompletionNotice {
                    agent_id: "nori-1".into(),
                    agent_name: "Nori".into(),
                    folder: "shield".into(),
                    task: "Check billing".into(),
                    status: RunStatus::Done,
                    duration_ms: Some(15_000),
                    pr_number: None,
                    pr_url: None,
                    summary: "All good.".into(),
                    at: NOW + 1,
                }),
                reply_to: None,
            }),
        });
        state.apply(&notice_event);
        assert_eq!(
            watch.event(&notice_event, false, NOW + 1, || state.clone()),
            None
        );

        let reply_event = Event::Agents(agents::Event::AgentMessageUpserted {
            agent: "bot-ops".into(),
            message: Box::new(bot_msg(
                "am-review-1",
                "Nori finished checking billing; balance looks good.",
                None,
            )),
        });
        state.apply(&reply_event);
        assert_eq!(
            watch.event(&reply_event, false, NOW + 2, || state.clone()),
            None
        );

        let mut done = ops.clone();
        done.status = Status::Done;
        let done_event = opened(&done);
        state.apply(&done_event);
        assert!(matches!(
            watch.event(&done_event, false, NOW + 3, || state.clone()),
            Some(Notice::BotReply { bot, message })
                if bot.id == "bot-ops" && message.id == "am-review-1"
        ));
    }

    #[test]
    fn multi_segment_bot_and_group_turns_emit_single_push_live_and_catch_up() {
        let mut state = WorkspaceState::default();
        let mut zenith = bot("bot-zenith", "ZENITH", true);
        zenith.status = Status::Running;
        let mut luna = bot("bot-luna", "Luna", true);
        luna.status = Status::Running;
        let group = bot_group("grp-ops", "Ops", &["bot-luna"], Some("bot-luna"), true);
        state.agents.agents.push(zenith.clone());
        state.agents.agents.push(luna.clone());
        state.agents.groups.push(group);

        let mut watch = Watch::new(&state, &BTreeSet::new(), NOW);

        // 1. Live multi-segment direct bot reply (pre-tool + "\n\n" + final) emits exactly 1 push.
        let e1 = Event::Agents(agents::Event::AgentMessageUpserted {
            agent: "bot-zenith".into(),
            message: Box::new(bot_msg(
                "am-z1",
                "Sí, dame un segundo y confirmo el estado real en el repo.",
                None,
            )),
        });
        let e2 = Event::Agents(agents::Event::AgentTextAppended {
            agent: "bot-zenith".into(),
            id: "am-z1".into(),
            text: "\n\nSí 🙌 Nos quedamos en el PR #2.".into(),
        });
        let mut zenith_done = zenith.clone();
        zenith_done.status = Status::Done;
        let e3 = opened(&zenith_done);
        for evt in [&e1, &e2, &e3] {
            state.apply(evt);
        }
        assert_eq!(watch.event(&e1, false, NOW + 1, || state.clone()), None);
        assert_eq!(watch.event(&e2, false, NOW + 2, || state.clone()), None);
        match watch.event(&e3, false, NOW + 3, || state.clone()) {
            Some(Notice::BotReply { bot, message }) => {
                assert_eq!(bot.id, "bot-zenith");
                assert_eq!(message.id, "am-z1");
                assert_eq!(
                    message.text,
                    "Sí, dame un segundo y confirmo el estado real en el repo.\n\nSí 🙌 Nos quedamos en el PR #2."
                );
            }
            other => panic!("expected single BotReply, got {other:?}"),
        }
        // Subsequent catch_up must not re-notify am-z1.
        assert!(watch.catch_up(&state, false, NOW + 4).is_empty());

        // 2. Multi-segment mirrored group turn (pre-tool + "\n\n" + final in DM, final in group)
        //    emits ONLY GroupReply and suppresses duplicate direct BotReply.
        let g_stream = Event::Agents(agents::Event::AgentMessageUpserted {
            agent: "bot-luna".into(),
            message: Box::new(bot_msg(
                "am-l1",
                "Checking status...\n\nAll services healthy.",
                None,
            )),
        });
        let g_post = Event::Agents(agents::Event::GroupMessageUpserted {
            group: "grp-ops".into(),
            message: Box::new(group_msg("gm-l1", &luna, "All services healthy.")),
        });
        let mut luna_done = luna.clone();
        luna_done.status = Status::Done;
        let g_done = opened(&luna_done);
        for evt in [&g_stream, &g_post, &g_done] {
            state.apply(evt);
        }
        assert_eq!(
            watch.event(&g_stream, false, NOW + 5, || state.clone()),
            None
        );
        assert!(matches!(
            watch.event(&g_post, false, NOW + 6, || state.clone()),
            Some(Notice::GroupReply { message, .. }) if message.id == "gm-l1"
        ));
        assert_eq!(
            watch.event(&g_done, false, NOW + 7, || state.clone()),
            None,
            "settling Luna after mirrored multi-segment group post must not emit BotReply"
        );

        // 3. catch_up after broadcast lag also deduplicates multi-segment mirrored group messages
        //    and suppresses pre-tool + [NO_REPLY] buffers.
        state.agents.groups[0]
            .messages
            .push(group_msg("gm-l2", &luna, "Deploy finished."));
        state.agents.agents[1].messages.push(bot_msg(
            "am-l2",
            "Inspecting deploy...\n\nDeploy finished.",
            None,
        ));
        state.agents.agents[1].messages.push(bot_msg(
            "am-l3",
            "Checking silently...\n\n[NO_REPLY]",
            None,
        ));
        let caught = watch.catch_up(&state, false, NOW + 8);
        assert_eq!(
            caught.len(),
            1,
            "expected only gm-l2 GroupReply: {caught:?}"
        );
        assert!(matches!(
            &caught[0],
            Notice::GroupReply { message, .. } if message.id == "gm-l2"
        ));
    }
}
