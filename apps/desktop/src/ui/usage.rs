use std::f32::consts::{FRAC_PI_2, TAU};

use rune::{Color, El, LineCap, Path, Shape, canvas, el, text};

use super::sans;
use crate::theme::Tokens;

pub fn usage_ring(t: &Tokens, provider: &str, used_pct: u8, size: f32, letter_size: f32) -> El {
    let k = size / 24.0;
    let center = [12.0 * k, 12.0 * k];
    let radius = 8.6 * k;
    let width = 2.3 * k;
    let sweep = TAU * f32::from(used_pct.min(100)) / 100.0;
    let ring = |from: f32, to: f32, color: Color, shape: Shape| {
        shape.stroke_path(
            &Path::arc(center, radius, from, to),
            width,
            LineCap::Round,
            color,
        )
    };
    let mut shape = ring(0.0, TAU, t.line_strong, Shape::new());
    if used_pct > 0 {
        shape = ring(-FRAC_PI_2, sweep - FRAC_PI_2, t.provider(provider), shape);
    }
    let letter = provider
        .chars()
        .next()
        .unwrap_or(' ')
        .to_uppercase()
        .to_string();
    el().size(size, size)
        .center()
        .a11y_hidden()
        .child(
            canvas(shape)
                .size(size, size)
                .absolute(0.0, 0.0)
                .a11y_hidden(),
        )
        .child(
            text(letter)
                .font(sans(letter_size, 700.0, letter_size, -0.01))
                .color(t.text_3)
                .a11y_hidden(),
        )
}
