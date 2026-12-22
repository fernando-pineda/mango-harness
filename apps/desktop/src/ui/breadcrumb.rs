use rune::{Cursor, El, icon, row, text};

use super::button::COLOR;
use super::{caption_1_medium, icons};
use crate::theme::Tokens;

pub fn breadcrumb(t: &Tokens, label: impl Into<String>, trail: Vec<El>) -> El {
    let mut row = row()
        .role("navigation")
        .label(label.into())
        .center_y()
        .gap(10.0)
        .px(4.0);
    for (at, item) in trail.into_iter().enumerate() {
        if at > 0 {
            row = row.child(
                icon(&icons::CHEVRON_RIGHT_SMALL, 12.0)
                    .color(t.board.text_tertiary)
                    .a11y_hidden(),
            );
        }
        row = row.child(item);
    }
    row
}

pub fn breadcrumb_link(t: &Tokens, key: impl Into<String>, label: impl Into<String>) -> El {
    let b = t.board;
    let label = label.into();
    row()
        .key(key.into())
        .role("button")
        .label(label.clone())
        .mx(-4.0)
        .px(4.0)
        .py(2.0)
        .radius(6.0)
        .hover_fill(b.background_primary_hover)
        .hover_motion(COLOR, COLOR)
        .hover_group_pointer()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, b.border_focus_ring)
        .child(
            text(label)
                .font(caption_1_medium())
                .color(b.text_tertiary)
                .group_color(b.text_secondary)
                .group_motion(COLOR, COLOR)
                .a11y_hidden(),
        )
}

pub fn breadcrumb_current(t: &Tokens, label: impl Into<String>) -> El {
    text(label.into())
        .font(caption_1_medium())
        .color(t.board.text_secondary)
        .role("heading")
}
