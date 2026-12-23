use mh_protocol::chat::ChiefActivity;
use rune::{Anim, Curve, El, Transition, Tx, col, el, row, text};

use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{self, mono};

pub const LINE: &str = "chief-working";
const PATIENCE_SECS: f64 = 1.0;
const DOTS_GRID: usize = 3;
const DOTS_SIZE: f32 = 4.0;
const DOTS_GAP: f32 = 2.0;
const DOTS_TICK_SECS: f64 = 0.08;
const DOTS_TRAIL: f32 = 0.3;
const DOTS_MIN_OPACITY: f32 = 0.12;
const DOTS_PHASE_STEP: f32 = 1.0 / 8.0;
const DOTS_SEED: [f32; 9] = [0.55, 0.3, 0.15, 0.85, 0.55, 0.3, 1.0, 0.85, 0.55];
const APPEAR: Curve = Curve::tween(0.15, rune::Easing::EASE);

#[derive(Default)]
pub struct Working {
    pub since: Option<f64>,
    pub shown: bool,
    pub shown_at: Option<f64>,
    pub elapsed: f64,
    pub step: u64,
    pub last_activity: Option<ChiefActivity>,
}

pub fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    let chat = &s.client.state().chat;
    let busy = chat.chief_busy && !s.disconnected();
    let activity = chat.chief_activity.clone();
    let working = &mut s.shell.working;
    let was_shown = working.shown;
    let old_step = working.step;
    let old_tenths = (working.elapsed * 10.0) as u64;
    let activity_changed = working.last_activity != activity;
    if busy {
        working.last_activity = activity;
        let now = tx.clock();
        let since = *working.since.get_or_insert(now);
        let due = since + PATIENCE_SECS;
        working.shown = now >= due;
        if !working.shown {
            tx.wake_at(due);
        } else if since.is_finite() {
            let shown_at = *working.shown_at.get_or_insert(now);
            working.elapsed = (now - shown_at).max(0.0);
            working.step = (working.elapsed / DOTS_TICK_SECS).floor() as u64;
            if s.frozen_now.is_none() {
                tx.wake_at(shown_at + (working.step + 1) as f64 * DOTS_TICK_SECS);
            }
        }
    } else {
        *working = Working::default();
    }
    let new_tenths = (working.elapsed * 10.0) as u64;
    working.shown != was_shown
        || working.step != old_step
        || new_tenths != old_tenths
        || (working.shown && activity_changed)
}

fn dot_opacities(step: u64, animated: bool) -> [f32; 9] {
    if !animated {
        return DOTS_SEED;
    }
    let phase = ((step as f32) * DOTS_PHASE_STEP).rem_euclid(1.0);
    let m = (DOTS_GRID - 1) as f32;
    let mut opacities = [DOTS_MIN_OPACITY; 9];
    for (i, slot) in opacities.iter_mut().enumerate() {
        let c = (i % DOTS_GRID) as f32;
        let r = (i / DOTS_GRID) as f32;
        let s = ((c + r) / (2.0 * m)) * (DOTS_GRID as f32 / (DOTS_GRID as f32 + 1.0));
        let behind = (phase - s + 1.0).rem_euclid(1.0);
        let lit = (1.0 - behind / DOTS_TRAIL).max(0.0).powf(1.5);
        *slot = DOTS_MIN_OPACITY + (1.0 - DOTS_MIN_OPACITY) * lit;
    }
    opacities
}

fn wave_dots(t: &Tokens, opacities: [f32; 9]) -> El {
    let tone = t.board.text_secondary;
    let mut grid = col().gap(DOTS_GAP).a11y_hidden();
    for r in 0..DOTS_GRID {
        let mut line = row().gap(DOTS_GAP);
        for c in 0..DOTS_GRID {
            let opacity = opacities[r * DOTS_GRID + c];
            line = line.child(
                el().size(DOTS_SIZE, DOTS_SIZE)
                    .radius(1.0)
                    .fill(tone.alpha(opacity)),
            );
        }
        grid = grid.child(line);
    }
    grid
}

fn shimmer_color(t: &Tokens, elapsed: f64, animated: bool) -> rune::Color {
    let base = t.board.text_secondary;
    if !animated {
        return base;
    }
    let highlight = t.board.text_primary;
    let wave = 0.5 - 0.5 * ((elapsed as f32) * std::f32::consts::TAU / 1.8).cos();
    let mix = wave * 0.65;
    rune::Color {
        r: base.r + (highlight.r - base.r) * mix,
        g: base.g + (highlight.g - base.g) * mix,
        b: base.b + (highlight.b - base.b) * mix,
        a: base.a + (highlight.a - base.a) * mix,
    }
}

pub fn line(s: &AppState, t: &Tokens) -> El {
    let state = s.client.state();
    let label = texts::working(
        t.lang,
        &state.settings.chief.name,
        state.chat.chief_activity.as_ref(),
    );
    let working = &s.shell.working;
    let animated = working.since.is_some_and(f64::is_finite) && s.frozen_now.is_none();
    let opacities = dot_opacities(working.step, animated);
    let timer = format!("{:.1}s", working.elapsed);
    row()
        .key(LINE)
        .role("status")
        .label(label.clone())
        .h(24.0)
        .mb(8.0)
        .pl(4.0)
        .gap(10.0)
        .center_y()
        .shrink()
        .min_w(0.0)
        .transition(Transition::opacity())
        .transition_motion(APPEAR, Anim::INSTANT)
        .child(wave_dots(t, opacities))
        .child(
            text(label)
                .font(ui::body_medium())
                .color(shimmer_color(t, working.elapsed, animated))
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
        .child(
            text(timer)
                .font(mono(12.0, 400.0, 16.0, 0.0))
                .color(t.board.text_tertiary)
                .a11y_hidden(),
        )
}

pub fn agent_activity_row(
    s: &AppState,
    t: &Tokens,
    name: &str,
    activity: Option<&ChiefActivity>,
    compact: bool,
) -> El {
    let label = texts::working(t.lang, name, activity);
    let animated = s.frozen_now.is_none();
    let elapsed = s.avatar_live.clock();
    let step = (elapsed / DOTS_TICK_SECS).floor() as u64;
    let opacities = dot_opacities(step, animated);
    let font = if compact {
        ui::body_2_medium()
    } else {
        ui::body_medium()
    };
    row()
        .center_y()
        .gap(if compact { 7.0 } else { 10.0 })
        .shrink()
        .min_w(0.0)
        .child(wave_dots(t, opacities))
        .child(
            text(label)
                .font(font)
                .color(shimmer_color(t, elapsed, animated))
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
}
