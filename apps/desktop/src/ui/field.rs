use rune::{
    El, ScrollSpec, SecretInput, TextEdit, TextStyle, col, icon, row, secret_input, text_input,
};

use super::{icons, mono, sans};
use crate::theme::Tokens;

fn control<S: 'static>(
    t: &Tokens,
    edit: &TextEdit,
    style: TextStyle,
    label: &str,
    placeholder: &str,
    access: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static,
) -> El {
    inked(t, text_input(edit, style), label)
        .placeholder(placeholder.to_string(), t.muted)
        .on_edit(access)
}

fn inked(t: &Tokens, input: El, label: &str) -> El {
    input
        .label(label.to_string())
        .color(t.text)
        .caret_color(t.blue)
        .selection_color(t.blue.alpha(0.28))
}

fn boxed(t: &Tokens, key: &str, input: El) -> El {
    input
        .key(key.to_string())
        .single_line()
        .w_full()
        .h(32.0)
        .px(9.0)
        .py(8.0)
        .radius(8.0)
        .fill(t.composer)
        .border(1.0, t.line)
        .focus_within_ring(3.0, 0.0, t.focus_ring)
}

fn code() -> TextStyle {
    mono(11.0, 400.0, 16.0, -0.02)
}

pub fn text_field<S: 'static>(
    t: &Tokens,
    key: &str,
    edit: &TextEdit,
    label: &str,
    placeholder: &str,
    monospace: bool,
    access: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static,
) -> El {
    let style = if monospace {
        code()
    } else {
        sans(11.5, 400.0, 16.0, 0.0)
    };
    let input = control(t, edit, style, label, placeholder, access);
    boxed(t, key, input)
}

pub fn secret_field<S: 'static>(
    t: &Tokens,
    key: &str,
    secret: &SecretInput,
    label: &str,
    access: impl for<'a> Fn(&'a mut S) -> &'a mut SecretInput + 'static,
) -> El {
    let input = inked(t, secret_input(secret, code()), label).on_secret_edit(access);
    boxed(t, key, input)
}

pub fn text_area<S: 'static>(
    t: &Tokens,
    key: &str,
    edit: &TextEdit,
    label: &str,
    style: TextStyle,
    height: f32,
    access: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static,
) -> El {
    let input = control(t, edit, style, label, "", access)
        .key(key.to_string())
        .return_inserts_newline(true)
        .reveal_caret_on_focus(true)
        .wrap_anywhere()
        .w_full();
    col()
        .role("textbox")
        .w_full()
        .h(height)
        .px(13.0)
        .py(12.0)
        .radius(10.0)
        .fill(t.composer)
        .border(1.0, t.line)
        .focus_within_ring(3.0, 0.0, t.focus_ring)
        .child(
            col()
                .key(format!("{key}-scroll"))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(input),
        )
}

pub fn search_field<S: 'static>(
    t: &Tokens,
    key: &str,
    edit: &TextEdit,
    placeholder: &str,
    height: f32,
    access: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static,
) -> El {
    row()
        .role("textbox")
        .w_full()
        .h(height)
        .px(9.0)
        .gap(7.0)
        .center_y()
        .radius(8.0)
        .fill(t.search_bg)
        .focus_within_ring(1.0, -1.0, t.line_strong)
        .child(
            icon(&icons::SEARCH, 14.0)
                .color(t.muted.alpha(0.85))
                .a11y_hidden(),
        )
        .child(
            control(
                t,
                edit,
                sans(11.5, 400.0, 16.0, 0.0),
                placeholder,
                placeholder,
                access,
            )
            .key(key.to_string())
            .single_line()
            .grow(1.0)
            .min_w(0.0),
        )
}
