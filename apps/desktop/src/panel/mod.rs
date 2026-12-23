mod actions;
mod browser;
mod demo;
mod diff;
mod drawer;
mod enlarged;
mod filter;
mod group_modal;
mod images;
mod list;
mod options;
mod request;
mod texts;
mod time;
mod tree;
mod voice;

#[cfg(test)]
pub mod testing;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};

use mh_client::{Failure, Problem};
use mh_i18n::Lang;
use mh_protocol::agents::Command as AgentCommand;
use mh_protocol::{AgentId, Command, GroupId};
use rune::{Cx, El, TextEdit, Tx, el};
use serde::{Deserialize, Serialize};

use crate::app::AppState;
use crate::shell::recording::{self, Recording};

pub use demo::thumbnail;
pub use images::{image, known_size, whole_fitted};
pub use voice::{is_live as is_recording, keep_all as keep_voices, open as open_voices};

#[derive(Default)]
struct Draft {
    gate: Option<String>,
    note: TextEdit,
    voice: Option<Recording>,
    sent: Option<Command>,
    refused: Option<Problem>,
}

impl Draft {
    fn has_note(&self) -> bool {
        !self.note.text.trim().is_empty()
    }

    fn is_blank(&self) -> bool {
        self.voice.is_none() && !self.has_note()
    }

    fn drop_voice(&mut self) {
        self.voice = None;
        self.refused = None;
    }

    fn request(&self, agent: &str) -> Command {
        let (agent, gate) = (agent.into(), self.gate.clone());
        Command::Agents(match &self.voice {
            Some(voice) => AgentCommand::RequestChangesAudio {
                agent,
                gate,
                mime: recording::MIME.into(),
                data_b64: voice.encoded().to_string(),
            },
            None => AgentCommand::RequestChanges {
                agent,
                gate,
                note: self.note.text.trim().into(),
            },
        })
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    gate: Option<String>,
    text: String,
}

#[derive(Default)]
pub struct PanelState {
    query: TextEdit,
    filter: filter::Filter,
    menu_open: bool,
    effort_open: bool,
    pub(crate) agent_composer: TextEdit,
    pub(crate) group_modal: group_modal::GroupModal,
    acting: Option<options::Acting>,
    enlarged: Option<String>,
    expanded: HashSet<AgentId>,
    expanded_groups: HashSet<GroupId>,
    drafts: HashMap<AgentId, Draft>,
    voices: voice::VoiceFile,
    controlling: Option<AgentId>,
    images: RefCell<HashMap<(String, u32), images::Held>>,
    image_sizes: RefCell<HashMap<String, [u32; 2]>>,
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    behind_journeys(s, list::view(s, cx))
}

pub fn overlays(s: &AppState, cx: &mut Cx<AppState>) -> El {
    images::release_undrawn(s);
    let t = s.tokens();
    let layers = el()
        .key("panel-overlays")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(drawer::view(s, cx))
        .children(browser::view(s, cx))
        .children(group_modal::view(s, cx, &t));
    behind_journeys(s, layers)
}

pub fn behind_journeys(s: &AppState, surface: El) -> El {
    if s.nav.journeys.is_some() {
        surface.inert()
    } else {
        surface
    }
}

pub fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    voice::poll(s, tx) | images::poll(s)
}

pub fn restore(s: &mut AppState, failure: &Failure) {
    let rejected = &failure.command;
    let mut drafts = s.panel.drafts.values_mut();
    let Some(draft) = drafts.find(|draft| draft.sent.as_ref() == Some(rejected)) else {
        return;
    };
    draft.sent = None;
    if draft.voice.is_some() {
        draft.refused = Some(failure.problem.clone());
    } else if let Command::Agents(AgentCommand::RequestChanges { gate, note, .. }) = rejected
        && draft.is_blank()
    {
        draft.gate.clone_from(gate);
        draft.note = TextEdit::new(note);
    }
}

pub fn forget_confirmed(s: &mut AppState) {
    let is_answered = |sent: &mut Command| s.client.unanswered().all(|waiting| waiting != sent);
    s.panel.drafts.retain(|agent, draft| {
        let Some(confirmed) = draft.sent.take_if(is_answered) else {
            return true;
        };
        if draft.voice.is_some() {
            draft.drop_voice();
            return draft.has_note();
        }
        confirmed != draft.request(agent)
    });
}

pub fn requests(s: &AppState) -> BTreeMap<AgentId, Request> {
    let agents = &s.client.state().agents.agents;
    let exists = |id: &AgentId| !s.ready || agents.iter().any(|agent| agent.id == *id);
    let written = s.panel.drafts.iter();
    written
        .filter(|(id, draft)| draft.has_note() && exists(id))
        .map(|(id, draft)| {
            let request = Request {
                gate: draft.gate.clone(),
                text: draft.note.text.clone(),
            };
            (id.clone(), request)
        })
        .collect()
}

pub fn open_requests(s: &mut AppState, saved: &BTreeMap<AgentId, Request>) {
    for (agent, Request { gate, text }) in saved {
        let mut draft = Draft {
            gate: gate.clone(),
            note: TextEdit::new(text),
            ..Draft::default()
        };
        let request = draft.request(agent);
        if s.client.unanswered().any(|waiting| *waiting == request) {
            draft.sent = Some(request);
        }
        s.panel.drafts.entry(agent.clone()).or_insert(draft);
    }
}

pub fn count(lang: Lang, n: usize, en: [&str; 2], es: [&str; 2]) -> String {
    let [one, many] = match lang {
        Lang::En => en,
        Lang::Es => es,
    };
    format!("{n} {}", if n == 1 { one } else { many })
}

pub mod scenes {
    use mh_protocol::agents::{Agent, Group, GroupSender};
    use rune::TextEdit;

    use super::filter::StatusFilter;
    use super::{Draft, Recording, drawer};
    use crate::app::{ActiveChat, AppState, Drawer};

    pub fn filter_open(s: &mut AppState) {
        s.nav.panel_open = true;
        s.panel.menu_open = true;
    }

    pub fn filtered_active(s: &mut AppState) {
        s.nav.panel_open = true;
        s.panel.filter.status = StatusFilter::Active;
        s.panel.expanded = ["milo", "sora"].map(String::from).into();
    }

    pub fn agent_pr_drawer(s: &mut AppState) {
        s.nav.panel_open = true;
        s.nav.drawer = Some(Drawer::Inspector("brisa".into()));
    }

    pub fn agent_visual_drawer(s: &mut AppState) {
        s.nav.panel_open = true;
        s.nav.drawer = Some(Drawer::Inspector("tito".into()));
    }

    pub fn agent_task_drawer(s: &mut AppState) {
        s.nav.panel_open = true;
        s.nav.drawer = Some(Drawer::Inspector("paco".into()));
    }

    pub fn agent_gate_drawer(s: &mut AppState) {
        s.nav.panel_open = true;
        s.nav.drawer = Some(Drawer::Inspector("nori".into()));
    }

    pub fn agent_request_changes(s: &mut AppState) {
        s.nav.panel_open = true;
        s.nav.drawer = Some(Drawer::RequestChanges("nori".into()));
        let gate = drawer::agent(s).and_then(Agent::gate_id);
        let note = TextEdit::new(
            "Falta política explícita de DELETE solo para admin y validar que service_role siga leyendo audit_exports.",
        );
        let draft = Draft {
            gate,
            note,
            ..Draft::default()
        };
        s.panel.drafts.insert("nori".into(), draft);
    }

    pub fn agent_request_recording(s: &mut AppState) {
        s.nav.panel_open = true;
        s.nav.drawer = Some(Drawer::RequestChanges("nori".into()));
        let draft = Draft {
            gate: drawer::agent(s).and_then(Agent::gate_id),
            voice: Some(Recording::still(4)),
            ..Draft::default()
        };
        s.panel.drafts.insert("nori".into(), draft);
    }

    pub fn browser_fullscreen(s: &mut AppState) {
        s.nav.browser = Some("nico".into());
    }

    fn group_demo(s: &mut AppState) {
        s.nav.panel_open = true;
        s.edit_offline(|state| {
            let now = mh_fixtures::NOW_MS;
            let milo = state
                .agents
                .agents
                .iter()
                .find(|agent| agent.id == "milo")
                .cloned()
                .expect("milo");
            let mut messages = state
                .agents
                .groups
                .iter()
                .find(|group| group.id == "release-crew")
                .map(|group| group.messages.clone())
                .unwrap_or_default();
            if let Some(last) = messages.last_mut()
                && let GroupSender::Agent {
                    id,
                    name,
                    folder,
                    avatar,
                } = &mut last.sender
            {
                *id = milo.id.clone();
                *name = milo.name.clone();
                *folder = milo.folder.clone();
                *avatar = milo.avatar.clone();
            }
            state.agents.groups.insert(
                0,
                Group {
                    id: "mango-harness".into(),
                    name: "Mango Harness".into(),
                    members: vec![
                        "milo".into(),
                        "brisa".into(),
                        "nori".into(),
                        "tito".into(),
                        "reviewer".into(),
                    ],
                    chief: Some("milo".into()),
                    created_at: now - 7_200_000,
                    updated_at: now - 90_000,
                    messages,
                },
            );
            let keep = ["milo", "brisa", "nori", "tito", "duna", "rolo"];
            state
                .agents
                .agents
                .retain(|agent| keep.contains(&agent.id.as_str()));
        });
        s.panel.expanded_groups.insert("mango-harness".into());
    }

    pub fn group_chief(s: &mut AppState) {
        group_demo(s);
    }

    pub fn group_chat(s: &mut AppState) {
        group_demo(s);
        s.nav.active_chat = ActiveChat::Group("mango-harness".into());
    }

    pub fn group_modal(s: &mut AppState) {
        group_demo(s);
        let group = s
            .client
            .state()
            .agents
            .groups
            .iter()
            .find(|group| group.id == "mango-harness")
            .cloned()
            .expect("group");
        s.panel.group_modal.open_edit(&group);
    }
}
