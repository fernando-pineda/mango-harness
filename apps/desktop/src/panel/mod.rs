mod actions;
mod browser;
mod demo;
mod drawer;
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
use mh_protocol::{AgentId, Command, GroupId};
use rune::{Cx, El, TextEdit, Tx, el};

use crate::app::AppState;

pub use demo::thumbnail;
pub use images::{image, known_size, whole_fitted};

#[derive(Default)]
pub struct PanelState {
    effort_open: bool,
    pub(crate) agent_composers: HashMap<AgentId, TextEdit>,
    empty_composer: TextEdit,
    pub(crate) group_modal: group_modal::GroupModal,
    acting: Option<options::Acting>,
    expanded: HashSet<AgentId>,
    expanded_groups: HashSet<GroupId>,
    hovered_message: Option<String>,
    focused_message: Option<String>,
    more: Option<String>,
    controlling: Option<AgentId>,
    images: RefCell<HashMap<(String, u32), images::Held>>,
    image_sizes: RefCell<HashMap<String, [u32; 2]>>,
}

impl PanelState {
    pub(crate) fn agent_composer(&self, id: &str) -> &TextEdit {
        self.agent_composers.get(id).unwrap_or(&self.empty_composer)
    }

    pub(crate) fn agent_composer_mut(&mut self, id: &str) -> &mut TextEdit {
        self.agent_composers.entry(id.to_owned()).or_default()
    }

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
    {
        crate::shell::composer::add_above(s.panel.agent_composer_mut(agent), text);
        s.shell.attachments.restore(
            crate::shell::attachments::ComposerTarget::Agent(agent.clone()),
            attachments.clone(),
        );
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
    use mh_protocol::agents::{Group, GroupSender};

    use crate::app::{ActiveChat, AppState, Drawer};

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
                    rules: String::new(),
                    project: Some("mango-harness".into()),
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
            let crew = ["milo", "brisa", "nori", "tito"];
            state
                .agents
                .agents
                .retain(|agent| keep.contains(&agent.id.as_str()));
            for agent in &mut state.agents.agents {
                if crew.contains(&agent.id.as_str()) {
                    agent.group = Some("mango-harness".into());
                }
                if agent.id == "tito" {
                    agent.archived = false;
                }
                if agent.id == "duna" {
                    agent.activity = Some(mh_protocol::chat::ChiefActivity {
                        kind: mh_protocol::chat::ActivityKind::Thinking,
                        target: None,
                    });
                }
            }
        });
        s.panel.expanded_groups.insert("mango-harness".into());
        s.panel.expanded.insert("milo".into());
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
