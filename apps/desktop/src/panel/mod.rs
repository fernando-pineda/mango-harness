pub(crate) mod actions;
pub(crate) mod activity;
pub(crate) mod agent_cards;
pub(crate) mod bots;
mod browser;
mod demo;
pub(crate) mod drawer;
mod images;
pub(crate) mod index;
mod list;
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
use mh_protocol::{AgentId, Command, GroupId, MessageId};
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubagentsPopover {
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
    pub(crate) subagents_popover: Option<SubagentsPopover>,
    pub(crate) activity: activity::ActivityState,
    pub(crate) collapsed_cards: HashSet<String>,
    pub(crate) demo_steps: HashMap<AgentId, Vec<crate::ui::ProgressStep>>,
    pub(crate) demo_task_cards: HashMap<AgentId, Vec<agent_cards::AgentCard>>,
    pub(crate) agent_composers: HashMap<AgentId, TextEdit>,
    pub(crate) agent_replies: HashMap<AgentId, MessageId>,
    empty_composer: TextEdit,
    pub(crate) bots: bots::BotsState,
    hovered_message: Option<String>,
    focused_message: Option<String>,
    more: Option<String>,
    controlling: Option<AgentId>,
    images: RefCell<HashMap<(String, u32), images::Held>>,
    image_sizes: RefCell<HashMap<String, [u32; 2]>>,
}

impl PanelState {
    pub(crate) fn open_provider_picker(&mut self) {
        self.provider_open = true;
    }

    pub(crate) fn agent_composer(&self, id: &str) -> &TextEdit {
        self.agent_composers.get(id).unwrap_or(&self.empty_composer)
    }

    pub(crate) fn agent_composer_mut(&mut self, id: &str) -> &mut TextEdit {
        self.agent_composers.entry(id.to_owned()).or_default()
    }

    pub(crate) fn agent_reply(&self, id: &str) -> Option<&MessageId> {
        self.agent_replies.get(id)
    }

    pub(crate) fn set_agent_reply(&mut self, agent: AgentId, message: MessageId) {
        self.agent_replies.insert(agent, message);
    }

    pub(crate) fn clear_agent_reply(&mut self, agent: &str) -> bool {
        self.agent_replies.remove(agent).is_some()
    }

    pub(crate) fn take_agent_reply(&mut self, agent: &str) -> Option<MessageId> {
        self.agent_replies.remove(agent)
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
    let drawer_overlay = if s.nav.panel_open && !s.nav.bots_v2 {
        None
    } else {
        Some(drawer::view(s, cx))
    };
    let layers = el()
        .key("panel-overlays")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .children(drawer_overlay)
        .children(browser::view(s, cx))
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

pub fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    let mut changed = images::poll(s) | activity::poll(s, tx);
    if s.panel.bots.floating_agents_open && !bots::workspace::has_floating_deployed_agents(s) {
        s.panel.bots.floating_agents_open = false;
        s.panel.bots.floating_agents_hovered = None;
        s.panel.bots.floating_agents_focused = None;
        changed = true;
    }
    changed
}

pub fn restore(s: &mut AppState, failure: &Failure) {
    if let Command::Agents(AgentCommand::SendMessage {
        agent,
        text,
        attachments,
        reply_to,
    }) = &failure.command
    {
        crate::shell::composer::add_above(s.panel.agent_composer_mut(agent), text);
        s.shell.attachments.restore(
            crate::shell::attachments::ComposerTarget::Agent(agent.clone()),
            attachments.clone(),
        );
        if let Some(reply_id) = reply_to
            && s.panel.agent_reply(agent).is_none()
        {
            s.panel.set_agent_reply(agent.clone(), reply_id.clone());
        }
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
    use super::texts;
    use crate::app::{AppState, Drawer};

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
                        reply_to: None,
                        scheduled_run: None,
                        agent_completion: None,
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

    pub fn task_identity_agents(s: &mut AppState) {
        let lang = s.lang();
        seed_seamless_agents(s);
        s.demo_fullscreen = Some(true);
        s.edit_offline(|state| {
            let updates = [
                (
                    "nori",
                    texts::DEMO_TASK_NAME_RLS.get(lang),
                    "shield",
                    "#a3e0df",
                    "focused",
                ),
                (
                    "milo",
                    texts::DEMO_TASK_NAME_CHECKOUT.get(lang),
                    "star",
                    "#f29191",
                    "thinking",
                ),
                (
                    "tito",
                    texts::DEMO_TASK_NAME_MOBILE.get(lang),
                    "flower",
                    "#f094d0",
                    "happy",
                ),
                (
                    "brisa",
                    texts::DEMO_TASK_NAME_LATENCY.get(lang),
                    "cloud",
                    "#8fb3f5",
                    "curious",
                ),
            ];
            for (id, name, shape, color, expr) in updates {
                if let Some(agent) = state.agents.agents.iter_mut().find(|a| a.id == id) {
                    agent.profile_id = None;
                    agent.name = name.into();
                    agent.avatar = mh_protocol::agents::AgentAvatar {
                        shape: shape.into(),
                        color: color.into(),
                        expression: Some(expr.into()),
                    };
                }
            }
        });
        s.nav.drawer = Some(Drawer::Inspector("nori".into()));
    }

    pub fn task_identity_floating(s: &mut AppState) {
        let lang = s.lang();
        s.nav.bots_v2 = true;
        s.panel.bots.right_sidebar_open = false;
        s.panel.bots.bot_modal = None;
        s.panel.bots.floating_agents_open = true;
        s.edit_offline(|state| {
            let bot_id = state
                .agents
                .bots()
                .next()
                .map(|b| b.id.clone())
                .unwrap_or_else(|| "bot-sol".into());
            let deployed = [
                (
                    "nori",
                    texts::DEMO_TASK_NAME_RLS.get(lang),
                    "shield",
                    "#a3e0df",
                    "focused",
                    mh_protocol::agents::Status::Running,
                ),
                (
                    "milo",
                    texts::DEMO_TASK_NAME_CHECKOUT.get(lang),
                    "star",
                    "#f29191",
                    "thinking",
                    mh_protocol::agents::Status::Running,
                ),
                (
                    "tito",
                    texts::DEMO_TASK_NAME_MOBILE.get(lang),
                    "flower",
                    "#f094d0",
                    "happy",
                    mh_protocol::agents::Status::Planning,
                ),
            ];
            for (id, name, shape, color, expr, status) in deployed {
                if let Some(agent) = state.agents.agents.iter_mut().find(|a| a.id == id) {
                    agent.profile_id = None;
                    agent.parent = Some(bot_id.clone());
                    agent.status = status;
                    agent.archived = false;
                    agent.name = name.into();
                    agent.avatar = mh_protocol::agents::AgentAvatar {
                        shape: shape.into(),
                        color: color.into(),
                        expression: Some(expr.into()),
                    };
                }
            }
        });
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

    pub fn agent_subagents(s: &mut AppState) {
        seed_seamless_agents(s);
        s.demo_fullscreen = Some(true);
        s.nav.drawer = Some(Drawer::Inspector("milo".into()));
        s.shell.working.agent_elapsed = 14.2;
        s.edit_offline(|state| {
            if let Some(milo) = state.agents.agents.iter_mut().find(|a| a.id == "milo") {
                milo.has_more_messages = true;
                milo.total_messages = 140;
            }
        });
        s.panel.subagents_popover = Some(super::SubagentsPopover::Drawer("milo".into()));
    }

    pub fn deployed_agent_activity(s: &mut AppState) {
        use mh_protocol::chat::ActivityKind;
        use mh_protocol::history::{
            AgentActivityResponse, AgentThinkingSegment, AgentToolCall, ToolCallStatus,
        };

        seed_seamless_agents(s);
        let lang = s.lang();
        s.demo_fullscreen = Some(true);
        s.nav.drawer = Some(Drawer::Inspector("milo".into()));
        s.shell.working.agent_elapsed = 6.4;
        s.edit_offline(|state| {
            if let Some(milo) = state.agents.agents.iter_mut().find(|a| a.id == "milo") {
                milo.tool_count = 7;
                milo.thinking_count = 2;
                milo.activity_rev = 5;
            }
        });
        s.panel.activity.seed(
            "milo",
            AgentActivityResponse {
                agent_id: "milo".into(),
                thinking: vec![
                    AgentThinkingSegment {
                        id: "th-1".into(),
                        text: texts::DEMO_THOUGHT_DONE.get(lang).into(),
                        started_at: mh_fixtures::NOW_MS - 18_000,
                        finished_at: Some(mh_fixtures::NOW_MS - 14_800),
                        active: false,
                        after_message: Some("milo-1".into()),
                    },
                    AgentThinkingSegment {
                        id: "th-2".into(),
                        text: texts::DEMO_THOUGHT_ACTIVE.get(lang).into(),
                        started_at: mh_fixtures::NOW_MS - 4_200,
                        finished_at: None,
                        active: true,
                        after_message: Some("milo-2".into()),
                    },
                ],
                tool_calls: vec![
                    AgentToolCall {
                        id: "tc-1".into(),
                        kind: ActivityKind::Reading,
                        title: "read_file".into(),
                        target: Some("build.gradle.kts".into()),
                        targets: vec!["build.gradle.kts".into(), "keystore.properties".into()],
                        detail: Some(texts::DEMO_TOOL_READ_DETAIL.get(lang).into()),
                        output: Some(texts::DEMO_TOOL_READ_OUTPUT.get(lang).into()),
                        status: ToolCallStatus::Done,
                        started_at: mh_fixtures::NOW_MS - 14_600,
                        finished_at: Some(mh_fixtures::NOW_MS - 13_900),
                        after_message: Some("milo-1".into()),
                    },
                    AgentToolCall {
                        id: "tc-4".into(),
                        kind: ActivityKind::Searching,
                        title: "search".into(),
                        target: Some("AndroidManifest.xml".into()),
                        targets: Vec::new(),
                        detail: None,
                        output: None,
                        status: ToolCallStatus::Done,
                        started_at: mh_fixtures::NOW_MS - 13_800,
                        finished_at: Some(mh_fixtures::NOW_MS - 13_100),
                        after_message: Some("milo-1".into()),
                    },
                    AgentToolCall {
                        id: "tc-5".into(),
                        kind: ActivityKind::Editing,
                        title: "edit_file".into(),
                        target: Some("signing.properties".into()),
                        targets: Vec::new(),
                        detail: None,
                        output: None,
                        status: ToolCallStatus::Done,
                        started_at: mh_fixtures::NOW_MS - 13_000,
                        finished_at: Some(mh_fixtures::NOW_MS - 12_200),
                        after_message: Some("milo-1".into()),
                    },
                    AgentToolCall {
                        id: "tc-3".into(),
                        kind: ActivityKind::Running,
                        title: "apksigner".into(),
                        target: Some("app-release-unsigned.apk".into()),
                        targets: Vec::new(),
                        detail: Some(texts::DEMO_TOOL_SIGNER_DETAIL.get(lang).into()),
                        output: Some(texts::DEMO_TOOL_SIGNER_ERROR.get(lang).into()),
                        status: ToolCallStatus::Failed,
                        started_at: mh_fixtures::NOW_MS - 12_000,
                        finished_at: Some(mh_fixtures::NOW_MS - 11_400),
                        after_message: Some("milo-1".into()),
                    },
                    AgentToolCall {
                        id: "tc-6".into(),
                        kind: ActivityKind::Reading,
                        title: "read_file".into(),
                        target: Some("gradle.properties".into()),
                        targets: Vec::new(),
                        detail: None,
                        output: None,
                        status: ToolCallStatus::Done,
                        started_at: mh_fixtures::NOW_MS - 8_200,
                        finished_at: Some(mh_fixtures::NOW_MS - 7_500),
                        after_message: Some("milo-2".into()),
                    },
                    AgentToolCall {
                        id: "tc-7".into(),
                        kind: ActivityKind::Running,
                        title: "run_command".into(),
                        target: Some("bundletool-check".into()),
                        targets: Vec::new(),
                        detail: Some("./gradlew :app:validateSigning".into()),
                        output: None,
                        status: ToolCallStatus::Done,
                        started_at: mh_fixtures::NOW_MS - 7_400,
                        finished_at: Some(mh_fixtures::NOW_MS - 6_600),
                        after_message: Some("milo-2".into()),
                    },
                    AgentToolCall {
                        id: "tc-2".into(),
                        kind: ActivityKind::Running,
                        title: "run_command".into(),
                        target: Some(texts::DEMO_TOOL_GRADLE_TARGET.get(lang).into()),
                        targets: Vec::new(),
                        detail: Some("./gradlew :app:assembleRelease --stacktrace".into()),
                        output: None,
                        status: ToolCallStatus::Running,
                        started_at: mh_fixtures::NOW_MS - 6_400,
                        finished_at: None,
                        after_message: Some("milo-2".into()),
                    },
                ],
                subagents_count: 2,
                revision: 5,
            },
        );
    }

    pub fn bot_group_working(s: &mut AppState) {
        seed_bots_home(s);
        let lang = s.lang();
        s.shell.working.agent_elapsed = 11.4;
        s.edit_offline(|state| {
            if let Some(sol) = state.agents.agents.iter_mut().find(|a| a.id == "bot-sol") {
                sol.status = mh_protocol::agents::Status::Running;
                sol.finished_at = None;
                sol.activity = Some(mh_protocol::chat::ChiefActivity {
                    kind: mh_protocol::chat::ActivityKind::Searching,
                    target: Some(super::texts::DEMO_CPA_METRICS.get(lang).into()),
                });
            }
        });
        s.panel.bots.open_group("bot-group-growth".into());
        s.panel.bots.group_tab = super::bots::BotGroupViewTab::Chat;
    }
}
