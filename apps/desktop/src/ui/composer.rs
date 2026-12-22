use rune::{Color, El, Icon, PillStyle, Shadow, Span, TextEdit, col, el, icon};

use super::button::{COLOR, gradient_faces, pressable, shadowed, with_offset_ring};
use super::icons;
use crate::theme::Tokens;

const BUTTON: f32 = 36.0;
const GLYPH: f32 = 20.0;
const BOARD_SURFACE: bool = true;

pub fn composer_card(t: &Tokens) -> El {
    let card = col().w_full().padding(10.0).radius(24.0);
    if !BOARD_SURFACE {
        return card.fill(t.composer).border(1.0, t.composer_border);
    }
    let layer = |y: f32, blur: f32| Shadow {
        y,
        blur,
        color: Color::BLACK.alpha(0.02),
        ..Shadow::default()
    };
    shadowed(
        card.fill(t.board.background_primary_default),
        &[layer(1.0, 0.5), layer(4.0, 2.0)],
    )
}

pub fn composer_add(t: &Tokens, key: &str, label: &str) -> El {
    let b = t.board;
    round(t, key, label, &icons::PLUS)
        .fill(b.composer_panel_add_background)
        .hover_fill(b.composer_panel_add_hover_background)
}

pub fn composer_mic(t: &Tokens, key: &str, label: &str) -> El {
    let b = t.board;
    let button = round(t, key, label, &icons::MIC)
        .fill(b.background_primary_default)
        .hover_fill(b.background_primary_hover)
        .border(1.0, b.border_button_default);
    shadowed(button, &b.shadow_xs)
}

pub fn composer_send(t: &Tokens, key: &str, label: &str, disabled: bool) -> El {
    let b = t.board;
    let button = el()
        .size(BUTTON, BUTTON)
        .center()
        .radius(BUTTON / 2.0)
        .help(label.to_string())
        .children(gradient_faces(&b.button_primary, BUTTON / 2.0, disabled))
        .child(icon(&icons::SEND, GLYPH).color(b.text_white).a11y_hidden());
    let button = if disabled {
        button.opacity(0.4)
    } else {
        with_offset_ring(button, BUTTON / 2.0, b)
    };
    pressable(button, key.into(), label.into(), disabled).press_group()
}

fn round(t: &Tokens, key: &str, label: &str, glyph: &'static Icon) -> El {
    let b = t.board;
    let button = el()
        .size(BUTTON, BUTTON)
        .center()
        .radius(BUTTON / 2.0)
        .help(label.to_string())
        .hover_motion(COLOR, COLOR)
        .child(
            icon(glyph, GLYPH)
                .color(b.foreground_icon_primary)
                .a11y_hidden(),
        );
    pressable(button, key.into(), label.into(), false).focus_ring(2.0, 0.0, b.border_focus_ring)
}

pub fn with_tokens(t: &Tokens, input: El, edit: &TextEdit) -> El {
    let b = t.board;
    let style = PillStyle::new()
        .bg(b.dropdown_item_hover_background)
        .fg(b.text_primary)
        .icon(&icons::FOLDER)
        .radius(6.0)
        .pad_x(4.0)
        .margin_x(1.0);
    let labels: Vec<Span> = edit
        .pills()
        .map(|(range, _)| Span::new(range.start, range.end).weight(500.0))
        .collect();
    input.pill_style(move |_| style).spans(labels)
}
