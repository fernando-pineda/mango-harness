use rune::{Cursor, El, el, row, text};

use super::sans;
use crate::theme::Tokens;

pub fn menu_label(t: &Tokens, label: &str) -> El {
    el().pt(6.0).px(8.0).pb(4.0).child(
        text(label.to_uppercase())
            .font(sans(9.5, 600.0, 14.0, 0.09))
            .color(t.muted),
    )
}

pub fn menu_item(t: &Tokens, key: impl Into<String>, label: impl Into<String>, active: bool) -> El {
    row()
        .key(key.into())
        .role("option")
        .label(label.into())
        .checked(active)
        .h(32.0)
        .px(9.0)
        .gap(8.0)
        .center_y()
        .radius(7.0)
        .fill(if active {
            t.selected
        } else {
            rune::Color::TRANSPARENT
        })
        .hover(t.hover)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_selected(active)
        .focus_ring(2.0, -2.0, t.blue)
        .press_on_return()
}
