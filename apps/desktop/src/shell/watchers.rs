use std::f32::consts::TAU;

use mh_protocol::connectors::{Watcher, WatcherStatus};
use rune::{
    Align, Color, Cursor, El, LineCap, Path, Shape, Side, Tx, canvas, col, el, icon, row, text,
};

use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{self, CloseSize, effort_label, icons, sans};

const INDICATOR: &str = "watchers-indicator";

pub fn running_watchers(s: &AppState) -> Vec<&Watcher> {
    s.client
        .state()
        .connectors
        .watchers
        .iter()
        .filter(|w| {
            w.enabled
                && matches!(
                    w.status,
                    WatcherStatus::Evaluating | WatcherStatus::Debouncing
                )
        })
        .collect()
}

fn eyes_icon(t: &Tokens, size: f32, blink: f32) -> El {
    let color = t.board.text_primary;
    let h = size * 0.62 * (1.0 - blink * 0.78).max(0.18);
    let w = (size * 0.24).max(2.6);
    let gap = (size * 0.16).max(2.0);
    let tilt = -4.5_f32.to_radians();
    row()
        .center()
        .gap(gap)
        .w(size)
        .h(size)
        .rotate(tilt)
        .a11y_hidden()
        .child(el().w(w).h(h).radius(w * 0.5).fill(color))
        .child(el().w(w).h(h).radius(w * 0.5).fill(color))
}

fn spinner_icon(t: &Tokens, size: f32, phase: f32) -> El {
    let color = t.board.text_primary;
    let track = color.alpha(0.16);
    let arc_start = phase * TAU;
    let r = size * 0.38;
    let center = [size * 0.5, size * 0.5];
    let stroke = (size * 0.12).max(1.4);

    let ring = Path::arc(center, r, 0.0, TAU);
    let mid_arc = Path::arc(center, r, arc_start + TAU * 0.45, arc_start + TAU * 0.59);
    let arc = Path::arc(center, r, arc_start, arc_start + TAU * 0.28);

    let shape = Shape::new()
        .stroke_path(&ring, stroke, LineCap::Round, track)
        .stroke_path(&mid_arc, stroke, LineCap::Round, color.alpha(0.45))
        .stroke_path(&arc, stroke, LineCap::Round, color);
    canvas(shape).size(size, size).a11y_hidden()
}

fn toggle(s: &mut AppState, _tx: &mut Tx) {
    s.shell.watchers_open = !s.shell.watchers_open;
}

fn close(s: &mut AppState, _tx: &mut Tx) {
    s.shell.watchers_open = false;
}

pub fn indicator(s: &AppState, t: &Tokens) -> El {
    let running = running_watchers(s);
    let open = s.shell.watchers_open;
    let has_running = !running.is_empty();
    let phase = if s.frozen_now.is_some() || !has_running {
        0.18
    } else {
        (s.avatar_live.clock() as f32 * 1.1).rem_euclid(1.0)
    };
    let blink = if s.frozen_now.is_some() || !has_running {
        0.0
    } else {
        let cycle = (s.avatar_live.clock() as f32).rem_euclid(4.0);
        if cycle > 3.85 { 1.0 } else { 0.0 }
    };
    let status_glyph = if has_running {
        spinner_icon(t, 13.0, phase)
    } else {
        icon(&icons::CLOCK, 13.0).color(t.text_2).a11y_hidden()
    };
    let pill = row()
        .key(INDICATOR)
        .role("button")
        .label(texts::open_watchers(t.lang, running.len()))
        .expanded(open)
        .h(24.0)
        .mb(8.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(999.0)
        .fill(if open { t.hover } else { Color::TRANSPARENT })
        .hover_fill(t.hover)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.blue)
        .child(eyes_icon(t, 14.0, blink))
        .child(status_glyph)
        .child(
            text(texts::WATCHERS.get(t.lang))
                .font(sans(12.0, 500.0, 16.0, -0.002))
                .color(if open { t.text } else { t.text_2 })
                .group_color(t.text)
                .a11y_hidden(),
        )
        .on_press(toggle);
    if open {
        pill.portal(ui::POPOVERS, popover(s, t, &running, phase))
    } else {
        pill
    }
}

fn popover(s: &AppState, t: &Tokens, running: &[&Watcher], phase: f32) -> El {
    let b = t.board;
    let head = row()
        .center_y()
        .justify_between()
        .child(
            row()
                .center_y()
                .gap(7.0)
                .child(eyes_icon(t, 14.0, 0.0))
                .child(
                    text(texts::WATCHERS.get(t.lang))
                        .font(ui::body_medium())
                        .color(b.text_primary),
                ),
        )
        .child(
            ui::close_button(
                t,
                "watchers-close",
                texts::CLOSE_WATCHERS.get(t.lang),
                CloseSize::Xs,
            )
            .on_press(close),
        );

    let mut body = col().gap(10.0);
    if running.is_empty() {
        body = body.child(
            row()
                .center_y()
                .gap(8.0)
                .py(2.0)
                .child(
                    icon(&icons::CLOCK, 14.0)
                        .color(b.text_tertiary)
                        .a11y_hidden(),
                )
                .child(
                    text(texts::NO_WATCHERS_RUNNING.get(t.lang))
                        .font(ui::body_2_regular())
                        .color(b.text_secondary),
                ),
        );
    } else {
        for (idx, w) in running.iter().enumerate() {
            if idx > 0 {
                body = body.child(ui::hairline(t));
            }
            let info = s.client.state().providers.providers.iter().find(|p| {
                ui::canonical_provider_id(&p.id) == ui::canonical_provider_id(&w.provider)
            });
            let mut detail_parts = Vec::new();
            if !w.model.trim().is_empty() {
                detail_parts.push(ui::model_display_name(info, &w.model));
            } else if !w.provider.trim().is_empty() {
                detail_parts.push(ui::provider_label(&w.provider));
            }
            if !w.effort.trim().is_empty() {
                detail_parts.push(effort_label(t.lang, &w.effort));
            }
            let detail = detail_parts.join(" · ");
            let status_text =
                texts::watcher_status_line(t.lang, texts::WATCHER_TRIAGING.get(t.lang), &detail);
            body = body.child(
                row()
                    .key(format!("watcher-pop-{}", w.id))
                    .w_full()
                    .center_y()
                    .justify_between()
                    .gap(12.0)
                    .child(
                        row()
                            .center_y()
                            .gap(8.0)
                            .min_w(0.0)
                            .child(spinner_icon(t, 14.0, phase))
                            .child(
                                text(w.name.clone())
                                    .font(ui::body_2_medium())
                                    .color(b.text_primary)
                                    .truncate(),
                            ),
                    )
                    .child(
                        row()
                            .shrink()
                            .center_y()
                            .gap(5.0)
                            .child(
                                icon(&icons::SPARKLE, 12.0)
                                    .color(b.text_tertiary)
                                    .a11y_hidden(),
                            )
                            .child(
                                text(status_text)
                                    .font(ui::caption_1_regular())
                                    .color(b.text_secondary)
                                    .truncate(),
                            ),
                    ),
            );
        }
    }

    let surface = ui::popover(t, "watchers-popover", texts::WATCHERS.get(t.lang))
        .w(340.0)
        .child(head)
        .child(ui::hairline(t))
        .child(body);
    let surface = ui::attach(surface, INDICATOR, Side::Top, Align::End, ui::POPOVER_GAP);
    ui::dismissable(surface, INDICATOR, close)
}
