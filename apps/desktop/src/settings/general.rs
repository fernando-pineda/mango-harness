use std::rc::Rc;

use mh_i18n::{Lang, reset_note, used, window};
use mh_protocol::Command as WorkspaceCommand;
use mh_protocol::providers::{
    Command as ProviderCommand, Provider, RegistryEntry, UnavailableCode, Usage, UsageWindow,
};
use mh_protocol::settings::{Chief, Command, General, ProviderConfig, Rules, Theme};
use rune::{Align, Cx, El, Side, TextEdit, Tx, col, el, row};

use super::parts::{field, group, head, help, item, line, list, page, select, toggle, value};
use super::{drafts, mobile, texts};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::provider_picker::{self, PickerLabels, PickerSpec, TriggerStyle};
use crate::ui::{
    Button, ButtonKind, ButtonSize, FieldSize, body_regular, canonical_provider_id, field_label,
    icons, model_display_name, provider_icon, provider_label, sans, search_field, segment,
    segmented_control, switch, usage_window_bar,
};

const THRESHOLDS: [u8; 5] = [70, 75, 80, 85, 90];

pub fn general(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
    let settings = &s.client.state().settings;
    let rules = &settings.rules;
    let active = value(t, texts::ALWAYS_ON.get(t.lang));
    let devices = settings
        .devices
        .iter()
        .map(|device| mobile::device(t, device, s.now_ms(cx)));
    let phone_section = col()
        .mt(16.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.board.separator_border)
        .border_layout()
        .child(list(
            t,
            [mobile::connect(s, cx, t)].into_iter().chain(devices),
        ));
    page(
        "settings-general",
        head(
            t,
            texts::GENERAL.get(t.lang),
            texts::GENERAL_ABOUT.get(t.lang),
            None,
        ),
        col()
            .child(list(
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
                    item(
                        t,
                        texts::COMPACTION.get(t.lang),
                        Some(texts::COMPACTION_ABOUT.get(t.lang).into()),
                        switch(
                            t,
                            "compact-toggle",
                            texts::COMPACTION.get(t.lang),
                            rules.auto_compact,
                        )
                        .on_press(|s: &mut AppState| {
                            update_rules(s, |rules| rules.auto_compact = !rules.auto_compact);
                        }),
                    ),
                    item(
                        t,
                        texts::CONTEXT_THRESHOLD.get(t.lang),
                        None,
                        thresholds(t, rules),
                    ),
                    item(
                        t,
                        texts::DEFAULT_PROVIDER.get(t.lang),
                        Some(texts::DEFAULT_PROVIDER_ABOUT.get(t.lang).into()),
                        el().w(260.0).shrink().child(default_provider_picker(
                            s,
                            t,
                            &settings.chief,
                        )),
                    ),
                ],
            ))
            .child(learning(s, cx, t, &settings.chief))
            .child(phone_section),
    )
}

fn update_rules(s: &mut AppState, change: impl FnOnce(&mut Rules)) {
    let mut rules = s.client.state().settings.rules.clone();
    change(&mut rules);
    drafts::send(s, Command::SetRules(rules));
}

fn thresholds(t: &Tokens, rules: &Rules) -> El {
    let current = THRESHOLDS
        .iter()
        .position(|pct| *pct == rules.compact_threshold_pct);
    let segments = THRESHOLDS.map(|pct| {
        let selected = rules.compact_threshold_pct == pct;
        segment(
            t,
            format!("compact-{pct}"),
            format!("{pct}%"),
            None,
            selected,
        )
        .on_press(move |s: &mut AppState| {
            update_rules(s, |rules| rules.compact_threshold_pct = pct);
        })
    });
    segmented_control(
        t,
        "compact-threshold",
        texts::COMPACTION_THRESHOLD.get(t.lang),
        current,
        segments.into(),
    )
}

fn update_chief(s: &mut AppState, change: impl FnOnce(&mut Chief)) {
    let mut chief = s.client.state().settings.chief.clone();
    change(&mut chief);
    drafts::send(s, Command::SetChief(chief));
}

fn set_provider_config(s: &mut AppState, provider: &str, change: impl FnOnce(&mut ProviderConfig)) {
    let canonical = canonical_provider_id(provider);
    let mut config = s
        .client
        .state()
        .settings
        .providers
        .iter()
        .find(|p| canonical_provider_id(&p.id) == canonical)
        .cloned()
        .unwrap_or_else(|| ProviderConfig {
            id: canonical.to_owned(),
            enabled: true,
            ..ProviderConfig::default()
        });
    change(&mut config);
    drafts::send(s, Command::SetProvider(config));
}

fn chosen_model<'a>(s: &'a AppState, chief: &Chief) -> &'a str {
    let canonical = canonical_provider_id(&chief.provider);
    let mut providers = s.client.state().settings.providers.iter();
    let provider = providers.find(|p| canonical_provider_id(&p.id) == canonical);
    provider.map_or("", |p| &p.default_model)
}

fn default_provider_picker(s: &AppState, t: &Tokens, chief: &Chief) -> El {
    let provider_id = canonical_provider_id(&chief.provider);
    let selected_model = chosen_model(s, chief);
    let pid_model = provider_id.to_owned();
    let pid_effort = provider_id.to_owned();
    provider_picker::build(PickerSpec {
        state: s.client.state(),
        t,
        labels: PickerLabels {
            trigger_title: texts::PROVIDER_AND_EFFORT.get(t.lang),
            provider: texts::PROVIDER.get(t.lang),
            model: texts::MODEL.get(t.lang),
            own_model: texts::OWN_MODEL.get(t.lang),
            search_models: texts::SEARCH_MODELS.get(t.lang),
            clear_search: texts::CLEAR_SEARCH.get(t.lang),
            no_matching_models: texts::NO_MATCHING_MODELS.get(t.lang),
        },
        trigger_key: "default-provider",
        menu_key: "default-provider-menu",
        search_key: "default-model-search",
        item_prefix: "default",
        style: TriggerStyle::Field,
        side: Side::Bottom,
        align: Align::End,
        open: s.settings.open_popover.as_deref() == Some("default-provider"),
        provider_id,
        selected_model,
        selected_effort: &chief.effort,
        query: &s.settings.model_query,
        on_toggle: Rc::new(|s: &mut AppState| s.settings.toggle_popover("default-provider")),
        on_close: Rc::new(|s: &mut AppState| {
            if s.settings.open_popover.as_deref() == Some("default-provider") {
                s.settings.open_popover = None;
                s.settings.model_query = TextEdit::default();
            }
        }),
        query_mut: Rc::new(|s: &mut AppState| &mut s.settings.model_query),
        on_clear_query: Rc::new(|s: &mut AppState| s.settings.model_query = TextEdit::default()),
        on_provider: Rc::new(|s: &mut AppState, id: String| {
            let canonical = canonical_provider_id(&id).to_owned();
            let state = s.client.state();
            let next_model = state
                .settings
                .providers
                .iter()
                .find(|p| canonical_provider_id(&p.id) == canonical)
                .map(|p| p.default_model.as_str())
                .unwrap_or("");
            let provider_info = state
                .providers
                .providers
                .iter()
                .find(|p| canonical_provider_id(&p.id) == canonical);
            let cur_effort = state.settings.chief.effort.clone();
            let next_effort = mh_protocol::providers::reconcile_effort_for(
                provider_info,
                next_model,
                &cur_effort,
            )
            .unwrap_or_default();
            s.settings.model_query = TextEdit::default();
            update_chief(s, |chief| {
                chief.provider = canonical;
                chief.effort = next_effort;
            });
        }),
        on_model: Rc::new(move |s: &mut AppState, model: String| {
            let state = s.client.state();
            let provider_info = state
                .providers
                .providers
                .iter()
                .find(|p| canonical_provider_id(&p.id) == pid_model);
            let cur_effort = state.settings.chief.effort.clone();
            let reconciled =
                mh_protocol::providers::reconcile_effort_for(provider_info, &model, &cur_effort)
                    .unwrap_or_default();
            let effort_changed = reconciled != cur_effort;
            set_provider_config(s, &pid_model, |cfg| {
                cfg.default_model = model;
                if effort_changed {
                    cfg.default_effort = reconciled.clone();
                }
            });
            if effort_changed {
                update_chief(s, |chief| chief.effort = reconciled);
            }
        }),
        on_effort: Rc::new(move |s: &mut AppState, effort: String| {
            update_chief(s, |chief| chief.effort = effort.clone());
            set_provider_config(s, &pid_effort, |cfg| cfg.default_effort = effort);
        }),
    })
}

fn provider_name(s: &AppState, id: &str) -> String {
    let canonical = canonical_provider_id(id);
    if let Some(p) = s
        .client
        .state()
        .providers
        .providers
        .iter()
        .find(|p| canonical_provider_id(&p.id) == canonical)
        .filter(|p| !p.label.is_empty())
    {
        return provider_label(&p.label);
    }
    provider_label(canonical)
}

fn provider_ids(s: &AppState) -> Vec<String> {
    let state = s.client.state();
    let mut ids: Vec<String> = Vec::new();
    for p in state.settings.providers.iter().filter(|p| p.enabled) {
        let id = canonical_provider_id(&p.id).to_owned();
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        for p in &state.providers.providers {
            let id = canonical_provider_id(&p.id).to_owned();
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    ids
}

fn models_of(s: &AppState, provider: &str) -> Vec<String> {
    let canonical = canonical_provider_id(provider);
    let listed = s.client.state().providers.providers.iter();
    let listed = listed
        .filter(|p| canonical_provider_id(&p.id) == canonical)
        .flat_map(|p| p.models.clone());
    let models: Vec<String> = listed.collect();
    if !models.is_empty() {
        return models;
    }
    let settings = &s.client.state().settings;
    let configured = settings
        .providers
        .iter()
        .filter(|p| canonical_provider_id(&p.id) == canonical);
    configured
        .map(|p| p.default_model.clone())
        .filter(|model| !model.is_empty())
        .collect()
}

fn learning(s: &AppState, cx: &Cx<AppState>, t: &Tokens, chief: &Chief) -> El {
    let toggle_name = texts::LEARNING_TOGGLE.get(t.lang);
    let learning = &chief.self_learning;
    let learning_provider_id = canonical_provider_id(&learning.provider);
    let off = !learning.enabled;
    let learning_providers: Vec<(String, String)> = provider_ids(s)
        .into_iter()
        .filter(|id| !models_of(s, id).is_empty())
        .map(|id| {
            let label = provider_name(s, &id);
            (id, label)
        })
        .collect();
    let provider = select(
        s,
        cx,
        "learning-provider",
        texts::LEARNING_PROVIDER.get(t.lang),
        learning_provider_id,
        learning_providers,
        |s, id| {
            let canonical = canonical_provider_id(id).to_owned();
            let models = models_of(s, &canonical);
            update_chief(s, |chief| {
                let learning = &mut chief.self_learning;
                learning.provider = canonical;
                if !models.contains(&learning.model) {
                    learning.model = models.into_iter().next().unwrap_or_default();
                }
            });
        },
    )
    .leading_icon(|id, t| provider_icon(t, id, 14.0))
    .disabled(off)
    .build(t);
    let learning_info = s
        .client
        .state()
        .providers
        .providers
        .iter()
        .find(|p| canonical_provider_id(&p.id) == learning_provider_id);
    let learning_models: Vec<(String, String)> = models_of(s, learning_provider_id)
        .into_iter()
        .map(|id| {
            let display = model_display_name(learning_info, &id);
            (id, display)
        })
        .collect();
    let model = select(
        s,
        cx,
        "learning-model",
        texts::LEARNING_MODEL.get(t.lang),
        &learning.model,
        learning_models,
        |s, id| update_chief(s, |chief| chief.self_learning.model = id.into()),
    )
    .disabled(off)
    .build(t);
    let flip = toggle(t, "learning-toggle", toggle_name, !off, |s| {
        let next_on = !s.client.state().settings.chief.self_learning.enabled;
        let valid_providers: Vec<String> = provider_ids(s)
            .into_iter()
            .filter(|id| !models_of(s, id).is_empty())
            .collect();
        let chosen_provider = if next_on {
            let current =
                canonical_provider_id(&s.client.state().settings.chief.self_learning.provider);
            if current.trim().is_empty() || !valid_providers.iter().any(|p| p == current) {
                valid_providers.first().cloned()
            } else {
                Some(current.to_owned())
            }
        } else {
            None
        };
        let available_models = chosen_provider
            .as_deref()
            .map(|id| models_of(s, id))
            .unwrap_or_default();
        update_chief(s, |chief| {
            chief.self_learning.enabled = next_on;
            if next_on {
                if let Some(p) = chosen_provider {
                    chief.self_learning.provider = p;
                }
                if (chief.self_learning.model.trim().is_empty()
                    || !available_models.contains(&chief.self_learning.model))
                    && let Some(m) = available_models.into_iter().next()
                {
                    chief.self_learning.model = m;
                }
            }
        });
    });
    let control = row()
        .center_y()
        .gap(8.0)
        .child(help(toggle_name, t).shrink().a11y_hidden())
        .child(flip);
    let pickers = row()
        .items_start()
        .gap(12.0)
        .child(
            el().grow(1.0)
                .min_w(120.0)
                .child(field(t, texts::PROVIDER.get(t.lang), provider).w_full()),
        )
        .child(
            el().grow(1.0)
                .min_w(120.0)
                .child(field(t, texts::MODEL.get(t.lang), model).w_full()),
        );
    group(field_label(t, texts::LEARNING.get(t.lang)), control)
        .pt(16.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.board.separator_border)
        .border_layout()
        .child(pickers)
        .child(help(texts::LEARNING_ABOUT.get(t.lang), t).opacity(if off { 0.5 } else { 1.0 }))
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

fn localize_window_label(lang: Lang, raw: &str, fallback_win: &str) -> String {
    let source = raw.trim();
    if source.is_empty() {
        window(lang, fallback_win)
    } else {
        texts::localize_window_label(lang, source)
    }
}

fn provider_usage_bars(t: &Tokens, provider_id: &str, usage: &Usage, now: i64) -> El {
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
    let mut bars = col()
        .key(format!("provider-usage-{provider_id}"))
        .w_full()
        .pl(46.0)
        .gap(8.0);
    for (idx, entry) in windows.iter().enumerate() {
        let label = localize_window_label(t.lang, &entry.label, &entry.window);
        let reset = entry.resets_at.and_then(|at| reset_note(t.lang, at, now));
        bars = bars.child(
            el().key(format!("provider-usage-bar-{provider_id}-{idx}"))
                .w_full()
                .child(usage_window_bar(
                    t,
                    provider_id,
                    label,
                    reset,
                    entry.used_pct,
                )),
        );
    }
    bars
}

fn provider_row(t: &Tokens, provider: &Provider, now: i64) -> El {
    let status = if provider.available {
        texts::AVAILABLE.get(t.lang)
    } else {
        texts::provider_unavailable_status(t.lang, provider.unavailable_reason.as_deref())
    };
    let program = texts::provider_program(&provider.id);
    let mut parts = vec![format!("{program} · {status}")];
    if !provider.models.is_empty() {
        let preview: Vec<String> = provider
            .models
            .iter()
            .take(3)
            .map(|m| model_display_name(Some(provider), m))
            .collect();
        let more = provider.models.len().saturating_sub(preview.len());
        let list = if more > 0 {
            format!("{} +{more}", preview.join(", "))
        } else {
            preview.join(", ")
        };
        parts.push(list);
    }
    let right_text = match &provider.usage {
        Some(usage) => used(t.lang, usage.used_pct),
        None => status.to_owned(),
    };
    let badge = value(t, right_text);
    let title = if provider.label.is_empty() {
        provider_label(&provider.id)
    } else {
        provider_label(&provider.label)
    };
    let reason = (!provider.available)
        .then_some(provider.unavailable_reason.as_deref())
        .flatten()
        .map(|reason| {
            let color = match &reason.code {
                UnavailableCode::Disabled => t.board.text_secondary,
                _ => t.board.status_yellow_text,
            };
            line(
                texts::provider_unavailable_reason(t.lang, reason),
                sans(12.5, 400.0, 17.0, 0.0),
                color,
            )
            .key(format!("provider-unavailable-reason-{}", provider.id))
            .min_w(0.0)
            .wrap()
        });
    let usage_bars = provider
        .usage
        .as_ref()
        .map(|usage| provider_usage_bars(t, &provider.id, usage, now));
    col()
        .w_full()
        .min_h(58.0)
        .py(12.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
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
                        .child(help(parts.join(" · "), t))
                        .children(reason),
                )
                .child(badge),
        )
        .children(usage_bars)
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

fn registry_row(t: &Tokens, entry: &RegistryEntry) -> El {
    let id_install = entry.id.clone();
    let id_update = entry.id.clone();
    let action = if entry.update_available.is_some() {
        Button::new(
            format!("registry-update-{}", entry.id),
            texts::REGISTRY_UPDATE.get(t.lang),
        )
        .kind(ButtonKind::Primary)
        .size(ButtonSize::Xs)
        .build(t)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.client.send(WorkspaceCommand::Providers(
                ProviderCommand::UpdateRegistryProvider {
                    id: id_update.clone(),
                },
            ));
            s.notify(texts::REGISTRY_UPDATING.get(s.lang()), tx);
        })
    } else if entry.installed {
        value(t, texts::REGISTRY_INSTALLED.get(t.lang))
    } else {
        Button::new(
            format!("registry-install-{}", entry.id),
            texts::REGISTRY_INSTALL.get(t.lang),
        )
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Xs)
        .build(t)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.client.send(WorkspaceCommand::Providers(
                ProviderCommand::InstallRegistryProvider {
                    id: id_install.clone(),
                },
            ));
            s.notify(texts::REGISTRY_INSTALLING.get(s.lang()), tx);
        })
    };
    let desc = texts::registry_description(t.lang, &entry.id, &entry.description);
    let subtitle = if entry.version.is_empty() {
        desc
    } else if desc.is_empty() {
        format!("v{}", entry.version)
    } else {
        format!("v{} · {}", entry.version, desc)
    };
    row()
        .key(format!("registry-row-{}", entry.id))
        .w_full()
        .min_h(52.0)
        .py(10.0)
        .center_y()
        .gap(14.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(line(
                    entry.name.clone(),
                    body_regular(),
                    t.board.text_primary,
                ))
                .child(help(subtitle, t)),
        )
        .child(action)
}

pub fn providers(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
    let now = s.now_ms(cx);
    let state = s.client.state();
    let tab = s.settings.providers_tab;
    let tabs = segmented_control(
        t,
        "providers-tabs",
        texts::PROVIDERS.get(t.lang),
        Some(tab.min(1)),
        vec![
            segment(
                t,
                "providers-tab-installed",
                texts::PROVIDERS_TAB_INSTALLED.get(t.lang),
                None,
                tab == 0,
            )
            .on_press(|s: &mut AppState| s.settings.providers_tab = 0),
            segment(
                t,
                "providers-tab-registry",
                texts::PROVIDER_REGISTRY.get(t.lang),
                None,
                tab == 1,
            )
            .on_press(|s: &mut AppState| s.settings.providers_tab = 1),
        ],
    );

    let body = if tab == 0 {
        let rows = deduplicated_providers(&state.providers.providers)
            .into_iter()
            .map(|provider| provider_row(t, provider, now));
        col()
            .key("settings-providers-installed")
            .gap(12.0)
            .child(list(t, rows))
            .child(help(texts::PROVIDERS_HOW.get(t.lang), t))
    } else {
        let query = s.settings.registry_query.text.trim().to_lowercase();
        let registry_rows: Vec<El> = state
            .providers
            .registry
            .iter()
            .filter(|entry| {
                query.is_empty()
                    || entry.name.to_lowercase().contains(&query)
                    || entry.id.to_lowercase().contains(&query)
                    || entry.description.to_lowercase().contains(&query)
            })
            .map(|entry| registry_row(t, entry))
            .collect();
        let auto_update = state.settings.rules.auto_update_providers;
        let registry_header = row()
            .w_full()
            .center_y()
            .justify_between()
            .gap(12.0)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(line(
                        texts::PROVIDER_REGISTRY.get(t.lang),
                        sans(15.0, 600.0, 20.0, -0.015),
                        t.board.text_primary,
                    ))
                    .child(help(texts::PROVIDER_REGISTRY_ABOUT.get(t.lang), t)),
            )
            .child(
                Button::new("registry-sync", texts::REGISTRY_SYNC.get(t.lang))
                    .kind(ButtonKind::Secondary)
                    .size(ButtonSize::Xs)
                    .leading_icon(&icons::RELOAD)
                    .build(t)
                    .on_press(|s: &mut AppState, tx: &mut Tx| {
                        s.client
                            .send(WorkspaceCommand::Providers(ProviderCommand::SyncRegistry));
                        s.notify(texts::REGISTRY_SYNCED.get(s.lang()), tx);
                    }),
            );
        let registry_controls = col()
            .w_full()
            .gap(10.0)
            .child(item(
                t,
                texts::REGISTRY_AUTO_UPDATE.get(t.lang),
                Some(texts::REGISTRY_AUTO_UPDATE_ABOUT.get(t.lang).into()),
                switch(
                    t,
                    "registry-auto-update",
                    texts::REGISTRY_AUTO_UPDATE.get(t.lang),
                    auto_update,
                )
                .on_press(|s: &mut AppState| {
                    let mut rules = s.client.state().settings.rules.clone();
                    rules.auto_update_providers = !rules.auto_update_providers;
                    drafts::send(s, Command::SetRules(rules));
                }),
            ))
            .child(search_field(
                t,
                "provider-registry-search",
                &s.settings.registry_query,
                texts::REGISTRY_SEARCH.get(t.lang),
                FieldSize::Small,
                |s: &mut AppState| &mut s.settings.registry_query,
            ));
        let registry_list = if registry_rows.is_empty() {
            help(texts::REGISTRY_EMPTY.get(t.lang), t)
        } else {
            list(t, registry_rows)
        };
        col()
            .key("settings-providers-registry")
            .gap(12.0)
            .child(registry_header)
            .child(registry_controls)
            .child(registry_list)
    };
    page(
        "settings-providers",
        head(
            t,
            texts::PROVIDERS.get(t.lang),
            texts::PROVIDERS_ABOUT.get(t.lang),
            Some(tabs),
        ),
        body,
    )
}
