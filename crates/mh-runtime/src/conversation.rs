use std::path::PathBuf;
use std::sync::Arc;

use mh_protocol::chat::Attachment;
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, watch};
use tokio::time::{Instant, sleep_until};

use crate::acp::{Connection, Response};
use crate::attachments;
use crate::context::{self, Line, Speaker};
use crate::error::{Early, ProviderError, because};
use crate::host::{Host, Kept, Pass};
use crate::rules::Permissions;
use crate::session::{End, Session, Setup, SidecarConfig, Step, Wish, stopped, text_block};
use crate::sidecar;
use crate::thread::{Thread, TurnProgress};

const CONTINUE: &str = "Continue.";
const CUT: &str = "The subagents and commands you had left working in the background were stopped before they ended, so their work is not finished. Check what they left before you count on it.";
const MAX_FAILURES: usize = 40;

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
        chief_msg_id: Option<String>,
    ) {
        if let Some(progress) = self.thread.record.in_flight_turn.as_mut() {
            progress.heard_ids = heard_ids;
            progress.reply_group = reply_group;
            progress.streaming_msg_id = streaming_msg_id;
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
        let result = self.run(asked, notice, stop, steer, news, on).await;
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
        self.thread.record.in_flight =
            matches!(&result, Ok(turn) if matches!(turn.end, End::Open | End::Steered));
        self.thread.record.in_flight_turn = None;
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
                Step::ToolFailed { text } if heard.failures.len() < MAX_FAILURES => {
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
        }
        record.system = Some(need.system.clone());
        record.sidecar_seq = session.last_seq();
        record.in_flight_turn = None;
        self.thread.save().map_err(stored)?;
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

    pub(crate) fn effort(&self) -> Option<String> {
        self.live
            .as_ref()
            .and_then(|live| live.session.effort.clone())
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

    pub(crate) async fn rest(&mut self) {
        let live = self.live.as_ref();
        if live.is_some_and(|live| live.session.keeps_commands()) {
            let limit = self.idle_since + self.host.options.background_timeout;
            if self.wakes_before(limit).await {
                return;
            }
            self.live = None;
        } else if live.is_some_and(|live| live.kept.is_some()) {
            let limit = self.idle_since + self.host.options.follow_up_wait;
            if self.wakes_before(limit).await {
                return;
            }
            if !self.at_work() {
                self.tell_kept_commands();
            }
        }
        let stop = self.idle_since + self.host.options.idle_stop;
        let compact = self.idle_since + self.host.options.compact_after;
        if stop < compact {
            if self.wakes_before(stop).await {
                return;
            }
            self.live = None;
        }
        if self.wakes_before(compact).await {
            return;
        }
        self.compact_idle();
        if self.wakes_before(stop).await {
            return;
        }
        self.live = None;
        std::future::pending().await
    }

    async fn wakes_before(&mut self, until: Instant) -> bool {
        if let Some(live) = &mut self.live {
            tokio::select! {
                () = sleep_until(until) => return false,
                woke = live.session.wakes() => {
                    if woke {
                        self.idle_since = Instant::now();
                        self.thread.record.background &= live.session.keeps_commands();
                        if let Err(error) = self.thread.save() {
                            tracing::error!(%error, key = self.key, "cannot store what goes on");
                        }
                        return true;
                    }
                    self.live = None;
                }
            }
        }
        sleep_until(until).await;
        false
    }
}
