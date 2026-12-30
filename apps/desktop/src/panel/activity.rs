use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use mh_protocol::AgentId;
use mh_protocol::agents::Status;
use mh_protocol::history::AgentActivityResponse;
use rune::{LiveText, Tx};

use super::drawer::ActivityItemRef;
use crate::app::{AppState, Drawer};

const MAX_CACHED_AGENTS: usize = 24;
const ERROR_RETRY_BACKOFF: Duration = Duration::from_secs(2);

struct LoadedActivity {
    agent_id: AgentId,
    requested_rev: u32,
    result: Result<AgentActivityResponse, String>,
}

struct ActiveGroupCache {
    entries_generation: u64,
    agent_id: AgentId,
    status: Status,
    messages_hash: u64,
    group: Option<(String, Vec<ActivityItemRef>)>,
}

pub struct ActivityState {
    entries: HashMap<AgentId, AgentActivityResponse>,
    entries_generation: u64,
    fetched_rev: HashMap<AgentId, u32>,
    failed_at: HashMap<AgentId, (u32, Instant)>,
    lru: VecDeque<AgentId>,
    loading: HashSet<AgentId>,
    expanded_tools: HashSet<String>,
    expanded_thinking: HashSet<String>,
    group_overrides: HashMap<String, bool>,
    thinking_timer: LiveText,
    last_thinking_tenths: Option<(String, i64)>,
    group_timer: LiveText,
    last_group_tenths: Option<(String, i64)>,
    active_group_cache: Option<ActiveGroupCache>,
    done_tx: Sender<LoadedActivity>,
    done_rx: Receiver<LoadedActivity>,
}

impl Default for ActivityState {
    fn default() -> Self {
        let (done_tx, done_rx) = channel();
        Self {
            entries: HashMap::new(),
            entries_generation: 0,
            fetched_rev: HashMap::new(),
            failed_at: HashMap::new(),
            lru: VecDeque::new(),
            loading: HashSet::new(),
            expanded_tools: HashSet::new(),
            expanded_thinking: HashSet::new(),
            group_overrides: HashMap::new(),
            thinking_timer: LiveText::new("0.0s"),
            last_thinking_tenths: None,
            group_timer: LiveText::new("0.0s"),
            last_group_tenths: None,
            active_group_cache: None,
            done_tx,
            done_rx,
        }
    }
}

impl ActivityState {
    pub fn get(&self, agent_id: &str) -> Option<&AgentActivityResponse> {
        self.entries.get(agent_id)
    }

    pub fn entries_generation(&self) -> u64 {
        self.entries_generation
    }

    pub fn thinking_timer_live(&self) -> &LiveText {
        &self.thinking_timer
    }

    pub fn group_timer_live(&self) -> &LiveText {
        &self.group_timer
    }

    pub fn seed(&mut self, agent_id: impl Into<AgentId>, data: AgentActivityResponse) {
        let id = agent_id.into();
        let rev = data.revision.min(u32::MAX as u64) as u32;
        self.entries.insert(id.clone(), data);
        self.entries_generation = self.entries_generation.wrapping_add(1);
        self.fetched_rev.insert(id.clone(), rev);
        self.failed_at.remove(&id);
        self.touch_lru(&id);
    }

    pub fn is_tool_expanded(&self, key: &str) -> bool {
        self.expanded_tools.contains(key)
    }

    pub fn toggle_tool(&mut self, key: String) {
        if !self.expanded_tools.remove(&key) {
            self.expanded_tools.insert(key);
        }
    }

    pub fn is_thinking_expanded(&self, key: &str) -> bool {
        self.expanded_thinking.contains(key)
    }

    pub fn toggle_thinking(&mut self, key: String) {
        if !self.expanded_thinking.remove(&key) {
            self.expanded_thinking.insert(key);
        }
    }

    pub fn group_override(&self, key: &str) -> Option<bool> {
        self.group_overrides.get(key).copied()
    }

    pub fn set_group_override(&mut self, key: String, expanded: bool) {
        self.group_overrides.insert(key, expanded);
    }

    fn touch_lru(&mut self, id: &str) {
        self.lru.retain(|k| k != id);
        self.lru.push_back(id.to_owned());
    }

    pub fn prune_if_needed(&mut self, keep_id: &str) {
        while self.entries.len() > MAX_CACHED_AGENTS {
            let Some(evict) = self.lru.pop_front() else {
                break;
            };
            if evict == keep_id {
                self.lru.push_back(evict);
                break;
            }
            self.entries.remove(&evict);
            self.entries_generation = self.entries_generation.wrapping_add(1);
            self.fetched_rev.remove(&evict);
            self.failed_at.remove(&evict);
            let prefix = format!("{evict}:");
            self.expanded_tools.retain(|k| !k.starts_with(&prefix));
            self.expanded_thinking.retain(|k| !k.starts_with(&prefix));
            self.group_overrides.retain(|k, _| !k.starts_with(&prefix));
            if self
                .active_group_cache
                .as_ref()
                .is_some_and(|cache| cache.agent_id == evict)
            {
                self.active_group_cache = None;
            }
        }
    }

    fn should_fetch(&self, agent_id: &str, rev: u32, now: Instant) -> bool {
        if self.loading.contains(agent_id) {
            return false;
        }
        if self.entries.contains_key(agent_id)
            && self
                .fetched_rev
                .get(agent_id)
                .copied()
                .is_some_and(|r| r >= rev)
        {
            return false;
        }
        if let Some(&(failed_rev, at)) = self.failed_at.get(agent_id)
            && failed_rev == rev
            && now.saturating_duration_since(at) < ERROR_RETRY_BACKOFF
        {
            return false;
        }
        true
    }
}

pub fn format_activity_duration_ms(ms: i64) -> String {
    let clamped = ms.max(0);
    if clamped < 10_000 {
        format!("{:.1}s", clamped as f64 / 1000.0)
    } else if clamped < 60_000 {
        format!("{}s", clamped / 1000)
    } else {
        let secs = clamped / 1000;
        format!("{}m {:02}s", secs / 60, secs % 60)
    }
}

pub fn poll(s: &mut AppState, _tx: &mut Tx) -> bool {
    let mut changed = false;
    let now_instant = Instant::now();
    while let Ok(loaded) = s.panel.activity.done_rx.try_recv() {
        s.panel.activity.loading.remove(&loaded.agent_id);
        match loaded.result {
            Ok(data) => {
                let keep = loaded.agent_id.clone();
                let rev = loaded
                    .requested_rev
                    .max(data.revision.min(u32::MAX as u64) as u32);
                s.panel
                    .activity
                    .entries
                    .insert(loaded.agent_id.clone(), data);
                s.panel.activity.entries_generation =
                    s.panel.activity.entries_generation.wrapping_add(1);
                s.panel
                    .activity
                    .fetched_rev
                    .insert(loaded.agent_id.clone(), rev);
                s.panel.activity.failed_at.remove(&loaded.agent_id);
                s.panel.activity.touch_lru(&loaded.agent_id);
                s.panel.activity.prune_if_needed(&keep);
                changed = true;
            }
            Err(_) => {
                s.panel
                    .activity
                    .failed_at
                    .insert(loaded.agent_id, (loaded.requested_rev, now_instant));
            }
        }
    }

    let open_deployed = match &s.nav.drawer {
        Some(Drawer::Inspector(id)) => s
            .client
            .state()
            .agents
            .agents
            .iter()
            .find(|a| &a.id == id && !a.is_bot())
            .map(|a| (a.id.clone(), a.activity_rev, a.status)),
        None => None,
    };

    // Keep the active thinking segment and latest active activity group timers
    // scoped to their own started_at intervals without rebuilding views or hashing `now`.
    if s.frozen_now.is_none()
        && !s.disconnected()
        && let Some((ref agent_id, _, status)) = open_deployed
        && matches!(status, Status::Planning | Status::Running)
        && s.panel.activity.entries.contains_key(agent_id)
    {
        let messages_hash = s
            .client
            .state()
            .agents
            .agents
            .iter()
            .find(|a| a.id == *agent_id)
            .map_or(0, |a| {
                let mut h = DefaultHasher::new();
                for msg in &a.messages {
                    msg.id.hash(&mut h);
                }
                h.finish()
            });
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);

        if let Some(active_seg) = s.panel.activity.entries.get(agent_id).and_then(|entry| {
            entry.thinking.iter().rfind(|seg| {
                super::drawer::effective_thinking_active(seg.active, status) && seg.started_at > 0
            })
        }) {
            let elapsed_ms = (now_ms - active_seg.started_at).max(0);
            let tenths = elapsed_ms / 100;
            let same = s
                .panel
                .activity
                .last_thinking_tenths
                .as_ref()
                .is_some_and(|(id, t)| id == &active_seg.id && *t == tenths);
            if !same {
                s.panel
                    .activity
                    .thinking_timer
                    .set(format_activity_duration_ms(elapsed_ms));
                s.panel.activity.last_thinking_tenths = Some((active_seg.id.clone(), tenths));
            }
        } else {
            s.panel.activity.last_thinking_tenths = None;
        }

        let entries_gen = s.panel.activity.entries_generation;
        if s.panel
            .activity
            .active_group_cache
            .as_ref()
            .is_some_and(|c| c.agent_id != *agent_id)
        {
            s.panel.activity.last_thinking_tenths = None;
            s.panel.activity.last_group_tenths = None;
        }
        let cache_hit = s
            .panel
            .activity
            .active_group_cache
            .as_ref()
            .is_some_and(|c| {
                c.entries_generation == entries_gen
                    && c.agent_id == *agent_id
                    && c.status == status
                    && c.messages_hash == messages_hash
            });
        if !cache_hit {
            let computed = s
                .client
                .state()
                .agents
                .agents
                .iter()
                .find(|a| a.id == *agent_id)
                .zip(s.panel.activity.entries.get(agent_id))
                .and_then(|(agent, entry)| super::drawer::latest_active_group(agent, entry));
            s.panel.activity.active_group_cache = Some(ActiveGroupCache {
                entries_generation: entries_gen,
                agent_id: agent_id.clone(),
                status,
                messages_hash,
                group: computed,
            });
        }

        let group_duration = s
            .panel
            .activity
            .active_group_cache
            .as_ref()
            .and_then(|c| c.group.as_ref())
            .zip(s.panel.activity.entries.get(agent_id))
            .and_then(|((group_id, items), entry)| {
                super::drawer::group_duration_ms(entry, items, now_ms, status)
                    .map(|ms| (group_id.as_str(), ms))
            });
        if let Some((group_id, elapsed_ms)) = group_duration {
            let tenths = elapsed_ms / 100;
            let same = s
                .panel
                .activity
                .last_group_tenths
                .as_ref()
                .is_some_and(|(id, t)| id == group_id && *t == tenths);
            if !same {
                s.panel
                    .activity
                    .group_timer
                    .set(format_activity_duration_ms(elapsed_ms));
                s.panel.activity.last_group_tenths = Some((group_id.to_owned(), tenths));
            }
        } else {
            s.panel.activity.last_group_tenths = None;
        }
    } else {
        s.panel.activity.last_thinking_tenths = None;
        s.panel.activity.last_group_tenths = None;
    }

    if s.client.endpoint().is_none() || s.disconnected() {
        return changed;
    }

    if let Some((agent_id, rev, _)) = open_deployed
        && s.panel.activity.should_fetch(&agent_id, rev, now_instant)
    {
        let read = s.client.agent_activity_reader(&agent_id);
        let done = s.panel.activity.done_tx.clone();
        let waker = s.waker_clone();
        let id_bg = agent_id.clone();
        s.panel.activity.loading.insert(agent_id.clone());
        if thread::Builder::new()
            .name("mh-agent-activity".into())
            .spawn(move || {
                let result = read().map_err(|e| e.to_string());
                let _ = done.send(LoadedActivity {
                    agent_id: id_bg,
                    requested_rev: rev,
                    result,
                });
                if let Some(wake) = waker {
                    wake();
                }
            })
            .is_err()
        {
            s.panel.activity.loading.remove(&agent_id);
            s.panel
                .activity
                .failed_at
                .insert(agent_id, (rev, now_instant));
        }
    }

    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_backoff_and_revision_skew_prevent_spin_loop_refetches() {
        let mut state = ActivityState::default();
        let t0 = Instant::now();

        // First fetch is allowed
        assert!(state.should_fetch("milo", 1, t0));

        // After an error on rev 1, immediate retries are blocked by backoff
        state.failed_at.insert("milo".into(), (1, t0));
        assert!(!state.should_fetch("milo", 1, t0 + Duration::from_millis(500)));
        // A newer rev bypasses stale-rev error backoff immediately
        assert!(state.should_fetch("milo", 2, t0 + Duration::from_millis(500)));
        // After backoff expires, same rev retries cleanly
        assert!(state.should_fetch("milo", 1, t0 + ERROR_RETRY_BACKOFF));

        // Revision skew: disk returned revision 5 while WS snapshot still says rev 3 -> fresh, no refetch loop!
        state.seed(
            "milo",
            AgentActivityResponse {
                agent_id: "milo".into(),
                revision: 5,
                ..AgentActivityResponse::default()
            },
        );
        assert!(!state.should_fetch("milo", 3, t0));
        assert!(!state.should_fetch("milo", 5, t0));
        assert!(state.should_fetch("milo", 6, t0));
    }
}
