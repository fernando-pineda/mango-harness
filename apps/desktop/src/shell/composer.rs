use std::rc::Rc;

use mh_protocol::chat::{Command, Role};
use mh_protocol::settings::{self, Chief, ProviderConfig};
use mh_protocol::{Command as Workspace, MessageId, UnixMs};
use rune::{Align, El, Side, TextEdit, Tx, auto_grow, col, row, text};

use super::{attachments, learning, picker, recording, texts, watchers, working};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::provider_picker::{self, PickerLabels, PickerSpec, TriggerStyle};
use crate::ui::{self, CloseSize, sans};

pub const COMPOSER: &str = "composer-input";
pub const COMPOSER_AREA: &str = "chief-composer-area";
pub const COMPOSER_BOX: &str = "composer";
pub const COMPOSER_SEND: &str = "composer-send";
pub const COMPOSER_STOP: &str = "composer-stop";
pub const CHIEF_SUBAGENTS_KEY: &str = "chief-composer-subagents";
const CHIEF_SUBAGENTS_POPOVER_KEY: &str = "chief-subagents-popover";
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
    let target = attachments::ComposerTarget::Chief;
    let content = s.shell.composer.text.trim().to_string();
    if s.shell.attachments.has_uploading(&target) {
        s.notify(texts::ATTACHMENTS_UPLOADING.get(s.lang()), tx);
        return;
    }
    let attached = s.shell.attachments.ready(&target);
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
    s.shell.attachments.clear_staged(&target);
    tx.focus(COMPOSER, false);
    s.shell.picker = None;
    s.shell.dismissed_query = None;
    tx.scroll_to_bottom("chat-scroll");
}

fn stop(s: &mut AppState, tx: &mut Tx) {
    if !can_send(s, tx) {
        return;
    }
    s.client.send(Workspace::Chat(Command::Stop));
    tx.focus(COMPOSER, false);
}

fn shows_stop(s: &AppState) -> bool {
    s.client.state().chat.chief_busy && !s.disconnected()
}

fn has_steer_draft(s: &AppState) -> bool {
    let target = attachments::ComposerTarget::Chief;
    !s.shell.composer.text.trim().is_empty() || !s.shell.attachments.ready(&target).is_empty()
}
pub fn area(s: &AppState, now: UnixMs) -> El {
    let t = s.tokens();
    let mut composer = composer(s, &t);
    if let Some(open) = s
        .shell
        .picker
        .as_ref()
        .filter(|p| p.target == picker::PickerTarget::Chief)
    {
        composer = composer.portal(ui::POPOVERS, picker::view(s, &t, open));
    }
    let mut left = row().min_w(0.0).items_start().gap(12.0).shrink();
    if learning::visible(s) {
        left = left.child(learning::indicator(s, &t, now));
    }
    let waits_at_startup = s.startup_notice.is_some() && s.client.queued().next().is_some();
    if s.link_lost && (s.disconnected() || waits_at_startup) {
        let notice = match s.client.outdated() {
            Some(outdated) => outdated.text(t.lang).replace('\n', " "),
            None => texts::OFFLINE.get(t.lang).into(),
        };
        left = left.child(connection_notice(&t, notice).shrink().min_w(0.0));
    } else if s.shell.working.shown {
        left = left.child(working::line(s, &t));
    }
    let subagents = crate::panel::progress::build_chief_subagents(
        t.lang,
        &s.client.state().chat.chief_subagents,
        now,
    );
    let animated = s.frozen_now.is_none() && !s.disconnected();
    let (rev, step) = s.shell.working.agent_spinner_live();
    let chief_subagents_pill = subagents.map(|sub| {
        let open = s.shell.chief_subagents_open;
        let mut pill = ui::subagents_pill(
            &t,
            CHIEF_SUBAGENTS_KEY,
            sub.label.clone(),
            sub.active_count,
            sub.any_failed,
            open,
            rev,
            step,
            animated,
        )
        .mb(8.0)
        .on_press(|s: &mut AppState| {
            s.shell.watchers_open = false;
            s.shell.learning_open = false;
            s.shell.chief_subagents_open = !s.shell.chief_subagents_open;
        });
        if open {
            let panel = ui::subagents_popover(
                &t,
                ui::SubagentsPopoverSpec {
                    key: CHIEF_SUBAGENTS_POPOVER_KEY,
                    title: &sub.title,
                    minimize_label: crate::panel::texts::MINIMIZE_SUBAGENTS.get(t.lang),
                    active_count: sub.active_count,
                    any_failed: sub.any_failed,
                    items: &sub.items,
                },
                rev,
                step,
                animated,
                |s: &mut AppState| s.shell.chief_subagents_open = false,
            );
            let panel = ui::attach(panel, CHIEF_SUBAGENTS_KEY, Side::Top, Align::End, 10.0);
            let panel = ui::dismissable(panel, CHIEF_SUBAGENTS_KEY, |s: &mut AppState, _| {
                s.shell.chief_subagents_open = false;
            });
            pill = pill.portal(ui::POPOVERS, panel);
        }
        pill
    });
    let right = row()
        .center_y()
        .gap(6.0)
        .shrink()
        .children(chief_subagents_pill)
        .child(watchers::indicator(s, &t));
    let status = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(12.0)
        .child(left)
        .child(right);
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
    if let Some(active) = recording::active_for(s, &recording::RecordingTarget::Chief) {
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
                .children(shows_stop(s).then(|| {
                    ui::composer_stop(t, COMPOSER_STOP, texts::STOP.get(t.lang), false)
                        .on_press(stop)
                }))
                .children((!shows_stop(s) || has_steer_draft(s)).then(|| {
                    ui::composer_send(t, COMPOSER_SEND, texts::SEND_MESSAGE.get(t.lang), false)
                        .on_press(send)
                })),
        )
}

fn provider_trigger(s: &AppState, t: &Tokens) -> El {
    let state = s.client.state();
    let chief = &state.settings.chief;
    let provider_id = ui::canonical_provider_id(&chief.provider);
    let selected_model = state
        .settings
        .providers
        .iter()
        .find(|p| ui::canonical_provider_id(&p.id) == provider_id)
        .map(|p| p.default_model.as_str())
        .unwrap_or("");
    let pid_model = provider_id.to_owned();
    let pid_effort = provider_id.to_owned();
    provider_picker::build(PickerSpec {
        state,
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
        trigger_key: PROVIDER_TRIGGER,
        menu_key: PROVIDER_MENU,
        search_key: MODEL_SEARCH,
        item_prefix: "composer",
        style: TriggerStyle::Compact,
        side: Side::Top,
        align: Align::End,
        open: s.shell.provider_open,
        provider_id,
        selected_model,
        selected_effort: &chief.effort,
        query: &s.shell.model_query,
        on_toggle: Rc::new(|s: &mut AppState| {
            s.shell.provider_open = !s.shell.provider_open;
            if !s.shell.provider_open {
                s.shell.model_query = TextEdit::default();
            }
        }),
        on_close: Rc::new(|s: &mut AppState| {
            s.shell.provider_open = false;
            s.shell.model_query = TextEdit::default();
        }),
        query_mut: Rc::new(|s: &mut AppState| &mut s.shell.model_query),
        on_clear_query: Rc::new(|s: &mut AppState| s.shell.model_query = TextEdit::default()),
        on_provider: Rc::new(|s: &mut AppState, chosen: String| {
            let canonical = ui::canonical_provider_id(&chosen).to_owned();
            let state = s.client.state();
            let next_model = state
                .settings
                .providers
                .iter()
                .find(|p| ui::canonical_provider_id(&p.id) == canonical)
                .map(|p| p.default_model.as_str())
                .unwrap_or("");
            let provider_info = state
                .providers
                .providers
                .iter()
                .find(|p| ui::canonical_provider_id(&p.id) == canonical);
            let mut next: Chief = state.settings.chief.clone();
            next.effort = mh_protocol::providers::reconcile_effort_for(
                provider_info,
                next_model,
                &next.effort,
            )
            .unwrap_or_default();
            next.provider = canonical;
            s.shell.model_query = TextEdit::default();
            s.client
                .send(Workspace::Settings(settings::Command::SetChief(next)));
        }),
        on_model: Rc::new(move |s: &mut AppState, model: String| {
            set_provider_model(s, &pid_model, &model);
        }),
        on_effort: Rc::new(move |s: &mut AppState, effort: String| {
            let mut next = s.client.state().settings.chief.clone();
            next.effort = effort.clone();
            s.client
                .send(Workspace::Settings(settings::Command::SetChief(next)));
            set_provider_effort(s, &pid_effort, &effort);
        }),
    })
}

fn set_provider_model(s: &mut AppState, provider: &str, model: &str) {
    let canonical = ui::canonical_provider_id(provider).to_owned();
    let state = s.client.state();
    let provider_info = state
        .providers
        .providers
        .iter()
        .find(|p| ui::canonical_provider_id(&p.id) == canonical);
    let cur_effort = state.settings.chief.effort.clone();
    let reconciled =
        mh_protocol::providers::reconcile_effort_for(provider_info, model, &cur_effort)
            .unwrap_or_default();
    let effort_changed = reconciled != cur_effort;
    let existing = state
        .settings
        .providers
        .iter()
        .find(|p| ui::canonical_provider_id(&p.id) == canonical)
        .cloned()
        .unwrap_or_else(|| ProviderConfig {
            id: canonical.clone(),
            enabled: true,
            ..ProviderConfig::default()
        });
    let mut next_cfg = ProviderConfig {
        id: canonical,
        default_model: model.to_owned(),
        ..existing
    };
    if effort_changed {
        next_cfg.default_effort = reconciled.clone();
    }
    s.client
        .send(Workspace::Settings(settings::Command::SetProvider(
            next_cfg,
        )));
    if effort_changed {
        let mut next_chief = s.client.state().settings.chief.clone();
        next_chief.effort = reconciled;
        s.client
            .send(Workspace::Settings(settings::Command::SetChief(next_chief)));
    }
}

fn set_provider_effort(s: &mut AppState, provider: &str, effort: &str) {
    let canonical = ui::canonical_provider_id(provider).to_owned();
    let existing = s
        .client
        .state()
        .settings
        .providers
        .iter()
        .find(|p| ui::canonical_provider_id(&p.id) == canonical)
        .cloned()
        .unwrap_or_else(|| ProviderConfig {
            id: canonical.clone(),
            enabled: true,
            ..ProviderConfig::default()
        });
    s.client
        .send(Workspace::Settings(settings::Command::SetProvider(
            ProviderConfig {
                id: canonical,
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
