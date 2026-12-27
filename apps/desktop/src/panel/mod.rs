pub(crate) mod actions;
pub(crate) mod agent_cards;
pub(crate) mod bots;
mod browser;
mod demo;
pub(crate) mod drawer;
mod group_modal;
mod images;
mod list;
mod options;
pub(crate) mod progress;
pub(crate) mod texts;
mod time;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgressPopover {
    Sidebar(AgentId),
    Drawer(AgentId),
    Group(GroupId, AgentId),
}

#[derive(Default)]
pub struct PanelState {
    effort_open: bool,
    provider_open: bool,
    model_query: TextEdit,
    pub(crate) search: TextEdit,
    pub(crate) progress_popover: Option<ProgressPopover>,
    pub(crate) collapsed_cards: HashSet<String>,
    pub(crate) demo_steps: HashMap<AgentId, Vec<crate::ui::ProgressStep>>,
    pub(crate) demo_task_cards: HashMap<AgentId, Vec<agent_cards::AgentCard>>,
    pub(crate) agent_composers: HashMap<AgentId, TextEdit>,
    empty_composer: TextEdit,
    pub(crate) bots: bots::BotsState,
    pub(crate) group_modal: group_modal::GroupModal,
    acting: Option<options::Acting>,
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

pub fn joined_surface(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let t = s.tokens();
    let base = if s.panel.bots.tab == bots::PanelTab::Bots {
        let joined_pane = bots::pane::view(s, cx);
        let is_joined = joined_pane.is_some();
        rune::row()
            .key("joined-surface")
            .w_full()
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .radius(18.0)
            .clip_rounded(18.0)
            .fill(if is_joined { t.rail } else { t.sheet })
            .children(joined_pane)
            .child(bots::panel::bots_list_pane(s, cx, is_joined))
    } else {
        let active_drawer = drawer::agent(s);
        let active_id = active_drawer.map(|a| a.id.as_str());
        rune::row()
            .key("joined-surface")
            .w_full()
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .radius(18.0)
            .clip_rounded(18.0)
            .fill(if active_id.is_some() { t.rail } else { t.sheet })
            .children(active_drawer.map(|agent| drawer::joined_view(s, cx, agent)))
            .child(list::render_pane_pub(s, cx, active_id))
    };
    let surface = crate::ui::shadowed(base, &t.board.shadow_xs);
    behind_journeys(s, surface)
}

pub fn overlays(s: &AppState, cx: &mut Cx<AppState>) -> El {
    images::release_undrawn(s);
    let t = s.tokens();
    let drawer_overlay = if s.nav.panel_open {
        None
    } else {
        Some(drawer::view(s, cx))
    };
    let layers = el()
        .key("panel-overlays")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .children(drawer_overlay)
        .children(browser::view(s, cx))
        .children(group_modal::view(s, cx, &t))
        .child(bots::modals::overlays(s, cx, &t));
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

    use super::texts;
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
                    is_bot_group: false,
                    notifications: true,
                    pinned: false,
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

    fn seed_seamless_agents(s: &mut AppState) {
        use crate::ui::{ProgressStep, StepState};
        use mh_protocol::agents::{AgentMessage, AgentMessageSender, Status};
        use mh_protocol::chat::{ActivityKind, ChiefActivity};

        let lang = s.lang();
        s.nav.panel_open = true;
        s.edit_offline(|state| {
            state.chat.chief_busy = true;
            state.chat.chief_activity = Some(ChiefActivity {
                kind: ActivityKind::Thinking,
                target: None,
            });
            for a in &mut state.agents.agents {
                if a.id == "nori" {
                    a.status = Status::Running;
                    a.archived = false;
                    a.activity = Some(ChiefActivity {
                        kind: ActivityKind::Searching,
                        target: Some(texts::DEMO_NORI_ACTIVITY.get(lang).into()),
                    });
                    a.messages = vec![AgentMessage {
                        id: "nori-1".into(),
                        sender: AgentMessageSender::Chief,
                        text: texts::DEMO_NORI_TASK.get(lang).into(),
                        at: mh_fixtures::NOW_MS - 120_000,
                        attachments: Vec::new(),
                        error: None,
                        scheduled_run: None,
                    }];
                } else if a.id == "tito" {
                    a.archived = false;
                    a.recovered = true;
                }
            }
        });
        s.shell.working.since = Some(f64::NEG_INFINITY);
        s.shell.working.shown = true;
        s.shell.working.elapsed = 14.2;
        s.shell.working.agent_elapsed = 8.4;

        let milo_steps = [
            StepState::Done,
            StepState::Active,
            StepState::Pending,
            StepState::Pending,
        ]
        .into_iter()
        .zip(texts::DEMO_MILO_STEPS)
        .map(|(state, label)| ProgressStep {
            label: label.get(lang).into(),
            state,
        })
        .collect();
        let nori_steps = [
            StepState::Done,
            StepState::Done,
            StepState::Active,
            StepState::Pending,
            StepState::Pending,
        ]
        .into_iter()
        .zip(texts::DEMO_NORI_STEPS)
        .map(|(state, label)| ProgressStep {
            label: label.get(lang).into(),
            state,
        })
        .collect();
        s.panel.demo_steps.insert("milo".into(), milo_steps);
        s.panel.demo_steps.insert("nori".into(), nori_steps);

        let nori_cards = vec![
            super::agent_cards::AgentCard::TaskList {
                id: "nori-found".into(),
                title: texts::DEMO_FOUND_TITLE.get(lang).into(),
                chips: vec!["0014_indexes.sql".into(), "auth_hook.ts".into()],
                note: Some(texts::DEMO_FOUND_NOTE.get(lang).into()),
            },
            super::agent_cards::AgentCard::TaskList {
                id: "nori-draft".into(),
                title: texts::DEMO_DRAFT_TITLE.get(lang).into(),
                chips: vec!["policies.sql".into()],
                note: Some(texts::DEMO_DRAFT_NOTE.get(lang).into()),
            },
            super::agent_cards::AgentCard::WebSearch {
                id: "nori-search".into(),
                title: texts::DEMO_SEARCH_TITLE.get(lang).into(),
                queries: vec![
                    (
                        texts::DEMO_SEARCH_Q1.get(lang).into(),
                        texts::DEMO_SEARCH_R1.get(lang).into(),
                    ),
                    (
                        texts::DEMO_SEARCH_Q2.get(lang).into(),
                        texts::DEMO_SEARCH_R2.get(lang).into(),
                    ),
                ],
                sources: vec!["github".into(), "postgres".into(), "supabase".into()],
            },
        ];
        s.panel.demo_task_cards.insert("nori".into(), nori_cards);
    }

    pub fn seamless_home_windowed(s: &mut AppState) {
        seed_seamless_agents(s);
        s.demo_fullscreen = Some(false);
    }

    pub fn seamless_home_fullscreen(s: &mut AppState) {
        seed_seamless_agents(s);
        s.demo_fullscreen = Some(true);
    }

    pub fn seamless_home_collapsed(s: &mut AppState) {
        seed_seamless_agents(s);
        s.demo_fullscreen = Some(true);
        s.nav.panel_open = false;
    }

    pub fn seamless_command_palette(s: &mut AppState) {
        seed_seamless_agents(s);
        s.demo_fullscreen = Some(true);
        s.command_palette.open_fresh();
        s.command_palette.focus_input = false;
    }

    pub fn seamless_agent_chat(s: &mut AppState) {
        seed_seamless_agents(s);
        s.demo_fullscreen = Some(true);
        s.nav.drawer = Some(Drawer::Inspector("nori".into()));
    }

    pub fn seamless_agent_chat_progress(s: &mut AppState) {
        seamless_agent_chat(s);
        s.panel.progress_popover = Some(super::ProgressPopover::Drawer("nori".into()));
    }

    pub fn seamless_sidebar_states(s: &mut AppState) {
        seed_seamless_agents(s);
        s.demo_fullscreen = Some(true);
        s.panel.progress_popover = Some(super::ProgressPopover::Sidebar("milo".into()));
    }

    pub fn seamless_chief_no_task_list(s: &mut AppState) {
        seed_seamless_agents(s);
        s.demo_fullscreen = Some(true);
        s.nav.panel_open = false;
        let steer = texts::DEMO_STEER_DRAFT.get(s.lang());
        s.shell.composer = rune::TextEdit::new(steer);
    }

    pub fn seamless_agent_completed(s: &mut AppState) {
        seed_seamless_agents(s);
        s.demo_fullscreen = Some(true);
        s.nav.drawer = Some(Drawer::Inspector("tito".into()));
        s.panel.collapsed_cards.insert("visual-notes-tito".into());
    }

    fn seed_bots_home(s: &mut AppState) {
        seed_seamless_agents(s);
        s.demo_fullscreen = Some(true);
        s.nav.panel_open = true;
        s.nav.drawer = None;
        s.panel.bots.tab = super::bots::PanelTab::Bots;
        s.panel.bots.close_joined();
    }

    pub fn bots_home(s: &mut AppState) {
        seed_bots_home(s);
    }

    pub fn bots_add_menu(s: &mut AppState) {
        seed_bots_home(s);
        s.panel.bots.add_menu_open = true;
    }

    pub fn bot_chat(s: &mut AppState) {
        seed_bots_home(s);
        s.panel.bots.open_bot("bot-sol".into());
        s.panel.bots.bot_tab = super::bots::BotViewTab::Chat;
    }

    pub fn bot_tasks(s: &mut AppState) {
        seed_bots_home(s);
        s.panel.bots.open_bot("bot-sol".into());
        s.panel.bots.bot_tab = super::bots::BotViewTab::Scheduled;
    }

    pub fn bot_task_editor(s: &mut AppState) {
        bot_tasks(s);
        if let Some(task) = s
            .client
            .state()
            .agents
            .scheduled_tasks
            .iter()
            .find(|t| t.id == "task-sol-morning")
            .cloned()
        {
            s.panel.bots.task_editor.open_edit(&task);
            s.panel.bots.task_editor.editing_id = None;
        }
    }

    pub fn bot_task_editor_monthly(s: &mut AppState) {
        bot_task_editor(s);
        s.panel.bots.task_editor.preset = mh_protocol::agents::SchedulePreset::Monthly;
        s.panel.bots.task_editor.days = [15, 30].into_iter().collect();
    }

    pub fn bot_task_history(s: &mut AppState) {
        bot_tasks(s);
        s.panel.bots.task_history = Some("task-sol-morning".into());
    }

    pub fn bot_memory(s: &mut AppState) {
        seed_bots_home(s);
        s.panel.bots.open_bot("bot-sol".into());
        s.panel.bots.bot_tab = super::bots::BotViewTab::Memory;
    }

    pub fn bot_edit(s: &mut AppState) {
        seed_bots_home(s);
        let sol = s
            .client
            .state()
            .agents
            .bots()
            .find(|b| b.id == "bot-sol")
            .cloned();
        if let Some(sol) = sol {
            super::bots::open_edit_bot_modal(s, &sol);
            s.panel.bots.bot_editor.editing_id = None;
        }
    }

    pub fn bot_group_chat(s: &mut AppState) {
        seed_bots_home(s);
        s.panel.bots.open_group("bot-group-growth".into());
        s.panel.bots.group_tab = super::bots::BotGroupViewTab::Chat;
        let ed = s.shell.group_composer_mut("bot-group-growth");
        *ed = rune::TextEdit::new("@");
        crate::shell::picker::refresh_for(
            s,
            crate::shell::picker::PickerTarget::Group("bot-group-growth".into()),
        );
    }

    pub fn bot_group_edit(s: &mut AppState) {
        seed_bots_home(s);
        let group = s
            .client
            .state()
            .agents
            .bot_groups()
            .find(|g| g.id == "bot-group-growth")
            .cloned();
        if let Some(group) = group {
            s.panel.bots.group_editor.open_edit(&group);
            s.panel.bots.group_editor.editing_id = None;
        }
    }

    pub fn bot_group_tasks(s: &mut AppState) {
        seed_bots_home(s);
        s.panel.bots.open_group("bot-group-growth".into());
        s.panel.bots.group_tab = super::bots::BotGroupViewTab::Scheduled;
    }

    pub fn tasks_overview(s: &mut AppState) {
        seed_bots_home(s);
        s.panel.bots.tasks_overview.open = true;
    }

    pub fn bots_leave_confirm(s: &mut AppState) {
        seed_bots_home(s);
        s.panel.bots.pending_leave = Some(super::bots::PendingLeaveGroup {
            bot_id: "bot-sol".into(),
            group_id: "bot-group-growth".into(),
            target_group: None,
            target_position: None,
        });
    }
}
