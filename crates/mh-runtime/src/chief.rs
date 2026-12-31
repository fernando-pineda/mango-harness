use std::collections::{HashMap, HashSet};
use std::pin::pin;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use mh_core::Sender;
use mh_protocol::chat::{
    ActivityKind, Audio, ChiefActivity, ChiefSubagent, Command, Event, Message, Role, State,
    SubagentRunStatus,
};
use mh_protocol::{AgentId, MessageId};
use serde_json::json;
use tokio::sync::{Notify, mpsc, oneshot, watch};

use crate::acp::Response;
use crate::attachments;
use crate::context::{self, Speaker, chief_system};
use crate::conversation::{Conversation, Input, Need, OpencodeSync, Reattached, RestEvent};
use crate::error::{ProviderError, Refusal, because, failed};
use crate::oneshot::{OneShot, OneShots};
use crate::session::{End, Step, SubagentState, Wish, scratch, stopped};
use crate::thread::TurnProgress;
use crate::{CHIEF, Runtime, lock, now_ms, texts, unique};

const COMPACT: &str = "/compact";
const TRANSCRIBE: &str =
    "Transcribe this voice note word for word in its own language. Reply with the transcript only.";

pub(crate) struct Voice {
    mime: String,
    data: String,
}

impl Voice {
    pub(crate) fn new(mime: String, data: String) -> Result<Self, Refusal> {
        match STANDARD.decode(&data) {
            Ok(_) => Ok(Self { mime, data }),
            Err(error) => {
                tracing::warn!(%error, mime, "a voice note was refused");
                Err(Refusal::BadVoice)
            }
        }
    }
}

enum Ask {
    Say {
        epoch: u64,
        id: MessageId,
        voice: Option<Voice>,
    },
    Again {
        epoch: u64,
        id: MessageId,
        dropped: Vec<MessageId>,
    },
    Continue,
    Listen {
        epoch: u64,
    },
}

#[derive(Default)]
struct Reply {
    epoch: u64,
    active: bool,
    answered: bool,
    message: Option<Message>,
}

pub(crate) struct Chief {
    inbox: mpsc::UnboundedSender<Ask>,
    waiting: Mutex<Option<mpsc::UnboundedReceiver<Ask>>>,
    news: Notify,
    stop: watch::Sender<u64>,
    reply: Mutex<Reply>,
    subagents: Mutex<HashMap<String, ChiefSubagent>>,
}

impl Default for Chief {
    fn default() -> Self {
        let (inbox, waiting) = mpsc::unbounded_channel();
        Self {
            inbox,
            waiting: Mutex::new(Some(waiting)),
            news: Notify::new(),
            stop: watch::Sender::new(0),
            reply: Mutex::default(),
            subagents: Mutex::default(),
        }
    }
}

fn message(role: Role, text: String) -> Message {
    Message {
        id: unique("m"),
        role,
        text,
        at: now_ms(),
        routed: Vec::new(),
        reply_to: None,
        audio: None,
        error: None,
        attachments: Vec::new(),
    }
}

fn find<'a>(chat: &'a State, id: &str) -> Result<(usize, &'a Message), Refusal> {
    chat.messages
        .iter()
        .enumerate()
        .find(|(_, message)| message.id == id)
        .ok_or(Refusal::NoMessage)
}

fn prompt_text(data_dir: &std::path::Path, chat: &State, message: &Message, chief: &str) -> String {
    let body = if message.attachments.is_empty() {
        message.text.clone()
    } else {
        let files = attachments::list(data_dir, &message.attachments);
        if message.text.trim().is_empty() {
            files
        } else {
            format!("{}\n\n{files}", message.text)
        }
    };
    let quoted = message
        .reply_to
        .as_ref()
        .and_then(|id| chat.messages.iter().find(|m| m.id == *id));
    match quoted {
        Some(quoted) => {
            let author = match quoted.role {
                Role::Owner => "Owner",
                Role::Chief => chief,
            };
            let quote = context::reply_quote(author, &quoted.text);
            format!("{quote}\n\n{body}")
        }
        None => body,
    }
}

impl Runtime {
    fn emit_chat(&self, event: Event) {
        self.host.ctx.hub.emit(mh_protocol::Event::Chat(event));
    }

    fn snapshot_chief_subagents(map: &HashMap<String, ChiefSubagent>) -> Vec<ChiefSubagent> {
        let mut list: Vec<ChiefSubagent> = map.values().cloned().collect();
        list.sort_by(|a, b| {
            let a_run = a.status != SubagentRunStatus::Running;
            let b_run = b.status != SubagentRunStatus::Running;
            a_run
                .cmp(&b_run)
                .then_with(|| a.started_at.cmp(&b.started_at))
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    fn chief_follow_subagent(&self, session: &str, title: Option<&str>, state: SubagentState) {
        let to_emit = {
            let mut map = lock(&self.chief.subagents);
            let initial_status = match state {
                SubagentState::Unchanged | SubagentState::Running => SubagentRunStatus::Running,
                SubagentState::Done => SubagentRunStatus::Done,
                SubagentState::Failed => SubagentRunStatus::Failed,
            };
            let mut changed = false;
            let entry = map.entry(session.to_owned()).or_insert_with(|| {
                changed = true;
                let now = now_ms();
                let raw = title
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Subagent");
                ChiefSubagent {
                    id: session.to_owned(),
                    name: raw.to_owned(),
                    task: raw.to_owned(),
                    status: initial_status,
                    activity: None,
                    started_at: now,
                    finished_at: (initial_status != SubagentRunStatus::Running).then_some(now),
                }
            });
            if !changed {
                let next_status = match state {
                    SubagentState::Unchanged => entry.status,
                    SubagentState::Running => SubagentRunStatus::Running,
                    SubagentState::Done => SubagentRunStatus::Done,
                    SubagentState::Failed => SubagentRunStatus::Failed,
                };
                if let Some(t) = title.map(str::trim).filter(|s| !s.is_empty())
                    && entry.task != t
                {
                    entry.name = t.to_owned();
                    entry.task = t.to_owned();
                    changed = true;
                }
                if entry.status != next_status {
                    entry.status = next_status;
                    if next_status == SubagentRunStatus::Running {
                        entry.finished_at = None;
                    } else {
                        entry.activity = None;
                        entry.finished_at = Some(now_ms());
                    }
                    changed = true;
                }
            }
            changed.then(|| Self::snapshot_chief_subagents(&map))
        };
        if let Some(list) = to_emit {
            self.emit_chat(Event::ChiefSubagents(list));
        }
    }

    fn chief_follow_subagent_activity(&self, session: &str, activity: ChiefActivity) {
        let to_emit = {
            let mut map = lock(&self.chief.subagents);
            let Some(entry) = map.get_mut(session) else {
                return;
            };
            if entry.status != SubagentRunStatus::Running
                || entry.activity.as_ref() == Some(&activity)
            {
                return;
            }
            entry.activity = Some(activity);
            Self::snapshot_chief_subagents(&map)
        };
        self.emit_chat(Event::ChiefSubagents(to_emit));
    }

    fn chief_release_subagents(&self, keep: &HashSet<String>, failed: bool) {
        let to_emit = {
            let mut map = lock(&self.chief.subagents);
            if map.is_empty() {
                return;
            }
            let now = now_ms();
            let mut changed = false;
            for (id, entry) in map.iter_mut() {
                if !keep.contains(id) && entry.status == SubagentRunStatus::Running {
                    entry.status = if failed {
                        SubagentRunStatus::Failed
                    } else {
                        SubagentRunStatus::Done
                    };
                    entry.activity = None;
                    entry.finished_at = Some(now);
                    changed = true;
                }
            }
            changed.then(|| Self::snapshot_chief_subagents(&map))
        };
        if let Some(list) = to_emit {
            self.emit_chat(Event::ChiefSubagents(list));
        }
    }

    fn chief_clear_subagents(&self) {
        let cleared = {
            let mut map = lock(&self.chief.subagents);
            if map.is_empty() {
                false
            } else {
                map.clear();
                true
            }
        };
        if cleared {
            self.emit_chat(Event::ChiefSubagents(Vec::new()));
        }
    }

    pub(crate) async fn chat(&self, _sender: &Sender, command: Command) -> Result<(), Refusal> {
        if let Command::SendAudio { .. } = command {
            self.can_hear().await?;
        }
        let chat = self.host.ctx.hub.snapshot().chat;
        match command {
            Command::Send {
                text,
                reply_to,
                attachments,
            } => {
                if text.trim().is_empty() && attachments.is_empty() {
                    return Err(Refusal::EmptyMessage);
                }
                let resolved = attachments
                    .iter()
                    .map(|item| attachments::resolve(&self.host.ctx.data_dir, &item.id))
                    .collect::<Result<Vec<_>, _>>()?;
                self.say(
                    Message {
                        reply_to,
                        attachments: resolved,
                        ..message(Role::Owner, text)
                    },
                    None,
                )
            }
            Command::SendAudio {
                mime,
                data_b64,
                duration_ms,
                reply_to,
            } => {
                let voice = Voice::new(mime, data_b64)?;
                self.say(
                    Message {
                        reply_to,
                        audio: Some(Audio {
                            duration_ms,
                            transcript: None,
                        }),
                        ..message(Role::Owner, String::new())
                    },
                    Some(voice),
                )
            }
            Command::Edit { id, text } => {
                let (at, edited) = find(&chat, &id)?;
                if edited.role != Role::Owner || text.trim().is_empty() {
                    return Err(Refusal::NotEditable);
                }
                let edited = Message {
                    text,
                    at: now_ms(),
                    audio: None,
                    ..edited.clone()
                };
                self.again(&chat, at + 1, edited)
            }
            Command::Regenerate { id } => {
                let (at, _) = find(&chat, &id)?;
                let asked = chat.messages[..at]
                    .iter()
                    .rposition(|m| m.role == Role::Owner)
                    .ok_or(Refusal::NoQuestion)?;
                self.again(&chat, asked + 1, chat.messages[asked].clone())
            }
            Command::Stop => {
                self.interrupt(&mut lock(&self.chief.reply));
                Ok(())
            }
        }
    }

    pub(crate) fn tell_chief(&self, text: String) -> Result<(), Refusal> {
        self.say(message(Role::Owner, text), None)
    }

    fn say(&self, message: Message, voice: Option<Voice>) -> Result<(), Refusal> {
        let epoch = *self.chief.stop.borrow();
        let id = message.id.clone();
        self.emit_chat(Event::MessageUpserted(message));
        self.emit_chat(Event::ChiefBusy(true));
        self.ask(Ask::Say { epoch, id, voice })
    }

    fn again(&self, chat: &State, from: usize, asked: Message) -> Result<(), Refusal> {
        let id = asked.id.clone();
        let later = chat.messages[from..].iter().map(|m| m.id.clone());
        let dropped = std::iter::once(id.clone()).chain(later).collect();
        let epoch = {
            let mut reply = lock(&self.chief.reply);
            let epoch = self.interrupt(&mut reply);
            for later in &chat.messages[from..] {
                self.emit_chat(Event::MessageRemoved {
                    id: later.id.clone(),
                });
            }
            self.emit_chat(Event::MessageUpserted(asked));
            epoch
        };
        self.emit_chat(Event::ChiefBusy(true));
        self.ask(Ask::Again { epoch, id, dropped })
    }

    fn ask(&self, ask: Ask) -> Result<(), Refusal> {
        self.chief
            .inbox
            .send(ask)
            .map_err(|_| failed("the Chief is not running"))?;
        self.chief.news.notify_one();
        Ok(())
    }

    fn interrupt(&self, reply: &mut Reply) -> u64 {
        reply.epoch += 1;
        reply.message = None;
        self.chief.stop.send_replace(reply.epoch);
        reply.epoch
    }

    pub(crate) fn routed(&self, agent: &AgentId) {
        let mut reply = lock(&self.chief.reply);
        if reply.message.is_none() && !reply.active {
            let chat = self.host.ctx.hub.snapshot().chat;
            let last = chat.messages.into_iter().rfind(|m| m.role == Role::Chief);
            let mut last = last.unwrap_or_else(|| message(Role::Chief, String::new()));
            last.routed.push(agent.clone());
            self.emit_chat(Event::MessageUpserted(last));
            return;
        }
        let live = reply
            .message
            .get_or_insert_with(|| message(Role::Chief, String::new()));
        live.routed.push(agent.clone());
        self.emit_chat(Event::MessageUpserted(live.clone()));
    }

    fn write(&self, epoch: u64, text: &str) {
        let mut reply = lock(&self.chief.reply);
        if reply.epoch != epoch {
            return;
        }
        match &mut reply.message {
            Some(live) => {
                live.text.push_str(text);
                self.emit_chat(Event::TextAppended {
                    id: live.id.clone(),
                    text: text.to_owned(),
                });
            }
            None => {
                let live = message(Role::Chief, text.trim_start().to_owned());
                self.emit_chat(Event::MessageUpserted(live.clone()));
                reply.message = Some(live);
            }
        }
    }

    fn said(&self, epoch: u64) {
        let mut reply = lock(&self.chief.reply);
        if reply.epoch != epoch {
            return;
        }
        if let Some(message) = reply.message.take() {
            reply.answered = true;
            self.emit_chat(Event::MessageUpserted(message));
        }
    }

    fn apply_chief_opencode_sync(&self, sync: OpencodeSync, opencode_live: &mut bool) {
        let epoch = *self.chief.stop.borrow();
        let lang = self.host.ctx.hub.lang();
        let chief_active = *opencode_live || sync.live_turn_active;
        for child in sync.children {
            let known = lock(&self.chief.subagents).contains_key(&child.id);
            if known
                || child.state == SubagentState::Running
                || (chief_active && child.time_created >= child.observed_since_ms)
            {
                self.chief_follow_subagent(&child.id, child.title.as_deref(), child.state);
                if let Some(activity) = child.activity {
                    self.chief_follow_subagent_activity(&child.id, activity);
                }
            }
        }
        for turn in sync.completed_turns {
            let trimmed = turn.text.trim();
            if turn.failed {
                let note = texts::INTERRUPTED.get(lang).to_owned();
                self.emit_chat(Event::ChiefBusy(true));
                self.emit_chat(Event::ChiefActivity(None));
                self.emit_chat(Event::MessageUpserted(Message {
                    error: Some(note),
                    ..message(Role::Chief, String::new())
                }));
                self.chief_clear_subagents();
                self.emit_chat(Event::ChiefBusy(false));
                *opencode_live = false;
            } else if !trimmed.is_empty() {
                self.emit_chat(Event::ChiefBusy(true));
                self.emit_chat(Event::ChiefActivity(None));
                self.write(epoch, trimmed);
                self.said(epoch);
                self.chief_clear_subagents();
                self.emit_chat(Event::ChiefBusy(false));
                *opencode_live = false;
            }
        }
        if sync.live_turn_active {
            self.emit_chat(Event::ChiefBusy(true));
            self.emit_chat(Event::ChiefActivity(sync.live_activity));
            *opencode_live = true;
        } else if std::mem::take(opencode_live) {
            self.emit_chat(Event::ChiefActivity(None));
            self.chief_clear_subagents();
            self.emit_chat(Event::ChiefBusy(false));
        }
    }

    fn finish(&self, epoch: u64, result: Result<End, ProviderError>) {
        let mut reply = lock(&self.chief.reply);
        reply.active = false;
        let answered = std::mem::take(&mut reply.answered);
        let live = reply.message.take();
        if reply.epoch != epoch {
            return;
        }
        let lang = self.host.ctx.hub.lang();
        let error = match result {
            Ok(End::Cancelled | End::Detached { .. }) => return,
            Ok(_) if live.is_some() => None,
            Ok(End::Open | End::Steered) => return,
            Ok(End::Done) if answered => return,
            Ok(End::Done) => Some(ProviderError::NoAnswer.say(lang)),
            Err(error) => Some(error.say(lang)),
        };
        let live = live.unwrap_or_else(|| message(Role::Chief, String::new()));
        self.emit_chat(Event::MessageUpserted(Message { error, ..live }));
    }

    pub(crate) async fn start_chief(self: Arc<Self>) -> Result<(), Refusal> {
        let Some(waiting) = lock(&self.chief.waiting).take() else {
            return Ok(());
        };
        let mut conversation = Conversation::open(self.host.clone(), CHIEF).map_err(failed)?;
        let reattached = conversation.try_reattach().await;
        let resuming_live = matches!(
            reattached,
            Reattached::InFlight { .. } | Reattached::Background
        );
        let chat = self.host.ctx.hub.snapshot().chat;
        if !resuming_live && conversation.interrupted() {
            self.ask(Ask::Continue)?;
        }
        if chat.chief_busy {
            let heard = |m: &Message| conversation.thread.lines.iter().any(|l| l.id == m.id);
            let answered = chat
                .messages
                .iter()
                .rposition(heard)
                .or_else(|| chat.messages.iter().rposition(|m| m.role == Role::Chief))
                .map_or(0, |at| at + 1);
            let unheard = chat.messages[answered..].iter();
            for asked in unheard.filter(|m| m.role == Role::Owner) {
                self.ask(Ask::Say {
                    epoch: 0,
                    id: asked.id.clone(),
                    voice: None,
                })?;
            }
            if !resuming_live && waiting.is_empty() {
                self.emit_chat(Event::ChiefBusy(false));
            }
        }
        let host = self.host.clone();
        host.spawn_detachable(self.lead(conversation, waiting, reattached));
        Ok(())
    }

    async fn lead(
        self: Arc<Self>,
        mut conversation: Conversation,
        mut inbox: mpsc::UnboundedReceiver<Ask>,
        reattached: Reattached,
    ) {
        let detach = self.host.detach_signal();
        let mut epoch = 0;
        let mut opencode_live = false;
        match reattached {
            Reattached::InFlight { prompt, progress } => {
                pin!(self.chief.news.notified()).as_mut().enable();
                if !inbox.is_empty() {
                    self.chief.news.notify_one();
                }
                self.emit_chat(Event::ChiefBusy(true));
                epoch = self
                    .resume_chief_turn(&mut conversation, prompt, *progress)
                    .await;
                if detach.is_cancelled() {
                    return;
                }
                if inbox.is_empty() && !conversation.at_work() {
                    self.chief_clear_subagents();
                    self.emit_chat(Event::ChiefBusy(false));
                }
            }
            Reattached::Background => {
                pin!(self.chief.news.notified()).as_mut().enable();
                if !inbox.is_empty() {
                    self.chief.news.notify_one();
                }
                self.emit_chat(Event::ChiefBusy(true));
                epoch = self.answer(&mut conversation, Ask::Listen { epoch }).await;
                if detach.is_cancelled() {
                    return;
                }
                if inbox.is_empty() && !conversation.at_work() {
                    self.chief_clear_subagents();
                    self.emit_chat(Event::ChiefBusy(false));
                }
            }
            Reattached::None | Reattached::Idle => {}
        }
        loop {
            if detach.is_cancelled() {
                conversation.detach().await;
                return;
            }
            let ask = if conversation.at_work() {
                inbox.try_recv().unwrap_or(Ask::Listen { epoch })
            } else {
                tokio::select! {
                    biased;
                    () = detach.cancelled() => {
                        conversation.detach().await;
                        return;
                    }
                    ask = inbox.recv() => match ask {
                        Some(ask) => ask,
                        None => return,
                    },
                    event = conversation.rest() => {
                        match event {
                            RestEvent::Woke => {
                                if !conversation.at_work() {
                                    continue;
                                }
                                Ask::Listen {
                                    epoch: *self.chief.stop.borrow(),
                                }
                            }
                            RestEvent::Subagent { id, title, state } => {
                                self.chief_follow_subagent(&id, title.as_deref(), state);
                                continue;
                            }
                            RestEvent::SubagentActivity { id, activity } => {
                                self.chief_follow_subagent_activity(&id, activity);
                                continue;
                            }
                            RestEvent::Opencode(sync) => {
                                self.apply_chief_opencode_sync(sync, &mut opencode_live);
                                continue;
                            }
                        }
                    }
                }
            };
            opencode_live = false;
            pin!(self.chief.news.notified()).as_mut().enable();
            if !inbox.is_empty() {
                self.chief.news.notify_one();
            }
            self.emit_chat(Event::ChiefBusy(true));
            epoch = self.answer(&mut conversation, ask).await;
            if detach.is_cancelled() {
                return;
            }
            let keep = conversation.active_subagent_ids();
            self.chief_release_subagents(&keep, false);
            if inbox.is_empty() && !conversation.at_work() {
                self.chief_clear_subagents();
                self.emit_chat(Event::ChiefBusy(false));
            }
        }
    }

    async fn resume_chief_turn(
        &self,
        conversation: &mut Conversation,
        prompt: Option<(u64, Response)>,
        progress: TurnProgress,
    ) -> u64 {
        let mut stop = self.chief.stop.subscribe();
        let epoch = *stop.borrow_and_update();
        {
            let mut reply = lock(&self.chief.reply);
            if reply.epoch != epoch {
                if conversation.at_work() {
                    conversation.halt();
                }
                return epoch;
            }
            reply.active = true;
            reply.answered = false;
            if let Some(msg_id) = progress.chief_msg_id.as_deref() {
                let chat = self.host.ctx.hub.snapshot().chat;
                reply.message = chat.messages.into_iter().find(|m| m.id == msg_id);
            }
        }
        let provider = conversation.provider().to_owned();
        let mut last_activity: Option<ChiefActivity> = None;
        let mut set_activity = |activity: ChiefActivity| {
            if last_activity.as_ref() != Some(&activity) {
                last_activity = Some(activity.clone());
                self.emit_chat(Event::ChiefActivity(Some(activity)));
            }
        };
        let mut on = |step: Step<'_>| match step {
            Step::Text { text, .. } => {
                set_activity(ChiefActivity {
                    kind: ActivityKind::Replying,
                    target: None,
                });
                self.write(epoch, text);
            }
            Step::Thinking { .. } => set_activity(ChiefActivity {
                kind: ActivityKind::Thinking,
                target: None,
            }),
            Step::Tool {
                activity: Some(activity),
                ..
            } => set_activity(activity),
            Step::Subagent { id, title, state } => {
                self.chief_follow_subagent(id, title, state);
            }
            Step::SubagentActivity { id, activity } => {
                self.chief_follow_subagent_activity(id, activity);
            }
            Step::Said(_) => self.said(epoch),
            Step::Quota(status) => self.observe_quota(&provider, status),
            _ => {}
        };
        let result = conversation
            .resume_turn(prompt, progress, &mut stop, None, &self.chief.news, &mut on)
            .await
            .map(|turn| turn.end);
        if matches!(result, Ok(End::Detached { .. })) {
            let chief_msg_id = lock(&self.chief.reply)
                .message
                .as_ref()
                .map(|m| m.id.clone());
            conversation.record_detach_meta(Vec::new(), None, None, None, chief_msg_id);
        } else if conversation.effort_known()
            && let Some(model_key) = conversation.model_key()
            && let Some(efforts) = conversation.efforts()
        {
            self.observe_model_efforts(conversation.provider(), &model_key, efforts);
        }
        self.finish(epoch, result);
        epoch
    }

    async fn answer(&self, conversation: &mut Conversation, ask: Ask) -> u64 {
        let mut stop = self.chief.stop.subscribe();
        let current = *stop.borrow_and_update();
        let epoch = match &ask {
            Ask::Say { epoch, .. } | Ask::Again { epoch, .. } | Ask::Listen { epoch } => *epoch,
            Ask::Continue => current,
        };
        let mut cut_short = false;
        {
            let mut reply = lock(&self.chief.reply);
            if reply.epoch != epoch {
                if conversation.at_work() {
                    conversation.halt();
                }
                return epoch;
            }
            reply.active = true;
            reply.answered = matches!(ask, Ask::Listen { .. });
            if matches!(ask, Ask::Continue) {
                let chat = self.host.ctx.hub.snapshot().chat;
                let last = conversation.thread.lines.last();
                let finished = last.filter(|line| line.speaker == Speaker::Agent);
                let finished = finished.map(|line| line.text.trim());
                reply.message = chat
                    .messages
                    .into_iter()
                    .last()
                    .filter(|m| m.role == Role::Chief && Some(m.text.trim()) != finished);
                cut_short = reply.message.as_ref().is_some_and(|m| !m.text.is_empty());
            }
        }
        let result = self
            .reply_to(conversation, ask, epoch, cut_short, &mut stop)
            .await;
        self.finish(epoch, result);
        epoch
    }

    async fn reply_to(
        &self,
        conversation: &mut Conversation,
        ask: Ask,
        epoch: u64,
        mut cut_short: bool,
        stop: &mut watch::Receiver<u64>,
    ) -> Result<End, ProviderError> {
        let input = match ask {
            Ask::Listen { .. } => None,
            Ask::Continue => Some(Input::Continue),
            Ask::Say { id, voice, .. } => {
                if let Some(voice) = voice {
                    let detach = self.host.detach_signal();
                    tokio::select! {
                        biased;
                        () = detach.cancelled() => {
                            return Ok(End::Detached {
                                prompt_pending: false,
                            });
                        }
                        () = stopped(stop) => return Ok(End::Cancelled),
                        heard = self.hear(&id, voice) => heard?,
                    }
                }
                Some(self.input(id)?)
            }
            Ask::Again { id, dropped, .. } => {
                conversation.rewind(&dropped)?;
                Some(self.input(id)?)
            }
        };
        let compacts = matches!(&input, Some(Input::Say { text, .. }) if text.starts_with(COMPACT));
        let asked = match input {
            Some(input) => Some((self.chief_need()?, input)),
            None => None,
        };
        let provider = asked
            .as_ref()
            .map_or(conversation.provider(), |(need, _)| &need.provider);
        let provider = provider.to_owned();
        let mut compacted = false;
        let mut last_activity: Option<ChiefActivity> = None;
        let mut set_activity = |activity: ChiefActivity| {
            if last_activity.as_ref() != Some(&activity) {
                last_activity = Some(activity.clone());
                self.emit_chat(Event::ChiefActivity(Some(activity)));
            }
        };
        let mut on = |step: Step<'_>| match step {
            Step::Text { text, .. } => {
                set_activity(ChiefActivity {
                    kind: ActivityKind::Replying,
                    target: None,
                });
                if std::mem::take(&mut cut_short) {
                    self.write(epoch, "\n\n");
                }
                self.write(epoch, text);
            }
            Step::Thinking { .. } => set_activity(ChiefActivity {
                kind: ActivityKind::Thinking,
                target: None,
            }),
            Step::Tool {
                activity: Some(activity),
                ..
            } => set_activity(activity),
            Step::Subagent { id, title, state } => {
                self.chief_follow_subagent(id, title, state);
            }
            Step::SubagentActivity { id, activity } => {
                self.chief_follow_subagent_activity(id, activity);
            }
            Step::Said(_) => self.said(epoch),
            Step::Compacted => compacted = true,
            Step::Quota(status) => self.observe_quota(&provider, status),
            _ => {}
        };
        let news = &self.chief.news;
        let turn = conversation
            .turn(asked, None, stop, None, news, &mut on)
            .await?;
        if let End::Detached { prompt_pending } = turn.end {
            let chief_msg_id = lock(&self.chief.reply)
                .message
                .as_ref()
                .map(|m| m.id.clone());
            conversation.record_detach_meta(Vec::new(), None, None, None, chief_msg_id);
            return Ok(End::Detached { prompt_pending });
        }
        if conversation.effort_known()
            && let Some(model_key) = conversation.model_key()
            && let Some(efforts) = conversation.efforts()
        {
            self.observe_model_efforts(conversation.provider(), &model_key, efforts);
        }
        if compacts && compacted && turn.end != End::Cancelled && turn.text.is_empty() {
            self.write(epoch, texts::COMPACTED.get(self.host.ctx.hub.lang()));
        }
        Ok(turn.end)
    }

    fn input(&self, id: MessageId) -> Result<Input, ProviderError> {
        let state = self.host.ctx.hub.snapshot();
        let asked = state.chat.messages.iter().find(|m| m.id == id);
        let asked = asked.ok_or(ProviderError::NoMessage)?;
        if asked.text.trim().is_empty() && asked.attachments.is_empty() {
            return Err(ProviderError::NoTranscript);
        }
        Ok(Input::Say {
            text: prompt_text(
                &self.host.ctx.data_dir,
                &state.chat,
                asked,
                &state.settings.chief.name,
            ),
            speaker: Speaker::Owner,
            id,
            attachments: asked.attachments.clone(),
        })
    }

    fn chief_need(&self) -> Result<Need, ProviderError> {
        let settings = self.host.settings();
        let provider = self.host.default_provider();
        let effort = if settings.chief.effort.is_empty() {
            self.host.default_effort(&provider)
        } else {
            settings.chief.effort.clone()
        };
        let cwd =
            scratch(&self.host.ctx.data_dir, CHIEF).map_err(because(ProviderError::NotSaved))?;
        Ok(Need {
            model: self.host.default_model(&provider),
            effort,
            provider,
            cwd,
            system: chief_system(&settings),
        })
    }

    async fn hear(&self, id: &str, voice: Voice) -> Result<(), ProviderError> {
        let transcript = self.transcribe(voice).await?;
        let chat = self.host.ctx.hub.snapshot().chat;
        if let Some(asked) = chat.messages.into_iter().find(|m| m.id == id) {
            let audio = asked.audio.map(|audio| Audio {
                transcript: Some(transcript.clone()),
                ..audio
            });
            self.emit_chat(Event::MessageUpserted(Message {
                text: transcript,
                audio,
                ..asked
            }));
        }
        Ok(())
    }

    pub(crate) async fn listen(self: &Arc<Self>, voice: Voice) -> Result<String, Refusal> {
        let (heard, transcript) = oneshot::channel();
        let runtime = self.clone();
        self.host.spawn(async move {
            let limit = runtime.host.options.voice_timeout;
            let late = |_| Err(ProviderError::LongVoice);
            let transcript = tokio::time::timeout(limit, runtime.transcribe(voice)).await;
            let _ = heard.send(transcript.unwrap_or_else(late));
        });
        let transcript = transcript.await.unwrap_or(Err(ProviderError::Stopped));
        Ok(transcript?)
    }

    async fn transcribe(&self, voice: Voice) -> Result<String, ProviderError> {
        let blocks = vec![
            json!({ "type": "audio", "mimeType": voice.mime, "data": voice.data }),
            json!({ "type": "text", "text": TRANSCRIBE }),
        ];
        let mut listener = self.listener().await?;
        let transcript = listener.ask_blocks(blocks).await?;
        listener.close().await;
        match transcript.trim() {
            "" => Err(ProviderError::UnclearVoice),
            transcript => Ok(transcript.to_owned()),
        }
    }

    async fn can_hear(&self) -> Result<(), ProviderError> {
        if !self.knows_a_listener().await {
            self.listener().await?.close().await;
        }
        Ok(())
    }

    async fn listener(&self) -> Result<OneShot, ProviderError> {
        let shots = OneShots::on(self.host.clone());
        for provider in self.listeners().await {
            match shots.open(&provider, Wish::Model("")).await {
                Ok(listener) if self.hears(&provider, listener.session()) => return Ok(listener),
                Ok(deaf) => deaf.close().await,
                Err(error) => {
                    tracing::warn!(%error, provider, "a provider cannot hear a voice note");
                    self.forget_hearing(&provider);
                }
            }
        }
        Err(ProviderError::NoListener)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_quotes_the_message_it_answers() {
        let quoted = Message {
            id: "m1".to_owned(),
            ..message(Role::Chief, "Quita el paso   de empresa.".to_owned())
        };
        let asked = Message {
            reply_to: Some("m1".to_owned()),
            ..message(Role::Owner, "¿Por qué?".to_owned())
        };
        let chat = State {
            messages: vec![quoted],
            chief_busy: false,
            chief_activity: None,
            chief_subagents: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        };
        let dir = std::path::Path::new("/tmp/mh-test");
        assert_eq!(
            prompt_text(dir, &chat, &asked, "Chief"),
            "[Replying to Chief: \"Quita el paso de empresa.\"]\n\n¿Por qué?"
        );
        let plain = message(Role::Owner, "hola".to_owned());
        assert_eq!(prompt_text(dir, &chat, &plain, "Chief"), "hola");
    }
}
