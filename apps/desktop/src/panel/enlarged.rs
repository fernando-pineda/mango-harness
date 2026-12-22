use rune::{Color, Cursor, Curve, Easing, El, Transition, Tx, TxHandler, col, el, row};

use super::{actions, images, texts};
use crate::app::AppState;
use crate::theme::{TOPBAR_H, Tokens};
use crate::ui::{self, CloseSize, POPOVERS};

pub const CLOSE_KEY: &str = "enlarged-close";
const FADE: Curve = Curve::tween(0.15, Easing::EASE_OUT);

pub fn opener(s: &AppState, frame: El, key: String, path: &str, caption: &str) -> El {
    let t = s.tokens();
    let view = (s.panel.enlarged.as_ref() == Some(&key)).then(|| view(&t, s, &key, path, caption));
    let opened = key.clone();
    let opener = frame
        .key(key)
        .role("button")
        .label(texts::enlarge(t.lang, caption))
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 2.0, t.blue)
        .on_press(move |s: &mut AppState, tx: &mut Tx| actions::enlarge(s, opened.clone(), tx));
    match view {
        Some(view) => opener.portal(POPOVERS, view),
        None => opener,
    }
}

fn view(t: &Tokens, s: &AppState, opener: &str, path: &str, caption: &str) -> El {
    let shown = opener.to_string();
    let forget = move |s: &mut AppState, _: &mut Tx| {
        s.panel.enlarged.take_if(|open| *open == shown);
    };
    let close = ui::close_button(t, CLOSE_KEY, texts::CLOSE.get(t.lang), CloseSize::Md)
        .on_press(actions::close_enlarged);
    col()
        .key("enlarged")
        .role("dialog")
        .label(caption.to_string())
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color::BLACK.alpha(0.9))
        .on_press(actions::close_enlarged)
        .focusable(false)
        .on_unmount(forget)
        .transition(Transition::opacity())
        .transition_motion(FADE, FADE)
        .modal_tx(false, actions::close_enlarged)
        .focus_return(opener)
        .child(
            row()
                .h(TOPBAR_H)
                .px(18.0)
                .center_y()
                .justify_end()
                .child(close),
        )
        .child(
            el().key("enlarged-stage")
                .grow(1.0)
                .min_h(0.0)
                .scroll_xy()
                .scroll_mouse_drag(true)
                .child(
                    row()
                        .min_w_frac(1.0)
                        .min_h_frac(1.0)
                        .items_center()
                        .justify_center()
                        .child(
                            images::whole(s, path)
                                .key("enlarged-image")
                                .on_press(TxHandler::any(|tx| tx.live_only()))
                                .focusable(false),
                        ),
                ),
        )
}
