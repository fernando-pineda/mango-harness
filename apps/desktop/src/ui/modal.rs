use rune::{Color, Cursor, Curve, Easing, El, Icon, Transition, col, icon, row, text};

use super::button::COLOR;
use super::popover::EASE_OUT;
use super::surface::fading_scroll;
use super::{body_medium, scrim, shadowed, title_3_medium};
use crate::theme::Tokens;

pub const MODAL_RADIUS: f32 = 24.0;
const SHEET: Curve = Curve::tween(0.3, Easing::cubic(0.32, 0.72, 0.0, 1.0));
const FADE: Curve = Curve::tween(0.3, EASE_OUT);
const WIDE_WINDOW: f32 = 1024.0;
const TITLE_H: f32 = 26.0;

pub fn modal_backdrop(key: &str) -> El {
    scrim(key, Color::BLACK.alpha(0.7))
        .transition(Transition::opacity())
        .transition_motion(FADE, FADE)
}

pub fn modal(t: &Tokens, key: impl Into<String>, label: impl Into<String>) -> El {
    shadowed(row(), &t.board.shadow_xs)
        .key(key.into())
        .role("dialog")
        .label(label.into())
        .radius(MODAL_RADIUS)
        .fill(t.board.background_full)
        .transition(Transition::scale(0.85).combined(Transition::blur(4.0)))
        .transition_motion(SHEET, SHEET)
}

pub fn modal_rail(t: &Tokens, window: f32, label: impl Into<String>, items: Vec<El>) -> El {
    let b = t.board;
    let label = label.into();
    col()
        .role("navigation")
        .label(label.clone())
        .w(if window < WIDE_WINDOW { 192.0 } else { 240.0 })
        .h_full()
        .padding(10.0)
        .fill(b.background_secondary_default)
        .border_sides([0.0, 1.0, 0.0, 0.0], b.separator_border)
        .border_layout()
        .child(
            col()
                .pt(4.0)
                .gap(6.0)
                .child(
                    text(label)
                        .font(body_medium())
                        .color(b.text_secondary)
                        .pl(8.0),
                )
                .child(col().gap(4.0).children(items)),
        )
}

pub fn rail_item(
    t: &Tokens,
    key: impl Into<String>,
    label: impl Into<String>,
    glyph: &'static Icon,
    selected: bool,
) -> El {
    let label = label.into();
    let ink = if selected {
        t.board.text_primary
    } else {
        t.board.text_secondary
    };
    rail_row(t, key, label.clone(), glyph, selected).child(
        text(label)
            .font(body_medium())
            .color(ink)
            .truncate()
            .a11y_hidden(),
    )
}

pub fn rail_row(
    t: &Tokens,
    key: impl Into<String>,
    label: impl Into<String>,
    glyph: &'static Icon,
    selected: bool,
) -> El {
    let b = t.board;
    let lit = b.background_secondary_hover;
    let row = row()
        .key(key.into())
        .role("tab")
        .label(label.into())
        .checked(selected)
        .padding(8.0)
        .gap(8.0)
        .center_y()
        .radius(10.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, b.border_focus_ring)
        .child(
            icon(glyph, 20.0)
                .color(b.foreground_icon_secondary)
                .a11y_hidden(),
        );
    if selected {
        row.fill(lit)
    } else {
        row.hover_fill(lit.alpha(0.6)).hover_motion(COLOR, COLOR)
    }
}

pub fn modal_title(t: &Tokens, title: impl Into<String>) -> El {
    text(title.into())
        .font(title_3_medium())
        .color(t.board.text_primary)
        .role("heading")
}

pub fn modal_header(title: El, actions: impl IntoIterator<Item = El>) -> El {
    row()
        .pt(32.0)
        .px(32.0)
        .pb(12.0)
        .gap(12.0)
        .items_start()
        .child(title.grow(1.0).min_w(0.0))
        .child(row().h(TITLE_H).center_y().gap(12.0).children(actions))
}

pub fn modal_page(key: impl Into<String>) -> El {
    let page = col().key(key.into()).grow(1.0).min_h(0.0).px(32.0).pb(32.0);
    fading_scroll(page)
}
