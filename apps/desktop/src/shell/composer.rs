use mh_protocol::chat::{Command, Role};
use mh_protocol::{Command as Workspace, MessageId, UnixMs};
use rune::{El, TextEdit, Tx, auto_grow, col, row, text};

use super::{learning, picker, recording, texts, working};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{self, CloseSize, sans};

pub const COMPOSER: &str = "composer-input";
pub const COMPOSER_BOX: &str = "composer";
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

fn insert_hash(s: &mut AppState, tx: &mut Tx) {
    let edit = &mut s.shell.composer;
    let is_apart = edit.text.is_empty() || edit.text.ends_with(char::is_whitespace);
    edit.set_caret(edit.text.len());
    edit.insert(if is_apart { "#" } else { " #" });
    tx.focus(COMPOSER, false);
    picker::reopen(s);
}

fn send(s: &mut AppState, tx: &mut Tx) {
    let content = s.shell.composer.text.trim().to_string();
    if content.is_empty() || !can_send(s, tx) {
        return;
    }
    let reply_to = take_reply(s);
    s.client.send(Workspace::Chat(Command::Send {
        text: content,
        reply_to,
    }));
    s.shell.composer = TextEdit::default();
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
    let content = col().pt(6.0).gap(20.0);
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
        .on_input_change(|s: &mut AppState, _: &mut Tx| picker::refresh(s))
        .on_input_selection(|s: &mut AppState, _: &mut Tx| picker::follow_caret(s))
        .on_input_key(picker::on_key)
        .on_focus_change(picker::follow_focus)
        .on_submit(send);
    let prompt = ui::with_tokens(t, prompt, &s.shell.composer);
    card.child(
        content
            .child(
                row()
                    .w_full()
                    .px(6.0)
                    .child(auto_grow(prompt, 1, MAX_LINES)),
            )
            .child(toolbar(t)),
    )
}

fn toolbar(t: &Tokens) -> El {
    row()
        .w_full()
        .center_y()
        .justify_between()
        .gap(8.0)
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(
                    ui::composer_add(t, "composer-add", texts::INSERT_PROJECT.get(t.lang))
                        .on_press(insert_hash),
                )
                .child(
                    text(texts::AUTO_ROUTE.get(t.lang))
                        .font(ui::body_medium())
                        .color(t.board.text_secondary),
                ),
        )
        .child(
            row()
                .center_y()
                .gap(8.0)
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
