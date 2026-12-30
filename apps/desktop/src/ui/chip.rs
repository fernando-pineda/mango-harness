use rune::{Color, Cursor, El, row, text};

use super::button::COLOR;
use super::caption_1_medium;
use crate::theme::Tokens;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChipColor {
    #[default]
    Neutral,
    Lime,
    Yellow,
    Rose,
    Blue,
}

impl ChipColor {
    fn pair(self, t: &Tokens) -> (Color, Color) {
        let b = t.board;
        match self {
            Self::Neutral => (b.background_tertiary_default, b.text_secondary),
            Self::Lime => (b.status_lime_background, b.status_lime_text),
            Self::Yellow => (b.status_yellow_background, b.status_yellow_text),
            Self::Rose => (b.status_rose_background, b.status_rose_text),
            Self::Blue => (b.status_blue_background, b.status_blue_text),
        }
    }
}

fn frame(fill: Color) -> El {
    row()
        .min_h(24.0)
        .px(6.0)
        .py(2.0)
        .center()
        .radius(6.0)
        .fill(fill)
}

pub fn chip(t: &Tokens, label: impl Into<String>, color: ChipColor) -> El {
    let (fill, ink) = color.pair(t);
    frame(fill).child(text(label.into()).font(caption_1_medium()).color(ink))
}

pub fn chip_button(
    t: &Tokens,
    key: impl Into<String>,
    label: impl Into<String>,
    active: bool,
) -> El {
    let b = t.board;
    let fill = if active {
        b.background_tertiary_hover
    } else {
        b.background_tertiary_default
    };
    frame(fill)
        .key(key.into())
        .role("button")
        .label(label.into())
        .gap(4.0)
        .hover_fill(b.background_tertiary_hover)
        .hover_motion(COLOR, COLOR)
        .press_on_space_release()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, b.border_focus_ring)
}
