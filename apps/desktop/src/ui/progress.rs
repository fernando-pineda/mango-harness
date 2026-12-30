use std::cell::Cell;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::rc::Rc;

use rune::{
    Color, Cursor, El, LineCap, LiveRev, Path, Shape, canvas, canvas_with, canvas_with_live, col,
    el, icon, row, text,
};

use super::{icons, mono, sans};
use crate::theme::Tokens;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Done,
    Active,
    Pending,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgressStep {
    pub label: String,
    pub state: StepState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubagentItemState {
    Running,
    Done,
    Gate,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentItem {
    pub id: String,
    pub name: String,
    pub task: String,
    pub status: SubagentItemState,
    pub detail: Option<String>,
    pub elapsed: Option<String>,
}

pub struct SubagentsPopoverSpec<'a> {
    pub key: &'a str,
    pub title: &'a str,
    pub minimize_label: &'a str,
    pub active_count: usize,
    pub any_failed: bool,
    pub items: &'a [SubagentItem],
}

fn draw_spinner_ring(size: f32, stroke: f32, color: Color, phase: f32) -> Shape {
    let c = [size * 0.5, size * 0.5];
    let r = (size - stroke) * 0.5;
    let full = Path::arc(c, r, 0.0, TAU);
    let tail = Path::arc(c, r, phase - TAU * 0.14, phase + TAU * 0.02);
    let arc = Path::arc(c, r, phase, phase + TAU * 0.58);
    Shape::new()
        .stroke_path(&full, stroke, LineCap::Butt, color.alpha(0.18))
        .stroke_path(&tail, stroke, LineCap::Round, color.alpha(0.45))
        .stroke_path(&arc, stroke, LineCap::Round, color)
}

pub fn spinner_ring_live(
    color: Color,
    size: f32,
    stroke: f32,
    rev: &LiveRev,
    step: &Rc<Cell<u64>>,
    animated: bool,
) -> El {
    let step = Rc::clone(step);
    canvas_with_live(rev, move |_, _, _| {
        let phase = if animated {
            (step.get() as f32) * 0.53
        } else {
            0.78 * TAU
        };
        draw_spinner_ring(size, stroke, color, phase)
    })
    .size(size, size)
    .shrink()
    .a11y_hidden()
}

pub fn failed_circle(t: &Tokens, size: f32) -> El {
    let bg = t.red;
    let ink = t.done_ink;
    canvas(
        Shape::new()
            .rounded_rect([0.0, 0.0, size, size], size * 0.5, bg)
            .line(
                [size * 0.34, size * 0.34],
                [size * 0.66, size * 0.66],
                (size * 0.12).max(1.2),
                LineCap::Round,
                ink,
            )
            .line(
                [size * 0.66, size * 0.34],
                [size * 0.34, size * 0.66],
                (size * 0.12).max(1.2),
                LineCap::Round,
                ink,
            ),
    )
    .size(size, size)
    .shrink()
    .a11y_hidden()
}

fn gate_circle(t: &Tokens, size: f32) -> El {
    let r = (size - 1.8) * 0.5;
    let c = [size * 0.5, size * 0.5];
    canvas(Shape::new().stroke_path(&Path::arc(c, r, 0.0, TAU), 1.8, LineCap::Butt, t.amber))
        .size(size, size)
        .shrink()
        .a11y_hidden()
}

#[allow(clippy::too_many_arguments)]
pub fn subagents_pill(
    t: &Tokens,
    key: impl Into<String>,
    label: impl Into<String>,
    active_count: usize,
    any_failed: bool,
    open: bool,
    rev: &LiveRev,
    step: &Rc<Cell<u64>>,
    animated: bool,
) -> El {
    let label = label.into();
    let indicator = if active_count > 0 {
        spinner_ring_live(t.orange_spinner, 14.0, 2.0, rev, step, animated)
    } else if any_failed {
        failed_circle(t, 14.0)
    } else {
        completed_check(t, 14.0)
    };
    let bg = if open { t.selected } else { t.hover };
    row()
        .key(key.into())
        .role("button")
        .label(label.clone())
        .expanded(open)
        .min_h(22.0)
        .pl(5.0)
        .pr(6.0)
        .py(2.0)
        .gap(5.0)
        .center_y()
        .shrink()
        .radius(11.0)
        .fill(bg)
        .hover_fill(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(indicator)
        .child(
            text(label)
                .font(sans(11.5, 500.0, 14.0, -0.004))
                .color(if open { t.text } else { t.text_2 })
                .truncate()
                .a11y_hidden(),
        )
        .child(
            icon(&icons::CHEVRON_DOWN_SMALL, 12.0)
                .color(t.text_3)
                .rotate(if open { PI } else { 0.0 })
                .a11y_hidden(),
        )
}

pub fn subagents_popover(
    t: &Tokens,
    spec: SubagentsPopoverSpec<'_>,
    rev: &LiveRev,
    step: &Rc<Cell<u64>>,
    animated: bool,
    on_minimize: impl Fn(&mut crate::app::AppState) + 'static,
) -> El {
    let title = spec.title.to_owned();
    let minimize_label = spec.minimize_label.to_owned();
    let head_glyph = if spec.active_count > 0 {
        spinner_ring_live(t.orange_spinner, 16.0, 2.2, rev, step, animated)
    } else if spec.any_failed {
        failed_circle(t, 16.0)
    } else {
        completed_check(t, 16.0)
    };
    let head = row()
        .w_full()
        .min_h(22.0)
        .px(2.0)
        .gap(8.0)
        .center_y()
        .child(head_glyph)
        .child(
            text(title.clone())
                .font(sans(13.0, 500.0, 18.0, -0.008))
                .color(t.text_2)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            el().key("subagents-popover-minimize")
                .role("button")
                .label(minimize_label.clone())
                .help(minimize_label)
                .size(20.0, 20.0)
                .radius(5.0)
                .center()
                .fill(t.min_bg)
                .hover_fill(t.hover)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 0.0, t.board.border_focus_ring)
                .child(
                    icon(&icons::MINIMIZE_BAR, 11.0)
                        .color(t.min_ink)
                        .a11y_hidden(),
                )
                .on_press(on_minimize),
        );

    let mut list = col()
        .w_full()
        .max_h(220.0)
        .shrink()
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .gap(3.0);
    for item in spec.items {
        let is_active = item.status == SubagentItemState::Running;
        let glyph = match item.status {
            SubagentItemState::Running => {
                spinner_ring_live(t.orange_spinner, 15.0, 1.8, rev, step, animated)
            }
            SubagentItemState::Done => completed_check(t, 15.0),
            SubagentItemState::Gate => gate_circle(t, 15.0),
            SubagentItemState::Failed => failed_circle(t, 15.0),
        };
        let title_color = match item.status {
            SubagentItemState::Running => t.text,
            SubagentItemState::Failed => t.red,
            SubagentItemState::Gate => t.text_2,
            SubagentItemState::Done => t.text_3,
        };
        let weight = if is_active { 500.0 } else { 400.0 };
        let show_task_inline = !item.task.is_empty() && !item.task.eq_ignore_ascii_case(&item.name);
        let subtitle = match (show_task_inline, item.detail.as_deref()) {
            (true, Some(d)) => Some(format!("{} · {d}", item.task)),
            (true, None) => Some(item.task.clone()),
            (false, Some(d)) => Some(d.to_owned()),
            (false, None) => None,
        };
        list = list.child(
            row()
                .key(format!("subagent-pop-{}", item.id))
                .w_full()
                .min_h(30.0)
                .px(6.0)
                .py(5.0)
                .gap(8.0)
                .items_start()
                .radius(12.0)
                .fill(if is_active {
                    t.board.background_primary_hover
                } else {
                    Color::TRANSPARENT
                })
                .child(el().pt(1.5).child(glyph))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.5)
                        .child(
                            row()
                                .w_full()
                                .min_w(0.0)
                                .gap(6.0)
                                .center_y()
                                .child(
                                    text(item.name.clone())
                                        .font(sans(12.5, weight, 16.0, -0.004))
                                        .color(title_color)
                                        .grow(1.0)
                                        .min_w(0.0)
                                        .truncate(),
                                )
                                .children(item.elapsed.as_ref().map(|e| {
                                    text(e.clone())
                                        .font(mono(10.5, 400.0, 14.0, -0.02))
                                        .color(t.text_3)
                                })),
                        )
                        .children(subtitle.map(|sub| {
                            text(sub)
                                .font(sans(11.5, 400.0, 15.0, 0.0))
                                .color(t.text_3)
                                .truncate()
                        })),
                ),
        );
    }

    super::popover(t, spec.key, title)
        .w(336.0)
        .radius(16.0)
        .padding(12.0)
        .gap(8.0)
        .child(head)
        .child(list)
}

const STAR_LAYOUT: [(f32, f32, f32, f32); 5] = [
    (0.50, 0.46, 1.00, 0.95),
    (0.18, 0.22, 0.55, 0.62),
    (0.82, 0.26, 0.45, 0.42),
    (0.78, 0.76, 0.55, 0.78),
    (0.22, 0.78, 0.40, 0.34),
];

fn star_points(cx: f32, cy: f32, r: f32) -> Vec<[f32; 2]> {
    let inner = r * 0.22;
    vec![
        [cx, cy - r],
        [cx + inner * 0.7, cy - inner * 0.7],
        [cx + r, cy],
        [cx + inner * 0.7, cy + inner * 0.7],
        [cx, cy + r],
        [cx - inner * 0.7, cy + inner * 0.7],
        [cx - r, cy],
        [cx - inner * 0.7, cy - inner * 0.7],
    ]
}

pub fn stars_indicator_live(
    t: &Tokens,
    size: f32,
    rev: &LiveRev,
    step: &Rc<Cell<u64>>,
    animated: bool,
) -> El {
    let color = t.text_2;
    let step = Rc::clone(step);
    canvas_with_live(rev, move |_, _, _| {
        draw_stars(size, size, color, animated, (step.get() as f32) * 0.22)
    })
    .size(size, size)
    .shrink()
    .a11y_hidden()
}

fn draw_stars(w: f32, h: f32, color: Color, animated: bool, phase: f32) -> Shape {
    let mut shape = Shape::new();
    let scale = w.min(h) / 21.0;
    for (idx, (fx, fy, st_scale, base_op)) in STAR_LAYOUT.into_iter().enumerate() {
        let twinkle = if animated {
            0.72 + 0.28 * (phase + idx as f32 * 1.17).sin()
        } else {
            1.0
        };
        let r = 7.0 * st_scale * scale;
        let pts = star_points(w * fx, h * fy, r);
        shape = shape.fill(pts, color.alpha((base_op * twinkle).clamp(0.18, 1.0)));
    }
    shape
}

fn arc_points(cx: f32, cy: f32, r: f32, start: f32, sweep: f32, segs: usize) -> Vec<[f32; 2]> {
    (0..=segs)
        .map(|i| {
            let angle = start + sweep * (i as f32 / segs as f32);
            [cx + r * angle.cos(), cy + r * angle.sin()]
        })
        .collect()
}

pub fn progress_ring(t: &Tokens, pct: f32, size: f32, stroke: f32) -> El {
    let pct = pct.clamp(0.0, 1.0);
    let track = t.ring_track;
    let fill = t.ring_fill;
    canvas_with(move |[w, h], _| {
        let cx = w / 2.0;
        let cy = h / 2.0;
        let r = (w.min(h) - stroke) / 2.0;
        let mut shape = Shape::new().stroke(arc_points(cx, cy, r, 0.0, TAU, 32), stroke, track);
        if pct > 0.01 {
            let sweep = (TAU * pct).min(TAU - 0.01);
            let pts = arc_points(cx, cy, r, -FRAC_PI_2, sweep, 28);
            shape = shape.stroke(pts, stroke, fill);
        }
        shape
    })
    .size(size, size)
    .shrink()
    .a11y_hidden()
}

pub fn completed_check(t: &Tokens, size: f32) -> El {
    let bg = t.done_fill;
    let ink = t.done_ink;
    canvas_with(move |[w, h], _| {
        let s = w.min(h);
        let r = s / 2.0;
        let shape = Shape::new().rounded_rect([0.0, 0.0, s, s], r, bg);
        let check = vec![
            [w * 0.29, h * 0.52],
            [w * 0.42, h * 0.65],
            [w * 0.72, h * 0.36],
        ];
        shape.stroke(check, (s * 0.11).max(1.2), ink)
    })
    .size(size, size)
    .shrink()
    .a11y_hidden()
}

pub fn pending_circle(t: &Tokens, size: f32) -> El {
    let stroke_color = t.pending_stroke;
    canvas_with(move |[w, h], _| {
        let cx = w / 2.0;
        let cy = h / 2.0;
        let r = (w.min(h) - 1.4) / 2.0;
        let mut shape = Shape::new();
        let dashes = 8usize;
        let step = TAU / dashes as f32;
        for i in 0..dashes {
            let start = i as f32 * step;
            let pts = arc_points(cx, cy, r, start, step * 0.52, 4);
            shape = shape.stroke(pts, 1.2, stroke_color);
        }
        shape
    })
    .size(size, size)
    .shrink()
    .a11y_hidden()
}

pub fn step_glyph(t: &Tokens, state: StepState) -> El {
    match state {
        StepState::Done => completed_check(t, 15.0),
        StepState::Active => progress_ring(t, 0.58, 15.0, 1.8),
        StepState::Pending => pending_circle(t, 15.0),
    }
}

pub fn progress_pill(
    t: &Tokens,
    key: impl Into<String>,
    label: impl Into<String>,
    pct: f32,
    done: bool,
    open: bool,
    show_chevron: bool,
) -> El {
    let label = label.into();
    let indicator = if done {
        completed_check(t, 14.0)
    } else {
        progress_ring(t, pct.max(0.18), 14.0, 2.2)
    };
    let bg = if open {
        t.selected
    } else if show_chevron {
        t.hover
    } else {
        Color::TRANSPARENT
    };
    let pill = row()
        .key(key.into())
        .role("button")
        .label(label.clone())
        .expanded(open)
        .min_h(22.0)
        .pl(if show_chevron || open { 5.0 } else { 1.0 })
        .pr(if show_chevron { 6.0 } else { 7.0 })
        .py(2.0)
        .gap(5.0)
        .center_y()
        .shrink()
        .radius(11.0)
        .fill(bg)
        .hover_fill(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(indicator)
        .child(
            text(label)
                .font(sans(11.5, 500.0, 14.0, -0.004))
                .color(if open { t.text } else { t.text_2 })
                .truncate()
                .a11y_hidden(),
        );
    if show_chevron {
        pill.child(
            icon(&icons::CHEVRON_DOWN_SMALL, 12.0)
                .color(t.text_3)
                .rotate(if open { PI } else { 0.0 })
                .a11y_hidden(),
        )
    } else {
        pill
    }
}

pub fn using_browser_pill(t: &Tokens, key: impl Into<String>, label: impl Into<String>) -> El {
    let label = label.into();
    row()
        .key(key.into())
        .role("button")
        .label(label.clone())
        .help(label.clone())
        .min_h(20.0)
        .px(7.0)
        .py(2.0)
        .gap(4.5)
        .center_y()
        .shrink()
        .radius(10.0)
        .fill(t.browser_bg)
        .hover_fill(t.browser_bg.alpha(t.browser_bg.a * 1.5))
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(icon(&icons::GLOBE, 11.5).color(t.browser_ink).a11y_hidden())
        .child(
            text(label)
                .font(sans(11.0, 500.0, 14.0, -0.002))
                .color(t.browser_ink)
                .a11y_hidden(),
        )
}

pub struct ProgressPopoverSpec<'a> {
    pub key: &'a str,
    pub title: &'a str,
    pub minimize_label: &'a str,
    pub pct: f32,
    pub done: bool,
    pub steps: &'a [ProgressStep],
}

pub fn agent_progress_popover(
    t: &Tokens,
    spec: ProgressPopoverSpec<'_>,
    on_minimize: impl Fn(&mut crate::app::AppState) + 'static,
) -> El {
    let title = spec.title.to_owned();
    let minimize_label = spec.minimize_label.to_owned();
    let done = spec.done;
    let pct = spec.pct;
    let steps = spec.steps;
    let key = spec.key;
    let head = row()
        .w_full()
        .min_h(22.0)
        .px(2.0)
        .gap(8.0)
        .center_y()
        .child(if done {
            completed_check(t, 16.0)
        } else {
            progress_ring(t, pct.max(0.18), 16.0, 2.4)
        })
        .child(
            text(title.clone())
                .font(sans(13.0, 500.0, 18.0, -0.008))
                .color(t.text_2)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            el().key("progress-popover-minimize")
                .role("button")
                .label(minimize_label.clone())
                .help(minimize_label)
                .size(20.0, 20.0)
                .radius(5.0)
                .center()
                .fill(t.min_bg)
                .hover_fill(t.hover)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 0.0, t.board.border_focus_ring)
                .child(
                    icon(&icons::MINIMIZE_BAR, 11.0)
                        .color(t.min_ink)
                        .a11y_hidden(),
                )
                .on_press(on_minimize),
        );

    let mut list = col()
        .w_full()
        .max_h(220.0)
        .shrink()
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .gap(3.0);
    for step in steps {
        let color = match step.state {
            StepState::Done => t.text_3,
            StepState::Active => t.text,
            StepState::Pending => t.text_2,
        };
        let weight = if step.state == StepState::Active {
            500.0
        } else {
            400.0
        };
        list = list.child(
            row()
                .w_full()
                .h(28.0)
                .px(6.0)
                .gap(8.0)
                .center_y()
                .radius(14.0)
                .fill(if step.state == StepState::Active {
                    t.board.background_primary_hover
                } else {
                    Color::TRANSPARENT
                })
                .child(step_glyph(t, step.state))
                .child(
                    text(step.label.clone())
                        .font(sans(12.5, weight, 16.0, -0.004))
                        .color(color)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                ),
        );
    }

    super::popover(t, key, title)
        .w(336.0)
        .radius(16.0)
        .padding(12.0)
        .gap(8.0)
        .child(head)
        .child(list)
}
