use std::f32::consts::PI;

use rune::{Color, Cursor, El, el, icon, row, text};

use super::button::{COLOR, shadowed};
use super::{body_medium, icons};
use crate::theme::Tokens;

pub fn radio_dot(t: &Tokens, selected: bool) -> El {
    let b = t.board;
    if selected {
        shadowed(
            el().size(14.0, 14.0)
                .radius(7.0)
                .linear_gradient(PI, [(0.0, b.accent_500), (1.0, b.accent_600)])
                .center()
                .a11y_hidden()
                .child(el().size(5.0, 5.0).radius(2.5).fill(b.text_white)),
            &b.shadow_checkbox_selected,
        )
        .shrink()
    } else {
        shadowed(
            el().size(14.0, 14.0)
                .radius(7.0)
                .fill(b.background_primary_default)
                .border(1.0, b.border_checkbox_default)
                .a11y_hidden(),
            &b.shadow_xs,
        )
        .shrink()
    }
}

pub fn menu_label(t: &Tokens, label: &str) -> El {
    el().pt(4.0).pl(8.0).child(
        text(label.to_string())
            .font(body_medium())
            .color(t.board.text_secondary),
    )
}

pub fn menu_divider(t: &Tokens) -> El {
    el().h(1.0)
        .mx(-4.0)
        .fill(t.board.border_button_default)
        .a11y_hidden()
}

fn menu_item_base(
    t: &Tokens,
    key: impl Into<String>,
    label: impl Into<String>,
    active: bool,
) -> El {
    let key = key.into();
    let pointed = key.clone();
    let lit = t.board.dropdown_item_hover_background;
    let face = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(10.0)
        .fill(if active { lit } else { Color::TRANSPARENT })
        .group_fill(lit)
        .group_focus_within(key.clone())
        .group_motion(COLOR, COLOR)
        .group_press()
        .press_fill(lit)
        .press_motion(COLOR, COLOR)
        .a11y_hidden();
    row()
        .press_group()
        .key(key)
        .role("option")
        .label(label.into())
        .checked(active)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(10.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_selected(active)
        .focus_ring(0.0, 0.0, Color::TRANSPARENT)
        .on_pointer_move_any(move |_, tx| {
            if tx.focus_visible() && tx.focused() == Some(pointed.as_str()) {
                tx.live_only();
            } else {
                tx.focus(pointed.clone(), true);
            }
        })
        .press_on_return()
        .child(face)
}

pub fn menu_item(t: &Tokens, key: impl Into<String>, label: impl Into<String>, active: bool) -> El {
    menu_item_base(t, key, label, active).h(32.0)
}

pub fn menu_item_flexible(
    t: &Tokens,
    key: impl Into<String>,
    label: impl Into<String>,
    active: bool,
) -> El {
    menu_item_base(t, key, label, active).min_h(32.0).py(6.0)
}

pub struct MenuItem {
    key: String,
    label: String,
    leading: Option<El>,
    detail: Option<String>,
    checked: bool,
}

impl MenuItem {
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            leading: None,
            detail: None,
            checked: false,
        }
    }

    pub fn leading(mut self, mark: El) -> Self {
        self.leading = Some(mark);
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn build(self, t: &Tokens) -> El {
        let b = t.board;
        let label = |label: String, ink| text(label).font(body_medium()).color(ink).a11y_hidden();
        let name = match &self.detail {
            Some(detail) => format!("{} {detail}", self.label),
            None => self.label.clone(),
        };
        let words = row()
            .grow(1.0)
            .min_w(0.0)
            .gap(6.0)
            .child(label(self.label, b.text_primary).shrink().truncate())
            .children(self.detail.map(|detail| label(detail, b.text_secondary)));
        menu_item(t, self.key, name, false)
            .checked(self.checked)
            .focus_selected(self.checked)
            .children(self.leading)
            .child(words)
            .children(
                self.checked
                    .then(|| icon(&icons::CHECK, 16.0).color(b.accent_500).a11y_hidden()),
            )
    }
}
