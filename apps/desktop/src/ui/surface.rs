use rune::{Color, El, HelpLook, ScrollFade, ScrollSpec, Side, TxHandler, el, rule, text};

use super::caption_1_medium;
use crate::theme::Tokens;

const EDGE: f32 = 24.0;

pub(super) fn fading_scroll(list: El) -> El {
    let top = ScrollFade::strength(EDGE)
        .linear()
        .full_at(EDGE)
        .blur(4.0)
        .with_end(ScrollFade::strength(0.0));
    list.scroll(ScrollSpec::default())
        .scroll_fade(top)
        .scroll_margin(EDGE)
}

pub fn hairline(t: &Tokens) -> El {
    rule(1.0, t.board.separator_border).w_full().a11y_hidden()
}

pub fn vline(t: &Tokens) -> El {
    el().w(1.0).h_full().fill(t.line).a11y_hidden()
}

pub fn dot(color: Color, size: f32) -> El {
    el().size(size, size)
        .radius(size / 2.0)
        .fill(color)
        .a11y_hidden()
}

pub fn scrim(key: impl Into<String>, color: Color) -> El {
    el().key(key.into())
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .role("none")
        .a11y_hidden()
        .fill(color)
        .on_press(TxHandler::any(|tx| tx.live_only()))
}

pub fn tooltip_look(t: &Tokens, dark: bool) -> HelpLook {
    let b = t.board;
    HelpLook::system(dark)
        .fill(b.background_primary_default)
        .ink(b.text_primary)
        .ring(1.0, b.border_button_default)
        .radius(8.0)
        .padding(11.0, 7.0)
        .font(caption_1_medium())
        .max_width(Some(240.0))
        .shadows(b.shadow_dropdown)
        .side(Side::Top)
        .arrow(6.0)
        .gap(4.0)
        .fade(0.2, 0.2, 0.9)
        .delay(0.0)
        .skip_delay(0.0)
        .on_focus(true)
}
