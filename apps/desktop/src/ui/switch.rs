use rune::{Cursor, El, Spring, el};

use crate::theme::Tokens;

pub fn switch(t: &Tokens, key: impl Into<String>, label: impl Into<String>, on: bool) -> El {
    el().key(key.into())
        .role("switch")
        .label(label.into())
        .checked(on)
        .size(34.0, 20.0)
        .radius(10.0)
        .fill(if on { t.green_btn } else { t.line_strong })
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.blue)
        .motion(Spring::new(0.14, 0.0))
        .child(
            el().key("thumb")
                .size(16.0, 16.0)
                .absolute(if on { 16.0 } else { 2.0 }, 2.0)
                .radius(8.0)
                .fill(if on { rune::Color::WHITE } else { t.text_3 })
                .a11y_hidden(),
        )
}
