use std::rc::Rc;

use rune::{El, OverlayTarget, Pick, PointerButton, Tx, TxHandler, col};

use crate::theme::Tokens;

pub const POPOVERS: OverlayTarget = OverlayTarget::new("popovers");

pub fn popover_surface(
    t: &Tokens,
    key: impl Into<String>,
    label: impl Into<String>,
    radius: f32,
) -> El {
    floating(t, key, label, radius).shadow(22.0, 56.0, t.shadow)
}

pub fn floating(t: &Tokens, key: impl Into<String>, label: impl Into<String>, radius: f32) -> El {
    col()
        .key(key.into())
        .role("dialog")
        .label(label.into())
        .radius(radius)
        .fill(t.menu)
        .border(1.0, t.menu_border)
        .on_press(TxHandler::any(|tx| tx.live_only()))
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
