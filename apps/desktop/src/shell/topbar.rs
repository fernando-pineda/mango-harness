use mh_i18n::{Lang, reset_note, used, window};
use mh_protocol::UnixMs;
use mh_protocol::providers::{Provider, Usage, UsageWindow};
use rune::{
    Align, Color, Cursor, Curve, Cx, Easing, El, Side, SurfaceFit, Tx, col, el, icon, row, text,
};

use super::texts;
use crate::app::{AppState, JourneysView, SettingsSection};
use crate::settings;
use crate::theme::{CHROME_H, TOPBAR_H, Tokens};
use crate::ui::{self, RingSize, icons};

pub const HALOS: &str = "usage-halos";
const POPOVER: &str = "usage-popover";
pub const KEEP_AWAKE: &str = "topbar-keep-awake";
pub const JOURNEYS: &str = "topbar-journeys";
pub const SETTINGS: &str = "topbar-settings";
pub const APP_ICON: &str = "topbar-app-icon";
const FULLSCREEN_SLIDE: Curve = Curve::tween(0.28, Easing::cubic(0.22, 1.0, 0.36, 1.0));
const APP_ICON_PNG: &[u8] = include_bytes!("../../../../packaging/icon.png");

pub fn app_icon(s: &AppState, size: f32) -> El {
    let mut cached = s.app_icon.borrow_mut();
    let img = cached.get_or_insert_with(|| {
        let image = s.images.load(APP_ICON_PNG);
        image.wait().ok();
        image
    });
    let radius = (size * 0.24).round().max(5.0);
    el().key(APP_ICON)
        .role("img")
        .label("Mango Harness")
        .size(size, size)
        .shrink()
        .radius(radius)
        .clip_rounded(radius)
        .pixels_fit(img.pixels(), SurfaceFit::Fill)
}

pub fn has_usage(s: &AppState) -> bool {
    usage(s).next().is_some()
}

pub fn toggle_journeys(s: &mut AppState) {
    let covered = s.nav.settings.is_some();
    settings::close(s);
    s.nav.journeys = match s.nav.journeys.take() {
        Some(view) if covered => Some(view),
        Some(_) => None,
        None => Some(JourneysView::List),
    };
}

pub fn toggle_settings(s: &mut AppState) {
    match s.nav.settings {
        Some(_) => settings::close(s),
        None => settings::open(s, SettingsSection::default()),
    }
}

pub fn usage_halos(
    s: &AppState,
    t: &Tokens,
    now: UnixMs,
    anchor: &str,
    side: Side,
    align: Align,
) -> El {
    let mut halos = row().key(HALOS).center_y().gap(2.0);
    for (id, used, title) in usage(s).map(|(p, u)| (&p.id, u.used_pct, title(t.lang, p, u, now))) {
        let provider = id.clone();
        halos = halos.child(
            el().key(format!("usage-{id}"))
                .role("button")
                .label(texts::usage_of(t.lang, &title))
                .help(title)
                .expanded(s.shell.usage.is_some())
                .size(28.0, 28.0)
                .center()
                .radius(14.0)
                .hover(t.board.background_primary_hover)
                .cursor(rune::Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 0.0, t.board.border_focus_ring)
                .child(ui::usage_ring(t, id, used, RingSize::Md))
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.shell.usage = match s.shell.usage {
                        Some(_) => None,
                        None => {
                            tx.focus_when_shown(POPOVER, tx.by_keys());
                            Some(provider.clone())
                        }
                    };
                }),
        );
    }
    if let Some(opener) = &s.shell.usage {
        halos = halos.portal(
            ui::POPOVERS,
            popover(s, t, opener, now, anchor, side, align),
        );
    }
    halos
}

pub fn topbar(s: &AppState, cx: &Cx<AppState>, now: UnixMs) -> El {
    let t = s.tokens();
    let fullscreen = s.demo_fullscreen.unwrap_or_else(|| cx.is_full_screen());
    let controls_slot = el()
        .key("topbar-controls-slot")
        .animated_width(if fullscreen { 0.0 } else { 52.0 }, FULLSCREEN_SLIDE)
        .clip_rounded(0.0)
        .opacity(if fullscreen { 0.0 } else { 1.0 })
        .child(window_controls(&t));

    if s.nav.bots_v2 {
        return row()
            .key("topbar")
            .pin(Some(0.0), Some(0.0), Some(0.0), None)
            .h(if fullscreen { 0.0 } else { CHROME_H })
            .pl(18.0)
            .pr(16.0)
            .center_y()
            .fill(t.board.background_full)
            .window_drag()
            .child(controls_slot);
    }

    let halos = usage_halos(s, &t, now, HALOS, Side::Bottom, Align::End).mr(5.0);
    let actions = row()
        .center_y()
        .gap(4.0)
        .child(halos)
        .children(keep_awake(s, &t))
        .child(
            ui::icon_button(
                &t,
                JOURNEYS,
                texts::JOURNEYS.get(t.lang),
                &icons::JOURNEYS,
                18.0,
                32.0,
            )
            .fill(active(&t, s.nav.journeys.is_some()))
            .on_press(toggle_journeys),
        )
        .child(
            ui::icon_button(
                &t,
                SETTINGS,
                texts::SETTINGS.get(t.lang),
                &icons::SETTINGS,
                18.0,
                32.0,
            )
            .fill(active(&t, s.nav.settings.is_some()))
            .on_press(toggle_settings),
        );
    let brand_gap = el()
        .animated_width(if fullscreen { 0.0 } else { 18.0 }, FULLSCREEN_SLIDE)
        .a11y_hidden();
    row()
        .key("topbar")
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .h(TOPBAR_H)
        .pl(20.0)
        .pr(16.0)
        .center_y()
        .justify_between()
        .fill(t.canvas)
        .window_drag()
        .child(
            row()
                .center_y()
                .child(controls_slot)
                .child(brand_gap)
                .child(app_icon(s, 26.0)),
        )
        .child(actions)
}

fn usage(s: &AppState) -> impl Iterator<Item = (&Provider, &Usage)> {
    s.client
        .state()
        .providers
        .providers
        .iter()
        .filter_map(|p| Some((p, p.usage.as_ref()?)))
}

fn display_name(provider: &Provider) -> String {
    if provider.label.is_empty() {
        ui::provider_label(&provider.id)
    } else {
        ui::provider_label(&provider.label)
    }
}

fn title(lang: Lang, provider: &Provider, usage: &Usage, now: UnixMs) -> String {
    let name = display_name(provider);
    let used = used(lang, usage.used_pct);
    format!("{name} · {used}{}", resets_at(lang, usage.resets_at, now))
}

fn resets_at(lang: Lang, at: Option<UnixMs>, now: UnixMs) -> String {
    at.and_then(|at| reset_note(lang, at, now))
        .map(|note| format!(" · {note}"))
        .unwrap_or_default()
}

fn localize_window_label(lang: Lang, raw: &str, fallback_win: &str) -> String {
    let source = if raw.trim().is_empty() {
        return window(lang, fallback_win);
    } else {
        raw.trim()
    };
    texts::localize_window_label(lang, source)
}

fn active(t: &Tokens, on: bool) -> Color {
    if on { t.selected } else { Color::TRANSPARENT }
}

pub fn keep_awake(s: &AppState, t: &Tokens) -> Option<El> {
    let b = t.board;
    let status = s.keep_awake.status();
    let pending = s.keep_awake.pending();
    let (key, glyph, base_color) = if status.active {
        ("keep-awake-on", &icons::CUP_FILL, t.text)
    } else {
        (
            "keep-awake-off",
            &icons::CUP_LINE,
            b.foreground_icon_secondary,
        )
    };
    let color = if status.issue.is_some() {
        t.red
    } else {
        base_color
    };
    let button = el()
        .key(KEEP_AWAKE)
        .role("button")
        .label(texts::KEEP_AWAKE.get(t.lang))
        .help(texts::keep_awake(t.lang, status))
        .checked(status.active)
        .busy(pending)
        .disabled(pending)
        .opacity(if pending { 0.6 } else { 1.0 })
        .size(32.0, 32.0)
        .center()
        .radius(6.0)
        .fill(active(t, status.active))
        .hover_fill(b.background_primary_hover)
        .hover_group_pointer()
        .press_on_space_release()
        .cursor(if pending {
            Cursor::NotAllowed
        } else {
            Cursor::Pointer
        })
        .focus_ring(2.0, 0.0, b.border_focus_ring)
        .child(
            icon(glyph, 18.0)
                .key(key)
                .color(color)
                .group_color(if status.issue.is_some() {
                    t.red
                } else {
                    b.foreground_icon_primary
                })
                .a11y_hidden(),
        )
        .on_press(|s: &mut AppState| s.keep_awake.toggle());
    status.supported.then_some(button)
}

fn window_controls(t: &Tokens) -> El {
    let light = |key: &str, label: &str, color: Color, act: fn(&mut Tx)| {
        el().key(key.to_string())
            .role("button")
            .label(label.to_string())
            .size(12.0, 12.0)
            .radius(6.0)
            .fill(color)
            .on_press(move |_: &mut AppState, tx: &mut Tx| act(tx))
    };
    let controls = row().w(52.0).gap(8.0);
    if cfg!(target_os = "macos") {
        return controls;
    }
    controls
        .child(light(
            "window-close",
            texts::CLOSE_WINDOW.get(t.lang),
            t.traffic_red,
            |tx| tx.close_window(),
        ))
        .child(light(
            "window-minimize",
            texts::MINIMIZE_WINDOW.get(t.lang),
            t.traffic_yellow,
            |tx| tx.minimize(),
        ))
        .child(light(
            "window-zoom",
            texts::MAXIMIZE_WINDOW.get(t.lang),
            t.traffic_green,
            |tx| tx.toggle_maximized(),
        ))
}

fn window_row(t: &Tokens, provider: &str, entry: &UsageWindow, now: UnixMs) -> El {
    let label = localize_window_label(t.lang, &entry.label, &entry.window);
    let reset = entry.resets_at.and_then(|at| reset_note(t.lang, at, now));
    ui::usage_window_bar(t, provider, label, reset, entry.used_pct)
}

fn popover(
    s: &AppState,
    t: &Tokens,
    opener: &str,
    now: UnixMs,
    anchor: &str,
    side: Side,
    align: Align,
) -> El {
    let b = t.board;
    let line = || row().items_baseline().justify_between().gap(12.0);
    let head = line()
        .child(
            text(texts::USAGE.get(t.lang))
                .font(ui::body_medium())
                .color(b.text_secondary),
        )
        .child(
            text(texts::CURRENT_WINDOW.get(t.lang))
                .font(ui::body_regular())
                .color(b.text_tertiary),
        );
    let mut surface = ui::popover(t, POPOVER, texts::PROVIDER_USAGE.get(t.lang))
        .w(384.0)
        .gap(12.0)
        .child(head);
    for (idx, (provider, usage)) in usage(s).enumerate() {
        let windows: Vec<UsageWindow> = if usage.windows.is_empty() {
            vec![UsageWindow {
                label: window(t.lang, &usage.window),
                used_pct: usage.used_pct,
                window: usage.window.clone(),
                resets_at: usage.resets_at,
            }]
        } else {
            usage.windows.clone()
        };
        let mut details = col().grow(1.0).min_w(0.0).gap(8.0).child(
            text(display_name(provider))
                .font(ui::body_medium())
                .color(b.text_primary),
        );
        for win in &windows {
            details = details.child(window_row(t, &provider.id, win, now));
        }
        let mut block = row()
            .key(format!("usage-row-{}", provider.id))
            .items_start()
            .gap(12.0)
            .child(ui::usage_ring(
                t,
                &provider.id,
                usage.used_pct,
                RingSize::Lg,
            ))
            .child(details);
        if idx > 0 {
            block = block
                .pt(10.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], b.separator_border)
                .border_layout();
        }
        surface = surface.child(block);
    }
    let surface = ui::attach(surface, anchor, side, align, ui::POPOVER_GAP);
    ui::dismissable(surface, HALOS, |s: &mut AppState, _| s.shell.usage = None)
        .focus_return(format!("usage-{opener}"))
}

#[cfg(test)]
mod tests {
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    use crate::app::{self, AppState, SettingsSection};

    #[test]
    fn topbar_uses_3d_icon_and_hides_controls_in_fullscreen() {
        let mut state = AppState::demo();
        // The legacy topbar keeps the 3D icon; bots_v2 hosts the logo in the sidebar.
        state.nav.bots_v2 = false;
        let mut rt = Runtime::new(state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.update(|s, _| s.demo_fullscreen = Some(false));
        rt.frame(0.5);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("topbar-app-icon"))
        );
        assert!(
            !rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("Mango Harness"))
        );
        let windowed_x = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("topbar-app-icon"))
            .unwrap()
            .rect[0];

        rt.update(|s, _| s.demo_fullscreen = Some(true));
        rt.frame(0.5);
        let fullscreen_x = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("topbar-app-icon"))
            .unwrap()
            .rect[0];
        assert!(fullscreen_x < windowed_x);
    }

    #[test]
    fn command_palette_is_absent_and_topbar_settings_opens_settings() {
        for bots_v2 in [true, false] {
            let mut state = AppState::demo();
            state.nav.bots_v2 = bots_v2;
            let mut rt =
                crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
            rt.frame(0.0);

            assert!(
                rt.find("command-palette-trigger").is_none(),
                "bots_v2={bots_v2}"
            );
            assert!(rt.find("command-palette").is_none(), "bots_v2={bots_v2}");
            assert!(rt.find("topbar-settings").is_some(), "bots_v2={bots_v2}");

            rt.key(KeyEvent {
                key: Key::Text("p".into()),
                mods: Mods {
                    cmd: true,
                    ..Mods::default()
                },
            });
            rt.frame(0.0);
            assert!(rt.find("command-palette").is_none(), "bots_v2={bots_v2}");
            assert!(
                rt.find("command-palette-overlay").is_none(),
                "bots_v2={bots_v2}"
            );

            rt.click("topbar-settings");
            rt.frame(0.0);
            assert_eq!(rt.state.nav.settings, Some(SettingsSection::General));
        }
    }
}
