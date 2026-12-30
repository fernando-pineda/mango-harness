pub(crate) mod modals;
pub(crate) mod pane;
pub(crate) mod panel;
pub(crate) mod texts;
pub(crate) mod workspace;

use std::cell::{Ref, RefCell};
use std::collections::HashSet;

use mh_protocol::agents::{
    Agent, BotListItem, BotSidebarOrder, Event as AgentEvent, Group, SchedulePreset, ScheduledTask,
    State as AgentsState, TaskSchedule, TaskTarget,
};
use mh_protocol::connectors::WatcherSource;
use mh_protocol::learning::Category;
use mh_protocol::settings::Avatar;
use mh_protocol::{AgentId, Event, GroupId};
use rune::TextEdit;

use crate::app::AppState;
use crate::settings::avatar_creator;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelTab {
    Bots,
    #[default]
    Deployed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BotViewTab {
    #[default]
    Chat,
    Scheduled,
    Memory,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BotGroupViewTab {
    #[default]
    Chat,
    Scheduled,
    Rules,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JoinedSelection {
    Bot(AgentId),
    BotGroup(GroupId),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverviewFilter {
    #[default]
    All,
    Bots,
    Groups,
}

#[derive(Default)]
pub struct BotEditorState {
    pub open: bool,
    pub editing_id: Option<AgentId>,
    pub name: TextEdit,
    pub role: TextEdit,
    pub avatar: Avatar,
    pub provider: String,
    pub model: String,
    pub effort: String,
    pub soul: TextEdit,
    pub instructions: TextEdit,
    pub folder: String,
    pub notifications: bool,
    pub provider_open: bool,
    pub model_query: TextEdit,
    pub folder_open: bool,
}

impl BotEditorState {
    pub fn open_new(&mut self, provider: &str, model: &str, effort: &str, folder: &str) {
        self.open = true;
        self.editing_id = None;
        self.name = TextEdit::default();
        self.role = TextEdit::default();
        self.avatar = Avatar {
            expression: "neutral".into(),
            shape: "flower".into(),
            color: "#b494f0".into(),
        };
        self.provider = if provider.is_empty() {
            "google".into()
        } else {
            provider.into()
        };
        self.model = model.into();
        self.effort = if effort.is_empty() {
            "high".into()
        } else {
            effort.into()
        };
        self.soul = TextEdit::default();
        self.instructions = TextEdit::default();
        self.folder = folder.into();
        self.notifications = true;
        self.provider_open = false;
        self.model_query = TextEdit::default();
        self.folder_open = false;
    }

    pub fn open_edit(&mut self, bot: &Agent) {
        self.open = true;
        self.editing_id = Some(bot.id.clone());
        self.name = TextEdit::new(bot.name.clone());
        let cfg = bot.bot.clone().unwrap_or_default();
        self.role = TextEdit::new(cfg.role);
        self.avatar = bot.bot_avatar();
        self.provider = bot.provider.clone();
        self.model = bot.model.clone().unwrap_or_default();
        self.effort = bot.effort.clone().unwrap_or_default();
        self.soul = TextEdit::new(cfg.soul);
        self.instructions = TextEdit::new(cfg.instructions);
        self.folder = bot.folder.clone();
        self.notifications = cfg.notifications;
        self.provider_open = false;
        self.model_query = TextEdit::default();
        self.folder_open = false;
    }

    pub fn close(&mut self) -> bool {
        let was = self.open;
        self.open = false;
        self.editing_id = None;
        self.provider_open = false;
        self.folder_open = false;
        was
    }
}

#[derive(Default)]
pub struct BotGroupEditorState {
    pub open: bool,
    pub editing_id: Option<GroupId>,
    pub name: TextEdit,
    pub folder: String,
    pub folder_open: bool,
    pub members: HashSet<AgentId>,
    pub rules: TextEdit,
    pub supervisor: Option<AgentId>,
    pub supervisor_open: bool,
    pub notifications: bool,
}

impl BotGroupEditorState {
    pub fn open_new(&mut self, default_folder: &str) {
        self.open = true;
        self.editing_id = None;
        self.name = TextEdit::default();
        self.folder = default_folder.into();
        self.folder_open = false;
        self.members.clear();
        self.rules = TextEdit::default();
        self.supervisor = None;
        self.supervisor_open = false;
        self.notifications = true;
    }

    pub fn open_edit(&mut self, group: &Group) {
        self.open = true;
        self.editing_id = Some(group.id.clone());
        self.name = TextEdit::new(group.name.clone());
        self.folder = group.project.clone().unwrap_or_default();
        self.folder_open = false;
        self.members = group.members.iter().cloned().collect();
        self.rules = TextEdit::new(group.rules.clone());
        self.supervisor = group.chief.clone();
        self.supervisor_open = false;
        self.notifications = group.notifications;
    }

    pub fn close(&mut self) -> bool {
        let was = self.open;
        self.open = false;
        self.editing_id = None;
        self.folder_open = false;
        self.supervisor_open = false;
        was
    }
}

#[derive(Default)]
pub struct TaskEditorState {
    pub open: bool,
    pub editing_id: Option<String>,
    pub target: Option<TaskTarget>,
    pub name: TextEdit,
    pub prompt: TextEdit,
    pub preset: SchedulePreset,
    pub days: HashSet<u8>,
    pub calendar_month: Option<(i32, u32)>,
    pub hour: u8,
    pub minute: u8,
    pub time_open: bool,
    pub timezone: String,
    pub timezone_open: bool,
    pub interval_hours: Option<u8>,
    pub window_start_hour: Option<u8>,
    pub window_end_hour: Option<u8>,
    pub assignees: HashSet<AgentId>,
    pub enabled: bool,
    pub notify: bool,
}

impl TaskEditorState {
    pub fn open_new(&mut self, target: TaskTarget) {
        self.open = true;
        self.editing_id = None;
        self.target = Some(target);
        self.name = TextEdit::default();
        self.prompt = TextEdit::default();
        self.preset = SchedulePreset::Weekdays;
        self.days = [0, 1, 2, 3, 4].into_iter().collect();
        self.calendar_month = None;
        self.hour = 9;
        self.minute = 0;
        self.time_open = false;
        self.timezone = texts::DEFAULT_TIMEZONE.into();
        self.timezone_open = false;
        self.interval_hours = None;
        self.window_start_hour = None;
        self.window_end_hour = None;
        self.assignees.clear();
        self.enabled = true;
        self.notify = true;
    }

    pub fn open_edit(&mut self, task: &ScheduledTask) {
        self.open = true;
        self.editing_id = Some(task.id.clone());
        self.target = Some(task.target.clone());
        self.name = TextEdit::new(task.name.clone());
        self.prompt = TextEdit::new(task.prompt.clone());
        self.preset = task.schedule.preset;
        self.days = if task.schedule.preset == SchedulePreset::Monthly {
            task.schedule
                .normalized_monthly_days()
                .into_iter()
                .collect()
        } else {
            task.schedule
                .days
                .iter()
                .copied()
                .filter(|&d| d <= 6)
                .collect()
        };
        self.hour = task.schedule.hour;
        self.minute = task.schedule.minute;
        self.calendar_month = None;
        self.time_open = false;
        self.timezone = if task.schedule.timezone.is_empty() {
            texts::DEFAULT_TIMEZONE.into()
        } else {
            task.schedule.timezone.clone()
        };
        self.timezone_open = false;
        self.interval_hours = task.schedule.interval_hours;
        self.window_start_hour = task.schedule.window_start_hour;
        self.window_end_hour = task.schedule.window_end_hour;
        self.assignees = match &task.target {
            TaskTarget::Group { assignees, .. } => assignees.iter().cloned().collect(),
            TaskTarget::Bot { .. } => HashSet::new(),
        };
        self.enabled = task.enabled;
        self.notify = task.notify;
    }

    pub fn close(&mut self) -> bool {
        let was = self.open;
        self.open = false;
        self.editing_id = None;
        self.time_open = false;
        self.timezone_open = false;
        self.calendar_month = None;
        was
    }

    pub fn schedule(&self) -> TaskSchedule {
        let mut days: Vec<u8> = if self.preset == SchedulePreset::Monthly {
            self.days
                .iter()
                .copied()
                .filter(|&d| (1..=31).contains(&d))
                .collect()
        } else {
            self.days.iter().copied().filter(|&d| d <= 6).collect()
        };
        days.sort_unstable();
        TaskSchedule {
            preset: self.preset,
            days,
            hour: self.hour,
            minute: self.minute,
            interval_hours: self.interval_hours,
            window_start_hour: self.window_start_hour,
            window_end_hour: self.window_end_hour,
            timezone: self.timezone.clone(),
        }
    }
}

#[derive(Default)]
pub struct TasksOverviewState {
    pub open: bool,
    pub filter: OverviewFilter,
    pub search: TextEdit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BotDragItem {
    TopGroup { id: GroupId, pinned: bool },
    LooseBot { id: AgentId, pinned: bool },
    GroupBot { bot_id: AgentId, group_id: GroupId },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BotDropHint {
    TopBefore { item: BotListItem, pinned: bool },
    TopAfter { item: BotListItem, pinned: bool },
    IntoGroup { group_id: GroupId },
    GroupMemberBefore { group_id: GroupId, bot_id: AgentId },
    GroupMemberAfter { group_id: GroupId, bot_id: AgentId },
    LeaveGroupToLoose,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingLeaveGroup {
    pub bot_id: AgentId,
    pub group_id: GroupId,
    pub target_group: Option<GroupId>,
    pub target_position: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BotModalSection {
    #[default]
    Tasks,
    Watchers,
    Learning,
    Rules,
    Identity,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LearningViewTab {
    #[default]
    Memories,
    Wiki,
}

#[derive(Default)]
pub struct BotWatcherEditorState {
    pub open: bool,
    pub editing_id: Option<String>,
    pub name: TextEdit,
    pub source: WatcherSource,
    pub connector: TextEdit,
    pub evaluator_agent: TextEdit,
    pub instructions: TextEdit,
    pub summarize: bool,
    pub enabled: bool,
}

impl BotWatcherEditorState {
    pub fn open_new(&mut self) {
        self.open = true;
        self.editing_id = None;
        self.name = TextEdit::default();
        self.source = WatcherSource::Slack;
        self.connector = TextEdit::default();
        self.evaluator_agent = TextEdit::new("triager");
        self.instructions = TextEdit::default();
        self.summarize = true;
        self.enabled = true;
    }

    pub fn open_edit(&mut self, w: &mh_protocol::connectors::Watcher) {
        self.open = true;
        self.editing_id = Some(w.id.clone());
        self.name = TextEdit::new(w.name.clone());
        self.source = w.source;
        self.connector = TextEdit::new(w.connector.clone());
        self.evaluator_agent = TextEdit::new(w.evaluator_agent.clone().unwrap_or_default());
        self.instructions = TextEdit::new(w.instructions.clone());
        self.summarize = w.summarize;
        self.enabled = w.enabled;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.editing_id = None;
    }
}

struct SidebarOrderCache {
    client_rev: u64,
    order_rev: u64,
    data: BotSidebarOrder,
    recomputes: u64,
}

fn event_affects_bot_order(event: &Event) -> bool {
    matches!(
        event,
        Event::Agents(
            AgentEvent::AgentUpserted(_)
                | AgentEvent::AgentRemoved { .. }
                | AgentEvent::AgentMessageUpserted { .. }
                | AgentEvent::GroupUpserted(_)
                | AgentEvent::GroupRemoved { .. }
                | AgentEvent::GroupMessageUpserted { .. }
                | AgentEvent::BotsOrderUpdated { .. }
        )
    )
}

#[derive(Default)]
pub struct BotsState {
    pub tab: PanelTab,
    pub joined: Option<JoinedSelection>,
    pub bot_tab: BotViewTab,
    pub group_tab: BotGroupViewTab,
    pub sidebar_search_open: bool,
    pub sidebar_search: TextEdit,
    pub right_sidebar_open: bool,
    pub floating_agents_open: bool,
    pub floating_agents_hovered: Option<AgentId>,
    pub floating_agents_focused: Option<AgentId>,
    pub bot_modal: Option<BotModalSection>,
    pub learning_popover: Option<AgentId>,
    pub learning_popover_tab: LearningViewTab,
    pub group_tasks_modal: bool,
    pub learning_tab: LearningViewTab,
    pub memory_category: Category,
    pub memory_input: TextEdit,
    pub wiki_title_input: TextEdit,
    pub wiki_content_input: TextEdit,
    pub bot_rules_draft: Option<(AgentId, TextEdit)>,
    pub watcher_editor: BotWatcherEditorState,
    pub editing_memory: Option<(String, TextEdit)>,
    pub editing_wiki_id: Option<String>,
    pub confirm_delete_bot: Option<AgentId>,
    pub pending_delete_bot: Option<AgentId>,
    pub header_provider_open: bool,
    pub header_model_query: TextEdit,
    pub header_more_open: bool,
    pub add_menu_open: bool,
    pub group_rules_draft: Option<(GroupId, TextEdit)>,
    pub collapsed_bot_groups: HashSet<GroupId>,
    pub joined_source_group: Option<GroupId>,
    pub active_drag: Option<BotDragItem>,
    pub drop_hint: Option<BotDropHint>,
    pub pending_leave: Option<PendingLeaveGroup>,
    pub bot_editor: BotEditorState,
    pub group_editor: BotGroupEditorState,
    pub task_editor: TaskEditorState,
    pub task_history: Option<String>,
    pub tasks_overview: TasksOverviewState,
    order_rev: u64,
    non_order_client_rev: Option<u64>,
    sidebar_order_cache: RefCell<Option<SidebarOrderCache>>,
}

impl BotsState {
    pub fn invalidate_order_cache(&mut self) {
        self.order_rev = self.order_rev.wrapping_add(1);
        self.non_order_client_rev = None;
    }

    pub fn note_poll_events(&mut self, events: &[Event], client_rev: u64, saw_snapshot: bool) {
        if saw_snapshot || events.is_empty() || events.iter().any(event_affects_bot_order) {
            self.invalidate_order_cache();
        } else {
            self.non_order_client_rev = Some(client_rev);
        }
    }

    pub(crate) fn sidebar_order(
        &self,
        agents: &AgentsState,
        client_rev: u64,
    ) -> Ref<'_, BotSidebarOrder> {
        let hit = {
            let cache = self.sidebar_order_cache.borrow();
            cache.as_ref().is_some_and(|c| {
                c.order_rev == self.order_rev
                    && (c.client_rev == client_rev || self.non_order_client_rev == Some(client_rev))
            })
        };
        if !hit {
            let data = agents.bot_sidebar_order();
            let mut cache = self.sidebar_order_cache.borrow_mut();
            let recomputes = cache.as_ref().map_or(0, |c| c.recomputes).wrapping_add(1);
            *cache = Some(SidebarOrderCache {
                client_rev,
                order_rev: self.order_rev,
                data,
                recomputes,
            });
        }
        Ref::map(self.sidebar_order_cache.borrow(), |c| {
            &c.as_ref().unwrap().data
        })
    }

    #[cfg(test)]
    pub(crate) fn sidebar_order_recomputes(&self) -> u64 {
        self.sidebar_order_cache
            .borrow()
            .as_ref()
            .map_or(0, |c| c.recomputes)
    }

    pub fn close_joined(&mut self) {
        self.joined = None;
        self.joined_source_group = None;
        self.header_provider_open = false;
        self.header_more_open = false;
        self.floating_agents_open = false;
        self.floating_agents_hovered = None;
        self.floating_agents_focused = None;
        self.add_menu_open = false;
        self.learning_popover = None;
        self.editing_memory = None;
        self.editing_wiki_id = None;
        self.confirm_delete_bot = None;
        self.group_tasks_modal = false;
    }

    pub fn open_bot(&mut self, id: AgentId) {
        self.open_bot_from_group(id, None);
    }

    pub fn open_bot_from_group(&mut self, id: AgentId, group_id: Option<GroupId>) {
        self.tab = PanelTab::Bots;
        self.joined = Some(JoinedSelection::Bot(id));
        self.joined_source_group = group_id;
        self.bot_tab = BotViewTab::Chat;
        self.header_provider_open = false;
        self.header_more_open = false;
        self.floating_agents_open = false;
        self.floating_agents_hovered = None;
        self.floating_agents_focused = None;
        self.add_menu_open = false;
        self.learning_popover = None;
        self.editing_memory = None;
        self.editing_wiki_id = None;
        self.confirm_delete_bot = None;
        self.group_tasks_modal = false;
    }

    pub fn open_group(&mut self, id: GroupId) {
        self.tab = PanelTab::Bots;
        self.joined = Some(JoinedSelection::BotGroup(id));
        self.joined_source_group = None;
        self.group_tab = BotGroupViewTab::Chat;
        self.header_more_open = false;
        self.floating_agents_open = false;
        self.floating_agents_hovered = None;
        self.floating_agents_focused = None;
        self.add_menu_open = false;
        self.learning_popover = None;
        self.group_tasks_modal = false;
    }
}

pub fn has_joined_pane(s: &AppState) -> bool {
    if !s.nav.panel_open || s.panel.bots.tab != PanelTab::Bots {
        return false;
    }
    match &s.panel.bots.joined {
        Some(JoinedSelection::Bot(id)) => s.client.state().agents.bots().any(|b| b.id == *id),
        Some(JoinedSelection::BotGroup(id)) => {
            s.client.state().agents.bot_groups().any(|g| g.id == *id)
        }
        None => false,
    }
}

pub fn open_new_bot_modal(s: &mut AppState) {
    let settings = &s.client.state().settings;
    let provider = crate::ui::canonical_provider_id(&settings.chief.provider).to_owned();
    let model = settings
        .providers
        .iter()
        .find(|p| crate::ui::canonical_provider_id(&p.id) == provider)
        .map(|p| p.default_model.clone())
        .unwrap_or_default();
    let effort = settings.chief.effort.clone();
    let folder = settings
        .projects
        .first()
        .map(|p| p.id.clone())
        .unwrap_or_else(|| "sonata".into());
    s.panel
        .bots
        .bot_editor
        .open_new(&provider, &model, &effort, &folder);
    let av = s.panel.bots.bot_editor.avatar.clone();
    avatar_creator::sync_avatar_state(s, &av);
}

pub fn open_edit_bot_modal(s: &mut AppState, bot: &Agent) {
    s.panel.bots.bot_editor.open_edit(bot);
    let av = s.panel.bots.bot_editor.avatar.clone();
    avatar_creator::sync_avatar_state(s, &av);
}

pub fn open_new_group_modal(s: &mut AppState) {
    let folder = s
        .client
        .state()
        .settings
        .projects
        .first()
        .map(|p| p.id.clone())
        .unwrap_or_else(|| "sonata".into());
    s.panel.bots.group_editor.open_new(&folder);
}
