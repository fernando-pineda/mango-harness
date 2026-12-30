use rune::{Color, Curve, Easing, Effect, El, Shadow, Transition, TxHandler, Vec2, col};

use super::popover::EASE_OUT;
use super::{scrim, shadowed};
use crate::theme::Tokens;

pub const DRAWER_FLOATS: bool = true;
pub const DRAWER_INSET: f32 = inset(DRAWER_FLOATS);
pub const DRAWER_RADIUS: f32 = 24.0;
const SHEET: Curve = Curve::tween(0.3, Easing::cubic(0.32, 0.72, 0.0, 1.0));
const FADE: Curve = Curve::tween(0.3, EASE_OUT);

const fn inset(floats: bool) -> f32 {
    if floats { 12.0 } else { 0.0 }
}

pub fn drawer(t: &Tokens, key: &str, label: impl Into<String>, dark: bool) -> El {
    drawer_shape(t, key, label, dark, DRAWER_FLOATS)
}

pub(super) fn drawer_shape(
    t: &Tokens,
    key: &str,
    label: impl Into<String>,
    dark: bool,
    floats: bool,
) -> El {
    let away = Effect {
        offset: Vec2::new(24.0, 0.0),
        offset_fraction: Vec2::new(1.0, 0.0),
        blur: 4.0,
        ..Effect::IDENTITY
    };
    let slide = Transition {
        insertion: away,
        removal: away,
        ..Transition::identity()
    };
    let edge = Some(inset(floats));
    let panel = col()
        .key(key.to_string())
        .role("dialog")
        .label(label.into())
        .pin(None, edge, edge, edge)
        .border_layout()
        .on_press(TxHandler::any(|tx| tx.live_only()))
        .focusable(false)
        .transition(slide.fade_last(0.01))
        .transition_motion(SHEET, SHEET);
    if floats {
        let card = panel
            .fill(t.board.background_secondary_default)
            .radius(DRAWER_RADIUS)
            .clip_rounded(DRAWER_RADIUS)
            .border(1.0, t.board.border_button_white);
        shadowed(card, &t.board.shadow_sidebar)
    } else {
        let shade = if dark {
            Color::BLACK.alpha(0.3)
        } else {
            Color::srgb(0x141419).alpha(0.12)
        };
        panel
            .fill(t.drawer)
            .border_sides([0.0, 0.0, 0.0, 1.0], t.line_strong)
            .box_shadow(Shadow {
                x: -24.0,
                y: 0.0,
                blur: 64.0,
                spread: 0.0,
                color: shade,
                inset: false,
            })
    }
}

pub fn drawer_backdrop(key: &str) -> El {
    scrim(key, Color::BLACK.alpha(0.4))
        .transition(Transition::opacity())
        .transition_motion(FADE, FADE)
}
