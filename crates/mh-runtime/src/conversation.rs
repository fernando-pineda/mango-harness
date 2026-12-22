use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::watch;
use tokio::time::{Instant, sleep_until};

use crate::context::{self, Line, Speaker};
use crate::error::{ProviderError, because};
use crate::host::{Host, Pass};
use crate::rules::Permissions;
use crate::session::{End, Session, Setup, Step, Wish, stopped, text_blocks};
use crate::thread::Thread;

const CONTINUE: &str = "Continue.";
const MAX_FAILURES: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Need {
    pub provider: String,
    pub model: String,
    pub cwd: PathBuf,
    pub system: String,
}

pub(crate) enum Input {
    Say {
        id: String,
        speaker: Speaker,
        text: String,
    },
    Continue,
}

pub(crate) struct Turn {
    pub end: End,
    pub text: String,
}

struct Live {
    _pass: Pass,
    session: Session,
    need: Need,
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

    pub(crate) async fn turn(
        &mut self,
        need: Need,
        input: Input,
        stop: &mut watch::Receiver<u64>,
        on: &mut (dyn FnMut(Step<'_>) + Send),
    ) -> Result<Turn, ProviderError> {
        let result = self.run(need, input, stop, on).await;
        self.idle_since = Instant::now();
        self.thread.record.in_flight = false;
        self.thread.save().map_err(stored)?;
        if !matches!(&result, Ok(turn) if turn.end == End::Done) {
            self.live = None;
        }
        result
    }

    async fn run(
        &mut self,
        need: Need,
        input: Input,
        stop: &mut watch::Receiver<u64>,
        on: &mut (dyn FnMut(Step<'_>) + Send),
    ) -> Result<Turn, ProviderError> {
        if let Input::Say { id, speaker, text } = input {
            let line = Line { id, speaker, text };
            self.thread.push(line).map_err(stored)?;
        }
        self.thread.record.in_flight = true;
        self.thread.save().map_err(stored)?;

        let known_system = self.thread.record.system.clone();
        let cancelled = Turn {
            end: End::Cancelled,
            text: String::new(),
        };
        tokio::select! {
            biased;
            () = stopped(stop) => return Ok(cancelled),
            opened = self.ensure(&need) => opened?,
        }
        if stop.has_changed().unwrap_or(false) {
            return Ok(cancelled);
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
        let prompt = context::prompt(system, self.thread.unheard(end).as_deref(), said);
        let response = live.session.send(text_blocks(&prompt))?;
        self.thread.record.delivered = count;
        self.thread.save().map_err(stored)?;

        let mut reply = String::new();
        let mut message: Option<String> = None;
        let mut failures = Vec::new();
        let mut compacted = false;
        let mut rejected = None;
        let mut observe = |step: Step<'_>| {
            match &step {
                Step::Rejected { tool } => rejected = Some(tool.clone()),
                Step::Tool { .. } => rejected = None,
                Step::Text { message: id, text } => {
                    rejected = None;
                    let changed = message.as_deref() != *id;
                    if changed && !reply.is_empty() {
                        reply.push_str("\n\n");
                        on(Step::Text {
                            message: *id,
                            text: "\n\n",
                        });
                    }
                    message = id.map(str::to_owned);
                    reply.push_str(text);
                }
                Step::ToolFailed { text } if failures.len() < MAX_FAILURES => {
                    failures.push(text.clone());
                }
                Step::Compacted => compacted = true,
                Step::Stopping => {
                    self.thread.record.in_flight = false;
                    if let Err(error) = self.thread.save() {
                        tracing::error!(%error, "cannot store a stopped turn");
                    }
                }
                _ => {}
            }
            on(step);
        };
        let end = live
            .session
            .finish(
                response,
                self.host.options.turn_idle_timeout,
                stop,
                &mut observe,
            )
            .await;
        let usage = live.session.context;
        for text in failures {
            self.say(Speaker::Failure, text)?;
        }
        if !reply.trim().is_empty() {
            self.say(Speaker::Agent, reply.clone())?;
        }
        self.thread.record.delivered = self.thread.lines.len();
        let end = match (end, rejected) {
            (Ok(End::Done) | Err(ProviderError::EndedEarly(_)), Some(tool)) => {
                return Err(ProviderError::Rejected(tool));
            }
            (end, _) => end?,
        };
        self.compact_if_full(compacted, usage)?;
        Ok(Turn { end, text: reply })
    }

    fn say(&mut self, speaker: Speaker, text: String) -> Result<(), ProviderError> {
        let line = Line {
            id: String::new(),
            speaker,
            text,
        };
        self.thread.push(line).map_err(stored)
    }

    async fn ensure(&mut self, need: &Need) -> Result<(), ProviderError> {
        if let Some(live) = &self.live
            && !live.session.is_stopped()
            && live.need == *need
        {
            return Ok(());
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
        });
        Ok(())
    }

    pub(crate) fn model(&self) -> Option<String> {
        self.live
            .as_ref()
            .and_then(|live| live.session.model.clone())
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

    pub(crate) async fn rest(&mut self) -> Infallible {
        let stop = self.idle_since + self.host.options.idle_stop;
        let compact = self.idle_since + self.host.options.compact_after;
        if stop < compact {
            self.wait(stop).await;
            self.live = None;
        }
        self.wait(compact).await;
        self.compact_idle();
        self.wait(stop).await;
        self.live = None;
        std::future::pending().await
    }

    async fn wait(&mut self, until: Instant) {
        if let Some(live) = &self.live {
            tokio::select! {
                () = sleep_until(until) => return,
                () = live.session.closed() => self.live = None,
            }
        }
        sleep_until(until).await;
    }
}
