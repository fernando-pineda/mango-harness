use std::f32::consts::{FRAC_PI_2, TAU};

use rune::{Color, El, LineCap, Path, Shape, canvas, el, text};

use super::sans;
use crate::theme::Tokens;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RingSize {
    #[default]
    Md,
    Lg,
}

impl RingSize {
    fn side_and_line(self) -> (f32, f32) {
        match self {
            Self::Md => (24.0, 2.5),
            Self::Lg => (32.0, 3.0),
        }
    }

    fn letter(self) -> f32 {
        match self {
            Self::Md => 9.0,
            Self::Lg => 12.0,
        }
    }
}

pub fn usage_ring(t: &Tokens, provider: &str, used_pct: u8, size: RingSize) -> El {
    let (side, line) = size.side_and_line();
    let sweep = TAU * f32::from(used_pct.min(100)) / 100.0;
    let arc = |shape: Shape, from: f32, to: f32, color: Color| {
        let path = Path::arc([side / 2.0; 2], (side - line) / 2.0, from, to);
        shape.stroke_path(&path, line, LineCap::Round, color)
    };
    let mut shape = arc(Shape::new(), 0.0, TAU, t.board.border_button_default);
    if used_pct > 0 {
        let start = -FRAC_PI_2;
        shape = arc(shape, start, start + sweep, t.provider(provider));
    }
    let letter = provider
        .chars()
        .next()
        .unwrap_or(' ')
        .to_uppercase()
        .to_string();
    el().size(side, side)
        .center()
        .a11y_hidden()
        .child(
            canvas(shape)
                .size(side, side)
                .absolute(0.0, 0.0)
                .a11y_hidden(),
        )
        .child(
            text(letter)
                .font(sans(size.letter(), 600.0, size.letter(), 0.0))
                .color(t.board.text_secondary)
                .a11y_hidden(),
        )
}
