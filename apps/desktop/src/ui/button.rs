use rune::{Color, Cursor, El, Icon, el, icon, row, text};

use super::sans;
use crate::theme::Tokens;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonKind {
    #[default]
    Primary,
    Success,
    Outline,
    Ghost,
}

pub struct Button {
    key: String,
    label: String,
    kind: ButtonKind,
    height: f32,
    padding: f32,
    radius: f32,
    font_size: f32,
    icon: Option<(&'static Icon, f32)>,
    disabled: bool,
}

impl Button {
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            kind: ButtonKind::Primary,
            height: 30.0,
            padding: 12.0,
            radius: 9.0,
            font_size: 12.0,
            icon: None,
            disabled: false,
        }
    }

    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn small(mut self) -> Self {
        self.height = 26.0;
        self.padding = 10.0;
        self.radius = 7.0;
        self.font_size = 11.5;
        self
    }

    pub fn large(mut self) -> Self {
        self.height = 32.0;
        self.radius = 8.0;
        self.font_size = 11.5;
        self
    }

    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = padding;
        self
    }

    pub fn icon(mut self, icon: &'static Icon, size: f32) -> Self {
        self.icon = Some((icon, size));
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn build(self, t: &Tokens) -> El {
        let solid = matches!(self.kind, ButtonKind::Primary | ButtonKind::Success);
        let (fill, ink) = match self.kind {
            ButtonKind::Primary => (t.blue_btn, t.blue_btn_text),
            ButtonKind::Success => (t.green_btn, t.green_btn_text),
            ButtonKind::Outline => (Color::TRANSPARENT, t.text_2),
            ButtonKind::Ghost => (Color::TRANSPARENT, t.muted),
        };
        let weight = if solid { 600.0 } else { 500.0 };
        let hovered = if solid { ink } else { t.text };
        let mut button = row()
            .key(self.key)
            .role("button")
            .label(self.label.clone())
            .h(self.height)
            .px(self.padding)
            .gap(6.0)
            .center()
            .radius(self.radius)
            .fill(fill);
        if self.kind == ButtonKind::Outline {
            button = button.border(1.0, t.line_strong);
        }
        if let Some((glyph, size)) = self.icon {
            button = button.child(
                icon(glyph, size)
                    .color(ink)
                    .group_color(hovered)
                    .a11y_hidden(),
            );
        }
        button = button.child(
            text(self.label)
                .font(sans(self.font_size, weight, self.font_size * 1.45, -0.005))
                .color(ink)
                .group_color(hovered)
                .a11y_hidden(),
        );
        if self.disabled {
            return button.opacity(0.5).disabled(true);
        }
        button = button
            .hover_group()
            .press_scale(0.985)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 2.0, t.blue);
        if solid {
            button.hover_brightness(1.08)
        } else {
            button.hover(t.hover)
        }
    }
}

pub fn icon_button(
    t: &Tokens,
    key: impl Into<String>,
    label: impl Into<String>,
    glyph: &'static Icon,
    icon_size: f32,
    size: f32,
) -> El {
    let label = label.into();
    el().key(key.into())
        .role("button")
        .label(label.clone())
        .help(label)
        .size(size, size)
        .center()
        .radius((size * 0.28).round())
        .hover(t.hover)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.blue)
        .child(
            icon(glyph, icon_size)
                .color(t.muted)
                .group_color(t.text)
                .a11y_hidden(),
        )
}

pub fn text_button(t: &Tokens, key: impl Into<String>, label: impl Into<String>, size: f32) -> El {
    let label = label.into();
    el().key(key.into())
        .role("button")
        .label(label.clone())
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.blue)
        .child(
            text(label)
                .font(sans(size, 500.0, size * 1.45, 0.0))
                .color(t.text_2)
                .group_color(t.text)
                .a11y_hidden(),
        )
}
