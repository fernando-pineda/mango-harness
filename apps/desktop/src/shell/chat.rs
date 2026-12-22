use mh_i18n::{Lang, Text};
use mh_protocol::agents::{Agent, AgentAvatar};
use mh_protocol::chat::{Audio, Command, Message, Role};
use mh_protocol::{Command as Workspace, MessageId, UnixMs};
use rune::{
    Align, Cursor, El, Icon, Key, KeyEvent, ScrollSpec, Side, TextEdit, Tx, auto_grow, col, el,
    icon, row, text, text_input,
};

use super::composer::{self, COMPOSER};
use super::{texts, time};
use crate::app::{AppState, Drawer};
use crate::avatar;
use crate::theme::Tokens;
use crate::ui::{self, Button, ButtonKind, ButtonSize, LinkButton, LinkKind, icons, mono, sans};

pub const COLUMN_W: f32 = 724.0;
const CONTENT_W: f32 = 652.0;
const WAITING_OPACITY: f32 = 0.6;
const VOICE_WAVE: [f32; 20] = [
    5.0, 8.0, 13.0, 7.0, 16.0, 10.0, 6.0, 14.0, 19.0, 9.0, 6.0, 12.0, 17.0, 8.0, 5.0, 11.0, 15.0,
    7.0, 10.0, 6.0,
];

pub struct Editing {
    pub id: MessageId,
    pub draft: TextEdit,
}

impl Editing {
    pub fn new(id: MessageId, text: String) -> Self {
        Self {
            id,
            draft: TextEdit::new(text),
        }
    }
}

fn has_unsaved_edit(s: &AppState) -> bool {
    s.shell.editing.as_ref().is_some_and(|editing| {
        let messages = &s.client.state().chat.messages;
        messages
            .iter()
            .any(|m| m.id == editing.id && m.text != editing.draft.text)
    })
}

pub fn forget_orphan_edit(s: &mut AppState) {
    let messages = &s.client.state().chat.messages;
    let is_orphan = |editing: &Editing| messages.iter().all(|m| m.id != editing.id);
    if s.ready && s.shell.editing.as_ref().is_some_and(is_orphan) {
        s.shell.editing = None;
    }
}

pub fn stream(s: &AppState, now: UnixMs) -> El {
    let t = s.tokens();
    let messages = &s.client.state().chat.messages;
    let waiting: Vec<Message> = s
        .client
        .queued()
        .filter_map(|command| unanswered(command, now))
        .collect();
    let total = messages.len() + waiting.len();
    if total == 0 {
        return if s.ready {
            welcome(&t)
        } else {
            starting(&t, s.startup_notice.as_deref())
        };
    }
    let mut column = col()
        .key("chat-messages")
        .role("list")
        .label(texts::CONVERSATION.get(t.lang))
        .focus_group()
        .w_full()
        .max_w(COLUMN_W)
        .px(36.0);
    let today = time::day(now, s.local_time(now));
    let mut last_day = None;
    for (index, message) in messages.iter().enumerate() {
        let local = s.local_time(message.at);
        let day = time::day(message.at, local);
        if last_day.replace(day) != Some(day) {
            column = column.child(
                text(time::date_marker(t.lang, local, today - day))
                    .font(sans(11.0, 400.0, 16.0, 0.02))
                    .color(t.muted)
                    .self_center()
                    .mb(16.0),
            );
        }
        let gap = match message.role {
            Role::Owner => 14.0,
            Role::Chief if index + 1 < total => 22.0,
            Role::Chief => 0.0,
        };
        let last = index + 1 == messages.len();
        column = column.child(bubble(s, &t, message).focus_selected(last).mb(gap));
    }
    for (index, message) in waiting.iter().enumerate() {
        column = column.child(waiting_bubble(s, &t, index, message));
    }
    col()
        .key("chat-scroll")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .items_center()
        .pt(28.0)
        .pb(8.0)
        .scroll(ScrollSpec::stick_bottom())
        .child(column)
}

fn unanswered(command: &Workspace, now: UnixMs) -> Option<Message> {
    let (text, audio) = match command {
        Workspace::Chat(Command::Send { text, .. }) => (text.clone(), None),
        Workspace::Chat(Command::SendAudio { duration_ms, .. }) => {
            let audio = Audio {
                duration_ms: *duration_ms,
                transcript: None,
            };
            (String::new(), Some(audio))
        }
        _ => return None,
    };
    Some(Message {
        id: MessageId::new(),
        role: Role::Owner,
        text,
        at: now,
        routed: Vec::new(),
        reply_to: None,
        audio,
        error: None,
    })
}

fn list_item(t: &Tokens, key: String, label: String) -> El {
    col()
        .key(key)
        .role("listitem")
        .label(label)
        .w_full()
        .radius(8.0)
        .focusable(true)
        .focus_ring(2.0, 4.0, t.blue)
}

fn waiting_bubble(s: &AppState, t: &Tokens, index: usize, message: &Message) -> El {
    let label = texts::waiting_message(t.lang, &plain_text(t.lang, message));
    let mut item = list_item(t, format!("waiting-{index}"), label)
        .items_end()
        .mb(14.0)
        .child(owner_bubble(t, message).opacity(WAITING_OPACITY));
    if !s.client.online() {
        item = item.child(
            text(texts::WAITING.get(t.lang))
                .font(sans(11.0, 400.0, 16.0, 0.006))
                .color(t.muted)
                .mt(4.0)
                .a11y_hidden(),
        );
    }
    item
}

fn bubble(s: &AppState, t: &Tokens, message: &Message) -> El {
    let (id, focused) = (message.id.clone(), message.id.clone());
    let content = plain_text(t.lang, message);
    let label = match message.role {
        Role::Owner => texts::your_message(t.lang, &content),
        Role::Chief => {
            let chief = &s.client.state().settings.chief.name;
            texts::message_from(t.lang, chief, &content)
        }
    };
    let shown = s.shell.active_message.as_ref() == Some(&message.id)
        || s.shell.pinned_actions.contains(&message.id);
    let mut item = list_item(t, format!("msg-{id}"), label)
        .on_focus_within_change(move |s: &mut AppState, inside, _| {
            s.shell.touch_message(&focused, inside);
        })
        .on_hover_change(move |s: &mut AppState, inside, _| s.shell.touch_message(&id, inside));
    if let Some(editing) = s.shell.editing.as_ref().filter(|e| e.id == message.id) {
        return item.items_end().child(editor(t, editing));
    }
    match message.role {
        Role::Owner => {
            item = item
                .items_end()
                .child(owner_bubble(t, message))
                .children(failure(t, message));
            if shown {
                item = item.child(actions(s, t, message).pr(1.0));
            }
        }
        Role::Chief => {
            item = item.items_start().child(chief_head(s, t)).child(
                text(message.text.clone())
                    .font(sans(13.5, 400.0, 22.275, 0.001))
                    .color(t.text)
                    .max_w(632.0)
                    .wrap()
                    .wrap_anywhere()
                    .selectable(true),
            );
            item = item.children(failure(t, message));
            if shown {
                item = item.child(actions(s, t, message));
            }
            let routed: Vec<&Agent> = message
                .routed
                .iter()
                .filter_map(|id| s.client.state().agents.agents.iter().find(|a| a.id == *id))
                .collect();
            if !routed.is_empty() {
                item = item.child(routing(s, t, message, &routed));
            }
        }
    }
    item
}

fn failure(t: &Tokens, message: &Message) -> Option<El> {
    let error = message.error.as_ref()?;
    Some(
        text(error.clone())
            .key(format!("msg-{}-error", message.id))
            .role("alert")
            .font(sans(11.5, 400.0, 17.0, 0.0))
            .color(t.red)
            .max_w(632.0)
            .mt(4.0)
            .wrap()
            .wrap_anywhere(),
    )
}

fn owner_bubble(t: &Tokens, message: &Message) -> El {
    let bubble = row()
        .max_w(CONTENT_W * 0.82)
        .pt(11.0)
        .px(15.0)
        .pb(12.0)
        .corners([16.0, 16.0, 5.0, 16.0])
        .fill(t.bubble);
    let Some(audio) = &message.audio else {
        return bubble.child(
            text(message.text.clone())
                .font(sans(13.5, 400.0, 21.06, 0.001))
                .color(t.text)
                .wrap()
                .wrap_anywhere()
                .shrink()
                .selectable(true),
        );
    };
    let mut wave = row().h(18.0).center_y().gap(2.0).a11y_hidden();
    for height in VOICE_WAVE {
        wave = wave.child(el().size(2.0, height).radius(1.0).fill(t.muted.alpha(0.6)));
    }
    bubble
        .key("voice")
        .role("img")
        .label(texts::VOICE.get(t.lang))
        .center_y()
        .gap(8.0)
        .child(icon(&icons::MIC, 14.0).color(t.text))
        .child(wave)
        .child(
            text(time::elapsed(u64::from(audio.duration_ms) / 1000))
                .font(mono(10.5, 400.0, 15.0, -0.02))
                .color(t.muted),
        )
}

fn chief_head(s: &AppState, t: &Tokens) -> El {
    let chief = &s.client.state().settings.chief;
    row()
        .pin(None, Some(1.0), None, None)
        .right_frac(1.0)
        .mr(10.0)
        .h(21.0)
        .center_y()
        .gap(5.0)
        .child(avatar::chief(&chief.avatar, 20.0))
        .child(
            text(chief.name.clone())
                .font(sans(11.5, 600.0, 20.0, -0.004))
                .color(t.text_2),
        )
}

fn plain_text(lang: Lang, message: &Message) -> String {
    match &message.audio {
        Some(audio) => audio
            .transcript
            .clone()
            .unwrap_or_else(|| texts::VOICE.get(lang).into()),
        None => message.text.clone(),
    }
}

fn actions(s: &AppState, t: &Tokens, message: &Message) -> El {
    let id = &message.id;
    let content = plain_text(t.lang, message);
    let copied = content.clone();
    let mut group = row()
        .key("actions")
        .role("group")
        .label(texts::MESSAGE_ACTIONS.get(t.lang))
        .mt(2.0)
        .h(24.0)
        .px(6.0)
        .center_y()
        .gap(12.0)
        .child(action(t, id, "copy", texts::COPY, &icons::COPY).on_press(
            move |s: &mut AppState, tx: &mut Tx| {
                tx.copy(copied.clone());
                s.notify(texts::COPIED.get(s.lang()), tx);
            },
        ));
    if message.role == Role::Owner && message.audio.is_none() {
        let editing = message.clone();
        group = group.child(action(t, id, "edit", texts::EDIT, &icons::EDIT).on_press(
            move |s: &mut AppState, tx: &mut Tx| {
                if !has_unsaved_edit(s) {
                    s.shell.editing = Some(Editing::new(editing.id.clone(), editing.text.clone()));
                }
                tx.focus_when_shown("msg-edit-input", false);
            },
        ));
    }
    let replied = id.clone();
    group = group.child(
        action(t, id, "reply", texts::REPLY, &icons::REPLY).on_press(
            move |s: &mut AppState, tx: &mut Tx| {
                s.shell.reply_to = Some(replied.clone());
                tx.focus(COMPOSER, false);
            },
        ),
    );
    if message.role == Role::Chief {
        let regenerated = id.clone();
        group = group.child(
            action(t, id, "regen", texts::REGENERATE, &icons::REGENERATE).on_press(
                move |s: &mut AppState| {
                    s.client.send(Workspace::Chat(Command::Regenerate {
                        id: regenerated.clone(),
                    }));
                },
            ),
        );
    }
    let more = id.clone();
    let more_key = format!("msg-{id}-more");
    let mut trigger = ui::icon_button(
        t,
        more_key.clone(),
        texts::MORE.get(t.lang),
        &icons::MORE,
        16.0,
        24.0,
    )
    .ml(-6.0)
    .expanded(s.shell.more.as_ref() == Some(id))
    .on_press(move |s: &mut AppState, tx: &mut Tx| {
        if s.shell.more.is_some() {
            s.shell.close_more();
        } else {
            s.shell.more = Some(more.clone());
            tx.focus_when_shown("msg-more-quote", false);
        }
    });
    if s.shell.more.as_ref() == Some(id) {
        trigger = trigger.portal(ui::POPOVERS, more_menu(t, &more_key, content));
    }
    group.child(trigger)
}

fn more_menu(t: &Tokens, trigger: &str, content: String) -> El {
    let quote = content.clone();
    let item = |key: &str, label: Text| {
        let label = label.get(t.lang);
        ui::menu_item(t, key, label, false).h(28.0).child(
            text(label)
                .font(sans(11.5, 400.0, 16.0, 0.0))
                .color(t.text_2)
                .group_color(t.text)
                .a11y_hidden(),
        )
    };
    let menu = ui::popover_surface(t, "msg-more", texts::MORE.get(t.lang), 10.0)
        .role("menu")
        .focus_group()
        .padding(5.0)
        .gap(1.0)
        .child(
            item("msg-more-quote", texts::COPY_QUOTE)
                .role("menuitem")
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    tx.copy(quoted(&quote));
                    s.shell.close_more();
                    s.notify(texts::COPIED.get(s.lang()), tx);
                }),
        )
        .child(
            item("msg-more-reuse", texts::REUSE)
                .role("menuitem")
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.shell.close_more();
                    let draft = composer::joined(&s.shell.composer.text, &content);
                    composer::set_text(s, draft, tx);
                }),
        );
    ui::dismissable(menu, trigger, |s: &mut AppState, _| s.shell.close_more()).anchored(
        trigger.to_string(),
        Side::Bottom,
        Align::Start,
        4.0,
    )
}

fn quoted(content: &str) -> String {
    content
        .lines()
        .map(|line| format!("> {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn action(t: &Tokens, id: &str, name: &str, label: Text, glyph: &'static Icon) -> El {
    LinkButton::new(format!("msg-{id}-{name}"), label.get(t.lang))
        .kind(LinkKind::Secondary)
        .size(ButtonSize::Xs)
        .leading_icon(glyph)
        .build(t)
}

fn routing(s: &AppState, t: &Tokens, message: &Message, agents: &[&Agent]) -> El {
    let label = row()
        .h(24.0)
        .center_y()
        .gap(4.0)
        .child(icon(&icons::ROUTED, 14.0).color(t.muted.alpha(0.85)))
        .child(
            text(texts::ROUTED.get(t.lang))
                .font(sans(11.0, 400.0, 24.0, 0.006))
                .color(t.muted),
        );
    let mut chips = row()
        .grow(1.0)
        .min_w(0.0)
        .flex_wrap()
        .center_y()
        .gaps(4.0, 6.0);
    for agent in agents {
        let open = Drawer::Inspector(agent.id.clone());
        let active = s.nav.drawer.as_ref() == Some(&open);
        chips = chips.child(
            row()
                .key(format!("route-{}-{}", message.id, agent.id))
                .role("button")
                .label(texts::open_agent(t.lang, &agent.name, &agent.folder))
                .h(24.0)
                .pl(6.0)
                .pr(9.0)
                .gap(5.0)
                .center_y()
                .radius(7.0)
                .border(1.0, if active { t.line_strong } else { t.line })
                .fill(if active {
                    t.selected
                } else {
                    rune::Color::TRANSPARENT
                })
                .hover(t.hover)
                .hover_border(t.line_strong)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 2.0, t.blue)
                .child(avatar::agent(&agent.avatar, 16.0))
                .child(
                    text(agent.name.clone())
                        .font(sans(11.0, 600.0, 16.0, -0.004))
                        .color(t.text)
                        .a11y_hidden(),
                )
                .child(
                    text(format!("#{}", agent.folder))
                        .font(mono(9.5, 400.0, 14.0, -0.025))
                        .color(t.muted)
                        .a11y_hidden(),
                )
                .on_press(move |s: &mut AppState| s.nav.drawer = Some(open.clone())),
        );
    }
    row()
        .w_full()
        .max_w(CONTENT_W)
        .mt(8.0)
        .items_start()
        .gap(9.0)
        .child(label)
        .child(chips)
}

fn editor(t: &Tokens, editing: &Editing) -> El {
    col()
        .w_full()
        .max_w(560.0)
        .pt(10.0)
        .px(12.0)
        .pb(8.0)
        .corners([14.0, 14.0, 5.0, 14.0])
        .fill(t.bubble)
        .child(auto_grow(
            text_input(&editing.draft, sans(13.5, 400.0, 21.06, 0.001))
                .key("msg-edit-input")
                .wrap_anywhere()
                .label(texts::EDIT_MESSAGE.get(t.lang))
                .color(t.text)
                .caret_color(t.blue)
                .selection_color(t.blue.alpha(0.28))
                .w_full()
                .on_edit_opt(|s: &mut AppState| s.shell.editing.as_mut().map(|e| &mut e.draft))
                .on_submit(save_edit)
                .on_input_key(|s: &mut AppState, ev: &KeyEvent, _: &mut Tx| {
                    let cancel = ev.key == Key::Escape;
                    if cancel {
                        s.shell.editing = None;
                    }
                    cancel
                }),
            2,
            6,
        ))
        .child(
            row()
                .mt(8.0)
                .justify_end()
                .gap(4.0)
                .child(
                    Button::new("msg-edit-cancel", texts::CANCEL.get(t.lang))
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Xs)
                        .build(t)
                        .on_press(|s: &mut AppState| s.shell.editing = None),
                )
                .child(
                    Button::new("msg-edit-save", texts::SAVE.get(t.lang))
                        .size(ButtonSize::Xs)
                        .build(t)
                        .on_press(save_edit),
                ),
        )
}

fn save_edit(s: &mut AppState, _: &mut Tx) {
    let Some(editing) = &s.shell.editing else {
        return;
    };
    let text = editing.draft.text.trim().to_string();
    if text.is_empty() {
        return;
    }
    let id = editing.id.clone();
    s.client.send(Workspace::Chat(Command::Edit { id, text }));
    s.shell.editing = None;
}

fn starting(t: &Tokens, notice: Option<&str>) -> El {
    col()
        .key("chat-starting")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .center()
        .px(36.0)
        .children(notice.map(|notice| {
            text(notice.to_string())
                .role("status")
                .font(sans(13.5, 400.0, 22.275, 0.0))
                .color(t.muted)
                .max_w(430.0)
                .wrap()
                .align(Align::Center)
        }))
}

fn welcome(t: &Tokens) -> El {
    let art = AgentAvatar {
        shape: "beto".into(),
        color: String::new(),
    };
    col()
        .key("chat-welcome")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .items_center()
        .justify_center()
        .px(36.0)
        .pb(34.0)
        .child(el().mb(20.0).child(avatar::agent(&art, 58.0)))
        .child(
            text(texts::WELCOME.get(t.lang))
                .font(sans(26.0, 600.0, 31.2, -0.025))
                .color(t.text),
        )
        .child(
            text(texts::WELCOME_ABOUT.get(t.lang))
                .font(sans(13.5, 400.0, 22.275, 0.0))
                .color(t.muted)
                .mt(10.0)
                .max_w(430.0)
                .wrap()
                .align(Align::Center),
        )
        .child(
            row()
                .mt(18.0)
                .center_y()
                .gap(8.0)
                .child(
                    el().px(7.0).py(3.0).radius(5.0).fill(t.chip).child(
                        text("#kinal-web")
                            .font(mono(10.5, 400.0, 15.2, 0.0))
                            .color(t.text_2),
                    ),
                )
                .child(
                    text(texts::ASSIGNS.get(t.lang))
                        .font(sans(11.5, 400.0, 16.7, 0.0))
                        .color(t.muted),
                ),
        )
}
