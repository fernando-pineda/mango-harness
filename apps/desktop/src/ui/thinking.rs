use std::cell::Cell;
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;

use rune::{
    Anim, Color, Cursor, El, LineCap, Live, LiveRev, LiveText, Shape, canvas_with, col, el, icon,
    row, text,
};

use super::progress::stars_indicator_live;
use super::{icons, mono, sans};
use crate::theme::Tokens;

pub struct ThinkingSpec<'a> {
    pub key: &'a str,
    pub label: &'a str,
    pub elapsed: Option<&'a str>,
    pub reasoning: &'a str,
    pub active: bool,
    pub expanded: bool,
    pub bottom_gap: f32,
    pub max_w: f32,
}

#[allow(clippy::too_many_arguments)]
pub fn agent_thinking_row(
    t: &Tokens,
    spec: ThinkingSpec<'_>,
    rev: &LiveRev,
    step: &Rc<Cell<u64>>,
    shimmer: &Live<Color>,
    live_timer: Option<&LiveText>,
    animated: bool,
    on_toggle: impl Fn(&mut crate::app::AppState) + 'static,
) -> El {
    let has_reasoning = !spec.reasoning.trim().is_empty();
    // Keep both active stars and settled sparkle centered in a fixed 13x13 box
    // so icon centers and the vertical guide share x = 10.5px with tool rows.
    let indicator = el()
        .size(13.0, 13.0)
        .center()
        .shrink()
        .child(if spec.active {
            stars_indicator_live(t, 14.0, rev, step, animated)
        } else {
            icon(&icons::SPARKLE, 12.0)
                .color(t.text_3)
                .shrink()
                .a11y_hidden()
        });

    let mut title = text(spec.label.to_owned())
        .font(sans(12.5, 500.0, 17.0, -0.004))
        .color(if spec.active { t.text_2 } else { t.text_3 })
        .min_w(0.0)
        .truncate();
    if spec.active && animated {
        title = title.live_text_color(shimmer.smooth_with(Anim::INSTANT));
    }

    let elapsed_el = spec.elapsed.map(|dur| {
        let mut el = text(dur.to_owned())
            .font(mono(11.0, 400.0, 15.0, -0.02))
            .color(t.text_3)
            .shrink()
            .a11y_hidden();
        if spec.active
            && animated
            && let Some(timer) = live_timer
        {
            el = el.live_text_reflow(timer);
        }
        el
    });

    let chevron = has_reasoning.then(|| {
        icon(&icons::CHEVRON_RIGHT, 13.0)
            .color(t.text_3)
            .icon_rotation(if spec.expanded { FRAC_PI_2 } else { 0.0 })
            .shrink()
            .a11y_hidden()
    });

    let mut head = row()
        .key(spec.key.to_owned())
        .w_full()
        .min_h(26.0)
        .px(4.0)
        .py(3.0)
        .gap(7.0)
        .center_y()
        .radius(7.0)
        .child(indicator)
        .child(title)
        .children(elapsed_el)
        .children(chevron);

    if has_reasoning {
        head = head
            .role("button")
            .label(spec.label.to_owned())
            .expanded(spec.expanded)
            .hover_fill(t.hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .press_on_return()
            .focus_ring(2.0, 0.0, t.board.border_focus_ring)
            .on_press(on_toggle);
    } else {
        head = head.role("status").label(spec.label.to_owned());
    }

    let mut block = col().w_full().pb(spec.bottom_gap).child(head);
    if spec.expanded && has_reasoning {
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
        .h_full()
        .shrink()
        .a11y_hidden();

        let body = row()
            .key(format!("{}-body", spec.key))
            .w_full()
            .pl(4.0)
            .pr(4.0)
            .pt(2.0)
            .pb(4.0)
            .gap(7.0)
            .items_start()
            .child(guide)
            .child(
                el().grow(1.0).min_w(0.0).child(
                    text(spec.reasoning.trim().to_owned())
                        .font(sans(12.0, 400.0, 18.0, 0.0))
                        .color(t.text_3)
                        .max_w((spec.max_w - 28.0).max(120.0))
                        .wrap()
                        .wrap_anywhere(),
                ),
            );
        block = block.child(body);
    }
    block
}
