mod actions;
mod browser;
mod demo;
mod drawer;
mod filter;
mod group_modal;
mod images;
mod list;
mod options;
mod texts;
mod time;
mod tree;

#[cfg(test)]
pub mod testing;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use mh_client::Failure;
use mh_i18n::Lang;
use mh_protocol::agents::Command as AgentCommand;
use mh_protocol::{AgentId, Command};
use rune::{Cx, El, TextEdit, Tx, el};

use crate::app::AppState;

pub use demo::thumbnail;
pub use images::{image, known_size, whole_fitted};

#[derive(Default)]
pub struct PanelState {
    query: TextEdit,
    filter: filter::Filter,
    menu_open: bool,
    effort_open: bool,
    pub(crate) agent_composer: TextEdit,
    pub(crate) group_modal: group_modal::GroupModal,
    acting: Option<options::Acting>,
    expanded: HashSet<AgentId>,
    hovered_message: Option<String>,
    focused_message: Option<String>,
    more: Option<String>,
    controlling: Option<AgentId>,
    images: RefCell<HashMap<(String, u32), images::Held>>,
    image_sizes: RefCell<HashMap<String, [u32; 2]>>,
}

impl PanelState {
    fn hover_agent_message(&mut self, id: &str, inside: bool) {
        if inside {
            self.hovered_message = Some(id.to_owned());
        } else if self.hovered_message.as_deref() == Some(id) {
            self.hovered_message = None;
        }
    }

    fn focus_agent_message(&mut self, id: &str, inside: bool) {
        if inside {
            self.focused_message = Some(id.to_owned());
        } else if self.focused_message.as_deref() == Some(id) {
            self.focused_message = None;
        }
    }

    fn agent_message_active(&self, id: &str) -> bool {
        if let Some(more) = &self.more {
            return more == id;
        }
        self.hovered_message.as_deref() == Some(id) || self.focused_message.as_deref() == Some(id)
    }

    fn close_agent_more(&mut self, keep_actions: bool) {
        let closed = self.more.take();
        if !keep_actions {
            if self.hovered_message == closed {
                self.hovered_message = None;
            }
            if self.focused_message == closed {
                self.focused_message = None;
            }
        } else if let Some(id) = closed {
            self.focused_message = Some(id);
        }
    }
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

pub fn poll(s: &mut AppState, _tx: &mut Tx) -> bool {
    images::poll(s)
}

pub fn restore(s: &mut AppState, failure: &Failure) {
    if let Command::Agents(AgentCommand::SendMessage {
        agent,
        text,
        attachments,
    }) = &failure.command
        && drawer::agent(s).is_some_and(|shown| shown.id == agent.as_str())
    {
        crate::shell::composer::add_above(&mut s.panel.agent_composer, text);
        s.shell.attachments.restore(attachments.clone());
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
    use super::filter::StatusFilter;
    use crate::app::{AppState, Drawer};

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

    pub fn browser_fullscreen(s: &mut AppState) {
        s.nav.browser = Some("nico".into());
    }
}
