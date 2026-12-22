use std::f32::consts::PI;

use mh_protocol::chat::{Command, Role};
use mh_protocol::settings::{self, Chief, ProviderConfig};
use mh_protocol::{Command as Workspace, MessageId, UnixMs};
use rune::{
    Align, Color, Cursor, El, HasPopup, Side, TextEdit, Tx, auto_grow, col, el, icon, row, text,
};

use super::{attachments, learning, picker, recording, texts, working};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{
    self, CloseSize, body_medium, body_regular, icons, menu_divider, menu_item, menu_label,
    radio_dot, sans,
};

pub const COMPOSER: &str = "composer-input";
pub const COMPOSER_BOX: &str = "composer";
pub const PROVIDER_TRIGGER: &str = "composer-provider";
pub const PROVIDER_MENU: &str = "composer-provider-menu";
pub const MODEL_SEARCH: &str = "composer-model-search";
const MAX_LINES: usize = 10;

pub fn add_above(edit: &mut TextEdit, content: &str) {
    if edit.text.trim().is_empty() {
        edit.replace_text_recorded(content);
    } else if !content.trim().is_empty() {
        let added = content.len() + 1;
        let (anchor, focus) = (edit.anchor + added, edit.focus + added);
        edit.set_caret(0);
        edit.insert(&format!("{content}\n"));
        edit.set_selection(anchor, focus);
    }
}

pub fn add_below(edit: &mut TextEdit, content: &str) {
    if edit.text.trim().is_empty() {
        edit.replace_text_recorded(content);
    } else if !content.trim().is_empty() {
        edit.set_caret(edit.text.len());
        edit.insert(&format!("\n{content}"));
    }
}

pub fn take_reply(s: &mut AppState) -> Option<MessageId> {
    let messages = &s.client.state().chat.messages;
    let loading = !s.ready;
    s.shell
        .reply_to
        .take()
        .filter(|id| loading || messages.iter().any(|m| m.id == *id))
}

pub fn can_send(s: &mut AppState, tx: &mut Tx) -> bool {
    let accepts = s.accepts_commands();
    if !accepts {
        s.notify(texts::NO_DAEMON.get(s.lang()), tx);
    }
    accepts
}

fn send(s: &mut AppState, tx: &mut Tx) {
    let content = s.shell.composer.text.trim().to_string();
    if s.shell.attachments.has_uploading() {
        s.notify(texts::ATTACHMENTS_UPLOADING.get(s.lang()), tx);
        return;
    }
    let attached = s.shell.attachments.ready();
    if (content.is_empty() && attached.is_empty()) || !can_send(s, tx) {
        return;
    }
    let reply_to = take_reply(s);
    s.client.send(Workspace::Chat(Command::Send {
        text: content,
        reply_to,
        attachments: attached,
    }));
    s.shell.composer = TextEdit::default();
    s.shell.attachments.clear_staged();
    tx.focus(COMPOSER, false);
    s.shell.picker = None;
    s.shell.dismissed_query = None;
    tx.scroll_to_bottom("chat-scroll");
}

pub fn area(s: &AppState, now: UnixMs) -> El {
    let t = s.tokens();
    let mut composer = composer(s, &t);
    if let Some(open) = &s.shell.picker {
        composer = composer.portal(ui::POPOVERS, picker::view(s, &t, open));
    }
    let mut status = row().w_full().items_start().gap(12.0);
    if learning::visible(s) {
        status = status.child(learning::indicator(s, &t, now));
    }
    let waits_at_startup = s.startup_notice.is_some() && s.client.queued().next().is_some();
    if s.link_lost && (s.disconnected() || waits_at_startup) {
        let notice = match s.client.outdated() {
            Some(outdated) => outdated.text(t.lang).replace('\n', " "),
            None => texts::OFFLINE.get(t.lang).into(),
        };
        status = status.child(connection_notice(&t, notice).shrink().min_w(0.0));
    } else if s.shell.working.shown {
        status = status.child(working::line(s, &t));
    }
    col().w_full().child(status).child(composer)
}

fn connection_notice(t: &Tokens, notice: String) -> El {
    row()
        .key("connection-notice")
        .role("status")
        .label(notice.clone())
        .min_h(24.0)
        .mb(8.0)
        .pl(4.0)
        .gap(7.0)
        .center_y()
        .child(ui::dot(t.amber, 5.0))
        .child(
            text(notice)
                .font(sans(11.0, 400.0, 14.0, 0.0))
                .color(t.muted)
                .shrink()
                .wrap()
                .a11y_hidden(),
        )
}

fn composer(s: &AppState, t: &Tokens) -> El {
    let card = ui::composer_card(t)
        .key(COMPOSER_BOX)
        .children(reply_strip(s, t));
    let content = col().pt(2.0).gap(16.0);
    if let Some(active) = &s.shell.recording {
        return card.child(
            content
                .child(recording::strip(t, active))
                .child(recording::footer(t)),
        );
    }
    let b = t.board;
    let (message, placeholder) = (texts::MESSAGE.get(t.lang), texts::PLACEHOLDER.get(t.lang));
    let prompt = ui::input(t, &s.shell.composer, ui::body_regular(), message, "")
        .key(COMPOSER)
        .placeholder(placeholder, b.text_tertiary)
        .caret_color(b.accent_500)
        .active_descendant(picker::lit_row(s))
        .wrap_anywhere()
        .w_full()
        .on_edit(|s: &mut AppState| &mut s.shell.composer)
        .on_input_paste(attachments::on_input_paste)
        .on_input_change(|s: &mut AppState, _: &mut Tx| picker::refresh(s))
        .on_input_selection(|s: &mut AppState, _: &mut Tx| picker::follow_caret(s))
        .on_input_key(picker::on_key)
        .on_focus_change(picker::follow_focus)
        .on_submit(send);
    let prompt = ui::with_tokens(t, prompt, &s.shell.composer);
    card.child(
        content
            .children(attachments::composer_strip(s, t))
            .child(
                row()
                    .w_full()
                    .px(4.0)
                    .child(auto_grow(prompt, 1, MAX_LINES)),
            )
            .child(toolbar(s, t)),
    )
}

fn toolbar(s: &AppState, t: &Tokens) -> El {
    row()
        .w_full()
        .center_y()
        .justify_between()
        .gap(8.0)
        .child(
            ui::composer_add(t, "composer-add", texts::ATTACH_FILES.get(t.lang))
                .on_press(attachments::pick_files),
        )
        .child(
            row()
                .center_y()
                .gap(6.0)
                .child(provider_trigger(s, t))
                .child(
                    ui::composer_mic(t, "composer-mic", texts::SEND_AUDIO.get(t.lang))
                        .on_press(recording::start),
                )
                .child(
                    ui::composer_send(t, "composer-send", texts::SEND_MESSAGE.get(t.lang), false)
                        .on_press(send),
                ),
        )
}

fn provider_name(s: &AppState, id: &str) -> String {
    if let Some(found) = s
        .client
        .state()
        .providers
        .providers
        .iter()
        .find(|p| p.id == id)
        .filter(|p| !p.label.is_empty())
    {
        return ui::provider_label(&found.label);
    }
    ui::provider_label(id)
}

fn active_model_label(s: &AppState, id: &str) -> String {
    let state = s.client.state();
    if let Some(model) = state
        .settings
        .providers
        .iter()
        .find(|p| p.id == id)
        .map(|p| p.default_model.trim())
        .filter(|m| !m.is_empty())
    {
        return model.to_owned();
    }
    if let Some(model) = state
        .providers
        .providers
        .iter()
        .find(|p| p.id == id)
        .and_then(|p| p.models.first())
        .map(|m| m.trim())
        .filter(|m| !m.is_empty())
    {
        return model.to_owned();
    }
    provider_name(s, id)
}

fn matches_query(model: &str, query: &str) -> bool {
    let haystack = model.to_ascii_lowercase();
    query
        .split_whitespace()
        .all(|token| haystack.contains(&token.to_ascii_lowercase()))
}

fn provider_trigger(s: &AppState, t: &Tokens) -> El {
    let b = t.board;
    let chief = &s.client.state().settings.chief;
    let provider_id = if chief.provider.is_empty() {
        "anthropic"
    } else {
        chief.provider.as_str()
    };
    let provider = provider_name(s, provider_id);
    let model = active_model_label(s, provider_id);
    let label_text = if chief.effort.is_empty() {
        model
    } else {
        format!("{model} · {}", ui::effort_label(t.lang, &chief.effort))
    };
    let open = s.shell.provider_open;
    let mut trigger = row()
        .key(PROVIDER_TRIGGER)
        .role("button")
        .label(format!(
            "{}: {label_text}",
            texts::PROVIDER_AND_EFFORT.get(t.lang)
        ))
        .help(format!(
            "{provider} · {}",
            texts::PROVIDER_AND_EFFORT.get(t.lang)
        ))
        .has_popup(HasPopup::Menu)
        .expanded(open)
        .h(32.0)
        .max_w(280.0)
        .pl(8.0)
        .pr(4.0)
        .gap(5.0)
        .center_y()
        .radius(12.0)
        .fill(if open {
            b.background_primary_hover
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(b.background_primary_hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, b.border_focus_ring)
        .child(ui::provider_icon(t, provider_id, 14.0))
        .child(
            text(label_text)
                .font(body_medium())
                .color(b.text_secondary)
                .truncate()
                .a11y_hidden(),
        )
        .child(
            icon(&icons::CHEVRON_DOWN_SMALL, 16.0)
                .color(b.foreground_icon_secondary)
                .rotate(if open { PI } else { 0.0 })
                .a11y_hidden(),
        )
        .on_press(|s: &mut AppState| {
            s.shell.provider_open = !s.shell.provider_open;
            if !s.shell.provider_open {
                s.shell.model_query = TextEdit::default();
            }
        });
    if open {
        trigger = trigger.portal(ui::POPOVERS, provider_menu(s, t, provider_id));
    }
    trigger
}

fn provider_menu(s: &AppState, t: &Tokens, current_provider: &str) -> El {
    let b = t.board;
    let state = s.client.state();
    let chief = &state.settings.chief;
    let mut ids: Vec<String> = state
        .settings
        .providers
        .iter()
        .filter(|p| p.enabled)
        .map(|p| p.id.clone())
        .collect();
    if ids.is_empty() {
        ids = state
            .providers
            .providers
            .iter()
            .map(|p| p.id.clone())
            .collect();
    }
    let mut panel = ui::menu(t, PROVIDER_MENU, texts::PROVIDER_AND_EFFORT.get(t.lang))
        .w(272.0)
        .radius(14.0)
        .padding(4.0)
        .gap(4.0)
        .child(menu_label(t, texts::PROVIDER.get(t.lang)));

    let mut provider_list = col().w_full().gap(2.0);
    for id in ids {
        let label = provider_name(s, &id);
        let selected = id == current_provider;
        let chosen = id.clone();
        provider_list = provider_list.child(
            menu_item(
                t,
                format!("composer-provider-{id}"),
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
                    .child(ui::provider_icon(t, &id, 14.0))
                    .child(
                        text(label)
                            .font(body_medium())
                            .color(b.text_primary)
                            .truncate()
                            .a11y_hidden(),
                    ),
            )
            .child(radio_dot(t, selected))
            .on_press(move |s: &mut AppState| {
                let mut next: Chief = s.client.state().settings.chief.clone();
                next.provider = chosen.clone();
                s.shell.model_query = TextEdit::default();
                s.client
                    .send(Workspace::Settings(settings::Command::SetChief(next)));
            }),
        );
    }
    panel = panel.child(provider_list);

    let info = state
        .providers
        .providers
        .iter()
        .find(|p| p.id == current_provider);
    let config = state
        .settings
        .providers
        .iter()
        .find(|p| p.id == current_provider);

    if let Some(models) = info.map(|p| &p.models).filter(|m| !m.is_empty()) {
        let chosen_model = config.map(|c| c.default_model.as_str()).unwrap_or("");
        let query = s.shell.model_query.text.trim();
        let search_input = ui::input(
            t,
            &s.shell.model_query,
            body_regular(),
            texts::SEARCH_MODELS.get(t.lang),
            texts::SEARCH_MODELS.get(t.lang),
        )
        .key(MODEL_SEARCH)
        .w_full()
        .on_edit(|s: &mut AppState| &mut s.shell.model_query);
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
            search_bar = search_bar.child(
                el().key("composer-model-search-clear")
                    .role("button")
                    .label(texts::CLEAR_SEARCH.get(t.lang))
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
                    .on_press(|s: &mut AppState| s.shell.model_query = TextEdit::default()),
            );
        }

        panel = panel
            .child(menu_divider(t))
            .child(menu_label(t, texts::MODEL.get(t.lang)))
            .child(el().w_full().px(4.0).pb(2.0).child(search_bar));

        let mut model_list = col()
            .w_full()
            .max_h(216.0)
            .gap(2.0)
            .scroll(rune::ScrollSpec::default());
        let mut shown_count = 0usize;

        let default_label = texts::OWN_MODEL.get(t.lang).to_owned();
        if query.is_empty() || matches_query(&default_label, query) {
            shown_count += 1;
            let selected = chosen_model.is_empty();
            let pid = current_provider.to_owned();
            model_list = model_list.child(
                menu_item(t, "composer-model-default", default_label.clone(), selected)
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
                    .on_press(move |s: &mut AppState| set_provider_model(s, &pid, "")),
            );
        }

        for model in models {
            if !query.is_empty() && !matches_query(model, query) {
                continue;
            }
            shown_count += 1;
            let selected = chosen_model == model;
            let pid = current_provider.to_owned();
            let chosen = model.clone();
            model_list = model_list.child(
                menu_item(
                    t,
                    format!("composer-model-{}", model.replace('/', "-")),
                    model.clone(),
                    selected,
                )
                .role("menuitemradio")
                .justify_between()
                .child(
                    text(model.clone())
                        .font(body_medium())
                        .color(b.text_primary)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate()
                        .a11y_hidden(),
                )
                .child(radio_dot(t, selected))
                .on_press(move |s: &mut AppState| set_provider_model(s, &pid, &chosen)),
            );
        }
        if shown_count == 0 {
            model_list = model_list.child(
                el().px(8.0).py(6.0).child(
                    text(texts::NO_MATCHING_MODELS.get(t.lang))
                        .font(body_medium())
                        .color(b.text_tertiary),
                ),
            );
        }
        panel = panel.child(model_list);
    }

    let reported_efforts = info.map(|p| p.efforts.as_slice()).unwrap_or(&[]);
    let levels = ui::effort_levels(reported_efforts);
    let current_effort = if !chief.effort.is_empty() {
        chief.effort.as_str()
    } else {
        config
            .map(|c| c.default_effort.as_str())
            .filter(|e| !e.is_empty())
            .unwrap_or("high")
    };
    let pid = current_provider.to_owned();
    panel = panel
        .child(menu_divider(t))
        .child(el().w_full().pt(4.0).child(ui::effort_slider(
            t,
            "composer-effort",
            &levels,
            current_effort,
            246.0,
            move |s: &mut AppState, effort: String| {
                let mut next = s.client.state().settings.chief.clone();
                next.effort = effort.clone();
                s.client
                    .send(Workspace::Settings(settings::Command::SetChief(next)));
                set_provider_effort(s, &pid, &effort);
            },
        )));

    let panel = ui::attach(
        panel,
        PROVIDER_TRIGGER,
        Side::Top,
        Align::End,
        ui::POPOVER_GAP,
    );
    ui::dismissable(panel, PROVIDER_TRIGGER, |s: &mut AppState, _| {
        s.shell.provider_open = false;
        s.shell.model_query = TextEdit::default();
    })
}

fn set_provider_model(s: &mut AppState, provider: &str, model: &str) {
    let existing = s
        .client
        .state()
        .settings
        .providers
        .iter()
        .find(|p| p.id == provider)
        .cloned()
        .unwrap_or_else(|| ProviderConfig {
            id: provider.to_owned(),
            enabled: true,
            ..ProviderConfig::default()
        });
    s.client
        .send(Workspace::Settings(settings::Command::SetProvider(
            ProviderConfig {
                default_model: model.to_owned(),
                ..existing
            },
        )));
}

fn set_provider_effort(s: &mut AppState, provider: &str, effort: &str) {
    let existing = s
        .client
        .state()
        .settings
        .providers
        .iter()
        .find(|p| p.id == provider)
        .cloned()
        .unwrap_or_else(|| ProviderConfig {
            id: provider.to_owned(),
            enabled: true,
            ..ProviderConfig::default()
        });
    s.client
        .send(Workspace::Settings(settings::Command::SetProvider(
            ProviderConfig {
                default_effort: effort.to_owned(),
                ..existing
            },
        )));
}

fn reply_strip(s: &AppState, t: &Tokens) -> Option<El> {
    let id = s.shell.reply_to.as_ref()?;
    let message = s.client.state().chat.messages.iter().find(|m| m.id == *id);
    let label = match message.map(|m| m.role) {
        Some(Role::Chief) => texts::REPLYING_TO_CHIEF,
        Some(Role::Owner) => texts::REPLYING_TO_YOU,
        None if s.ready => return None,
        None => texts::REPLYING,
    }
    .get(t.lang);
    let snippet = message.map(|message| {
        if message.audio.is_some() {
            texts::VOICE.get(t.lang).to_string()
        } else {
            let text = match message.role {
                Role::Chief => ui::plain(&message.text),
                Role::Owner => message.text.clone(),
            };
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        }
    });
    Some(
        row()
            .key("reply-strip")
            .w_full()
            .center_y()
            .gap(8.0)
            .mt(4.0)
            .mb(8.0)
            .ml(6.0)
            .pl(10.0)
            .pr(6.0)
            .border_sides([0.0, 0.0, 0.0, 2.0], t.board.border_button_hover)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(
                        text(label)
                            .font(ui::body_2_medium())
                            .color(t.board.text_primary),
                    )
                    .children(snippet.map(|snippet| {
                        text(snippet)
                            .font(ui::body_2_regular())
                            .color(t.board.text_secondary)
                            .truncate()
                    })),
            )
            .child(
                ui::close_button(
                    t,
                    "reply-close",
                    texts::CANCEL_REPLY.get(t.lang),
                    CloseSize::Xs,
                )
                .help(texts::CANCEL_REPLY.get(t.lang))
                .on_press(|s: &mut AppState| s.shell.reply_to = None),
            ),
    )
}
