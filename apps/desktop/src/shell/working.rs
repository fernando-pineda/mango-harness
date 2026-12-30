use std::cell::Cell;
use std::rc::Rc;

use mh_protocol::agents::{Agent, Status};
use mh_protocol::chat::ChiefActivity;
use rune::{Anim, Color, Curve, El, Live, LiveRev, LiveText, Transition, Tx, row, text};

use super::texts;
use crate::app::{AppState, Drawer};
use crate::theme::{self, Tokens};
use crate::ui::{self, mono};

pub const LINE: &str = "chief-working";
const PATIENCE_SECS: f64 = 1.0;
const DOTS_TICK_SECS: f64 = crate::app::ANIM_TICK_SECS;
const APPEAR: Curve = Curve::tween(0.15, rune::Easing::EASE);

pub struct Working {
    pub since: Option<f64>,
    pub shown: bool,
    pub shown_at: Option<f64>,
    pub elapsed: f64,
    pub step: u64,
    pub last_activity: Option<ChiefActivity>,
    pub agent_since: Option<f64>,
    pub agent_elapsed: f64,
    pub agent_step: u64,
    chief_wake_armed: bool,
    agent_wake_armed: bool,
    chief_dots_rev: LiveRev,
    agent_dots_rev: LiveRev,
    chief_step_live: Rc<Cell<u64>>,
    agent_step_live: Rc<Cell<u64>>,
    chief_timer: LiveText,
    agent_timer: LiveText,
    chief_color: Live<Color>,
    agent_color: Live<Color>,
}

impl Default for Working {
    fn default() -> Self {
        let base = theme::tokens(true).board.text_secondary;
        Self {
            since: None,
            shown: false,
            shown_at: None,
            elapsed: 0.0,
            step: 0,
            last_activity: None,
            agent_since: None,
            agent_elapsed: 0.0,
            agent_step: 0,
            chief_wake_armed: false,
            agent_wake_armed: false,
            chief_dots_rev: LiveRev::new(),
            agent_dots_rev: LiveRev::new(),
            chief_step_live: Rc::new(Cell::new(0)),
            agent_step_live: Rc::new(Cell::new(0)),
            chief_timer: LiveText::new("0.0s"),
            agent_timer: LiveText::new("0.0s"),
            chief_color: Live::new(base),
            agent_color: Live::new(base),
        }
    }
}

impl Working {
    pub(crate) fn agent_spinner_live(&self) -> (&LiveRev, &Rc<Cell<u64>>) {
        (&self.agent_dots_rev, &self.agent_step_live)
    }

    pub(crate) fn agent_shimmer_live(&self) -> &Live<Color> {
        &self.agent_color
    }

    pub(crate) fn agent_timer_live(&self) -> &LiveText {
        &self.agent_timer
    }
}

pub fn is_agent_working(agent: &Agent) -> bool {
    matches!(agent.status, Status::Planning | Status::Running)
}

#[cfg(test)]
pub fn has_working_subagent(agents: &mh_protocol::agents::State, bot_id: &str) -> bool {
    agents.agents.iter().any(|agent| {
        if agent.id == bot_id
            || agent.is_bot()
            || !agent.is_active_in_panel()
            || !is_agent_working(agent)
        {
            return false;
        }
        let mut parent = agent.parent.as_deref();
        let mut depth = 0usize;
        while let Some(pid) = parent {
            if pid == bot_id {
                return true;
            }
            depth += 1;
            if depth >= agents.agents.len() {
                break;
            }
            parent = agents
                .agents
                .iter()
                .find(|a| a.id == pid)
                .and_then(|a| a.parent.as_deref());
        }
        false
    })
}

#[cfg(test)]
pub fn is_bot_working(agents: &mh_protocol::agents::State, bot: &Agent) -> bool {
    is_agent_working(bot) || has_working_subagent(agents, &bot.id)
}

pub fn is_bot_working_indexed(s: &AppState, bot_id: &str) -> bool {
    s.workspace_index().is_bot_working(bot_id)
}

pub fn has_visible_running_watcher(s: &AppState) -> bool {
    if s.frozen_now.is_some()
        || !s.visible
        || !s.ready
        || s.nav.bots_v2
        || s.nav.journeys.is_some()
        || s.nav.settings.is_some()
        || s.disconnected()
    {
        return false;
    }
    s.shell.watchers_open && !super::watchers::running_watchers(s).is_empty()
}

#[cfg(test)]
pub fn set_watchers_open(s: &mut AppState, open: bool) {
    s.shell.watchers_open = open;
}

pub fn has_visible_working_agent(s: &AppState) -> bool {
    if s.frozen_now.is_some()
        || !s.visible
        || !s.ready
        || s.nav.journeys.is_some()
        || s.nav.settings.is_some()
        || s.disconnected()
    {
        return false;
    }
    let state = s.client.state();
    if !s.nav.bots_v2
        && state
            .chat
            .chief_subagents
            .iter()
            .any(|sub| sub.status == mh_protocol::chat::SubagentRunStatus::Running)
    {
        return true;
    }
    let idx = s.workspace_index();
    if s.nav.bots_v2 {
        if idx.has_any_working_bot {
            return true;
        }
        match crate::panel::bots::workspace::active_selection(s) {
            Some(crate::panel::bots::workspace::ActiveTarget::Bot(bot))
                if idx.has_working_child(&state.agents, &bot.id) =>
            {
                return true;
            }
            Some(crate::panel::bots::workspace::ActiveTarget::Group(group))
                if idx.group_members.get(&group.id).is_some_and(|members| {
                    members.iter().any(|&i| {
                        state
                            .agents
                            .agents
                            .get(i)
                            .is_some_and(|b| idx.has_working_child(&state.agents, &b.id))
                    })
                }) =>
            {
                return true;
            }
            _ => {}
        }
    }
    if s.nav.panel_open {
        match s.panel.bots.tab {
            crate::panel::bots::PanelTab::Deployed => {
                if idx.has_any_working_deployed {
                    return true;
                }
            }
            crate::panel::bots::PanelTab::Bots => {
                if !idx.working_bot_ids.is_empty() {
                    return true;
                }
                if let Some(joined) = &s.panel.bots.joined {
                    match joined {
                        crate::panel::bots::JoinedSelection::Bot(id) => {
                            if idx.has_working_child(&state.agents, id) {
                                return true;
                            }
                        }
                        crate::panel::bots::JoinedSelection::BotGroup(gid) => {
                            if idx.group_members.get(gid).is_some_and(|members| {
                                members.iter().any(|&i| {
                                    state.agents.agents.get(i).is_some_and(|b| {
                                        idx.has_working_child(&state.agents, &b.id)
                                    })
                                })
                            }) {
                                return true;
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(Drawer::Inspector(id)) = &s.nav.drawer
        && (idx.agent(&state.agents, id).is_some_and(is_agent_working)
            || idx.has_working_child(&state.agents, id))
    {
        return true;
    }
    false
}

// True only when a mounted status line reads `agent_color` / `agent_timer` (`agent_activity_row`
// or deployed-agent drawer activity). Keeping `agent_color.snap` / `agent_timer.set` gated on
// this preserves Rune's active-shape splice fast path when only avatars/spinners are visible.
fn has_visible_agent_status_line(s: &AppState) -> bool {
    let state = s.client.state();
    let idx = s.workspace_index();
    if let Some(Drawer::Inspector(id)) = &s.nav.drawer
        && (idx.agent(&state.agents, id).is_some_and(is_agent_working)
            || idx.has_working_child(&state.agents, id))
    {
        return true;
    }
    if s.nav.bots_v2 {
        return match crate::panel::bots::workspace::active_selection(s) {
            Some(crate::panel::bots::workspace::ActiveTarget::Bot(bot)) => is_agent_working(bot),
            Some(crate::panel::bots::workspace::ActiveTarget::Group(group)) => {
                idx.group_members.get(&group.id).is_some_and(|members| {
                    members.iter().any(|&i| {
                        state
                            .agents
                            .agents
                            .get(i)
                            .is_some_and(|b| !b.is_bot_paused() && is_agent_working(b))
                    })
                })
            }
            None => false,
        };
    }
    if s.nav.panel_open
        && matches!(s.panel.bots.tab, crate::panel::bots::PanelTab::Bots)
        && let Some(joined) = &s.panel.bots.joined
    {
        return match joined {
            crate::panel::bots::JoinedSelection::Bot(id) => {
                idx.agent(&state.agents, id).is_some_and(is_agent_working)
            }
            crate::panel::bots::JoinedSelection::BotGroup(gid) => {
                idx.group_members.get(gid).is_some_and(|members| {
                    members.iter().any(|&i| {
                        state
                            .agents
                            .agents
                            .get(i)
                            .is_some_and(|b| !b.is_bot_paused() && is_agent_working(b))
                    })
                })
            }
        };
    }
    false
}

pub fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    if s.client.state().chat.chief_subagents.is_empty() {
        s.shell.chief_subagents_open = false;
    }
    let busy = !s.nav.bots_v2 && s.client.state().chat.chief_busy && !s.disconnected();
    let activity = if busy {
        s.client.state().chat.chief_activity.clone()
    } else {
        None
    };
    let agent_busy = has_visible_working_agent(s);
    let show_agent_status = agent_busy && has_visible_agent_status_line(s);
    let frozen = s.frozen_now.is_some();
    let t = theme::tokens(s.dark());
    let working = &mut s.shell.working;
    let was_shown = working.shown;
    let old_step = working.step;
    let old_tenths = (working.elapsed * 10.0) as u64;
    let old_agent_step = working.agent_step;
    let old_agent_tenths = (working.agent_elapsed * 10.0) as u64;
    let activity_changed = working.last_activity != activity;
    let now = tx.clock();
    if busy {
        working.last_activity = activity;
        let since = *working.since.get_or_insert(now);
        let due = since + PATIENCE_SECS;
        working.shown = now >= due;
        if !working.shown {
            working.chief_wake_armed = true;
            tx.wake_at_key(crate::app::WAKE_WORKING_CHIEF, due);
        } else if since.is_finite() {
            let shown_at = *working.shown_at.get_or_insert(now);
            working.elapsed = (now - shown_at).max(0.0);
            working.step = (working.elapsed / DOTS_TICK_SECS).floor() as u64;
            if !frozen {
                working.chief_wake_armed = true;
                tx.wake_at_key(
                    crate::app::WAKE_WORKING_CHIEF,
                    crate::app::next_aligned_tick(now, DOTS_TICK_SECS),
                );
            }
            if working.step != old_step {
                working.chief_step_live.set(working.step);
                working.chief_dots_rev.bump();
                working
                    .chief_color
                    .snap(shimmer_color(&t, working.elapsed, !frozen));
            }
            let new_tenths = (working.elapsed * 10.0) as u64;
            if new_tenths != old_tenths {
                working.chief_timer.set(format!("{:.1}s", working.elapsed));
            }
        }
    } else if working.since.is_some() || working.shown || working.chief_wake_armed {
        working.since = None;
        working.shown = false;
        working.shown_at = None;
        working.elapsed = 0.0;
        working.step = 0;
        working.last_activity = None;
        working.chief_step_live.set(0);
        working.chief_timer.set("0.0s");
        working.chief_color.snap(t.board.text_secondary);
        if working.chief_wake_armed {
            working.chief_wake_armed = false;
            tx.cancel_wake(crate::app::WAKE_WORKING_CHIEF);
        }
    }
    if agent_busy {
        let since = *working.agent_since.get_or_insert(now);
        if since.is_finite() {
            working.agent_elapsed = (now - since).max(0.0);
            working.agent_step = (working.agent_elapsed / DOTS_TICK_SECS).floor() as u64;
            if !frozen {
                working.agent_wake_armed = true;
                tx.wake_at_key(
                    crate::app::WAKE_WORKING_AGENT,
                    crate::app::next_aligned_tick(now, DOTS_TICK_SECS),
                );
            }
            if working.agent_step != old_agent_step {
                working.agent_step_live.set(working.agent_step);
                working.agent_dots_rev.bump();
                if show_agent_status {
                    working
                        .agent_color
                        .snap(shimmer_color(&t, working.agent_elapsed, !frozen));
                }
            }
            let new_agent_tenths = (working.agent_elapsed * 10.0) as u64;
            if show_agent_status && new_agent_tenths != old_agent_tenths {
                working
                    .agent_timer
                    .set(format!("{:.1}s", working.agent_elapsed));
            }
        }
    } else if !frozen && (working.agent_since.is_some() || working.agent_wake_armed) {
        working.agent_since = None;
        working.agent_elapsed = 0.0;
        working.agent_step = 0;
        working.agent_step_live.set(0);
        working.agent_timer.set("0.0s");
        working.agent_color.snap(t.board.text_secondary);
        if working.agent_wake_armed {
            working.agent_wake_armed = false;
            tx.cancel_wake(crate::app::WAKE_WORKING_AGENT);
        }
    }
    working.shown != was_shown || (working.shown && activity_changed)
}

fn shimmer_color(t: &Tokens, elapsed: f64, animated: bool) -> Color {
    let base = t.board.text_secondary;
    if !animated {
        return base;
    }
    let highlight = t.board.text_primary;
    let wave = 0.5 - 0.5 * ((elapsed as f32) * std::f32::consts::TAU / 1.8).cos();
    let mix = wave * 0.65;
    Color {
        r: base.r + (highlight.r - base.r) * mix,
        g: base.g + (highlight.g - base.g) * mix,
        b: base.b + (highlight.b - base.b) * mix,
        a: base.a + (highlight.a - base.a) * mix,
    }
}

pub fn line(s: &AppState, t: &Tokens) -> El {
    let state = s.client.state();
    let label = texts::working(
        t.lang,
        &state.settings.chief.name,
        state.chat.chief_activity.as_ref(),
    );
    let working = &s.shell.working;
    let animated = working.since.is_some_and(f64::is_finite) && s.frozen_now.is_none();
    let timer = format!("{:.1}s", working.elapsed);
    let color = shimmer_color(t, working.elapsed, animated);
    if animated {
        working.chief_color.snap(color);
        working.chief_timer.set_instant(timer.clone());
    }
    let mut status_text = text(label.clone())
        .font(ui::body_medium())
        .color(color)
        .shrink()
        .truncate()
        .a11y_hidden();
    let mut timer_el = text(timer)
        .font(mono(12.0, 400.0, 16.0, 0.0))
        .color(t.board.text_tertiary)
        .a11y_hidden();
    if animated {
        status_text = status_text.live_text_color(working.chief_color.smooth_with(Anim::INSTANT));
        timer_el = timer_el.live_text_reflow(&working.chief_timer);
    }
    row()
        .key(LINE)
        .role("status")
        .label(label)
        .h(24.0)
        .mb(8.0)
        .pl(4.0)
        .gap(8.0)
        .center_y()
        .shrink()
        .min_w(0.0)
        .transition(Transition::opacity())
        .transition_motion(APPEAR, Anim::INSTANT)
        .child(ui::stars_indicator_live(
            t,
            20.0,
            &working.chief_dots_rev,
            &working.chief_step_live,
            animated,
        ))
        .child(status_text)
        .child(timer_el)
}

pub fn agent_activity_row(
    s: &AppState,
    t: &Tokens,
    name: &str,
    activity: Option<&ChiefActivity>,
    compact: bool,
) -> El {
    agent_activity_row_timed(s, t, name, activity, compact, None)
}

pub fn agent_activity_row_timed(
    s: &AppState,
    t: &Tokens,
    name: &str,
    activity: Option<&ChiefActivity>,
    compact: bool,
    timer: Option<f64>,
) -> El {
    let label = texts::working(t.lang, name, activity);
    let animated = s.frozen_now.is_none() && !s.disconnected();
    let working = &s.shell.working;
    let color = shimmer_color(t, working.agent_elapsed, animated);
    if animated {
        working.agent_color.snap(color);
    }
    let font = if compact {
        ui::body_2_medium()
    } else {
        ui::body_medium()
    };
    let mut status_text = text(label)
        .font(font)
        .color(color)
        .shrink()
        .truncate()
        .a11y_hidden();
    if animated {
        status_text = status_text.live_text_color(working.agent_color.smooth_with(Anim::INSTANT));
    }
    let star_size = if compact { 14.0 } else { 19.0 };
    row()
        .center_y()
        .gap(if compact { 5.0 } else { 8.0 })
        .shrink()
        .min_w(0.0)
        .child(ui::stars_indicator_live(
            t,
            star_size,
            &working.agent_dots_rev,
            &working.agent_step_live,
            animated,
        ))
        .child(status_text)
        .children(timer.map(|secs| {
            let formatted = format!("{secs:.1}s");
            if animated {
                working.agent_timer.set_instant(formatted.clone());
            }
            let mut el = text(formatted)
                .font(mono(11.5, 400.0, 15.0, 0.0))
                .color(t.text_3)
                .a11y_hidden();
            if animated {
                el = el.live_text_reflow(&working.agent_timer);
            }
            el
        }))
}
