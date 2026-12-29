use std::collections::HashMap;
use std::f32::consts::PI;
use std::rc::Rc;

use mh_protocol::WorkspaceState;
use rune::{
    Align, Color, Cursor, El, HasPopup, ScrollSpec, Side, TextEdit, col, el, icon, row, text,
};

use super::{
    ModelDisplay, body_medium, body_regular, canonical_provider_id, caption_1_regular,
    effort_label, effort_levels, effort_slider, icons, menu, menu_divider, menu_item,
    menu_item_flexible, menu_label, model_display, provider_icon, provider_label, radio_dot,
};
use crate::theme::Tokens;

const POPOVER_WIDTH: f32 = 360.0;
const EFFORT_TRACK_WIDTH: f32 = POPOVER_WIDTH - 26.0;
const MODEL_LIST_MAX_H: f32 = 264.0;
const COMPACT_TRIGGER_MAX_W: f32 = 360.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerStyle {
    Compact,
    Field,
}

#[derive(Clone, Copy, Debug)]
pub struct PickerLabels<'a> {
    pub trigger_title: &'a str,
    pub provider: &'a str,
    pub model: &'a str,
    pub own_model: &'a str,
    pub search_models: &'a str,
    pub clear_search: &'a str,
    pub no_matching_models: &'a str,
}

pub type PickValue<S> = Rc<dyn Fn(&mut S, String)>;
pub type PickAction<S> = Rc<dyn Fn(&mut S)>;
pub type QueryAccess<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>;

pub struct PickerSpec<'a, S: 'static> {
    pub state: &'a WorkspaceState,
    pub t: &'a Tokens,
    pub labels: PickerLabels<'a>,
    pub trigger_key: &'a str,
    pub menu_key: &'a str,
    pub search_key: &'a str,
    pub item_prefix: &'a str,
    pub style: TriggerStyle,
    pub side: Side,
    pub align: Align,
    pub open: bool,
    pub provider_id: &'a str,
    pub selected_model: &'a str,
    pub selected_effort: &'a str,
    pub query: &'a TextEdit,
    pub on_toggle: PickAction<S>,
    pub on_close: PickAction<S>,
    pub query_mut: QueryAccess<S>,
    pub on_clear_query: PickAction<S>,
    pub on_provider: PickValue<S>,
    pub on_model: PickValue<S>,
    pub on_effort: PickValue<S>,
}

pub fn provider_display_name(state: &WorkspaceState, id: &str) -> String {
    let canonical = canonical_provider_id(id);
    if let Some(found) = state
        .providers
        .providers
        .iter()
        .find(|p| canonical_provider_id(&p.id) == canonical)
        .filter(|p| !p.label.is_empty())
    {
        return provider_label(&found.label);
    }
    provider_label(canonical)
}

pub fn active_model_info(
    state: &WorkspaceState,
    provider_id: &str,
    selected_model: &str,
) -> ModelDisplay {
    let canonical = canonical_provider_id(provider_id);
    let info = state
        .providers
        .providers
        .iter()
        .find(|p| canonical_provider_id(&p.id) == canonical);
    let trimmed = selected_model.trim();
    if !trimmed.is_empty() {
        return model_display(info, trimmed);
    }
    if let Some(model) = state
        .settings
        .providers
        .iter()
        .find(|p| canonical_provider_id(&p.id) == canonical)
        .map(|p| p.default_model.trim())
        .filter(|m| !m.is_empty())
    {
        return model_display(info, model);
    }
    if let Some(model) = info
        .and_then(|p| p.models.first())
        .map(|m| m.trim())
        .filter(|m| !m.is_empty())
    {
        return model_display(info, model);
    }
    let fallback = provider_display_name(state, canonical);
    ModelDisplay {
        name: fallback.clone(),
        sub_provider: None,
        full: fallback,
    }
}

pub fn active_model_display(
    state: &WorkspaceState,
    provider_id: &str,
    selected_model: &str,
) -> String {
    active_model_info(state, provider_id, selected_model).name
}

fn matches_query(display: &str, id: &str, query: &str) -> bool {
    let hay = format!(
        "{} {}",
        display.to_ascii_lowercase(),
        id.to_ascii_lowercase()
    );
    query
        .split_whitespace()
        .all(|token| hay.contains(&token.to_ascii_lowercase()))
}

pub fn build<S: 'static>(spec: PickerSpec<'_, S>) -> El {
    let b = spec.t.board;
    let provider_id = canonical_provider_id(spec.provider_id);
    let provider_name = provider_display_name(spec.state, provider_id);
    let model_info = active_model_info(spec.state, provider_id, spec.selected_model);
    let effort_text = (!spec.selected_effort.trim().is_empty())
        .then(|| effort_label(spec.t.lang, spec.selected_effort));
    let full_label = match &effort_text {
        Some(effort) => format!("{} · {effort}", model_info.full),
        None => model_info.full.clone(),
    };
    let tooltip = if model_info.full == provider_name {
        format!("{provider_name} · {}", spec.labels.trigger_title)
    } else {
        format!("{provider_name} · {}", model_info.full)
    };
    let on_toggle = Rc::clone(&spec.on_toggle);
    let base = row()
        .key(spec.trigger_key.to_owned())
        .role("button")
        .label(format!("{}: {full_label}", spec.labels.trigger_title))
        .help(tooltip)
        .has_popup(HasPopup::Menu)
        .expanded(spec.open)
        .center_y()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, b.border_focus_ring)
        .on_press(move |s: &mut S| on_toggle(s));

    let mut trigger = match spec.style {
        TriggerStyle::Compact => {
            let mut button = base
                .h(32.0)
                .max_w(COMPACT_TRIGGER_MAX_W)
                .pl(8.0)
                .pr(4.0)
                .gap(5.0)
                .radius(12.0)
                .fill(if spec.open {
                    b.background_primary_hover
                } else {
                    Color::TRANSPARENT
                })
                .hover_fill(b.background_primary_hover)
                .child(provider_icon(spec.t, provider_id, 14.0).shrink())
                .child(
                    text(model_info.name)
                        .font(body_medium())
                        .color(b.text_secondary)
                        .min_w(0.0)
                        .truncate()
                        .a11y_hidden(),
                );
            if let Some(effort) = effort_text {
                button = button
                    .child(
                        text("·")
                            .font(body_medium())
                            .color(b.text_tertiary)
                            .shrink()
                            .a11y_hidden(),
                    )
                    .child(
                        text(effort)
                            .font(body_medium())
                            .color(b.text_secondary)
                            .shrink()
                            .a11y_hidden(),
                    );
            }
            button.child(
                icon(&icons::CHEVRON_DOWN_SMALL, 16.0)
                    .color(b.foreground_icon_secondary)
                    .rotate(if spec.open { PI } else { 0.0 })
                    .shrink()
                    .a11y_hidden(),
            )
        }
        TriggerStyle::Field => {
            let mut first_line = row().w_full().min_w(0.0).center_y().gap(4.0).child(
                text(model_info.name)
                    .font(body_regular())
                    .color(b.text_primary)
                    .min_w(0.0)
                    .truncate()
                    .a11y_hidden(),
            );
            if let Some(effort) = effort_text {
                first_line = first_line.child(
                    text(format!("· {effort}"))
                        .font(body_regular())
                        .color(b.text_secondary)
                        .shrink()
                        .a11y_hidden(),
                );
            }
            let has_sub = model_info.sub_provider.is_some();
            let mut text_stack = col().grow(1.0).min_w(0.0).gap(1.0).child(first_line);
            if let Some(sub) = model_info.sub_provider {
                text_stack = text_stack.child(
                    text(sub)
                        .font(caption_1_regular())
                        .color(b.text_secondary)
                        .truncate()
                        .a11y_hidden(),
                );
            }
            base.w_full()
                .min_h(32.0)
                .py(if has_sub { 5.0 } else { 0.0 })
                .pl(10.0)
                .pr(6.0)
                .gap(4.0)
                .justify_between()
                .radius(10.0)
                .fill(b.background_tertiary_default)
                .border(
                    1.0,
                    if spec.open {
                        b.border_button_active
                    } else {
                        Color::TRANSPARENT
                    },
                )
                .hover_border(b.border_button_hover)
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .center_y()
                        .gap(6.0)
                        .child(provider_icon(spec.t, provider_id, 14.0).shrink())
                        .child(text_stack),
                )
                .child(
                    icon(&icons::CHEVRON_DOWN_SMALL, 16.0)
                        .color(b.foreground_icon_secondary)
                        .rotate(if spec.open { PI } else { 0.0 })
                        .shrink()
                        .a11y_hidden(),
                )
        }
    };

    if spec.open {
        trigger = trigger.portal(super::POPOVERS, popover_menu(spec, provider_id));
    }
    trigger
}

fn popover_menu<S: 'static>(spec: PickerSpec<'_, S>, current_provider: &str) -> El {
    let t = spec.t;
    let b = t.board;
    let state = spec.state;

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

    let mut panel = menu(t, spec.menu_key, spec.labels.trigger_title)
        .w(POPOVER_WIDTH)
        .radius(14.0)
        .padding(4.0)
        .gap(4.0)
        .child(menu_label(t, spec.labels.provider));

    let mut provider_list = col().w_full().gap(2.0);
    for id in ids {
        let label = provider_display_name(state, &id);
        let selected = id == current_provider;
        let chosen = id.clone();
        let on_provider = Rc::clone(&spec.on_provider);
        provider_list = provider_list.child(
            menu_item(
                t,
                format!("{}-provider-{id}", spec.item_prefix),
                label.clone(),
                selected,
            )
            .role("menuitemradio")
            .justify_between()
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .center_y()
                    .gap(8.0)
                    .child(provider_icon(t, &id, 14.0).shrink())
                    .child(
                        text(label)
                            .font(body_medium())
                            .color(b.text_primary)
                            .truncate()
                            .a11y_hidden(),
                    ),
            )
            .child(radio_dot(t, selected))
            .on_press(move |s: &mut S| on_provider(s, chosen.clone())),
        );
    }
    panel = panel.child(provider_list);

    let info = state
        .providers
        .providers
        .iter()
        .find(|p| canonical_provider_id(&p.id) == current_provider);
    let config = state
        .settings
        .providers
        .iter()
        .find(|p| canonical_provider_id(&p.id) == current_provider);

    if let Some(models) = info.map(|p| &p.models).filter(|m| !m.is_empty()) {
        let chosen_model = spec.selected_model.trim();
        let chosen_base = super::strip_effort_suffix(chosen_model);
        let query = spec.query.text.trim();
        let query_mut = Rc::clone(&spec.query_mut);
        let search_input = super::input(
            t,
            spec.query,
            body_regular(),
            spec.labels.search_models,
            spec.labels.search_models,
        )
        .key(spec.search_key.to_owned())
        .w_full()
        .on_edit(move |s: &mut S| query_mut(s));
        let mut search_bar = row()
            .w_full()
            .h(32.0)
            .px(8.0)
            .gap(6.0)
            .center_y()
            .radius(8.0)
            .fill(b.background_primary_default)
            .border(1.0, b.border_button_default)
            .child(
                icon(&icons::SEARCH, 15.0)
                    .color(b.foreground_icon_tertiary)
                    .a11y_hidden(),
            )
            .child(el().grow(1.0).min_w(0.0).child(search_input));
        if !query.is_empty() {
            let on_clear = Rc::clone(&spec.on_clear_query);
            search_bar = search_bar.child(
                el().key(format!("{}-clear", spec.search_key))
                    .role("button")
                    .label(spec.labels.clear_search)
                    .size(20.0, 20.0)
                    .radius(6.0)
                    .center()
                    .cursor(Cursor::Pointer)
                    .hover_fill(b.background_primary_hover)
                    .child(
                        icon(&icons::CLOSE, 14.0)
                            .color(b.foreground_icon_tertiary)
                            .a11y_hidden(),
                    )
                    .on_press(move |s: &mut S| on_clear(s)),
            );
        }

        panel = panel
            .child(menu_divider(t))
            .child(menu_label(t, spec.labels.model))
            .child(el().w_full().px(4.0).pb(2.0).child(search_bar));

        let mut model_list = col()
            .w_full()
            .max_h(MODEL_LIST_MAX_H)
            .gap(2.0)
            .scroll(ScrollSpec::default());
        let mut shown_count = 0usize;

        let default_label = spec.labels.own_model.to_owned();
        if query.is_empty() || matches_query(&default_label, "", query) {
            shown_count += 1;
            let selected = chosen_model.is_empty();
            let on_model = Rc::clone(&spec.on_model);
            model_list = model_list.child(
                menu_item(
                    t,
                    format!("{}-model-default", spec.item_prefix),
                    default_label.clone(),
                    selected,
                )
                .role("menuitemradio")
                .justify_between()
                .child(
                    text(default_label)
                        .font(body_medium())
                        .color(b.text_primary)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate()
                        .a11y_hidden(),
                )
                .child(radio_dot(t, selected))
                .on_press(move |s: &mut S| on_model(s, String::new())),
            );
        }

        fn tail_of(raw: &str) -> &str {
            raw.rsplit('/')
                .find(|segment| !segment.is_empty())
                .unwrap_or(raw)
        }
        let resolved: Vec<(&String, ModelDisplay)> = models
            .iter()
            .map(|model| (model, model_display(info, model)))
            .collect();
        let mut label_counts: HashMap<(String, Option<String>), usize> = HashMap::new();
        let mut tail_counts: HashMap<(String, Option<String>, String), usize> = HashMap::new();
        for (model, parts) in &resolved {
            let name_key = parts.name.to_ascii_lowercase();
            let sub_key = parts
                .sub_provider
                .as_ref()
                .map(|sub| sub.to_ascii_lowercase());
            *label_counts
                .entry((name_key.clone(), sub_key.clone()))
                .or_insert(0) += 1;
            *tail_counts
                .entry((name_key, sub_key, tail_of(model).to_ascii_lowercase()))
                .or_insert(0) += 1;
        }

        for (model, parts) in resolved {
            if !query.is_empty() && !matches_query(&parts.full, model, query) {
                continue;
            }
            shown_count += 1;
            let selected = chosen_model == model || chosen_base == model;
            let chosen = model.clone();
            let on_model = Rc::clone(&spec.on_model);
            let name_key = parts.name.to_ascii_lowercase();
            let sub_key = parts
                .sub_provider
                .as_ref()
                .map(|sub| sub.to_ascii_lowercase());
            let collides = label_counts
                .get(&(name_key.clone(), sub_key.clone()))
                .copied()
                .unwrap_or(0)
                > 1;
            let tail = tail_of(model);
            let tail_collides = tail_counts
                .get(&(name_key, sub_key, tail.to_ascii_lowercase()))
                .copied()
                .unwrap_or(0)
                > 1;
            let disambiguator = if tail_collides { model.as_str() } else { tail };
            let caption = match (&parts.sub_provider, collides) {
                (Some(sub), true) => Some(format!("{sub} · {disambiguator}")),
                (Some(sub), false) => Some(sub.clone()),
                (None, true) => Some(model.clone()),
                (None, false) => None,
            };
            let full_a11y = if collides {
                format!("{} ({disambiguator})", parts.full)
            } else {
                parts.full.clone()
            };
            let mut label_col = col().grow(1.0).min_w(0.0).gap(2.0).child(
                text(parts.name)
                    .font(body_medium())
                    .color(b.text_primary)
                    .wrap()
                    .max_lines(2)
                    .a11y_hidden(),
            );
            if let Some(sub) = caption {
                label_col = label_col.child(
                    text(sub)
                        .font(caption_1_regular())
                        .color(b.text_secondary)
                        .truncate()
                        .a11y_hidden(),
                );
            }
            model_list = model_list.child(
                menu_item_flexible(
                    t,
                    format!(
                        "{}-model-{}",
                        spec.item_prefix,
                        model.replace(['/', '\\'], "-")
                    ),
                    full_a11y.clone(),
                    selected,
                )
                .role("menuitemradio")
                .help(full_a11y)
                .justify_between()
                .child(label_col)
                .child(radio_dot(t, selected))
                .on_press(move |s: &mut S| on_model(s, chosen.clone())),
            );
        }
        if shown_count == 0 {
            model_list = model_list.child(
                el().px(8.0).py(6.0).child(
                    text(spec.labels.no_matching_models)
                        .font(body_medium())
                        .color(b.text_tertiary),
                ),
            );
        }
        panel = panel.child(model_list);
    }

    let reported_efforts = info.map(|p| p.efforts.as_slice()).unwrap_or(&[]);
    let levels = effort_levels(reported_efforts);
    let current_effort = if !spec.selected_effort.trim().is_empty() {
        spec.selected_effort.trim()
    } else {
        config
            .map(|c| c.default_effort.as_str())
            .filter(|e| !e.is_empty())
            .unwrap_or("high")
    };
    let on_effort = Rc::clone(&spec.on_effort);
    panel = panel
        .child(menu_divider(t))
        .child(el().w_full().pt(4.0).child(effort_slider(
            t,
            &format!("{}-effort", spec.item_prefix),
            &levels,
            current_effort,
            EFFORT_TRACK_WIDTH,
            move |s: &mut S, effort: String| on_effort(s, effort),
        )));

    let on_close = Rc::clone(&spec.on_close);
    let attached = super::attach(
        panel,
        spec.trigger_key,
        spec.side,
        spec.align,
        super::POPOVER_GAP,
    );
    super::dismissable(attached, spec.trigger_key, move |s: &mut S, _| on_close(s))
}
