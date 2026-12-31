use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use mh_protocol::chat::{Attachment, ChiefActivity};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, watch};
use tokio::time::{Instant, sleep_until};

use crate::acp::{Connection, Response};
use crate::attachments;
use crate::context::{self, Line, Speaker};
use crate::error::{Early, ProviderError, because};
use crate::host::{Host, Kept, Pass};
use crate::opencode;
use crate::rules::Permissions;
use crate::session::{
    End, Session, Setup, SidecarConfig, Step, SubagentState, WakeEvent, Wish, stopped, text_block,
};
use crate::sidecar;
use crate::thread::{Thread, TurnProgress};

const CONTINUE: &str = "Continue.";
const CUT: &str = "The subagents and commands you had left working in the background were stopped before they ended, so their work is not finished. Check what they left before you count on it.";
const MAX_FAILURES: usize = 40;
const OPENCODE_SEEN_CAP: usize = 128;

pub(crate) struct ResolvedChild {
    pub id: String,
    pub title: Option<String>,
    pub state: SubagentState,
    pub activity: Option<ChiefActivity>,
    pub time_created: i64,
    pub observed_since_ms: i64,
}

pub(crate) struct OpencodeSync {
    pub completed_turns: Vec<opencode::CompletedTurn>,
    pub live_turn_active: bool,
    pub live_activity: Option<ChiefActivity>,
    pub children: Vec<ResolvedChild>,
}

pub(crate) enum RestEvent {
    Woke,
    Subagent {
        id: String,
        title: Option<String>,
        state: SubagentState,
    },
    SubagentActivity {
        id: String,
        activity: ChiefActivity,
    },
    Opencode(OpencodeSync),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Need {
    pub provider: String,
    pub model: String,
    pub effort: String,
    pub cwd: PathBuf,
    pub system: String,
}

pub(crate) enum Reattached {
    None,
    Idle,
    Background,
    InFlight {
        prompt: Option<(u64, Response)>,
        progress: Box<TurnProgress>,
    },
}

#[derive(Clone)]
pub(crate) enum Input {
    Say {
        id: String,
        speaker: Speaker,
        text: String,
        attachments: Vec<Attachment>,
    },
    Continue,
}

pub(crate) struct Turn {
    pub end: End,
    pub text: String,
}

#[derive(Default)]
struct Heard {
    failures: Vec<String>,
    words: String,
    shared: bool,
    acted: bool,
    reply: String,
    last: usize,
    fresh: bool,
    closing: String,
}

impl Heard {
    fn is_answer(&self, end: &Result<End, ProviderError>) -> bool {
        let words = self.words.trim();
        match end {
            Ok(End::Done | End::Open | End::Steered) => true,
            _ if self.shared => false,
            Err(ProviderError::EndedEarly(Early::Refused) | ProviderError::SignIn) => false,
            Err(ProviderError::Refused { message, .. }) => !message.contains(words),
            _ => !words.is_empty(),
        }
    }

    fn store(&mut self, thread: &mut Thread) -> std::io::Result<()> {
        let line = |speaker, text| Line {
            id: String::new(),
            speaker,
            text,
        };
        for text in self.failures.drain(..) {
            thread.push(line(Speaker::Failure, text))?;
        }
        let reply = std::mem::take(&mut self.reply);
        let last = std::mem::take(&mut self.last);
        if !reply.trim().is_empty() {
            reply[last..].clone_into(&mut self.closing);
            thread.push(line(Speaker::Agent, reply))?;
        }
        thread.record.delivered = thread.lines.len();
        thread.save()
    }
}

fn put_down(thread: &mut Thread) {
    thread.record.in_flight = false;
    if let Err(error) = thread.save() {
        tracing::error!(%error, "cannot store a stopped turn");
    }
}

struct Live {
    _pass: Pass,
    session: Session,
    need: Need,
    kept: Option<Kept>,
}

pub(crate) struct Conversation {
    host: Arc<Host>,
    key: String,
    pub thread: Thread,
    live: Option<Live>,
    idle_since: Instant,
    compacted_this_idle: bool,
    opencode_next_poll: Option<Instant>,
    opencode_stamp: Option<opencode::DbStamp>,
    opencode_live_active: bool,
    opencode_live_activity: Option<ChiefActivity>,
    opencode_children: HashMap<String, (SubagentState, Option<String>, Option<ChiefActivity>)>,
}

fn stored(error: std::io::Error) -> ProviderError {
    because(ProviderError::NotSaved)(error)
}

impl Conversation {
    pub(crate) fn open(host: Arc<Host>, key: &str) -> std::io::Result<Self> {
        let thread = Thread::open(&host.ctx.data_dir, key)?;
        Ok(Self {
            host,
            key: key.to_owned(),
            thread,
            live: None,
            idle_since: Instant::now(),
            compacted_this_idle: false,
            opencode_next_poll: None,
            opencode_stamp: None,
            opencode_live_active: false,
            opencode_live_activity: None,
            opencode_children: HashMap::new(),
        })
    }

    pub(crate) fn is_opencode(&self) -> bool {
        opencode::is_opencode_provider(&self.thread.record.provider)
            && self.thread.record.session.is_some()
    }

    pub(crate) fn active_subagent_ids(&self) -> HashSet<String> {
        let mut ids = self
            .live
            .as_ref()
            .map(|live| live.session.active_subagent_ids())
            .unwrap_or_default();
        for (id, (state, _, _)) in &self.opencode_children {
            if *state == SubagentState::Running {
                ids.insert(id.clone());
            }
        }
        ids
    }

    pub(crate) fn has_background_subagents(&self) -> bool {
        self.live
            .as_ref()
            .is_some_and(|live| live.session.has_background_subagents())
            || self
                .opencode_children
                .values()
                .any(|(state, _, _)| *state == SubagentState::Running)
    }

    fn sync_opencode_aliases(&mut self) -> bool {
        let Some(live) = &self.live else {
            return false;
        };
        let mut changed = false;
        for (child_session_id, target_id) in live.session.subagent_aliases() {
            let prev = self
                .thread
                .record
                .opencode_child_aliases
                .get(child_session_id);
            if prev != Some(target_id) {
                self.thread
                    .record
                    .opencode_child_aliases
                    .insert(child_session_id.clone(), target_id.clone());
                changed = true;
            }
        }
        changed
    }

    fn record_opencode_seen(&mut self, ids: &[String]) {
        for id in ids {
            if id.is_empty()
                || self
                    .thread
                    .record
                    .opencode_seen_ids
                    .iter()
                    .any(|seen| seen == id)
            {
                continue;
            }
            self.thread.record.opencode_seen_ids.push(id.clone());
        }
        if self.thread.record.opencode_seen_ids.len() > OPENCODE_SEEN_CAP {
            let extra = self.thread.record.opencode_seen_ids.len() - OPENCODE_SEEN_CAP;
            self.thread.record.opencode_seen_ids.drain(..extra);
        }
    }

    async fn has_active_opencode_automation(&self) -> bool {
        if !self.is_opencode() {
            return false;
        }
        let Some(session_id) = self.thread.record.session.clone() else {
            return false;
        };
        let Some(db) = opencode::resolve_db_path(&self.host.options) else {
            return false;
        };
        tokio::task::spawn_blocking(move || opencode::has_active_automation(&db, &session_id))
            .await
            .unwrap_or(false)
    }

    async fn poll_opencode_once(&mut self) -> Option<OpencodeSync> {
        if !self.is_opencode() {
            return None;
        }
        let session_id = self.thread.record.session.clone()?;
        let db = opencode::resolve_db_path(&self.host.options)?;
        let stamp = opencode::db_stamp(&db)?;
        if self.opencode_stamp.as_ref() == Some(&stamp) {
            return None;
        }
        self.opencode_stamp = Some(stamp);
        self.sync_opencode_aliases();

        let existing_seq = self.thread.record.opencode_last_seq;
        let seen_set: HashSet<String> = self
            .thread
            .record
            .opencode_seen_ids
            .iter()
            .cloned()
            .collect();
        let db_for_io = db.clone();
        let session_for_io = session_id.clone();
        let (last_seq, initialized_baseline, poll) = tokio::task::spawn_blocking(move || {
            let (seq, initialized) = match existing_seq {
                Some(seq) => (seq, false),
                None => (opencode::baseline_seq(&db_for_io, &session_for_io)?, true),
            };
            let poll = opencode::poll_session(&db_for_io, &session_for_io, seq, &seen_set)?;
            Some((seq, initialized, poll))
        })
        .await
        .ok()??;

        let mut dirty_thread = false;
        if initialized_baseline {
            self.thread.record.opencode_last_seq = Some(last_seq);
            dirty_thread = true;
        }
        if self.thread.record.opencode_observed_since_ms.is_none() {
            self.thread.record.opencode_observed_since_ms = Some(crate::now_ms() as i64);
            dirty_thread = true;
        }
        let observed_since_ms = self.thread.record.opencode_observed_since_ms.unwrap_or(0);
        if poll.advance_seq > last_seq {
            self.thread.record.opencode_last_seq = Some(poll.advance_seq);
            dirty_thread = true;
        }

        let mut new_seen = Vec::new();
        for turn in &poll.completed_turns {
            new_seen.extend(turn.assistant_ids.iter().cloned());
            if !turn.text.trim().is_empty() {
                if let Err(error) = self.thread.push(Line {
                    id: String::new(),
                    speaker: Speaker::Agent,
                    text: turn.text.clone(),
                }) {
                    tracing::error!(%error, key = self.key, "cannot append OpenCode turn to transcript");
                } else {
                    self.thread.record.delivered = self.thread.lines.len();
                    dirty_thread = true;
                }
            }
        }
        if !new_seen.is_empty() {
            self.record_opencode_seen(&new_seen);
            if let Some(live) = &mut self.live {
                live.session.mark_db_delivered(&new_seen);
            }
            dirty_thread = true;
        }
        if dirty_thread && let Err(error) = self.thread.save() {
            tracing::error!(%error, key = self.key, "cannot persist OpenCode poll watermark");
        }

        let mut changed_children = Vec::new();
        for child in poll.children {
            let resolved_id = self
                .thread
                .record
                .opencode_child_aliases
                .get(&child.session_id)
                .cloned()
                .unwrap_or_else(|| child.session_id.clone());
            if matches!(child.state, SubagentState::Done | SubagentState::Failed)
                && let Some(live) = &mut self.live
            {
                live.session.mark_subagent_finished(&child.session_id);
            }
            let entry = (child.state, child.title.clone(), child.activity.clone());
            let prev = self.opencode_children.get(&resolved_id);
            if prev != Some(&entry) {
                self.opencode_children.insert(resolved_id.clone(), entry);
                changed_children.push(ResolvedChild {
                    id: resolved_id,
                    title: child.title,
                    state: child.state,
                    activity: child.activity,
                    time_created: child.time_created,
                    observed_since_ms,
                });
            }
        }

        let live_changed = poll.live_turn_active != self.opencode_live_active
            || poll.live_activity != self.opencode_live_activity;
        self.opencode_live_active = poll.live_turn_active;
        self.opencode_live_activity = poll.live_activity.clone();

        if poll.completed_turns.is_empty() && changed_children.is_empty() && !live_changed {
            return None;
        }

        self.idle_since = Instant::now();
        self.compacted_this_idle = false;
        Some(OpencodeSync {
            completed_turns: poll.completed_turns,
            live_turn_active: poll.live_turn_active,
            live_activity: poll.live_activity,
            children: changed_children,
        })
    }

    pub(crate) fn interrupted(&self) -> bool {
        self.thread.record.in_flight
    }

    pub(crate) fn rewind(&mut self, dropped: &[String]) -> Result<(), ProviderError> {
        self.live = None;
        let _ = sidecar::kill_sidecar_by_key(&self.host.ctx.data_dir, &self.key);
        self.thread.rewind(dropped).map_err(stored)
    }

    pub(crate) fn at_work(&self) -> bool {
        self.live
            .as_ref()
            .is_some_and(|live| live.session.at_work())
    }

    pub(crate) fn halt(&mut self) {
        self.live = None;
        let _ = sidecar::kill_sidecar_by_key(&self.host.ctx.data_dir, &self.key);
        self.thread.record.in_flight_turn = None;
        put_down(&mut self.thread);
    }

    pub(crate) async fn try_reattach(&mut self) -> Reattached {
        let meta_path = sidecar::meta_path(&self.host.ctx.data_dir, &self.key);
        if !meta_path.is_file() {
            return Reattached::None;
        }
        let last_seq = self.thread.record.sidecar_seq;
        let expected_prompt_id = self
            .thread
            .record
            .in_flight_turn
            .as_ref()
            .and_then(|p| p.prompt_id);
        let Ok(attached) = Connection::attach(
            &meta_path,
            last_seq,
            expected_prompt_id,
            self.host.detaching_flag(),
        )
        .await
        else {
            return Reattached::None;
        };
        if attached.overflowed {
            tracing::warn!(
                key = self.key,
                last_seq,
                tail_seq = attached.tail_seq,
                "sidecar ring buffer overflowed while detached; some intermediate events were dropped"
            );
        }
        if !attached.alive && attached.in_flight_prompt.is_none() && attached.tail_seq <= last_seq {
            let _ = sidecar::kill_sidecar(&meta_path);
            return Reattached::None;
        }
        let Some(reattached) = Session::reattach(attached, last_seq) else {
            let _ = sidecar::kill_sidecar(&meta_path);
            return Reattached::None;
        };
        let Ok(need) = serde_json::from_value::<Need>(reattached.need) else {
            let _ = sidecar::kill_sidecar(&meta_path);
            return Reattached::None;
        };
        let Ok(pass) = self.host.pass(&self.key) else {
            let _ = sidecar::kill_sidecar(&meta_path);
            return Reattached::None;
        };
        self.live = Some(Live {
            _pass: pass,
            session: reattached.session,
            need,
            kept: None,
        });
        self.tell_kept_commands();
        self.idle_since = Instant::now();
        if let Some(progress) = self.thread.record.in_flight_turn.clone() {
            return Reattached::InFlight {
                prompt: reattached.in_flight_prompt,
                progress: Box::new(progress),
            };
        }
        if let Some(prompt) = reattached.in_flight_prompt {
            return Reattached::InFlight {
                prompt: Some(prompt),
                progress: Box::new(TurnProgress::default()),
            };
        }
        if self.at_work() {
            Reattached::Background
        } else {
            Reattached::Idle
        }
    }

    pub(crate) async fn detach(&mut self) {
        if let Some(live) = self.live.take() {
            let need = serde_json::to_value(&live.need).unwrap_or(serde_json::Value::Null);
            let seq = live.session.detach(need).await;
            self.thread.record.sidecar_seq = seq;
            if let Err(error) = self.thread.save() {
                tracing::error!(%error, key = self.key, "cannot store detached session sequence");
            }
        }
    }

    pub(crate) fn record_detach_meta(
        &mut self,
        heard_ids: Vec<String>,
        reply_group: Option<String>,
        streaming_msg_id: Option<String>,
        last_streamed_msg_id: Option<String>,
        chief_msg_id: Option<String>,
    ) {
        if let Some(progress) = self.thread.record.in_flight_turn.as_mut() {
            progress.heard_ids = heard_ids;
            progress.reply_group = reply_group;
            progress.streaming_msg_id = streaming_msg_id;
            progress.last_streamed_msg_id = last_streamed_msg_id;
            progress.chief_msg_id = chief_msg_id;
            if let Err(error) = self.thread.save() {
                tracing::error!(%error, key = self.key, "cannot store detach UI metadata");
            }
        }
    }

    pub(crate) async fn turn(
        &mut self,
        asked: Option<(Need, Input)>,
        notice: Option<&str>,
        stop: &mut watch::Receiver<u64>,
        steer: Option<&mut watch::Receiver<u64>>,
        news: &Notify,
        on: &mut (dyn FnMut(Step<'_>) + Send),
    ) -> Result<Turn, ProviderError> {
        let had_session = self.thread.record.session.is_some();
        let retry_asked_full = asked.clone();
        let had_attachments = matches!(
            asked.as_ref().map(|(_, i)| i),
            Some(Input::Say { attachments, .. }) if !attachments.is_empty()
        );
        let mut steer = steer;
        let result = self
            .run(asked, notice, stop, steer.as_deref_mut(), news, on)
            .await;
        if matches!(&result, Ok(turn) if matches!(turn.end, End::Detached { .. })) {
            return result;
        }
        let result = match result {
            Err(ref error)
                if (had_session || had_attachments)
                    && is_context_or_payload_limit_error(error)
                    && !self.host.detach_signal().is_cancelled()
                    && !stop.has_changed().unwrap_or(false) =>
            {
                let strip_attachments = !had_session || is_payload_attachment_limit_error(error);
                let retry_asked = retry_asked_full.map(|(need, input)| {
                    if !strip_attachments {
                        return (need, input);
                    }
                    let stripped = match input {
                        Input::Say {
                            id, speaker, text, ..
                        } => Input::Say {
                            id,
                            speaker,
                            text,
                            attachments: Vec::new(),
                        },
                        Input::Continue => Input::Continue,
                    };
                    (need, stripped)
                });
                tracing::warn!(
                    key = self.key,
                    %error,
                    strip_attachments,
                    "provider hit context or payload size limit; compacting session and retrying once"
                );
                self.live = None;
                let keep_last = usize::from(matches!(
                    retry_asked.as_ref().map(|(_, i)| i),
                    Some(Input::Say { .. })
                ));
                let upto = self.thread.lines.len().saturating_sub(keep_last);
                if let Err(compact_err) = self
                    .thread
                    .compact_upto(upto, "Conversation compacted after context limit")
                {
                    tracing::error!(%compact_err, key = self.key, "cannot store compaction");
                    result
                } else {
                    self.run(retry_asked, notice, stop, steer, news, on).await
                }
            }
            other => other,
        };
        if matches!(&result, Ok(turn) if matches!(turn.end, End::Detached { .. })) {
            return result;
        }
        self.finalize_turn(result)
    }

    pub(crate) async fn resume_turn(
        &mut self,
        prompt: Option<(u64, Response)>,
        progress: TurnProgress,
        stop: &mut watch::Receiver<u64>,
        steer: Option<&mut watch::Receiver<u64>>,
        news: &Notify,
        on: &mut (dyn FnMut(Step<'_>) + Send),
    ) -> Result<Turn, ProviderError> {
        let heard = Heard {
            failures: progress.failures,
            words: progress.words,
            shared: progress.shared,
            acted: progress.acted,
            reply: progress.reply,
            last: progress.last,
            fresh: progress.fresh,
            closing: progress.closing,
        };
        let result = self
            .finish_inner(
                prompt,
                heard,
                progress.message,
                progress.rejected,
                stop,
                steer,
                news,
                on,
            )
            .await;
        if matches!(&result, Ok(turn) if matches!(turn.end, End::Detached { .. })) {
            return result;
        }
        self.finalize_turn(result)
    }

    fn finalize_turn(
        &mut self,
        result: Result<Turn, ProviderError>,
    ) -> Result<Turn, ProviderError> {
        self.idle_since = Instant::now();
        self.compacted_this_idle = false;
        self.opencode_live_active = false;
        self.opencode_live_activity = None;
        self.opencode_stamp = None;
        self.opencode_next_poll = None;
        self.opencode_children.clear();
        self.thread.record.in_flight =
            matches!(&result, Ok(turn) if matches!(turn.end, End::Open | End::Steered));
        self.thread.record.in_flight_turn = None;
        self.sync_opencode_aliases();
        let seen_ids = self
            .live
            .as_mut()
            .map(|live| live.session.take_seen_message_ids())
            .unwrap_or_default();
        if !seen_ids.is_empty() {
            self.record_opencode_seen(&seen_ids);
        }
        if self.is_opencode()
            && let Some(session_id) = self.thread.record.session.clone()
            && let Some(db) = opencode::resolve_db_path(&self.host.options)
        {
            let current = self.thread.record.opencode_last_seq.unwrap_or(0);
            let reply_text = result.as_ref().ok().map(|turn| turn.text.as_str());
            if let Some(advanced) =
                opencode::advance_after_acp_turn(&db, &session_id, current, &seen_ids, reply_text)
            {
                self.thread.record.opencode_last_seq = Some(advanced);
            }
        }
        if let Some(live) = &self.live {
            self.thread.record.sidecar_seq = live.session.last_seq();
            let need = serde_json::to_value(&live.need).unwrap_or(serde_json::Value::Null);
            live.session.sync_meta(need);
        }
        let saved = self.thread.save().map_err(stored);
        if saved.is_err() || !matches!(&result, Ok(turn) if turn.end != End::Cancelled) {
            self.live = None;
        }
        self.tell_kept_commands();
        saved.and(result)
    }

    fn tell_kept_commands(&mut self) {
        let Some(live) = &mut self.live else {
            return;
        };
        if live.session.keeps_commands() {
            live.kept
                .get_or_insert_with(|| self.host.keep_a_command(&self.key));
        } else {
            live.kept = None;
        }
    }

    async fn run(
        &mut self,
        asked: Option<(Need, Input)>,
        notice: Option<&str>,
        stop: &mut watch::Receiver<u64>,
        steer: Option<&mut watch::Receiver<u64>>,
        news: &Notify,
        on: &mut (dyn FnMut(Step<'_>) + Send),
    ) -> Result<Turn, ProviderError> {
        if self.host.detach_signal().is_cancelled() {
            self.detach().await;
            return Ok(Turn {
                end: End::Detached {
                    prompt_pending: false,
                },
                text: String::new(),
            });
        }
        self.thread.record.in_flight = true;
        let prompt = match asked {
            None => {
                self.thread.save().map_err(stored)?;
                None
            }
            Some((need, input)) => {
                let sent = self.send(need, input, notice, stop).await?;
                if self.host.detach_signal().is_cancelled() {
                    self.detach().await;
                    return Ok(Turn {
                        end: End::Detached {
                            prompt_pending: false,
                        },
                        text: String::new(),
                    });
                }
                if sent.is_none() {
                    return Ok(Turn {
                        end: End::Cancelled,
                        text: String::new(),
                    });
                }
                sent
            }
        };
        let shared = self
            .live
            .as_ref()
            .is_some_and(|live| live.session.is_working());
        let heard = Heard {
            shared,
            ..Heard::default()
        };
        self.finish_inner(prompt, heard, None, None, stop, steer, news, on)
            .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn finish_inner(
        &mut self,
        prompt: Option<(u64, Response)>,
        mut heard: Heard,
        mut message: Option<String>,
        mut rejected: Option<String>,
        stop: &mut watch::Receiver<u64>,
        steer: Option<&mut watch::Receiver<u64>>,
        news: &Notify,
        on: &mut (dyn FnMut(Step<'_>) + Send),
    ) -> Result<Turn, ProviderError> {
        let (prompt_id, prompt_rx) = match prompt {
            Some((id, rx)) => (Some(id), Some(rx)),
            None => (None, None),
        };
        let detach = self.host.detach_signal();
        let Some(live) = self.live.as_mut() else {
            return Err(ProviderError::Stopped);
        };
        let thread = &mut self.thread;
        let mut kept = Ok(());
        let mut observe = |step: Step<'_>| {
            let acts = matches!(
                step,
                Step::Tool { .. } | Step::Plan { .. } | Step::Rejected { .. } | Step::Answered
            );
            if acts && !heard.shared && !std::mem::replace(&mut heard.acted, true) {
                on(Step::Acted);
            }
            match &step {
                Step::Rejected { tool } => rejected = Some(tool.clone()),
                Step::Tool { .. } => {
                    rejected = None;
                    heard.fresh = true;
                }
                Step::Text {
                    message: id,
                    text,
                    notice,
                } => {
                    rejected = None;
                    if !notice {
                        heard.words.push_str(text);
                    }
                    let changed = message.as_deref() != *id;
                    if changed && !heard.reply.is_empty() {
                        heard.reply.push_str("\n\n");
                        on(Step::Text {
                            message: *id,
                            text: "\n\n",
                            notice: *notice,
                        });
                    }
                    message = id.map(str::to_owned);
                    heard.fresh |= changed;
                    if heard.fresh && !text.trim().is_empty() {
                        heard.fresh = false;
                        heard.last = heard.reply.len();
                    }
                    heard.reply.push_str(text);
                }
                Step::ToolFailed { text, .. } if heard.failures.len() < MAX_FAILURES => {
                    heard.failures.push(text.clone());
                }
                Step::Background(alive) => {
                    if *alive {
                        live.kept
                            .get_or_insert_with(|| self.host.keep_a_command(&self.key));
                    }
                    thread.record.background = *alive;
                    if let Err(error) = thread.save() {
                        kept = Err(error);
                    }
                }
                Step::Answered => {
                    if let Err(error) = heard.store(thread) {
                        kept = Err(error);
                    }
                    on(Step::Said(&heard.closing));
                    return;
                }
                Step::Stopping => put_down(thread),
                _ => {}
            }
            on(step);
        };
        let options = &self.host.options;
        let end = live
            .session
            .finish(prompt_rx, options, stop, steer, &detach, news, &mut observe)
            .await;
        if let Ok(End::Detached { prompt_pending }) = end {
            let progress = TurnProgress {
                prompt_id: prompt_id.filter(|_| prompt_pending),
                failures: heard.failures,
                words: heard.words,
                shared: heard.shared,
                acted: heard.acted,
                reply: heard.reply,
                last: heard.last,
                fresh: heard.fresh,
                closing: heard.closing,
                message,
                rejected,
                heard_ids: Vec::new(),
                reply_group: None,
                streaming_msg_id: None,
                last_streamed_msg_id: None,
                chief_msg_id: None,
            };
            let seq = if let Some(live) = self.live.take() {
                let need = serde_json::to_value(&live.need).unwrap_or(serde_json::Value::Null);
                live.session.detach(need).await
            } else {
                self.thread.record.sidecar_seq
            };
            self.thread.record.in_flight = true;
            self.thread.record.sidecar_seq = seq;
            self.thread.record.in_flight_turn = Some(progress);
            if let Err(error) = self.thread.save() {
                tracing::error!(%error, key = self.key, "cannot store detached turn progress");
            }
            return Ok(Turn {
                end: End::Detached { prompt_pending },
                text: String::new(),
            });
        }
        if !heard.acted && heard.is_answer(&end) {
            on(Step::Acted);
        }
        let (compacted, usage) = (live.session.compacted, live.session.context);
        let kept_commands = live.session.keeps_commands();
        kept.and_then(|()| heard.store(&mut self.thread))
            .map_err(stored)?;
        let end = match (end, rejected) {
            (Ok(End::Done) | Err(ProviderError::EndedEarly(_)), Some(tool)) => {
                return Err(ProviderError::Rejected(tool));
            }
            (end, _) => end?,
        };
        if !matches!(end, End::Open | End::Steered) && !kept_commands {
            self.compact_if_full(compacted, usage)?;
        }
        Ok(Turn {
            end,
            text: heard.closing,
        })
    }

    pub(crate) fn keep(&mut self, input: Input) -> Result<(), ProviderError> {
        let Input::Say {
            id, speaker, text, ..
        } = input
        else {
            return Ok(());
        };
        let thread = &mut self.thread;
        if thread.lines.last().is_some_and(|line| line.id == id) {
            thread.record.delivered = thread.record.delivered.min(thread.lines.len() - 1);
            return Ok(());
        }
        thread.push(Line { id, speaker, text }).map_err(stored)
    }

    async fn send(
        &mut self,
        need: Need,
        input: Input,
        notice: Option<&str>,
        stop: &mut watch::Receiver<u64>,
    ) -> Result<Option<(u64, Response)>, ProviderError> {
        let attached = match &input {
            Input::Say { attachments, .. } => attachments.clone(),
            Input::Continue => Vec::new(),
        };
        self.keep(input)?;
        self.thread.save().map_err(stored)?;

        let known_system = self.thread.record.system.clone();
        let detach = self.host.detach_signal();
        let opened = tokio::select! {
            biased;
            () = detach.cancelled() => return Ok(None),
            () = stopped(stop) => return Ok(None),
            opened = self.ensure(&need) => opened?,
        };
        if detach.is_cancelled() || stop.has_changed().unwrap_or(false) {
            return Ok(None);
        }
        let Some(live) = self.live.as_mut() else {
            return Err(ProviderError::Stopped);
        };
        let delivered = self.thread.record.delivered;
        let system = (!live.session.system_delivered
            && (delivered == 0 || known_system.as_deref() != Some(need.system.as_str())))
        .then_some(need.system.as_str());
        let count = self.thread.lines.len();
        let (said, end) = match self.thread.lines.last() {
            Some(line) if delivered < count && line.speaker.instructs() => {
                (line.text.as_str(), count - 1)
            }
            _ => (CONTINUE, count),
        };
        let cut = opened && self.thread.record.background;
        let said = match cut {
            true => format!("{CUT}\n\n{said}"),
            false => said.to_owned(),
        };
        let prompt = context::prompt(system, self.thread.unheard(end).as_deref(), &said);
        let prompt = match notice {
            Some(notice) => format!("{notice}\n\n{prompt}"),
            None => prompt,
        };
        let mut blocks = vec![text_block(&prompt)];
        if live.session.image {
            blocks.extend(attachments::image_blocks(&self.host.ctx.data_dir, &attached).await);
        }
        let (prompt_id, response) = live.session.send(blocks)?;
        let need_val = serde_json::to_value(&live.need).unwrap_or(serde_json::Value::Null);
        live.session.sync_meta(need_val);
        self.thread.record.delivered = count;
        self.thread.record.background &= !cut;
        self.thread.record.sidecar_seq = live.session.last_seq();
        self.thread.save().map_err(stored)?;
        Ok(Some((prompt_id, response)))
    }

    async fn ensure(&mut self, need: &Need) -> Result<bool, ProviderError> {
        if let Some(live) = &self.live
            && !live.session.is_stopped()
            && (live.need == *need || live.session.at_work())
        {
            return Ok(false);
        }
        self.live = None;
        let pass = self.host.pass(&self.key)?;
        let record = &self.thread.record;
        let resume = record
            .session
            .clone()
            .filter(|_| record.provider == need.provider);
        let sidecar_bin = sidecar::binary_path(&self.host.options);
        let setup = Setup {
            launch: self
                .host
                .launch(
                    &need.provider,
                    &need.model,
                    &pass,
                    need.cwd.clone(),
                    Permissions::Allow,
                )
                .await?,
            system: &need.system,
            model: Wish::Model(&need.model),
            effort: &need.effort,
            servers: self.host.servers(&pass).await,
            resume: resume.as_deref(),
            limit: self.host.options.open_timeout,
            sidecar: sidecar_bin.as_deref().map(|binary| SidecarConfig {
                binary,
                data_dir: &self.host.ctx.data_dir,
                key: &self.key,
                host_detaching: self.host.detaching_flag(),
                watchdog: self.host.options.sidecar_watchdog,
            }),
        };
        let session = Session::open(setup).await?;
        let need_val = serde_json::to_value(need).unwrap_or(serde_json::Value::Null);
        session.sync_meta(need_val);
        let record = &mut self.thread.record;
        record.provider.clone_from(&need.provider);
        record.session = Some(session.id.clone());
        if !session.resumed {
            record.delivered = 0;
            if opencode::is_opencode_provider(&need.provider) {
                record.opencode_last_seq = Some(0);
                record.opencode_observed_since_ms = Some(0);
                record.opencode_seen_ids.clear();
                record.opencode_child_aliases.clear();
            } else {
                record.opencode_last_seq = None;
                record.opencode_observed_since_ms = None;
                record.opencode_seen_ids.clear();
                record.opencode_child_aliases.clear();
            }
        } else if opencode::is_opencode_provider(&need.provider)
            && record.opencode_last_seq.is_none()
        {
            if let Some(db) = opencode::resolve_db_path(&self.host.options)
                && let Some(baseline) = opencode::baseline_seq(&db, &session.id)
            {
                record.opencode_last_seq = Some(baseline);
            }
            if record.opencode_observed_since_ms.is_none() {
                record.opencode_observed_since_ms = Some(crate::now_ms() as i64);
            }
        }
        record.system = Some(need.system.clone());
        record.sidecar_seq = session.last_seq();
        record.in_flight_turn = None;
        self.thread.save().map_err(stored)?;
        self.opencode_stamp = None;
        self.live = Some(Live {
            _pass: pass,
            session,
            need: need.clone(),
            kept: None,
        });
        Ok(true)
    }

    pub(crate) fn provider(&self) -> &str {
        &self.thread.record.provider
    }

    pub(crate) fn model(&self) -> Option<String> {
        self.live
            .as_ref()
            .and_then(|live| live.session.model.clone())
    }

    pub(crate) fn model_key(&self) -> Option<String> {
        self.live.as_ref().and_then(|live| {
            live.session
                .model_key
                .clone()
                .or_else(|| live.session.model.clone())
        })
    }

    pub(crate) fn effort(&self) -> Option<String> {
        self.live
            .as_ref()
            .and_then(|live| live.session.effort.clone())
    }

    pub(crate) fn efforts(&self) -> Option<&[String]> {
        self.live
            .as_ref()
            .map(|live| live.session.efforts.as_slice())
    }

    pub(crate) fn effort_known(&self) -> bool {
        self.live
            .as_ref()
            .is_some_and(|live| live.session.effort_known)
    }

    fn compact_if_full(
        &mut self,
        compacted: bool,
        usage: Option<(u64, u64)>,
    ) -> Result<(), ProviderError> {
        let Some(threshold) = context::threshold(&self.host.settings()) else {
            return Ok(());
        };
        let full = usage.is_some_and(|(used, size)| context::over_threshold(used, size, threshold));
        if compacted || full {
            self.live = None;
            self.thread
                .compact("Conversation compacted")
                .map_err(stored)?;
        }
        Ok(())
    }

    fn compact_idle(&mut self) {
        let least = self.host.options.compact_min_messages;
        let messages = self.thread.messages();
        if least == 0 || messages < least || context::threshold(&self.host.settings()).is_none() {
            return;
        }
        self.live = None;
        let prefix = format!("Compacted {messages} messages after inactivity");
        if let Err(error) = self.thread.compact(&prefix) {
            tracing::error!(%error, key = self.key, "cannot store a compaction");
        }
    }

    pub(crate) async fn rest(&mut self) -> RestEvent {
        if !self.is_opencode() {
            self.opencode_next_poll = None;
        }
        loop {
            let next_poll = if self.is_opencode() {
                let target = *self.opencode_next_poll.get_or_insert_with(Instant::now);
                if Instant::now() >= target {
                    self.opencode_next_poll =
                        Some(Instant::now() + self.host.options.opencode_poll);
                    if let Some(sync) = self.poll_opencode_once().await {
                        return RestEvent::Opencode(sync);
                    }
                    self.opencode_next_poll
                } else {
                    Some(target)
                }
            } else {
                None
            };

            enum DeadlineKind {
                DropLive,
                ReleaseKept,
                Compact,
            }
            let has_bg_subagents = self.has_background_subagents();
            let deadline = if let Some(live) = &self.live {
                if live.session.keeps_commands() || has_bg_subagents {
                    Some((
                        self.idle_since + self.host.options.background_timeout,
                        DeadlineKind::DropLive,
                    ))
                } else if live.kept.is_some() {
                    Some((
                        self.idle_since + self.host.options.follow_up_wait,
                        DeadlineKind::ReleaseKept,
                    ))
                } else {
                    let stop = self.idle_since + self.host.options.idle_stop;
                    let compact = self.idle_since + self.host.options.compact_after;
                    if stop <= compact || self.compacted_this_idle {
                        Some((stop, DeadlineKind::DropLive))
                    } else {
                        Some((compact, DeadlineKind::Compact))
                    }
                }
            } else if !self.compacted_this_idle {
                Some((
                    self.idle_since + self.host.options.compact_after,
                    DeadlineKind::Compact,
                ))
            } else {
                None
            };

            if self.live.is_none() && deadline.is_none() && next_poll.is_none() {
                std::future::pending::<()>().await;
            }

            let poll_at = next_poll;
            let dead_at = deadline.as_ref().map(|(at, _)| *at);
            let live_open = self.live.is_some();

            enum Hit {
                Wake(WakeEvent),
                Poll,
                Deadline,
            }

            let hit = tokio::select! {
                biased;
                ev = async {
                    match self.live.as_mut() {
                        Some(live) => live.session.wakes_event().await,
                        None => std::future::pending().await,
                    }
                }, if live_open => Hit::Wake(ev),
                () = async {
                    match poll_at {
                        Some(at) => sleep_until(at).await,
                        None => std::future::pending().await,
                    }
                }, if poll_at.is_some() => Hit::Poll,
                () = async {
                    match dead_at {
                        Some(at) => sleep_until(at).await,
                        None => std::future::pending().await,
                    }
                }, if dead_at.is_some() => Hit::Deadline,
            };

            match hit {
                Hit::Wake(WakeEvent::Woke) => {
                    self.idle_since = Instant::now();
                    self.compacted_this_idle = false;
                    self.sync_opencode_aliases();
                    if let Some(live) = &self.live {
                        self.thread.record.background &= live.session.keeps_commands();
                    }
                    if let Err(error) = self.thread.save() {
                        tracing::error!(%error, key = self.key, "cannot store what goes on");
                    }
                    return RestEvent::Woke;
                }
                Hit::Wake(WakeEvent::Subagent { id, title, state }) => {
                    self.idle_since = Instant::now();
                    self.opencode_children.remove(&id);
                    if self.sync_opencode_aliases()
                        && let Err(error) = self.thread.save()
                    {
                        tracing::error!(%error, key = self.key, "cannot store OpenCode child aliases");
                    }
                    return RestEvent::Subagent { id, title, state };
                }
                Hit::Wake(WakeEvent::SubagentActivity { id, activity }) => {
                    return RestEvent::SubagentActivity { id, activity };
                }
                Hit::Wake(WakeEvent::Closed) => {
                    self.live = None;
                }
                Hit::Poll => {
                    self.opencode_next_poll =
                        Some(Instant::now() + self.host.options.opencode_poll);
                    if let Some(sync) = self.poll_opencode_once().await {
                        return RestEvent::Opencode(sync);
                    }
                }
                Hit::Deadline => {
                    if let Some((_, kind)) = deadline {
                        match kind {
                            DeadlineKind::DropLive => self.live = None,
                            DeadlineKind::ReleaseKept => {
                                if !self.at_work() {
                                    self.tell_kept_commands();
                                }
                            }
                            DeadlineKind::Compact => {
                                self.compacted_this_idle = true;
                                if !self.opencode_live_active
                                    && !self.has_background_subagents()
                                    && !self.has_active_opencode_automation().await
                                {
                                    self.compact_idle();
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn is_context_or_payload_limit_error(error: &ProviderError) -> bool {
    let text = match error {
        ProviderError::Refused { message, .. } => message.as_str(),
        _ => return false,
    };
    let lower = text.to_ascii_lowercase();
    if lower.contains("validationexception")
        && [
            "too long",
            "too large",
            "exceed",
            "limit",
            "length",
            "token",
            "payload",
            "context",
            "size",
            "image",
        ]
        .iter()
        .any(|needle| lower.contains(needle))
    {
        return true;
    }
    [
        "prompt is too long",
        "input is too long",
        "request too large",
        "payload too large",
        "request body too large",
        "request size exceeds",
        "exceeds the maximum",
        "maximum context length",
        "context length exceeded",
        "context window",
        "too many tokens",
        "message too long",
        "image exceeds",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn is_payload_attachment_limit_error(error: &ProviderError) -> bool {
    let text = match error {
        ProviderError::Refused { message, .. } => message.as_str(),
        _ => return false,
    };
    let lower = text.to_ascii_lowercase();
    [
        "payload too large",
        "request too large",
        "request body too large",
        "request size exceeds",
        "image exceeds",
        "413 ",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
        || (lower.contains("validationexception")
            && ["image", "payload", "size"]
                .iter()
                .any(|needle| lower.contains(needle)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_and_payload_limit_errors_are_detected_for_auto_compaction() {
        for msg in [
            "Bedrock ValidationException: input is too long for requested model",
            "prompt is too long: 210450 tokens > 200000 maximum",
            "413 Payload Too Large: request body too large",
            "This model's maximum context length is 128000 tokens",
            "Space limit exceeded: Message too long",
        ] {
            let err = ProviderError::Refused {
                code: -32603,
                message: msg.into(),
            };
            assert!(is_context_or_payload_limit_error(&err), "{msg}");
        }
        for msg in [
            "rate limit exceeded, retry later",
            "Bedrock ValidationException: invalid model identifier",
        ] {
            let err = ProviderError::Refused {
                code: -32603,
                message: msg.into(),
            };
            assert!(!is_context_or_payload_limit_error(&err), "{msg}");
        }
        assert!(is_payload_attachment_limit_error(&ProviderError::Refused {
            code: -32603,
            message: "413 Payload Too Large: request body too large".into(),
        }));
        assert!(!is_payload_attachment_limit_error(
            &ProviderError::Refused {
                code: -32603,
                message: "prompt is too long: 210450 tokens > 200000 maximum".into(),
            }
        ));
    }
}
