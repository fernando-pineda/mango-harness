use std::hash::{DefaultHasher, Hash, Hasher};

use mh_i18n::{Lang, Text};
use mh_protocol::agents::Agent;
use mh_protocol::chat::{Audio, Command, Message, Role};
use mh_protocol::{Command as Workspace, MessageId, UnixMs};
use rune::{
    Align, Cx, El, GrowthSpec, Icon, Key, KeyEvent, ScrollSpec, Side, TextEdit, Tx, auto_grow, col,
    el, icon, memo, row, text,
};

use super::composer::{self, COMPOSER};
use super::{attachments, mentions, picker, texts, time};
use crate::app::{AppState, Drawer};
use crate::avatar;
use crate::theme::Tokens;
use crate::ui::{
    self, Button, ButtonKind, ButtonSize, ChipColor, ContextEntry, LinkButton, LinkKind, MenuItem,
    context_menu, icons, mono, sans,
};

pub const COLUMN_W: f32 = 724.0;
pub const EXPANDED_COLUMN_W: f32 = 960.0;
pub const COLUMN_PX: f32 = 36.0;
const MESSAGES: &str = "chat-messages";
const CHIEF_HEAD: &str = "chief-head";
const HEAD_GAP: f32 = 10.0;
const HEAD_EDGE: f32 = 8.0;
const CONTENT_W: f32 = 652.0;
const EXPANDED_CONTENT_W: f32 = 888.0;

pub fn column_w(panel_open: bool) -> f32 {
    if panel_open {
        COLUMN_W
    } else {
        EXPANDED_COLUMN_W
    }
}

fn content_w(panel_open: bool) -> f32 {
    if panel_open {
        CONTENT_W
    } else {
        EXPANDED_CONTENT_W
    }
}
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

pub fn forget_removed_message(s: &mut AppState) {
    let messages = &s.client.state().chat.messages;
    let is_removed = |id: &MessageId| messages.iter().all(|m| m.id != *id);
    let loses_edit = s.shell.editing.as_ref().is_some_and(|e| is_removed(&e.id));
    let loses_menu = s.shell.more.as_ref().is_some_and(is_removed);
    if s.ready && loses_edit {
        s.shell.editing = None;
    }
    if loses_menu {
        s.shell.close_more(false);
    }
}

fn head_fits_beside(cx: &Cx<AppState>) -> bool {
    let Some(width) = cx.layout_with(CHIEF_HEAD, |[_, _, width, _]| width) else {
        return true;
    };
    let needs = HEAD_EDGE + width + HEAD_GAP;
    cx.layout_with(MESSAGES, move |[x, ..]| needs <= x + COLUMN_PX)
        .unwrap_or(true)
}

const EST_MSG_H: f32 = 104.0;

fn is_waiting_command(command: &Workspace) -> bool {
    matches!(
        command,
        Workspace::Chat(Command::Send { .. } | Command::SendAudio { .. })
    )
}

fn format_chat_row_key(prefix: &str, id: &str, emit: &mut dyn FnMut(&str)) {
    if prefix.len() + id.len() <= 64 {
        let mut buf = [0u8; 64];
        buf[..prefix.len()].copy_from_slice(prefix.as_bytes());
        buf[prefix.len()..prefix.len() + id.len()].copy_from_slice(id.as_bytes());
        if let Ok(key) = std::str::from_utf8(&buf[..prefix.len() + id.len()]) {
            emit(key);
            return;
        }
    }
    emit(&format!("{prefix}{id}"));
}

struct RowMeta<'a> {
    marker: Option<&'a str>,
    gap: f32,
    last: bool,
    beside: bool,
    writing: bool,
}

fn message_hash(s: &AppState, t: &Tokens, message: &Message, meta: RowMeta<'_>) -> u64 {
    let mut h = DefaultHasher::new();
    let state = s.client.state();
    message.id.hash(&mut h);
    std::mem::discriminant(&message.role).hash(&mut h);
    message.text.hash(&mut h);
    message.error.hash(&mut h);
    message
        .audio
        .as_ref()
        .map(|a| (a.duration_ms, a.transcript.as_deref()))
        .hash(&mut h);
    message.attachments.len().hash(&mut h);
    for a in &message.attachments {
        a.id.hash(&mut h);
        a.name.hash(&mut h);
        a.size.hash(&mut h);
        a.path.hash(&mut h);
        std::mem::discriminant(&a.kind).hash(&mut h);
    }
    attachments::media_row_hash(s, &message.attachments, &message.text, meta.writing).hash(&mut h);
    meta.marker.hash(&mut h);
    meta.gap.to_bits().hash(&mut h);
    meta.last.hash(&mut h);
    meta.beside.hash(&mut h);
    meta.writing.hash(&mut h);
    s.shell.message_active(&message.id).hash(&mut h);
    (s.shell.more.as_ref() == Some(&message.id)).hash(&mut h);
    s.dark().hash(&mut h);
    std::mem::discriminant(&t.lang).hash(&mut h);
    t.font_zoom_pct.hash(&mut h);
    s.frozen_now.is_some().hash(&mut h);
    s.disconnected().hash(&mut h);
    s.mentions.targets_for(s).version().hash(&mut h);
    if message.role == Role::Chief {
        state.settings.chief.name.hash(&mut h);
        state.settings.chief.avatar.shape.hash(&mut h);
        state.settings.chief.avatar.expression.hash(&mut h);
        state.settings.chief.avatar.color.hash(&mut h);
        message.routed.len().hash(&mut h);
        let idx = s.workspace_index();
        for id in &message.routed {
            id.hash(&mut h);
            let active = matches!(&s.nav.drawer, Some(Drawer::Inspector(open)) if open == id);
            active.hash(&mut h);
            if let Some(agent) = idx.agent(&state.agents, id) {
                agent.name.hash(&mut h);
                agent.folder.hash(&mut h);
                std::mem::discriminant(&agent.status).hash(&mut h);
                agent.profile_id.hash(&mut h);
                agent.avatar.shape.hash(&mut h);
                agent.avatar.color.hash(&mut h);
                agent.avatar.expression.hash(&mut h);
            }
        }
    }
    h.finish()
}

pub fn stream(s: &AppState, cx: &Cx<AppState>, now: UnixMs) -> El {
    let t = s.tokens();
    let messages = &s.client.state().chat.messages;
    let waiting_count = s.client.queued().filter(|c| is_waiting_command(c)).count();
    let total = messages.len() + waiting_count;
    if total == 0 {
        return if s.ready {
            welcome(s, &t)
        } else {
            starting(&t, s.startup_notice.as_deref())
        };
    }
    let beside = head_fits_beside(cx);
    let today = time::day(now, s.local_time(now));
    let last_chief_id: Option<MessageId> = s
        .client
        .state()
        .chat
        .chief_busy
        .then(|| {
            messages
                .iter()
                .rfind(|m| m.role == Role::Chief)
                .map(|m| m.id.clone())
        })
        .flatten();
    let version = (
        total,
        messages.first().map(|m| m.id.as_str()),
        messages.last().map(|m| m.id.as_str()),
        t.font_zoom_pct,
    );
    let est_msg_h = EST_MSG_H * s.font_scale();
    let column = col()
        .key(MESSAGES)
        .role("list")
        .label(texts::CONVERSATION.get(t.lang))
        .focus_group()
        .w_full()
        .max_w(column_w(s.nav.panel_open))
        .px(COLUMN_PX)
        .pt(28.0)
        .pb(8.0)
        .growth(GrowthSpec::default())
        .virtual_rows_version(version)
        .virtual_rows_key_with(
            total,
            est_msg_h,
            |s: &AppState, index, emit| {
                let messages = &s.client.state().chat.messages;
                if let Some(message) = messages.get(index) {
                    format_chat_row_key("msg-", message.id.as_str(), emit);
                } else {
                    let wait_idx = index - messages.len();
                    format_chat_row_key("waiting-", &wait_idx.to_string(), emit);
                }
            },
            move |s: &AppState, index| {
                ui::with_font_scale(s.font_scale(), || {
                    let t = s.tokens();
                    let chat = &s.client.state().chat;
                    let messages = &chat.messages;
                    let waiting_count = s.client.queued().filter(|c| is_waiting_command(c)).count();
                    let total = messages.len() + waiting_count;
                    let Some(message) = messages.get(index) else {
                        let wait_idx = index.saturating_sub(messages.len());
                        let command = s
                            .client
                            .queued()
                            .filter(|c| is_waiting_command(c))
                            .nth(wait_idx);
                        return match command.and_then(|cmd| unanswered(cmd, now)) {
                            Some(waiting_msg) => waiting_bubble(s, &t, wait_idx, &waiting_msg),
                            None => el(),
                        };
                    };
                    let local = s.local_time(message.at);
                    let day = time::day(message.at, local);
                    let show_marker = index == 0
                        || messages.get(index - 1).is_some_and(|prev| {
                            let prev_local = s.local_time(prev.at);
                            time::day(prev.at, prev_local) != day
                        });
                    let marker = show_marker.then(|| time::date_marker(t.lang, local, today - day));
                    let gap = match message.role {
                        Role::Owner => 2.0,
                        Role::Chief if index + 1 < total => 6.0,
                        Role::Chief => 0.0,
                    };
                    let last = index + 1 == messages.len();
                    let is_editing = s.shell.editing.as_ref().is_some_and(|e| e.id == message.id);
                    let build_row = || {
                        let row_el = bubble(s, &t, message, beside).focus_selected(last);
                        let wrapped = match &marker {
                            Some(label) => col()
                                .w_full()
                                .child(
                                    text(label.clone())
                                        .font(sans(11.0, 400.0, 16.0, 0.02))
                                        .color(t.muted)
                                        .self_center()
                                        .mb(16.0),
                                )
                                .child(row_el),
                            None => row_el,
                        };
                        if gap > 0.0 {
                            col().w_full().pb(gap).child(wrapped)
                        } else {
                            wrapped
                        }
                    };
                    if is_editing {
                        return build_row();
                    }
                    let writing = chat.chief_busy
                        && message.role == Role::Chief
                        && last_chief_id.as_deref() == Some(message.id.as_str());
                    let hash = message_hash(
                        s,
                        &t,
                        message,
                        RowMeta {
                            marker: marker.as_deref(),
                            gap,
                            last,
                            beside,
                            writing,
                        },
                    );
                    memo(format!("msg-{}", message.id), hash, build_row)
                })
            },
        );
    let load_older = s
        .client
        .state()
        .chat
        .has_more_messages
        .then(|| super::history::load_older_button(s, &t, super::history::HistoryTarget::Chat));
    col()
        .key("chat-scroll")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .items_center()
        .scroll(ScrollSpec::stick_bottom())
        .scroll_anchor()
        .children(load_older)
        .child(column)
}

fn unanswered(command: &Workspace, now: UnixMs) -> Option<Message> {
    let (text, audio, attachments) = match command {
        Workspace::Chat(Command::Send {
            text, attachments, ..
        }) => (text.clone(), None, attachments.clone()),
        Workspace::Chat(Command::SendAudio { duration_ms, .. }) => {
            let audio = Audio {
                duration_ms: *duration_ms,
                transcript: None,
            };
            (String::new(), Some(audio), Vec::new())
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
        attachments,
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
        .child(owner_content(s, t, message).opacity(WAITING_OPACITY));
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

fn bubble(s: &AppState, t: &Tokens, message: &Message, beside: bool) -> El {
    let (id, focused) = (message.id.clone(), message.id.clone());
    let content = plain_text(t.lang, message);
    let label = match message.role {
        Role::Owner => texts::your_message(t.lang, &content),
        Role::Chief => {
            let chief = &s.client.state().settings.chief.name;
            texts::message_from(t.lang, chief, &ui::plain(&content))
        }
    };
    let shown = s.shell.message_active(&message.id);
    let ctx_msg = message.clone();
    let ctx_text = content.clone();
    let ctx_lang = t.lang;
    let mut item = list_item(t, format!("msg-{id}"), label)
        .on_focus_within_change(move |s: &mut AppState, inside, _| {
            s.shell.focus_message(&focused, inside);
        })
        .on_hover_change(move |s: &mut AppState, inside, _| s.shell.hover_message(&id, inside))
        .on_secondary_press(move |s: &mut AppState, press, tx| {
            let mut entries = vec![
                ContextEntry::item("copy", texts::COPY.get(ctx_lang))
                    .icon(&icons::COPY)
                    .symbol("doc.on.doc"),
                ContextEntry::item("reply", texts::REPLY.get(ctx_lang))
                    .icon(&icons::REPLY)
                    .symbol("arrowshape.turn.up.left"),
            ];
            if ctx_msg.role == Role::Owner && ctx_msg.audio.is_none() {
                entries.push(
                    ContextEntry::item("edit", texts::EDIT.get(ctx_lang))
                        .icon(&icons::EDIT)
                        .symbol("pencil"),
                );
            }
            if ctx_msg.role == Role::Chief {
                entries.push(
                    ContextEntry::item("regen", texts::REGENERATE.get(ctx_lang))
                        .icon(&icons::RELOAD)
                        .symbol("arrow.clockwise"),
                );
            }
            let copy_val = ctx_text.clone();
            let msg_clone = ctx_msg.clone();
            context_menu::open(
                s,
                press,
                entries,
                move |s, picked, tx| match picked {
                    "copy" => copy_text(s, copy_val.clone(), tx),
                    "reply" => {
                        s.shell.reply_to = Some(msg_clone.id.clone());
                        tx.focus(COMPOSER, false);
                    }
                    "edit" => {
                        if !has_unsaved_edit(s) {
                            s.shell.editing =
                                Some(Editing::new(msg_clone.id.clone(), msg_clone.text.clone()));
                        }
                        tx.focus_when_shown("msg-edit-input", false);
                    }
                    "regen" if composer::can_send(s, tx) => {
                        s.client.send(Workspace::Chat(Command::Regenerate {
                            id: msg_clone.id.clone(),
                        }));
                    }
                    _ => {}
                },
                tx,
            );
        });
    if let Some(editing) = s.shell.editing.as_ref().filter(|e| e.id == message.id) {
        return item.items_end().child(editor(t, editing));
    }
    match message.role {
        Role::Owner => {
            item = item
                .items_end()
                .child(owner_content(s, t, message))
                .children(failure(t, message, content_w(s.nav.panel_open) * 0.82))
                .child(actions_slot(shown, || actions(s, t, message).pr(1.0)));
        }
        Role::Chief => {
            let chat = &s.client.state().chat;
            let last = chat.messages.iter().rfind(|m| m.role == Role::Chief);
            let is_last = last.is_some_and(|last| last.id == message.id);
            let writing = chat.chief_busy && is_last;
            let prose_w = content_w(s.nav.panel_open) - 20.0;
            let media = (!message.attachments.is_empty()).then(|| {
                attachments::chat_media_max_w(s, t, &message.attachments, prose_w, false).mb(6.0)
            });
            let body = (!message.text.is_empty() || writing || message.attachments.is_empty())
                .then(|| mentions::render_prose(s, t, &message.text, writing, prose_w));
            item = item
                .items_start()
                .child(chief_head(s, t, beside, writing))
                .children(media)
                .children(body)
                .children(failure(t, message, prose_w))
                .child(actions_slot(shown, || actions(s, t, message)));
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

fn failure(t: &Tokens, message: &Message, max_w: f32) -> Option<El> {
    let error = message.error.as_ref()?;
    Some(
        text(error.clone())
            .key(format!("msg-{}-error", message.id))
            .role("alert")
            .font(sans(11.5, 400.0, 17.0, 0.0))
            .color(t.red)
            .max_w(max_w)
            .mt(4.0)
            .wrap()
            .wrap_anywhere(),
    )
}

fn owner_content(s: &AppState, t: &Tokens, message: &Message) -> El {
    let max_w = content_w(s.nav.panel_open) * 0.82;
    let media = (!message.attachments.is_empty())
        .then(|| attachments::chat_media_max_w(s, t, &message.attachments, max_w, true));
    let bubble =
        (message.audio.is_some() || !message.text.is_empty() || message.attachments.is_empty())
            .then(|| owner_bubble(s, t, message));
    col().items_end().gap(6.0).children(media).children(bubble)
}

fn owner_bubble(s: &AppState, t: &Tokens, message: &Message) -> El {
    let bubble = row()
        .max_w(content_w(s.nav.panel_open) * 0.82)
        .pt(11.0)
        .px(15.0)
        .pb(12.0)
        .corners([16.0, 16.0, 5.0, 16.0])
        .fill(t.bubble);
    let Some(audio) = &message.audio else {
        return bubble.child(mentions::render_owner_text(s, t, &message.text));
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

fn actions_slot(shown: bool, build: impl FnOnce() -> El) -> El {
    let slot = el().h(26.0);
    if shown {
        slot.child(build())
    } else {
        slot.a11y_hidden()
    }
}

fn chief_head(s: &AppState, t: &Tokens, beside: bool, active: bool) -> El {
    let chief = &s.client.state().settings.chief;
    let animated = active && s.frozen_now.is_none() && !s.disconnected();
    let head = row()
        .key(CHIEF_HEAD)
        .min_h(21.0)
        .center_y()
        .gap(5.0)
        .child(avatar::chief_live(
            &chief.avatar,
            20.0,
            &s.avatar_live,
            animated,
        ))
        .child(
            text(chief.name.clone())
                .font(sans(11.5, 600.0, 20.0, -0.004))
                .color(t.text_2),
        );
    if beside {
        head.pin(None, Some(1.0), None, None)
            .right_frac(1.0)
            .mr(HEAD_GAP)
    } else {
        head.mb(2.0)
    }
}

fn plain_text(lang: Lang, message: &Message) -> String {
    let error = message
        .error
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty());
    match &message.audio {
        Some(audio) => audio
            .transcript
            .clone()
            .unwrap_or_else(|| texts::VOICE.get(lang).into()),
        None if !message.text.is_empty() => match error {
            Some(err) => format!("{}\n\n{err}", message.text),
            None => message.text.clone(),
        },
        None if error.is_some() => error.unwrap_or_default().to_owned(),
        None if !message.attachments.is_empty() => message
            .attachments
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        None => String::new(),
    }
}

fn copy_text(s: &mut AppState, text: String, tx: &mut Tx) {
    if text.is_empty() {
        return;
    }
    tx.copy_then(text, |s: &mut AppState, result, tx| {
        if let Err(rune::CopyError::Failed(error)) = result {
            s.notify_error(texts::failed(s.lang(), &error), tx);
        }
    });
    s.notify(texts::COPIED.get(s.lang()), tx);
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
        .child(
            action(t, id, "copy", texts::COPY, &icons::COPY)
                .on_press(move |s: &mut AppState, tx: &mut Tx| copy_text(s, copied.clone(), tx)),
        );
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
            action(t, id, "regen", texts::REGENERATE, &icons::RELOAD).on_press(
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
            s.shell.close_more(true);
        } else {
            s.shell.more = Some(more.clone());
            tx.focus_when_shown("msg-more-quote", tx.by_keys());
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
        MenuItem::new(key, label.get(t.lang))
            .build(t)
            .role("menuitem")
    };
    let menu = ui::menu(t, "msg-more", texts::MORE.get(t.lang))
        .child(item("msg-more-quote", texts::COPY_QUOTE).on_press(
            move |s: &mut AppState, tx: &mut Tx| {
                s.shell.close_more(true);
                copy_text(s, quoted(&quote), tx);
            },
        ))
        .child(item("msg-more-reuse", texts::REUSE).on_press(
            move |s: &mut AppState, tx: &mut Tx| {
                s.shell.close_more(false);
                composer::add_below(&mut s.shell.composer, &content);
                tx.focus(COMPOSER, false);
            },
        ));
    let menu = ui::attach(menu, trigger, Side::Bottom, Align::Start, ui::MENU_GAP);
    ui::dismissable(menu, trigger, |s: &mut AppState, tx| {
        s.shell.close_more(tx.by_keys())
    })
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
        .h(24.0)
        .px(4.0)
}

fn routing(s: &AppState, t: &Tokens, message: &Message, agents: &[&Agent]) -> El {
    let label = row()
        .min_h(24.0)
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
            ui::chip_button(
                t,
                format!("route-{}-{}", message.id, agent.id),
                texts::open_agent(t.lang, &agent.name, &agent.folder),
                active,
            )
            .child(avatar::deployed_live(
                agent,
                &s.client.state().settings,
                16.0,
                &s.avatar_live,
                s.frozen_now.is_none()
                    && !s.disconnected()
                    && super::working::is_agent_working(agent),
            ))
            .child(
                text(agent.name.clone())
                    .font(ui::caption_1_medium())
                    .color(t.board.text_primary)
                    .max_w(180.0)
                    .truncate()
                    .a11y_hidden(),
            )
            .child(
                text(format!("#{}", agent.folder))
                    .font(ui::caption_1_medium())
                    .color(t.board.text_secondary)
                    .a11y_hidden(),
            )
            .on_press(move |s: &mut AppState| {
                s.panel.bots.tab = crate::panel::bots::PanelTab::Deployed;
                s.panel.bots.close_joined();
                s.nav.drawer = Some(open.clone());
            }),
        );
    }
    row()
        .w_full()
        .max_w(content_w(s.nav.panel_open))
        .mt(8.0)
        .items_start()
        .gap(9.0)
        .child(label)
        .child(chips)
}

fn editor(t: &Tokens, editing: &Editing) -> El {
    let label = texts::EDIT_MESSAGE.get(t.lang);
    let input = ui::input(t, &editing.draft, ui::body_regular(), label, "")
        .key("msg-edit-input")
        .wrap_anywhere()
        .w_full()
        .on_edit_opt(|s: &mut AppState| s.shell.editing.as_mut().map(|e| &mut e.draft))
        .on_submit(save_edit)
        .on_input_key(|s: &mut AppState, ev: &KeyEvent, _: &mut Tx| {
            let cancel = ev.key == Key::Escape;
            if cancel {
                s.shell.editing = None;
            }
            cancel
        });
    col()
        .w_full()
        .max_w(560.0)
        .child(ui::area_box(t, auto_grow(input, 2, 6)))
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

fn welcome(s: &AppState, t: &Tokens) -> El {
    let project = s.client.state().settings.projects.first();
    let about = if project.is_some() {
        texts::WELCOME_ABOUT
    } else {
        texts::FIRST_STEP
    };
    let start = match project {
        Some(project) => row()
            .center_y()
            .gap(8.0)
            .child(ui::chip(t, format!("#{}", project.id), ChipColor::Neutral))
            .child(
                text(texts::ASSIGNS.get(t.lang))
                    .font(sans(11.5, 400.0, 16.7, 0.0))
                    .color(t.muted),
            ),
        None => Button::new("welcome-add-project", texts::ADD_PROJECT.get(t.lang))
            .size(ButtonSize::Small)
            .leading_icon(&icons::PLUS)
            .build(t)
            .on_press(picker::add_project),
    };
    let chief = &s.client.state().settings.chief;
    col()
        .key("chat-welcome")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .items_center()
        .justify_center()
        .px(36.0)
        .pb(34.0)
        .child(el().mb(20.0).child(avatar::chief_live(
            &chief.avatar,
            64.0,
            &s.avatar_live,
            s.frozen_now.is_none() && s.client.state().chat.chief_busy && !s.disconnected(),
        )))
        .child(
            text(texts::WELCOME.get(t.lang))
                .font(sans(26.0, 600.0, 31.2, -0.025))
                .color(t.text),
        )
        .child(
            text(about.get(t.lang))
                .font(sans(13.5, 400.0, 22.275, 0.0))
                .color(t.muted)
                .mt(10.0)
                .max_w(430.0)
                .wrap()
                .align(Align::Center),
        )
        .child(start.mt(18.0))
}
