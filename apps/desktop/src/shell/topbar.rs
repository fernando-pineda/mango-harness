use mh_i18n::{Lang, time_until};
use mh_protocol::UnixMs;
use rune::{Color, El, Tx, el, row, text};

use super::texts;
use crate::app::{AppState, JourneysView, SettingsSection};
use crate::settings;
use crate::theme::{TOPBAR_H, Tokens};
use crate::ui::{self, icons, mono, sans};

const HALOS: &str = "usage-halos";

pub fn topbar(s: &AppState, now: UnixMs) -> El {
    let t = s.tokens();
    let mut halos = row().key(HALOS).center_y().gap(1.0).mr(5.0);
    for (id, used, title) in
        usage(s).map(|(p, u)| (&p.id, u.used_pct, title(t.lang, &p.id, u, now)))
    {
        let provider = id.clone();
        halos = halos.child(
            el().key(format!("usage-{id}"))
                .role("button")
                .label(texts::usage_of(t.lang, &title))
                .help(title)
                .expanded(s.shell.usage.is_some())
                .size(26.0, 26.0)
                .center()
                .radius(7.0)
                .hover(t.hover)
                .cursor(rune::Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 2.0, t.blue)
                .child(ui::usage_ring(&t, id, used, 22.0, 7.5))
                .on_press(move |s: &mut AppState| {
                    s.shell.usage = match s.shell.usage {
                        Some(_) => None,
                        None => Some(provider.clone()),
                    };
                }),
        );
    }
    let actions = row()
        .center_y()
        .gap(4.0)
        .child(halos)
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
                settings::close(s);
                s.nav.journeys = match s.nav.journeys {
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
    let mut bar = row()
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
        );
    if let Some(opener) = &s.shell.usage {
        bar = bar.child(popover(s, &t, opener, now));
    }
    bar
}

fn usage(
    s: &AppState,
) -> impl Iterator<
    Item = (
        &mh_protocol::providers::Provider,
        &mh_protocol::providers::Usage,
    ),
> {
    s.client
        .state()
        .providers
        .providers
        .iter()
        .filter_map(|p| Some((p, p.usage.as_ref()?)))
}

fn title(lang: Lang, id: &str, usage: &mh_protocol::providers::Usage, now: UnixMs) -> String {
    let used = texts::used(lang, usage.used_pct);
    format!("{id} · {used}{}", reset_note(lang, usage, now))
}

fn reset_note(lang: Lang, usage: &mh_protocol::providers::Usage, now: UnixMs) -> String {
    usage
        .resets_at
        .map(|at| time_until(lang, at, now))
        .map(|left| format!(" · {}", texts::resets_in(lang, &left)))
        .unwrap_or_default()
}

fn active(t: &Tokens, on: bool) -> Color {
    if on { t.selected } else { Color::TRANSPARENT }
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

fn popover(s: &AppState, t: &Tokens, opener: &str, now: UnixMs) -> El {
    let head = row()
        .center_y()
        .justify_between()
        .pt(5.0)
        .px(8.0)
        .pb(7.0)
        .child(
            text(texts::USAGE.get(t.lang))
                .font(sans(9.5, 600.0, 13.8, 0.09))
                .color(t.muted),
        )
        .child(
            text(texts::CURRENT_WINDOW.get(t.lang))
                .font(sans(10.5, 400.0, 15.2, 0.0))
                .color(t.muted),
        );
    let mut surface =
        ui::popover_surface(t, "usage-popover", texts::PROVIDER_USAGE.get(t.lang), 13.0)
            .w(332.0)
            .padding(8.0)
            .child(head);
    for (provider, usage) in usage(s) {
        surface = surface.child(
            row()
                .key(format!("usage-row-{}", provider.id))
                .center_y()
                .gap(10.0)
                .h(46.0)
                .px(8.0)
                .child(ui::usage_ring(t, &provider.id, usage.used_pct, 30.0, 9.0))
                .child(
                    rune::col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            row()
                                .items_baseline()
                                .justify_between()
                                .child(
                                    text(provider.id.clone())
                                        .font(sans(12.0, 500.0, 17.4, 0.0))
                                        .color(t.text),
                                )
                                .child(
                                    text(texts::used(t.lang, usage.used_pct))
                                        .font(mono(10.0, 400.0, 14.5, -0.02))
                                        .color(t.text_2),
                                ),
                        )
                        .child(
                            text(format!(
                                "{}{}",
                                texts::window(t.lang, &usage.window),
                                reset_note(t.lang, usage, now)
                            ))
                            .font(sans(10.5, 400.0, 14.2, 0.0))
                            .color(t.muted),
                        ),
                ),
        );
    }
    ui::dismissable(surface, HALOS, |s: &mut AppState, _| s.shell.usage = None)
        .focus_return(format!("usage-{opener}"))
        .pin(None, Some(TOPBAR_H + 7.0), Some(16.0), None)
}
