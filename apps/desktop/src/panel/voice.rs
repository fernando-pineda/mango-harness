use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;

use mh_i18n::Text;
use mh_protocol::AgentId;
use mh_protocol::agents::Agent;
use rune::{AudioInputConfig, El, Tx};
use serde::{Deserialize, Serialize};

use super::{Draft, actions, drawer, request, texts};
use crate::app::{AppState, Drawer};
use crate::shell::recording::{self, Opened, Recording};
use crate::shell::{self, texts as words};
use crate::theme::Tokens;
use crate::ui::{Button, ButtonKind, ButtonSize, icons};

pub const SEND_KEY: &str = "request-voice-send";
pub const DROP_KEY: &str = "request-voice-drop";

const RETRY_SECS: f64 = 1.0;

type Kept = BTreeMap<AgentId, (Option<String>, Arc<str>)>;

#[derive(Serialize, Deserialize)]
struct Note {
    gate: Option<String>,
    audio: String,
}

#[derive(Default)]
pub struct VoiceFile {
    path: Option<PathBuf>,
    kept: Kept,
    retry_at: f64,
}

fn is_closed(agent: &Agent, gate: &Option<String>) -> bool {
    gate.is_some() && agent.gate_id() != *gate
}

pub fn status(s: &AppState, agent: &str) -> Option<Text> {
    let draft = s.panel.drafts.get(agent)?;
    draft.voice.as_ref()?;
    if draft.sent.is_some() {
        Some(texts::TRANSCRIBING)
    } else {
        draft.refused.as_ref().map(|_| texts::VOICE_NOT_SENT)
    }
}

pub fn is_live(s: &AppState) -> bool {
    let mut voices = s.panel.drafts.values().filter_map(|it| it.voice.as_ref());
    voices.any(Recording::is_live)
}

pub fn start(s: &mut AppState, agent: AgentId, tx: &mut Tx) {
    start_with(s, agent, tx, recording::microphone);
}

pub fn start_with(
    s: &mut AppState,
    agent: AgentId,
    tx: &mut Tx,
    open: impl FnOnce(AudioInputConfig, Sender<Opened>),
) {
    let gate = drawer::agent(s).and_then(Agent::gate_id);
    let draft = s.panel.drafts.entry(agent).or_default();
    if draft.is_blank() {
        draft.gate = gate;
    }
    draft.voice = Some(Recording::open(tx, open));
    tx.focus_when_shown(SEND_KEY, false);
}

fn discard(s: &mut AppState, agent: &str, tx: &mut Tx) {
    let draft = s.panel.drafts.get_mut(agent);
    if let Some(draft) = draft.filter(|draft| draft.sent.is_none()) {
        draft.drop_voice();
    }
    tx.focus_when_shown(request::NOTE_KEY, false);
}

pub fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    let covered = s.nav.journeys.is_some() || s.nav.settings.is_some();
    let requesting = matches!(s.nav.drawer, Some(Drawer::RequestChanges(_)));
    let shown = drawer::agent(s).filter(|_| requesting && !covered);
    let shown = shown.map(|agent| agent.id.clone());
    let agents = &s.client.state().agents.agents;
    let (mut changed, mut stopped) = (false, None);
    for (agent, draft) in &mut s.panel.drafts {
        let is_shown = shown.as_ref() == Some(agent);
        let found = agents.iter().find(|it| it.id == *agent);
        let is_over = found.is_none_or(|it| is_closed(it, &draft.gate) && !is_shown);
        if s.ready && is_over && draft.sent.is_none() {
            draft.drop_voice();
        }
        let Some(recording) = draft.voice.as_mut().filter(|voice| voice.is_live()) else {
            continue;
        };
        changed = true;
        if is_shown {
            stopped = recording.follow(tx);
        } else {
            recording.stop();
        }
        if recording.is_stopped() && recording.is_empty() {
            draft.drop_voice();
            if is_shown {
                tx.focus_when_shown(request::NOTE_KEY, false);
            }
        }
    }
    if let Some(notice) = stopped {
        s.notify(notice.get(s.lang()), tx);
    }
    keep(s, tx);
    changed
}

fn finished(s: &AppState) -> Kept {
    let agents = &s.client.state().agents.agents;
    let is_open = |id: &AgentId, gate: &Option<String>| {
        let mut agents = agents.iter();
        !s.ready || agents.any(|agent| agent.id == *id && !is_closed(agent, gate))
    };
    let drafts = s.panel.drafts.iter();
    drafts
        .filter(|(id, draft)| is_open(id, &draft.gate))
        .filter_map(|(id, draft)| {
            let voice = draft.voice.as_ref().filter(|voice| voice.is_stopped())?;
            Some((id.clone(), (draft.gate.clone(), voice.encoded())))
        })
        .collect()
}

fn keep(s: &mut AppState, tx: &mut Tx) {
    let Some(path) = &s.panel.voices.path else {
        return;
    };
    let kept = finished(s);
    if kept == s.panel.voices.kept {
        return;
    }
    let retry_at = s.panel.voices.retry_at;
    if tx.clock() < retry_at {
        tx.wake_at(retry_at);
        return;
    }
    let notes: BTreeMap<&AgentId, Note> = kept
        .iter()
        .map(|(id, (gate, audio))| {
            let (gate, audio) = (gate.clone(), audio.to_string());
            (id, Note { gate, audio })
        })
        .collect();
    let saved = if notes.is_empty() {
        shell::remove(path)
    } else {
        shell::write(path, &notes)
    };
    let file = &mut s.panel.voices;
    match saved {
        Ok(()) => (file.kept, file.retry_at) = (kept, 0.0),
        Err(error) => {
            file.retry_at = tx.clock() + RETRY_SECS;
            tx.wake_at(file.retry_at);
            if retry_at == 0.0 {
                let notice = words::unsaved_draft(s.lang(), &error.to_string());
                s.notify(notice, tx);
            }
        }
    }
}

pub fn stop_all(s: &mut AppState) {
    for draft in s.panel.drafts.values_mut() {
        if let Some(voice) = &mut draft.voice {
            voice.stop();
            if voice.is_empty() {
                draft.drop_voice();
            }
        }
    }
}

pub fn keep_all(s: &mut AppState, tx: &mut Tx) {
    stop_all(s);
    keep(s, tx);
}

pub fn open(s: &mut AppState, folder: &Path, tx: &mut Tx) {
    let path = folder.join("request-voices.json");
    match shell::read::<BTreeMap<AgentId, Note>>(&path) {
        Ok(notes) => {
            for (agent, Note { gate, audio }) in notes {
                let Some(voice) = recording::returned(&audio) else {
                    continue;
                };
                let draft = s.panel.drafts.entry(agent.clone()).or_default();
                draft.gate = gate;
                draft.voice = Some(voice);
                let request = draft.request(&agent);
                if s.client.unanswered().any(|waiting| *waiting == request) {
                    draft.sent = Some(request);
                }
            }
            s.panel.voices.kept = finished(s);
        }
        Err(error) => {
            let notice = words::unreadable_draft(s.lang(), &error.to_string());
            s.notify(notice, tx);
        }
    }
    s.panel.voices.path = Some(path);
}

pub fn view(t: &Tokens, agent: &Agent, draft: &Draft, voice: &Recording) -> [El; 2] {
    let is_stale = draft.gate != agent.gate_id();
    let is_waiting = draft.sent.is_some();
    let blocked = request::blocked(agent, &draft.gate);
    let muted = t.board.text_secondary;
    let refused = draft.refused.as_ref();
    let refused = refused.map(|problem| texts::not_delivered(t.lang, &problem.text(t.lang)));
    let (title, ink) = match (&draft.sent, &refused) {
        (Some(_), _) => (texts::TRANSCRIBING, t.blue),
        (None, Some(_)) => (recording::title(voice), t.amber),
        (None, None) if voice.is_stopped() => (recording::title(voice), t.muted),
        (None, None) => (recording::title(voice), t.red),
    };
    let (hint, tone) = if is_waiting {
        (texts::ANSWER_AFTER_TRANSCRIPT.get(t.lang), muted)
    } else if let Some(why) = blocked {
        (why.get(t.lang), t.amber)
    } else if let Some(reason) = &refused {
        (reason.as_str(), t.amber)
    } else {
        (words::SENT_AS_AUDIO.get(t.lang), muted)
    };
    let id = agent.id.clone();
    let leaving = if is_stale {
        words::CANCEL
    } else if voice.is_stopped() {
        texts::DELETE
    } else {
        words::CANCEL
    };
    let leaving = Button::new(DROP_KEY, leaving.get(t.lang))
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Small)
        .disabled(is_waiting)
        .build(t)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if is_stale {
                actions::cancel_request(s, id.clone(), tx);
            } else {
                discard(s, &id, tx);
            }
        });
    let label = if refused.is_some() {
        texts::RETRY
    } else {
        words::SEND_AUDIO
    };
    let (id, name) = (agent.id.clone(), agent.name.clone());
    let sending = Button::new(SEND_KEY, label.get(t.lang))
        .size(ButtonSize::Small)
        .leading_icon(&icons::SEND)
        .disabled(is_waiting || blocked.is_some())
        .build(t)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            actions::send_request(s, id.clone(), &name, tx);
        });
    [
        recording::track(t, "request", voice, title, ink),
        recording::controls(hint, tone, [leaving, sending]),
    ]
}
