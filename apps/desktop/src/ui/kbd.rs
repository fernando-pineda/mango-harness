use rune::{El, el, text};

use super::caption_1_semibold;
use crate::theme::Tokens;

pub fn kbd(t: &Tokens, keys: impl Into<String>) -> El {
    let b = t.board;
    el().px(4.0)
        .py(2.0)
        .center()
        .radius(10.0)
        .fill(b.kbd_background)
        .child(
            text(keys.into())
                .font(caption_1_semibold().tracking(0.0))
                .color(b.kbd_foreground),
        )
}
