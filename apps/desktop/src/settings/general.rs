use std::collections::BTreeSet;

use mh_protocol::UnixMs;
use mh_protocol::settings::{Command, Theme};
use rune::{Color, Cursor, Cx, El, col, el, row};

use super::parts::{head, item, line, list, value};
use super::{drafts, mobile};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{dot, mono, sans};

pub fn general(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
    let settings = &s.client.state().settings;
    let active = row()
        .center_y()
        .gap(6.0)
        .child(dot(t.green, 5.0))
        .child(value(t, "Siempre activo"));
    let language = match settings.general.language.as_str() {
        "es" => "Español",
        other => other,
    };
    col()
        .child(head(
            t,
            "General",
            "Apariencia, actualización y sincronización de Mango Harness.",
            None,
        ))
        .child(list(
            t,
            [
                item(
                    t,
                    "Tema",
                    Some("Cambia entre oscuro y claro.".into()),
                    themes(s, t, settings.general.theme),
                ),
                item(
                    t,
                    "Auto-update",
                    Some(
                        "Actualiza cliente y daemon juntos · sin notificaciones · sin mismatch"
                            .into(),
                    ),
                    active,
                ),
                item(
                    t,
                    "Sincronización",
                    Some("VPS, Mac y otros dispositivos ven siempre el mismo estado".into()),
                    value(t, "Workspace continuo"),
                ),
                item(
                    t,
                    "Idioma",
                    Some("Idioma de la interfaz.".into()),
                    value(t, language),
                ),
                mobile::connect(s, cx, t),
            ],
        ))
}

fn themes(s: &AppState, t: &Tokens, current: Theme) -> El {
    let (raised, shade) = if s.dark() {
        (t.canvas, Color::BLACK.alpha(0.12))
    } else {
        (Color::WHITE, Color::srgb(0x141419).alpha(0.08))
    };
    let choice = |theme: Theme, id: &str, name: &str| {
        let active = theme == current;
        let mut choice = el()
            .key(format!("theme-{id}"))
            .role("radio")
            .label(name)
            .checked(active)
            .h(28.0)
            .px(11.0)
            .center()
            .radius(7.0)
            .hover_group()
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 0.0, t.blue)
            .child(
                line(
                    name,
                    sans(11.5, 500.0, 16.7, 0.0),
                    if active { t.text } else { t.muted },
                )
                .group_color(t.text)
                .a11y_hidden(),
            )
            .on_press(move |s: &mut AppState| {
                let mut general = s.client.state().settings.general.clone();
                general.theme = theme;
                drafts::send(s, Command::SetGeneral(general));
            });
        if active {
            choice = choice.fill(raised).shadow(1.0, 2.0, shade);
        }
        choice
    };
    row()
        .role("radiogroup")
        .label("Tema")
        .gap(2.0)
        .padding(3.0)
        .radius(9.0)
        .fill(t.search_bg)
        .child(choice(Theme::Dark, "dark", "Oscuro"))
        .child(choice(Theme::Light, "light", "Claro"))
}

pub fn providers(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
    let now = s.now_ms(cx);
    let rows = s.client.state().providers.providers.iter().map(|provider| {
        let (detail, used) = match &provider.usage {
            Some(usage) => {
                let reset = usage
                    .resets_at
                    .map(|at| format!(" · reinicia en {}", resets_in(at, now)));
                (
                    format!("Ventana {}{}", usage.window, reset.unwrap_or_default()),
                    format!("{}% usado", usage.used_pct),
                )
            }
            None => ("Sin datos de consumo".into(), "Sin datos".into()),
        };
        item(t, &provider.id, Some(detail), value(t, used))
    });
    col()
        .child(head(
            t,
            "Proveedores",
            "Consumo por proveedor en la ventana actual.",
            None,
        ))
        .child(list(t, rows))
}

pub fn browser(s: &AppState, t: &Tokens) -> El {
    let shared = s.client.state().settings.browser.shared_profile;
    let sites: BTreeSet<&str> = s
        .client
        .state()
        .browser
        .sessions
        .iter()
        .filter_map(|session| host(&session.url))
        .collect();
    col()
        .child(head(
            t,
            "Sesión browser",
            "Una sola sesión para todos los agentes.",
            None,
        ))
        .child(list(
            t,
            [
                item(
                    t,
                    "Sesión compartida",
                    Some("Cookies y sesiones persistentes entre agentes.".into()),
                    value(t, if shared { "Activa" } else { "Inactiva" }),
                ),
                item(
                    t,
                    "Sitios con sesión",
                    Some(site_names(&sites)),
                    value(
                        t,
                        match sites.len() {
                            1 => "1 sitio".into(),
                            n => format!("{n} sitios"),
                        },
                    ),
                ),
                item(
                    t,
                    "Control",
                    Some("Toma el control desde cualquier ventana de browser.".into()),
                    value(t, "Take control"),
                ),
            ],
        ))
}

fn host(url: &str) -> Option<&str> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().filter(|h| !h.is_empty())
}

fn site_names(sites: &BTreeSet<&str>) -> String {
    let shown: Vec<&str> = sites.iter().copied().take(2).collect();
    match sites.len() {
        0 => "Ningún agente tiene un sitio abierto.".into(),
        1 | 2 => format!("{}.", shown.join(" y ")),
        n => format!("{} y {} más.", shown.join(", "), n - 2),
    }
}

pub fn shortcuts(s: &AppState, t: &Tokens) -> El {
    let settings = &s.client.state().settings;
    let rows = settings.shortcuts.iter().map(|shortcut| {
        let keys = el()
            .pt(2.0)
            .px(6.0)
            .pb(1.5)
            .radius(4.0)
            .fill(t.chip)
            .child(line(&shortcut.keys, mono(9.5, 400.0, 11.4, 0.0), t.text_2));
        item(t, &shortcut.action, None, keys)
    });
    col()
        .child(head(
            t,
            "Atajos",
            "Los gestos que más usas en Mango Harness.",
            None,
        ))
        .child(list(t, rows))
}

fn resets_in(at: UnixMs, now: UnixMs) -> String {
    let minutes = (at - now).max(0) / 60_000;
    match (minutes / 60, minutes % 60) {
        (0, rest) => format!("{rest} m"),
        (hours, rest) => format!("{hours} h {rest:02} m"),
    }
}
