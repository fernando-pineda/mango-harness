use mh_i18n::{Lang, reset_note, used, window};
use mh_protocol::providers::Provider;
use mh_protocol::settings::{Command, General, Theme};
use rune::{Cx, El, col, el, row};

use super::parts::{head, help, item, line, list, page, value};
use super::{drafts, mobile, texts};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{
    DotTone, body_regular, canonical_provider_id, provider_icon, provider_label, segment,
    segmented_control, status_dot,
};

pub fn general(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
    let settings = &s.client.state().settings;
    let active = row()
        .center_y()
        .gap(6.0)
        .child(status_dot(t, DotTone::Green))
        .child(value(t, texts::ALWAYS_ON.get(t.lang)));
    let devices = settings
        .devices
        .iter()
        .map(|device| mobile::device(t, device, s.now_ms(cx)));
    page(
        "settings-general",
        head(
            t,
            texts::GENERAL.get(t.lang),
            texts::GENERAL_ABOUT.get(t.lang),
            None,
        ),
        list(
            t,
            [
                item(
                    t,
                    texts::THEME.get(t.lang),
                    Some(texts::THEME_ABOUT.get(t.lang).into()),
                    themes(s, t),
                ),
                item(
                    t,
                    texts::UPDATES.get(t.lang),
                    Some(texts::UPDATES_ABOUT.get(t.lang).into()),
                    active,
                ),
                item(
                    t,
                    texts::SYNC.get(t.lang),
                    Some(texts::SYNC_ABOUT.get(t.lang).into()),
                    value(t, texts::ONE_WORKSPACE.get(t.lang)),
                ),
                item(
                    t,
                    texts::LANGUAGE.get(t.lang),
                    Some(texts::LANGUAGE_ABOUT.get(t.lang).into()),
                    languages(t),
                ),
                mobile::connect(s, cx, t),
            ]
            .into_iter()
            .chain(devices),
        ),
    )
}

fn themes(s: &AppState, t: &Tokens) -> El {
    choices(
        t,
        ("theme", texts::THEME.get(t.lang)),
        [
            (Theme::Dark, "dark", texts::DARK.get(t.lang)),
            (Theme::Light, "light", texts::LIGHT.get(t.lang)),
        ],
        s.look().theme,
        |general, theme| general.theme = theme,
    )
}

fn languages(t: &Tokens) -> El {
    choices(
        t,
        ("language", texts::LANGUAGE.get(t.lang)),
        Lang::ALL.map(|lang| (lang, lang.code(), lang.name())),
        t.lang,
        |general, lang| general.language = lang.code().into(),
    )
}

fn choices<T: Copy + PartialEq + 'static>(
    t: &Tokens,
    (group, label): (&str, &str),
    options: [(T, &str, &str); 2],
    current: T,
    set: fn(&mut General, T),
) -> El {
    let selected = options.iter().position(|(option, ..)| *option == current);
    let segments = options.map(|(option, id, name)| {
        segment(t, format!("{group}-{id}"), name, None, option == current).on_press(
            move |s: &mut AppState| {
                let mut general = s.client.state().settings.general.clone();
                set(&mut general, option);
                drafts::send(s, Command::SetGeneral(general));
            },
        )
    });
    segmented_control(t, group, label, selected, segments.into())
}

fn provider_row(t: &Tokens, provider: &Provider, now: i64) -> El {
    let status = if provider.available {
        texts::AVAILABLE.get(t.lang)
    } else {
        texts::UNAVAILABLE.get(t.lang)
    };
    let program = texts::provider_program(&provider.id);
    let mut parts = vec![format!("{program} · {status}")];
    if !provider.models.is_empty() {
        let preview: Vec<&str> = provider.models.iter().take(3).map(String::as_str).collect();
        let more = provider.models.len().saturating_sub(preview.len());
        let list = if more > 0 {
            format!("{} +{more}", preview.join(", "))
        } else {
            preview.join(", ")
        };
        parts.push(list);
    }
    let (usage_note, right_text) = match &provider.usage {
        Some(usage) => {
            let detail = if usage.windows.len() > 1 {
                usage
                    .windows
                    .iter()
                    .map(|w| {
                        let label = texts::localize_window_label(t.lang, &w.label);
                        format!("{label} {}%", w.used_pct)
                    })
                    .collect::<Vec<_>>()
                    .join(" · ")
            } else {
                let mut detail = window(t.lang, &usage.window);
                if let Some(reset) = usage.resets_at.and_then(|at| reset_note(t.lang, at, now)) {
                    detail = format!("{detail} · {reset}");
                }
                detail
            };
            (Some(detail), used(t.lang, usage.used_pct))
        }
        None => (None, status.to_owned()),
    };
    if let Some(note) = usage_note {
        parts.push(note);
    }
    let badge = row()
        .center_y()
        .gap(6.0)
        .child(status_dot(
            t,
            if provider.available {
                DotTone::Green
            } else {
                DotTone::Gray
            },
        ))
        .child(value(t, right_text));
    let title = if provider.label.is_empty() {
        provider_label(&provider.id)
    } else {
        provider_label(&provider.label)
    };
    row()
        .min_h(58.0)
        .py(10.0)
        .center_y()
        .gap(14.0)
        .child(
            el().size(32.0, 32.0)
                .radius(8.0)
                .fill(t.search_bg)
                .center()
                .a11y_hidden()
                .child(provider_icon(t, &provider.id, 18.0)),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(line(title, body_regular(), t.board.text_primary))
                .child(help(parts.join(" · "), t)),
        )
        .child(badge)
}

fn deduplicated_providers(providers: &[Provider]) -> Vec<&Provider> {
    let mut out: Vec<(&Provider, bool)> = Vec::with_capacity(providers.len());
    for provider in providers {
        let canonical = canonical_provider_id(&provider.id);
        let is_canonical = provider.id == canonical;
        if let Some((existing, existing_canonical)) = out
            .iter_mut()
            .find(|(p, _)| canonical_provider_id(&p.id) == canonical)
        {
            if is_canonical && !*existing_canonical {
                *existing = provider;
                *existing_canonical = true;
            }
        } else {
            out.push((provider, is_canonical));
        }
    }
    out.into_iter().map(|(p, _)| p).collect()
}

pub fn providers(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
    let now = s.now_ms(cx);
    let rows = deduplicated_providers(&s.client.state().providers.providers)
        .into_iter()
        .map(|provider| provider_row(t, provider, now));
    page(
        "settings-providers",
        head(
            t,
            texts::PROVIDERS.get(t.lang),
            texts::PROVIDERS_ABOUT.get(t.lang),
            None,
        ),
        col()
            .gap(12.0)
            .child(list(t, rows))
            .child(help(texts::PROVIDERS_HOW.get(t.lang), t)),
    )
}
