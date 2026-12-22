use std::f32::consts::PI;

use rune::{Color, Cursor, El, Shadow, el};

use super::button::{SLIDE, with_offset_ring};
use super::shadowed;
use crate::theme::Tokens;

const WIDTH: f32 = 42.0;
const HEIGHT: f32 = 24.0;
const INSET: f32 = 3.0;
const THUMB: f32 = 18.0;
const CHIP: f32 = 8.0;
const FLAT: f32 = 0.43837;

pub fn switch(t: &Tokens, key: impl Into<String>, label: impl Into<String>, on: bool) -> El {
    with_offset_ring(track(t, on), HEIGHT / 2.0, t.board)
        .key(key.into())
        .role("switch")
        .label(label.into())
        .checked(on)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_space_release()
}

pub fn locked_switch(t: &Tokens, key: impl Into<String>, label: impl Into<String>, on: bool) -> El {
    track(t, on)
        .key(key.into())
        .role("switch")
        .label(label.into())
        .checked(on)
        .opacity(0.5)
        .cursor(Cursor::NotAllowed)
        .disabled(true)
}

fn track(t: &Tokens, on: bool) -> El {
    let b = t.board;
    let track = el().size(WIDTH, HEIGHT).radius(HEIGHT / 2.0);
    let track = if on {
        track
            .gradient(b.accent_500, b.accent_600)
            .box_shadow(inset(0.0, 0.75, b.accent_500))
            .box_shadow(inset(1.5, 0.0, Color::WHITE.alpha(0.25)))
    } else {
        track.fill(b.background_tertiary_default)
    };
    let x = if on { WIDTH - THUMB - INSET } else { INSET };
    track.child(
        shadowed(
            el().key("thumb")
                .size(THUMB, THUMB)
                .absolute(x, INSET)
                .center()
                .radius(THUMB / 2.0)
                .linear_gradient(
                    PI,
                    [
                        (FLAT, b.control_indicator_background),
                        (1.0, b.control_indicator_background_subtle),
                    ],
                )
                .frame_motion(SLIDE)
                .a11y_hidden(),
            &[drop(3.0, 3.0, 0.03), drop(0.75, 0.0, 0.05)],
        )
        .child(chip(t, on)),
    )
}

fn chip(t: &Tokens, on: bool) -> El {
    let b = t.board;
    let (edge, start, end) = if on {
        (b.accent_600, b.switch_on_chip_start, b.switch_on_chip_end)
    } else {
        (
            b.border_button_default.alpha(0.5),
            b.switch_off_chip_start,
            b.switch_off_chip_end,
        )
    };
    el().size(CHIP, CHIP)
        .radius(CHIP / 2.0)
        .linear_gradient(0.0, [(FLAT, start), (1.0, end)])
        .border(0.375, edge)
        .box_shadow(drop(3.0, 3.0, 0.03))
        .a11y_hidden()
}

fn inset(y: f32, spread: f32, color: Color) -> Shadow {
    Shadow {
        y,
        spread,
        color,
        inset: true,
        ..Shadow::default()
    }
}

fn drop(y: f32, blur: f32, shade: f32) -> Shadow {
    Shadow {
        y,
        blur,
        color: Color::BLACK.alpha(shade),
        ..Shadow::default()
    }
}
