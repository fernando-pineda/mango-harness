use std::hash::{DefaultHasher, Hash, Hasher};

use mh_i18n::Text;
use mh_protocol::agents::{Agent, Command as AgentsCommand, Group, GroupMessage, GroupSender};
use mh_protocol::{Command as Workspace, GroupId, MessageId, UnixMs};
use rune::{
    Align, El, GrowthSpec, Icon, Key, ScrollSpec, Side, Tx, auto_grow, col, el, icon, memo, row,
    spacer, text,
};

use super::{
    attachments, chat, composer, mentions, picker,
    recording::{self, RecordingTarget},
    texts, time, working,
};
use crate::app::AppState;
use crate::avatar;
use crate::panel::{ProgressPopover, SubagentsPopover, bots, progress, texts as panel_texts};
use crate::theme::Tokens;
use crate::ui::{
    self, ButtonSize, ChipColor, CloseSize, ContextEntry, LinkButton, LinkKind, MenuItem,
    body_regular, context_menu, icons, mono, sans,
};

const MAX_LINES: usize = 10;
pub(crate) const GROUP_COMPOSER: &str = "group-composer-input";
pub(crate) const GROUP_SCROLL: &str = "group-chat-scroll";

pub(crate) struct GroupChatOptions {
    pub max_w: Option<f32>,
    pub padding_x: f32,
    pub bottom_pad: f32,
    pub top_pad: f32,
    pub show_empty_welcome: bool,
    pub show_status_pills: bool,
}

impl GroupChatOptions {
    pub fn bot_group() -> Self {
        Self {
            max_w: None,
            padding_x: 22.0,
            bottom_pad: 16.0,
            top_pad: 16.0,
            show_empty_welcome: false,
            show_status_pills: false,
        }
    }

    pub fn bot_group_v2() -> Self {
        Self {
            max_w: None,
            padding_x: 36.0,
            bottom_pad: 16.0,
            top_pad: 16.0,
            show_empty_welcome: false,
            show_status_pills: false,
        }
    }
}

pub fn stacked_avatars(s: &AppState, group: &Group, size: f32) -> El {
    let state = s.client.state();
    let live_enabled = s.frozen_now.is_none() && !s.disconnected();
    let mut stack = row().center_y();
    let mut shown: Vec<(String, El)> = Vec::new();
    let add = |key: String, avatar: El, shown: &mut Vec<(String, El)>| {
        if shown.len() < 3 && !shown.iter().any(|(seen, _)| seen == &key) {
            shown.push((key, avatar));
        }
    };
    let mut ordered = Vec::new();
    if let Some(chief) = &group.chief {
        ordered.push(chief.clone());
    }
    for member in &group.members {
        if !ordered.iter().any(|id| id.eq_ignore_ascii_case(member)) {
            ordered.push(member.clone());
        }
    }
    let group_agents: Vec<_> = state
        .agents
        .group_agents(group)
        .into_iter()
        .filter(|a| a.parent.is_none())
        .collect();
    for member_id in &ordered {
        if shown.len() >= 3 {
            break;
        }
        if let Some(agent) = group_agents.iter().find(|a| {
            a.id == *member_id
                || a.profile_id.as_deref() == Some(member_id.as_str())
                || a.name.eq_ignore_ascii_case(member_id)
        }) {
            let avatar = avatar::deployed_live(
                agent,
                &state.settings,
                size,
                &s.avatar_live,
                live_enabled && working::is_agent_working(agent),
            );
            add(agent.id.clone(), avatar, &mut shown);
        } else if let Some(profile) = state
            .settings
            .agents
            .iter()
            .find(|p| p.id == *member_id || p.name.eq_ignore_ascii_case(member_id))
        {
            let avatar = avatar::chief(&profile.avatar, size);
            add(profile.id.clone(), avatar, &mut shown);
        }
    }
    for agent in group_agents {
        if shown.len() >= 3 {
            break;
        }
        let avatar = avatar::deployed_live(
            agent,
            &state.settings,
            size,
            &s.avatar_live,
            live_enabled && working::is_agent_working(agent),
        );
        add(agent.id.clone(), avatar, &mut shown);
    }
    if shown.is_empty() {
        stack = stack.child(avatar::chief_live(
            &state.settings.chief.avatar,
            size,
            &s.avatar_live,
            live_enabled && state.chat.chief_busy,
        ));
    } else {
        for (at, (_, avatar)) in shown.into_iter().enumerate() {
            let overlap = if at > 0 { -(size * 0.28) } else { 0.0 };
            stack = stack.child(el().ml(overlap).child(avatar));
        }
    }
    stack
}

pub(crate) fn take_group_reply(s: &mut AppState, group_id: &str) -> Option<MessageId> {
    let loading = !s.ready;
    let exists = s.shell.group_reply(group_id).is_some_and(|reply_id| {
        loading
            || s.client
                .state()
                .agents
                .groups
                .iter()
                .find(|g| g.id == group_id)
                .is_some_and(|g| g.messages.iter().any(|m| m.id == *reply_id))
    });
    let taken = s.shell.take_group_reply(group_id);
    exists.then_some(taken).flatten()
}

pub(crate) fn clear_visible_group_reply(s: &mut AppState, group_id: &str) -> bool {
    let Some(reply_id) = s.shell.group_reply(group_id).cloned() else {
        return false;
    };
    let visible = !s.ready
        || s.client
            .state()
            .agents
            .groups
            .iter()
            .find(|g| g.id == group_id)
            .is_some_and(|g| g.messages.iter().any(|m| m.id == reply_id));
    s.shell.clear_group_reply(group_id);
    visible
}

fn set_group_reply_if_real(s: &mut AppState, group_id: &str, msg_id: &str) {
    let is_real = s
        .client
        .state()
        .agents
        .groups
        .iter()
        .find(|g| g.id == group_id)
        .is_some_and(|g| g.messages.iter().any(|m| m.id == msg_id));
    if is_real {
        s.shell.set_group_reply(group_id.to_owned(), msg_id.into());
    }
}

fn send_group(s: &mut AppState, group_id: GroupId, tx: &mut Tx) {
    let target = attachments::ComposerTarget::Group(group_id.clone());
    let content = s.shell.group_composer(&group_id).text.trim().to_string();
    if s.shell.attachments.has_uploading(&target) {
        s.notify(texts::ATTACHMENTS_UPLOADING.get(s.lang()), tx);
        return;
    }
    let attached = s.shell.attachments.ready(&target);
    if content.is_empty() && attached.is_empty() {
        return;
    }
    let reply_to = take_group_reply(s, &group_id);
    s.client
        .send(Workspace::Agents(AgentsCommand::SendGroupMessage {
            group: group_id.clone(),
            text: content,
            attachments: attached,
            reply_to,
        }));
    s.shell.group_composers.remove(&group_id);
    s.shell.attachments.clear_staged(&target);
    picker::clear_for(s, &picker::PickerTarget::Group(group_id));
    tx.focus(GROUP_COMPOSER, false);
    tx.scroll_to_bottom(GROUP_SCROLL);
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

fn quoted(content: &str) -> String {
    content
        .lines()
        .map(|line| format!("> {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn plain_text(msg: &GroupMessage) -> String {
    let error = msg
        .error
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty());
    if !msg.text.is_empty() {
        match error {
            Some(err) => format!("{}\n\n{err}", msg.text),
            None => msg.text.clone(),
        }
    } else if let Some(err) = error {
        err.to_owned()
    } else if !msg.attachments.is_empty() {
        msg.attachments
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        String::new()
    }
}

fn reply_snippet(msg: &GroupMessage) -> String {
    let raw = plain_text(msg);
    let cleaned = match &msg.sender {
        GroupSender::Owner => raw,
        GroupSender::Chief | GroupSender::Agent { .. } => ui::plain(&raw),
    };
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn group_sender_name(s: &AppState, t: &Tokens, sender: &GroupSender) -> String {
    match sender {
        GroupSender::Owner => panel_texts::YOU.get(t.lang).to_owned(),
        GroupSender::Chief => s.client.state().settings.chief.name.clone(),
        GroupSender::Agent { name, .. } => name.clone(),
    }
}

fn group_sender_label(s: &AppState, t: &Tokens, sender: &GroupSender) -> String {
    match sender {
        GroupSender::Owner => texts::REPLYING_TO_YOU.get(t.lang).to_owned(),
        GroupSender::Chief => texts::replying_to(t.lang, &s.client.state().settings.chief.name),
        GroupSender::Agent { name, .. } => texts::replying_to(t.lang, name),
    }
}

fn group_sender_avatar(
    s: &AppState,
    t: &Tokens,
    group: &Group,
    sender: &GroupSender,
    size: f32,
) -> El {
    let state = s.client.state();
    match sender {
        GroupSender::Owner => el()
            .size(size, size)
            .radius(size / 2.0)
            .fill(t.chip)
            .center()
            .child(icon(&icons::NAV_CHIEF, 10.0).color(t.text_2).a11y_hidden()),
        GroupSender::Chief => avatar::chief(&state.settings.chief.avatar, size),
        GroupSender::Agent { id, avatar: av, .. } => {
            match state.agents.agents.iter().find(|a| a.id == *id) {
                Some(a) if a.is_bot() => avatar::chief(&a.bot_avatar(), size),
                Some(a) => avatar::deployed(a, &state.settings, size),
                None => match av.fold_avatar() {
                    Some(fold) => avatar::chief(&fold, size),
                    None if group.is_bot_group => avatar::chief(
                        &mh_protocol::settings::Avatar {
                            expression: "neutral".into(),
                            shape: av.shape.clone(),
                            color: av.color.clone(),
                        },
                        size,
                    ),
                    None => avatar::agent(av, size),
                },
            }
        }
    }
}

fn reply_quote(
    s: &AppState,
    t: &Tokens,
    group: &Group,
    msg: &GroupMessage,
    max_w: f32,
) -> Option<El> {
    let target_id = msg.reply_to.as_deref()?;
    let target = group.messages.iter().find(|m| m.id == target_id)?;
    let sender = group_sender_name(s, t, &target.sender);
    let snippet = reply_snippet(target);
    let mut line = row()
        .key(format!("group-msg-{}-reply-quote", msg.id))
        .max_w(max_w)
        .min_w(0.0)
        .center_y()
        .gap(4.0)
        .mb(3.0)
        .child(icon(&icons::REPLY, 12.0).color(t.muted).a11y_hidden())
        .child(text(sender).font(ui::caption_1_medium()).color(t.text_2));
    if !snippet.is_empty() {
        line = line.child(
            text(snippet)
                .font(ui::caption_1_regular())
                .color(t.muted)
                .min_w(0.0)
                .truncate(),
        );
    }
    Some(line)
}

fn group_reply_strip(s: &AppState, t: &Tokens, group: &Group) -> Option<El> {
    let id = s.shell.group_reply(&group.id)?;
    let message = group.messages.iter().find(|m| m.id == *id);
    let (label, av, snippet) = match message {
        Some(msg) => (
            group_sender_label(s, t, &msg.sender),
            Some(group_sender_avatar(s, t, group, &msg.sender, 16.0)),
            Some(reply_snippet(msg)).filter(|s| !s.is_empty()),
        ),
        None if s.ready => return None,
        None => (texts::REPLYING.get(t.lang).to_owned(), None, None),
    };
    let gid = group.id.clone();
    Some(
        row()
            .key("group-reply-strip")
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
                    .gap(1.0)
                    .child(
                        row()
                            .center_y()
                            .gap(6.0)
                            .min_w(0.0)
                            .children(av.map(|a| a.key("reply-avatar")))
                            .child(
                                text(label)
                                    .key("reply-label")
                                    .font(ui::body_2_medium())
                                    .color(t.board.text_primary)
                                    .truncate(),
                            ),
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
                    "group-reply-close",
                    texts::CANCEL_REPLY.get(t.lang),
                    CloseSize::Xs,
                )
                .help(texts::CANCEL_REPLY.get(t.lang))
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.shell.clear_group_reply(&gid);
                    tx.focus(GROUP_COMPOSER, false);
                }),
            ),
    )
}

fn failure(t: &Tokens, msg: &GroupMessage, max_w: f32) -> Option<El> {
    let error = msg.error.as_ref()?;
    Some(
        text(error.clone())
            .key(format!("group-msg-{}-error", msg.id))
            .role("alert")
            .font(sans(11.5, 400.0, 17.0, 0.0))
            .color(t.red)
            .max_w(max_w)
            .mt(4.0)
            .wrap()
            .wrap_anywhere(),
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

fn action(t: &Tokens, id: &str, name: &str, label: Text, glyph: &'static Icon) -> El {
    LinkButton::new(format!("group-msg-{id}-{name}"), label.get(t.lang))
        .kind(LinkKind::Secondary)
        .size(ButtonSize::Xs)
        .leading_icon(glyph)
        .build(t)
        .h(24.0)
        .px(4.0)
}

fn message_actions(s: &AppState, t: &Tokens, group_id: &str, msg: &GroupMessage) -> El {
    let id = &msg.id;
    let content = plain_text(msg);
    let copied = content.clone();
    let gid_reuse = group_id.to_owned();
    let gid_reply = group_id.to_owned();
    let id_reply = id.clone();
    let more = id.clone();
    let more_key = format!("group-msg-{id}-more");
    let mut trigger = ui::icon_button(
        t,
        more_key.clone(),
        texts::MORE.get(t.lang),
        &icons::MORE,
        16.0,
        24.0,
    )
    .ml(-6.0)
    .expanded(s.shell.group_more.as_deref() == Some(id.as_str()))
    .on_press(move |s: &mut AppState, tx: &mut Tx| {
        if s.shell.group_more.is_some() {
            s.shell.close_group_more(true);
        } else {
            s.shell.group_more = Some(more.clone());
            tx.focus_when_shown("group-msg-more-quote", tx.by_keys());
        }
    });
    if s.shell.group_more.as_deref() == Some(id.as_str()) {
        trigger = trigger.portal(ui::POPOVERS, more_menu(t, &more_key, gid_reuse, content));
    }
    row()
        .key(format!("group-msg-{id}-actions"))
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
        )
        .child(
            action(t, id, "reply", texts::REPLY, &icons::REPLY).on_press(
                move |s: &mut AppState, tx: &mut Tx| {
                    set_group_reply_if_real(s, &gid_reply, &id_reply);
                    tx.focus(GROUP_COMPOSER, false);
                },
            ),
        )
        .child(trigger)
}

fn more_menu(t: &Tokens, trigger: &str, group_id: String, content: String) -> El {
    let quote = content.clone();
    let item = |key: &str, label: Text| {
        MenuItem::new(key, label.get(t.lang))
            .build(t)
            .role("menuitem")
    };
    let menu = ui::menu(t, "group-msg-more", texts::MORE.get(t.lang))
        .child(item("group-msg-more-quote", texts::COPY_QUOTE).on_press(
            move |s: &mut AppState, tx: &mut Tx| {
                s.shell.close_group_more(true);
                copy_text(s, quoted(&quote), tx);
            },
        ))
        .child(item("group-msg-more-reuse", texts::REUSE).on_press(
            move |s: &mut AppState, tx: &mut Tx| {
                s.shell.close_group_more(false);
                composer::add_below(s.shell.group_composer_mut(&group_id), &content);
                tx.focus(GROUP_COMPOSER, false);
            },
        ));
    let menu = ui::attach(menu, trigger, Side::Bottom, Align::Start, ui::MENU_GAP);
    ui::dismissable(menu, trigger, |s: &mut AppState, tx| {
        s.shell.close_group_more(tx.by_keys())
    })
}

fn empty_welcome(s: &AppState, t: &Tokens, group: &Group) -> El {
    col()
        .key("group-chat-welcome")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .items_center()
        .justify_center()
        .px(chat::COLUMN_PX)
        .pb(34.0)
        .child(el().mb(18.0).child(stacked_avatars(s, group, 44.0)))
        .child(
            text(group.name.clone())
                .font(sans(24.0, 600.0, 30.0, -0.025))
                .color(t.text),
        )
        .child(
            text(texts::EMPTY_GROUP_CHAT.get(t.lang))
                .font(sans(13.5, 400.0, 22.275, 0.0))
                .color(t.muted)
                .mt(10.0)
                .max_w(430.0)
                .wrap()
                .align(Align::Center),
        )
        .children(group.project.as_deref().map(|project| {
            row().mt(16.0).center_y().gap(8.0).child(ui::chip(
                t,
                format!("#{project}"),
                ChipColor::Neutral,
            ))
        }))
}

const EST_GROUP_MSG_H: f32 = 104.0;

fn format_group_row_key(id: &str, emit: &mut dyn FnMut(&str)) {
    const PREFIX: &str = "group-msg-";
    if PREFIX.len() + id.len() <= 64 {
        let mut buf = [0u8; 64];
        buf[..PREFIX.len()].copy_from_slice(PREFIX.as_bytes());
        buf[PREFIX.len()..PREFIX.len() + id.len()].copy_from_slice(id.as_bytes());
        if let Ok(key) = std::str::from_utf8(&buf[..PREFIX.len() + id.len()]) {
            emit(key);
            return;
        }
    }
    emit(&format!("{PREFIX}{id}"));
}

struct GroupRowMeta<'a> {
    marker: Option<&'a str>,
    gap: f32,
    last: bool,
    writing: bool,
    animated: bool,
}

fn group_message_hash(
    s: &AppState,
    t: &Tokens,
    group: &Group,
    msg: &GroupMessage,
    meta: GroupRowMeta<'_>,
    content_w: f32,
) -> u64 {
    let mut h = DefaultHasher::new();
    let state = s.client.state();
    group.id.hash(&mut h);
    group.is_bot_group.hash(&mut h);
    group.chief.hash(&mut h);
    content_w.to_bits().hash(&mut h);
    msg.id.hash(&mut h);
    msg.text.hash(&mut h);
    msg.error.hash(&mut h);
    msg.reply_to.hash(&mut h);
    if let Some(target_id) = msg.reply_to.as_deref()
        && let Some(target) = group.messages.iter().rev().find(|m| m.id == target_id)
    {
        true.hash(&mut h);
        target.id.hash(&mut h);
        target.text.hash(&mut h);
        target.error.hash(&mut h);
        target.attachments.len().hash(&mut h);
        for a in &target.attachments {
            a.id.hash(&mut h);
            a.name.hash(&mut h);
        }
        match &target.sender {
            GroupSender::Owner => 0u8.hash(&mut h),
            GroupSender::Chief => {
                1u8.hash(&mut h);
                state.settings.chief.name.hash(&mut h);
            }
            GroupSender::Agent { id, name, .. } => {
                2u8.hash(&mut h);
                id.hash(&mut h);
                name.hash(&mut h);
            }
        }
    } else {
        false.hash(&mut h);
    }
    if let Some(notice) = &msg.scheduled_run {
        notice.task_id.hash(&mut h);
        notice.task_name.hash(&mut h);
        notice.run_id.hash(&mut h);
        notice.at.hash(&mut h);
        std::mem::discriminant(&notice.status).hash(&mut h);
    }
    msg.attachments.len().hash(&mut h);
    for a in &msg.attachments {
        a.id.hash(&mut h);
        a.name.hash(&mut h);
        a.size.hash(&mut h);
        a.path.hash(&mut h);
        std::mem::discriminant(&a.kind).hash(&mut h);
    }
    attachments::media_row_hash(s, &msg.attachments, &msg.text, meta.writing).hash(&mut h);
    meta.marker.hash(&mut h);
    meta.gap.to_bits().hash(&mut h);
    meta.last.hash(&mut h);
    meta.animated.hash(&mut h);
    s.shell.group_message_active(&msg.id).hash(&mut h);
    (s.shell.group_more.as_deref() == Some(msg.id.as_str())).hash(&mut h);
    s.dark().hash(&mut h);
    std::mem::discriminant(&t.lang).hash(&mut h);
    t.font_zoom_pct.hash(&mut h);
    s.mentions.targets_for(s).version().hash(&mut h);
    match &msg.sender {
        GroupSender::Owner => 0u8.hash(&mut h),
        GroupSender::Chief => {
            1u8.hash(&mut h);
            state.settings.chief.name.hash(&mut h);
            state.settings.chief.avatar.shape.hash(&mut h);
            state.settings.chief.avatar.expression.hash(&mut h);
            state.settings.chief.avatar.color.hash(&mut h);
        }
        GroupSender::Agent {
            id,
            name,
            folder,
            avatar: av,
        } => {
            2u8.hash(&mut h);
            id.hash(&mut h);
            name.hash(&mut h);
            folder.hash(&mut h);
            av.shape.hash(&mut h);
            av.color.hash(&mut h);
            av.expression.hash(&mut h);
            if let Some(a) = s.workspace_index().agent(&state.agents, id) {
                a.profile_id.hash(&mut h);
                a.avatar.shape.hash(&mut h);
                a.avatar.color.hash(&mut h);
                a.avatar.expression.hash(&mut h);
                if let Some(bot) = &a.bot {
                    bot.expression.hash(&mut h);
                }
                working::is_agent_working(a).hash(&mut h);
            }
        }
    }
    h.finish()
}

struct GroupRowContext {
    last_chief_id: Option<MessageId>,
    last_by_agent: std::collections::HashMap<mh_protocol::AgentId, MessageId>,
}

fn build_group_row(
    s: &AppState,
    t: &Tokens,
    group: &Group,
    index: usize,
    today: i64,
    content_w: f32,
    ctx: &GroupRowContext,
) -> El {
    let state = s.client.state();
    let total = group.messages.len();
    let Some(msg) = group.messages.get(index) else {
        return el();
    };
    let prose_w = content_w.max(160.0);
    let lang = t.lang;
    let live_enabled = s.frozen_now.is_none() && !s.disconnected();
    let local = s.local_time(msg.at);
    let day = time::day(msg.at, local);
    let show_marker = index == 0
        || group.messages.get(index - 1).is_some_and(|prev| {
            let prev_local = s.local_time(prev.at);
            time::day(prev.at, prev_local) != day
        });
    let marker = show_marker.then(|| time::date_marker(t.lang, local, today - day));
    let gap = match &msg.sender {
        GroupSender::Owner => 2.0,
        _ if index + 1 < total => 6.0,
        _ => 0.0,
    };
    let last = index + 1 == total;
    let (writing, animated) = match &msg.sender {
        GroupSender::Owner => (false, false),
        GroupSender::Chief => {
            let w = state.chat.chief_busy && ctx.last_chief_id.as_deref() == Some(msg.id.as_str());
            (w, live_enabled && w)
        }
        GroupSender::Agent { id, .. } => {
            let matched = s.workspace_index().agent(&state.agents, id);
            let working_now = matched.is_some_and(working::is_agent_working);
            let is_last_from_agent =
                ctx.last_by_agent.get(id).map(String::as_str) == Some(msg.id.as_str());
            let w = working_now && is_last_from_agent;
            (w, live_enabled && w)
        }
    };
    let hash = group_message_hash(
        s,
        t,
        group,
        msg,
        GroupRowMeta {
            marker: marker.as_deref(),
            gap,
            last,
            writing,
            animated,
        },
        content_w,
    );
    memo(format!("group-msg-{}", msg.id), hash, || {
        if let Some(notice) = &msg.scheduled_run {
            let time_str = bots::texts::clock(s, notice.at);
            return bots::pane::run_notice_pill(t, notice, true, time_str)
                .key(format!("group-msg-{}", msg.id));
        }
        let plain = plain_text(msg);
        let label = match &msg.sender {
            GroupSender::Owner => texts::your_message(t.lang, &plain),
            GroupSender::Chief => {
                texts::message_from(t.lang, &state.settings.chief.name, &ui::plain(&plain))
            }
            GroupSender::Agent { name, .. } => {
                texts::message_from(t.lang, name, &ui::plain(&plain))
            }
        };
        let shown = s.shell.group_message_active(&msg.id);
        let hover_id = msg.id.clone();
        let focus_id = msg.id.clone();
        let copy_body = plain.clone();
        let reuse_gid = group.id.clone();
        let reuse_body = msg.text.clone();
        let reply_msg_id = msg.id.clone();
        let mut item = col()
            .key(format!("group-msg-{}", msg.id))
            .role("listitem")
            .label(label)
            .w_full()
            .radius(8.0)
            .focusable(true)
            .focus_ring(2.0, 4.0, t.blue)
            .on_focus_within_change(move |s: &mut AppState, inside, _| {
                s.shell.focus_group_message(&focus_id, inside);
            })
            .on_hover_change(move |s: &mut AppState, inside, _| {
                s.shell.hover_group_message(&hover_id, inside);
            })
            .on_secondary_press(move |s: &mut AppState, press, tx| {
                let text_to_copy = copy_body.clone();
                let text_to_reuse = reuse_body.clone();
                let gid = reuse_gid.clone();
                let reply_id = reply_msg_id.clone();
                let entries = vec![
                    ContextEntry::item("copy", texts::COPY.get(lang))
                        .icon(&icons::COPY)
                        .symbol("doc.on.doc"),
                    ContextEntry::item("reply", texts::REPLY.get(lang))
                        .icon(&icons::REPLY)
                        .symbol("arrowshape.turn.up.left"),
                    ContextEntry::item("reuse", texts::REUSE.get(lang))
                        .icon(&icons::REPLY)
                        .symbol("arrowshape.turn.up.left"),
                ];
                context_menu::open(
                    s,
                    press,
                    entries,
                    move |s, picked, tx| match picked {
                        "copy" => copy_text(s, text_to_copy.clone(), tx),
                        "reply" => {
                            set_group_reply_if_real(s, &gid, &reply_id);
                            tx.focus(GROUP_COMPOSER, false);
                        }
                        "reuse" => {
                            composer::add_below(s.shell.group_composer_mut(&gid), &text_to_reuse);
                            tx.focus(GROUP_COMPOSER, false);
                        }
                        _ => {}
                    },
                    tx,
                );
            });
        item = match &msg.sender {
            GroupSender::Owner => {
                let media = (!msg.attachments.is_empty())
                    .then(|| attachments::chat_media_max_w(s, t, &msg.attachments, prose_w, true));
                let bubble = (!msg.text.is_empty() || msg.attachments.is_empty()).then(|| {
                    row()
                        .max_w(content_w * 0.82)
                        .pt(11.0)
                        .px(15.0)
                        .pb(12.0)
                        .corners([16.0, 16.0, 5.0, 16.0])
                        .fill(t.bubble)
                        .child(mentions::render_owner_text(s, t, &msg.text))
                });
                item.items_end()
                    .children(reply_quote(s, t, group, msg, content_w * 0.82))
                    .child(
                        col()
                            .key("owner-body")
                            .items_end()
                            .gap(6.0)
                            .children(media)
                            .children(bubble),
                    )
                    .children(failure(t, msg, prose_w))
                    .child(
                        actions_slot(shown, || message_actions(s, t, &group.id, msg).pr(1.0))
                            .key("actions"),
                    )
            }
            GroupSender::Chief => {
                let media = (!msg.attachments.is_empty()).then(|| {
                    attachments::chat_media_max_w(s, t, &msg.attachments, prose_w, false).mb(6.0)
                });
                let body = (!msg.text.is_empty() || writing || msg.attachments.is_empty())
                    .then(|| mentions::render_prose(s, t, &msg.text, writing, prose_w));
                item.items_start()
                    .children(reply_quote(s, t, group, msg, content_w * 0.82))
                    .child(
                        col()
                            .key("msg-body")
                            .w_full()
                            .items_start()
                            .child(
                                row()
                                    .min_h(21.0)
                                    .center_y()
                                    .gap(5.0)
                                    .mb(2.0)
                                    .child(avatar::chief_live(
                                        &state.settings.chief.avatar,
                                        20.0,
                                        &s.avatar_live,
                                        animated,
                                    ))
                                    .child(
                                        text(state.settings.chief.name.clone())
                                            .font(sans(11.5, 600.0, 20.0, -0.004))
                                            .color(t.text_2),
                                    ),
                            )
                            .children(media)
                            .children(body),
                    )
                    .children(failure(t, msg, prose_w))
                    .child(
                        actions_slot(shown, || message_actions(s, t, &group.id, msg))
                            .key("actions"),
                    )
            }
            GroupSender::Agent {
                id,
                name,
                folder,
                avatar: av,
            } => {
                let matched = state.agents.agents.iter().find(|a| a.id == *id);
                let is_sup = group.is_bot_group
                    && group
                        .chief
                        .as_deref()
                        .is_some_and(|c| c == id || c.eq_ignore_ascii_case(name));
                let av_el = match matched {
                    Some(a) if a.is_bot() => {
                        avatar::chief_live(&a.bot_avatar(), 20.0, &s.avatar_live, animated)
                    }
                    Some(a) => {
                        avatar::deployed_live(a, &state.settings, 20.0, &s.avatar_live, animated)
                    }
                    None => match av.fold_avatar() {
                        Some(fold) => avatar::chief(&fold, 20.0),
                        None if group.is_bot_group => avatar::chief(
                            &mh_protocol::settings::Avatar {
                                expression: "neutral".into(),
                                shape: av.shape.clone(),
                                color: av.color.clone(),
                            },
                            20.0,
                        ),
                        None => avatar::agent(av, 20.0),
                    },
                };
                let media = (!msg.attachments.is_empty()).then(|| {
                    attachments::chat_media_max_w(s, t, &msg.attachments, prose_w, false).mb(6.0)
                });
                let body = (!msg.text.is_empty() || msg.attachments.is_empty())
                    .then(|| mentions::render_prose(s, t, &msg.text, false, prose_w));
                item.items_start()
                    .children(reply_quote(s, t, group, msg, content_w * 0.82))
                    .child(
                        col()
                            .key("msg-body")
                            .w_full()
                            .items_start()
                            .child(
                                row()
                                    .min_h(21.0)
                                    .center_y()
                                    .gap(6.0)
                                    .mb(2.0)
                                    .child(av_el)
                                    .child(
                                        text(name.clone())
                                            .font(sans(11.5, 600.0, 20.0, -0.004))
                                            .color(t.text_2),
                                    )
                                    .children(is_sup.then(|| {
                                        el().min_h(17.0)
                                            .px(5.0)
                                            .py(1.0)
                                            .radius(5.0)
                                            .fill(t.chip)
                                            .center()
                                            .child(
                                                text(bots::texts::SUPERVISES.get(t.lang))
                                                    .font(sans(10.0, 500.0, 13.0, 0.0))
                                                    .color(t.blue),
                                            )
                                    }))
                                    .children((!group.is_bot_group && !folder.is_empty()).then(
                                        || {
                                            text(folder.clone())
                                                .font(mono(10.0, 400.0, 14.0, -0.02))
                                                .color(t.chip_text)
                                                .px(5.0)
                                                .py(1.0)
                                                .radius(4.0)
                                                .fill(t.chip)
                                        },
                                    )),
                            )
                            .children(media)
                            .children(body),
                    )
                    .children(failure(t, msg, prose_w))
                    .child(
                        actions_slot(shown, || message_actions(s, t, &group.id, msg))
                            .key("actions"),
                    )
            }
        };
        let row_el = item.focus_selected(last);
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
    })
}

fn group_member_agents<'a>(s: &'a AppState, group: &'a Group) -> Vec<&'a Agent> {
    let state = s.client.state();
    if group.is_bot_group {
        let mut members = state.agents.group_member_bots(group);
        members.sort_by_key(|bot| !group.matches_chief(bot));
        members
    } else {
        let mut members = state.agents.group_agents(group);
        members.sort_by_key(|agent| !state.agents.agent_is_group_chief(agent, group));
        members
    }
}

fn group_status_progress_rows(
    s: &AppState,
    t: &Tokens,
    group: &Group,
    now: UnixMs,
    show_status_pills: bool,
) -> Option<El> {
    let members = group_member_agents(s, group);
    let show_pills = show_status_pills && !group.is_bot_group;
    let animated = s.frozen_now.is_none() && !s.disconnected();
    let (rev, step) = s.shell.working.agent_spinner_live();
    let mut bar = col().w_full();
    let mut has_rows = false;
    for member in members {
        let is_working = working::is_agent_working(member);
        let is_sup = group.matches_chief(member);
        let member_pills = show_pills && !member.is_bot();
        let model = member_pills
            .then(|| {
                let demo = s.panel.demo_steps.get(&member.id).map(Vec::as_slice);
                progress::build(t.lang, member, &s.client.state().agents, demo)
            })
            .flatten();
        let subagents = member_pills
            .then(|| progress::build_subagents(t.lang, &member.id, &s.client.state().agents, now))
            .flatten();
        if !is_working && model.is_none() && subagents.is_none() {
            continue;
        }
        has_rows = true;
        let timer = is_working.then_some(s.shell.working.agent_elapsed.max(0.0));
        let left = is_working.then(|| {
            let activity = working::agent_activity_row_timed(
                s,
                t,
                &member.name,
                member.activity.as_ref(),
                false,
                timer,
            );
            if is_sup {
                row()
                    .center_y()
                    .gap(6.0)
                    .min_w(0.0)
                    .shrink()
                    .child(activity)
                    .child(
                        el().h(17.0)
                            .px(5.0)
                            .radius(5.0)
                            .fill(t.chip)
                            .center()
                            .child(
                                text(bots::texts::SUPERVISOR.get(t.lang))
                                    .font(sans(10.0, 500.0, 13.0, 0.0))
                                    .color(t.board.accent_500),
                            ),
                    )
            } else {
                activity
            }
        });
        let sub_pill = subagents.map(|sub| {
            let open = matches!(
                &s.panel.subagents_popover,
                Some(SubagentsPopover::Group(gid, id)) if gid == &group.id && id == &member.id
            );
            let gid = group.id.clone();
            let aid = member.id.clone();
            let trigger_key = format!("group-composer-subagents-{}", member.id);
            let popover_key = format!("group-subagents-popover-{}", member.id);
            let trigger_for_attach = trigger_key.clone();
            let trigger_for_dismiss = trigger_key.clone();
            let mut pill = ui::subagents_pill(
                t,
                trigger_key,
                sub.label.clone(),
                sub.active_count,
                sub.any_failed,
                open,
                rev,
                step,
                animated,
            )
            .on_press(move |s: &mut AppState| {
                s.panel.progress_popover = None;
                s.panel.subagents_popover = match &s.panel.subagents_popover {
                    Some(SubagentsPopover::Group(cur_g, cur_a))
                        if cur_g == &gid && cur_a == &aid =>
                    {
                        None
                    }
                    _ => Some(SubagentsPopover::Group(gid.clone(), aid.clone())),
                };
            });
            if open {
                let panel = ui::subagents_popover(
                    t,
                    ui::SubagentsPopoverSpec {
                        key: &popover_key,
                        title: &sub.title,
                        minimize_label: panel_texts::MINIMIZE_SUBAGENTS.get(t.lang),
                        active_count: sub.active_count,
                        any_failed: sub.any_failed,
                        items: &sub.items,
                    },
                    rev,
                    step,
                    animated,
                    |s: &mut AppState| s.panel.subagents_popover = None,
                );
                let panel = ui::attach(panel, &trigger_for_attach, Side::Top, Align::End, 10.0);
                let panel = ui::dismissable(panel, &trigger_for_dismiss, |s: &mut AppState, _| {
                    s.panel.subagents_popover = None;
                });
                pill = pill.portal(ui::POPOVERS, panel);
            }
            pill
        });
        let progress_pill = model.map(|m| {
            let open = matches!(
                &s.panel.progress_popover,
                Some(ProgressPopover::Group(gid, id)) if gid == &group.id && id == &member.id
            );
            let gid = group.id.clone();
            let aid = member.id.clone();
            let trigger_key = format!("group-composer-progress-{}", member.id);
            let popover_key = format!("group-progress-popover-{}", member.id);
            let trigger_for_attach = trigger_key.clone();
            let trigger_for_dismiss = trigger_key.clone();
            let mut pill =
                ui::progress_pill(t, trigger_key, m.label.clone(), m.pct, m.done, open, true)
                    .on_press(move |s: &mut AppState| {
                        s.panel.subagents_popover = None;
                        s.panel.progress_popover = match &s.panel.progress_popover {
                            Some(ProgressPopover::Group(cur_g, cur_a))
                                if cur_g == &gid && cur_a == &aid =>
                            {
                                None
                            }
                            _ => Some(ProgressPopover::Group(gid.clone(), aid.clone())),
                        };
                    });
            if open {
                let panel = ui::agent_progress_popover(
                    t,
                    ui::ProgressPopoverSpec {
                        key: &popover_key,
                        title: &m.label,
                        minimize_label: panel_texts::MINIMIZE_PROGRESS.get(t.lang),
                        pct: m.pct,
                        done: m.done,
                        steps: &m.steps,
                    },
                    |s: &mut AppState| s.panel.progress_popover = None,
                );
                let panel = ui::attach(panel, &trigger_for_attach, Side::Top, Align::End, 10.0);
                let panel = ui::dismissable(panel, &trigger_for_dismiss, |s: &mut AppState, _| {
                    s.panel.progress_popover = None;
                });
                pill = pill.portal(ui::POPOVERS, panel);
            }
            pill
        });
        let right_pills = (sub_pill.is_some() || progress_pill.is_some()).then(|| {
            row()
                .center_y()
                .gap(6.0)
                .shrink()
                .children(sub_pill)
                .children(progress_pill)
        });
        bar = bar.child(
            row()
                .key(format!("group-status-row-{}", member.id))
                .w_full()
                .min_h(28.0)
                .mb(8.0)
                .px(4.0)
                .gap(12.0)
                .center_y()
                .justify_between()
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .center_y()
                        .children(left)
                        .child(spacer()),
                )
                .children(right_pills),
        );
    }
    has_rows.then_some(bar)
}

pub(crate) fn embedded_chat(
    s: &AppState,
    t: &Tokens,
    group: &Group,
    now: UnixMs,
    content_w: f32,
    options: GroupChatOptions,
) -> El {
    let b = t.board;
    let gid_send = group.id.clone();
    let gid_btn = group.id.clone();
    let stream = if group.messages.is_empty() && options.show_empty_welcome {
        empty_welcome(s, t, group)
    } else {
        let today = time::day(now, s.local_time(now));
        let gid_key = group.id.clone();
        let gid_build = group.id.clone();
        let total = group.messages.len();
        let mut last_chief_id: Option<MessageId> = None;
        let mut last_by_agent: std::collections::HashMap<mh_protocol::AgentId, MessageId> =
            std::collections::HashMap::new();
        for m in group.messages.iter().rev() {
            match &m.sender {
                GroupSender::Chief if last_chief_id.is_none() => {
                    last_chief_id = Some(m.id.clone());
                }
                GroupSender::Agent { id, .. } => {
                    last_by_agent
                        .entry(id.clone())
                        .or_insert_with(|| m.id.clone());
                }
                _ => {}
            }
        }
        let row_ctx = std::rc::Rc::new(GroupRowContext {
            last_chief_id,
            last_by_agent,
        });
        let version = (
            group.id.as_str(),
            total,
            group.messages.first().map(|m| m.id.as_str()),
            group.messages.last().map(|m| m.id.as_str()),
            t.font_zoom_pct,
        );
        let est_msg_h = EST_GROUP_MSG_H * s.font_scale();
        let mut column = col()
            .key("group-chat-messages")
            .role("list")
            .label(texts::CONVERSATION.get(t.lang))
            .focus_group()
            .w_full()
            .px(options.padding_x)
            .pt(options.top_pad)
            .pb(8.0)
            .growth(GrowthSpec::default())
            .virtual_rows_version(version)
            .virtual_rows_key_with(
                total,
                est_msg_h,
                move |s: &AppState, index, emit| {
                    let id = s
                        .workspace_index()
                        .group(&s.client.state().agents, &gid_key)
                        .and_then(|g| g.messages.get(index))
                        .map(|m| m.id.as_str())
                        .unwrap_or("");
                    format_group_row_key(id, emit);
                },
                move |s: &AppState, index| {
                    ui::with_font_scale(s.font_scale(), || {
                        let t = s.tokens();
                        let idx = s.workspace_index();
                        let Some(group) = idx.group(&s.client.state().agents, &gid_build) else {
                            return el();
                        };
                        drop(idx);
                        build_group_row(s, &t, group, index, today, content_w, &row_ctx)
                    })
                },
            );
        if let Some(max_w) = options.max_w {
            column = column.max_w(max_w);
        }
        let load_older = group.has_more_messages.then(|| {
            super::history::load_older_button(
                s,
                t,
                super::history::HistoryTarget::Group(group.id.clone()),
            )
        });
        col()
            .key(GROUP_SCROLL)
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .items_center()
            .scroll(ScrollSpec::stick_bottom())
            .scroll_anchor()
            .children(load_older)
            .child(column)
    };

    let activity_bar = group_status_progress_rows(s, t, group, now, options.show_status_pills);
    let ph = if group.is_bot_group {
        bots::texts::message_group_placeholder(t.lang, &group.name)
    } else {
        texts::message_group_placeholder(t.lang, &group.name)
    };
    let target = attachments::ComposerTarget::Group(group.id.clone());
    let rec_target = RecordingTarget::Group(group.id.clone());
    let gid_edit_input = group.id.clone();
    let gid_esc = group.id.clone();
    let target_paste = target.clone();
    let target_add = target.clone();
    let target_drop = target.clone();
    let target_col_paste = target.clone();
    let rec_target_start = rec_target.clone();
    let picker_target = picker::PickerTarget::Group(group.id.clone());
    let p_change = picker_target.clone();
    let p_caret = picker_target.clone();
    let p_key = picker_target.clone();
    let p_focus = picker_target.clone();

    let reply_strip = group_reply_strip(s, t, group);
    let mut composer = if let Some(active) = recording::active_for(s, &rec_target) {
        ui::composer_card(t)
            .key("group-composer")
            .children(reply_strip)
            .child(
                col()
                    .key("group-composer-body")
                    .pt(2.0)
                    .gap(16.0)
                    .child(recording::strip(t, active))
                    .child(recording::footer(t)),
            )
    } else {
        let edit_state = s.shell.group_composer(&group.id);
        let prompt = ui::input(
            t,
            edit_state,
            body_regular(),
            texts::MESSAGE.get(t.lang),
            "",
        )
        .key(GROUP_COMPOSER)
        .placeholder(ph, b.text_tertiary)
        .caret_color(b.accent_500)
        .active_descendant(picker::lit_row_for(s, &picker_target))
        .wrap_anywhere()
        .w_full()
        .on_edit(move |s: &mut AppState| s.shell.group_composer_mut(&gid_edit_input))
        .on_input_paste(move |s: &mut AppState, content, tx| {
            attachments::on_input_paste_for(&target_paste, s, content, tx)
        })
        .on_input_change(move |s: &mut AppState, _: &mut Tx| {
            picker::refresh_for(s, p_change.clone())
        })
        .on_input_selection(move |s: &mut AppState, _: &mut Tx| {
            picker::follow_caret_for(s, p_caret.clone())
        })
        .on_input_key(move |s: &mut AppState, ev, tx: &mut Tx| {
            if picker::on_key_for(s, &p_key, ev, tx) {
                return true;
            }
            ev.key == Key::Escape && clear_visible_group_reply(s, &gid_esc)
        })
        .on_focus_change(move |s: &mut AppState, _, tx: &mut Tx| {
            picker::follow_focus_for(s, p_focus.clone(), tx)
        })
        .on_submit(move |s: &mut AppState, tx: &mut Tx| send_group(s, gid_send.clone(), tx));
        let prompt = ui::with_tokens(t, prompt, edit_state);

        ui::composer_card(t)
            .key("group-composer")
            .children(reply_strip)
            .child(
                col()
                    .key("group-composer-body")
                    .pt(2.0)
                    .gap(16.0)
                    .children(attachments::composer_strip_for(s, t, &target))
                    .child(
                        row()
                            .w_full()
                            .px(4.0)
                            .child(auto_grow(prompt, 1, MAX_LINES)),
                    )
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .justify_between()
                            .gap(8.0)
                            .child(
                                ui::composer_add(
                                    t,
                                    "group-composer-add",
                                    texts::ATTACH_FILES.get(t.lang),
                                )
                                .on_press(
                                    move |s: &mut AppState, tx: &mut Tx| {
                                        attachments::pick_files_for(target_add.clone(), s, tx);
                                    },
                                ),
                            )
                            .child(
                                row()
                                    .center_y()
                                    .gap(6.0)
                                    .child(
                                        ui::composer_mic(
                                            t,
                                            "group-composer-mic",
                                            texts::SEND_AUDIO.get(t.lang),
                                        )
                                        .on_press(
                                            move |s: &mut AppState, tx: &mut Tx| {
                                                recording::start_for(
                                                    rec_target_start.clone(),
                                                    s,
                                                    tx,
                                                );
                                            },
                                        ),
                                    )
                                    .child(
                                        ui::composer_send(
                                            t,
                                            "group-composer-send",
                                            texts::SEND_MESSAGE.get(t.lang),
                                            false,
                                        )
                                        .on_press(
                                            move |s: &mut AppState, tx: &mut Tx| {
                                                send_group(s, gid_btn.clone(), tx)
                                            },
                                        ),
                                    ),
                            ),
                    ),
            )
    };
    if let Some(open) = s
        .shell
        .picker
        .as_ref()
        .filter(|p| p.target == picker_target)
    {
        composer = composer.portal(ui::POPOVERS, picker::view_for(s, t, open, "group-composer"));
    }

    let mut dock = col()
        .key("group-composer-dock")
        .w_full()
        .pt(6.0)
        .px(options.padding_x)
        .pb(options.bottom_pad)
        .children(activity_bar)
        .child(composer);
    if let Some(max_w) = options.max_w {
        dock = dock.max_w(max_w);
    }

    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .on_drop_files(move |s: &mut AppState, paths, tx| {
            attachments::attach_paths_for(&target_drop, s, paths, tx);
        })
        .on_paste_content(move |s: &mut AppState, content, tx| {
            attachments::on_paste_for(&target_col_paste, s, content, tx);
        })
        .child(stream)
        .child(dock)
}
