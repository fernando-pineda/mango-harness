use mh_protocol::journeys::Journey;
use rune::{
    Color, Cursor, Curve, Easing, El, Key, KeyEvent, Transition, Tx, TxHandler, col, el, icon, row,
    spacer, text,
};

use super::layout::screen_hint_size;
use super::{actions, shot, texts};
use crate::app::AppState;
use crate::panel;
use crate::theme::{TOPBAR_H, Tokens};
use crate::ui::{
    Button, ButtonKind, ButtonSize, CloseSize, POPOVERS, caption_1_medium, close_button, icons,
    mono, sans, segment, segmented_control, shadowed,
};

pub const CLOSE_KEY: &str = "journey-preview-close";
const FADE: Curve = Curve::tween(0.15, Easing::EASE_OUT);

pub fn view(
    t: &Tokens,
    s: &AppState,
    journey: &Journey,
    screen_id: &str,
    window: (f32, f32),
) -> Option<El> {
    let index = journey.screens.iter().position(|sc| sc.id == screen_id)?;
    let screen = &journey.screens[index];
    let dark = s.journeys.dark.unwrap_or(s.dark());
    let path = shot(screen, dark)?;
    let hint = screen_hint_size(screen, dark);
    let total = journey.screens.len();
    let zoom = s.journeys.preview_zoom;

    let avail_w = (window.0 - 96.0).max(200.0);
    let avail_h = (window.1 - TOPBAR_H - 96.0).max(200.0);
    let (img, [img_w, img_h]) = panel::whole_fitted(s, path, hint, avail_w, avail_h, zoom);

    let title_block = row()
        .gap(10.0)
        .center_y()
        .shrink()
        .child(
            text(format!("{:02} / {:02}", index + 1, total))
                .font(mono(11.0, 500.0, 15.0, 0.0))
                .color(Color::WHITE.alpha(0.65)),
        )
        .child(
            text(screen.title.clone())
                .font(sans(13.5, 600.0, 18.0, -0.01))
                .color(Color::WHITE)
                .truncate(),
        );

    let theme_seg = |key: &str, label, glyph, value| {
        segment(
            t,
            format!("journey-preview-theme-{key}"),
            label,
            glyph,
            value == dark,
        )
        .on_press(move |s: &mut AppState| s.journeys.dark = Some(value))
    };
    let themes = segmented_control(
        t,
        "journey-preview-theme",
        texts::THEME.get(t.lang),
        usize::from(!dark),
        vec![
            theme_seg("dark", texts::DARK.get(t.lang), &icons::MOON, true),
            theme_seg("light", texts::LIGHT.get(t.lang), &icons::SUN, false),
        ],
    );

    let zoom_label = if (zoom - 1.0).abs() < 0.02 {
        texts::FIT.get(t.lang).to_string()
    } else {
        format!("{}%", (zoom * 100.0).round() as i32)
    };
    let zoom_controls = row()
        .gap(4.0)
        .center_y()
        .child(
            Button::icon_only(
                "journey-preview-zoom-out",
                texts::ZOOM_OUT.get(t.lang),
                &icons::MINUS,
            )
            .kind(ButtonKind::Secondary)
            .size(ButtonSize::Xs)
            .build(t)
            .on_press(|s: &mut AppState| actions::preview_zoom(s, -1)),
        )
        .child(
            Button::new("journey-preview-zoom-reset", zoom_label)
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Xs)
                .build(t)
                .on_press(|s: &mut AppState| s.journeys.preview_zoom = 1.0),
        )
        .child(
            Button::icon_only(
                "journey-preview-zoom-in",
                texts::ZOOM_IN.get(t.lang),
                &icons::PLUS,
            )
            .kind(ButtonKind::Secondary)
            .size(ButtonSize::Xs)
            .build(t)
            .on_press(|s: &mut AppState| actions::preview_zoom(s, 1)),
        );

    let close = close_button(t, CLOSE_KEY, texts::CLOSE.get(t.lang), CloseSize::Md)
        .on_press(actions::close_preview);

    let header = row()
        .h(TOPBAR_H)
        .px(20.0)
        .gap(12.0)
        .center_y()
        .on_press(TxHandler::any(|tx| tx.live_only()))
        .focusable(false)
        .child(title_block)
        .child(spacer())
        .child(themes)
        .child(zoom_controls)
        .child(close);

    let frame = el()
        .key("enlarged-image")
        .size(img_w, img_h)
        .radius(12.0)
        .clip_rounded(12.0)
        .border(1.0, Color::WHITE.alpha(0.14))
        .shadow(20.0, 48.0, Color::BLACK.alpha(0.55))
        .on_press(TxHandler::any(|tx| tx.live_only()))
        .on_double_press(|s: &mut AppState| {
            s.journeys.preview_zoom = if s.journeys.preview_zoom > 1.05 {
                1.0
            } else {
                2.0
            };
        })
        .focusable(false)
        .child(img);

    let stage = el()
        .key("journey-preview-stage")
        .grow(1.0)
        .min_h(0.0)
        .scroll_xy()
        .scroll_mouse_drag(zoom > 1.02)
        .child(
            row()
                .min_w_frac(1.0)
                .min_h_frac(1.0)
                .padding(24.0)
                .items_center()
                .justify_center()
                .child(frame),
        );

    let mut bottom = row()
        .h(36.0)
        .px(6.0)
        .gap(6.0)
        .center_y()
        .radius(18.0)
        .fill(t.board.background_primary_default)
        .border(1.0, t.board.border_button_default)
        .on_press(TxHandler::any(|tx| tx.live_only()))
        .focusable(false);
    bottom = shadowed(bottom, &t.board.shadow_dropdown)
        .child(
            row()
                .key("journey-preview-prev")
                .role("button")
                .label(texts::PREV_SCREEN.get(t.lang))
                .h(26.0)
                .px(8.0)
                .gap(4.0)
                .center_y()
                .radius(13.0)
                .hover(t.hover)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(|s: &mut AppState| actions::step_preview(s, -1))
                .child(icon(&icons::BACK, 15.0).color(t.text_2).a11y_hidden())
                .child(
                    text(texts::PREV.get(t.lang))
                        .font(caption_1_medium())
                        .color(t.text),
                ),
        )
        .child(
            text(format!("{} / {}", index + 1, total))
                .font(mono(11.0, 500.0, 15.0, 0.0))
                .color(t.muted),
        )
        .child(
            row()
                .key("journey-preview-next")
                .role("button")
                .label(texts::NEXT_SCREEN.get(t.lang))
                .h(26.0)
                .px(8.0)
                .gap(4.0)
                .center_y()
                .radius(13.0)
                .hover(t.hover)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(|s: &mut AppState| actions::step_preview(s, 1))
                .child(
                    text(texts::NEXT.get(t.lang))
                        .font(caption_1_medium())
                        .color(t.text),
                )
                .child(
                    icon(&icons::CHEVRON_RIGHT, 15.0)
                        .color(t.text_2)
                        .a11y_hidden(),
                ),
        );

    let footer = row()
        .h(56.0)
        .pb(16.0)
        .justify_center()
        .center_y()
        .child(bottom);

    let dialog = col()
        .key("enlarged")
        .role("dialog")
        .label(screen.title.clone())
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color::BLACK.alpha(0.88))
        .on_press(actions::close_preview)
        .focusable(false)
        .transition(Transition::opacity())
        .transition_motion(FADE, FADE)
        .modal_tx(false, actions::close_preview)
        .on_key(|s: &mut AppState, e: &KeyEvent, tx: &mut Tx| {
            if e.mods.ctrl || e.mods.cmd || e.mods.alt {
                return false;
            }
            match &e.key {
                Key::Left | Key::Up => {
                    actions::step_preview(s, -1);
                    true
                }
                Key::Right | Key::Down => {
                    actions::step_preview(s, 1);
                    true
                }
                Key::Text(ch) if ch == "+" || ch == "=" => {
                    actions::preview_zoom(s, 1);
                    true
                }
                Key::Text(ch) if ch == "-" => {
                    actions::preview_zoom(s, -1);
                    true
                }
                Key::Text(ch) if ch == "0" => {
                    s.journeys.preview_zoom = 1.0;
                    true
                }
                Key::Escape => {
                    actions::close_preview(s, tx);
                    true
                }
                _ => false,
            }
        })
        .child(header)
        .child(stage)
        .child(footer);

    Some(el().portal(POPOVERS, dialog))
}
