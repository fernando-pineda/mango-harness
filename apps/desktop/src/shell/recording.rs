use std::cell::OnceCell;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use mh_i18n::Text;
use mh_protocol::Command as Workspace;
use mh_protocol::agents::Command as AgentCommand;
use mh_protocol::chat::Command;
use mh_protocol::{AgentId, GroupId};
use rune::{AudioInputConfig, AudioInputError, AudioInputStream, Color, El, Tx, el, row, text};

use super::composer::{self, COMPOSER};
use super::group_chat::{GROUP_COMPOSER, GROUP_SCROLL};
use super::texts;
use super::time::elapsed;
use crate::app::AppState;
use crate::panel::drawer::COMPOSER_KEY as AGENT_COMPOSER;
use crate::theme::Tokens;
use crate::ui::{Button, ButtonKind, ButtonSize, body_2_medium, body_2_regular, icons};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum RecordingTarget {
    #[default]
    Chief,
    Agent(AgentId),
    Group(GroupId),
}

impl RecordingTarget {
    fn focus_key(&self) -> &'static str {
        match self {
            Self::Chief => COMPOSER,
            Self::Agent(_) => AGENT_COMPOSER,
            Self::Group(_) => GROUP_COMPOSER,
        }
    }
}

pub const MIME: &str = "audio/wav";
const SAMPLE_RATE: u32 = 16_000;
const MAX_SECS: u64 = 300;
const LATE_SECS: f64 = 10.0;
const WAV_HEADER: usize = 44;
const BARS: usize = 100;
const BAR_SAMPLES: usize = SAMPLE_RATE as usize * 2 / 15;
const FRAME: Duration = Duration::from_millis(66);
const PATTERN: [f32; 48] = [
    4.0, 7.0, 12.0, 8.0, 15.0, 6.0, 11.0, 19.0, 13.0, 8.0, 5.0, 12.0, 17.0, 9.0, 6.0, 14.0, 21.0,
    11.0, 7.0, 10.0, 16.0, 8.0, 5.0, 13.0, 18.0, 10.0, 6.0, 9.0, 15.0, 12.0, 7.0, 19.0, 10.0, 5.0,
    14.0, 8.0, 11.0, 17.0, 9.0, 6.0, 10.0, 13.0, 7.0, 9.0, 15.0, 8.0, 5.0, 9.0,
];

type Samples = Arc<Mutex<Vec<f32>>>;

pub type Opened = Result<AudioInputStream, AudioInputError>;

enum Source {
    Scene,
    Opening(Receiver<Opened>),
    Live(AudioInputStream),
    Stopped,
}

pub struct Recording {
    samples: Samples,
    source: Source,
    ends_at: f64,
    encoded: OnceCell<Arc<str>>,
}

fn config(samples: &Samples) -> AudioInputConfig {
    let sink = Arc::clone(samples);
    AudioInputConfig::default()
        .sample_rate(SAMPLE_RATE)
        .channels(1)
        .on_samples(move |chunk| {
            sink.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend_from_slice(chunk);
        })
}

impl Recording {
    fn new(samples: Samples, source: Source) -> Self {
        Self {
            samples,
            source,
            ends_at: f64::INFINITY,
            encoded: OnceCell::new(),
        }
    }

    pub fn open(tx: &Tx, open: impl FnOnce(AudioInputConfig, Sender<Opened>)) -> Self {
        let samples = Samples::default();
        let (opened, opening) = channel();
        open(config(&samples), opened);
        let mut recording = Self::new(samples, Source::Opening(opening));
        recording.ends_at = tx.clock() + MAX_SECS as f64 + LATE_SECS;
        recording
    }

    pub fn still(seconds: usize) -> Self {
        let samples = (0..seconds * SAMPLE_RATE as usize)
            .map(|i| PATTERN[i / BAR_SAMPLES % PATTERN.len()] / 24.0)
            .collect();
        Self::new(Arc::new(Mutex::new(samples)), Source::Scene)
    }

    pub fn is_live(&self) -> bool {
        matches!(self.source, Source::Opening(_) | Source::Live(_))
    }

    pub fn is_stopped(&self) -> bool {
        matches!(self.source, Source::Stopped)
    }

    pub fn is_empty(&self) -> bool {
        self.captured().is_empty()
    }

    fn captured(&self) -> MutexGuard<'_, Vec<f32>> {
        self.samples.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn seconds(&self) -> u64 {
        self.captured().len() as u64 / u64::from(SAMPLE_RATE)
    }

    fn duration_ms(&self) -> u32 {
        (self.captured().len() as u64 * 1000 / u64::from(SAMPLE_RATE)) as u32
    }

    pub fn encoded(&self) -> Arc<str> {
        let encode = || STANDARD.encode(wav(&self.captured(), SAMPLE_RATE)).into();
        self.encoded.get_or_init(encode).clone()
    }

    fn levels(&self) -> Vec<f32> {
        let samples = self.captured();
        let bars = samples.len() / BAR_SAMPLES;
        let first = bars.saturating_sub(BARS);
        samples[first * BAR_SAMPLES..bars * BAR_SAMPLES]
            .as_chunks::<BAR_SAMPLES>()
            .0
            .iter()
            .map(|c| c.iter().fold(0.0, |peak: f32, v| peak.max(v.abs())))
            .collect()
    }

    pub fn follow(&mut self, tx: &mut Tx) -> Option<Text> {
        let is_late = tx.clock() >= self.ends_at;
        let notice = match &self.source {
            Source::Scene | Source::Stopped => return None,
            Source::Opening(_) if is_late => Some(texts::NO_MICROPHONE),
            Source::Opening(opening) => match opening.try_recv() {
                Err(TryRecvError::Empty) => None,
                Ok(Ok(stream)) => {
                    self.source = Source::Live(stream);
                    None
                }
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => Some(texts::NO_MICROPHONE),
            },
            Source::Live(stream) if !stream.is_running() => Some(texts::MICROPHONE_LOST),
            Source::Live(_) if is_late && self.is_empty() => Some(texts::NO_AUDIO),
            Source::Live(_) if is_late || self.seconds() >= MAX_SECS => Some(texts::RECORDING_FULL),
            Source::Live(_) => None,
        };
        if notice.is_some() {
            self.stop();
        } else {
            tx.wake_after(FRAME);
        }
        notice
    }

    pub fn stop(&mut self) {
        if let Source::Live(stream) = std::mem::replace(&mut self.source, Source::Stopped) {
            let samples = std::mem::take(&mut *self.captured());
            self.samples = Arc::new(Mutex::new(samples));
            thread::spawn(move || stream.stop());
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(WAV_HEADER + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

pub fn returned(data_b64: &str) -> Option<Recording> {
    let bytes = STANDARD.decode(data_b64).ok()?;
    let samples = bytes
        .get(WAV_HEADER..)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| f32::from(i16::from_le_bytes(*pair)) / f32::from(i16::MAX))
        .collect();
    let samples = Arc::new(Mutex::new(samples));
    Some(Recording::new(samples, Source::Stopped))
}

pub fn microphone(config: AudioInputConfig, opened: Sender<Opened>) {
    thread::spawn(move || opened.send(AudioInputStream::open(config)).ok());
}

pub fn start(s: &mut AppState, tx: &mut Tx) {
    start_for(RecordingTarget::Chief, s, tx);
}

pub fn start_for(target: RecordingTarget, s: &mut AppState, tx: &mut Tx) {
    start_with_target(target, s, tx, microphone);
}

pub fn start_with(
    s: &mut AppState,
    tx: &mut Tx,
    open: impl FnOnce(AudioInputConfig, Sender<Opened>),
) {
    start_with_target(RecordingTarget::Chief, s, tx, open);
}

pub fn start_with_target(
    target: RecordingTarget,
    s: &mut AppState,
    tx: &mut Tx,
    open: impl FnOnce(AudioInputConfig, Sender<Opened>),
) {
    s.shell.picker = None;
    s.shell.recording_target = target;
    s.shell.recording = Some(Recording::open(tx, open));
    tx.focus_when_shown("rec-send", false);
    tx.wake_after(FRAME);
}

pub fn active_for<'a>(s: &'a AppState, target: &RecordingTarget) -> Option<&'a Recording> {
    (s.shell.recording_target == *target)
        .then_some(s.shell.recording.as_ref())
        .flatten()
}

fn is_target_visible(s: &AppState, target: &RecordingTarget) -> bool {
    match target {
        RecordingTarget::Chief => true,
        RecordingTarget::Agent(id) => {
            matches!(&s.nav.drawer, Some(crate::app::Drawer::Inspector(open)) if open == id)
                || (s.nav.panel_open
                    && s.panel.bots.tab == crate::panel::bots::PanelTab::Bots
                    && s.panel.bots.bot_tab == crate::panel::bots::BotViewTab::Chat
                    && matches!(
                        &s.panel.bots.joined,
                        Some(crate::panel::bots::JoinedSelection::Bot(open)) if open == id
                    ))
        }
        RecordingTarget::Group(gid) => {
            s.nav.panel_open
                && s.panel.bots.tab == crate::panel::bots::PanelTab::Bots
                && s.panel.bots.group_tab == crate::panel::bots::BotGroupViewTab::Chat
                && matches!(
                    &s.panel.bots.joined,
                    Some(crate::panel::bots::JoinedSelection::BotGroup(open)) if open == gid
                )
        }
    }
}

pub fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    let Some(recording) = &mut s.shell.recording else {
        if let Some(pos) = s.shell.returned_audio.iter().rposition(|(target, _)| {
            is_target_visible(s, target)
                && match target {
                    RecordingTarget::Chief => s.shell.composer.text.is_empty(),
                    RecordingTarget::Agent(id) => s.panel.agent_composer(id).text.is_empty(),
                    RecordingTarget::Group(id) => s.shell.group_composer(id).text.is_empty(),
                }
        }) {
            let (target, rec) = s.shell.returned_audio.remove(pos);
            s.shell.recording_target = target;
            s.shell.recording = Some(rec);
        }
        return s.shell.recording.is_some();
    };
    if !recording.is_live() {
        return false;
    }
    if let Some(notice) = recording.follow(tx) {
        if recording.is_empty() {
            let focus_key = s.shell.recording_target.focus_key();
            s.shell.recording = None;
            tx.focus_when_shown(focus_key, false);
        }
        s.notify(notice.get(s.lang()), tx);
    }
    true
}

fn cancel(s: &mut AppState, tx: &mut Tx) {
    let focus_key = s.shell.recording_target.focus_key();
    s.shell.recording = None;
    tx.focus_when_shown(focus_key, false);
}

fn send(s: &mut AppState, tx: &mut Tx) {
    if !composer::can_send(s, tx) {
        return;
    }
    let Some(mut recording) = s.shell.recording.take() else {
        return;
    };
    let target = s.shell.recording_target.clone();
    recording.stop();
    if recording.is_empty() {
        s.notify(texts::NO_AUDIO.get(s.lang()), tx);
    } else {
        let data_b64 = recording.encoded().to_string();
        match &target {
            RecordingTarget::Chief => {
                let reply_to = composer::take_reply(s);
                s.client.send(Workspace::Chat(Command::SendAudio {
                    mime: MIME.into(),
                    data_b64,
                    duration_ms: recording.duration_ms(),
                    reply_to,
                }));
                tx.scroll_to_bottom("chat-scroll");
            }
            RecordingTarget::Agent(agent) => {
                let reply_to = crate::panel::drawer::take_agent_reply(s, agent);
                s.client
                    .send(Workspace::Agents(AgentCommand::RequestChangesAudio {
                        agent: agent.clone(),
                        gate: None,
                        mime: MIME.into(),
                        data_b64,
                        reply_to,
                    }));
                tx.scroll_to_bottom("drawer-body");
            }
            RecordingTarget::Group(group) => {
                let reply_to = super::group_chat::take_group_reply(s, group);
                s.client
                    .send(Workspace::Agents(AgentCommand::SendGroupAudio {
                        group: group.clone(),
                        mime: MIME.into(),
                        data_b64,
                        reply_to,
                    }));
                tx.scroll_to_bottom(GROUP_SCROLL);
            }
        }
    }
    tx.focus_when_shown(target.focus_key(), false);
}

pub fn title(recording: &Recording) -> Text {
    if recording.is_stopped() {
        texts::VOICE
    } else {
        texts::RECORDING
    }
}

pub fn strip(t: &Tokens, recording: &Recording) -> El {
    track(t, "rec", recording, title(recording), t.red)
}

pub fn track(t: &Tokens, key: &str, recording: &Recording, title: Text, ink: Color) -> El {
    let levels = recording.levels();
    let title = title.get(t.lang);
    let mut wave = row()
        .max_w(448.0)
        .grow(1.0)
        .min_w(0.0)
        .h(24.0)
        .ml(3.0)
        .center_y()
        .gap(2.5)
        .clip_x()
        .a11y_hidden();
    for index in 0..BARS {
        let (height, color) = match levels.get(index) {
            Some(level) => ((level * 24.0).clamp(2.0, 24.0), ink.alpha(0.82)),
            None => (PATTERN[index % PATTERN.len()], t.muted.alpha(0.38)),
        };
        wave = wave.child(el().size(2.0, height).radius(1.0).fill(color));
    }
    row()
        .key(format!("{key}-strip"))
        .role("status")
        .label(title)
        .w_full()
        .h(24.0)
        .px(6.0)
        .center_y()
        .gap(9.0)
        .child(
            el().size(7.0, 7.0)
                .radius(3.5)
                .fill(ink)
                .outline(3.0, 0.0, ink.alpha(0.14))
                .a11y_hidden(),
        )
        .child(
            text(elapsed(recording.seconds()))
                .key(format!("{key}-time"))
                .font(body_2_medium().mono())
                .color(t.board.text_primary),
        )
        .child(
            text(title)
                .font(body_2_regular())
                .color(t.board.text_secondary),
        )
        .child(wave)
}

pub fn footer(t: &Tokens) -> El {
    let cancelling = Button::new("rec-cancel", texts::CANCEL.get(t.lang))
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Small)
        .build(t)
        .on_press(cancel);
    let sending = Button::new("rec-send", texts::SEND_AUDIO.get(t.lang))
        .size(ButtonSize::Small)
        .leading_icon(&icons::SEND)
        .build(t)
        .on_press(send);
    let hint = texts::SENT_AS_AUDIO.get(t.lang);
    controls(hint, t.board.text_secondary, [cancelling, sending])
}

pub fn controls(hint: &str, ink: Color, actions: [El; 2]) -> El {
    row()
        .w_full()
        .min_h(36.0)
        .pl(6.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .child(text(hint).font(body_2_regular()).color(ink).shrink().wrap())
        .child(row().gap(6.0).children(actions))
}

#[cfg(test)]
mod tests {
    use mh_i18n::Lang;
    use rune::{Env, Runtime};

    use super::*;

    #[test]
    fn a_microphone_that_gives_nothing_ends_after_its_time() {
        let mut waiting = None;
        let silent = |config, opened: Sender<Opened>| {
            let (stream, _) = AudioInputStream::open_synthetic(config).unwrap();
            opened.send(Ok(stream)).unwrap();
        };
        let mut rt = Runtime::new((), |(), _| el(), (10.0, 10.0), Env::new(true, 1.0));
        let mut recordings = Vec::new();
        rt.update(|(), tx| {
            recordings.push(Recording::open(tx, |_, opened| waiting = Some(opened)));
            recordings.push(Recording::open(tx, silent));
        });
        for (seconds, notices) in [
            (0.0, [None, None]),
            (300.0, [None, None]),
            (10.0, [Some(texts::NO_MICROPHONE), Some(texts::NO_AUDIO)]),
        ] {
            rt.frame(seconds);
            rt.update(|(), tx| {
                let told = recordings.iter_mut().map(|it| it.follow(tx));
                let told: Vec<_> = told.map(|it| it.map(|text| text.get(Lang::En))).collect();
                assert_eq!(told, notices.map(|it| it.map(|text| text.get(Lang::En))));
            });
        }
        assert!(!recordings.iter().any(Recording::is_live));
    }

    #[test]
    fn wav_has_a_valid_header_and_clamped_samples() {
        let bytes = wav(&[0.0, 2.0, -0.5], SAMPLE_RATE);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..16], b"WAVEfmt ");
        assert_eq!(bytes[4..8], 42u32.to_le_bytes());
        assert_eq!(bytes[24..28], SAMPLE_RATE.to_le_bytes());
        assert_eq!(bytes[40..44], 6u32.to_le_bytes());
        assert_eq!(bytes[46..48], i16::MAX.to_le_bytes());
        assert_eq!(bytes.len(), 50);
    }

    #[test]
    fn levels_keep_the_latest_bars() {
        assert_eq!(Recording::still(4).levels().len(), 30);
        assert_eq!(Recording::still(60).levels().len(), BARS);
    }
}
