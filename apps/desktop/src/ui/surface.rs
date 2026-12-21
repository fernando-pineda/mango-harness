use rune::{Color, El, HelpLook, TxHandler, el, rule, text};

use super::sans;
use crate::theme::Tokens;

pub fn hairline(t: &Tokens) -> El {
    rule(1.0, t.line_soft).w_full().a11y_hidden()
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

pub fn toast(t: &Tokens, message: impl Into<String>) -> El {
    el().key("toast")
        .role("status")
        .px(12.0)
        .py(8.0)
        .max_w(520.0)
        .radius(9.0)
        .fill(t.menu)
        .border(1.0, t.line_strong)
        .shadow(22.0, 56.0, t.shadow)
        .child(
            text(message.into())
                .font(sans(12.0, 400.0, 18.0, 0.0))
                .color(t.text)
                .wrap()
                .shrink(),
        )
}

pub fn tooltip_look(t: &Tokens, dark: bool) -> HelpLook {
    HelpLook::system(dark)
        .fill(t.menu)
        .ink(t.text)
        .ring(1.0, t.menu_border)
        .radius(7.0)
        .padding(8.0, 5.0)
        .font(sans(11.0, 400.0, 15.0, 0.0))
        .gap(6.0)
        .delay(0.45)
        .skip_delay(0.3)
}
