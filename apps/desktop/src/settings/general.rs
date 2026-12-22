use std::collections::BTreeSet;

use mh_i18n::{Lang, reset_note, used, window};
use mh_protocol::providers::Provider;
use mh_protocol::settings::{Command, General, ProviderConfig, Theme};
use rune::{Cx, El, col, row};

use super::parts::{head, help, item, list, named_by_id, page, select, value};
use super::{drafts, mobile, texts};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{DotTone, kbd, segment, segmented_control, status_dot};

const MODEL_W: f32 = 210.0;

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
                let reset = usage.resets_at.and_then(|at| reset_note(t.lang, at, now));
                if let Some(reset) = reset {
                    detail = format!("{detail} · {reset}");
                }
                (detail, used(t.lang, usage.used_pct))
            }
            None => (
                texts::NO_USAGE.get(t.lang).into(),
                texts::NO_DATA.get(t.lang).into(),
            ),
        };
        let used = value(t, used);
        let control = match model(s, cx, t, provider) {
            Some(model) => row().center_y().gap(16.0).child(used).child(model),
            None => used,
        };
        item(t, &provider.id, Some(detail), control)
    });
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
            .child(help(texts::MODELS_ABOUT.get(t.lang), t)),
    )
}

fn model(s: &AppState, cx: &Cx<AppState>, t: &Tokens, provider: &Provider) -> Option<El> {
    if provider.models.is_empty() {
        return None;
    }
    let mut configs = s.client.state().settings.providers.iter();
    let config = configs.find(|config| config.id == provider.id)?;
    let chosen = &config.default_model;
    let mut models = provider.models.clone();
    if !chosen.is_empty() && !models.contains(chosen) {
        models.push(chosen.clone());
    }
    let own = (String::new(), texts::OWN_MODEL.get(t.lang).into());
    let config = config.clone();
    let select = select(
        s,
        cx,
        &format!("model-{}", provider.id),
        &texts::model_of(t.lang, &provider.id),
        chosen,
        std::iter::once(own).chain(named_by_id(models)),
        move |s, model| {
            let default_model = model.into();
            let config = config.clone();
            drafts::send(
                s,
                Command::SetProvider(ProviderConfig {
                    default_model,
                    ..config
                }),
            );
        },
    );
    Some(select.build(t).w(MODEL_W))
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
