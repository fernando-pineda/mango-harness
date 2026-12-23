use std::path::PathBuf;
use std::sync::Arc;

use mh_protocol::chat::Attachment;
use tokio::sync::{Notify, watch};
use tokio::time::{Instant, sleep_until};

use crate::acp::Response;
use crate::attachments;
use crate::context::{self, Line, Speaker};
use crate::error::{Early, ProviderError, because};
use crate::host::{Host, Kept, Pass};
use crate::rules::Permissions;
use crate::session::{End, Session, Setup, Step, Wish, stopped, text_block};
use crate::thread::Thread;

const CONTINUE: &str = "Continue.";
const CUT: &str = "The subagents and commands you had left working in the background were stopped before they ended, so their work is not finished. Check what they left before you count on it.";
const MAX_FAILURES: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Need {
    pub provider: String,
    pub model: String,
    pub effort: String,
    pub cwd: PathBuf,
    pub system: String,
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
        self.thread.rewind(dropped).map_err(stored)
    }

    pub(crate) fn at_work(&self) -> bool {
        self.live
            .as_ref()
            .is_some_and(|live| live.session.at_work())
    }

    pub(crate) fn halt(&mut self) {
        self.live = None;
        put_down(&mut self.thread);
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
        self.idle_since = Instant::now();
        self.thread.record.in_flight =
            matches!(&result, Ok(turn) if matches!(turn.end, End::Open | End::Steered));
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
        self.thread.record.in_flight = true;
        let prompt = match asked {
            None => {
                self.thread.save().map_err(stored)?;
                None
            }
            Some((need, input)) => {
                let sent = self.send(need, input, notice, stop).await?;
                if sent.is_none() {
                    return Ok(Turn {
                        end: End::Cancelled,
                        text: String::new(),
                    });
                }
                sent
            }
        };
        let Some(live) = self.live.as_mut() else {
            return Err(ProviderError::Stopped);
        };
        let thread = &mut self.thread;
        let mut heard = Heard {
            shared: live.session.is_working(),
            ..Heard::default()
        };
        let mut kept = Ok(());
        let mut message: Option<String> = None;
        let mut rejected = None;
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
            .finish(prompt, options, stop, steer, news, &mut observe)
            .await;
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
    ) -> Result<Option<Response>, ProviderError> {
        let attached = match &input {
            Input::Say { attachments, .. } => attachments.clone(),
            Input::Continue => Vec::new(),
        };
        self.keep(input)?;
        self.thread.save().map_err(stored)?;

        let known_system = self.thread.record.system.clone();
        let opened = tokio::select! {
            biased;
            () = stopped(stop) => return Ok(None),
            opened = self.ensure(&need) => opened?,
        };
        if stop.has_changed().unwrap_or(false) {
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
        let response = live.session.send(blocks)?;
        self.thread.record.delivered = count;
        self.thread.record.background &= !cut;
        self.thread.save().map_err(stored)?;
        Ok(Some(response))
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
        };
        let session = Session::open(setup).await?;
        let record = &mut self.thread.record;
        record.provider.clone_from(&need.provider);
        record.session = Some(session.id.clone());
        if !session.resumed {
            record.delivered = 0;
        }
        record.system = Some(need.system.clone());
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
