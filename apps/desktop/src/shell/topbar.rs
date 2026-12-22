use mh_i18n::{Lang, resets_in, time_until, used, window};
use mh_protocol::UnixMs;
use rune::{Align, Color, El, Side, Tx, el, row, text};

use super::texts;
use crate::app::{AppState, JourneysView, SettingsSection};
use crate::settings;
use crate::theme::{TOPBAR_H, Tokens};
use crate::ui::{self, RingSize, icons, sans};

const HALOS: &str = "usage-halos";
const POPOVER: &str = "usage-popover";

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
    let used = used(lang, usage.used_pct);
    format!("{id} · {used}{}", reset_note(lang, usage, now))
}

fn reset_note(lang: Lang, usage: &mh_protocol::providers::Usage, now: UnixMs) -> String {
    usage
        .resets_at
        .map(|at| time_until(lang, at, now))
        .map(|left| format!(" · {}", resets_in(lang, &left)))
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
        .w(332.0)
        .child(head);
    for (provider, usage) in usage(s) {
        surface = surface.child(
            row()
                .key(format!("usage-row-{}", provider.id))
                .center_y()
                .gap(12.0)
                .child(ui::usage_ring(
                    t,
                    &provider.id,
                    usage.used_pct,
                    RingSize::Lg,
                ))
                .child(
                    rune::col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            line()
                                .child(
                                    text(provider.id.clone())
                                        .font(ui::body_medium())
                                        .color(b.text_primary),
                                )
                                .child(
                                    text(used(t.lang, usage.used_pct))
                                        .font(ui::body_medium())
                                        .color(b.text_primary),
                                ),
                        )
                        .child(
                            text(format!(
                                "{}{}",
                                window(t.lang, &usage.window),
                                reset_note(t.lang, usage, now)
                            ))
                            .font(ui::body_regular())
                            .color(b.text_tertiary)
                            .truncate(),
                        ),
                ),
        );
    }
    let surface = ui::attach(surface, HALOS, Side::Bottom, Align::End, ui::POPOVER_GAP);
    let surface = super::keep_focus(surface);
    ui::dismissable(surface, HALOS, |s: &mut AppState, _| s.shell.usage = None)
        .focus_return(format!("usage-{opener}"))
}
