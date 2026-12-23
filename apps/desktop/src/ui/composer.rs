use rune::{Color, El, Icon, PillStyle, Shadow, Span, TextEdit, col, el, icon};

use super::button::{COLOR, gradient_faces, pressable, shadowed, with_offset_ring};
use super::icons;
use crate::theme::Tokens;

const BUTTON: f32 = 36.0;
const GLYPH: f32 = 18.0;

pub fn composer_card(t: &Tokens) -> El {
    let b = t.board;
    let card = col()
        .w_full()
        .padding(10.0)
        .radius(24.0)
        .fill(b.background_primary_default)
        .border(1.0, b.border_button_default);
    let layer = |y: f32, blur: f32| Shadow {
        y,
        blur,
        color: Color::BLACK.alpha(0.04),
        ..Shadow::default()
    };
    shadowed(card, &[layer(1.0, 1.0), layer(4.0, 6.0)])
}

pub fn composer_add(t: &Tokens, key: &str, label: &str) -> El {
    ghost_round(t, key, label, &icons::PLUS)
}

pub fn composer_mic(t: &Tokens, key: &str, label: &str) -> El {
    ghost_round(t, key, label, &icons::MIC)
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

pub fn composer_stop(t: &Tokens, key: &str, label: &str, disabled: bool) -> El {
    let b = t.board;
    let button = el()
        .size(BUTTON, BUTTON)
        .center()
        .radius(BUTTON / 2.0)
        .help(label.to_string())
        .fill(b.text_primary)
        .hover_fill(b.text_primary.alpha(0.85))
        .hover_motion(COLOR, COLOR)
        .child(
            icon(&icons::STOP, GLYPH)
                .color(b.background_full)
                .a11y_hidden(),
        );
    let button = if disabled {
        button.opacity(0.4)
    } else {
        with_offset_ring(button, BUTTON / 2.0, b)
    };
    pressable(button, key.into(), label.into(), disabled).press_group()
}

fn ghost_round(t: &Tokens, key: &str, label: &str, glyph: &'static Icon) -> El {
    let b = t.board;
    let button = el()
        .size(BUTTON, BUTTON)
        .center()
        .radius(BUTTON / 2.0)
        .help(label.to_string())
        .fill(Color::TRANSPARENT)
        .hover_fill(b.background_primary_hover)
        .hover_motion(COLOR, COLOR)
        .child(
            icon(glyph, GLYPH)
                .color(b.foreground_icon_secondary)
                .a11y_hidden(),
        );
    pressable(button, key.into(), label.into(), false).focus_ring(2.0, 0.0, b.border_focus_ring)
}

pub fn with_tokens(t: &Tokens, input: El, edit: &TextEdit) -> El {
    let b = t.board;
    let folder_style = PillStyle::new()
        .bg(b.dropdown_item_hover_background)
        .fg(b.text_primary)
        .icon(&icons::FOLDER)
        .radius(6.0)
        .pad_x(4.0)
        .margin_x(1.0);
    let mention_style = PillStyle::new()
        .bg(b.dropdown_item_hover_background)
        .fg(b.text_primary)
        .radius(6.0)
        .pad_x(5.0)
        .margin_x(1.0);
    let command_style = PillStyle::new()
        .bg(b.button_ghost_background)
        .fg(b.button_ghost_foreground)
        .radius(6.0)
        .pad_x(5.0)
        .margin_x(1.0);
    let labels: Vec<Span> = edit
        .pills()
        .map(|(range, _)| Span::new(range.start, range.end).weight(500.0))
        .collect();
    input
        .pill_style(move |label| {
            if label.starts_with('/') {
                command_style
            } else if label.starts_with('@') {
                mention_style
            } else {
                folder_style
            }
        })
        .spans(labels)
}
