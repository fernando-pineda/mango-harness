use std::collections::{HashMap, HashSet};

use mh_protocol::agents::{Agent, BotListItem, Group, ScheduledTask, State, Status};
use mh_protocol::{AgentId, GroupId};

#[derive(Default)]
pub(crate) struct WorkspaceIndex {
    client_epoch: u64,
    roster_rev: u64,
    schedules_rev: u64,
    initialized: bool,
    pub(crate) agent_idx: HashMap<AgentId, usize>,
    pub(crate) group_idx: HashMap<GroupId, usize>,
    pub(crate) children_by_parent: HashMap<AgentId, Vec<usize>>,
    pub(crate) working_bot_ids: HashSet<AgentId>,
    pub(crate) has_any_working_bot: bool,
    pub(crate) has_any_working_deployed: bool,
    pub(crate) pinned_top3: Vec<usize>,
    pub(crate) ordered_pinned: Vec<BotListItem>,
    pub(crate) ordered_unpinned: Vec<BotListItem>,
    pub(crate) group_members: HashMap<GroupId, Vec<usize>>,
    pub(crate) next_task_by_bot: HashMap<AgentId, usize>,
}

impl WorkspaceIndex {
    pub(crate) fn ensure(
        &mut self,
        client_epoch: u64,
        roster_rev: u64,
        schedules_rev: u64,
        agents: &State,
    ) {
        let roster_dirty =
            !self.initialized || self.client_epoch != client_epoch || self.roster_rev != roster_rev;
        let schedules_dirty = roster_dirty || self.schedules_rev != schedules_rev;
        if !roster_dirty && !schedules_dirty {
            return;
        }

        if roster_dirty {
            self.rebuild_roster(agents);
        }
        if schedules_dirty {
            self.rebuild_schedules(agents);
        }
        self.client_epoch = client_epoch;
        self.roster_rev = roster_rev;
        self.schedules_rev = schedules_rev;
        self.initialized = true;
    }

    fn rebuild_roster(&mut self, state: &State) {
        self.agent_idx.clear();
        self.group_idx.clear();
        self.children_by_parent.clear();
        self.working_bot_ids.clear();
        self.pinned_top3.clear();
        self.group_members.clear();
        self.has_any_working_bot = false;
        self.has_any_working_deployed = false;

        let n = state.agents.len();
        self.agent_idx.reserve(n);
        for (idx, a) in state.agents.iter().enumerate() {
            self.agent_idx.insert(a.id.clone(), idx);
        }

        self.group_idx.reserve(state.groups.len());
        for (idx, g) in state.groups.iter().enumerate() {
            self.group_idx.insert(g.id.clone(), idx);
        }

        // Collect bots, pinned top 3, children_by_parent, and working_bot_ids in one O(A) pass.
        for (idx, a) in state.agents.iter().enumerate() {
            let working = matches!(a.status, Status::Planning | Status::Running);
            if a.is_bot() {
                if a.is_bot_pinned() && self.pinned_top3.len() < 3 {
                    self.pinned_top3.push(idx);
                }
                if working {
                    self.has_any_working_bot = true;
                    self.working_bot_ids.insert(a.id.clone());
                }
            } else if a.is_active_in_panel() {
                if let Some(pid) = &a.parent {
                    self.children_by_parent
                        .entry(pid.clone())
                        .or_default()
                        .push(idx);
                }
                if working {
                    self.has_any_working_deployed = true;
                    let mut parent = a.parent.as_deref();
                    let mut depth = 0usize;
                    while let Some(pid) = parent {
                        depth += 1;
                        if depth > n {
                            break;
                        }
                        if let Some(&pidx) = self.agent_idx.get(pid) {
                            let pa = &state.agents[pidx];
                            if pa.is_bot() {
                                self.working_bot_ids.insert(pa.id.clone());
                            }
                            parent = pa.parent.as_deref();
                        } else {
                            break;
                        }
                    }
                }
            }
        }

        // Precompute group member bot indices for every bot group.
        // Build lowercase name -> bot idx map once so group member matching is O(1).
        let mut bot_by_name_lower: HashMap<String, usize> = HashMap::new();
        for (idx, a) in state.agents.iter().enumerate() {
            if a.is_bot() {
                bot_by_name_lower
                    .entry(a.name.to_lowercase())
                    .or_insert(idx);
            }
        }
        for group in state.bot_groups() {
            let mut members = Vec::with_capacity(group.members.len());
            let mut seen = HashSet::with_capacity(group.members.len());
            for member_ref in &group.members {
                let found = self
                    .agent_idx
                    .get(member_ref)
                    .copied()
                    .filter(|&i| state.agents[i].is_bot())
                    .or_else(|| {
                        let lower = member_ref.to_lowercase();
                        bot_by_name_lower.get(&lower).copied()
                    });
                if let Some(idx) = found
                    && seen.insert(idx)
                {
                    members.push(idx);
                }
            }
            self.group_members.insert(group.id.clone(), members);
        }

        self.ordered_pinned = state.ordered_bot_items(true);
        self.ordered_unpinned = state.ordered_bot_items(false);
    }

    fn rebuild_schedules(&mut self, state: &State) {
        self.next_task_by_bot.clear();
        if state.scheduled_tasks.is_empty() {
            return;
        }
        // Map each enabled task to the bots it applies to in one pass over tasks.
        for (task_idx, task) in state.scheduled_tasks.iter().enumerate() {
            if !task.enabled {
                continue;
            }
            let key = task.next_run_at.unwrap_or(i64::MAX);
            match &task.target {
                mh_protocol::agents::TaskTarget::Bot { bot_id } => {
                    let target_idx = self.agent_idx.get(bot_id).copied().or_else(|| {
                        state
                            .agents
                            .iter()
                            .position(|a| a.is_bot() && a.name.eq_ignore_ascii_case(bot_id))
                    });
                    if let Some(bidx) = target_idx
                        && state.agents[bidx].is_bot()
                    {
                        self.record_next_task(&state.agents[bidx].id, task_idx, key, state);
                    }
                }
                mh_protocol::agents::TaskTarget::Group {
                    group_id,
                    assignees,
                } => {
                    if let Some(members) = self.group_members.get(group_id).cloned() {
                        for bidx in members {
                            let bot = &state.agents[bidx];
                            let assigned = assignees.is_empty()
                                || assignees.iter().any(|assignee| {
                                    bot.id == *assignee || bot.name.eq_ignore_ascii_case(assignee)
                                });
                            if assigned {
                                self.record_next_task(&bot.id, task_idx, key, state);
                            }
                        }
                    }
                }
            }
        }
    }

    fn record_next_task(&mut self, bot_id: &str, task_idx: usize, key: i64, state: &State) {
        let replace = match self.next_task_by_bot.get(bot_id) {
            None => true,
            Some(&prev_idx) => {
                let prev_key = state.scheduled_tasks[prev_idx]
                    .next_run_at
                    .unwrap_or(i64::MAX);
                key < prev_key
            }
        };
        if replace {
            self.next_task_by_bot.insert(bot_id.to_owned(), task_idx);
        }
    }

    pub(crate) fn agent<'a>(&self, state: &'a State, id: &str) -> Option<&'a Agent> {
        self.agent_idx.get(id).and_then(|&i| state.agents.get(i))
    }

    pub(crate) fn group<'a>(&self, state: &'a State, id: &str) -> Option<&'a Group> {
        self.group_idx.get(id).and_then(|&i| state.groups.get(i))
    }

    pub(crate) fn is_bot_working(&self, bot_id: &str) -> bool {
        self.working_bot_ids.contains(bot_id)
    }

    pub(crate) fn has_working_child(&self, state: &State, bot_id: &str) -> bool {
        self.children_by_parent.get(bot_id).is_some_and(|indices| {
            indices.iter().any(|&i| {
                state
                    .agents
                    .get(i)
                    .is_some_and(|a| matches!(a.status, Status::Planning | Status::Running))
            })
        })
    }

    pub(crate) fn next_task<'a>(
        &self,
        state: &'a State,
        bot_id: &str,
    ) -> Option<&'a ScheduledTask> {
        self.next_task_by_bot
            .get(bot_id)
            .and_then(|&i| state.scheduled_tasks.get(i))
    }
}
