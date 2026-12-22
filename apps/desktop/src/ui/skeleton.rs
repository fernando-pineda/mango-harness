use std::f32::consts::FRAC_PI_2;

use rune::{Beat, Color, Easing, El, LoopSpec, Sequence, el};

use crate::theme::Tokens;

const SHEEN_W: f32 = 600.0;
const SWEEP: &[Beat] = &[
    Beat::new(0.0).translate(-SHEEN_W, 0.0),
    Beat::new(1.9).translate(640.0, 0.0).easing(Easing::LINEAR),
];
const RISE: [(f32, f32); 7] = [
    (0.0, 0.0),
    (0.10, 0.03),
    (0.20, 0.12),
    (0.29, 0.30),
    (0.37, 0.55),
    (0.44, 0.80),
    (0.50, 1.0),
];

pub fn skeleton(t: &Tokens) -> El {
    block(t, 12.0)
}

pub fn skeleton_text(t: &Tokens, w: f32, h: f32) -> El {
    block(t, 6.0).size(w, h)
}

pub fn skeleton_circle(t: &Tokens, size: f32) -> El {
    block(t, size / 2.0).size(size, size)
}

fn block(t: &Tokens, radius: f32) -> El {
    el().radius(radius)
        .clip_rounded(radius)
        .fill(t.board.text_primary.alpha(0.08))
        .a11y_hidden()
        .child(
            el().pin(Some(0.0), Some(0.0), None, Some(0.0))
                .w(SHEEN_W)
                .linear_gradient(FRAC_PI_2, sheen(t))
                .looping(LoopSpec::sequence(Sequence::new(SWEEP).repeating())),
        )
}

fn sheen(t: &Tokens) -> Vec<(f32, Color)> {
    let peak = t.board.skeleton_sheen;
    let stop = |(at, share): (f32, f32)| (at, peak.alpha(peak.a * share));
    let fall = RISE
        .iter()
        .rev()
        .skip(1)
        .map(|(at, share)| (1.0 - at, *share));
    RISE.into_iter().chain(fall).map(stop).collect()
}
