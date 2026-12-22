mod actions;
mod browser;
mod demo;
mod diff;
mod drawer;
mod filter;
mod images;
mod list;
mod request;
mod texts;
mod time;
mod tree;

#[cfg(test)]
pub mod testing;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};

use mh_i18n::Lang;
use mh_protocol::agents::Command as AgentCommand;
use mh_protocol::{AgentId, Command};
use rune::{Cx, El, TextEdit, el};
use serde::{Deserialize, Serialize};

use crate::app::AppState;

pub use demo::thumbnail;
pub use images::{aspect, image, poll};

#[derive(Default)]
struct Draft {
    gate: Option<String>,
    note: TextEdit,
    sent: Option<Command>,
}

impl Draft {
    fn is_blank(&self) -> bool {
        self.note.text.trim().is_empty()
    }

    fn request(&self, agent: &str) -> Command {
        Command::Agents(AgentCommand::RequestChanges {
            agent: agent.into(),
            gate: self.gate.clone(),
            note: self.note.text.trim().into(),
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
    expanded: HashSet<AgentId>,
    drafts: HashMap<AgentId, Draft>,
    controlling: Option<AgentId>,
    images: RefCell<HashMap<(String, u32), images::Held>>,
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    behind_journeys(s, list::view(s, cx))
}

pub fn overlays(s: &AppState, cx: &mut Cx<AppState>) -> El {
    images::release_undrawn(s);
    let layers = el()
        .key("panel-overlays")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(drawer::view(s, cx))
        .children(browser::view(s, cx));
    behind_journeys(s, layers)
}

pub fn behind_journeys(s: &AppState, surface: El) -> El {
    if s.nav.journeys.is_some() {
        surface.inert()
    } else {
        surface
    }
}

pub fn restore(s: &mut AppState, rejected: &Command) {
    let Command::Agents(AgentCommand::RequestChanges { agent, gate, note }) = rejected else {
        return;
    };
    let Some(draft) = s.panel.drafts.get_mut(agent) else {
        return;
    };
    if draft.sent.take_if(|sent| sent == rejected).is_some() && draft.is_blank() {
        draft.gate.clone_from(gate);
        draft.note = TextEdit::new(note);
    }
}

pub fn forget_confirmed(s: &mut AppState) {
    let is_answered = |sent: &mut Command| s.client.unanswered().all(|waiting| waiting != sent);
    s.panel.drafts.retain(|agent, draft| {
        let confirmed = draft.sent.take_if(is_answered);
        confirmed.is_none_or(|sent| sent != draft.request(agent))
    });
}

pub fn requests(s: &AppState) -> BTreeMap<AgentId, Request> {
    let agents = &s.client.state().agents.agents;
    let exists = |id: &AgentId| !s.ready || agents.iter().any(|agent| agent.id == *id);
    let written = s.panel.drafts.iter();
    written
        .filter(|(id, draft)| !draft.is_blank() && exists(id))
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
            sent: None,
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
    use mh_protocol::agents::Agent;
    use rune::TextEdit;

    use super::filter::StatusFilter;
    use super::{Draft, drawer};
    use crate::app::{AppState, Drawer};

    pub fn filter_open(s: &mut AppState) {
        s.panel.menu_open = true;
    }

    pub fn filtered_active(s: &mut AppState) {
        s.panel.filter.status = StatusFilter::Active;
        s.panel.expanded = ["milo", "sora"].map(String::from).into();
    }

    pub fn agent_pr_drawer(s: &mut AppState) {
        s.nav.drawer = Some(Drawer::Inspector("brisa".into()));
    }

    pub fn agent_visual_drawer(s: &mut AppState) {
        s.nav.drawer = Some(Drawer::Inspector("tito".into()));
    }

    pub fn agent_gate_drawer(s: &mut AppState) {
        s.nav.drawer = Some(Drawer::Inspector("nori".into()));
    }

    pub fn agent_request_changes(s: &mut AppState) {
        s.nav.drawer = Some(Drawer::RequestChanges("nori".into()));
        let gate = drawer::agent(s).and_then(Agent::gate_id);
        let note = TextEdit::new(
            "Falta política explícita de DELETE solo para admin y validar que service_role siga leyendo audit_exports.",
        );
        let draft = Draft {
            gate,
            note,
            sent: None,
        };
        s.panel.drafts.insert("nori".into(), draft);
    }

    pub fn browser_fullscreen(s: &mut AppState) {
        s.nav.browser = Some("nico".into());
    }
}
