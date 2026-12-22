use std::collections::BTreeSet;

use mh_i18n::{Lang, resets_in, time_until, used, window};
use mh_protocol::settings::{Command, General, Theme};
use rune::{Cx, El, row};

use super::parts::{head, item, list, page, value};
use super::{drafts, mobile, texts};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{DotTone, kbd, segment, segmented_control, status_dot};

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

pub fn providers(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
    let now = s.now_ms(cx);
    let rows = s.client.state().providers.providers.iter().map(|provider| {
        let (detail, used) = match &provider.usage {
            Some(usage) => {
                let mut detail = window(t.lang, &usage.window);
                if let Some(at) = usage.resets_at {
                    let left = time_until(t.lang, at, now);
                    detail = format!("{detail} · {}", resets_in(t.lang, &left));
                }
                (detail, used(t.lang, usage.used_pct))
            }
            None => (
                texts::NO_USAGE.get(t.lang).into(),
                texts::NO_DATA.get(t.lang).into(),
            ),
        };
        item(t, &provider.id, Some(detail), value(t, used))
    });
    page(
        "settings-providers",
        head(
            t,
            texts::PROVIDERS.get(t.lang),
            texts::PROVIDERS_ABOUT.get(t.lang),
            None,
        ),
        list(t, rows),
    )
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
    let sites = Vec::from_iter(sites);
    page(
        "settings-browser",
        head(
            t,
            texts::BROWSER.get(t.lang),
            texts::BROWSER_ABOUT.get(t.lang),
            None,
        ),
        list(
            t,
            [
                item(
                    t,
                    texts::SHARED_SESSION.get(t.lang),
                    Some(texts::SHARED_SESSION_ABOUT.get(t.lang).into()),
                    value(
                        t,
                        if shared {
                            texts::ON.get(t.lang)
                        } else {
                            texts::OFF.get(t.lang)
                        },
                    ),
                ),
                item(
                    t,
                    texts::SITES.get(t.lang),
                    Some(texts::site_names(t.lang, &sites)),
                    value(t, texts::sites(t.lang, sites.len())),
                ),
                item(
                    t,
                    texts::CONTROL.get(t.lang),
                    Some(texts::CONTROL_ABOUT.get(t.lang).into()),
                    value(t, texts::TAKE_CONTROL.get(t.lang)),
                ),
            ],
        ),
    )
}

fn host(url: &str) -> Option<&str> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().filter(|h| !h.is_empty())
}

pub fn shortcuts(s: &AppState, t: &Tokens) -> El {
    let settings = &s.client.state().settings;
    let rows = settings.shortcuts.iter().map(|shortcut| {
        let keys = kbd(t, &shortcut.keys);
        let action = texts::shortcut(&shortcut.action).map(|x| x.get(t.lang));
        item(t, action.unwrap_or(&shortcut.action), None, keys)
    });
    page(
        "settings-shortcuts",
        head(
            t,
            texts::SHORTCUTS.get(t.lang),
            texts::SHORTCUTS_ABOUT.get(t.lang),
            None,
        ),
        list(t, rows),
    )
}
