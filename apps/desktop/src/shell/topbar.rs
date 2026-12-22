use mh_i18n::{Lang, reset_note, used, window};
use mh_protocol::UnixMs;
use mh_protocol::providers::{Provider, Usage, UsageWindow};
use rune::{Align, Color, Cursor, El, Side, Tx, col, el, icon, row, text};

use super::texts;
use crate::app::{AppState, JourneysView, SettingsSection};
use crate::settings;
use crate::theme::{TOPBAR_H, Tokens};
use crate::ui::{self, RingSize, icons, sans};

const HALOS: &str = "usage-halos";
const POPOVER: &str = "usage-popover";
const KEEP_AWAKE: &str = "topbar-keep-awake";

pub fn topbar(s: &AppState, now: UnixMs) -> El {
    let t = s.tokens();
    let mut halos = row().key(HALOS).center_y().gap(1.0).mr(5.0);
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
                .child(ui::usage_ring(&t, id, used, RingSize::Md))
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
        halos = halos.portal(ui::POPOVERS, popover(s, &t, opener, now));
    }
    let actions = row()
        .center_y()
        .gap(4.0)
        .child(halos)
        .children(keep_awake(s, &t))
        .child(
            ui::icon_button(
                &t,
                "topbar-journeys",
                "Journeys",
                &icons::JOURNEYS,
                18.0,
                32.0,
            )
            .fill(active(&t, s.nav.journeys.is_some()))
            .on_press(|s: &mut AppState| {
                let covered = s.nav.settings.is_some();
                settings::close(s);
                s.nav.journeys = match s.nav.journeys.take() {
                    Some(view) if covered => Some(view),
                    Some(_) => None,
                    None => Some(JourneysView::List),
                };
            }),
        )
        .child(
            ui::icon_button(
                &t,
                "topbar-settings",
                "Settings",
                &icons::SETTINGS,
                18.0,
                32.0,
            )
            .fill(active(&t, s.nav.settings.is_some()))
            .on_press(|s: &mut AppState| match s.nav.settings {
                Some(_) => settings::close(s),
                None => settings::open(s, SettingsSection::default()),
            }),
        )
        .child(
            ui::icon_button(
                &t,
                "topbar-panel",
                texts::TOGGLE_PANEL.get(t.lang),
                &icons::PANEL,
                18.0,
                32.0,
            )
            .checked(s.nav.panel_open)
            .on_press(|s: &mut AppState| s.nav.panel_open = !s.nav.panel_open),
        );
    row()
        .key("topbar")
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .h(TOPBAR_H)
        .pl(20.0)
        .pr(16.0)
        .pb(1.0)
        .center_y()
        .justify_between()
        .fill(t.canvas)
        .window_drag()
        .child(
            row().center_y().gap(22.0).child(window_controls(&t)).child(
                text("Mango Harness")
                    .font(sans(14.0, 600.0, 20.0, -0.012))
                    .color(t.text),
            ),
        )
        .child(actions)
        .child(
            el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(1.0)
                .fill(t.line)
                .a11y_hidden(),
        )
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
    if lang == Lang::En {
        return source.to_owned();
    }
    source
        .replace("5-hour", "5 horas")
        .replace("Weekly", "Semanal")
        .replace("Monthly", "Mensual")
}

fn active(t: &Tokens, on: bool) -> Color {
    if on { t.selected } else { Color::TRANSPARENT }
}

fn keep_awake(s: &AppState, t: &Tokens) -> Option<El> {
    let b = t.board;
    let status = s.keep_awake.status();
    let pending = s.keep_awake.pending();
    let (key, glyph, color) = if status.active {
        ("keep-awake-on", &icons::CUP_FILL, t.text)
    } else {
        (
            "keep-awake-off",
            &icons::CUP_LINE,
            b.foreground_icon_secondary,
        )
    };
    let dot = match &status.issue {
        Some(_) => Some(t.red),
        None => status.active.then_some(t.green),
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
                .group_color(b.foreground_icon_primary)
                .a11y_hidden(),
        )
        .children(dot.map(|color| {
            ui::dot(color, 7.0)
                .key("keep-awake-dot")
                .outline(2.0, 0.0, t.canvas)
                .pin(None, Some(6.0), Some(4.0), None)
        }))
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

fn bar_color(t: &Tokens, provider: &str, used_pct: u8) -> Color {
    if used_pct >= 90 {
        t.red
    } else if used_pct >= 70 {
        t.amber
    } else {
        t.provider(provider)
    }
}

fn window_row(t: &Tokens, provider: &str, entry: &UsageWindow, now: UnixMs) -> El {
    let b = t.board;
    let label = localize_window_label(t.lang, &entry.label, &entry.window);
    let pct_text = format!("{}%", entry.used_pct);
    let pct_color = if entry.used_pct >= 90 {
        b.text_destructive
    } else if entry.used_pct >= 70 {
        t.amber
    } else {
        b.text_primary
    };
    let reset = entry
        .resets_at
        .and_then(|at| reset_note(t.lang, at, now))
        .unwrap_or_default();
    let frac = (f32::from(entry.used_pct.min(100)) / 100.0).clamp(0.0, 1.0);
    let fill_w = (264.0 * frac).max(if entry.used_pct > 0 { 4.0 } else { 0.0 });
    col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .w_full()
                .items_baseline()
                .justify_between()
                .gap(8.0)
                .child(
                    text(label)
                        .font(ui::body_2_medium())
                        .color(b.text_secondary)
                        .truncate(),
                )
                .child(
                    row()
                        .shrink()
                        .center_y()
                        .gap(6.0)
                        .children((!reset.is_empty()).then(|| {
                            text(reset)
                                .font(ui::caption_1_regular())
                                .color(b.text_tertiary)
                        }))
                        .child(text(pct_text).font(ui::body_2_medium()).color(pct_color)),
                ),
        )
        .child(
            el().w(264.0)
                .h(4.0)
                .radius(2.0)
                .fill(b.background_secondary_default)
                .clip_rounded(2.0)
                .a11y_hidden()
                .child(el().h(4.0).w(fill_w).radius(2.0).fill(bar_color(
                    t,
                    provider,
                    entry.used_pct,
                ))),
        )
}

fn popover(s: &AppState, t: &Tokens, opener: &str, now: UnixMs) -> El {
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
        .w(348.0)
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
    let surface = ui::attach(surface, HALOS, Side::Bottom, Align::End, ui::POPOVER_GAP);
    ui::dismissable(surface, HALOS, |s: &mut AppState, _| s.shell.usage = None)
        .focus_return(format!("usage-{opener}"))
}
