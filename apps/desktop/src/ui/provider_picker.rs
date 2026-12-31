use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::f32::consts::PI;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use mh_protocol::WorkspaceState;
use mh_protocol::providers::Provider;
use mh_protocol::settings::ProviderConfig;
use rune::{
    Align, Color, Cursor, El, GrowthSpec, HasPopup, ScrollSpec, Side, TextEdit, Transition, Vec2,
    col, el, icon, memo, row, text,
};

use super::{
    ModelDisplay, body_medium, body_regular, canonical_provider_id, caption_1_regular,
    effort_label, effort_slider, icons, menu, menu_divider, menu_label, model_display,
    model_effort_levels, provider_icon, provider_label, radio_dot,
};
use crate::theme::{Board, Tokens};

const POPOVER_WIDTH: f32 = 360.0;
const EFFORT_TRACK_WIDTH: f32 = POPOVER_WIDTH - 26.0;
const MODEL_LIST_MAX_H: f32 = 264.0;
const EST_MODEL_ROW_H: f32 = 44.0;
const COMPACT_TRIGGER_MAX_W: f32 = 360.0;
const CATALOG_CACHE_CAP: usize = 8;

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

struct PreparedModel {
    raw_id: String,
    key_suffix: String,
    name: String,
    caption: Option<String>,
    full_a11y: String,
    search_hay: String,
    row_hash_base: u64,
}

struct PreparedCatalog {
    provider_id: String,
    models_snapshot: Vec<String>,
    model_names_snapshot: BTreeMap<String, String>,
    fingerprint: u64,
    entries: Vec<PreparedModel>,
}

thread_local! {
    static CATALOG_CACHE: RefCell<Vec<Rc<PreparedCatalog>>> = const { RefCell::new(Vec::new()) };
    #[cfg(test)]
    static CATALOG_BUILDS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_catalog_build_count() {
    CATALOG_BUILDS.with(|c| c.set(0));
}

#[cfg(test)]
pub(crate) fn catalog_build_count() -> u64 {
    CATALOG_BUILDS.with(std::cell::Cell::get)
}

fn tail_of(raw: &str) -> &str {
    raw.rsplit('/')
        .find(|segment| !segment.is_empty())
        .unwrap_or(raw)
}

fn hash_of(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn build_prepared_catalog(info: &Provider) -> Rc<PreparedCatalog> {
    #[cfg(test)]
    CATALOG_BUILDS.with(|c| c.set(c.get() + 1));

    let count = info.models.len();
    struct ResolvedItem<'a> {
        model: &'a str,
        parts: ModelDisplay,
        name_lower: String,
        sub_lower: Option<String>,
        tail_lower: String,
    }

    let mut seen_raw: std::collections::HashSet<&str> =
        std::collections::HashSet::with_capacity(count);
    let mut unique_models: Vec<&str> = Vec::with_capacity(count);
    for model in &info.models {
        if seen_raw.insert(model.as_str()) {
            unique_models.push(model.as_str());
        }
    }

    let unique_count = unique_models.len();
    let mut resolved = Vec::with_capacity(unique_count);
    let mut label_counts: HashMap<(String, Option<String>), usize> =
        HashMap::with_capacity(unique_count);
    let mut tail_counts: HashMap<(String, Option<String>, String), usize> =
        HashMap::with_capacity(unique_count);

    for model in unique_models {
        let parts = model_display(Some(info), model);
        let name_lower = parts.name.to_ascii_lowercase();
        let sub_lower = parts
            .sub_provider
            .as_ref()
            .map(|sub| sub.to_ascii_lowercase());
        let tail_lower = tail_of(model).to_ascii_lowercase();
        *label_counts
            .entry((name_lower.clone(), sub_lower.clone()))
            .or_insert(0) += 1;
        *tail_counts
            .entry((name_lower.clone(), sub_lower.clone(), tail_lower.clone()))
            .or_insert(0) += 1;
        resolved.push(ResolvedItem {
            model,
            parts,
            name_lower,
            sub_lower,
            tail_lower,
        });
    }

    let mut entries = Vec::with_capacity(unique_count);
    let mut used_suffixes: std::collections::HashSet<String> =
        std::collections::HashSet::with_capacity(unique_count + 1);
    used_suffixes.insert("default".to_owned());
    let mut fp_hasher = DefaultHasher::new();
    info.id.hash(&mut fp_hasher);
    unique_count.hash(&mut fp_hasher);

    for item in resolved {
        let label_key = (item.name_lower, item.sub_lower);
        let collides = label_counts.get(&label_key).copied().unwrap_or(0) > 1;
        let tail = tail_of(item.model);
        let tail_collides = collides
            && tail_counts
                .get(&(label_key.0, label_key.1, item.tail_lower))
                .copied()
                .unwrap_or(0)
                > 1;
        let disambiguator = if tail_collides { item.model } else { tail };
        let caption = match (&item.parts.sub_provider, collides) {
            (Some(sub), true) => Some(format!("{sub} · {disambiguator}")),
            (Some(sub), false) => Some(sub.clone()),
            (None, true) => Some(item.model.to_owned()),
            (None, false) => None,
        };
        let full_a11y = if collides {
            format!("{} ({disambiguator})", item.parts.full)
        } else {
            item.parts.full.clone()
        };
        let mut search_hay = String::with_capacity(item.parts.full.len() + 1 + item.model.len());
        search_hay.push_str(&item.parts.full.to_ascii_lowercase());
        search_hay.push(' ');
        search_hay.push_str(&item.model.to_ascii_lowercase());

        let base_suffix = item.model.replace(['/', '\\'], "-");
        let key_suffix = if used_suffixes.insert(base_suffix.clone()) {
            base_suffix
        } else {
            let unique = format!("{base_suffix}-{:08x}", hash_of(item.model) as u32);
            used_suffixes.insert(unique.clone());
            unique
        };
        let row_hash_base = hash_of((&item.model, &item.parts.name, &caption, &full_a11y));
        row_hash_base.hash(&mut fp_hasher);

        entries.push(PreparedModel {
            raw_id: item.model.to_owned(),
            key_suffix,
            name: item.parts.name,
            caption,
            full_a11y,
            search_hay,
            row_hash_base,
        });
    }

    Rc::new(PreparedCatalog {
        provider_id: info.id.clone(),
        models_snapshot: info.models.clone(),
        model_names_snapshot: info.model_names.clone(),
        fingerprint: fp_hasher.finish(),
        entries,
    })
}

fn prepared_catalog(info: &Provider) -> Rc<PreparedCatalog> {
    CATALOG_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(pos) = cache.iter().position(|entry| {
            entry.provider_id == info.id
                && entry.models_snapshot.len() == info.models.len()
                && entry.model_names_snapshot.len() == info.model_names.len()
                && entry.models_snapshot == info.models
                && entry.model_names_snapshot == info.model_names
        }) {
            let hit = cache.remove(pos);
            cache.push(Rc::clone(&hit));
            return hit;
        }
        let built = build_prepared_catalog(info);
        if cache.len() >= CATALOG_CACHE_CAP {
            cache.remove(0);
        }
        cache.push(Rc::clone(&built));
        built
    })
}

fn emit_prefixed_key(prefix: &str, mid: &str, suffix: &str, emit: &mut dyn FnMut(&str)) {
    let total = prefix.len() + mid.len() + suffix.len();
    if total <= 160 {
        let mut buf = [0u8; 160];
        let mut off = 0;
        buf[off..off + prefix.len()].copy_from_slice(prefix.as_bytes());
        off += prefix.len();
        buf[off..off + mid.len()].copy_from_slice(mid.as_bytes());
        off += mid.len();
        buf[off..off + suffix.len()].copy_from_slice(suffix.as_bytes());
        if let Ok(key) = std::str::from_utf8(&buf[..total]) {
            emit(key);
            return;
        }
    }
    emit(&format!("{prefix}{mid}{suffix}"));
}

fn picker_row_base(b: &'static Board, key: String, label: String, active: bool) -> El {
    let lit = b.dropdown_item_hover_background;
    row()
        .key(key)
        .role("menuitemradio")
        .label(label)
        .checked(active)
        .w_full()
        .px(8.0)
        .gap(8.0)
        .center_y()
        .justify_between()
        .radius(10.0)
        .fill(if active { lit } else { Color::TRANSPARENT })
        .hover_fill(lit)
        .press_fill(lit)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_selected(active)
        .focus_ring(2.0, -2.0, b.border_focus_ring)
        .press_on_return()
}

fn picker_appear(side: Side, align: Align) -> Transition {
    let along = match align {
        Align::Start => 0.0,
        Align::Center => 0.5,
        Align::End => 1.0,
    };
    let origin = match side {
        Side::Top => Vec2::new(along, 1.0),
        Side::Bottom => Vec2::new(along, 0.0),
        Side::Left => Vec2::new(1.0, along),
        Side::Right => Vec2::new(0.0, along),
    };
    Transition::scale_anchor(0.95, origin)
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

fn query_tokens(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(|tok| tok.to_ascii_lowercase())
        .collect()
}

fn matches_tokens(hay_lower: &str, tokens: &[String]) -> bool {
    tokens
        .iter()
        .all(|token| hay_lower.contains(token.as_str()))
}

pub fn build<S: 'static>(spec: PickerSpec<'_, S>) -> El {
    let b = spec.t.board;
    let state = spec.state;
    let provider_id = canonical_provider_id(spec.provider_id);
    let provider_name = provider_display_name(state, provider_id);
    let model_info = active_model_info(state, provider_id, spec.selected_model);
    let info = state
        .providers
        .providers
        .iter()
        .find(|p| canonical_provider_id(&p.id) == provider_id);
    let config = state
        .settings
        .providers
        .iter()
        .find(|p| canonical_provider_id(&p.id) == provider_id);
    let effective_model = if !spec.selected_model.trim().is_empty() {
        spec.selected_model.trim()
    } else {
        config.map(|c| c.default_model.trim()).unwrap_or("")
    };
    let levels = model_effort_levels(info, effective_model);
    let selected_effort = spec.selected_effort.trim();
    let displayed_effort = if levels.is_empty() || selected_effort.is_empty() {
        ""
    } else {
        levels
            .iter()
            .find(|level| level.eq_ignore_ascii_case(selected_effort))
            .map(String::as_str)
            .unwrap_or("")
    };
    let effort_text =
        (!displayed_effort.is_empty()).then(|| effort_label(spec.t.lang, displayed_effort));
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
        trigger = trigger.portal(
            super::POPOVERS,
            popover_menu(spec, provider_id, info, config, &levels),
        );
    }
    trigger
}

fn popover_menu<S: 'static>(
    spec: PickerSpec<'_, S>,
    current_provider: &str,
    info: Option<&Provider>,
    config: Option<&ProviderConfig>,
    levels: &[String],
) -> El {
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
            picker_row_base(
                b,
                format!("{}-provider-{id}", spec.item_prefix),
                label.clone(),
                selected,
            )
            .h(32.0)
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

    if let Some(provider_info) = info.filter(|p| !p.models.is_empty()) {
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

        let catalog = prepared_catalog(provider_info);
        let tokens = query_tokens(query);
        let default_label: Rc<str> = spec.labels.own_model.into();
        let default_lower = default_label.to_ascii_lowercase();
        let show_default = tokens.is_empty() || matches_tokens(&default_lower, &tokens);

        let mut filtered: Vec<Option<usize>> =
            Vec::with_capacity(catalog.entries.len() + usize::from(show_default));
        if show_default {
            filtered.push(None);
        }
        if tokens.is_empty() {
            filtered.extend((0..catalog.entries.len()).map(Some));
        } else {
            for (idx, entry) in catalog.entries.iter().enumerate() {
                if matches_tokens(&entry.search_hay, &tokens) {
                    filtered.push(Some(idx));
                }
            }
        }

        let scroll_box = col()
            .key(format!("{}-model-scroll", spec.item_prefix))
            .w_full()
            .shrink()
            .min_h(0.0)
            .max_h(MODEL_LIST_MAX_H)
            .scroll(ScrollSpec::default());

        if filtered.is_empty() {
            panel = panel.child(
                scroll_box.child(
                    el().px(8.0).py(6.0).child(
                        text(spec.labels.no_matching_models)
                            .font(body_medium())
                            .color(b.text_tertiary),
                    ),
                ),
            );
        } else {
            let total_rows = filtered.len();
            let filtered = Rc::new(filtered);
            let t_copy = *t;
            let board_id = b as *const Board as usize;
            let zoom_pct = t.font_zoom_pct;
            let zoom_scale = crate::zoom::scale_for_pct(zoom_pct);
            let context_hash = hash_of((board_id, t.lang.code(), zoom_pct, current_provider));
            let list_version = (
                catalog.fingerprint,
                hash_of(query),
                hash_of(chosen_model),
                context_hash,
                total_rows,
            );

            let prefix_for_key: Rc<str> = spec.item_prefix.into();
            let prefix_for_build = Rc::clone(&prefix_for_key);
            let filtered_for_key = Rc::clone(&filtered);
            let filtered_for_build = Rc::clone(&filtered);
            let catalog_for_key = Rc::clone(&catalog);
            let catalog_for_build = Rc::clone(&catalog);
            let chosen_model_rc: Rc<str> = chosen_model.into();
            let chosen_base_rc: Rc<str> = chosen_base.into();
            let on_model = Rc::clone(&spec.on_model);

            let virtual_list = col()
                .key(format!("{}-model-list", spec.item_prefix))
                .w_full()
                .gap(2.0)
                .growth(GrowthSpec::default())
                .virtual_rows_version(list_version)
                .virtual_overscan(0.5, 0.25)
                .virtual_rows_key_with(
                    total_rows,
                    EST_MODEL_ROW_H * zoom_scale,
                    move |_s: &S, index, emit| match filtered_for_key.get(index) {
                        Some(None) => {
                            emit_prefixed_key(&prefix_for_key, "-model-", "default", emit);
                        }
                        Some(Some(entry_idx)) => {
                            let suffix = &catalog_for_key.entries[*entry_idx].key_suffix;
                            emit_prefixed_key(&prefix_for_key, "-model-", suffix, emit);
                        }
                        None => emit(""),
                    },
                    move |_s: &S, index| {
                        super::with_font_scale(zoom_scale, || match filtered_for_build.get(index) {
                            Some(None) => {
                                let selected = chosen_model_rc.is_empty();
                                let row_key = format!("{prefix_for_build}-model-default");
                                let content_key = format!("{row_key}-content");
                                let row_hash =
                                    hash_of((context_hash, "default", &*default_label, selected));
                                let label = Rc::clone(&default_label);
                                let on_model = Rc::clone(&on_model);
                                let content = memo(content_key, row_hash, move || {
                                    row()
                                        .w_full()
                                        .center_y()
                                        .justify_between()
                                        .gap(8.0)
                                        .child(
                                            text(label.to_string())
                                                .font(body_medium())
                                                .color(b.text_primary)
                                                .grow(1.0)
                                                .min_w(0.0)
                                                .truncate()
                                                .a11y_hidden(),
                                        )
                                        .child(radio_dot(&t_copy, selected))
                                });
                                picker_row_base(b, row_key, default_label.to_string(), selected)
                                    .min_h(32.0)
                                    .py(4.0)
                                    .child(content)
                                    .on_press(move |s: &mut S| on_model(s, String::new()))
                            }
                            Some(Some(entry_idx)) => {
                                let entry = &catalog_for_build.entries[*entry_idx];
                                let selected = entry.raw_id.as_str() == &*chosen_model_rc
                                    || entry.raw_id.as_str() == &*chosen_base_rc;
                                let row_key =
                                    format!("{prefix_for_build}-model-{}", entry.key_suffix);
                                let content_key = format!("{row_key}-content");
                                let row_hash =
                                    hash_of((context_hash, entry.row_hash_base, selected));
                                let on_model = Rc::clone(&on_model);
                                let chosen = entry.raw_id.clone();
                                let name = entry.name.clone();
                                let caption = entry.caption.clone();
                                let full_a11y = entry.full_a11y.clone();
                                let content = memo(content_key, row_hash, move || {
                                    let mut label_col = col().grow(1.0).min_w(0.0).gap(2.0).child(
                                        text(name)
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
                                    row()
                                        .w_full()
                                        .center_y()
                                        .justify_between()
                                        .gap(8.0)
                                        .child(label_col)
                                        .child(radio_dot(&t_copy, selected))
                                });
                                picker_row_base(b, row_key, full_a11y.clone(), selected)
                                    .min_h(32.0)
                                    .py(6.0)
                                    .help(full_a11y)
                                    .child(content)
                                    .on_press(move |s: &mut S| on_model(s, chosen.clone()))
                            }
                            None => el(),
                        })
                    },
                );

            panel = panel.child(scroll_box.child(virtual_list));
        }
    }

    if !levels.is_empty() {
        let selected_trimmed = spec.selected_effort.trim();
        let default_trimmed = config.map(|c| c.default_effort.trim()).unwrap_or("");
        let current_effort = levels
            .iter()
            .find(|level| level.eq_ignore_ascii_case(selected_trimmed))
            .or_else(|| {
                (!default_trimmed.is_empty()).then(|| {
                    levels
                        .iter()
                        .find(|level| level.eq_ignore_ascii_case(default_trimmed))
                })?
            })
            .or_else(|| {
                levels
                    .iter()
                    .find(|level| level.eq_ignore_ascii_case("high"))
            })
            .map(String::as_str)
            .unwrap_or_else(|| levels[levels.len().saturating_sub(1) / 2].as_str());
        let on_effort = Rc::clone(&spec.on_effort);
        panel = panel
            .child(menu_divider(t))
            .child(el().w_full().pt(4.0).child(effort_slider(
                t,
                &format!("{}-effort", spec.item_prefix),
                levels,
                current_effort,
                EFFORT_TRACK_WIDTH,
                move |s: &mut S, effort: String| on_effort(s, effort),
            )));
    }

    let on_close = Rc::clone(&spec.on_close);
    let attached = super::attach(
        panel,
        spec.trigger_key,
        spec.side,
        spec.align,
        super::POPOVER_GAP,
    )
    .transition(picker_appear(spec.side, spec.align));
    super::dismissable(attached, spec.trigger_key, move |s: &mut S, _| on_close(s))
}
