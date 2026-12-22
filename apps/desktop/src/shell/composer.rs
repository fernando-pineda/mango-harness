use mh_protocol::chat::{Command, Role};
use mh_protocol::{Command as Workspace, MessageId, UnixMs};
use rune::{Cursor, El, TextEdit, Tx, auto_grow, col, el, icon, row, text, text_input};

use super::{learning, picker, recording, texts};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{self, CloseSize, icons, sans};

pub const COMPOSER: &str = "composer-input";
pub const COMPOSER_BOX: &str = "composer";

pub fn set_text(s: &mut AppState, content: impl Into<String>, tx: &mut Tx) {
    s.shell.composer.replace_text_recorded(content);
    tx.focus(COMPOSER, false);
}

pub fn joined(first: &str, second: &str) -> String {
    [first, second]
        .into_iter()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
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
    let mut content = s.shell.composer.text.clone();
    if !content.is_empty() && !content.ends_with(char::is_whitespace) {
        content.push(' ');
    }
    content.push('#');
    set_text(s, content, tx);
    picker::refresh(s);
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
    tx.scroll_to_bottom("chat-scroll");
}

pub fn area(s: &AppState, now: UnixMs) -> El {
    let t = s.tokens();
    let mut wrap = col().child(composer(s, &t));
    if let Some(open) = &s.shell.picker {
        wrap = wrap.child(picker::view(s, &t, open));
    }
    let mut area = col().w_full();
    let waits_at_startup = s.startup_notice.is_some() && s.client.queued().next().is_some();
    if s.disconnected() || waits_at_startup {
        area = area.child(connection_notice(&t));
    }
    if learning::visible(s) {
        area = area.child(learning::indicator(s, &t));
    }
    area = area.child(wrap);
    if s.shell.learning_open {
        area = area.child(learning::popover(s, &t, now));
    }
    area
}

fn connection_notice(t: &Tokens) -> El {
    row()
        .key("connection-notice")
        .role("status")
        .label(texts::OFFLINE.get(t.lang))
        .h(24.0)
        .mb(8.0)
        .pl(4.0)
        .gap(7.0)
        .center_y()
        .child(ui::dot(t.amber, 5.0))
        .child(
            text(texts::OFFLINE.get(t.lang))
                .font(sans(11.0, 400.0, 14.0, 0.0))
                .color(t.muted)
                .a11y_hidden(),
        )
}

fn composer(s: &AppState, t: &Tokens) -> El {
    let mut card = col()
        .key(COMPOSER_BOX)
        .pt(15.0)
        .pr(15.0)
        .pb(12.0)
        .pl(17.0)
        .gap(8.0)
        .radius(18.0)
        .fill(t.composer)
        .border(1.0, t.composer_border)
        .focus_within_ring(3.0, 0.0, t.focus_ring);
    if let Some(strip) = reply_strip(s, t) {
        card = card.child(strip);
    }
    if let Some(active) = &s.shell.recording {
        return card
            .child(recording::strip(t, active))
            .child(recording::footer(t));
    }
    card.child(
        row().w_full().min_h(28.0).items_start().child(auto_grow(
            text_input(&s.shell.composer, sans(13.5, 400.0, 21.33, 0.0))
                .key(COMPOSER)
                .label(texts::MESSAGE.get(t.lang))
                .placeholder(texts::PLACEHOLDER.get(t.lang), t.muted)
                .wrap_anywhere()
                .color(t.text)
                .caret_color(t.blue)
                .selection_color(t.blue.alpha(0.28))
                .w_full()
                .on_edit(|s: &mut AppState| &mut s.shell.composer)
                .on_input_change(|s: &mut AppState, _: &mut Tx| picker::refresh(s))
                .on_input_key(picker::on_key)
                .on_submit(send),
            1,
            4,
        )),
    )
    .child(toolbar(t))
}

fn toolbar(t: &Tokens) -> El {
    row()
        .w_full()
        .h(30.0)
        .center_y()
        .justify_between()
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(
                    ui::icon_button(
                        t,
                        "composer-add",
                        texts::INSERT_PROJECT.get(t.lang),
                        &icons::PLUS,
                        16.0,
                        24.0,
                    )
                    .radius(12.0)
                    .on_press(insert_hash),
                )
                .child(
                    text(texts::AUTO_ROUTE.get(t.lang))
                        .font(sans(11.0, 400.0, 16.0, 0.01))
                        .color(t.muted),
                ),
        )
        .child(
            row()
                .center_y()
                .gap(6.0)
                .child(
                    ui::icon_button(
                        t,
                        "composer-mic",
                        texts::SEND_AUDIO.get(t.lang),
                        &icons::MIC,
                        16.0,
                        28.0,
                    )
                    .radius(14.0)
                    .on_press(recording::start),
                )
                .child(
                    el().key("composer-send")
                        .role("button")
                        .label(texts::SEND_MESSAGE.get(t.lang))
                        .help(texts::SEND.get(t.lang))
                        .size(30.0, 30.0)
                        .center()
                        .radius(15.0)
                        .fill(t.blue_btn)
                        .hover_brightness(1.08)
                        .press_scale(0.95)
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .focus_ring(2.0, 2.0, t.blue)
                        .child(icon(&icons::SEND, 18.0).color(t.blue_btn_text))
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
            message
                .text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        }
    });
    Some(
        row()
            .key("reply-strip")
            .w_full()
            .min_h(30.0)
            .center_y()
            .gap(8.0)
            .mt(-2.0)
            .mb(9.0)
            .py(2.0)
            .pl(12.0)
            .border_sides([0.0, 0.0, 0.0, 2.0], t.line_strong)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(
                        text(label)
                            .font(sans(10.5, 600.0, 14.0, 0.002))
                            .color(t.text_2),
                    )
                    .children(snippet.map(|snippet| {
                        text(snippet)
                            .font(sans(11.0, 400.0, 15.0, 0.0))
                            .color(t.muted)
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
