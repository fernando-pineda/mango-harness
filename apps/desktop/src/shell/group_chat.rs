use std::hash::{DefaultHasher, Hash, Hasher};

use mh_i18n::Text;
use mh_protocol::agents::{Agent, Command as AgentsCommand, Group, GroupMessage, GroupSender};
use mh_protocol::{Command as Workspace, GroupId, UnixMs};
use rune::{
    Align, Color, Cursor, Cx, El, GrowthSpec, Icon, ScrollSpec, Side, Tx, auto_grow, col, el, icon,
    memo, row, spacer, text,
};

use super::{
    attachments, chat, composer, mentions, picker,
    recording::{self, RecordingTarget},
    texts, time, working,
};
use crate::app::{ActiveChat, AppState};
use crate::avatar;
use crate::panel::{ProgressPopover, bots, progress, texts as panel_texts};
use crate::theme::Tokens;
use crate::ui::{
    self, Button, ButtonKind, ButtonSize, ChipColor, ContextEntry, LinkButton, LinkKind, MenuItem,
    body_2_regular, body_medium, body_regular, context_menu, icons, mono, sans,
};

const CONTENT_W: f32 = 652.0;
const PROSE_W: f32 = 632.0;
const MAX_LINES: usize = 10;
pub(crate) const GROUP_COMPOSER: &str = "group-composer-input";
pub(crate) const GROUP_SCROLL: &str = "group-chat-scroll";

pub(crate) struct GroupChatOptions {
    pub max_w: Option<f32>,
    pub padding_x: f32,
    pub bottom_pad: f32,
    pub top_pad: f32,
    pub show_empty_welcome: bool,
}

impl GroupChatOptions {
    pub fn full() -> Self {
        Self {
            max_w: Some(chat::COLUMN_W),
            padding_x: chat::COLUMN_PX,
            bottom_pad: 22.0,
            top_pad: 28.0,
            show_empty_welcome: true,
        }
    }

    pub fn bot_group() -> Self {
        Self {
            max_w: None,
            padding_x: 22.0,
            bottom_pad: 16.0,
            top_pad: 14.0,
            show_empty_welcome: false,
        }
    }
}

fn member_name(s: &AppState, id: &str) -> String {
    let state = s.client.state();
    state
        .agents
        .agents
        .iter()
        .find(|a| {
            a.id == id || a.profile_id.as_deref() == Some(id) || a.name.eq_ignore_ascii_case(id)
        })
        .map(|a| a.name.clone())
        .or_else(|| {
            state
                .settings
                .agents
                .iter()
                .find(|p| p.id == id || p.name.eq_ignore_ascii_case(id))
                .map(|p| p.name.clone())
        })
        .unwrap_or_else(|| id.to_owned())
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
    s.client
        .send(Workspace::Agents(AgentsCommand::SendGroupMessage {
            group: group_id.clone(),
            text: content,
            attachments: attached,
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
            action(t, id, "reply", texts::REPLY, &icons::REPLY)
                .on_press(|_: &mut AppState, tx: &mut Tx| tx.focus(GROUP_COMPOSER, false)),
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
    s.mentions.targets(state).version().hash(&mut h);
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
            if let Some(a) = state.agents.agents.iter().find(|a| a.id == *id) {
                a.profile_id.hash(&mut h);
                a.avatar.shape.hash(&mut h);
                a.avatar.color.hash(&mut h);
                if let Some(bot) = &a.bot {
                    bot.expression.hash(&mut h);
                }
                working::is_agent_working(a).hash(&mut h);
            }
        }
    }
    h.finish()
}

fn build_group_row(
    s: &AppState,
    t: &Tokens,
    group: &Group,
    index: usize,
    today: i64,
    content_w: f32,
) -> El {
    let state = s.client.state();
    let total = group.messages.len();
    let Some(msg) = group.messages.get(index) else {
        return el();
    };
    let prose_w = (content_w - 20.0).max(160.0);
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
            let is_last_chief = group
                .messages
                .iter()
                .rfind(|m| matches!(m.sender, GroupSender::Chief))
                .is_some_and(|l| l.id == msg.id);
            let w = state.chat.chief_busy && is_last_chief;
            (w, live_enabled && w)
        }
        GroupSender::Agent { id, .. } => {
            let matched = state.agents.agents.iter().find(|a| a.id == *id);
            let working_now = matched.is_some_and(working::is_agent_working);
            let is_last_from_agent = group
                .messages
                .iter()
                .rfind(|m| matches!(&m.sender, GroupSender::Agent { id: other, .. } if other == id))
                .is_some_and(|l| l.id == msg.id);
            (false, live_enabled && working_now && is_last_from_agent)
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
            return bots::pane::run_notice_pill(t, notice, true, time_str);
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
                let entries = vec![
                    ContextEntry::item("copy", texts::COPY.get(lang))
                        .icon(&icons::COPY)
                        .symbol("doc.on.doc"),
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
                    .then(|| attachments::chat_media(s, t, &msg.attachments, true));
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
                    .child(col().items_end().gap(6.0).children(media).children(bubble))
                    .children(failure(t, msg, prose_w))
                    .child(actions_slot(shown, || {
                        message_actions(s, t, &group.id, msg).pr(1.0)
                    }))
            }
            GroupSender::Chief => {
                let media = (!msg.attachments.is_empty())
                    .then(|| attachments::chat_media(s, t, &msg.attachments, false).mb(6.0));
                let body = (!msg.text.is_empty() || writing || msg.attachments.is_empty())
                    .then(|| mentions::render_prose(s, t, &msg.text, writing, prose_w));
                item.items_start()
                    .child(
                        row()
                            .h(21.0)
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
                    .children(body)
                    .children(failure(t, msg, prose_w))
                    .child(actions_slot(shown, || {
                        message_actions(s, t, &group.id, msg)
                    }))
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
                    None if group.is_bot_group => avatar::chief(
                        &mh_protocol::settings::Avatar {
                            expression: "neutral".into(),
                            shape: av.shape.clone(),
                            color: av.color.clone(),
                        },
                        20.0,
                    ),
                    None => avatar::agent(av, 20.0),
                };
                let media = (!msg.attachments.is_empty())
                    .then(|| attachments::chat_media(s, t, &msg.attachments, false).mb(6.0));
                let body = (!msg.text.is_empty() || msg.attachments.is_empty())
                    .then(|| mentions::render_prose(s, t, &msg.text, false, prose_w));
                item.items_start()
                    .child(
                        row()
                            .h(21.0)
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
                                el().h(17.0)
                                    .px(5.0)
                                    .radius(5.0)
                                    .fill(t.chip)
                                    .center()
                                    .child(
                                        text(bots::texts::SUPERVISES.get(t.lang))
                                            .font(sans(10.0, 500.0, 13.0, 0.0))
                                            .color(t.blue),
                                    )
                            }))
                            .children((!group.is_bot_group && !folder.is_empty()).then(|| {
                                text(folder.clone())
                                    .font(mono(10.0, 400.0, 14.0, -0.02))
                                    .color(t.chip_text)
                                    .px(5.0)
                                    .py(1.0)
                                    .radius(4.0)
                                    .fill(t.chip)
                            })),
                    )
                    .children(media)
                    .children(body)
                    .children(failure(t, msg, prose_w))
                    .child(actions_slot(shown, || {
                        message_actions(s, t, &group.id, msg)
                    }))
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

fn group_member_agents<'a>(s: &'a AppState, group: &Group) -> Vec<&'a Agent> {
    let state = s.client.state();
    if group.is_bot_group {
        let mut members: Vec<&Agent> = group
            .members
            .iter()
            .filter_map(|mid| {
                state
                    .agents
                    .bots()
                    .find(|b| b.id == *mid || b.name.eq_ignore_ascii_case(mid))
            })
            .collect();
        members.sort_by_key(|bot| !group.matches_chief(bot));
        members
    } else {
        let mut members = state.agents.group_agents(group);
        members.sort_by_key(|agent| !state.agents.agent_is_group_chief(agent, group));
        members
    }
}

fn group_status_progress_rows(s: &AppState, t: &Tokens, group: &Group) -> El {
    let members = group_member_agents(s, group);
    let mut bar = col().w_full();
    for member in members {
        let is_working = working::is_agent_working(member);
        let demo = s.panel.demo_steps.get(&member.id).map(Vec::as_slice);
        let model = progress::build(t.lang, member, &s.client.state().agents, demo);
        if !is_working && model.is_none() {
            continue;
        }
        let timer = is_working.then_some(s.shell.working.agent_elapsed.max(0.0));
        let left = is_working.then(|| {
            working::agent_activity_row_timed(
                s,
                t,
                &member.name,
                member.activity.as_ref(),
                false,
                timer,
            )
        });
        let right = model.map(|m| {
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
                .children(right),
        );
    }
    bar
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
        let mut column = col()
            .key("group-chat-messages")
            .role("list")
            .label(texts::CONVERSATION.get(t.lang))
            .focus_group()
            .w_full()
            .px(options.padding_x)
            .growth(GrowthSpec::default())
            .virtual_rows_version(group.id.as_str())
            .virtual_rows_key_with(
                total,
                EST_GROUP_MSG_H,
                move |s: &AppState, index, emit| {
                    let id = s
                        .client
                        .state()
                        .agents
                        .groups
                        .iter()
                        .find(|g| g.id == gid_key)
                        .and_then(|g| g.messages.get(index))
                        .map(|m| m.id.as_str())
                        .unwrap_or("");
                    format_group_row_key(id, emit);
                },
                move |s: &AppState, index| {
                    let t = s.tokens();
                    let Some(group) = s
                        .client
                        .state()
                        .agents
                        .groups
                        .iter()
                        .find(|g| g.id == gid_build)
                    else {
                        return el();
                    };
                    build_group_row(s, &t, group, index, today, content_w)
                },
            );
        if let Some(max_w) = options.max_w {
            column = column.max_w(max_w);
        }
        col()
            .key(GROUP_SCROLL)
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .items_center()
            .pt(options.top_pad)
            .pb(8.0)
            .scroll(ScrollSpec::stick_bottom())
            .scroll_anchor()
            .child(column)
    };

    let activity_bar = group_status_progress_rows(s, t, group);
    let ph = if group.is_bot_group {
        bots::texts::message_group_placeholder(t.lang, &group.name)
    } else {
        texts::message_group_placeholder(t.lang, &group.name)
    };
    let target = attachments::ComposerTarget::Group(group.id.clone());
    let rec_target = RecordingTarget::Group(group.id.clone());
    let gid_edit_input = group.id.clone();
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

    let mut composer = if let Some(active) = recording::active_for(s, &rec_target) {
        ui::composer_card(t).key("group-composer").child(
            col()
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
            picker::on_key_for(s, &p_key, ev, tx)
        })
        .on_focus_change(move |s: &mut AppState, _, tx: &mut Tx| {
            picker::follow_focus_for(s, p_focus.clone(), tx)
        })
        .on_submit(move |s: &mut AppState, tx: &mut Tx| send_group(s, gid_send.clone(), tx));
        let prompt = ui::with_tokens(t, prompt, edit_state);

        ui::composer_card(t).key("group-composer").child(
            col()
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
                                            recording::start_for(rec_target_start.clone(), s, tx);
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
        .w_full()
        .pt(6.0)
        .px(options.padding_x)
        .pb(options.bottom_pad)
        .child(activity_bar)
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

pub fn view(s: &AppState, cx: &Cx<AppState>, group_id: &str, now: UnixMs) -> El {
    let t = s.tokens();
    let b = t.board;
    let state = s.client.state();
    let Some(group) = state.agents.groups.iter().find(|g| g.id == group_id) else {
        return col().w_full().h_full().center().child(
            Button::new("group-missing-back", texts::BACK_TO_CHIEF.get(t.lang))
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Small)
                .build(&t)
                .on_press(|s: &mut AppState| s.nav.active_chat = ActiveChat::Chief),
        );
    };

    let gid_delete = group.id.clone();
    let gid_edit = group.id.clone();
    let gid_edit_btn = group.id.clone();
    let lang = t.lang;
    let chief_name = group.chief.as_deref().map(|id| member_name(s, id));
    let chief_line = texts::group_chief_line(t.lang, chief_name.as_deref());

    let back = row()
        .key("group-back-to-chief")
        .role("button")
        .label(texts::BACK_TO_CHIEF.get(t.lang))
        .center_y()
        .gap(4.0)
        .px(8.0)
        .h(30.0)
        .radius(8.0)
        .cursor(Cursor::Pointer)
        .fill(Color::TRANSPARENT)
        .hover_fill(b.background_primary_hover)
        .child(
            icon(&icons::BACK, 16.0)
                .color(b.foreground_icon_secondary)
                .a11y_hidden(),
        )
        .child(
            text(texts::BACK_TO_CHIEF.get(t.lang))
                .font(body_regular())
                .color(b.text_secondary)
                .a11y_hidden(),
        )
        .on_press(|s: &mut AppState| s.nav.active_chat = ActiveChat::Chief);

    let edit_btn = ui::icon_button(
        &t,
        "group-header-edit",
        texts::EDIT_GROUP.get(t.lang),
        &icons::EDIT,
        15.0,
        28.0,
    )
    .on_press(move |s: &mut AppState| {
        if let Some(group) = s
            .client
            .state()
            .agents
            .groups
            .iter()
            .find(|g| g.id == gid_edit_btn)
            .cloned()
        {
            s.panel.group_modal.open_edit(&group);
        }
    });

    let header = row()
        .w_full()
        .max_w(chat::COLUMN_W)
        .px(chat::COLUMN_PX)
        .pt(14.0)
        .pb(10.0)
        .center_y()
        .justify_between()
        .child(back)
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(stacked_avatars(s, group, 22.0))
                .child(
                    col()
                        .gap(1.0)
                        .child(
                            row()
                                .center_y()
                                .gap(6.0)
                                .child(
                                    text(group.name.clone())
                                        .font(body_medium())
                                        .color(b.text_primary),
                                )
                                .children(group.project.as_deref().map(|project| {
                                    text(format!("#{project}"))
                                        .font(mono(10.0, 400.0, 14.0, -0.02))
                                        .color(t.chip_text)
                                        .px(5.0)
                                        .py(1.0)
                                        .radius(4.0)
                                        .fill(t.chip)
                                }))
                                .child(
                                    text(format!(
                                        "· {}",
                                        texts::group_members_count(t.lang, group.members.len())
                                    ))
                                    .font(body_2_regular())
                                    .color(b.text_secondary),
                                ),
                        )
                        .child(text(chief_line).font(body_2_regular()).color(
                            if chief_name.is_some() {
                                b.accent_500
                            } else {
                                b.text_secondary
                            },
                        )),
                )
                .child(edit_btn),
        )
        .on_secondary_press(move |s: &mut AppState, press, tx| {
            let gid = gid_delete.clone();
            let edit_gid = gid_edit.clone();
            let entries = vec![
                ContextEntry::item("back", texts::BACK_TO_CHIEF.get(lang)).icon(&icons::BACK),
                ContextEntry::item("edit", texts::EDIT_GROUP.get(lang)).icon(&icons::EDIT),
                ContextEntry::Separator,
                ContextEntry::item("delete", texts::DELETE_GROUP.get(lang))
                    .icon(&icons::DELETE)
                    .symbol("trash")
                    .destructive(),
            ];
            context_menu::open(
                s,
                press,
                entries,
                move |s, picked, _| match picked {
                    "back" => s.nav.active_chat = ActiveChat::Chief,
                    "edit" => {
                        if let Some(group) = s
                            .client
                            .state()
                            .agents
                            .groups
                            .iter()
                            .find(|g| g.id == edit_gid)
                            .cloned()
                        {
                            s.panel.group_modal.open_edit(&group);
                        }
                    }
                    "delete" => {
                        s.nav.active_chat = ActiveChat::Chief;
                        s.client.send(Workspace::Agents(AgentsCommand::RemoveGroup {
                            id: gid.clone(),
                        }));
                    }
                    _ => {}
                },
                tx,
            );
        });

    let _ = cx;
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .items_center()
        .child(header)
        .children(group.chief.is_none().then(|| {
            el().w_full()
                .max_w(chat::COLUMN_W)
                .px(chat::COLUMN_PX)
                .pb(6.0)
                .child(
                    text(texts::NO_GROUP_CHIEF_HINT.get(t.lang))
                        .font(body_2_regular())
                        .color(t.board.status_dot_yellow),
                )
        }))
        .child(embedded_chat(
            s,
            &t,
            group,
            now,
            CONTENT_W,
            GroupChatOptions::full(),
        ))
}
