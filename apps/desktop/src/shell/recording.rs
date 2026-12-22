use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use mh_protocol::Command as Workspace;
use mh_protocol::chat::Command;
use rune::{AudioInputConfig, AudioInputError, AudioInputStream, El, Tx, el, row, text};

use super::composer::{self, COMPOSER};
use super::texts;
use super::time::elapsed;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{Button, ButtonKind, ButtonSize, body_2_medium, body_2_regular, icons};

const SAMPLE_RATE: u32 = 16_000;
const MAX_SECS: u64 = 300;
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

type Opened = Result<AudioInputStream, AudioInputError>;

enum Source {
    Scene,
    Opening(Receiver<Opened>),
    Live(AudioInputStream),
    Stopped,
}

pub struct Recording {
    samples: Samples,
    source: Source,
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
    pub fn still(seconds: usize) -> Self {
        let samples = (0..seconds * SAMPLE_RATE as usize)
            .map(|i| PATTERN[i / BAR_SAMPLES % PATTERN.len()] / 24.0)
            .collect();
        Self {
            samples: Arc::new(Mutex::new(samples)),
            source: Source::Scene,
        }
    }

    fn captured(&self) -> MutexGuard<'_, Vec<f32>> {
        self.samples.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn seconds(&self) -> u64 {
        self.captured().len() as u64 / u64::from(SAMPLE_RATE)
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

    fn stop(&mut self) {
        if let Source::Live(stream) = std::mem::replace(&mut self.source, Source::Stopped) {
            stream.stop();
        }
    }

    fn finish(mut self) -> (Vec<f32>, u32) {
        self.stop();
        let samples = std::mem::take(&mut *self.captured());
        let duration = samples.len() as u64 * 1000 / u64::from(SAMPLE_RATE);
        (samples, duration as u32)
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
    Some(Recording {
        samples: Arc::new(Mutex::new(samples)),
        source: Source::Stopped,
    })
}

pub fn start(s: &mut AppState, tx: &mut Tx) {
    start_with(s, tx, |config, opened| {
        thread::spawn(move || opened.send(AudioInputStream::open(config)).ok());
    });
}

pub fn start_with(
    s: &mut AppState,
    tx: &mut Tx,
    open: impl FnOnce(AudioInputConfig, Sender<Opened>),
) {
    let samples = Samples::default();
    let (opened, opening) = channel();
    open(config(&samples), opened);
    s.shell.picker = None;
    s.shell.recording = Some(Recording {
        samples,
        source: Source::Opening(opening),
    });
    tx.focus_when_shown("rec-send", false);
    tx.wake_after(FRAME);
}

pub fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    let Some(recording) = &mut s.shell.recording else {
        if s.shell.composer.text.is_empty() {
            s.shell.recording = s.shell.returned_audio.pop();
        }
        return s.shell.recording.is_some();
    };
    let notice = match &recording.source {
        Source::Scene | Source::Stopped => return false,
        Source::Opening(opening) => match opening.try_recv() {
            Err(TryRecvError::Empty) => None,
            Ok(Ok(stream)) => {
                recording.source = Source::Live(stream);
                None
            }
            Ok(Err(_)) | Err(TryRecvError::Disconnected) => Some(texts::NO_MICROPHONE),
        },
        Source::Live(stream) if !stream.is_running() => Some(texts::MICROPHONE_LOST),
        Source::Live(_) if recording.seconds() >= MAX_SECS => Some(texts::RECORDING_FULL),
        Source::Live(_) => None,
    };
    let Some(notice) = notice else {
        tx.wake_after(FRAME);
        return true;
    };
    recording.stop();
    if recording.captured().is_empty() {
        s.shell.recording = None;
        tx.focus_when_shown(COMPOSER, false);
    }
    s.notify(notice.get(s.lang()), tx);
    true
}

fn cancel(s: &mut AppState, tx: &mut Tx) {
    if let Some(recording) = s.shell.recording.take() {
        recording.finish();
    }
    tx.focus_when_shown(COMPOSER, false);
}

fn send(s: &mut AppState, tx: &mut Tx) {
    if !composer::can_send(s, tx) {
        return;
    }
    let Some(recording) = s.shell.recording.take() else {
        return;
    };
    let (samples, duration_ms) = recording.finish();
    if samples.is_empty() {
        s.notify(texts::NO_AUDIO.get(s.lang()), tx);
    } else {
        let reply_to = composer::take_reply(s);
        s.client.send(Workspace::Chat(Command::SendAudio {
            mime: "audio/wav".into(),
            data_b64: STANDARD.encode(wav(&samples, SAMPLE_RATE)),
            duration_ms,
            reply_to,
        }));
        tx.scroll_to_bottom("chat-scroll");
    }
    tx.focus_when_shown(COMPOSER, false);
}

pub fn strip(t: &Tokens, recording: &Recording) -> El {
    let levels = recording.levels();
    let title = match recording.source {
        Source::Stopped => texts::VOICE,
        _ => texts::RECORDING,
    }
    .get(t.lang);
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
            Some(level) => ((level * 24.0).clamp(2.0, 24.0), t.red.alpha(0.82)),
            None => (PATTERN[index % PATTERN.len()], t.muted.alpha(0.38)),
        };
        wave = wave.child(el().size(2.0, height).radius(1.0).fill(color));
    }
    row()
        .key("rec-strip")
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
                .fill(t.red)
                .outline(3.0, 0.0, t.red.alpha(0.14))
                .a11y_hidden(),
        )
        .child(
            text(elapsed(recording.seconds()))
                .key("rec-time")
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
    row()
        .w_full()
        .h(36.0)
        .pl(6.0)
        .center_y()
        .justify_between()
        .child(
            text(texts::SENT_AS_AUDIO.get(t.lang))
                .font(body_2_regular())
                .color(t.board.text_secondary),
        )
        .child(
            row()
                .gap(6.0)
                .child(
                    Button::new("rec-cancel", texts::CANCEL.get(t.lang))
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Small)
                        .build(t)
                        .on_press(cancel),
                )
                .child(
                    Button::new("rec-send", texts::SEND_AUDIO.get(t.lang))
                        .size(ButtonSize::Small)
                        .leading_icon(&icons::SEND)
                        .build(t)
                        .on_press(send),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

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
