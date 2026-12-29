use std::f32::consts::TAU;

use mh_protocol::Command as Workspace;
use mh_protocol::agents::{Agent, Command as AgentCommand, Status};
use rune::{
    Align, Color, Cursor, Cx, El, Icon, LineCap, Path, ScrollSpec, Shape, Side, Tx, canvas,
    canvas_with, canvas_with_live, col, el, icon, row, text,
};

use super::{ProgressPopover, actions, drawer, progress, texts, time};
use crate::app::AppState;
use crate::avatar;
use crate::settings;
use crate::shell::working;
use crate::theme::Tokens;
use crate::ui::{
    self, Button, ButtonKind, ButtonSize, ContextEntry, FieldSize, context_menu, icons, mono, sans,
    skeleton_circle, skeleton_text,
};

const PANEL_SHARE: f32 = 0.36;
const JOINED_RAIL_MAX: f32 = 374.0;
const JOINED_RAIL_MIN: f32 = 300.0;
const LIST_GAP: f32 = 2.0;
const AVATAR: f32 = 36.0;
const AVATAR_FACE: f32 = 24.0;
const AGENT_ROW_H: f32 = 58.0;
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

fn root_agents(state: &mh_protocol::agents::State) -> impl Iterator<Item = &Agent> {
    state
        .agents
        .iter()
        .filter(|agent| agent.is_active_in_panel() && agent.parent.is_none() && !agent.is_bot())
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

fn render_pane(s: &AppState, cx: &mut Cx<AppState>, joined_active: Option<&str>) -> El {
    let t = s.tokens();
    let is_joined = joined_active.is_some();
    let rail_w = joined_rail_width(cx.window_width());
    let agents = &s.client.state().agents;
    let query = s.panel.search.text.trim().to_ascii_lowercase();
    let mut all_roots: Vec<&Agent> = root_agents(agents).collect();
    all_roots.sort_by_key(|agent| agent.status != Status::Gate);
    let idle = all_roots.is_empty();
    let shown: Vec<&Agent> = all_roots
        .into_iter()
        .filter(|agent| agent_matches(agent, &query))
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
        .child(super::bots::panel::segmented_switch(s, &t, is_joined))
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
    if shown.is_empty() {
        return pane.child(no_matches(&t));
    }
    let now = time::ticking_now(s, cx, &agents.agents);
    let mut rows = Vec::new();
    for agent in shown {
        let active = joined_active == Some(agent.id.as_str());
        rows.push(agent_row(&t, s, agent, now, active, is_joined));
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
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(agent.name.clone())
                        .font(sans(11.5, 500.0, 16.0, -0.002))
                        .color(t.text_2)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(separator(t, 11.0, 0.65).shrink())
                .child(ui::provider_icon(t, &agent.provider, 11.5).shrink())
                .child(
                    text(ui::provider_label(&agent.provider))
                        .font(sans(11.5, 400.0, 16.0, 0.0))
                        .color(t.text_3)
                        .shrink(),
                ),
        )
        .children(progress_pill);

    let left_pad = if is_joined { 14.0 } else { 10.0 };
    let mut row_el = pressable_row(t, s, agent)
        .w_full()
        .min_h(AGENT_ROW_H)
        .center_y()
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
        );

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
