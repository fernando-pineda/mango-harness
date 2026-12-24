use std::f32::consts::TAU;

use mh_i18n::{Units, ago};
use mh_protocol::Command as Workspace;
use mh_protocol::agents::{Agent, Command as AgentCommand, Group, GroupSender, Status};
use rune::{
    Align, Color, Cursor, Cx, El, Icon, LineCap, Path, ScrollSpec, Shape, Side, Tx, canvas,
    canvas_with, canvas_with_live, col, el, icon, row, spacer, text,
};

use super::tree::Branch;
use super::{ProgressPopover, actions, drawer, progress, texts, time, tree};
use crate::app::{ActiveChat, AppState};
use crate::avatar;
use crate::settings;
use crate::shell::{group_chat, working};
use crate::theme::{ROW_H, Tokens};
use crate::ui::{
    self, Button, ButtonKind, ButtonSize, ContextEntry, Elbow, FieldSize, Guides,
    caption_1_regular, context_menu, icons, mono, sans, skeleton_circle, skeleton_text, tree_group,
    tree_guides, tree_row,
};

const PANEL_SHARE: f32 = 0.36;
const JOINED_RAIL_MAX: f32 = 374.0;
const JOINED_RAIL_MIN: f32 = 300.0;
const LIST_GAP: f32 = 2.0;
const AVATAR: f32 = 36.0;
const AVATAR_FACE: f32 = 24.0;
const SUB_AVATAR: f32 = 24.0;
const SUB_AVATAR_FACE: f32 = 17.0;
const AGENT_ROW_H: f32 = 58.0;
const GROUP_AXIS: f32 = 18.0 + SUB_AVATAR / 2.0;
const REACH: f32 = 16.0;
const STEP: f32 = REACH + SUB_AVATAR / 2.0;
const BRIDGE_R: f32 = 14.0;

pub fn row_key(agent: &str) -> String {
    format!("agent-row-{agent}")
}

pub fn browser_key(agent: &str) -> String {
    format!("agent-browser-{agent}")
}

pub fn width(s: &AppState, cx: &Cx<AppState>) -> f32 {
    if s.nav.panel_open {
        cx.window_width() * PANEL_SHARE
    } else {
        0.0
    }
}

fn expanded(s: &AppState, agent: &Agent) -> bool {
    !s.panel.collapsed_subagents.contains(&agent.id)
}

pub fn joined_rail_width(window_width: f32) -> f32 {
    (window_width * PANEL_SHARE).clamp(JOINED_RAIL_MIN, JOINED_RAIL_MAX)
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    render_pane(s, cx, None)
}

pub fn joined_view(s: &AppState, cx: &mut Cx<AppState>, active_agent: &str) -> El {
    render_pane(s, cx, Some(active_agent))
}

pub fn render_pane_pub(s: &AppState, cx: &mut Cx<AppState>, joined_active: Option<&str>) -> El {
    render_pane(s, cx, joined_active)
}

fn agent_matches(agent: &Agent, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    agent.task.to_ascii_lowercase().contains(query)
        || agent.name.to_ascii_lowercase().contains(query)
        || agent.provider.to_ascii_lowercase().contains(query)
        || ui::provider_label(&agent.provider)
            .to_ascii_lowercase()
            .contains(query)
        || agent.folder.to_ascii_lowercase().contains(query)
}

fn group_matches(s: &AppState, group: &Group, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    if group.name.to_ascii_lowercase().contains(query)
        || group
            .project
            .as_deref()
            .is_some_and(|p| p.to_ascii_lowercase().contains(query))
    {
        return true;
    }
    s.client
        .state()
        .agents
        .group_agents(group)
        .into_iter()
        .any(|agent| agent_matches(agent, query))
}

fn render_pane(s: &AppState, cx: &mut Cx<AppState>, joined_active: Option<&str>) -> El {
    let t = s.tokens();
    let is_joined = joined_active.is_some();
    let rail_w = joined_rail_width(cx.window_width());
    let agents = &s.client.state().agents;
    let query = s.panel.search.text.trim().to_ascii_lowercase();
    let mut all_roots: Vec<&Agent> = tree::roots(agents).collect();
    all_roots.sort_by_key(|agent| {
        !(agent.status == Status::Gate || tree::waits_for_owner(agents, &agent.id))
    });
    let idle = all_roots.is_empty() && agents.groups.is_empty();
    let shown: Vec<&Agent> = all_roots
        .into_iter()
        .filter(|agent| {
            agent_matches(agent, &query)
                || tree::descendants(agents, &agent.id)
                    .into_iter()
                    .any(|sub| agent_matches(sub, &query))
        })
        .collect();
    let groups: Vec<&Group> = agents
        .groups
        .iter()
        .filter(|group| group_matches(s, group, &query))
        .collect();
    let base_pane = col()
        .key("agents-pane")
        .role("complementary")
        .label(texts::AGENTS.get(t.lang))
        .h_full()
        .min_h(0.0)
        .pt(14.0)
        .pl(if is_joined { 0.0 } else { 14.0 })
        .pr(12.0)
        .pb(12.0)
        .child(
            el().key("agents-title-row")
                .w_full()
                .pl(if is_joined { 14.0 } else { 0.0 })
                .child(title_row(&t, s)),
        );
    let pane = if is_joined {
        base_pane.w(rail_w).shrink().fill(Color::TRANSPARENT)
    } else {
        base_pane.w_full().fill(t.sheet)
    };
    if idle {
        let waiting = s.startup_notice.is_none().then(|| placeholders(&t));
        return pane.children(if s.ready {
            Some(no_agents(&t, s.client.state().settings.agents.is_empty()))
        } else {
            waiting
        });
    }
    if shown.is_empty() && groups.is_empty() {
        return pane.child(no_matches(&t));
    }
    let now = time::ticking_now(s, cx, &agents.agents);
    let mut rows = Vec::new();
    for agent in shown {
        let active = joined_active == Some(agent.id.as_str());
        rows.push(agent_row(&t, s, agent, now, active, is_joined));
        if expanded(s, agent)
            && let Some(group) = subagents(
                &t,
                s,
                agent,
                now,
                if is_joined { 14.0 } else { 10.0 } + AVATAR / 2.0,
            )
        {
            rows.push(group);
        }
    }
    for group in groups {
        rows.push(group_row(&t, s, group, now));
        if s.panel.expanded_groups.contains(&group.id) {
            rows.push(group_agents(&t, s, group, now));
        }
    }
    let list = col()
        .key("agents-list")
        .role("list")
        .mt(8.0)
        .gap(LIST_GAP)
        .min_h(0.0)
        .shrink()
        .scroll(ScrollSpec::default())
        .children(rows);
    pane.child(if is_joined {
        el().key("agents-list-wrap")
            .w_full()
            .min_h(0.0)
            .shrink()
            .child(list)
    } else {
        list
    })
}

fn title_row(t: &Tokens, s: &AppState) -> El {
    let search = el().grow(1.0).min_w(0.0).max_w(260.0).child(
        ui::search_field(
            t,
            "agents-search",
            &s.panel.search,
            texts::SEARCH.get(t.lang),
            FieldSize::Small,
            |s: &mut AppState| &mut s.panel.search,
        )
        .w_full()
        .radius(9.0),
    );
    row()
        .w_full()
        .h(32.0)
        .px(2.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .child(
            text(texts::AGENTS.get(t.lang))
                .role("heading")
                .font(sans(13.5, 600.0, 26.0, -0.006))
                .color(t.text)
                .shrink(),
        )
        .child(search)
}

fn draw_status_ring(size: f32, stroke: f32, color: Color, phase: Option<f32>) -> Shape {
    let c = [size * 0.5, size * 0.5];
    let r = (size - stroke) * 0.5;
    let full = Path::arc(c, r, 0.0, TAU);
    match phase {
        Some(angle) => {
            let tail = Path::arc(c, r, angle - TAU * 0.14, angle + TAU * 0.02);
            let arc = Path::arc(c, r, angle, angle + TAU * 0.58);
            Shape::new()
                .stroke_path(&full, stroke, LineCap::Butt, color.alpha(0.18))
                .stroke_path(&tail, stroke, LineCap::Round, color.alpha(0.45))
                .stroke_path(&arc, stroke, LineCap::Round, color)
        }
        None => Shape::new().stroke_path(&full, stroke, LineCap::Butt, color),
    }
}

fn avatar_with_ring(
    t: &Tokens,
    s: &AppState,
    face: El,
    size: f32,
    status: Status,
    agent_id: &str,
) -> El {
    let stroke = if size >= 32.0 { 2.0 } else { 1.6 };
    let ring = match status {
        Status::Planning | Status::Running => {
            let color = t.orange_spinner;
            let animated = s.frozen_now.is_none() && !s.disconnected();
            let (rev, step) = s.shell.working.agent_spinner_live();
            let step = std::rc::Rc::clone(step);
            canvas_with_live(rev, move |_, _, _| {
                let phase = if animated {
                    (step.get() as f32) * 0.53
                } else {
                    0.78 * TAU
                };
                draw_status_ring(size, stroke, color, Some(phase))
            })
            .size(size, size)
            .a11y_hidden()
        }
        Status::Done => canvas(draw_status_ring(size, stroke, t.green_ring, None))
            .size(size, size)
            .a11y_hidden(),
        Status::Gate => canvas(draw_status_ring(size, stroke, t.amber, None))
            .size(size, size)
            .a11y_hidden(),
        Status::Failed => canvas(draw_status_ring(size, stroke, t.red, None))
            .size(size, size)
            .a11y_hidden(),
    };
    el().key(format!("agent-status-ring-{agent_id}"))
        .size(size, size)
        .shrink()
        .center()
        .child(ring.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
        .child(face)
}

pub fn status_name(status: Status) -> &'static str {
    match status {
        Status::Planning => "Planning",
        Status::Running => "Running",
        Status::Gate => "Gate",
        Status::Done => "Done",
        Status::Failed => "Failed",
    }
}

pub fn status_line(_s: &AppState, agent: &Agent) -> String {
    let status = status_name(agent.status);
    if agent.output.is_empty() {
        status.into()
    } else {
        format!("{status} · {}", agent.output)
    }
}

pub fn folder(t: &Tokens, folder: &str, size: f32) -> El {
    el().pt(2.0)
        .px(if size < 10.0 { 5.0 } else { 6.0 })
        .pb(1.5)
        .max_w(136.0)
        .shrink()
        .radius(4.0)
        .fill(t.chip)
        .child(
            text(folder.to_string())
                .font(mono(size, 400.0, size * 1.3, -0.025))
                .color(t.chip_text)
                .truncate(),
        )
}

pub fn separator(t: &Tokens, size: f32, opacity: f32) -> El {
    text("·")
        .font(sans(size, 400.0, size * 1.45, 0.0))
        .color(t.muted)
        .opacity(opacity)
        .a11y_hidden()
}

fn member_name(s: &AppState, id: &str) -> String {
    let state = s.client.state();
    state
        .agents
        .agents
        .iter()
        .find(|a| {
            a.id == id || a.profile_id.as_deref() == Some(id) || a.name.eq_ignore_ascii_case(id)
        })
        .map(|a| a.name.clone())
        .or_else(|| {
            state
                .settings
                .agents
                .iter()
                .find(|p| p.id == id || p.name.eq_ignore_ascii_case(id))
                .map(|p| p.name.clone())
        })
        .unwrap_or_else(|| id.to_owned())
}

fn group_toggle(t: &Tokens, s: &AppState, group: &Group, count: usize) -> El {
    let open = s.panel.expanded_groups.contains(&group.id);
    let help = if open {
        texts::HIDE_GROUP_AGENTS
    } else {
        texts::SHOW_GROUP_AGENTS
    };
    let id = group.id.clone();
    row()
        .key(format!("group-expand-{}", group.id))
        .role("button")
        .label(texts::toggle_group_agents(t.lang, open, count, &group.name))
        .help(help.get(t.lang))
        .expanded(open)
        .h(18.0)
        .pl(1.0)
        .pr(5.0)
        .gap(2.0)
        .center_y()
        .radius(6.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .on_press(move |s: &mut AppState, tx: &mut Tx| actions::toggle_group(s, &id, tx))
        .child(
            icon(&icons::CHEVRON_RIGHT, 16.0)
                .color(t.board.text_secondary)
                .group_color(t.board.foreground_icon_primary)
                .icon_rotation(if open {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                })
                .a11y_hidden(),
        )
        .child(
            text(texts::agents(t.lang, count))
                .font(caption_1_regular())
                .color(t.board.text_secondary)
                .group_color(t.board.text_primary)
                .a11y_hidden(),
        )
}

fn group_row(t: &Tokens, s: &AppState, group: &Group, now: i64) -> El {
    let state = s.client.state();
    let selected = matches!(&s.nav.active_chat, ActiveChat::Group(id) if id == &group.id);
    let member_names: Vec<String> = group
        .members
        .iter()
        .filter(|mid| group.chief.as_deref() != Some(mid.as_str()))
        .map(|mid| member_name(s, mid))
        .collect();
    let names_line = member_names.join(" · ");
    let chief_name = group.chief.as_deref().map(|id| member_name(s, id));
    let chief_line = texts::group_chief_line(t.lang, chief_name.as_deref());
    let group_agents: Vec<&Agent> = state
        .agents
        .group_agents(group)
        .into_iter()
        .filter(|agent| agent.is_active_in_panel())
        .collect();
    let group_roots_count = group_agents
        .iter()
        .filter(|agent| {
            agent
                .parent
                .as_deref()
                .is_none_or(|pid| !group_agents.iter().any(|other| other.id == pid))
        })
        .count();
    let live = group_agents
        .iter()
        .copied()
        .find(|agent| {
            state.agents.agent_is_group_chief(agent, group)
                && matches!(agent.status, Status::Planning | Status::Running)
        })
        .or_else(|| {
            group_agents
                .iter()
                .copied()
                .find(|agent| matches!(agent.status, Status::Planning | Status::Running))
        });
    let count_str = texts::agents(t.lang, group.members.len());
    let snippet = match group.messages.last() {
        Some(last) => {
            let who = match &last.sender {
                GroupSender::Owner => texts::YOU.get(t.lang),
                GroupSender::Chief => state.settings.chief.name.as_str(),
                GroupSender::Agent { name, .. } => name.as_str(),
            };
            let first = last.text.lines().next().unwrap_or("").trim();
            format!("{count_str} · {who}: {first}")
        }
        None => count_str,
    };
    let when = ago(t.lang, Units::Short, group.updated_at, now);
    let open_id = group.id.clone();
    let ctx_group = group.clone();
    let lang = t.lang;
    let agent_count = group_roots_count;
    let mut meta = row().h(16.0).gap(6.0).center_y().child(
        text(chief_line.clone())
            .font(sans(11.75, 500.0, 16.0, 0.001))
            .color(if chief_name.is_some() {
                t.board.accent_500
            } else {
                t.muted
            })
            .shrink()
            .truncate(),
    );
    if !names_line.is_empty() {
        meta = meta.child(separator(t, 11.0, 0.7)).child(
            text(names_line.clone())
                .font(sans(11.75, 400.0, 16.0, 0.001))
                .color(t.text_2)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );
    }

    row()
        .key(format!("group-row-{}", group.id))
        .role("button")
        .label(format!("{}, {}, {}", group.name, chief_line, names_line))
        .a11y_selected(selected)
        .w_full()
        .h(ROW_H)
        .px(10.0)
        .gap(12.0)
        .center_y()
        .radius(12.0)
        .fill(if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, -2.0, t.board.border_focus_ring)
        .child(group_chat::stacked_avatars(s, group, 28.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    row()
                        .h(18.0)
                        .gap(7.0)
                        .center_y()
                        .child(
                            text(group.name.clone())
                                .font(sans(13.0, 600.0, 18.0, -0.006))
                                .color(t.text)
                                .truncate(),
                        )
                        .children(group.project.as_deref().map(|p| folder(t, p, 10.0)))
                        .children((agent_count > 0).then(|| group_toggle(t, s, group, agent_count)))
                        .child(spacer())
                        .child(
                            text(when)
                                .font(mono(10.5, 400.0, 16.0, -0.03))
                                .color(t.muted),
                        ),
                )
                .child(meta)
                .child(match live {
                    Some(agent) => row().h(15.0).center_y().child(working::agent_activity_row(
                        s,
                        t,
                        &agent.name,
                        agent.activity.as_ref(),
                        true,
                    )),
                    None => row().h(15.0).center_y().child(
                        text(snippet)
                            .font(sans(10.75, 400.0, 15.0, 0.002))
                            .color(t.text_3)
                            .truncate(),
                    ),
                }),
        )
        .on_press(move |s: &mut AppState| {
            s.nav.drawer = None;
            s.nav.active_chat = ActiveChat::Group(open_id.clone());
        })
        .on_secondary_press(move |s: &mut AppState, press, tx| {
            let grp = ctx_group.clone();
            let entries = vec![
                ContextEntry::item("open", texts::OPEN_GROUP.get(lang))
                    .icon(&icons::CHAT)
                    .symbol("bubble.left.and.bubble.right"),
                ContextEntry::item("edit", texts::EDIT_GROUP.get(lang))
                    .icon(&icons::EDIT)
                    .symbol("pencil"),
                ContextEntry::Separator,
                ContextEntry::item("delete", texts::DELETE_GROUP.get(lang))
                    .icon(&icons::DELETE)
                    .symbol("trash")
                    .destructive(),
            ];
            context_menu::open(
                s,
                press,
                entries,
                move |s, picked, _| match picked {
                    "open" => {
                        s.nav.drawer = None;
                        s.nav.active_chat = ActiveChat::Group(grp.id.clone());
                    }
                    "edit" => s.panel.group_modal.open_edit(&grp),
                    "delete" => {
                        if matches!(&s.nav.active_chat, ActiveChat::Group(id) if id == &grp.id) {
                            s.nav.active_chat = ActiveChat::Chief;
                        }
                        s.client.send(Workspace::Agents(AgentCommand::RemoveGroup {
                            id: grp.id.clone(),
                        }));
                    }
                    _ => {}
                },
                tx,
            );
        })
}

fn group_agents(t: &Tokens, s: &AppState, group: &Group, now: i64) -> El {
    let state = s.client.state();
    let found: Vec<&Agent> = state
        .agents
        .group_agents(group)
        .into_iter()
        .filter(|agent| agent.is_active_in_panel())
        .collect();
    let roots: Vec<&Agent> = found
        .iter()
        .copied()
        .filter(|agent| {
            agent
                .parent
                .as_deref()
                .is_none_or(|pid| !found.iter().any(|other| other.id == pid))
        })
        .collect();
    let mut ordered: Vec<&Agent> = Vec::new();
    if let Some(chief) = state.agents.group_chief_for(group)
        && roots.iter().any(|agent| agent.id == chief.id)
    {
        ordered.push(chief);
    }
    for agent in roots {
        if !ordered.iter().any(|seen| seen.id == agent.id) {
            ordered.push(agent);
        }
    }
    let mut rows = Vec::new();
    for agent in ordered {
        rows.push(group_agent_row(t, s, agent, now));
        if expanded(s, agent)
            && let Some(group) = subagents(t, s, agent, now, GROUP_AXIS)
        {
            rows.push(group);
        }
    }
    col()
        .key(format!("group-agents-{}", group.id))
        .role("list")
        .label(group.name.clone())
        .w_full()
        .gap(LIST_GAP)
        .pl(12.0)
        .pb(2.0)
        .children(rows)
}

fn live_activity_row(s: &AppState, t: &Tokens, agent: &Agent) -> Option<El> {
    if !matches!(agent.status, Status::Planning | Status::Running) {
        return None;
    }
    let activity = agent.activity.as_ref()?;
    Some(
        row()
            .key(format!("agent-activity-{}", agent.id))
            .h(16.0)
            .center_y()
            .child(working::agent_activity_row(
                s,
                t,
                &agent.name,
                Some(activity),
                true,
            )),
    )
}

fn group_agent_row(t: &Tokens, s: &AppState, agent: &Agent, now: i64) -> El {
    let subs = tree::descendants(&s.client.state().agents, &agent.id).len();
    let activity = live_activity_row(s, t, agent);
    let has_activity = activity.is_some();
    let head = row()
        .h(18.0)
        .gap(7.0)
        .center_y()
        .child(
            text(agent.name.clone())
                .font(sans(12.5, 600.0, 18.0, -0.004))
                .color(t.text),
        )
        .child(folder(t, &agent.folder, 10.0))
        .children((subs > 0).then(|| sub_toggle(t, s, agent, subs)))
        .child(spacer())
        .child(
            text(time::elapsed(agent, now))
                .font(mono(10.5, 400.0, 16.0, -0.03))
                .color(t.muted),
        )
        .children(row_action(t, agent));
    pressable_row(t, s, agent)
        .w_full()
        .center_y()
        .gap(10.0)
        .pt(6.0)
        .pr(8.0)
        .pb(6.0)
        .pl(18.0)
        .child(avatar_with_ring(
            t,
            s,
            avatar::deployed_live(
                agent,
                &s.client.state().settings,
                SUB_AVATAR_FACE,
                &s.avatar_live,
                s.frozen_now.is_none() && !s.disconnected() && working::is_agent_working(agent),
            ),
            SUB_AVATAR,
            agent.status,
            &agent.id,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(if has_activity { 1.0 } else { 2.0 })
                .child(head)
                .child(
                    text(agent.task.clone())
                        .font(sans(11.5, 400.0, 15.0, 0.0))
                        .color(t.text_2)
                        .truncate(),
                )
                .children(activity),
        )
        .children((subs > 0 && expanded(s, agent)).then(|| {
            let row_h = if has_activity { 64.0 } else { 46.0 };
            bridge(t, GROUP_AXIS, row_h, SUB_AVATAR)
        }))
}

fn pressable_row(t: &Tokens, s: &AppState, agent: &Agent) -> El {
    let selected = drawer::agent(s).is_some_and(|a| a.id == agent.id);
    let id = agent.id.clone();
    let ctx_id = agent.id.clone();
    let is_working = matches!(agent.status, Status::Planning | Status::Running);
    let lang = t.lang;
    row()
        .key(row_key(&agent.id))
        .role("button")
        .label(format!(
            "{}, {}, {}",
            agent.name,
            agent.folder,
            status_line(s, agent)
        ))
        .a11y_selected(selected)
        .radius(12.0)
        .fill(if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, -2.0, t.board.border_focus_ring)
        .on_press(move |s: &mut AppState, tx: &mut Tx| actions::open_agent(s, id.clone(), tx))
        .on_secondary_press(move |s: &mut AppState, press, tx| {
            let aid = ctx_id.clone();
            let mut entries = vec![
                ContextEntry::item("open", texts::OPEN_CHAT.get(lang))
                    .icon(&icons::CHAT)
                    .symbol("bubble.left"),
                ContextEntry::item("group", texts::ADD_TO_GROUP.get(lang))
                    .icon(&icons::NAV_AGENTS)
                    .symbol("person.2"),
                ContextEntry::item("settings", texts::MANAGE_AGENTS.get(lang))
                    .icon(&icons::SETTINGS)
                    .symbol("gear"),
                ContextEntry::item("copy_id", texts::COPY_ID.get(lang))
                    .icon(&icons::COPY)
                    .symbol("doc.on.doc"),
                ContextEntry::Separator,
            ];
            if is_working {
                entries.push(
                    ContextEntry::item("stop", texts::STOP.get(lang))
                        .icon(&icons::CLOSE)
                        .symbol("stop.circle")
                        .destructive(),
                );
            }
            entries.push(
                ContextEntry::item("dismiss", texts::REMOVE.get(lang))
                    .icon(&icons::DELETE)
                    .symbol("trash")
                    .destructive(),
            );
            context_menu::open(
                s,
                press,
                entries,
                move |s, picked, tx| match picked {
                    "open" => actions::open_agent(s, aid.clone(), tx),
                    "group" => {
                        let initial = s
                            .client
                            .state()
                            .agents
                            .agents
                            .iter()
                            .find(|a| a.id == aid)
                            .and_then(|a| {
                                a.profile_id.clone().or_else(|| {
                                    s.client
                                        .state()
                                        .settings
                                        .agents
                                        .iter()
                                        .find(|p| p.name.eq_ignore_ascii_case(&a.name))
                                        .map(|p| p.id.clone())
                                })
                            });
                        let default_project = s
                            .client
                            .state()
                            .agents
                            .agents
                            .iter()
                            .find(|a| a.id == aid)
                            .map(|a| a.folder.clone())
                            .or_else(|| {
                                s.client
                                    .state()
                                    .settings
                                    .projects
                                    .first()
                                    .map(|p| p.id.clone())
                            });
                        s.panel.group_modal.open_new(initial, default_project);
                    }
                    "settings" => settings::open(s, crate::app::SettingsSection::Agents),
                    "copy_id" => {
                        tx.copy_then(aid.clone(), |_: &mut AppState, _, _| {});
                    }
                    "stop" => {
                        s.client
                            .send(Workspace::Agents(AgentCommand::Stop { agent: aid.clone() }));
                    }
                    "dismiss" => {
                        if drawer::agent(s).is_some_and(|a| a.id == aid) {
                            s.nav.drawer = None;
                        }
                        s.client.send(Workspace::Agents(AgentCommand::Dismiss {
                            agent: aid.clone(),
                        }));
                    }
                    _ => {}
                },
                tx,
            );
        })
}

fn concave_fillet(color: Color, top: bool) -> El {
    canvas_with(move |[w, h], _| {
        let mut pts = Vec::with_capacity(14);
        let r = w.min(h);
        if top {
            pts.push([0.0, 0.0]);
            for i in 0..=10 {
                let a = std::f32::consts::PI - (i as f32 / 10.0) * std::f32::consts::FRAC_PI_2;
                pts.push([r + r * a.cos(), r * a.sin()]);
            }
            pts.push([r, h]);
            pts.push([0.0, h]);
        } else {
            pts.push([0.0, 0.0]);
            pts.push([r, 0.0]);
            for i in 0..=10 {
                let a =
                    std::f32::consts::FRAC_PI_2 + (i as f32 / 10.0) * std::f32::consts::FRAC_PI_2;
                pts.push([r + r * a.cos(), h + r * a.sin()]);
            }
            pts.push([0.0, h]);
        }
        Shape::new().fill(pts, color)
    })
    .size(BRIDGE_R, BRIDGE_R)
    .a11y_hidden()
}

fn row_action(t: &Tokens, agent: &Agent) -> Option<El> {
    let is_working = matches!(agent.status, Status::Planning | Status::Running);
    let is_finished = matches!(agent.status, Status::Done | Status::Failed);
    if !is_working && !is_finished {
        return None;
    }
    let (key, text_label, a11y, glyph) = if is_working {
        (
            format!("agent-stop-{}", agent.id),
            texts::STOP.get(t.lang),
            texts::stop_agent(t.lang, &agent.name),
            &icons::STOP,
        )
    } else {
        (
            format!("agent-close-{}", agent.id),
            texts::CLOSE.get(t.lang),
            texts::close_agent(t.lang, &agent.name),
            &icons::CLOSE,
        )
    };
    let id = agent.id.clone();
    let name = agent.name.clone();
    Some(
        row()
            .key(key)
            .role("button")
            .label(a11y)
            .help(text_label)
            .h(20.0)
            .px(6.0)
            .gap(3.0)
            .center_y()
            .shrink()
            .radius(5.0)
            .fill(t.hover)
            .hover_fill(t.selected)
            .hover_group()
            .cursor(Cursor::Pointer)
            .focusable(true)
            .press_on_return()
            .focus_ring(2.0, 0.0, t.board.border_focus_ring)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                if is_working {
                    actions::stop(s, id.clone(), tx);
                } else {
                    actions::remove(s, id.clone(), &name, tx);
                }
            })
            .child(
                icon(glyph, if is_working { 9.0 } else { 11.0 })
                    .color(t.text_2)
                    .group_color(t.text)
                    .a11y_hidden(),
            )
            .child(
                text(text_label)
                    .font(sans(10.5, 500.0, 14.0, 0.0))
                    .color(t.text_2)
                    .group_color(t.text)
                    .a11y_hidden(),
            ),
    )
}

fn progress_trigger(t: &Tokens, s: &AppState, agent: &Agent) -> Option<El> {
    let demo = s.panel.demo_steps.get(&agent.id).map(Vec::as_slice);
    let model = progress::build(t.lang, agent, &s.client.state().agents, demo)?;
    let trigger_key = format!("agent-progress-{}", agent.id);
    let open =
        matches!(&s.panel.progress_popover, Some(ProgressPopover::Sidebar(id)) if id == &agent.id);
    let aid = agent.id.clone();
    let mut pill = ui::progress_pill(
        t,
        trigger_key.clone(),
        model.label.clone(),
        model.pct,
        model.done,
        open,
        false,
    )
    .on_press(move |s: &mut AppState| {
        s.panel.progress_popover = match &s.panel.progress_popover {
            Some(ProgressPopover::Sidebar(cur)) if cur == &aid => None,
            _ => Some(ProgressPopover::Sidebar(aid.clone())),
        };
    });
    if open {
        let panel = ui::agent_progress_popover(
            t,
            ui::ProgressPopoverSpec {
                key: "sidebar-progress-popover",
                title: &model.label,
                minimize_label: texts::MINIMIZE_PROGRESS.get(t.lang),
                pct: model.pct,
                done: model.done,
                steps: &model.steps,
            },
            |s: &mut AppState| s.panel.progress_popover = None,
        );
        let panel = ui::attach(panel, &trigger_key, Side::Left, Align::Start, 18.0);
        let panel = ui::dismissable(panel, &trigger_key, |s: &mut AppState, _| {
            s.panel.progress_popover = None;
        });
        pill = pill.portal(ui::POPOVERS, panel);
    }
    Some(pill)
}

fn agent_row(
    t: &Tokens,
    s: &AppState,
    agent: &Agent,
    now: i64,
    joined_active: bool,
    is_joined: bool,
) -> El {
    let subs = tree::descendants(&s.client.state().agents, &agent.id).len();
    let has_expanded_subs = subs > 0 && expanded(s, agent);
    let progress_pill = progress_trigger(t, s, agent);

    let head = row()
        .h(20.0)
        .gap(6.0)
        .center_y()
        .child(
            text(agent.task.clone())
                .font(sans(13.0, 600.0, 18.0, -0.008))
                .color(t.text)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            text(time::elapsed(agent, now))
                .font(mono(10.5, 400.0, 16.0, -0.03))
                .color(t.muted)
                .shrink(),
        )
        .children(row_action(t, agent));

    let meta_row = row()
        .w_full()
        .min_h(18.0)
        .gap(8.0)
        .center_y()
        .justify_between()
        .child(
            row()
                .gap(5.0)
                .center_y()
                .shrink()
                .min_w(0.0)
                .child(
                    text(agent.name.clone())
                        .font(sans(11.5, 500.0, 16.0, -0.002))
                        .color(t.text_2)
                        .shrink(),
                )
                .child(separator(t, 11.0, 0.65))
                .child(ui::provider_icon(t, &agent.provider, 11.5))
                .child(
                    text(ui::provider_label(&agent.provider))
                        .font(sans(11.5, 400.0, 16.0, 0.0))
                        .color(t.text_3)
                        .truncate(),
                ),
        )
        .child(
            row()
                .gap(6.0)
                .center_y()
                .shrink()
                .children((subs > 0).then(|| sub_toggle(t, s, agent, subs)))
                .children(progress_pill),
        );

    let left_pad = if is_joined { 14.0 } else { 10.0 };
    let stem = has_expanded_subs.then(|| {
        let guide = t.guide;
        let x = left_pad + AVATAR / 2.0 + 0.5;
        canvas_with(move |[_, h], _| {
            let from = 9.0 + AVATAR + 1.0;
            if h <= from {
                Shape::new()
            } else {
                Shape::new().line([x, from], [x, h], 1.0, rune::LineCap::Butt, guide)
            }
        })
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .a11y_hidden()
    });

    let base_row = pressable_row(t, s, agent).w_full().min_h(AGENT_ROW_H);
    let mut row_el = if has_expanded_subs {
        base_row.items_start()
    } else {
        base_row.center_y()
    }
    .pt(9.0)
    .pb(9.0)
    .pl(left_pad)
    .pr(10.0)
    .gap(10.0)
    .child(avatar_with_ring(
        t,
        s,
        avatar::deployed_live(
            agent,
            &s.client.state().settings,
            AVATAR_FACE,
            &s.avatar_live,
            s.frozen_now.is_none() && !s.disconnected() && working::is_agent_working(agent),
        ),
        AVATAR,
        agent.status,
        &agent.id,
    ))
    .child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(3.0)
            .child(head)
            .child(meta_row),
    )
    .children(stem);

    if joined_active {
        row_el = row_el
            .corners([0.0, BRIDGE_R, BRIDGE_R, 0.0])
            .fill(t.sheet)
            .hover_fill(t.sheet)
            .child(
                el().pin(Some(0.0), Some(-BRIDGE_R), None, None)
                    .child(concave_fillet(t.sheet, true)),
            )
            .child(
                el().pin(Some(0.0), None, None, Some(-BRIDGE_R))
                    .child(concave_fillet(t.sheet, false)),
            );
    }

    row_el
}

fn bridge(t: &Tokens, axis_base: f32, row_h: f32, avatar_size: f32) -> El {
    let bridge = Some((axis_base, (row_h + avatar_size) / 2.0));
    let guides = Guides {
        bridge,
        ..Guides::default()
    };
    tree_guides(t, guides).key("bridge")
}

fn sub_toggle(t: &Tokens, s: &AppState, agent: &Agent, count: usize) -> El {
    let open = expanded(s, agent);
    let ink = if tree::waits_for_owner(&s.client.state().agents, &agent.id) {
        t.board.status_dot_yellow
    } else {
        t.board.text_secondary
    };
    let help = if open {
        texts::HIDE_SUBAGENTS
    } else {
        texts::SHOW_SUBAGENTS
    };
    let id = agent.id.clone();
    row()
        .key(format!("agent-subs-{}", agent.id))
        .role("button")
        .label(texts::toggle_subagents(t.lang, open, count, &agent.name))
        .help(help.get(t.lang))
        .expanded(open)
        .h(18.0)
        .pl(1.0)
        .pr(5.0)
        .gap(2.0)
        .center_y()
        .radius(6.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .on_press(move |s: &mut AppState, tx: &mut Tx| actions::toggle_subagents(s, &id, tx))
        .child(
            icon(&icons::CHEVRON_RIGHT, 16.0)
                .color(ink)
                .group_color(t.board.foreground_icon_primary)
                .icon_rotation(if open {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                })
                .a11y_hidden(),
        )
        .child(
            text(format!("{count} sub"))
                .font(caption_1_regular())
                .color(ink)
                .group_color(t.board.text_primary)
                .a11y_hidden(),
        )
}

fn subagents(t: &Tokens, s: &AppState, parent: &Agent, now: i64, base_axis: f32) -> Option<El> {
    let branches = tree::branches(&s.client.state().agents, &parent.id);
    if branches.is_empty() {
        return None;
    }
    let rows = branches.iter().map(|branch| {
        tree_row(subagent(t, s, branch, now, base_axis)).child(guides(t, branch, base_axis))
    });
    Some(
        tree_group(rows)
            .key(format!("agent-children-{}", parent.id))
            .label(texts::subagents_of(t.lang, &parent.name))
            .mt(-LIST_GAP)
            .mb(4.0),
    )
}

fn axis_from(base_axis: f32, level: usize) -> f32 {
    base_axis + STEP * level as f32
}

fn guides(t: &Tokens, branch: &Branch, base_axis: f32) -> El {
    let level = branch.lasts.len() - 1;
    let top = 5.0;
    let guides = Guides {
        trunks: (0..level)
            .filter(|above| !branch.lasts[*above])
            .map(|above| axis_from(base_axis, above))
            .collect(),
        elbow: Some(Elbow {
            axis: axis_from(base_axis, level),
            reach: REACH,
            middle: top + SUB_AVATAR / 2.0,
            last: branch.lasts[level],
        }),
        bridge: branch
            .parent
            .then(|| (axis_from(base_axis, level + 1), top + SUB_AVATAR)),
    };
    tree_guides(t, guides)
}

fn subagent(t: &Tokens, s: &AppState, branch: &Branch, now: i64, base_axis: f32) -> El {
    let agent = branch.agent;
    let activity = live_activity_row(s, t, agent);
    row()
        .key(row_key(&agent.id))
        .role("listitem")
        .label(format!("{}, {}", agent.name, status_line(s, agent)))
        .w_full()
        .center_y()
        .gap(8.0)
        .pt(5.0)
        .pr(8.0)
        .pb(5.0)
        .pl(axis_from(base_axis, branch.lasts.len() - 1) + REACH)
        .radius(12.0)
        .opacity(0.66)
        .child(avatar_with_ring(
            t,
            s,
            avatar::deployed_live(
                agent,
                &s.client.state().settings,
                SUB_AVATAR_FACE,
                &s.avatar_live,
                s.frozen_now.is_none() && !s.disconnected() && working::is_agent_working(agent),
            ),
            SUB_AVATAR,
            agent.status,
            &agent.id,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    row()
                        .h(15.0)
                        .center_y()
                        .justify_between()
                        .child(
                            text(agent.name.clone())
                                .font(sans(11.5, 500.0, 15.0, -0.004))
                                .color(t.text_2),
                        )
                        .child(
                            text(time::elapsed(agent, now))
                                .font(mono(9.5, 400.0, 15.0, -0.03))
                                .color(t.muted),
                        ),
                )
                .child(
                    text(agent.task.clone())
                        .font(sans(11.0, 400.0, 14.0, 0.0))
                        .color(t.text_3)
                        .truncate(),
                )
                .children(activity),
        )
}

fn placeholders(t: &Tokens) -> El {
    let row = |name: f32, task: f32| {
        row()
            .h(AGENT_ROW_H)
            .px(10.0)
            .gap(12.0)
            .center_y()
            .child(skeleton_circle(t, AVATAR))
            .child(
                col()
                    .gap(8.0)
                    .child(skeleton_text(t, name, 14.0))
                    .child(skeleton_text(t, task, 12.0)),
            )
    };
    col()
        .key("agents-loading")
        .role("status")
        .label(texts::LOADING.get(t.lang))
        .busy(true)
        .mt(8.0)
        .gap(LIST_GAP)
        .children(
            [(96.0, 260.0), (72.0, 220.0), (110.0, 240.0), (84.0, 180.0)].map(|(a, b)| row(a, b)),
        )
}

static EMPTY_EDGE: Icon = Icon::svg(
    "agents-empty-edge",
    r#"<svg viewBox="0 0 44 44"><path transform="translate(1.7 1.7)" d="M14 7h16c3.9 0 7 3.1 7 7v16c0 3.9-3.1 7-7 7H14c-3.9 0-7-3.1-7-7V14c0-3.9 3.1-7 7-7Z" fill="currentColor"/></svg>"#,
);
static EMPTY_PAPER: Icon = Icon::svg(
    "agents-empty-paper",
    r#"<svg viewBox="0 0 44 44"><path d="M14 7h16c3.9 0 7 3.1 7 7v16c0 3.9-3.1 7-7 7H14c-3.9 0-7-3.1-7-7V14c0-3.9 3.1-7 7-7Z" fill="currentColor"/></svg>"#,
);
static EMPTY_FACE: Icon = Icon::svg(
    "agents-empty-face",
    r#"<svg viewBox="0 0 44 44" fill="none" stroke="currentColor" stroke-linecap="round"><path d="M15.8 23.2Q18.1 25.6 20.4 23.2M23.6 23.2Q25.9 25.6 28.2 23.2" stroke-width="1.9"/><path d="M19.6 28.4Q22 29.8 24.4 28.4" stroke-width="1.7" opacity=".7"/></svg>"#,
);

fn no_matches(t: &Tokens) -> El {
    col()
        .key("agents-no-matches")
        .grow(1.0)
        .items_center()
        .justify_center()
        .px(34.0)
        .pb(72.0)
        .child(
            text(texts::NO_MATCHES.get(t.lang))
                .role("heading")
                .font(sans(13.5, 600.0, 20.0, -0.006))
                .color(t.text),
        )
        .child(
            text(texts::NO_MATCHES_ABOUT.get(t.lang))
                .font(sans(12.0, 400.0, 19.4, 0.0))
                .color(t.muted)
                .align(Align::Center)
                .mt(6.0)
                .max_w(248.0)
                .wrap(),
        )
        .child(
            el().mt(14.0).child(
                Button::new("agents-search-clear-empty", texts::CLEAR_FILTER.get(t.lang))
                    .kind(ButtonKind::Secondary)
                    .size(ButtonSize::Small)
                    .build(t)
                    .on_press(|s: &mut AppState| s.panel.search.replace_text_recorded("")),
            ),
        )
}

fn no_agents(t: &Tokens, no_saved_agents: bool) -> El {
    let art = [
        (&EMPTY_EDGE, t.empty_edge),
        (&EMPTY_PAPER, t.empty_paper),
        (&EMPTY_FACE, t.empty_ink),
    ]
    .map(|(layer, color)| icon(layer, 56.0).absolute(0.0, 0.0).color(color));
    col()
        .grow(1.0)
        .items_center()
        .justify_center()
        .px(34.0)
        .pb(72.0)
        .child(el().size(56.0, 56.0).mb(18.0).a11y_hidden().children(art))
        .child(
            text(texts::NO_AGENTS.get(t.lang))
                .role("heading")
                .font(sans(13.5, 600.0, 20.0, -0.006))
                .color(t.text),
        )
        .child(
            text(texts::NO_AGENTS_ABOUT.get(t.lang))
                .font(sans(12.0, 400.0, 19.4, 0.0))
                .color(t.muted)
                .align(Align::Center)
                .mt(6.0)
                .max_w(248.0)
                .wrap(),
        )
        .children(no_saved_agents.then(|| {
            el().mt(16.0).child(
                Button::new("agents-empty-add", texts::ADD_AGENT.get(t.lang))
                    .kind(ButtonKind::Secondary)
                    .size(ButtonSize::Small)
                    .build(t)
                    .on_press(|s: &mut AppState| settings::open_add_agent(s)),
            )
        }))
}
