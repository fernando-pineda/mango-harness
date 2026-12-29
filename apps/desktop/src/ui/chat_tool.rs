use std::cell::Cell;
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;

use mh_protocol::chat::ActivityKind;
use mh_protocol::history::ToolCallStatus;
use rune::{Anim, Color, Cursor, El, Icon, Live, LiveRev, col, el, icon, row, spacer, text};

use super::progress::{completed_check, failed_circle, spinner_ring_live};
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

    let extra_targets: Vec<&str> = spec
        .targets
        .iter()
        .map(String::as_str)
        .filter(|item| Some(*item) != spec.target)
        .collect();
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
    let primary_chip = spec
        .target
        .filter(|tgt| !tgt.trim().is_empty())
        .map(|tgt| resource_chip(t, tgt, chip_max_w));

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

    let a11y_label = match spec.target {
        Some(tgt) if !tgt.is_empty() => format!("{} {tgt}", spec.title),
        _ => spec.title.to_owned(),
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
