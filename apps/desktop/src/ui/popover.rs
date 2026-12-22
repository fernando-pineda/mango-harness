use std::rc::Rc;

use rune::{
    Align, Color, Curve, Easing, El, KeyEvent, OverlayTarget, Pick, PointerButton, Side,
    Transition, Tx, TxHandler, Vec2, col,
};

use super::shadowed;
use crate::theme::Tokens;

pub const POPOVERS: OverlayTarget = OverlayTarget::new("popovers");
pub const POPOVER_GAP: f32 = 8.0;
pub const MENU_GAP: f32 = 4.0;
pub(super) const EASE_OUT: Easing = Easing::cubic(0.0, 0.0, 0.2, 1.0);
const APPEAR: Curve = Curve::tween(0.15, EASE_OUT);

pub fn popover(t: &Tokens, key: impl Into<String>, label: impl Into<String>) -> El {
    surface(t, key, label, 20.0)
        .border_layout()
        .padding(16.0)
        .gap(12.0)
}

pub fn menu(t: &Tokens, key: impl Into<String>, label: impl Into<String>) -> El {
    surface(t, key, label, 14.0)
        .role("menu")
        .focus_group()
        .border_layout()
        .min_w(208.0)
        .padding(4.0)
        .gap(4.0)
}

fn surface(t: &Tokens, key: impl Into<String>, label: impl Into<String>, radius: f32) -> El {
    let surface = col()
        .key(key.into())
        .role("dialog")
        .label(label.into())
        .radius(radius)
        .fill(t.board.background_primary_default)
        .border(1.0, t.board.border_button_default)
        .on_press(TxHandler::any(|tx| tx.live_only()))
        .transition(appear(Side::Bottom, Align::Start))
        .transition_motion(APPEAR, APPEAR);
    shadowed(surface, &t.board.shadow_dropdown)
}

pub fn attach(surface: El, trigger: &str, side: Side, align: Align, gap: f32) -> El {
    surface
        .transition(appear(side, align))
        .anchored_fit(trigger, side, align, gap)
}

fn appear(side: Side, align: Align) -> Transition {
    let along = match align {
        Align::Start => 0.0,
        Align::Center => 0.5,
        Align::End => 1.0,
    };
    let origin = match side {
        Side::Top => Vec2::new(along, 1.0),
        Side::Bottom => Vec2::new(along, 0.0),
        Side::Left => Vec2::new(1.0, along),
        Side::Right => Vec2::new(0.0, along),
    };
    Transition::scale_anchor(0.95, origin).combined(Transition::blur(2.0))
}

pub fn dismissable<S: 'static>(
    surface: El,
    trigger: &str,
    close: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let close = Rc::new(close);
    let escape = Rc::clone(&close);
    let trigger_key: Rc<str> = trigger.into();
    surface
        .focusable(true)
        .tab_index(-1)
        .focus_ring(0.0, 0.0, Color::TRANSPARENT)
        .key_layer(|_: &mut S, _: &KeyEvent, _: &mut Tx| false)
        .on_any_press(move |_: &mut S, button, p, tx| {
            tx.live_only();
            if p.x >= 0.0 && p.y >= 0.0 && p.x <= p.w && p.y <= p.h {
                return;
            }
            let trigger = Rc::clone(&trigger_key);
            let close = Rc::clone(&close);
            tx.element_at_with(
                p.window_x,
                p.window_y,
                Pick::new().interactive(true),
                move |s: &mut S, top, tx| {
                    let on_trigger =
                        top.is_some_and(|e| e.path().split('/').any(|key| key == &*trigger));
                    if button == PointerButton::Primary && on_trigger {
                        tx.live_only();
                    } else {
                        close(s, tx);
                    }
                },
            );
        })
        .on_escape(move |s: &mut S, tx| escape(s, tx))
        .focus_return(trigger)
}
