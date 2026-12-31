use mh_i18n::Lang;
use rune::{Cursor, Drag, El, Key, KeyEvent, Phase, col, el, row, text};

use crate::theme::Tokens;
use crate::ui::{body_2_medium, body_medium, shadowed};

const THUMB_W: f32 = 21.0;
const TRACK_H: f32 = 27.0;
const TICK_INSET: f32 = 9.0;

pub fn model_effort_levels(
    provider: Option<&mh_protocol::providers::Provider>,
    model: &str,
) -> Vec<String> {
    mh_protocol::providers::resolved_efforts_for(provider, model)
}

pub fn effort_label(lang: Lang, id: &str) -> String {
    match (lang, id.to_ascii_lowercase().as_str()) {
        (Lang::En, "") => "Default".into(),
        (Lang::Es, "") => "Por defecto".into(),
        (Lang::En, "none") => "None".into(),
        (Lang::Es, "none") => "Ninguno".into(),
        (Lang::En, "minimal") => "Minimal".into(),
        (Lang::Es, "minimal") => "Mínimo".into(),
        (Lang::En, "low") => "Low".into(),
        (Lang::Es, "low") => "Bajo".into(),
        (Lang::En, "medium") => "Medium".into(),
        (Lang::Es, "medium") => "Medio".into(),
        (Lang::En, "high") => "High".into(),
        (Lang::Es, "high") => "Alto".into(),
        (Lang::En, "xhigh") => "Extra high".into(),
        (Lang::Es, "xhigh") => "Muy alto".into(),
        (Lang::En, "max") => "Max".into(),
        (Lang::Es, "max") => "Máximo".into(),
        (Lang::En, "ultra") => "Ultra".into(),
        (Lang::Es, "ultra") => "Ultra".into(),
        (Lang::En, "persistent") => "Persistent".into(),
        (Lang::Es, "persistent") => "Persistente".into(),
        (_, other) => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        }
    }
}

fn step_from_x(x: f32, width: f32, count: usize) -> usize {
    if count <= 1 {
        return 0;
    }
    let last = (count - 1) as f32;
    let span = (width - THUMB_W).max(1.0);
    let frac = ((x - THUMB_W * 0.5) / span).clamp(0.0, 1.0);
    (frac * last).round() as usize
}

pub fn effort_slider<S: 'static>(
    t: &Tokens,
    key_prefix: &str,
    levels: &[String],
    current: &str,
    track_w: f32,
    choose: impl Fn(&mut S, String) + Clone + 'static,
) -> El {
    let b = t.board;
    let active_idx = levels
        .iter()
        .position(|id| id.eq_ignore_ascii_case(current))
        .unwrap_or_else(|| levels.len().saturating_sub(1) / 2);
    let shown_name = levels
        .get(active_idx)
        .map(|id| effort_label(t.lang, id))
        .unwrap_or_else(|| effort_label(t.lang, current));
    let (title, faster, smarter) = match t.lang {
        Lang::En => ("Effort", "Faster", "Smarter"),
        Lang::Es => ("Esfuerzo", "Más rápido", "Más inteligente"),
    };
    let count = levels.len().max(1);
    let last = count.saturating_sub(1);
    let fraction = if last == 0 {
        1.0
    } else {
        active_idx as f32 / last as f32
    };
    let travel = (track_w - THUMB_W).max(0.0);
    let thumb_x = fraction * travel;
    let fill_w = thumb_x + THUMB_W;

    let mut ticks = row()
        .pin(Some(TICK_INSET), Some(7.0), Some(TICK_INSET), None)
        .h(13.0)
        .center_y()
        .justify_between()
        .a11y_hidden();
    for idx in 0..count {
        ticks = ticks.child(
            el().size(3.0, 13.0)
                .radius(2.0)
                .fill(b.foreground_icon_tertiary)
                .opacity(if idx > active_idx { 0.3 } else { 1.0 }),
        );
    }

    let thumb = shadowed(
        el().size(THUMB_W, TRACK_H)
            .radius(7.0)
            .fill(b.background_primary_default)
            .border(1.0, b.border_checkbox_default)
            .a11y_hidden(),
        &b.shadow_xs,
    )
    .absolute(thumb_x, 0.0);

    let key_levels = levels.to_vec();
    let key_choose = choose.clone();

    let mut step_targets = row().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    for (idx, level) in levels.iter().enumerate() {
        let name = effort_label(t.lang, level);
        let chosen = level.clone();
        let step_choose = choose.clone();
        let drag_levels = levels.to_vec();
        let drag_choose = choose.clone();
        let last_drag_idx = std::cell::Cell::new(active_idx);
        step_targets = step_targets.child(
            el().key(format!("{key_prefix}-{level}"))
                .role("radio")
                .label(format!("{title}: {name}"))
                .checked(idx == active_idx)
                .grow(1.0)
                .h_full()
                .cursor(Cursor::Grab)
                .on_press(move |s: &mut S| step_choose(s, chosen.clone()))
                .on_drag(move |s: &mut S, drag: &mut Drag, _| {
                    if matches!(drag.phase, Phase::Down | Phase::Move | Phase::Up) {
                        let cell_w = drag.w.max(track_w / count as f32);
                        let global_x = idx as f32 * cell_w + drag.x;
                        let total_w = cell_w * count as f32;
                        let picked = step_from_x(global_x, total_w, drag_levels.len());
                        if picked != last_drag_idx.get()
                            && let Some(level) = drag_levels.get(picked)
                        {
                            last_drag_idx.set(picked);
                            drag_choose(s, level.clone());
                        }
                    }
                }),
        );
    }

    let track = el()
        .key(format!("{key_prefix}-track"))
        .role("slider")
        .label(format!("{title}: {shown_name}"))
        .a11y_value(shown_name.clone())
        .w(track_w)
        .h(TRACK_H)
        .radius(8.0)
        .fill(b.background_secondary_default)
        .clip_rounded(8.0)
        .cursor(Cursor::Grab)
        .focusable(true)
        .focus_ring(2.0, 0.0, b.border_focus_ring)
        .child(
            el().absolute(0.0, 0.0)
                .size(fill_w, TRACK_H)
                .radius(8.0)
                .fill(b.background_tertiary_hover)
                .a11y_hidden(),
        )
        .child(ticks)
        .child(thumb)
        .child(step_targets)
        .on_key(move |s: &mut S, ev: &KeyEvent, _| {
            let next = match ev.key {
                Key::Right | Key::Up => (active_idx + 1).min(last),
                Key::Left | Key::Down => active_idx.saturating_sub(1),
                _ => return false,
            };
            if next != active_idx
                && let Some(level) = key_levels.get(next)
            {
                key_choose(s, level.clone());
            }
            true
        });

    col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .px(8.0)
                .gap(5.0)
                .center_y()
                .child(text(title).font(body_medium()).color(b.text_secondary))
                .child(text(shown_name).font(body_medium()).color(b.text_primary)),
        )
        .child(
            row()
                .w_full()
                .px(8.0)
                .justify_between()
                .child(text(faster).font(body_2_medium()).color(b.text_secondary))
                .child(text(smarter).font(body_2_medium()).color(b.text_secondary)),
        )
        .child(el().w_full().px(8.0).pb(6.0).child(track))
}
