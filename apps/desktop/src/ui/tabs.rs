use rune::{Cursor, El, el, text};

use super::sans;
use crate::theme::Tokens;

pub fn tab(
    t: &Tokens,
    key: impl Into<String>,
    label: impl Into<String>,
    active: bool,
    height: f32,
    size: f32,
) -> El {
    let label = label.into();
    let weight = if active { 600.0 } else { 500.0 };
    let mut tab = el()
        .key(key.into())
        .role("tab")
        .label(label.clone())
        .checked(active)
        .h(height)
        .px((size * 0.64).round())
        .center()
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_selected(active)
        .focus_ring(2.0, 0.0, t.blue)
        .child(
            text(label)
                .font(sans(size, weight, size * 1.45, 0.0))
                .color(if active { t.text } else { t.muted })
                .group_color(t.text)
                .a11y_hidden(),
        );
    if active {
        tab = tab.child(
            el().key("underline")
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(1.5)
                .fill(t.text)
                .a11y_hidden(),
        );
    }
    tab
}
