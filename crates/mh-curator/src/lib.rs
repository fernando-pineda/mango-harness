mod review;
mod texts;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mh_core::{BoxFuture, Ctx, Domain, DomainError, Sender};
use mh_i18n::Lang;
use mh_protocol::agents::{
    Agent, AgentMessage, AgentMessageSender, Event as AgentEvent, Status, find_project,
};
use mh_protocol::chat::{Event as ChatEvent, Message, Role};
use mh_protocol::learning::{
    Category, Command, Entry, EntryStatus, Event, Store, bot_chat_task_id,
};
use mh_protocol::settings::Event as SettingsEvent;
use mh_protocol::{AgentId, Event as AnyEvent, ProjectId};
use mh_runtime::{OneShots, Options, lang_of, transcript};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{Semaphore, mpsc};
use tokio::time::Instant;

const AT_ONCE: usize = 2;
const MAIN_CHAT_TASK: &str = "chief";
const CURSOR_FILE: &str = "main-chat-cursor.json";
const BOT_CURSORS_DIR: &str = "bot-cursors";
const MAX_KNOWN_IN_PROMPT: usize = 40;

pub const DEFAULT_CHAT_MESSAGE_THRESHOLD: usize = 12;
pub const DEFAULT_CHAT_IDLE_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChatConfig {
    pub message_threshold: usize,
    pub idle_timeout: Duration,
}

impl Default for ChatConfig {
    fn default() -> Self {
        Self {
            message_threshold: DEFAULT_CHAT_MESSAGE_THRESHOLD,
            idle_timeout: DEFAULT_CHAT_IDLE_TIMEOUT,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ChatCursor {
    #[serde(default)]
    last_id: Option<String>,
    #[serde(default)]
    last_at: i64,
}

#[derive(Default)]
struct CursorState {
    cursor: ChatCursor,
    epoch: u64,
}

enum ChatOutcome {
    Completed(ChatCursor),
    Skipped,
}

pub type BotCommandSink = Arc<
    dyn Fn(mh_protocol::agents::Command) -> BoxFuture<'static, Result<(), DomainError>>
        + Send
        + Sync,
>;

pub struct Service {
    curator: Arc<Curator>,
}

#[derive(Default)]
struct BotWatchState {
    reviewing: bool,
    last_activity: Option<PendingSig>,
    idle_deadline: Option<Instant>,
}

struct Curator {
    ctx: Ctx,
    reviewers: OneShots,
    slots: Semaphore,
    seq: AtomicU64,
    chat: ChatConfig,
    cursor: std::sync::Mutex<CursorState>,
    bot_cursors: std::sync::Mutex<HashMap<AgentId, CursorState>>,
    bot_sink: Option<BotCommandSink>,
}

impl Service {
    pub fn new(ctx: Ctx) -> Self {
        Self::with_options(ctx, Options::default())
    }

    pub fn with_options(ctx: Ctx, options: Options) -> Self {
        Self::with_chat_config(ctx, options, ChatConfig::default())
    }

    pub fn with_bot_sink(ctx: Ctx, options: Options, bot_sink: BotCommandSink) -> Self {
        Self::build(ctx, options, ChatConfig::default(), Some(bot_sink))
    }

    pub fn with_chat_config(ctx: Ctx, options: Options, chat: ChatConfig) -> Self {
        Self::build(ctx, options, chat, None)
    }

    fn build(
        ctx: Ctx,
        options: Options,
        chat: ChatConfig,
        bot_sink: Option<BotCommandSink>,
    ) -> Self {
        Self {
            curator: Arc::new(Curator {
                reviewers: OneShots::new(ctx.clone(), options),
                slots: Semaphore::new(AT_ONCE),
                seq: AtomicU64::new(0),
                chat: ChatConfig {
                    message_threshold: chat.message_threshold.max(1),
                    idle_timeout: chat.idle_timeout,
                },
                cursor: std::sync::Mutex::new(CursorState::default()),
                bot_cursors: std::sync::Mutex::new(HashMap::new()),
                bot_sink,
                ctx,
            }),
        }
    }
}

impl Domain for Service {
    type Command = Command;

    fn handle(&self, command: Self::Command) -> BoxFuture<'_, Result<(), DomainError>> {
        self.handle_from(Sender::Owner, command)
    }

    fn handle_from(
        &self,
        sender: Sender,
        command: Self::Command,
    ) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async move {
            let lang = lang_of(&*self.curator.ctx.hub, &sender);
            match command {
                Command::Add {
                    store,
                    folder,
                    category,
                    text,
                } => self
                    .curator
                    .add(&sender, store, folder, category, text, lang),
                Command::Forget { id } => self.curator.forget(&id, lang),
            }
        })
    }

    fn start(&self) -> BoxFuture<'_, Result<(), DomainError>> {
        Box::pin(async {
            self.curator.clone().start();
            Ok(())
        })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.curator.reviewers.stop())
    }
}

fn finished(agent: &Agent) -> bool {
    matches!(agent.status, Status::Done | Status::Failed)
}

fn bot_busy(agent: &Agent) -> bool {
    matches!(agent.status, Status::Planning | Status::Running)
}

impl Curator {
    fn emit(&self, event: Event) {
        self.ctx.hub.emit(AnyEvent::Learning(event));
    }

    fn start(self: Arc<Self>) {
        let events = self.ctx.hub.subscribe();
        let state = self.ctx.hub.snapshot();
        let enabled = state.settings.chief.self_learning.enabled;
        for id in state.learning.active_tasks {
            self.emit(Event::ReviewFinished { agent: id.clone() });
            if enabled
                && let Some(agent) = state
                    .agents
                    .agents
                    .iter()
                    .find(|agent| agent.id == id && !agent.is_bot())
            {
                self.reviewers.spawn(self.clone().review(agent.clone()));
            }
        }
        let settled = state
            .agents
            .agents
            .iter()
            .filter(|agent| !agent.is_bot() && finished(agent))
            .map(|agent| agent.id.clone())
            .collect();
        let chat_busy = state.chat.chief_busy;
        let cursor = self.load_cursor(&state.chat.messages);
        {
            let mut guard = self.cursor.lock().unwrap_or_else(|e| e.into_inner());
            guard.cursor = cursor;
            guard.epoch = 0;
        }
        {
            let mut guard = self.bot_cursors.lock().unwrap_or_else(|e| e.into_inner());
            guard.clear();
            for bot in state.agents.bots() {
                let loaded = self.load_bot_cursor(&bot.id, &bot.messages);
                guard.insert(
                    bot.id.clone(),
                    CursorState {
                        cursor: loaded,
                        epoch: 0,
                    },
                );
            }
        }
        let this = self.clone();
        let run_chat = move |epoch: u64, messages: Vec<Message>| {
            let curator = this.clone();
            Box::pin(async move { curator.review_chat(epoch, messages).await })
                as BoxFuture<'static, ChatOutcome>
        };
        let this_bot = self.clone();
        let run_bot_chat = move |bot_id: AgentId, epoch: u64, messages: Vec<AgentMessage>| {
            let curator = this_bot.clone();
            Box::pin(async move { curator.review_bot_chat(bot_id, epoch, messages).await })
                as BoxFuture<'static, ChatOutcome>
        };
        let watch = self
            .clone()
            .watch(events, settled, enabled, chat_busy, run_chat, run_bot_chat);
        self.reviewers.spawn(watch);
    }

    async fn watch<F, B>(
        self: Arc<Self>,
        mut events: tokio::sync::broadcast::Receiver<Arc<(u64, AnyEvent)>>,
        mut settled: HashSet<AgentId>,
        mut enabled: bool,
        mut chat_busy: bool,
        run_chat: F,
        run_bot_chat: B,
    ) where
        F: Fn(u64, Vec<Message>) -> BoxFuture<'static, ChatOutcome> + Send + Sync + 'static,
        B: Fn(AgentId, u64, Vec<AgentMessage>) -> BoxFuture<'static, ChatOutcome>
            + Send
            + Sync
            + 'static,
    {
        let (done_tx, mut done_rx) = mpsc::unbounded_channel::<(u64, ChatOutcome)>();
        let (bot_done_tx, mut bot_done_rx) =
            mpsc::unbounded_channel::<(AgentId, u64, ChatOutcome)>();
        let mut chat_reviewing = false;
        let mut last_activity: Option<PendingSig> = None;
        let mut idle_deadline: Option<Instant> = None;
        let mut bot_trackers: HashMap<AgentId, BotWatchState> = HashMap::new();
        let initial_agents = self.ctx.hub.snapshot().agents.agents;
        let mut bot_ids: HashSet<AgentId> = initial_agents
            .iter()
            .filter(|a| a.is_bot())
            .map(|a| a.id.clone())
            .collect();
        let mut busy_bots: HashSet<AgentId> = initial_agents
            .iter()
            .filter(|a| a.is_bot() && bot_busy(a))
            .map(|a| a.id.clone())
            .collect();

        loop {
            let next_deadline = [idle_deadline]
                .into_iter()
                .chain(bot_trackers.values().map(|t| t.idle_deadline))
                .flatten()
                .min();
            let sleep_fut = async {
                match next_deadline {
                    Some(deadline) => tokio::time::sleep_until(deadline).await,
                    None => std::future::pending().await,
                }
            };
            let mut check_chat = false;
            let mut idle_fired = false;
            let mut check_bots: HashSet<AgentId> = HashSet::new();
            let mut idle_fired_bots: HashSet<AgentId> = HashSet::new();
            let mut seen_agents = Vec::new();
            let mut finished_agent_ids: HashSet<AgentId> = HashSet::new();

            tokio::select! {
                recv = events.recv() => match recv {
                    Ok(event) => match &event.1 {
                        AnyEvent::Agents(AgentEvent::AgentUpserted(agent)) => {
                            if agent.is_bot() {
                                bot_ids.insert(agent.id.clone());
                                if bot_busy(agent) {
                                    busy_bots.insert(agent.id.clone());
                                    if let Some(tracker) = bot_trackers.get_mut(&agent.id) {
                                        tracker.idle_deadline = None;
                                    }
                                } else {
                                    busy_bots.remove(&agent.id);
                                    if enabled {
                                        check_bots.insert(agent.id.clone());
                                    }
                                }
                            } else {
                                bot_ids.remove(&agent.id);
                                busy_bots.remove(&agent.id);
                                seen_agents.push((**agent).clone());
                            }
                        }
                        AnyEvent::Agents(AgentEvent::AgentProgress { id, status, .. }) => {
                            if bot_ids.contains(id) {
                                if matches!(status, Status::Planning | Status::Running) {
                                    busy_bots.insert(id.clone());
                                    if let Some(tracker) = bot_trackers.get_mut(id) {
                                        tracker.idle_deadline = None;
                                    }
                                } else {
                                    busy_bots.remove(id);
                                    if enabled {
                                        check_bots.insert(id.clone());
                                    }
                                }
                            } else if matches!(status, Status::Planning | Status::Running) {
                                settled.remove(id);
                            } else if matches!(status, Status::Done | Status::Failed)
                                && enabled
                                && !settled.contains(id)
                            {
                                finished_agent_ids.insert(id.clone());
                            }
                        }
                        AnyEvent::Agents(
                            AgentEvent::AgentMessageUpserted { agent, .. }
                            | AgentEvent::AgentTextAppended { agent, .. },
                        ) => {
                            if enabled && bot_ids.contains(agent) && !busy_bots.contains(agent) {
                                check_bots.insert(agent.clone());
                            }
                        }
                        AnyEvent::Agents(AgentEvent::AgentRemoved { id }) => {
                            bot_ids.remove(id);
                            busy_bots.remove(id);
                            bot_trackers.remove(id);
                            self.remove_bot_cursor(id);
                        }
                        AnyEvent::Settings(SettingsEvent::Chief(chief)) => {
                            let next = chief.self_learning.enabled;
                            if next && !enabled {
                                let state = self.ctx.hub.snapshot();
                                self.advance_cursor_for_reenable(&state.chat.messages);
                                self.advance_all_bot_cursors_for_reenable(&state.agents.agents);
                                last_activity = None;
                                idle_deadline = None;
                                for tracker in bot_trackers.values_mut() {
                                    tracker.last_activity = None;
                                    tracker.idle_deadline = None;
                                }
                            } else if !next {
                                idle_deadline = None;
                                for tracker in bot_trackers.values_mut() {
                                    tracker.idle_deadline = None;
                                }
                            }
                            enabled = next;
                        }
                        AnyEvent::Chat(ChatEvent::ChiefBusy(busy)) => {
                            chat_busy = *busy;
                            if chat_busy {
                                idle_deadline = None;
                            } else {
                                check_chat = true;
                            }
                        }
                        AnyEvent::Chat(
                            ChatEvent::MessageUpserted(_)
                            | ChatEvent::TextAppended { .. }
                            | ChatEvent::MessageRemoved { .. },
                        ) if !chat_busy => {
                            check_chat = true;
                        }
                        _ => {}
                    },
                    Err(RecvError::Lagged(_)) => {
                        let state = self.ctx.hub.snapshot();
                        let next = state.settings.chief.self_learning.enabled;
                        if next && !enabled {
                            self.advance_cursor_for_reenable(&state.chat.messages);
                            self.advance_all_bot_cursors_for_reenable(&state.agents.agents);
                            last_activity = None;
                            idle_deadline = None;
                            for tracker in bot_trackers.values_mut() {
                                tracker.last_activity = None;
                                tracker.idle_deadline = None;
                            }
                        } else if !next {
                            idle_deadline = None;
                            for tracker in bot_trackers.values_mut() {
                                tracker.idle_deadline = None;
                            }
                        }
                        enabled = next;
                        chat_busy = state.chat.chief_busy;
                        bot_ids.clear();
                        busy_bots.clear();
                        for agent in state.agents.agents {
                            if agent.is_bot() {
                                bot_ids.insert(agent.id.clone());
                                if bot_busy(&agent) {
                                    busy_bots.insert(agent.id.clone());
                                } else if enabled {
                                    check_bots.insert(agent.id);
                                }
                            } else {
                                seen_agents.push(agent);
                            }
                        }
                        bot_trackers.retain(|id, _| bot_ids.contains(id));
                        check_chat = !chat_busy;
                    }
                    Err(RecvError::Closed) => return,
                },
                outcome = done_rx.recv() => {
                    let Some((epoch, outcome)) = outcome else { return };
                    chat_reviewing = false;
                    if let ChatOutcome::Completed(next_cursor) = outcome {
                        self.commit_cursor(epoch, next_cursor);
                    }
                    last_activity = None;
                    check_chat = true;
                }
                outcome = bot_done_rx.recv() => {
                    let Some((bot_id, epoch, outcome)) = outcome else { return };
                    if !bot_ids.contains(&bot_id) {
                        continue;
                    }
                    if let Some(tracker) = bot_trackers.get_mut(&bot_id) {
                        tracker.reviewing = false;
                        tracker.last_activity = None;
                    }
                    if let ChatOutcome::Completed(next_cursor) = outcome {
                        self.commit_bot_cursor(&bot_id, epoch, next_cursor);
                    }
                    if enabled && !busy_bots.contains(&bot_id) {
                        check_bots.insert(bot_id);
                    }
                }
                () = sleep_fut, if next_deadline.is_some() => {
                    let now = Instant::now();
                    if idle_deadline.is_some_and(|d| d <= now) {
                        idle_deadline = None;
                        idle_fired = true;
                        check_chat = true;
                    }
                    for (bot_id, tracker) in &mut bot_trackers {
                        if tracker.idle_deadline.is_some_and(|d| d <= now) {
                            tracker.idle_deadline = None;
                            idle_fired_bots.insert(bot_id.clone());
                            check_bots.insert(bot_id.clone());
                        }
                    }
                }
            }

            let need_chat_check = check_chat && enabled && !chat_busy && !chat_reviewing;
            let shared_state =
                (!finished_agent_ids.is_empty() || !check_bots.is_empty() || need_chat_check)
                    .then(|| self.ctx.hub.snapshot());

            if !finished_agent_ids.is_empty()
                && let Some(state) = &shared_state
            {
                for agent in &state.agents.agents {
                    if !agent.is_bot() && finished_agent_ids.contains(&agent.id) {
                        seen_agents.push(agent.clone());
                    }
                }
            }

            for agent in seen_agents {
                if agent.is_bot() {
                    continue;
                }
                if !finished(&agent) {
                    settled.remove(&agent.id);
                } else if settled.insert(agent.id.clone()) && enabled {
                    self.reviewers.spawn(self.clone().review(agent));
                }
            }

            if !check_bots.is_empty()
                && let Some(state) = &shared_state
            {
                let agents = &state.agents.agents;
                for bot_id in check_bots {
                    let Some(bot) = agents.iter().find(|a| a.id == bot_id && a.is_bot()) else {
                        continue;
                    };
                    let tracker = bot_trackers.entry(bot.id.clone()).or_default();
                    if !enabled || bot_busy(bot) || tracker.reviewing {
                        tracker.idle_deadline = None;
                        continue;
                    }
                    let (epoch, cursor_snapshot) = self.bot_cursor_snapshot(&bot.id);
                    let pending = pending_bot_messages(&bot.messages, &cursor_snapshot);
                    if pending.is_empty() {
                        tracker.idle_deadline = None;
                        tracker.last_activity = None;
                        continue;
                    }
                    let should_trigger = if pending.len() >= self.chat.message_threshold {
                        true
                    } else if idle_fired_bots.contains(&bot.id) {
                        has_bot_exchange(&pending)
                    } else {
                        false
                    };
                    if should_trigger {
                        tracker.idle_deadline = None;
                        tracker.last_activity = None;
                        tracker.reviewing = true;
                        let tx = bot_done_tx.clone();
                        let bid = bot.id.clone();
                        let job = run_bot_chat(bid.clone(), epoch, pending);
                        self.reviewers.spawn(async move {
                            let outcome = job.await;
                            let _ = tx.send((bid, epoch, outcome));
                        });
                    } else {
                        let sig = pending_bot_sig(&pending);
                        if has_bot_exchange(&pending) {
                            if tracker.last_activity.as_ref() != Some(&sig) {
                                tracker.last_activity = Some(sig);
                                tracker.idle_deadline =
                                    Some(Instant::now() + self.chat.idle_timeout);
                            }
                        } else {
                            tracker.idle_deadline = None;
                            tracker.last_activity = Some(sig);
                        }
                    }
                }
            }

            if !check_chat {
                continue;
            }
            if !enabled || chat_busy || chat_reviewing {
                idle_deadline = None;
                continue;
            }
            let Some(state) = &shared_state else {
                continue;
            };
            let messages = &state.chat.messages;
            let (epoch, cursor_snapshot) = {
                let guard = self.cursor.lock().unwrap_or_else(|e| e.into_inner());
                (guard.epoch, guard.cursor.clone())
            };
            let pending = pending_messages(messages, &cursor_snapshot);
            if pending.is_empty() {
                idle_deadline = None;
                last_activity = None;
                continue;
            }
            let should_trigger = if pending.len() >= self.chat.message_threshold {
                true
            } else if idle_fired {
                has_exchange(&pending)
            } else {
                false
            };
            if should_trigger {
                idle_deadline = None;
                last_activity = None;
                chat_reviewing = true;
                let tx = done_tx.clone();
                let job = run_chat(epoch, pending);
                self.reviewers.spawn(async move {
                    let outcome = job.await;
                    let _ = tx.send((epoch, outcome));
                });
            } else {
                let sig = pending_sig(&pending);
                if has_exchange(&pending) {
                    if last_activity.as_ref() != Some(&sig) {
                        last_activity = Some(sig);
                        idle_deadline = Some(Instant::now() + self.chat.idle_timeout);
                    }
                } else {
                    idle_deadline = None;
                    last_activity = Some(sig);
                }
            }
        }
    }

    async fn review_bot_chat(
        self: Arc<Self>,
        bot_id: AgentId,
        _epoch: u64,
        messages: Vec<AgentMessage>,
    ) -> ChatOutcome {
        let Ok(_slot) = self.slots.acquire().await else {
            return ChatOutcome::Skipped;
        };
        let state = self.ctx.hub.snapshot();
        let learning = state.settings.chief.self_learning;
        if !learning.enabled {
            return ChatOutcome::Skipped;
        }
        let Some(bot) = state
            .agents
            .agents
            .iter()
            .find(|a| a.id == bot_id && a.is_bot())
            .cloned()
        else {
            return ChatOutcome::Skipped;
        };
        let next_cursor = cursor_from_bot_messages(&messages);
        let opened = self
            .reviewers
            .open_light(&learning.provider, &learning.model)
            .await;
        let mut reviewer = match opened {
            Ok(reviewer) => reviewer,
            Err(error) => {
                tracing::warn!(%error, bot = bot.id, provider = learning.provider, "bot chat segment was not reviewed");
                return ChatOutcome::Completed(next_cursor);
            }
        };
        let task_id = bot_chat_task_id(&bot.id);
        self.emit(Event::ReviewStarted {
            agent: task_id.clone(),
            provider: learning.provider,
            model: reviewer.model().to_owned(),
        });
        let known = self.known_for_bot(&bot);
        let lang = self.ctx.hub.lang();
        let prompt = review::bot_chat_prompt(&bot, &messages, &known, lang);
        match reviewer.ask(&prompt).await {
            Ok(reply) => {
                if let Err(error) = self
                    .learn_for_bot_source(&bot, None, &task_id, &reply)
                    .await
                {
                    tracing::warn!(%error, bot = bot.id, "bot chat review left no entries");
                }
            }
            Err(error) => tracing::warn!(%error, bot = bot.id, "bot chat review did not finish"),
        }
        self.emit(Event::ReviewFinished { agent: task_id });
        reviewer.close().await;
        ChatOutcome::Completed(next_cursor)
    }

    async fn review_chat(self: Arc<Self>, epoch: u64, messages: Vec<Message>) -> ChatOutcome {
        let Ok(_slot) = self.slots.acquire().await else {
            return ChatOutcome::Skipped;
        };
        let state = self.ctx.hub.snapshot();
        let learning = state.settings.chief.self_learning;
        if !learning.enabled {
            return ChatOutcome::Skipped;
        }
        let next_cursor = cursor_from_messages(&messages);
        let opened = self
            .reviewers
            .open_light(&learning.provider, &learning.model)
            .await;
        let mut reviewer = match opened {
            Ok(reviewer) => reviewer,
            Err(error) => {
                tracing::warn!(%error, provider = learning.provider, "main chat segment was not reviewed");
                self.commit_cursor(epoch, next_cursor.clone());
                return ChatOutcome::Completed(next_cursor);
            }
        };
        self.emit(Event::ReviewStarted {
            agent: MAIN_CHAT_TASK.to_owned(),
            provider: learning.provider,
            model: reviewer.model().to_owned(),
        });
        let projects = state.settings.projects;
        let detected = review::detect_folders(&messages, &projects);
        let known = self.known_for_chat(&detected);
        let lang = self.ctx.hub.lang();
        let prompt = review::chat_prompt(&messages, &projects, &detected, &known, lang);
        match reviewer.ask(&prompt).await {
            Ok(reply) => {
                let default_folder = review::default_folder(&detected);
                if let Err(error) = self.learn_chat(&projects, default_folder, &reply) {
                    tracing::warn!(%error, "main chat review left no entries");
                }
            }
            Err(error) => tracing::warn!(%error, "main chat review did not finish"),
        }
        self.commit_cursor(epoch, next_cursor.clone());
        self.emit(Event::ReviewFinished {
            agent: MAIN_CHAT_TASK.to_owned(),
        });
        reviewer.close().await;
        ChatOutcome::Completed(next_cursor)
    }

    fn known_for_chat(&self, folders: &[String]) -> Vec<Entry> {
        let mut entries: Vec<Entry> = self
            .ctx
            .hub
            .snapshot()
            .learning
            .entries
            .into_iter()
            .filter(|entry| {
                entry.folder == review::GLOBAL_FOLDER || folders.contains(&entry.folder)
            })
            .collect();
        if entries.len() > MAX_KNOWN_IN_PROMPT {
            entries.sort_by_key(|entry| std::cmp::Reverse(entry.at));
            entries.truncate(MAX_KNOWN_IN_PROMPT);
        }
        entries
    }

    fn learn_chat(
        &self,
        projects: &[mh_protocol::settings::Project],
        default_folder: &str,
        reply: &str,
    ) -> Result<(), String> {
        let known = self.ctx.hub.snapshot().learning.entries;
        let lessons = review::chat_lessons(reply, projects, default_folder, &known)?;
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_millis() as i64;
        for (number, (store, folder, lesson)) in lessons.into_iter().enumerate() {
            let entry = Entry {
                id: format!("{MAIN_CHAT_TASK}-{at:x}-{number}"),
                store,
                folder,
                category: lesson.category,
                text: lesson.text,
                agent: Some(MAIN_CHAT_TASK.to_owned()),
                at,
                status: EntryStatus::Saved,
            };
            save(&self.path(&entry), &entry, MAIN_CHAT_TASK).map_err(|error| error.to_string())?;
            self.emit(Event::EntryUpserted(entry));
        }
        Ok(())
    }

    fn cursor_path(&self) -> PathBuf {
        self.ctx.data_dir.join("learning").join(CURSOR_FILE)
    }

    fn load_cursor(&self, messages: &[Message]) -> ChatCursor {
        let path = self.cursor_path();
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<ChatCursor>(&text) {
                Ok(cursor) => cursor,
                Err(error) => {
                    tracing::warn!(%error, path = %path.display(), "cannot parse main chat learning cursor; reseeding");
                    let seeded = cursor_from_messages(messages);
                    self.save_cursor(&seeded);
                    seeded
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let seeded = cursor_from_messages(messages);
                if seeded.last_id.is_some() {
                    self.save_cursor(&seeded);
                }
                seeded
            }
            Err(error) => {
                tracing::warn!(%error, path = %path.display(), "cannot read main chat learning cursor; reseeding");
                let seeded = cursor_from_messages(messages);
                self.save_cursor(&seeded);
                seeded
            }
        }
    }

    fn save_cursor(&self, cursor: &ChatCursor) {
        let path = self.cursor_path();
        if let Some(dir) = path.parent()
            && let Err(error) = std::fs::create_dir_all(dir)
        {
            tracing::warn!(%error, path = %path.display(), "cannot create learning directory");
            return;
        }
        let body = match serde_json::to_string(cursor) {
            Ok(body) => body,
            Err(error) => {
                tracing::warn!(%error, "cannot serialize main chat learning cursor");
                return;
            }
        };
        let tmp = path.with_extension("json.tmp");
        if let Err(error) = std::fs::write(&tmp, body).and_then(|()| std::fs::rename(&tmp, &path)) {
            tracing::warn!(%error, path = %path.display(), "cannot persist main chat learning cursor");
        }
    }

    fn commit_cursor(&self, epoch: u64, next: ChatCursor) {
        let mut guard = self.cursor.lock().unwrap_or_else(|e| e.into_inner());
        if guard.epoch != epoch {
            return;
        }
        let merged = merge_cursor(guard.cursor.clone(), next);
        if merged != guard.cursor {
            guard.cursor = merged;
            self.save_cursor(&guard.cursor);
        }
    }

    fn advance_cursor_for_reenable(&self, messages: &[Message]) {
        let next = cursor_from_messages(messages);
        if next.last_id.is_some() {
            let mut guard = self.cursor.lock().unwrap_or_else(|e| e.into_inner());
            guard.cursor = merge_cursor(std::mem::take(&mut guard.cursor), next);
            guard.epoch += 1;
            self.save_cursor(&guard.cursor);
        }
    }

    fn bot_cursor_path(&self, bot_id: &str) -> PathBuf {
        self.ctx
            .data_dir
            .join("learning")
            .join(BOT_CURSORS_DIR)
            .join(format!("{}.json", safe(bot_id)))
    }

    fn load_bot_cursor(&self, bot_id: &str, messages: &[AgentMessage]) -> ChatCursor {
        let path = self.bot_cursor_path(bot_id);
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<ChatCursor>(&text) {
                Ok(cursor) => cursor,
                Err(error) => {
                    tracing::warn!(%error, bot = bot_id, path = %path.display(), "cannot parse bot chat learning cursor; reseeding");
                    let seeded = cursor_from_bot_messages(messages);
                    self.save_bot_cursor(bot_id, &seeded);
                    seeded
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let seeded = cursor_from_bot_messages(messages);
                if seeded.last_id.is_some() {
                    self.save_bot_cursor(bot_id, &seeded);
                }
                seeded
            }
            Err(error) => {
                tracing::warn!(%error, bot = bot_id, path = %path.display(), "cannot read bot chat learning cursor; reseeding");
                let seeded = cursor_from_bot_messages(messages);
                self.save_bot_cursor(bot_id, &seeded);
                seeded
            }
        }
    }

    fn save_bot_cursor(&self, bot_id: &str, cursor: &ChatCursor) {
        let path = self.bot_cursor_path(bot_id);
        if let Some(dir) = path.parent()
            && let Err(error) = std::fs::create_dir_all(dir)
        {
            tracing::warn!(%error, bot = bot_id, path = %path.display(), "cannot create bot learning cursor directory");
            return;
        }
        let body = match serde_json::to_string(cursor) {
            Ok(body) => body,
            Err(error) => {
                tracing::warn!(%error, bot = bot_id, "cannot serialize bot chat learning cursor");
                return;
            }
        };
        let tmp = path.with_extension("json.tmp");
        if let Err(error) = std::fs::write(&tmp, body).and_then(|()| std::fs::rename(&tmp, &path)) {
            tracing::warn!(%error, bot = bot_id, path = %path.display(), "cannot persist bot chat learning cursor");
        }
    }

    fn bot_cursor_snapshot(&self, bot_id: &str) -> (u64, ChatCursor) {
        let mut guard = self.bot_cursors.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.entry(bot_id.to_owned()).or_insert_with(|| {
            let loaded = match std::fs::read_to_string(self.bot_cursor_path(bot_id)) {
                Ok(text) => serde_json::from_str::<ChatCursor>(&text).unwrap_or_default(),
                Err(_) => ChatCursor::default(),
            };
            CursorState {
                cursor: loaded,
                epoch: 0,
            }
        });
        (entry.epoch, entry.cursor.clone())
    }

    fn commit_bot_cursor(&self, bot_id: &str, epoch: u64, next: ChatCursor) {
        let mut guard = self.bot_cursors.lock().unwrap_or_else(|e| e.into_inner());
        let Some(state) = guard.get_mut(bot_id) else {
            return;
        };
        if state.epoch != epoch {
            return;
        }
        let merged = merge_cursor(state.cursor.clone(), next);
        if merged != state.cursor {
            state.cursor = merged;
            self.save_bot_cursor(bot_id, &state.cursor);
        }
    }

    fn advance_all_bot_cursors_for_reenable(&self, agents: &[Agent]) {
        let mut guard = self.bot_cursors.lock().unwrap_or_else(|e| e.into_inner());
        for bot in agents.iter().filter(|a| a.is_bot()) {
            let next = cursor_from_bot_messages(&bot.messages);
            if next.last_id.is_some() {
                let state = guard.entry(bot.id.clone()).or_default();
                state.cursor = merge_cursor(std::mem::take(&mut state.cursor), next);
                state.epoch += 1;
                self.save_bot_cursor(&bot.id, &state.cursor);
            }
        }
    }

    fn remove_bot_cursor(&self, bot_id: &str) {
        let mut guard = self.bot_cursors.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(bot_id);
        let path = self.bot_cursor_path(bot_id);
        if let Err(error) = std::fs::remove_file(&path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(%error, bot = bot_id, path = %path.display(), "cannot remove bot chat learning cursor");
        }
    }

    async fn review(self: Arc<Self>, agent: Agent) {
        if agent.is_bot() {
            return;
        }
        let Ok(_slot) = self.slots.acquire().await else {
            return;
        };
        let snapshot = self.ctx.hub.snapshot();
        let learning = snapshot.settings.chief.self_learning;
        if !learning.enabled {
            return;
        }
        let parent_bot = agent.parent.as_deref().and_then(|pid| {
            snapshot
                .agents
                .agents
                .iter()
                .find(|a| a.id == pid && a.is_bot())
                .cloned()
        });
        let (provider, model) = (learning.provider, learning.model);
        let lines = match transcript(&self.ctx.data_dir, &agent.id) {
            Ok(lines) if !lines.is_empty() => lines,
            Ok(_) => return,
            Err(error) => {
                tracing::warn!(%error, agent = agent.id, "cannot read the transcript of a task");
                return;
            }
        };
        let opened = self.reviewers.open_light(&provider, &model).await;
        let mut reviewer = match opened {
            Ok(reviewer) => reviewer,
            Err(error) => {
                tracing::warn!(%error, provider, "a task was not reviewed");
                return;
            }
        };
        self.emit(Event::ReviewStarted {
            agent: agent.id.clone(),
            provider,
            model: reviewer.model().to_owned(),
        });
        let known = if let Some(bot) = &parent_bot {
            self.known_for_bot(bot)
        } else {
            self.known(&agent.folder)
        };
        let lang = self.ctx.hub.lang();
        match reviewer
            .ask(&review::prompt(&agent, &lines, &known, lang))
            .await
        {
            Ok(reply) => {
                let res = if let Some(bot) = &parent_bot {
                    self.learn_for_bot(bot, &agent, &reply).await
                } else {
                    self.learn(&agent, &reply)
                };
                if let Err(error) = res {
                    tracing::warn!(%error, agent = agent.id, "a review left no entries");
                }
            }
            Err(error) => tracing::warn!(%error, agent = agent.id, "a review did not finish"),
        }
        self.emit(Event::ReviewFinished { agent: agent.id });
        reviewer.close().await;
    }

    fn known_for_bot(&self, bot: &Agent) -> Vec<Entry> {
        let Some(cfg) = &bot.bot else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for mem in &cfg.memories {
            out.push(Entry {
                id: mem.id.clone(),
                store: Store::Memorias,
                folder: bot.folder.clone(),
                category: mem.category,
                text: mem.text.clone(),
                agent: mem.from_agent.clone(),
                at: mem.updated_at,
                status: EntryStatus::Saved,
            });
        }
        for page in &cfg.wiki {
            let snippet: String = page.content.chars().take(240).collect();
            out.push(Entry {
                id: page.id.clone(),
                store: Store::Wiki,
                folder: bot.folder.clone(),
                category: Category::Lesson,
                text: format!("{}: {snippet}", page.title),
                agent: page.updated_by.clone(),
                at: page.updated_at,
                status: EntryStatus::Saved,
            });
        }
        if out.len() > MAX_KNOWN_IN_PROMPT {
            out.sort_by_key(|entry| std::cmp::Reverse(entry.at));
            out.truncate(MAX_KNOWN_IN_PROMPT);
        }
        out
    }

    async fn learn_for_bot(
        &self,
        parent_bot: &Agent,
        agent: &Agent,
        reply: &str,
    ) -> Result<(), String> {
        self.learn_for_bot_source(parent_bot, Some(&agent.name), &agent.id, reply)
            .await
    }

    async fn learn_for_bot_source(
        &self,
        parent_bot: &Agent,
        from_agent: Option<&str>,
        source_id: &str,
        reply: &str,
    ) -> Result<(), String> {
        let latest = self
            .ctx
            .hub
            .snapshot()
            .agents
            .agents
            .into_iter()
            .find(|a| a.id == parent_bot.id && a.is_bot());
        let Some(latest) = latest else {
            return Ok(());
        };
        let lessons = review::lessons(reply, &self.known_for_bot(&latest))?;
        if lessons.is_empty() {
            return Ok(());
        }
        let wiki_author = from_agent.unwrap_or(&latest.name).to_owned();
        if let Some(sink) = &self.bot_sink {
            for (store, lesson) in lessons {
                let cmd = match store {
                    Store::Memorias => mh_protocol::agents::Command::UpsertBotMemory {
                        bot: latest.id.clone(),
                        id: None,
                        text: lesson.text,
                        source: Some(mh_protocol::agents::MemorySource::Bot),
                        category: Some(lesson.category),
                        from_agent: from_agent.map(str::to_owned),
                    },
                    Store::Wiki => {
                        let (title, content) = lesson
                            .text
                            .split_once(':')
                            .map(|(t, c)| (t.trim().to_owned(), c.trim().to_owned()))
                            .filter(|(t, c)| !t.is_empty() && !c.is_empty())
                            .unwrap_or_else(|| (wiki_author.clone(), lesson.text));
                        mh_protocol::agents::Command::UpsertBotWiki {
                            bot: latest.id.clone(),
                            id: None,
                            title,
                            content,
                            updated_by: Some(wiki_author.clone()),
                        }
                    }
                };
                if let Err(err) = sink(cmd).await {
                    tracing::warn!(
                        %err,
                        bot = latest.id,
                        source = source_id,
                        "failed to persist bot learning entry via runtime"
                    );
                }
            }
            return Ok(());
        }
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_millis() as i64;
        let mut updated = latest;
        let Some(cfg) = updated.bot.as_mut() else {
            return Ok(());
        };
        let safe_source = safe(source_id);
        for (number, (store, lesson)) in lessons.into_iter().enumerate() {
            match store {
                Store::Memorias => {
                    cfg.memories.insert(
                        0,
                        mh_protocol::agents::BotMemory {
                            id: format!("bm-{safe_source}-{at:x}-{number}"),
                            text: lesson.text,
                            source: mh_protocol::agents::MemorySource::Bot,
                            category: lesson.category,
                            from_agent: from_agent.map(str::to_owned),
                            created_at: at,
                            updated_at: at,
                        },
                    );
                }
                Store::Wiki => {
                    let (title, content) = lesson
                        .text
                        .split_once(':')
                        .map(|(t, c)| (t.trim().to_owned(), c.trim().to_owned()))
                        .filter(|(t, c)| !t.is_empty() && !c.is_empty())
                        .unwrap_or_else(|| (wiki_author.clone(), lesson.text));
                    cfg.wiki.insert(
                        0,
                        mh_protocol::agents::BotWikiEntry {
                            id: format!("bw-{safe_source}-{at:x}-{number}"),
                            title,
                            content,
                            updated_by: Some(wiki_author.clone()),
                            created_at: at,
                            updated_at: at,
                        },
                    );
                }
            }
        }
        self.ctx
            .hub
            .emit(AnyEvent::Agents(AgentEvent::AgentUpserted(Box::new(
                updated,
            ))));
        Ok(())
    }

    fn known(&self, folder: &str) -> Vec<Entry> {
        let entries = self.ctx.hub.snapshot().learning.entries;
        entries
            .into_iter()
            .filter(|entry| entry.folder == folder)
            .collect()
    }

    fn learn(&self, agent: &Agent, reply: &str) -> Result<(), String> {
        let lessons = review::lessons(reply, &self.known(&agent.folder))?;
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_millis() as i64;
        for (number, (store, lesson)) in lessons.into_iter().enumerate() {
            let entry = Entry {
                id: format!("{}-{at:x}-{number}", agent.id),
                store,
                folder: agent.folder.clone(),
                category: lesson.category,
                text: lesson.text,
                agent: Some(agent.id.clone()),
                at,
                status: EntryStatus::Saved,
            };
            save(&self.path(&entry), &entry, &agent.name).map_err(|error| error.to_string())?;
            self.emit(Event::EntryUpserted(entry));
        }
        Ok(())
    }

    fn path(&self, entry: &Entry) -> PathBuf {
        let store = match entry.store {
            Store::Memorias => "memorias",
            Store::Wiki => "wiki",
        };
        self.ctx
            .data_dir
            .join("learning")
            .join(safe(&entry.folder))
            .join(store)
            .join(format!("{}.md", safe(&entry.id)))
    }

    fn add(
        &self,
        sender: &Sender,
        store: Store,
        folder: ProjectId,
        category: Category,
        text: String,
        lang: Lang,
    ) -> Result<(), DomainError> {
        let folder_raw = folder.trim().trim_start_matches('#').trim();
        if folder_raw.is_empty() {
            return Err(DomainError::Invalid(texts::NO_FOLDER.get(lang).to_owned()));
        }
        let text = text.trim().to_owned();
        if text.is_empty() {
            return Err(DomainError::Invalid(texts::EMPTY.get(lang).to_owned()));
        }
        let state = self.ctx.hub.snapshot();
        let folder = find_project(&state.settings.projects, folder_raw)
            .map(|project| project.id.clone())
            .unwrap_or_else(|| folder_raw.to_owned());
        let (agent, agent_name) = match sender {
            Sender::Owner => (None, "owner".to_owned()),
            Sender::Agent(id) => {
                let name = state
                    .agents
                    .agents
                    .iter()
                    .find(|a| &a.id == id)
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| id.clone());
                (Some(id.clone()), name)
            }
        };
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| DomainError::Internal(error.to_string()))?
            .as_millis() as i64;
        let seq = self.seq.fetch_add(1, Ordering::Relaxed);
        let entry = Entry {
            id: format!("manual-{at:x}-{seq}"),
            store,
            folder,
            category,
            text,
            agent,
            at,
            status: EntryStatus::Saved,
        };
        if let Err(error) = save(&self.path(&entry), &entry, &agent_name) {
            tracing::error!(%error, id = entry.id, "cannot save a manual entry");
            return Err(DomainError::Internal(texts::NOT_SAVED.get(lang).to_owned()));
        }
        self.emit(Event::EntryUpserted(entry));
        Ok(())
    }

    fn forget(&self, id: &str, lang: Lang) -> Result<(), DomainError> {
        let entries = self.ctx.hub.snapshot().learning.entries;
        let entry = entries
            .iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| DomainError::Invalid(texts::GONE.get(lang).to_owned()))?;
        match std::fs::remove_file(self.path(entry)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                tracing::error!(%error, id, "cannot delete an entry");
                return Err(DomainError::Internal(texts::KEPT.get(lang).to_owned()));
            }
            _ => {}
        }
        self.emit(Event::EntryRemoved { id: id.to_owned() });
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingSig {
    count: usize,
    last_id: String,
    last_len: usize,
}

fn pending_sig(messages: &[Message]) -> PendingSig {
    let last = messages.last();
    PendingSig {
        count: messages.len(),
        last_id: last.map(|m| m.id.clone()).unwrap_or_default(),
        last_len: last.map(|m| review::message_text(m).len()).unwrap_or(0),
    }
}

fn pending_bot_sig(messages: &[AgentMessage]) -> PendingSig {
    let last = messages.last();
    PendingSig {
        count: messages.len(),
        last_id: last.map(|m| m.id.clone()).unwrap_or_default(),
        last_len: last.map(|m| review::bot_message_text(m).len()).unwrap_or(0),
    }
}

fn has_bot_exchange(messages: &[AgentMessage]) -> bool {
    let mut incoming = false;
    let mut reply = false;
    for message in messages {
        match message.sender {
            AgentMessageSender::Owner | AgentMessageSender::Chief => incoming = true,
            AgentMessageSender::Agent => reply = true,
        }
        if incoming && reply {
            return true;
        }
    }
    false
}

fn pending_bot_messages(messages: &[AgentMessage], cursor: &ChatCursor) -> Vec<AgentMessage> {
    let slice = match cursor.last_id.as_deref() {
        Some(id) => match messages.iter().position(|message| message.id == id) {
            Some(index) => &messages[index + 1..],
            None => {
                return messages
                    .iter()
                    .filter(|message| {
                        message.at > cursor.last_at && !review::bot_message_text(message).is_empty()
                    })
                    .cloned()
                    .collect();
            }
        },
        None if cursor.last_at > 0 => {
            return messages
                .iter()
                .filter(|message| {
                    message.at > cursor.last_at && !review::bot_message_text(message).is_empty()
                })
                .cloned()
                .collect();
        }
        None => messages,
    };
    slice
        .iter()
        .filter(|message| !review::bot_message_text(message).is_empty())
        .cloned()
        .collect()
}

fn cursor_from_bot_messages(messages: &[AgentMessage]) -> ChatCursor {
    match messages.last() {
        Some(last) => {
            let last_at = messages
                .iter()
                .map(|message| message.at)
                .max()
                .unwrap_or(last.at);
            ChatCursor {
                last_id: Some(last.id.clone()),
                last_at,
            }
        }
        None => ChatCursor::default(),
    }
}

fn has_exchange(messages: &[Message]) -> bool {
    let mut owner = false;
    let mut chief = false;
    for message in messages {
        match message.role {
            Role::Owner => owner = true,
            Role::Chief => chief = true,
        }
        if owner && chief {
            return true;
        }
    }
    false
}

fn pending_messages(messages: &[Message], cursor: &ChatCursor) -> Vec<Message> {
    let slice = match cursor.last_id.as_deref() {
        Some(id) => match messages.iter().position(|message| message.id == id) {
            Some(index) => &messages[index + 1..],
            None => {
                return messages
                    .iter()
                    .filter(|message| {
                        message.at > cursor.last_at && !review::message_text(message).is_empty()
                    })
                    .cloned()
                    .collect();
            }
        },
        None if cursor.last_at > 0 => {
            return messages
                .iter()
                .filter(|message| {
                    message.at > cursor.last_at && !review::message_text(message).is_empty()
                })
                .cloned()
                .collect();
        }
        None => messages,
    };
    slice
        .iter()
        .filter(|message| !review::message_text(message).is_empty())
        .cloned()
        .collect()
}

fn cursor_from_messages(messages: &[Message]) -> ChatCursor {
    match messages.last() {
        Some(last) => {
            let last_at = messages
                .iter()
                .map(|message| message.at)
                .max()
                .unwrap_or(last.at);
            ChatCursor {
                last_id: Some(last.id.clone()),
                last_at,
            }
        }
        None => ChatCursor::default(),
    }
}

fn merge_cursor(current: ChatCursor, next: ChatCursor) -> ChatCursor {
    match next.last_id {
        Some(id) => ChatCursor {
            last_id: Some(id),
            last_at: current.last_at.max(next.last_at),
        },
        None => current,
    }
}

fn safe(name: &str) -> String {
    let safe = |ch: char| ch.is_alphanumeric() || matches!(ch, '-' | '_');
    name.chars()
        .map(|ch| if safe(ch) { ch } else { '-' })
        .collect()
}

fn save(path: &Path, entry: &Entry, agent: &str) -> std::io::Result<()> {
    let quoted = |text: &str| serde_json::Value::from(text).to_string();
    let text = format!(
        "---\nid: {}\nfolder: {}\ncategory: {}\nagent: {}\nat: {}\n---\n\n{}\n",
        quoted(&entry.id),
        quoted(&entry.folder),
        quoted(entry.category.id()),
        quoted(agent),
        entry.at,
        entry.text
    );
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use mh_core::Hub;
    use mh_protocol::WorkspaceState;
    use mh_protocol::settings::Project;
    use tokio::sync::broadcast;

    use super::*;

    struct TestHub {
        state: std::sync::Mutex<WorkspaceState>,
        events: broadcast::Sender<Arc<(u64, AnyEvent)>>,
        seq: AtomicU64,
    }

    impl TestHub {
        fn new(state: WorkspaceState) -> Arc<Self> {
            let (events, _) = broadcast::channel(32);
            Arc::new(Self {
                state: std::sync::Mutex::new(state),
                events,
                seq: AtomicU64::new(0),
            })
        }
    }

    impl Hub for TestHub {
        fn snapshot(&self) -> WorkspaceState {
            self.state.lock().unwrap().clone()
        }

        fn emit(&self, event: AnyEvent) {
            let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
            self.state.lock().unwrap().apply(&event);
            let _ = self.events.send(Arc::new((seq, event)));
        }

        fn subscribe(&self) -> broadcast::Receiver<Arc<(u64, AnyEvent)>> {
            self.events.subscribe()
        }
    }

    #[test]
    fn a_folder_name_cannot_leave_the_learning_directory() {
        assert_eq!(safe("../../etc"), "------etc");
        assert_eq!(safe("kinal-web_2"), "kinal-web_2");
    }

    #[tokio::test]
    async fn manual_add_writes_markdown_file_and_emits_entry_upserted() {
        let dir = std::env::temp_dir().join(format!("mh-curator-add-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut state = WorkspaceState::default();
        state.settings.projects.push(Project {
            id: "shield".into(),
            name: "Shield".into(),
            path: "~/code/shield".into(),
            instructions: String::new(),
        });
        let hub = TestHub::new(state);
        let service = Service::new(Ctx {
            hub: hub.clone(),
            data_dir: dir.clone(),
        });

        service
            .handle_from(
                Sender::Agent("chief".into()),
                Command::Add {
                    store: Store::Memorias,
                    folder: "#shield".into(),
                    category: Category::Decision,
                    text: "Use strict RLS".into(),
                },
            )
            .await
            .unwrap();

        service
            .handle_from(
                Sender::Owner,
                Command::Add {
                    store: Store::Wiki,
                    folder: "Shield".into(),
                    category: Category::Lesson,
                    text: "Migrations live in sql/".into(),
                },
            )
            .await
            .unwrap();

        let entries = hub.snapshot().learning.entries;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].store, Store::Memorias);
        assert_eq!(entries[0].folder, "shield");
        assert_eq!(entries[0].category, Category::Decision);
        assert_eq!(entries[0].agent.as_deref(), Some("chief"));
        let mem_file = dir
            .join("learning/shield/memorias")
            .join(format!("{}.md", entries[0].id));
        let mem_body = std::fs::read_to_string(&mem_file).unwrap();
        assert!(mem_body.contains("category: \"decision\""), "{mem_body}");
        assert!(mem_body.contains("Use strict RLS"), "{mem_body}");

        assert_eq!(entries[1].store, Store::Wiki);
        assert_eq!(entries[1].folder, "shield");
        assert_eq!(entries[1].agent, None);
        let wiki_file = dir
            .join("learning/shield/wiki")
            .join(format!("{}.md", entries[1].id));
        assert!(wiki_file.is_file());

        let rejected = service
            .handle_from(
                Sender::Owner,
                Command::Add {
                    store: Store::Memorias,
                    folder: "shield".into(),
                    category: Category::Lesson,
                    text: "   ".into(),
                },
            )
            .await;
        assert!(rejected.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn chat_msg(id: &str, role: Role, text: &str, at: i64) -> Message {
        Message {
            id: id.to_owned(),
            role,
            text: text.to_owned(),
            at,
            routed: Vec::new(),
            reply_to: None,
            audio: None,
            error: None,
            attachments: Vec::new(),
        }
    }

    fn temp_dir(label: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("mh-curator-{label}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn enabled_state() -> WorkspaceState {
        let mut state = WorkspaceState::default();
        state.settings.chief.self_learning.enabled = true;
        state.settings.chief.self_learning.provider = "google".into();
        state.settings.chief.self_learning.model = "gemini-3-flash".into();
        state
    }

    async fn settle_tasks() {
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
    }

    fn start_watch(
        curator: &Arc<Curator>,
        hub: &Arc<TestHub>,
        cursor: ChatCursor,
    ) -> (
        mpsc::UnboundedReceiver<Vec<String>>,
        tokio::task::JoinHandle<()>,
    ) {
        {
            let mut guard = curator.cursor.lock().unwrap_or_else(|e| e.into_inner());
            guard.cursor = cursor;
            guard.epoch = 0;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let state = hub.snapshot();
        let settled = state
            .agents
            .agents
            .iter()
            .filter(|a| !a.is_bot() && finished(a))
            .map(|a| a.id.clone())
            .collect();
        let events = hub.subscribe();
        let enabled = state.settings.chief.self_learning.enabled;
        let chat_busy = state.chat.chief_busy;
        let runner = move |_epoch: u64, messages: Vec<Message>| {
            let tx = tx.clone();
            Box::pin(async move {
                let ids = messages.iter().map(|m| m.id.clone()).collect();
                let next = cursor_from_messages(&messages);
                let _ = tx.send(ids);
                ChatOutcome::Completed(next)
            }) as BoxFuture<'static, ChatOutcome>
        };
        let bot_runner = |_bot_id: AgentId, _epoch: u64, messages: Vec<AgentMessage>| {
            Box::pin(async move { ChatOutcome::Completed(cursor_from_bot_messages(&messages)) })
                as BoxFuture<'static, ChatOutcome>
        };
        let handle = tokio::spawn(
            curator
                .clone()
                .watch(events, settled, enabled, chat_busy, runner, bot_runner),
        );
        (rx, handle)
    }

    #[test]
    fn pending_messages_respect_cursor_and_fallback_timestamp() {
        let msgs = [
            chat_msg("m1", Role::Owner, "old", 100),
            chat_msg("m2", Role::Chief, "reply", 100),
            chat_msg("m3", Role::Owner, "   ", 100),
            chat_msg("m4", Role::Owner, "new same ms", 100),
            chat_msg("m5", Role::Chief, "new reply", 105),
        ];
        let cursor = ChatCursor {
            last_id: Some("m2".into()),
            last_at: 100,
        };
        let ids: Vec<_> = pending_messages(&msgs, &cursor)
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, ["m4", "m5"]);

        let missing = ChatCursor {
            last_id: Some("deleted".into()),
            last_at: 100,
        };
        let ids: Vec<_> = pending_messages(&msgs, &missing)
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, ["m5"]);
    }

    #[tokio::test(start_paused = true)]
    async fn main_chat_triggers_on_message_threshold_without_rereviewing() {
        let dir = temp_dir("threshold");
        let hub = TestHub::new(enabled_state());
        let service = Service::with_chat_config(
            Ctx {
                hub: hub.clone(),
                data_dir: dir.clone(),
            },
            Options::default(),
            ChatConfig {
                message_threshold: 4,
                idle_timeout: DEFAULT_CHAT_IDLE_TIMEOUT,
            },
        );
        let (mut reviews, handle) = start_watch(&service.curator, &hub, ChatCursor::default());
        settle_tasks().await;

        for i in 1..=3 {
            let role = if i % 2 == 1 { Role::Owner } else { Role::Chief };
            hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
                &format!("m{i}"),
                role,
                &format!("msg {i}"),
                i * 10,
            ))));
            settle_tasks().await;
        }
        hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
            "empty",
            Role::Chief,
            "   ",
            35,
        ))));
        settle_tasks().await;
        assert!(reviews.try_recv().is_err());

        hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
            "m4",
            Role::Chief,
            "msg 4",
            40,
        ))));
        let first = reviews.recv().await.unwrap();
        assert_eq!(first, ["m1", "m2", "m3", "m4"]);
        settle_tasks().await;

        let saved: ChatCursor =
            serde_json::from_str(&std::fs::read_to_string(service.curator.cursor_path()).unwrap())
                .unwrap();
        assert_eq!(saved.last_id.as_deref(), Some("m4"));

        for i in 5..=7 {
            let role = if i % 2 == 1 { Role::Owner } else { Role::Chief };
            hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
                &format!("m{i}"),
                role,
                &format!("msg {i}"),
                i * 10,
            ))));
            settle_tasks().await;
        }
        assert!(reviews.try_recv().is_err());

        hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
            "m8",
            Role::Chief,
            "msg 8",
            80,
        ))));
        let second = reviews.recv().await.unwrap();
        assert_eq!(second, ["m5", "m6", "m7", "m8"]);

        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(start_paused = true)]
    async fn main_chat_triggers_after_idle_debounce_only_for_settled_exchange() {
        let dir = temp_dir("idle");
        let hub = TestHub::new(enabled_state());
        let service = Service::with_chat_config(
            Ctx {
                hub: hub.clone(),
                data_dir: dir.clone(),
            },
            Options::default(),
            ChatConfig::default(),
        );
        let (mut reviews, handle) = start_watch(&service.curator, &hub, ChatCursor::default());
        settle_tasks().await;

        hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
            "m1",
            Role::Owner,
            "hola",
            10,
        ))));
        settle_tasks().await;
        tokio::time::advance(DEFAULT_CHAT_IDLE_TIMEOUT + Duration::from_secs(60)).await;
        settle_tasks().await;
        assert!(reviews.try_recv().is_err());

        hub.emit(AnyEvent::Chat(ChatEvent::ChiefBusy(true)));
        hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
            "m2",
            Role::Chief,
            "Hola",
            20,
        ))));
        settle_tasks().await;
        tokio::time::advance(DEFAULT_CHAT_IDLE_TIMEOUT + Duration::from_secs(60)).await;
        settle_tasks().await;
        assert!(reviews.try_recv().is_err());

        hub.emit(AnyEvent::Chat(ChatEvent::TextAppended {
            id: "m2".into(),
            text: ", listo.".into(),
        }));
        hub.emit(AnyEvent::Chat(ChatEvent::ChiefBusy(false)));
        settle_tasks().await;

        tokio::time::advance(DEFAULT_CHAT_IDLE_TIMEOUT - Duration::from_secs(30)).await;
        settle_tasks().await;
        assert!(reviews.try_recv().is_err());

        hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
            "m3",
            Role::Owner,
            "usa RLS estricto",
            30,
        ))));
        settle_tasks().await;
        tokio::time::advance(Duration::from_secs(60)).await;
        settle_tasks().await;
        assert!(reviews.try_recv().is_err());

        tokio::time::advance(DEFAULT_CHAT_IDLE_TIMEOUT).await;
        let batch = reviews.recv().await.unwrap();
        assert_eq!(batch, ["m1", "m2", "m3"]);

        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(start_paused = true)]
    async fn disabling_self_learning_cancels_timer_and_enabling_skips_backlog() {
        let dir = temp_dir("toggle");
        let hub = TestHub::new(enabled_state());
        let service = Service::with_chat_config(
            Ctx {
                hub: hub.clone(),
                data_dir: dir.clone(),
            },
            Options::default(),
            ChatConfig::default(),
        );
        let (mut reviews, handle) = start_watch(&service.curator, &hub, ChatCursor::default());
        settle_tasks().await;

        hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
            "m1",
            Role::Owner,
            "before off",
            10,
        ))));
        hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
            "m2",
            Role::Chief,
            "ok",
            20,
        ))));
        settle_tasks().await;

        let mut chief = hub.snapshot().settings.chief;
        chief.self_learning.enabled = false;
        hub.emit(AnyEvent::Settings(SettingsEvent::Chief(chief.clone())));
        settle_tasks().await;

        tokio::time::advance(DEFAULT_CHAT_IDLE_TIMEOUT + Duration::from_secs(60)).await;
        settle_tasks().await;
        assert!(reviews.try_recv().is_err());

        chief.self_learning.enabled = true;
        hub.emit(AnyEvent::Settings(SettingsEvent::Chief(chief)));
        settle_tasks().await;
        tokio::time::advance(DEFAULT_CHAT_IDLE_TIMEOUT + Duration::from_secs(60)).await;
        settle_tasks().await;
        assert!(reviews.try_recv().is_err());

        hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
            "m3",
            Role::Owner,
            "after on",
            30,
        ))));
        hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
            "m4",
            Role::Chief,
            "noted",
            40,
        ))));
        settle_tasks().await;
        tokio::time::advance(DEFAULT_CHAT_IDLE_TIMEOUT).await;
        let batch = reviews.recv().await.unwrap();
        assert_eq!(batch, ["m3", "m4"]);

        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(start_paused = true)]
    async fn first_boot_seeds_existing_history_without_rereviewing() {
        let dir = temp_dir("seed");
        let mut state = enabled_state();
        state
            .chat
            .messages
            .push(chat_msg("h1", Role::Owner, "old 1", 10));
        state
            .chat
            .messages
            .push(chat_msg("h2", Role::Chief, "old 2", 20));
        let hub = TestHub::new(state);
        let service = Service::with_chat_config(
            Ctx {
                hub: hub.clone(),
                data_dir: dir.clone(),
            },
            Options::default(),
            ChatConfig {
                message_threshold: 2,
                idle_timeout: DEFAULT_CHAT_IDLE_TIMEOUT,
            },
        );
        let cursor = service.curator.load_cursor(&hub.snapshot().chat.messages);
        assert_eq!(cursor.last_id.as_deref(), Some("h2"));
        assert!(service.curator.cursor_path().is_file());

        let (mut reviews, handle) = start_watch(&service.curator, &hub, cursor);
        settle_tasks().await;
        tokio::time::advance(DEFAULT_CHAT_IDLE_TIMEOUT + Duration::from_secs(60)).await;
        settle_tasks().await;
        assert!(reviews.try_recv().is_err());

        hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
            "n1",
            Role::Owner,
            "new 1",
            30,
        ))));
        hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
            "n2",
            Role::Chief,
            "new 2",
            40,
        ))));
        let batch = reviews.recv().await.unwrap();
        assert_eq!(batch, ["n1", "n2"]);

        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(start_paused = true)]
    async fn toggling_during_inflight_review_does_not_rewind_cursor() {
        let dir = temp_dir("race");
        let hub = TestHub::new(enabled_state());
        let service = Service::with_chat_config(
            Ctx {
                hub: hub.clone(),
                data_dir: dir.clone(),
            },
            Options::default(),
            ChatConfig {
                message_threshold: 2,
                idle_timeout: DEFAULT_CHAT_IDLE_TIMEOUT,
            },
        );
        let (started_tx, mut started_rx) = mpsc::unbounded_channel();
        let release = Arc::new(tokio::sync::Notify::new());
        let release_job = release.clone();
        let events = hub.subscribe();
        let runner = move |_epoch: u64, messages: Vec<Message>| {
            let started_tx = started_tx.clone();
            let release_job = release_job.clone();
            Box::pin(async move {
                let ids: Vec<_> = messages.iter().map(|m| m.id.clone()).collect();
                let next = cursor_from_messages(&messages);
                let _ = started_tx.send(ids);
                release_job.notified().await;
                ChatOutcome::Completed(next)
            }) as BoxFuture<'static, ChatOutcome>
        };
        let bot_runner = |_bot_id: AgentId, _epoch: u64, messages: Vec<AgentMessage>| {
            Box::pin(async move { ChatOutcome::Completed(cursor_from_bot_messages(&messages)) })
                as BoxFuture<'static, ChatOutcome>
        };
        let handle = tokio::spawn(service.curator.clone().watch(
            events,
            HashSet::new(),
            true,
            false,
            runner,
            bot_runner,
        ));
        settle_tasks().await;

        hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
            "m1",
            Role::Owner,
            "one",
            10,
        ))));
        hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
            "m2",
            Role::Chief,
            "two",
            20,
        ))));
        assert_eq!(started_rx.recv().await.unwrap(), ["m1", "m2"]);

        let mut chief = hub.snapshot().settings.chief;
        chief.self_learning.enabled = false;
        hub.emit(AnyEvent::Settings(SettingsEvent::Chief(chief.clone())));
        hub.emit(AnyEvent::Chat(ChatEvent::MessageUpserted(chat_msg(
            "m3",
            Role::Owner,
            "three",
            300,
        ))));
        settle_tasks().await;

        chief.self_learning.enabled = true;
        hub.emit(AnyEvent::Settings(SettingsEvent::Chief(chief)));
        settle_tasks().await;

        release.notify_one();
        settle_tasks().await;

        let saved: ChatCursor =
            serde_json::from_str(&std::fs::read_to_string(service.curator.cursor_path()).unwrap())
                .unwrap();
        assert_eq!(saved.last_id.as_deref(), Some("m3"));

        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn bot_sink_receives_per_bot_memory_and_wiki_entries() {
        let dir = temp_dir("bot-sink");
        let mut state = enabled_state();
        state.settings.chief.self_learning.enabled = false;
        let bot = Agent {
            id: "bot-sol".into(),
            name: "Sol".into(),
            folder: "sonata".into(),
            provider: "anthropic".into(),
            model: Some("claude-sonnet-4-6".into()),
            effort: None,
            task: "Growth".into(),
            status: Status::Done,
            started_at: 0,
            finished_at: None,
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: mh_protocol::agents::AgentAvatar {
                shape: "tito".into(),
                color: "#f2a18f".into(),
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
            bot: Some(mh_protocol::agents::BotConfig {
                self_learning: true,
                ..mh_protocol::agents::BotConfig::default()
            }),
        };
        let child = Agent {
            id: "koda".into(),
            name: "Koda".into(),
            parent: Some("bot-sol".into()),
            bot: None,
            ..bot.clone()
        };
        state.agents.agents.push(bot.clone());
        state.agents.agents.push(child.clone());
        let hub = TestHub::new(state);
        let captured = Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured_sink = captured.clone();
        let sink: BotCommandSink = Arc::new(move |cmd| {
            captured_sink.lock().unwrap().push(cmd);
            Box::pin(async { Ok(()) })
        });
        let service = Service::with_bot_sink(
            Ctx {
                hub,
                data_dir: dir.clone(),
            },
            Options::default(),
            sink,
        );
        let reply = r#"{"memories":[{"category":"decision","text":"Use 7d rolling CPA window."}],"wiki":[{"category":"lesson","text":"Cohort SQL: Always filter refunded trials first."}]}"#;
        service
            .curator
            .learn_for_bot(&bot, &child, reply)
            .await
            .unwrap();
        let cmds = captured.lock().unwrap();
        assert_eq!(cmds.len(), 2);
        assert!(matches!(
            &cmds[0],
            mh_protocol::agents::Command::UpsertBotMemory {
                bot,
                text,
                from_agent,
                ..
            } if bot == "bot-sol"
                && text == "Use 7d rolling CPA window."
                && from_agent.as_deref() == Some("Koda")
        ));
        assert!(matches!(
            &cmds[1],
            mh_protocol::agents::Command::UpsertBotWiki {
                bot,
                title,
                content,
                updated_by,
                ..
            } if bot == "bot-sol"
                && title == "Cohort SQL"
                && content == "Always filter refunded trials first."
                && updated_by.as_deref() == Some("Koda")
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn global_disabled_blocks_bot_review_even_when_legacy_bot_flag_is_true() {
        let dir = temp_dir("bot-global-off");
        let mut state = enabled_state();
        state.settings.chief.self_learning.enabled = false;
        let bot = Agent {
            id: "bot-sol".into(),
            name: "Sol".into(),
            folder: "sonata".into(),
            provider: "anthropic".into(),
            model: Some("claude-sonnet-4-6".into()),
            effort: None,
            task: "Growth".into(),
            status: Status::Done,
            started_at: 0,
            finished_at: None,
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: mh_protocol::agents::AgentAvatar {
                shape: "tito".into(),
                color: "#f2a18f".into(),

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
            bot: Some(mh_protocol::agents::BotConfig {
                self_learning: true,
                ..mh_protocol::agents::BotConfig::default()
            }),
        };
        let child = Agent {
            id: "koda".into(),
            name: "Koda".into(),
            parent: Some("bot-sol".into()),
            bot: None,
            ..bot.clone()
        };
        state.agents.agents.push(bot);
        state.agents.agents.push(child.clone());
        let transcript_dir = dir.join("sessions");
        std::fs::create_dir_all(&transcript_dir).unwrap();
        std::fs::write(
            transcript_dir.join("koda.jsonl"),
            "{\"role\":\"assistant\",\"text\":\"Fixed query.\"}\n",
        )
        .unwrap();

        let hub = TestHub::new(state);
        let mut events = hub.subscribe();
        let captured = Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured_sink = captured.clone();
        let sink: BotCommandSink = Arc::new(move |cmd| {
            captured_sink.lock().unwrap().push(cmd);
            Box::pin(async { Ok(()) })
        });
        let service = Service::with_bot_sink(
            Ctx {
                hub,
                data_dir: dir.clone(),
            },
            Options::default(),
            sink,
        );
        service.curator.clone().review(child).await;
        assert!(captured.lock().unwrap().is_empty());
        assert!(events.try_recv().is_err());

        // Restart recovery clears stale active_tasks without spawning a review while global is OFF.
        let mut restart_state = enabled_state();
        restart_state.settings.chief.self_learning.enabled = false;
        restart_state.learning.active_tasks.push("koda".into());
        let restart_hub = TestHub::new(restart_state);
        let mut restart_events = restart_hub.subscribe();
        let restart_service = Service::with_options(
            Ctx {
                hub: restart_hub,
                data_dir: dir.clone(),
            },
            Options::default(),
        );
        restart_service.start().await.unwrap();
        let first_ev = restart_events.try_recv().unwrap();
        assert!(matches!(
            &first_ev.1,
            AnyEvent::Learning(Event::ReviewFinished { agent }) if agent == "koda"
        ));
        settle_tasks().await;
        assert!(restart_events.try_recv().is_err());
        restart_service.stop().await;

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn make_bot(id: &str, name: &str, status: Status, messages: Vec<AgentMessage>) -> Agent {
        Agent {
            id: id.into(),
            name: name.into(),
            folder: "sonata".into(),
            provider: "anthropic".into(),
            model: Some("claude-sonnet-4-6".into()),
            effort: None,
            task: "Growth".into(),
            status,
            started_at: 0,
            finished_at: None,
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: mh_protocol::agents::AgentAvatar {
                shape: "flower".into(),
                color: "#b494f0".into(),

                expression: None,
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            archived: false,
            recovered: false,
            messages,
            total_messages: 0,
            has_more_messages: false,
            tool_count: 0,
            thinking_count: 0,
            activity_rev: 0,
            bot: Some(mh_protocol::agents::BotConfig {
                role: "Growth analyst".into(),
                self_learning: true,
                ..mh_protocol::agents::BotConfig::default()
            }),
        }
    }

    fn bot_msg(id: &str, sender: AgentMessageSender, text: &str, at: i64) -> AgentMessage {
        AgentMessage {
            id: id.to_owned(),
            sender,
            text: text.to_owned(),
            at,
            attachments: Vec::new(),
            error: None,
            scheduled_run: None,

            agent_completion: None,
            reply_to: None,
        }
    }

    fn start_watch_with_bots(
        curator: &Arc<Curator>,
        hub: &Arc<TestHub>,
    ) -> (
        mpsc::UnboundedReceiver<(AgentId, Vec<String>)>,
        tokio::task::JoinHandle<()>,
    ) {
        let (tx, rx) = mpsc::unbounded_channel();
        let state = hub.snapshot();
        {
            let mut guard = curator
                .bot_cursors
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            for bot in state.agents.bots() {
                let loaded = curator.load_bot_cursor(&bot.id, &bot.messages);
                guard.insert(
                    bot.id.clone(),
                    CursorState {
                        cursor: loaded,
                        epoch: 0,
                    },
                );
            }
        }
        let settled = state
            .agents
            .agents
            .iter()
            .filter(|a| !a.is_bot() && finished(a))
            .map(|a| a.id.clone())
            .collect();
        let events = hub.subscribe();
        let enabled = state.settings.chief.self_learning.enabled;
        let chat_busy = state.chat.chief_busy;
        let chat_runner = |_epoch: u64, messages: Vec<Message>| {
            Box::pin(async move { ChatOutcome::Completed(cursor_from_messages(&messages)) })
                as BoxFuture<'static, ChatOutcome>
        };
        let bot_runner = move |bot_id: AgentId, _epoch: u64, messages: Vec<AgentMessage>| {
            let tx = tx.clone();
            Box::pin(async move {
                let ids = messages.iter().map(|m| m.id.clone()).collect();
                let next = cursor_from_bot_messages(&messages);
                let _ = tx.send((bot_id, ids));
                ChatOutcome::Completed(next)
            }) as BoxFuture<'static, ChatOutcome>
        };
        let handle = tokio::spawn(curator.clone().watch(
            events,
            settled,
            enabled,
            chat_busy,
            chat_runner,
            bot_runner,
        ));
        (rx, handle)
    }

    #[tokio::test(start_paused = true)]
    async fn bot_chat_triggers_on_message_threshold_and_persists_per_bot_cursor() {
        let dir = temp_dir("bot-threshold");
        let mut state = enabled_state();
        state
            .agents
            .agents
            .push(make_bot("bot-sol", "Sol", Status::Done, Vec::new()));
        state
            .agents
            .agents
            .push(make_bot("bot-vera", "Vera", Status::Done, Vec::new()));
        let hub = TestHub::new(state);
        let service = Service::with_chat_config(
            Ctx {
                hub: hub.clone(),
                data_dir: dir.clone(),
            },
            Options::default(),
            ChatConfig {
                message_threshold: 4,
                idle_timeout: DEFAULT_CHAT_IDLE_TIMEOUT,
            },
        );
        let (mut reviews, handle) = start_watch_with_bots(&service.curator, &hub);
        settle_tasks().await;

        for i in 1..=3 {
            let sender = if i % 2 == 1 {
                AgentMessageSender::Owner
            } else {
                AgentMessageSender::Agent
            };
            hub.emit(AnyEvent::Agents(AgentEvent::AgentMessageUpserted {
                agent: "bot-sol".into(),
                message: Box::new(bot_msg(
                    &format!("s{i}"),
                    sender,
                    &format!("msg {i}"),
                    i * 10,
                )),
            }));
            settle_tasks().await;
        }
        assert!(reviews.try_recv().is_err());

        hub.emit(AnyEvent::Agents(AgentEvent::AgentMessageUpserted {
            agent: "bot-sol".into(),
            message: Box::new(bot_msg("s4", AgentMessageSender::Agent, "msg 4", 40)),
        }));
        let (bot_id, ids) = reviews.recv().await.unwrap();
        assert_eq!(bot_id, "bot-sol");
        assert_eq!(ids, ["s1", "s2", "s3", "s4"]);
        settle_tasks().await;

        // Per-bot cursor persisted on disk; Vera remains untouched.
        let saved: ChatCursor = serde_json::from_str(
            &std::fs::read_to_string(service.curator.bot_cursor_path("bot-sol")).unwrap(),
        )
        .unwrap();
        assert_eq!(saved.last_id.as_deref(), Some("s4"));
        assert!(!service.curator.bot_cursor_path("bot-vera").exists());

        // Subsequent messages only review new segment.
        for i in 5..=8 {
            let sender = if i % 2 == 1 {
                AgentMessageSender::Owner
            } else {
                AgentMessageSender::Agent
            };
            hub.emit(AnyEvent::Agents(AgentEvent::AgentMessageUpserted {
                agent: "bot-sol".into(),
                message: Box::new(bot_msg(
                    &format!("s{i}"),
                    sender,
                    &format!("msg {i}"),
                    i * 10,
                )),
            }));
            settle_tasks().await;
        }
        let (bot_id, ids) = reviews.recv().await.unwrap();
        assert_eq!(bot_id, "bot-sol");
        assert_eq!(ids, ["s5", "s6", "s7", "s8"]);

        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(start_paused = true)]
    async fn bot_chat_triggers_after_idle_debounce_only_when_bot_is_settled() {
        let dir = temp_dir("bot-idle");
        let mut state = enabled_state();
        state
            .agents
            .agents
            .push(make_bot("bot-sol", "Sol", Status::Done, Vec::new()));
        let hub = TestHub::new(state);
        let service = Service::with_chat_config(
            Ctx {
                hub: hub.clone(),
                data_dir: dir.clone(),
            },
            Options::default(),
            ChatConfig::default(),
        );
        let (mut reviews, handle) = start_watch_with_bots(&service.curator, &hub);
        settle_tasks().await;

        // Owner-only message never triggers idle review.
        hub.emit(AnyEvent::Agents(AgentEvent::AgentMessageUpserted {
            agent: "bot-sol".into(),
            message: Box::new(bot_msg("m1", AgentMessageSender::Owner, "hola", 10)),
        }));
        settle_tasks().await;
        tokio::time::advance(DEFAULT_CHAT_IDLE_TIMEOUT + Duration::from_secs(60)).await;
        settle_tasks().await;
        assert!(reviews.try_recv().is_err());

        // While bot is Running, idle timer must NOT fire.
        hub.emit(AnyEvent::Agents(AgentEvent::AgentProgress {
            id: "bot-sol".into(),
            status: Status::Running,
            progress: None,
            output: String::new(),
        }));
        hub.emit(AnyEvent::Agents(AgentEvent::AgentMessageUpserted {
            agent: "bot-sol".into(),
            message: Box::new(bot_msg("m2", AgentMessageSender::Agent, "Thinking", 20)),
        }));
        settle_tasks().await;
        tokio::time::advance(DEFAULT_CHAT_IDLE_TIMEOUT + Duration::from_secs(60)).await;
        settle_tasks().await;
        assert!(reviews.try_recv().is_err());

        // Once bot settles (Done), idle countdown begins and fires after timeout.
        hub.emit(AnyEvent::Agents(AgentEvent::AgentTextAppended {
            agent: "bot-sol".into(),
            id: "m2".into(),
            text: ", done.".into(),
        }));
        hub.emit(AnyEvent::Agents(AgentEvent::AgentProgress {
            id: "bot-sol".into(),
            status: Status::Done,
            progress: None,
            output: String::new(),
        }));
        settle_tasks().await;
        tokio::time::advance(DEFAULT_CHAT_IDLE_TIMEOUT - Duration::from_secs(30)).await;
        settle_tasks().await;
        assert!(reviews.try_recv().is_err());

        tokio::time::advance(Duration::from_secs(35)).await;
        let (bot_id, ids) = reviews.recv().await.unwrap();
        assert_eq!(bot_id, "bot-sol");
        assert_eq!(ids, ["m1", "m2"]);

        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(start_paused = true)]
    async fn bot_chat_first_boot_seeds_existing_history_and_toggle_skips_backlog() {
        let dir = temp_dir("bot-seed-toggle");
        let mut state = enabled_state();
        state.agents.agents.push(make_bot(
            "bot-sol",
            "Sol",
            Status::Done,
            vec![
                bot_msg("h1", AgentMessageSender::Owner, "old question", 10),
                bot_msg("h2", AgentMessageSender::Agent, "old answer", 20),
            ],
        ));
        let hub = TestHub::new(state);
        let service = Service::with_chat_config(
            Ctx {
                hub: hub.clone(),
                data_dir: dir.clone(),
            },
            Options::default(),
            ChatConfig {
                message_threshold: 2,
                idle_timeout: DEFAULT_CHAT_IDLE_TIMEOUT,
            },
        );
        let (mut reviews, handle) = start_watch_with_bots(&service.curator, &hub);
        settle_tasks().await;

        // Seeded history is NOT re-reviewed on startup.
        assert!(service.curator.bot_cursor_path("bot-sol").is_file());
        tokio::time::advance(DEFAULT_CHAT_IDLE_TIMEOUT + Duration::from_secs(60)).await;
        settle_tasks().await;
        assert!(reviews.try_recv().is_err());

        // Disable global learning; new messages arrive while disabled.
        let mut chief = hub.snapshot().settings.chief;
        chief.self_learning.enabled = false;
        hub.emit(AnyEvent::Settings(SettingsEvent::Chief(chief.clone())));
        settle_tasks().await;
        hub.emit(AnyEvent::Agents(AgentEvent::AgentMessageUpserted {
            agent: "bot-sol".into(),
            message: Box::new(bot_msg("off1", AgentMessageSender::Owner, "while off", 30)),
        }));
        hub.emit(AnyEvent::Agents(AgentEvent::AgentMessageUpserted {
            agent: "bot-sol".into(),
            message: Box::new(bot_msg("off2", AgentMessageSender::Agent, "reply off", 40)),
        }));
        settle_tasks().await;
        assert!(reviews.try_recv().is_err());

        // Re-enable global learning; backlog while disabled is skipped.
        chief.self_learning.enabled = true;
        hub.emit(AnyEvent::Settings(SettingsEvent::Chief(chief)));
        settle_tasks().await;
        tokio::time::advance(DEFAULT_CHAT_IDLE_TIMEOUT + Duration::from_secs(60)).await;
        settle_tasks().await;
        assert!(reviews.try_recv().is_err());

        // New exchange after re-enable IS reviewed.
        hub.emit(AnyEvent::Agents(AgentEvent::AgentMessageUpserted {
            agent: "bot-sol".into(),
            message: Box::new(bot_msg("on1", AgentMessageSender::Owner, "after on", 50)),
        }));
        hub.emit(AnyEvent::Agents(AgentEvent::AgentMessageUpserted {
            agent: "bot-sol".into(),
            message: Box::new(bot_msg("on2", AgentMessageSender::Agent, "noted", 60)),
        }));
        let (bot_id, ids) = reviews.recv().await.unwrap();
        assert_eq!(bot_id, "bot-sol");
        assert_eq!(ids, ["on1", "on2"]);

        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn bot_chat_conversation_sink_saves_memory_without_from_agent_and_wiki_by_bot() {
        let dir = temp_dir("bot-chat-sink");
        let mut state = enabled_state();
        let bot = make_bot("bot-sol", "Sol", Status::Done, Vec::new());
        state.agents.agents.push(bot.clone());
        let hub = TestHub::new(state);
        let captured = Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured_sink = captured.clone();
        let sink: BotCommandSink = Arc::new(move |cmd| {
            captured_sink.lock().unwrap().push(cmd);
            Box::pin(async { Ok(()) })
        });
        let service = Service::with_bot_sink(
            Ctx {
                hub,
                data_dir: dir.clone(),
            },
            Options::default(),
            sink,
        );
        let reply = r#"{"memories":[{"category":"decision","text":"Always report retention in cohorts."}],"wiki":[{"category":"lesson","text":"North Star: Weekly active subscribers."}]}"#;
        service
            .curator
            .learn_for_bot_source(&bot, None, &bot_chat_task_id(&bot.id), reply)
            .await
            .unwrap();
        let cmds = captured.lock().unwrap();
        assert_eq!(cmds.len(), 2);
        assert!(matches!(
            &cmds[0],
            mh_protocol::agents::Command::UpsertBotMemory {
                bot,
                text,
                source: Some(mh_protocol::agents::MemorySource::Bot),
                from_agent: None,
                ..
            } if bot == "bot-sol" && text == "Always report retention in cohorts."
        ));
        assert!(matches!(
            &cmds[1],
            mh_protocol::agents::Command::UpsertBotWiki {
                bot,
                title,
                content,
                updated_by,
                ..
            } if bot == "bot-sol"
                && title == "North Star"
                && content == "Weekly active subscribers."
                && updated_by.as_deref() == Some("Sol")
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn deployed_agent_review_for_bot_is_gated_by_global_learning_setting() {
        let dir = temp_dir("bot-global-gate");
        let mut state = enabled_state();
        state.settings.chief.self_learning.enabled = false;
        let bot = make_bot("bot-sol", "Sol", Status::Done, Vec::new());
        let mut child = bot.clone();
        child.id = "koda".into();
        child.name = "Koda".into();
        child.parent = Some("bot-sol".into());
        child.bot = None;
        state.agents.agents.push(bot);
        state.agents.agents.push(child.clone());
        let hub = TestHub::new(state);
        let service = Service::new(Ctx {
            hub: hub.clone(),
            data_dir: dir.clone(),
        });

        // With global self_learning disabled, review returns immediately without emitting ReviewStarted.
        service.curator.clone().review(child).await;
        assert!(hub.snapshot().learning.active_tasks.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(start_paused = true)]
    async fn removing_bot_cleans_up_cursor_file_and_ignores_inflight_commit() {
        let dir = temp_dir("bot-remove-cursor");
        let mut state = enabled_state();
        state.agents.agents.push(make_bot(
            "bot-sol",
            "Sol",
            Status::Done,
            vec![bot_msg("h1", AgentMessageSender::Owner, "old", 10)],
        ));
        let hub = TestHub::new(state);
        let service = Service::with_chat_config(
            Ctx {
                hub: hub.clone(),
                data_dir: dir.clone(),
            },
            Options::default(),
            ChatConfig {
                message_threshold: 2,
                idle_timeout: DEFAULT_CHAT_IDLE_TIMEOUT,
            },
        );
        let (started_tx, mut started_rx) = mpsc::unbounded_channel();
        let release = Arc::new(tokio::sync::Notify::new());
        let release_job = release.clone();
        {
            let loaded = service
                .curator
                .load_bot_cursor("bot-sol", &hub.snapshot().agents.agents[0].messages);
            service.curator.bot_cursors.lock().unwrap().insert(
                "bot-sol".into(),
                CursorState {
                    cursor: loaded,
                    epoch: 0,
                },
            );
        }
        assert!(service.curator.bot_cursor_path("bot-sol").is_file());

        let events = hub.subscribe();
        let chat_runner = |_epoch: u64, messages: Vec<Message>| {
            Box::pin(async move { ChatOutcome::Completed(cursor_from_messages(&messages)) })
                as BoxFuture<'static, ChatOutcome>
        };
        let bot_runner = move |bot_id: AgentId, _epoch: u64, messages: Vec<AgentMessage>| {
            let started_tx = started_tx.clone();
            let release_job = release_job.clone();
            Box::pin(async move {
                let next = cursor_from_bot_messages(&messages);
                let _ = started_tx.send(bot_id);
                release_job.notified().await;
                ChatOutcome::Completed(next)
            }) as BoxFuture<'static, ChatOutcome>
        };
        let handle = tokio::spawn(service.curator.clone().watch(
            events,
            HashSet::new(),
            true,
            false,
            chat_runner,
            bot_runner,
        ));
        settle_tasks().await;

        hub.emit(AnyEvent::Agents(AgentEvent::AgentMessageUpserted {
            agent: "bot-sol".into(),
            message: Box::new(bot_msg("m1", AgentMessageSender::Owner, "one", 20)),
        }));
        hub.emit(AnyEvent::Agents(AgentEvent::AgentMessageUpserted {
            agent: "bot-sol".into(),
            message: Box::new(bot_msg("m2", AgentMessageSender::Agent, "two", 30)),
        }));
        assert_eq!(started_rx.recv().await.unwrap(), "bot-sol");

        // Remove the bot while review is in-flight; cursor file must be deleted and stay deleted.
        hub.emit(AnyEvent::Agents(AgentEvent::AgentRemoved {
            id: "bot-sol".into(),
        }));
        settle_tasks().await;
        assert!(!service.curator.bot_cursor_path("bot-sol").exists());

        release.notify_one();
        settle_tasks().await;
        assert!(!service.curator.bot_cursor_path("bot-sol").exists());

        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
