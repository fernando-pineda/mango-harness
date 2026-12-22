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
pub use images::{aspect, image};

#[derive(Default)]
struct Draft {
    gate: Option<String>,
    note: TextEdit,
}

impl Draft {
    fn is_blank(&self) -> bool {
        self.note.text.trim().is_empty()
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
    let layers = [drawer::view(s, cx), browser::view(s, cx)];
    if layers.iter().all(Option::is_none) {
        return el();
    }
    let layers = el()
        .key("panel-overlays")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .children(layers.into_iter().flatten());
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
    if let Command::Agents(AgentCommand::RequestChanges { agent, gate, note }) = rejected {
        give_back(s, agent, gate, note);
    }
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
        give_back(s, agent, gate, text);
    }
}

fn give_back(s: &mut AppState, agent: &str, gate: &Option<String>, text: &str) {
    let draft = s.panel.drafts.entry(agent.into()).or_default();
    if draft.is_blank() {
        *draft = Draft {
            gate: gate.clone(),
            note: TextEdit::new(text),
        };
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
        s.panel.drafts.insert("nori".into(), Draft { gate, note });
    }

    pub fn browser_fullscreen(s: &mut AppState) {
        s.nav.browser = Some("nico".into());
    }
}
