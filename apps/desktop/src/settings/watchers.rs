use std::rc::Rc;

use mh_i18n::Lang;
use mh_protocol::Command as WorkspaceCommand;
use mh_protocol::connectors::{
    Command, SLACK_EVENT_CHANNEL_MESSAGES, SLACK_EVENT_DM, SLACK_EVENT_MENTION, Secret, Watcher,
    WatcherConfig, WatcherRouting, WatcherSource, WatcherStatus,
};
use rune::{Align, Color, Cursor, El, GridTrack, Side, TextEdit, Tx, col, el, icon, row, text};

use super::brands;
use super::parts::{field, help, line, primary, secondary};
use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::provider_picker::{self, PickerLabels, PickerSpec, TriggerStyle};
use crate::ui::{
    self, Button, ButtonKind, ButtonSize, Select, body_2_medium, body_2_regular, body_medium,
    body_regular, icons, switch, text_area, text_field,
};

const DEBOUNCE_OPTIONS: [u64; 6] = [5, 15, 30, 45, 60, 120];
const POLL_OPTIONS: [u64; 6] = [0, 15, 30, 60, 120, 300];

#[derive(Default)]
pub struct WatchersUiState {
    pub expanded: Option<String>,
    pub adding: bool,
    pub draft_name: TextEdit,
    pub draft_connector: TextEdit,
    pub draft_filter: TextEdit,
    pub draft_events: Vec<String>,
    pub draft_webhook_events: TextEdit,
    pub draft_channels: TextEdit,
    pub draft_target: TextEdit,
    pub draft_instructions: TextEdit,
    pub draft_secret: TextEdit,
    pub draft_source: WatcherSource,
    pub draft_debounce: u64,
    pub draft_poll_secs: u64,
    pub draft_provider: String,
    pub draft_model: String,
    pub draft_effort: String,
    pub draft_routing: WatcherRouting,
    pub draft_update_active_agents: bool,
    pub open_select: Option<String>,
}

impl WatchersUiState {
    pub fn close_popovers(&mut self) {
        self.open_select = None;
    }

    pub fn load_from(&mut self, w: &Watcher) {
        self.adding = false;
        self.expanded = Some(w.id.clone());
        self.draft_name = TextEdit::new(w.name.clone());
        self.draft_connector = TextEdit::new(w.connector.clone());
        self.draft_filter = TextEdit::new(w.filter.clone());
        if w.source == WatcherSource::Slack {
            if w.events.is_empty() {
                let mut defaults = vec![SLACK_EVENT_DM.to_owned(), SLACK_EVENT_MENTION.to_owned()];
                if !w.channels.is_empty() || filter_has_channel_selector(&w.filter) {
                    defaults.push(SLACK_EVENT_CHANNEL_MESSAGES.to_owned());
                }
                self.draft_events = defaults;
            } else {
                self.draft_events = w.events.clone();
            }
            self.draft_channels = TextEdit::new(w.channels.join(", "));
            self.draft_webhook_events = TextEdit::default();
        } else if w.source == WatcherSource::Webhook {
            self.draft_events = Vec::new();
            self.draft_channels = TextEdit::default();
            self.draft_webhook_events = TextEdit::new(w.events.join(", "));
        } else {
            self.draft_events = w.events.clone();
            self.draft_channels = TextEdit::default();
            self.draft_webhook_events = TextEdit::default();
        }
        self.draft_target = TextEdit::new(w.target_project.clone().unwrap_or_default());
        self.draft_instructions = TextEdit::new(w.instructions.clone());
        self.draft_secret = TextEdit::default();
        self.draft_source = w.source;
        self.draft_debounce = if w.debounce_secs == 0 {
            30
        } else {
            w.debounce_secs
        };
        self.draft_poll_secs = w.poll_secs;
        self.draft_provider = w.provider.clone();
        self.draft_model = w.model.clone();
        self.draft_effort = w.effort.clone();
        self.draft_routing = w.routing;
        self.draft_update_active_agents = w.update_active_agents;
        self.open_select = None;
    }

    pub fn start_new(&mut self, default_provider: &str, default_model: &str, default_effort: &str) {
        self.adding = true;
        self.expanded = None;
        self.draft_name = TextEdit::default();
        self.draft_connector = TextEdit::default();
        self.draft_filter = TextEdit::default();
        self.draft_events = Vec::new();
        self.draft_webhook_events = TextEdit::default();
        self.draft_channels = TextEdit::default();
        self.draft_target = TextEdit::default();
        self.draft_instructions = TextEdit::default();
        self.draft_secret = TextEdit::default();
        self.draft_source = WatcherSource::Webhook;
        self.draft_debounce = 30;
        self.draft_poll_secs = 30;
        self.draft_provider = if default_provider.is_empty() {
            "anthropic".into()
        } else {
            default_provider.into()
        };
        self.draft_model = default_model.into();
        self.draft_effort = if default_effort.is_empty() {
            "low".into()
        } else {
            default_effort.into()
        };
        self.draft_routing = WatcherRouting::NotifyChiefIfActionable;
        self.draft_update_active_agents = true;
        self.open_select = None;
    }

    pub fn toggle_select(&mut self, key: &str) {
        if self.open_select.as_deref() == Some(key) {
            self.open_select = None;
        } else {
            self.open_select = Some(key.to_owned());
        }
    }

    pub fn set_source(&mut self, next: WatcherSource) {
        if self.draft_source == next {
            return;
        }
        self.draft_source = next;
        self.draft_events = if next == WatcherSource::Slack {
            vec![SLACK_EVENT_DM.to_owned(), SLACK_EVENT_MENTION.to_owned()]
        } else {
            Vec::new()
        };
        self.draft_webhook_events = TextEdit::default();
        self.draft_channels = TextEdit::default();
    }

    pub fn toggle_event(&mut self, event: &str) {
        if let Some(pos) = self.draft_events.iter().position(|e| e == event) {
            self.draft_events.remove(pos);
        } else {
            self.draft_events.push(event.to_owned());
        }
    }
}

pub fn expand(s: &mut AppState, id: &str) {
    if let Some(w) = s
        .client
        .state()
        .connectors
        .watchers
        .iter()
        .find(|w| w.id == id)
        .cloned()
    {
        s.settings.watchers.load_from(&w);
    }
}

pub fn body(s: &AppState, t: &Tokens) -> El {
    let watchers = &s.client.state().connectors.watchers;
    let b = t.board;
    let top_row = row()
        .w_full()
        .center_y()
        .justify_between()
        .gap(16.0)
        .child(help(texts::WATCHERS_ABOUT.get(t.lang), t).grow(1.0))
        .child(
            primary(t, "watcher-add", texts::NEW_WATCHER.get(t.lang)).on_press(
                |s: &mut AppState| {
                    let settings = &s.client.state().settings;
                    let provider = ui::canonical_provider_id(&settings.chief.provider).to_owned();
                    let model = settings
                        .providers
                        .iter()
                        .find(|p| ui::canonical_provider_id(&p.id) == provider)
                        .map(|p| p.default_model.clone())
                        .unwrap_or_default();
                    s.settings.watchers.start_new(&provider, &model, "low");
                },
            ),
        );

    let mut content = col().w_full().gap(12.0).child(top_row);
    if s.settings.watchers.adding {
        content = content.child(new_watcher_form(s, t));
    }
    if watchers.is_empty() && !s.settings.watchers.adding {
        return content.child(
            el().w_full()
                .py(32.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], b.separator_border)
                .child(help(texts::WATCHER_EMPTY.get(t.lang), t)),
        );
    }

    let mut list = col().w_full();
    for (idx, w) in watchers.iter().enumerate() {
        let top = if idx > 0 || s.settings.watchers.adding {
            1.0
        } else {
            0.0
        };
        let is_expanded = s.settings.watchers.expanded.as_deref() == Some(w.id.as_str());
        list = list.child(watcher_row(s, t, w, is_expanded, top));
    }
    content.child(list)
}

fn source_icon(t: &Tokens, source: WatcherSource) -> El {
    let b = t.board;
    let tile = el()
        .size(30.0, 30.0)
        .center()
        .radius(8.0)
        .fill(t.search_bg)
        .a11y_hidden();
    match source {
        WatcherSource::Sentry => tile.child(icon(&icons::BOLT, 15.0).color(b.text_secondary)),
        WatcherSource::Webhook => tile.child(icon(&icons::GLOBE, 15.0).color(b.text_secondary)),
        WatcherSource::Github => brands::tile(t, "github"),
        WatcherSource::Slack => brands::tile(t, "slack"),
    }
}

fn source_label(lang: Lang, source: WatcherSource) -> &'static str {
    match source {
        WatcherSource::Webhook => texts::WATCHER_SOURCE_WEBHOOK.get(lang),
        WatcherSource::Github => texts::WATCHER_SOURCE_GITHUB.get(lang),
        WatcherSource::Sentry => texts::WATCHER_SOURCE_SENTRY.get(lang),
        WatcherSource::Slack => texts::WATCHER_SOURCE_SLACK.get(lang),
    }
}

fn routing_label(lang: Lang, routing: WatcherRouting) -> &'static str {
    match routing {
        WatcherRouting::NotifyChiefIfActionable => texts::WATCHER_ROUTE_IF_ACTIONABLE.get(lang),
        WatcherRouting::AlwaysNotifyChief => texts::WATCHER_ROUTE_ALWAYS.get(lang),
        WatcherRouting::DispatchToProject => texts::WATCHER_ROUTE_DISPATCH.get(lang),
        WatcherRouting::NotifyBot => texts::WATCHER_ROUTE_BOT.get(lang),
    }
}

fn status_meta(s: &AppState, t: &Tokens, w: &Watcher) -> (Color, String) {
    let b = t.board;
    if !w.enabled {
        return (b.text_tertiary, texts::WATCHER_PAUSED.get(t.lang).into());
    }
    match w.status {
        WatcherStatus::Idle => (t.green, texts::WATCHER_ACTIVE.get(t.lang).into()),
        WatcherStatus::Debouncing => {
            let label = format!(
                "{} · {}",
                texts::WATCHER_DEBOUNCING.get(t.lang),
                texts::watcher_grouped(t.lang, w.grouped_events)
            );
            (t.amber, label)
        }
        WatcherStatus::Evaluating => (t.blue, texts::WATCHER_EVALUATING.get(t.lang).into()),
        WatcherStatus::Dismissed => {
            let mut label = texts::WATCHER_DISMISSED.get(t.lang).to_owned();
            if let Some(reason) = w.last_summary.as_deref().filter(|s| !s.is_empty()) {
                label.push_str(&format!(" · {reason}"));
            }
            (b.text_tertiary, label)
        }
        WatcherStatus::Escalated => {
            if let Some(agent_id) = w.routed_agent.as_deref().filter(|id| !id.is_empty()) {
                let agent_label = s
                    .client
                    .state()
                    .agents
                    .agents
                    .iter()
                    .find(|a| a.id == agent_id)
                    .map(|a| a.name.as_str())
                    .unwrap_or(agent_id);
                return (
                    t.green,
                    format!(
                        "{} · {agent_label}",
                        texts::WATCHER_UPDATED_AGENT.get(t.lang)
                    ),
                );
            }
            let mut label = texts::WATCHER_ESCALATED.get(t.lang).to_owned();
            if let Some(dest) = w.escalated_to.as_deref().filter(|s| !s.is_empty()) {
                label.push_str(&format!(" · #{dest}"));
            }
            (t.green, label)
        }
        WatcherStatus::Error => {
            let mut label = texts::WATCHER_ERROR.get(t.lang).to_owned();
            if let Some(err) = w.last_summary.as_deref().filter(|s| !s.is_empty()) {
                label.push_str(&format!(" · {err}"));
            }
            (b.text_destructive, label)
        }
    }
}

fn update_active_agents_row(t: &Tokens, key: String, on: bool) -> El {
    let b = t.board;
    row()
        .w_full()
        .center_y()
        .justify_between()
        .gap(16.0)
        .py(4.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(line(
                    texts::WATCHER_UPDATE_ACTIVE_AGENTS.get(t.lang),
                    body_medium(),
                    b.text_primary,
                ))
                .child(help(
                    texts::WATCHER_UPDATE_ACTIVE_AGENTS_ABOUT.get(t.lang),
                    t,
                )),
        )
        .child(
            switch(
                t,
                key,
                texts::WATCHER_UPDATE_ACTIVE_AGENTS.get(t.lang).to_owned(),
                on,
            )
            .on_press(|s: &mut AppState| {
                s.settings.watchers.draft_update_active_agents =
                    !s.settings.watchers.draft_update_active_agents;
            }),
        )
}

fn watcher_row(s: &AppState, t: &Tokens, w: &Watcher, expanded: bool, top_border: f32) -> El {
    let b = t.board;
    let (dot_color, status_text) = status_meta(s, t, w);

    let toggle_id = w.id.clone();
    let toggle_on = w.enabled;
    let expand_id = w.id.clone();

    let header = row()
        .key(format!("watcher-row-{}", w.id))
        .w_full()
        .py(14.0)
        .gap(12.0)
        .center_y()
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(12.0)
                .center_y()
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 2.0, b.border_focus_ring)
                .role("button")
                .label(w.name.clone())
                .expanded(expanded)
                .on_press(move |s: &mut AppState| {
                    if s.settings.watchers.expanded.as_deref() == Some(expand_id.as_str()) {
                        s.settings.watchers.expanded = None;
                        s.settings.watchers.close_popovers();
                    } else {
                        expand(s, &expand_id);
                    }
                })
                .child(source_icon(t, w.source))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(line(&w.name, body_medium(), b.text_primary))
                        .child(
                            row()
                                .center_y()
                                .gap(6.0)
                                .min_w(0.0)
                                .child(ui::dot(dot_color, 6.0).a11y_hidden())
                                .child(
                                    text(status_text)
                                        .font(body_2_regular())
                                        .color(b.text_secondary)
                                        .shrink()
                                        .truncate(),
                                ),
                        ),
                ),
        )
        .child(
            switch(
                t,
                format!("watcher-toggle-{}", w.id),
                texts::watcher_toggle(t.lang, &w.name),
                w.enabled,
            )
            .on_press(move |s: &mut AppState| {
                s.client
                    .send(WorkspaceCommand::Connectors(Command::SetWatcherEnabled {
                        id: toggle_id.clone(),
                        enabled: !toggle_on,
                    }));
            }),
        );

    let mut wrapper = col()
        .key(format!("watcher-item-{}", w.id))
        .w_full()
        .border_sides([top_border, 0.0, 0.0, 0.0], b.separator_border)
        .border_layout()
        .child(header);
    if expanded {
        wrapper = wrapper.child(expanded_editor(s, t, w));
    }
    wrapper
}

fn event_toggle_pill(
    t: &Tokens,
    key: String,
    event_id: &'static str,
    label: &str,
    active: bool,
) -> El {
    let b = t.board;
    let fill = if active {
        b.background_tertiary_hover
    } else {
        Color::TRANSPARENT
    };
    let border = if active {
        b.border_button_active
    } else {
        b.border_button_default
    };
    let ink = if active {
        b.text_primary
    } else {
        b.text_secondary
    };
    let mut btn = row()
        .key(key)
        .h(30.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .fill(fill)
        .border(1.0, border)
        .hover_fill(b.background_tertiary_hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 2.0, b.border_focus_ring)
        .role("checkbox")
        .label(label.to_owned())
        .checked(active)
        .press_on_space_release()
        .on_press(move |s: &mut AppState| s.settings.watchers.toggle_event(event_id));
    if active {
        btn = btn.child(
            icon(&icons::CHECK, 12.0)
                .color(b.text_primary)
                .a11y_hidden(),
        );
    }
    btn.child(text(label.to_owned()).font(body_2_medium()).color(ink))
}

fn events_section(s: &AppState, t: &Tokens, key_prefix: &str) -> El {
    let ui_state = &s.settings.watchers;
    let lang = t.lang;
    match ui_state.draft_source {
        WatcherSource::Slack => {
            let choices = [
                (SLACK_EVENT_DM, texts::WATCHER_EVENT_SLACK_DM.get(lang)),
                (
                    SLACK_EVENT_MENTION,
                    texts::WATCHER_EVENT_SLACK_MENTION.get(lang),
                ),
                (
                    SLACK_EVENT_CHANNEL_MESSAGES,
                    texts::WATCHER_EVENT_SLACK_CHANNELS.get(lang),
                ),
            ];
            let mut pills = row().w_full().flex_wrap().gap(8.0);
            for (event_id, label) in choices {
                let active = ui_state.draft_events.iter().any(|e| e == event_id);
                pills = pills.child(event_toggle_pill(
                    t,
                    format!("{key_prefix}-event-{event_id}"),
                    event_id,
                    label,
                    active,
                ));
            }
            let show_channels = ui_state
                .draft_events
                .iter()
                .any(|e| e == SLACK_EVENT_CHANNEL_MESSAGES)
                || !ui_state.draft_channels.text.trim().is_empty();
            let mut section =
                col()
                    .w_full()
                    .gap(10.0)
                    .child(field(t, texts::WATCHER_EVENTS.get(lang), pills));
            if show_channels {
                let channels_field = text_field(
                    t,
                    &format!("{key_prefix}-channels"),
                    &ui_state.draft_channels,
                    texts::WATCHER_CHANNELS.get(lang),
                    texts::WATCHER_CHANNELS_HINT.get(lang),
                    true,
                    |s: &mut AppState| &mut s.settings.watchers.draft_channels,
                );
                section = section.child(
                    col()
                        .w_full()
                        .gap(6.0)
                        .child(field(t, texts::WATCHER_CHANNELS.get(lang), channels_field))
                        .child(help(texts::WATCHER_CHANNELS_ABOUT.get(lang), t)),
                );
            }
            section
        }
        WatcherSource::Github => {
            let choices = [
                ("pull_request", texts::WATCHER_EVENT_GH_PR.get(lang)),
                ("issues", texts::WATCHER_EVENT_GH_ISSUES.get(lang)),
                ("check_run", texts::WATCHER_EVENT_GH_CHECKS.get(lang)),
                ("push", texts::WATCHER_EVENT_GH_PUSH.get(lang)),
                ("release", texts::WATCHER_EVENT_GH_RELEASE.get(lang)),
            ];
            let mut pills = row().w_full().flex_wrap().gap(8.0);
            for (event_id, label) in choices {
                let active = ui_state.draft_events.iter().any(|e| e == event_id);
                pills = pills.child(event_toggle_pill(
                    t,
                    format!("{key_prefix}-event-{event_id}"),
                    event_id,
                    label,
                    active,
                ));
            }
            col()
                .w_full()
                .gap(6.0)
                .child(field(t, texts::WATCHER_EVENTS.get(lang), pills))
                .child(help(texts::WATCHER_EVENTS_ALL_HINT.get(lang), t))
        }
        WatcherSource::Sentry => {
            let choices = [
                ("error", texts::WATCHER_EVENT_SENTRY_ERROR.get(lang)),
                ("issue", texts::WATCHER_EVENT_SENTRY_ISSUE.get(lang)),
                ("metric_alert", texts::WATCHER_EVENT_SENTRY_METRIC.get(lang)),
            ];
            let mut pills = row().w_full().flex_wrap().gap(8.0);
            for (event_id, label) in choices {
                let active = ui_state.draft_events.iter().any(|e| e == event_id);
                pills = pills.child(event_toggle_pill(
                    t,
                    format!("{key_prefix}-event-{event_id}"),
                    event_id,
                    label,
                    active,
                ));
            }
            col()
                .w_full()
                .gap(6.0)
                .child(field(t, texts::WATCHER_EVENTS.get(lang), pills))
                .child(help(texts::WATCHER_EVENTS_ALL_HINT.get(lang), t))
        }
        WatcherSource::Webhook => {
            let events_field = text_field(
                t,
                &format!("{key_prefix}-webhook-events"),
                &ui_state.draft_webhook_events,
                texts::WATCHER_EVENTS.get(lang),
                texts::WATCHER_WEBHOOK_EVENTS_HINT.get(lang),
                true,
                |s: &mut AppState| &mut s.settings.watchers.draft_webhook_events,
            );
            col()
                .w_full()
                .gap(6.0)
                .child(field(t, texts::WATCHER_EVENTS.get(lang), events_field))
                .child(help(texts::WATCHER_EVENTS_ALL_HINT.get(lang), t))
        }
    }
}

fn expanded_editor(s: &AppState, t: &Tokens, w: &Watcher) -> El {
    let ui_state = &s.settings.watchers;
    let id = w.id.clone();
    let save_id = w.id.clone();
    let del_id = w.id.clone();

    let filter_field = text_field(
        t,
        &format!("watcher-filter-{id}"),
        &ui_state.draft_filter,
        texts::WATCHER_EVENT_FILTER.get(t.lang),
        texts::WATCHER_FILTER_HINT.get(t.lang),
        true,
        |s: &mut AppState| &mut s.settings.watchers.draft_filter,
    );

    let debounce_options: Vec<(String, String)> = DEBOUNCE_OPTIONS
        .iter()
        .map(|secs| (secs.to_string(), format!("{secs}s")))
        .collect();
    let debounce_select_key = format!("watcher-debounce-{id}");
    let dsk = debounce_select_key.clone();
    let debounce_select = Select::new(
        debounce_select_key.clone(),
        texts::WATCHER_DEBOUNCE.get(t.lang),
        ui_state.draft_debounce.to_string(),
        debounce_options,
        move |s: &mut AppState, _: &mut Tx| s.settings.watchers.toggle_select(&dsk),
        |s: &mut AppState, chosen: &str, _: &mut Tx| {
            if let Ok(secs) = chosen.parse::<u64>() {
                s.settings.watchers.draft_debounce = secs;
            }
            s.settings.watchers.open_select = None;
        },
    )
    .open(ui_state.open_select.as_deref() == Some(debounce_select_key.as_str()))
    .build(t);

    let mut poll_values = POLL_OPTIONS.to_vec();
    if !poll_values.contains(&ui_state.draft_poll_secs) {
        poll_values.push(ui_state.draft_poll_secs);
        poll_values.sort_unstable();
    }
    let poll_options: Vec<(String, String)> = poll_values
        .into_iter()
        .map(|secs| {
            let label = if secs == 0 {
                texts::WATCHER_POLL_OFF.get(t.lang).to_owned()
            } else {
                format!("{secs}s")
            };
            (secs.to_string(), label)
        })
        .collect();
    let poll_select_key = format!("watcher-poll-{id}");
    let psk = poll_select_key.clone();
    let poll_select = Select::new(
        poll_select_key.clone(),
        texts::WATCHER_POLL_INTERVAL.get(t.lang),
        ui_state.draft_poll_secs.to_string(),
        poll_options,
        move |s: &mut AppState, _: &mut Tx| s.settings.watchers.toggle_select(&psk),
        |s: &mut AppState, chosen: &str, _: &mut Tx| {
            if let Ok(secs) = chosen.parse::<u64>() {
                s.settings.watchers.draft_poll_secs = secs;
            }
            s.settings.watchers.open_select = None;
        },
    )
    .open(ui_state.open_select.as_deref() == Some(poll_select_key.as_str()))
    .build(t);

    let picker_key = format!("watcher-provider-{id}");
    let pk_toggle = picker_key.clone();
    let pk_close = picker_key.clone();
    let provider_id = ui::canonical_provider_id(&ui_state.draft_provider);
    let model_picker = provider_picker::build(PickerSpec {
        state: s.client.state(),
        t,
        labels: PickerLabels {
            trigger_title: texts::WATCHER_MODEL_EFFORT.get(t.lang),
            provider: texts::PROVIDER.get(t.lang),
            model: texts::MODEL.get(t.lang),
            own_model: texts::OWN_MODEL.get(t.lang),
            search_models: texts::SEARCH_MODELS.get(t.lang),
            clear_search: texts::CLEAR_SEARCH.get(t.lang),
            no_matching_models: texts::NO_MATCHING_MODELS.get(t.lang),
        },
        trigger_key: &picker_key,
        menu_key: &format!("{picker_key}-menu"),
        search_key: &format!("{picker_key}-search"),
        item_prefix: "watcher-picker",
        style: TriggerStyle::Field,
        side: Side::Bottom,
        align: Align::Start,
        open: s.settings.open_popover.as_deref() == Some(picker_key.as_str()),
        provider_id,
        selected_model: &ui_state.draft_model,
        selected_effort: &ui_state.draft_effort,
        query: &s.settings.model_query,
        on_toggle: Rc::new(move |s: &mut AppState| s.settings.toggle_popover(&pk_toggle)),
        on_close: Rc::new(move |s: &mut AppState| {
            if s.settings.open_popover.as_deref() == Some(pk_close.as_str()) {
                s.settings.open_popover = None;
                s.settings.model_query = TextEdit::default();
            }
        }),
        query_mut: Rc::new(|s: &mut AppState| &mut s.settings.model_query),
        on_clear_query: Rc::new(|s: &mut AppState| s.settings.model_query = TextEdit::default()),
        on_provider: Rc::new(|s: &mut AppState, chosen: String| {
            s.settings.model_query = TextEdit::default();
            s.settings.watchers.draft_provider = chosen.clone();
            s.settings.watchers.draft_model = s
                .client
                .state()
                .settings
                .providers
                .iter()
                .find(|p| ui::canonical_provider_id(&p.id) == chosen)
                .map(|p| p.default_model.clone())
                .unwrap_or_default();
        }),
        on_model: Rc::new(|s: &mut AppState, m: String| s.settings.watchers.draft_model = m),
        on_effort: Rc::new(|s: &mut AppState, e: String| s.settings.watchers.draft_effort = e),
    });

    let routing_options = vec![
        (
            "notify_chief_if_actionable".to_owned(),
            texts::WATCHER_ROUTE_IF_ACTIONABLE.get(t.lang).to_owned(),
        ),
        (
            "always_notify_chief".to_owned(),
            texts::WATCHER_ROUTE_ALWAYS.get(t.lang).to_owned(),
        ),
        (
            "dispatch_to_project".to_owned(),
            texts::WATCHER_ROUTE_DISPATCH.get(t.lang).to_owned(),
        ),
    ];
    let current_routing = match ui_state.draft_routing {
        WatcherRouting::NotifyChiefIfActionable => "notify_chief_if_actionable",
        WatcherRouting::AlwaysNotifyChief => "always_notify_chief",
        WatcherRouting::DispatchToProject => "dispatch_to_project",
        WatcherRouting::NotifyBot => "notify_bot",
    };
    let routing_key = format!("watcher-routing-{id}");
    let rk = routing_key.clone();
    let routing_select = Select::new(
        routing_key.clone(),
        texts::WATCHER_ROUTING.get(t.lang),
        current_routing,
        routing_options,
        move |s: &mut AppState, _: &mut Tx| s.settings.watchers.toggle_select(&rk),
        |s: &mut AppState, chosen: &str, _: &mut Tx| {
            s.settings.watchers.draft_routing = match chosen {
                "always_notify_chief" => WatcherRouting::AlwaysNotifyChief,
                "dispatch_to_project" => WatcherRouting::DispatchToProject,
                "notify_bot" => WatcherRouting::NotifyBot,
                _ => WatcherRouting::NotifyChiefIfActionable,
            };
            s.settings.watchers.open_select = None;
        },
    )
    .open(ui_state.open_select.as_deref() == Some(routing_key.as_str()))
    .build(t);

    let connector_field = text_field(
        t,
        &format!("watcher-connector-{id}"),
        &ui_state.draft_connector,
        texts::WATCHER_CONNECTOR.get(t.lang),
        texts::WATCHER_CONNECTOR_HINT.get(t.lang),
        true,
        |s: &mut AppState| &mut s.settings.watchers.draft_connector,
    );

    let secret_field = text_field(
        t,
        &format!("watcher-secret-{id}"),
        &ui_state.draft_secret,
        texts::WATCHER_SECRET.get(t.lang),
        if w.has_secret {
            texts::WATCHER_SECRET_HINT.get(t.lang)
        } else {
            texts::WATCHER_SECRET.get(t.lang)
        },
        true,
        |s: &mut AppState| &mut s.settings.watchers.draft_secret,
    );

    let target_field = text_field(
        t,
        &format!("watcher-target-{id}"),
        &ui_state.draft_target,
        texts::WATCHER_TARGET_PROJECT.get(t.lang),
        texts::WATCHER_TARGET_HINT.get(t.lang),
        true,
        |s: &mut AppState| &mut s.settings.watchers.draft_target,
    );

    let fields_grid = col()
        .w_full()
        .grid_columns(&[GridTrack::new(0.0, 1.0), GridTrack::new(0.0, 1.0)])
        .gaps(12.0, 16.0)
        .child(field(
            t,
            texts::WATCHER_EVENT_FILTER.get(t.lang),
            filter_field,
        ))
        .child(field(
            t,
            texts::WATCHER_DEBOUNCE.get(t.lang),
            debounce_select,
        ))
        .child(field(
            t,
            texts::WATCHER_POLL_INTERVAL.get(t.lang),
            poll_select,
        ))
        .child(field(
            t,
            texts::WATCHER_CONNECTOR.get(t.lang),
            connector_field,
        ))
        .child(field(
            t,
            texts::WATCHER_MODEL_EFFORT.get(t.lang),
            model_picker,
        ))
        .child(field(t, texts::WATCHER_ROUTING.get(t.lang), routing_select));

    let extra_row = col()
        .w_full()
        .grid_columns(&[GridTrack::new(0.0, 1.0), GridTrack::new(0.0, 1.0)])
        .gaps(12.0, 16.0)
        .child(field(
            t,
            texts::WATCHER_TARGET_PROJECT.get(t.lang),
            target_field,
        ))
        .child(field(t, texts::WATCHER_SECRET.get(t.lang), secret_field));

    let instructions_area = text_area(
        t,
        &format!("watcher-instructions-{id}"),
        &ui_state.draft_instructions,
        texts::WATCHER_INSTRUCTIONS.get(t.lang),
        body_regular(),
        96.0,
        |s: &mut AppState| &mut s.settings.watchers.draft_instructions,
    );
    let instructions_block = col()
        .w_full()
        .gap(6.0)
        .child(field(
            t,
            texts::WATCHER_INSTRUCTIONS.get(t.lang),
            instructions_area,
        ))
        .child(help(texts::WATCHER_INSTRUCTIONS_ABOUT.get(t.lang), t));

    let was_enabled = w.enabled;
    let footer = row()
        .w_full()
        .center_y()
        .justify_between()
        .gap(12.0)
        .child(
            Button::new(format!("watcher-delete-{id}"), texts::DELETE.get(t.lang))
                .kind(ButtonKind::Ghost)
                .size(ButtonSize::Xs)
                .leading_icon(&icons::DELETE)
                .build(t)
                .on_press(move |s: &mut AppState| {
                    s.settings.watchers.expanded = None;
                    s.client
                        .send(WorkspaceCommand::Connectors(Command::RemoveWatcher {
                            id: del_id.clone(),
                        }));
                }),
        )
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(
                    secondary(
                        t,
                        &format!("watcher-cancel-{id}"),
                        texts::CANCEL.get(t.lang),
                    )
                    .on_press(|s: &mut AppState| {
                        s.settings.watchers.expanded = None;
                        s.settings.watchers.close_popovers();
                    }),
                )
                .child(
                    primary(
                        t,
                        &format!("watcher-save-{id}"),
                        texts::WATCHER_SAVE.get(t.lang),
                    )
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        save_watcher(s, tx, Some(save_id.clone()), was_enabled);
                    }),
                ),
        );

    col()
        .w_full()
        .pl(42.0)
        .pb(16.0)
        .gap(12.0)
        .child(events_section(s, t, &format!("watcher-{id}")))
        .child(fields_grid)
        .child(extra_row)
        .child(update_active_agents_row(
            t,
            format!("watcher-update-active-agents-{id}"),
            ui_state.draft_update_active_agents,
        ))
        .child(instructions_block)
        .children(w.has_secret.then(|| {
            text(texts::WATCHER_SECRET_SET.get(t.lang))
                .font(body_2_medium())
                .color(t.board.text_tertiary)
        }))
        .child(footer)
}

fn new_watcher_form(s: &AppState, t: &Tokens) -> El {
    let ui_state = &s.settings.watchers;
    let source_options = vec![
        (
            "webhook".to_owned(),
            source_label(t.lang, WatcherSource::Webhook).to_owned(),
        ),
        (
            "github".to_owned(),
            source_label(t.lang, WatcherSource::Github).to_owned(),
        ),
        (
            "sentry".to_owned(),
            source_label(t.lang, WatcherSource::Sentry).to_owned(),
        ),
        (
            "slack".to_owned(),
            source_label(t.lang, WatcherSource::Slack).to_owned(),
        ),
    ];
    let current_source = match ui_state.draft_source {
        WatcherSource::Webhook => "webhook",
        WatcherSource::Github => "github",
        WatcherSource::Sentry => "sentry",
        WatcherSource::Slack => "slack",
    };
    let src_select = Select::new(
        "watcher-new-source",
        texts::WATCHER_SOURCE.get(t.lang),
        current_source,
        source_options,
        |s: &mut AppState, _: &mut Tx| s.settings.watchers.toggle_select("watcher-new-source"),
        |s: &mut AppState, chosen: &str, _: &mut Tx| {
            let next = match chosen {
                "github" => WatcherSource::Github,
                "sentry" => WatcherSource::Sentry,
                "slack" => WatcherSource::Slack,
                _ => WatcherSource::Webhook,
            };
            s.settings.watchers.set_source(next);
            s.settings.watchers.open_select = None;
        },
    )
    .open(ui_state.open_select.as_deref() == Some("watcher-new-source"))
    .build(t);

    let name_field = text_field(
        t,
        "watcher-new-name",
        &ui_state.draft_name,
        texts::NAME.get(t.lang),
        texts::WATCHER_NAME_HINT.get(t.lang),
        false,
        |s: &mut AppState| &mut s.settings.watchers.draft_name,
    );

    let connector_field = text_field(
        t,
        "watcher-new-connector",
        &ui_state.draft_connector,
        texts::WATCHER_CONNECTOR.get(t.lang),
        texts::WATCHER_CONNECTOR_HINT.get(t.lang),
        true,
        |s: &mut AppState| &mut s.settings.watchers.draft_connector,
    );

    let poll_options: Vec<(String, String)> = POLL_OPTIONS
        .iter()
        .map(|&secs| {
            let label = if secs == 0 {
                texts::WATCHER_POLL_OFF.get(t.lang).to_owned()
            } else {
                format!("{secs}s")
            };
            (secs.to_string(), label)
        })
        .collect();
    let poll_select = Select::new(
        "watcher-new-poll",
        texts::WATCHER_POLL_INTERVAL.get(t.lang),
        ui_state.draft_poll_secs.to_string(),
        poll_options,
        |s: &mut AppState, _: &mut Tx| s.settings.watchers.toggle_select("watcher-new-poll"),
        |s: &mut AppState, chosen: &str, _: &mut Tx| {
            if let Ok(secs) = chosen.parse::<u64>() {
                s.settings.watchers.draft_poll_secs = secs;
            }
            s.settings.watchers.open_select = None;
        },
    )
    .open(ui_state.open_select.as_deref() == Some("watcher-new-poll"))
    .build(t);

    let filter_field = text_field(
        t,
        "watcher-new-filter",
        &ui_state.draft_filter,
        texts::WATCHER_EVENT_FILTER.get(t.lang),
        texts::WATCHER_FILTER_HINT.get(t.lang),
        true,
        |s: &mut AppState| &mut s.settings.watchers.draft_filter,
    );

    let secret_field = text_field(
        t,
        "watcher-new-secret",
        &ui_state.draft_secret,
        texts::WATCHER_SECRET.get(t.lang),
        texts::WATCHER_SECRET.get(t.lang),
        true,
        |s: &mut AppState| &mut s.settings.watchers.draft_secret,
    );

    let grid = col()
        .w_full()
        .grid_columns(&[GridTrack::new(0.0, 1.0), GridTrack::new(0.0, 1.0)])
        .gaps(12.0, 16.0)
        .child(field(t, texts::NAME.get(t.lang), name_field))
        .child(field(t, texts::WATCHER_SOURCE.get(t.lang), src_select))
        .child(field(
            t,
            texts::WATCHER_CONNECTOR.get(t.lang),
            connector_field,
        ))
        .child(field(
            t,
            texts::WATCHER_POLL_INTERVAL.get(t.lang),
            poll_select,
        ))
        .child(field(
            t,
            texts::WATCHER_EVENT_FILTER.get(t.lang),
            filter_field,
        ))
        .child(field(t, texts::WATCHER_SECRET.get(t.lang), secret_field));

    let instructions_area = text_area(
        t,
        "watcher-new-instructions",
        &ui_state.draft_instructions,
        texts::WATCHER_INSTRUCTIONS.get(t.lang),
        body_regular(),
        84.0,
        |s: &mut AppState| &mut s.settings.watchers.draft_instructions,
    );
    let instructions_block = col()
        .w_full()
        .gap(6.0)
        .child(field(
            t,
            texts::WATCHER_INSTRUCTIONS.get(t.lang),
            instructions_area,
        ))
        .child(help(texts::WATCHER_INSTRUCTIONS_ABOUT.get(t.lang), t));

    let actions = row()
        .w_full()
        .justify_end()
        .gap(8.0)
        .child(
            secondary(t, "watcher-new-cancel", texts::CANCEL.get(t.lang)).on_press(
                |s: &mut AppState| {
                    s.settings.watchers.adding = false;
                    s.settings.watchers.close_popovers();
                },
            ),
        )
        .child(
            primary(t, "watcher-new-save", texts::ADD.get(t.lang)).on_press(
                |s: &mut AppState, tx: &mut Tx| {
                    save_watcher(s, tx, None, true);
                },
            ),
        );

    col()
        .key("watcher-new-form")
        .w_full()
        .py(14.0)
        .gap(12.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.board.separator_border)
        .border_layout()
        .child(grid)
        .child(events_section(s, t, "watcher-new"))
        .child(update_active_agents_row(
            t,
            "watcher-new-update-active-agents".to_owned(),
            ui_state.draft_update_active_agents,
        ))
        .child(instructions_block)
        .child(actions)
}

fn filter_has_channel_selector(filter: &str) -> bool {
    let lower = filter.to_ascii_lowercase();
    [
        "event.channel:",
        "event.channel_name:",
        "channel:",
        "channel_name:",
        "event.channel==",
        "event.channel_name==",
        "channel==",
        "channel_name==",
        "event.channel ==",
        "event.channel_name ==",
        "channel ==",
        "channel_name ==",
    ]
    .iter()
    .any(|k| lower.contains(k))
}

fn split_csv(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn save_watcher(s: &mut AppState, tx: &mut Tx, existing_id: Option<String>, enabled: bool) {
    let ui_state = &s.settings.watchers;
    let name = ui_state.draft_name.text.trim().to_owned();
    if name.is_empty() {
        return s.notify(texts::NEEDS_NAME.get(s.lang()), tx);
    }
    let filter = ui_state.draft_filter.text.trim().to_owned();
    let channels = if ui_state.draft_source == WatcherSource::Slack {
        split_csv(&ui_state.draft_channels.text)
    } else {
        Vec::new()
    };
    let events = match ui_state.draft_source {
        WatcherSource::Slack => {
            if ui_state.draft_events.is_empty() {
                return s.notify(texts::WATCHER_NEEDS_EVENT.get(s.lang()), tx);
            }
            ui_state.draft_events.clone()
        }
        WatcherSource::Webhook => split_csv(&ui_state.draft_webhook_events.text),
        WatcherSource::Github | WatcherSource::Sentry => ui_state.draft_events.clone(),
    };
    let secret_raw = ui_state.draft_secret.text.trim().to_owned();
    let secret = if secret_raw.is_empty() {
        None
    } else {
        Some(Secret::new(secret_raw))
    };
    let target_raw = ui_state.draft_target.text.trim().to_owned();
    let target_project = (!target_raw.is_empty()).then_some(target_raw);

    let config = WatcherConfig {
        id: existing_id.unwrap_or_default(),
        name,
        enabled,
        source: ui_state.draft_source,
        connector: ui_state.draft_connector.text.trim().to_owned(),
        filter,
        events: Some(events),
        channels: Some(channels),
        debounce_secs: ui_state.draft_debounce.max(5),
        poll_secs: Some(ui_state.draft_poll_secs),
        provider: ui_state.draft_provider.clone(),
        model: ui_state.draft_model.clone(),
        effort: ui_state.draft_effort.clone(),
        routing: ui_state.draft_routing,
        bot_id: None,
        evaluator_agent: None,
        summarize: None,
        update_active_agents: Some(ui_state.draft_update_active_agents),
        target_project,
        instructions: Some(ui_state.draft_instructions.text.trim().to_owned()),
        secret,
    };
    s.settings.watchers.adding = false;
    s.settings.watchers.expanded = None;
    s.settings.watchers.close_popovers();
    s.settings.watchers.draft_secret = TextEdit::default();
    s.client
        .send(WorkspaceCommand::Connectors(Command::UpsertWatcher(
            Box::new(config),
        )));
    s.notify(texts::WATCHER_SAVED.get(s.lang()), tx);
}
