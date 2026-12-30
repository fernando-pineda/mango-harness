use std::cell::Cell;
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;

use mh_protocol::chat::ActivityKind;
use mh_protocol::history::ToolCallStatus;
use rune::{
    Anim, Color, Cursor, El, Icon, LineCap, Live, LiveRev, LiveText, Shape, canvas_with, col, el,
    icon, row, spacer, text,
};

use super::progress::{completed_check, failed_circle, spinner_ring_live, stars_indicator_live};
use super::tree::{Elbow, Guides, tree_guides};
use super::{icons, mono, sans};
use crate::theme::Tokens;

pub struct ChatToolSpec<'a> {
    pub key: &'a str,
    pub title: &'a str,
    pub kind: ActivityKind,
    pub target: Option<&'a str>,
    pub targets: &'a [String],
    pub detail: Option<&'a str>,
    pub output: Option<&'a str>,
    pub status: ToolCallStatus,
    pub duration: Option<&'a str>,
    pub expanded: bool,
    pub bottom_gap: f32,
    pub max_w: f32,
}

fn kind_icon(kind: ActivityKind) -> &'static Icon {
    match kind {
        ActivityKind::Reading => &icons::FILE,
        ActivityKind::Editing => &icons::EDIT,
        ActivityKind::Searching => &icons::SEARCH,
        ActivityKind::Browsing => &icons::GLOBE,
        ActivityKind::Running => &icons::CODE_SLASH,
        ActivityKind::Delegating => &icons::NAV_AGENTS,
        ActivityKind::Thinking => &icons::SPARKLE,
        ActivityKind::Replying => &icons::CHAT,
    }
}

fn resource_chip(t: &Tokens, label: &str, max_w: f32) -> El {
    el().max_w(max_w)
        .min_w(0.0)
        .px(6.0)
        .py(1.5)
        .radius(5.0)
        .fill(t.chip)
        .border(1.0, t.board.border_button_default.alpha(0.5))
        .child(
            text(label.to_owned())
                .font(mono(11.0, 400.0, 14.0, -0.02))
                .color(t.chip_text)
                .truncate(),
        )
}

#[allow(clippy::too_many_arguments)]
pub fn chat_tool_row(
    t: &Tokens,
    spec: ChatToolSpec<'_>,
    rev: &LiveRev,
    step: &Rc<Cell<u64>>,
    shimmer: &Live<Color>,
    animated: bool,
    on_toggle: impl Fn(&mut crate::app::AppState) + 'static,
) -> El {
    let is_running = spec.status == ToolCallStatus::Running;
    let is_failed = spec.status == ToolCallStatus::Failed;

    let primary_target = spec.target.map(str::trim).filter(|tgt| !tgt.is_empty());
    let mut extra_targets: Vec<&str> = Vec::new();
    for item in spec
        .targets
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        if Some(item) != primary_target && !extra_targets.contains(&item) {
            extra_targets.push(item);
        }
    }
    let has_detail = spec.detail.is_some_and(|d| !d.trim().is_empty());
    let has_output = spec.output.is_some_and(|o| !o.trim().is_empty());
    let expandable = !extra_targets.is_empty() || has_detail || has_output;

    let status_glyph = match spec.status {
        ToolCallStatus::Running => {
            spinner_ring_live(t.orange_spinner, 13.0, 1.8, rev, step, animated)
        }
        ToolCallStatus::Done => completed_check(t, 13.0),
        ToolCallStatus::Failed => failed_circle(t, 13.0),
    };

    let kind_glyph = icon(kind_icon(spec.kind), 13.0)
        .color(if is_failed { t.red } else { t.text_3 })
        .shrink()
        .a11y_hidden();

    let mut title_el = text(spec.title.to_owned())
        .font(sans(12.5, 500.0, 17.0, -0.004))
        .color(if is_failed { t.red } else { t.text_2 })
        .min_w(0.0)
        .truncate();
    if is_running && animated {
        title_el = title_el.live_text_color(shimmer.smooth_with(Anim::INSTANT));
    }

    let chip_max_w = (spec.max_w * 0.48).max(110.0);
    let primary_chip = primary_target.map(|tgt| resource_chip(t, tgt, chip_max_w));

    let duration_el = spec.duration.map(|dur| {
        text(dur.to_owned())
            .font(mono(10.5, 400.0, 14.0, -0.02))
            .color(t.text_3)
            .shrink()
            .a11y_hidden()
    });

    let chevron = expandable.then(|| {
        icon(&icons::CHEVRON_RIGHT, 13.0)
            .color(t.text_3)
            .icon_rotation(if spec.expanded { FRAC_PI_2 } else { 0.0 })
            .shrink()
            .a11y_hidden()
    });

    let a11y_label = match primary_target {
        Some(tgt) => format!("{} {tgt}", spec.title),
        None => spec.title.to_owned(),
    };

    let mut head = row()
        .key(spec.key.to_owned())
        .w_full()
        .min_h(26.0)
        .px(4.0)
        .py(3.0)
        .gap(7.0)
        .center_y()
        .radius(7.0)
        .child(status_glyph)
        .child(kind_glyph)
        .child(title_el)
        .children(primary_chip)
        .child(spacer())
        .children(duration_el)
        .children(chevron);

    if expandable {
        head = head
            .role("button")
            .label(a11y_label)
            .expanded(spec.expanded)
            .hover_fill(t.hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .press_on_return()
            .focus_ring(2.0, 0.0, t.board.border_focus_ring)
            .on_press(on_toggle);
    } else {
        head = head.role("listitem").label(a11y_label);
    }

    let mut block = col().w_full().pb(spec.bottom_gap).child(head);
    if spec.expanded && expandable {
        let mut detail_rows: Vec<El> = Vec::new();
        let inner_max_w = (spec.max_w - 34.0).max(120.0);

        if !extra_targets.is_empty() {
            let mut chips = row().w_full().flex_wrap().gap(4.0);
            for item in extra_targets {
                chips = chips.child(resource_chip(t, item, inner_max_w));
            }
            detail_rows.push(chips);
        }

        if let Some(detail) = spec.detail.map(str::trim).filter(|d| !d.is_empty()) {
            detail_rows.push(
                text(detail.to_owned())
                    .font(mono(11.5, 400.0, 16.0, -0.015))
                    .color(if is_failed && !has_output {
                        t.red
                    } else {
                        t.text_2
                    })
                    .max_w(inner_max_w)
                    .wrap()
                    .wrap_anywhere(),
            );
        }

        if let Some(output) = spec.output.map(str::trim).filter(|o| !o.is_empty()) {
            detail_rows.push(
                text(output.to_owned())
                    .font(mono(11.0, 400.0, 16.0, -0.015))
                    .color(if is_failed { t.red } else { t.text_3 })
                    .max_w(inner_max_w)
                    .wrap()
                    .wrap_anywhere(),
            );
        }

        let total = detail_rows.len();
        let mut tree = col()
            .key(format!("{}-details", spec.key))
            .w_full()
            .pl(10.0)
            .pr(4.0)
            .pb(4.0);
        for (idx, content) in detail_rows.into_iter().enumerate() {
            let last = idx + 1 == total;
            let guides = Guides {
                trunks: Vec::new(),
                elbow: Some(Elbow {
                    axis: 0.0,
                    reach: 12.0,
                    middle: 11.0,
                    last,
                }),
                bridge: None,
            };
            tree = tree.child(
                el().w_full()
                    .pl(16.0)
                    .py(3.0)
                    .child(tree_guides(t, guides))
                    .child(content),
            );
        }
        block = block.child(tree);
    }

    block
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityGroupGlyph {
    Running,
    ActiveThinking,
    Failed,
    Done,
    SettledThinking,
}

pub struct ActivityGroupSpec<'a> {
    pub key: &'a str,
    pub primary: &'a str,
    pub running_label: Option<&'a str>,
    pub failed_label: Option<&'a str>,
    pub thinking_label: Option<&'a str>,
    pub duration: Option<&'a str>,
    pub a11y_label: &'a str,
    pub glyph: ActivityGroupGlyph,
    pub is_active: bool,
    pub is_failed_only: bool,
    pub expanded: bool,
    pub bottom_gap: f32,
}

#[allow(clippy::too_many_arguments)]
pub fn activity_group_row(
    t: &Tokens,
    spec: ActivityGroupSpec<'_>,
    children: Vec<El>,
    rev: &LiveRev,
    step: &Rc<Cell<u64>>,
    shimmer: &Live<Color>,
    live_timer: Option<&LiveText>,
    animated: bool,
    on_toggle: impl Fn(&mut crate::app::AppState) + 'static,
) -> El {
    let status_glyph = match spec.glyph {
        ActivityGroupGlyph::Running => {
            spinner_ring_live(t.orange_spinner, 13.0, 1.8, rev, step, animated)
        }
        ActivityGroupGlyph::ActiveThinking => el()
            .size(13.0, 13.0)
            .center()
            .shrink()
            .a11y_hidden()
            .child(stars_indicator_live(t, 14.0, rev, step, animated)),
        ActivityGroupGlyph::Failed => failed_circle(t, 13.0),
        ActivityGroupGlyph::Done => completed_check(t, 13.0),
        ActivityGroupGlyph::SettledThinking => el()
            .size(13.0, 13.0)
            .center()
            .shrink()
            .a11y_hidden()
            .child(icon(&icons::SPARKLE, 12.0).color(t.text_3)),
    };

    let mut primary_el = text(spec.primary.to_owned())
        .font(sans(12.5, 500.0, 17.0, -0.004))
        .color(if spec.is_failed_only { t.red } else { t.text_2 })
        .min_w(0.0)
        .truncate();
    if spec.is_active && animated {
        primary_el = primary_el.live_text_color(shimmer.smooth_with(Anim::INSTANT));
    }

    let mut summary = row()
        .min_w(0.0)
        .shrink()
        .gap(5.0)
        .center_y()
        .child(primary_el);
    for (label, color) in [
        (spec.running_label, t.text_3),
        (spec.failed_label, t.red),
        (spec.thinking_label, t.text_3),
    ] {
        if let Some(badge) = label {
            summary = summary
                .child(
                    text("·")
                        .font(sans(12.0, 400.0, 17.0, 0.0))
                        .color(t.text_3)
                        .shrink()
                        .a11y_hidden(),
                )
                .child(
                    text(badge.to_owned())
                        .font(sans(12.0, 500.0, 17.0, -0.004))
                        .color(color)
                        .shrink(),
                );
        }
    }

    let duration_el = spec.duration.map(|dur| {
        let mut el = text(dur.to_owned())
            .font(mono(10.5, 400.0, 14.0, -0.02))
            .color(t.text_3)
            .shrink()
            .a11y_hidden();
        if spec.is_active
            && animated
            && let Some(timer) = live_timer
        {
            el = el.live_text_reflow(timer);
        }
        el
    });

    let chevron = icon(&icons::CHEVRON_RIGHT, 13.0)
        .color(t.text_3)
        .icon_rotation(if spec.expanded { FRAC_PI_2 } else { 0.0 })
        .shrink()
        .a11y_hidden();

    let head = row()
        .key(spec.key.to_owned())
        .w_full()
        .min_h(26.0)
        .px(4.0)
        .py(3.0)
        .gap(7.0)
        .center_y()
        .radius(7.0)
        .role("button")
        .label(spec.a11y_label.to_owned())
        .expanded(spec.expanded)
        .hover_fill(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .on_press(on_toggle)
        .child(status_glyph)
        .child(summary)
        .child(spacer())
        .children(duration_el)
        .child(chevron);

    let mut block = col().w_full().pb(spec.bottom_gap).child(head);
    if !children.is_empty() {
        let guide_ink = t.board.foreground_icon_quaternary;
        let guide = canvas_with(move |[_, h], _| {
            Shape::new().line(
                [6.5, 2.0],
                [6.5, (h - 2.0).max(2.0)],
                1.0,
                LineCap::Butt,
                guide_ink,
            )
        })
        .w(13.0)
        .self_stretch()
        .shrink()
        .a11y_hidden();

        let items_row = row()
            .key(format!("{}-items", spec.key))
            .w_full()
            .pl(4.0)
            .pr(0.0)
            .pt(2.0)
            .pb(2.0)
            .gap(7.0)
            .items_start()
            .child(guide)
            .child(col().grow(1.0).min_w(0.0).children(children));
        block = block.child(items_row);
    }

    block
}
