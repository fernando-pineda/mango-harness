use mh_i18n::Lang;
use rune::{Cursor, El, col, el, row, text};

use crate::theme::Tokens;
use crate::ui::{body_2_medium, body_medium, shadowed};

pub const DEFAULT_EFFORTS: [&str; 4] = ["low", "medium", "high", "xhigh"];

pub fn effort_levels(reported: &[String]) -> Vec<String> {
    if reported.is_empty() {
        DEFAULT_EFFORTS.iter().map(|s| (*s).to_owned()).collect()
    } else {
        reported.to_vec()
    }
}

pub fn effort_label(lang: Lang, id: &str) -> String {
    match (lang, id.to_ascii_lowercase().as_str()) {
        (Lang::En, "") => "Default".into(),
        (Lang::Es, "") => "Por defecto".into(),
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
        (_, other) => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        }
    }
}

pub fn effort_bar<S: 'static>(
    t: &Tokens,
    key_prefix: &str,
    levels: &[String],
    current: &str,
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
    let mut track = row()
        .role("radiogroup")
        .label(title)
        .w_full()
        .h(27.0)
        .radius(8.0)
        .fill(b.background_secondary_default)
        .clip_rounded(8.0);
    for (idx, level) in levels.iter().enumerate() {
        let is_selected = idx == active_idx;
        let is_filled = idx <= active_idx;
        let name = effort_label(t.lang, level);
        let chosen = level.clone();
        let choose = choose.clone();
        let tick = el()
            .size(3.0, 13.0)
            .radius(2.0)
            .fill(b.foreground_icon_tertiary)
            .opacity(if is_filled { 1.0 } else { 0.3 })
            .a11y_hidden();
        let cell_fill = if is_filled {
            b.background_tertiary_hover
        } else {
            rune::Color::TRANSPARENT
        };
        let mut cell = el()
            .key(format!("{key_prefix}-{level}"))
            .role("radio")
            .label(format!("{title}: {name}"))
            .help(name)
            .checked(is_selected)
            .grow(1.0)
            .h_full()
            .center()
            .fill(cell_fill)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, -2.0, b.border_focus_ring)
            .on_press(move |s: &mut S| choose(s, chosen.clone()));
        if is_selected {
            let thumb = shadowed(
                el().size(21.0, 27.0)
                    .radius(7.0)
                    .fill(b.background_primary_default)
                    .border(1.0, b.border_checkbox_default)
                    .center()
                    .child(tick),
                &b.shadow_xs,
            );
            cell = cell.child(thumb);
        } else if count > 1 {
            cell = cell.child(tick);
        }
        track = track.child(cell);
    }
    col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .px(4.0)
                .gap(6.0)
                .center_y()
                .child(text(title).font(body_medium()).color(b.text_secondary))
                .child(text(shown_name).font(body_medium()).color(b.text_primary)),
        )
        .child(
            row()
                .w_full()
                .px(4.0)
                .justify_between()
                .child(text(faster).font(body_2_medium()).color(b.text_secondary))
                .child(text(smarter).font(body_2_medium()).color(b.text_secondary)),
        )
        .child(el().w_full().px(4.0).pb(2.0).child(track))
}
