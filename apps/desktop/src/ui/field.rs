use std::rc::Rc;

use mh_i18n::Text;
use rune::{
    Color, El, Key, KeyEvent, ScrollSpec, SecretInput, TextEdit, TextStyle, Tx, col, icon, row,
    secret_input, text, text_input,
};

use super::button::{COLOR, CloseSize, close_button};
use super::{body_2_regular, body_medium, body_regular, icons};
use crate::theme::Tokens;

const CLEAR_SEARCH: Text = Text::new("Clear search", "Borrar la búsqueda");
const RING: f32 = 2.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FieldSize {
    #[default]
    Medium,
    Small,
}

impl FieldSize {
    fn height(self) -> f32 {
        match self {
            Self::Medium => 36.0,
            Self::Small => 32.0,
        }
    }

    fn end_padding(self) -> f32 {
        match self {
            Self::Medium => 8.0,
            Self::Small => 6.0,
        }
    }
}

impl From<f32> for FieldSize {
    fn from(height: f32) -> Self {
        if height > 32.0 {
            Self::Medium
        } else {
            Self::Small
        }
    }
}

pub fn field_box(t: &Tokens, content: El) -> El {
    let b = t.board;
    content
        .radius(10.0)
        .fill(b.background_tertiary_default)
        .border(RING, Color::TRANSPARENT)
        .hover_border(b.border_button_hover)
        .hover_motion(COLOR, COLOR)
        .focus_within_ring(RING, -RING, b.border_button_active)
}

pub fn area_box(t: &Tokens, content: El) -> El {
    field_box(t, col().role("textbox").w_full().px(12.0).py(8.0)).child(content)
}

pub fn field_label(t: &Tokens, name: impl Into<String>) -> El {
    text(name.into())
        .font(body_medium())
        .color(t.board.text_primary)
}

fn inked(t: &Tokens, input: El, label: &str) -> El {
    let b = t.board;
    input
        .label(label.to_string())
        .color(b.text_primary)
        .caret_color(b.text_primary)
        .selection_color(b.accent_500.alpha(0.28))
}

pub fn input(t: &Tokens, edit: &TextEdit, style: TextStyle, label: &str, placeholder: &str) -> El {
    let b = t.board;
    let hint = if edit.focused {
        b.text_primary
    } else {
        b.text_tertiary
    };
    inked(t, text_input(edit, style), label).placeholder(placeholder.to_string(), hint)
}

fn boxed(t: &Tokens, key: &str, input: El) -> El {
    let size = FieldSize::Small;
    let input = input
        .key(key.to_string())
        .single_line()
        .w_full()
        .h(size.height())
        .pl(size.end_padding() + 4.0)
        .pr(size.end_padding())
        .py(6.0);
    field_box(t, input)
}

fn code() -> TextStyle {
    body_2_regular().lh(20.0).mono()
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
    let style = if monospace { code() } else { body_regular() };
    let input = input(t, edit, style, label, placeholder).on_edit(access);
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
    let input = input(t, edit, style, label, "")
        .on_edit(access)
        .key(key.to_string())
        .return_inserts_newline(true)
        .reveal_caret_on_focus(true)
        .wrap_anywhere()
        .w_full();
    area_box(
        t,
        col()
            .key(format!("{key}-scroll"))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .child(input),
    )
    .h(height)
}

pub fn search_field<S: 'static>(
    t: &Tokens,
    key: &str,
    edit: &TextEdit,
    placeholder: &str,
    size: impl Into<FieldSize>,
    access: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static,
) -> El {
    let b = t.board;
    let size = size.into();
    let access = Rc::new(access);
    let (cleared, escaped) = (Rc::clone(&access), Rc::clone(&access));
    let field_key = key.to_string();
    let clear = close_button(
        t,
        format!("{key}-clear"),
        CLEAR_SEARCH.get(t.lang),
        CloseSize::Xxs,
    )
    .fill(b.background_tertiary_hover)
    .focusable(false)
    .on_press(move |s: &mut S, tx: &mut Tx| {
        cleared(s).replace_text_recorded("");
        tx.focus(&field_key, false);
    });
    let query = input(t, edit, body_regular(), placeholder, placeholder)
        .on_edit(move |s: &mut S| access(s))
        .on_input_key(move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
            let edit = escaped(s);
            let clears = ev.key == Key::Escape && !edit.text.is_empty();
            if clears {
                edit.replace_text_recorded("");
            }
            clears
        })
        .key(key.to_string())
        .single_line()
        .pl(4.0)
        .grow(1.0)
        .min_w(0.0);
    let bar = row()
        .role("textbox")
        .w_full()
        .h(size.height())
        .pl(8.0)
        .pr(size.end_padding())
        .gap(8.0)
        .center_y()
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .center_y()
                .child(
                    icon(&icons::SEARCH, 20.0)
                        .color(b.foreground_icon_tertiary)
                        .a11y_hidden(),
                )
                .child(query),
        )
        .child(
            row()
                .size(16.0, 16.0)
                .mr(2.0)
                .children((!edit.text.is_empty()).then_some(clear)),
        );
    field_box(t, bar).radius(size.height() / 2.0)
}
