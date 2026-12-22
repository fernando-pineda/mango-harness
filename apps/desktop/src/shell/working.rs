use rune::{Anim, Curve, El, Transition, Tx, row, text};

use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{self, sans};

pub const LINE: &str = "chief-working";
const PATIENCE_SECS: f64 = 1.0;
const APPEAR: Curve = Curve::tween(0.15, rune::Easing::EASE);

#[derive(Default)]
pub struct Working {
    pub since: Option<f64>,
    pub shown: bool,
}

pub fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    let busy = s.client.state().chat.chief_busy && !s.disconnected();
    let working = &mut s.shell.working;
    let was_shown = working.shown;
    if busy {
        let due = *working.since.get_or_insert(tx.clock()) + PATIENCE_SECS;
        working.shown = tx.clock() >= due;
        if !working.shown {
            tx.wake_at(due);
        }
    } else {
        *working = Working::default();
    }
    working.shown != was_shown
}

pub fn line(s: &AppState, t: &Tokens) -> El {
    let label = texts::working(t.lang, &s.client.state().settings.chief.name);
    row()
        .key(LINE)
        .role("status")
        .label(label.clone())
        .h(24.0)
        .mb(8.0)
        .pl(4.0)
        .gap(7.0)
        .center_y()
        .shrink()
        .min_w(0.0)
        .transition(Transition::opacity())
        .transition_motion(APPEAR, Anim::INSTANT)
        .child(ui::dot(t.blue, 5.0))
        .child(
            text(label)
                .font(sans(11.0, 400.0, 14.0, 0.0))
                .color(t.muted)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
}
