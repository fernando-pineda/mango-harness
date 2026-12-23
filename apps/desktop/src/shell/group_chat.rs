use mh_protocol::agents::{Command as AgentsCommand, Group, GroupSender, Status};
use mh_protocol::{Command as Workspace, GroupId, UnixMs};
use rune::{Color, Cursor, Cx, El, ScrollSpec, Tx, auto_grow, col, el, icon, row, text};

use super::{attachments, chat, mentions, texts, time, working};
use crate::app::{ActiveChat, AppState};
use crate::avatar;
use crate::ui::{
    self, Button, ButtonKind, ButtonSize, ContextEntry, body_2_regular, body_medium, body_regular,
    context_menu, icons, mono, sans,
};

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
    for member_id in &ordered {
        if shown.len() >= 3 {
            break;
        }
        if let Some(agent) = state.agents.agents.iter().find(|a| {
            a.id == *member_id
                || a.profile_id.as_deref() == Some(member_id.as_str())
                || a.name.eq_ignore_ascii_case(member_id)
        }) {
            let avatar = avatar::deployed(agent, &state.settings, size);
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
    for agent in state.agents.group_agents(group) {
        if shown.len() >= 3 {
            break;
        }
        let avatar = avatar::deployed(agent, &state.settings, size);
        add(agent.id.clone(), avatar, &mut shown);
    }
    if shown.is_empty() {
        stack = stack.child(avatar::chief(&state.settings.chief.avatar, size));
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
    tx.focus("group-composer-input", false);
    tx.scroll_to_bottom("group-chat-scroll");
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
    let gid_send = group.id.clone();
    let gid_btn = group.id.clone();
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
                ),
        )
        .on_secondary_press(move |s: &mut AppState, press, tx| {
            let gid = gid_delete.clone();
            let entries = vec![
                ContextEntry::item("back", texts::BACK_TO_CHIEF.get(lang)).icon(&icons::BACK),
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

    let mut stream = col()
        .w_full()
        .max_w(chat::COLUMN_W)
        .px(chat::COLUMN_PX)
        .gap(14.0);

    if group.messages.is_empty() {
        stream = stream.child(
            el().py(48.0).self_center().child(
                text(texts::EMPTY_GROUP_CHAT.get(t.lang))
                    .font(body_regular())
                    .color(b.text_secondary),
            ),
        );
    } else {
        let today = time::day(now, s.local_time(now));
        let mut last_day = None;
        for msg in &group.messages {
            let local = s.local_time(msg.at);
            let day = time::day(msg.at, local);
            if last_day.replace(day) != Some(day) {
                stream = stream.child(
                    text(time::date_marker(t.lang, local, today - day))
                        .font(sans(11.0, 400.0, 16.0, 0.02))
                        .color(t.muted)
                        .self_center(),
                );
            }
            let copy_body = msg.text.clone();
            let msg_el =
                match &msg.sender {
                    GroupSender::Owner => col()
                        .w_full()
                        .items_end()
                        .gap(6.0)
                        .children(
                            (!msg.attachments.is_empty())
                                .then(|| attachments::chat_media(s, &t, &msg.attachments, true)),
                        )
                        .child(
                            row()
                                .max_w(652.0 * 0.82)
                                .pt(11.0)
                                .px(15.0)
                                .pb(12.0)
                                .corners([16.0, 16.0, 5.0, 16.0])
                                .fill(t.bubble)
                                .child(mentions::render_owner_text(s, &t, &msg.text)),
                        ),
                    GroupSender::Chief => col()
                        .w_full()
                        .items_start()
                        .gap(4.0)
                        .child(
                            row()
                                .center_y()
                                .gap(6.0)
                                .child(avatar::chief(&state.settings.chief.avatar, 20.0))
                                .child(
                                    text(state.settings.chief.name.clone())
                                        .font(sans(12.0, 600.0, 18.0, -0.004))
                                        .color(b.text_primary),
                                ),
                        )
                        .children(
                            (!msg.attachments.is_empty())
                                .then(|| attachments::chat_media(s, &t, &msg.attachments, false)),
                        )
                        .child(mentions::render_prose(s, &t, &msg.text, false, 632.0)),
                    GroupSender::Agent {
                        id,
                        name,
                        folder,
                        avatar: av,
                    } => {
                        let av_el = state
                            .agents
                            .agents
                            .iter()
                            .find(|a| a.id == *id)
                            .map(|a| avatar::deployed(a, &state.settings, 22.0))
                            .unwrap_or_else(|| avatar::agent(av, 22.0));
                        row().w_full().items_start().gap(10.0).child(av_el).child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(3.0)
                                .child(
                                    row()
                                        .center_y()
                                        .gap(8.0)
                                        .child(
                                            text(name.clone())
                                                .font(sans(12.5, 600.0, 18.0, -0.004))
                                                .color(b.text_primary),
                                        )
                                        .children((!folder.is_empty()).then(|| {
                                            text(folder.clone())
                                                .font(mono(11.0, 400.0, 15.0, 0.0))
                                                .color(b.text_secondary)
                                                .px(6.0)
                                                .py(1.0)
                                                .radius(4.0)
                                                .fill(b.background_tertiary_default)
                                        })),
                                )
                                .children((!msg.attachments.is_empty()).then(|| {
                                    attachments::chat_media(s, &t, &msg.attachments, false)
                                }))
                                .child(mentions::render_prose(s, &t, &msg.text, false, 600.0)),
                        )
                    }
                };
            stream = stream.child(
                msg_el.on_secondary_press(move |s: &mut AppState, press, tx| {
                    let text_to_copy = copy_body.clone();
                    let entries = vec![
                        ContextEntry::item("copy", texts::COPY.get(lang))
                            .icon(&icons::COPY)
                            .symbol("doc.on.doc"),
                    ];
                    context_menu::open(
                        s,
                        press,
                        entries,
                        move |s, picked, tx| {
                            if picked == "copy" && !text_to_copy.is_empty() {
                                tx.copy_then(text_to_copy.clone(), |_: &mut AppState, _, _| {});
                                s.notify(texts::COPIED.get(s.lang()), tx);
                            }
                        },
                        tx,
                    );
                }),
            );
        }
    }

    let mut group_agents = state.agents.group_agents(group);
    group_agents.sort_by_key(|agent| !state.agents.agent_is_group_chief(agent, group));
    let working_members: Vec<_> = group_agents
        .into_iter()
        .filter(|agent| matches!(agent.status, Status::Planning | Status::Running))
        .collect();
    let mut activity_bar = col().w_full().gap(4.0);
    for m in working_members {
        activity_bar = activity_bar.child(el().pb(6.0).pl(4.0).child(working::agent_activity_row(
            s,
            &t,
            &m.name,
            m.activity.as_ref(),
            true,
        )));
    }

    let ph = texts::message_group_placeholder(t.lang, &group.name);
    let target = attachments::ComposerTarget::Group(group.id.clone());
    let gid_edit = group.id.clone();
    let target_paste = target.clone();
    let target_add = target.clone();
    let target_drop = target.clone();
    let target_col_paste = target.clone();
    let prompt = ui::input(
        &t,
        s.shell.group_composer(&group.id),
        body_regular(),
        texts::MESSAGE.get(t.lang),
        "",
    )
    .key("group-composer-input")
    .placeholder(ph, b.text_tertiary)
    .caret_color(b.accent_500)
    .wrap_anywhere()
    .w_full()
    .on_edit(move |s: &mut AppState| s.shell.group_composer_mut(&gid_edit))
    .on_input_paste(move |s: &mut AppState, content, tx| {
        attachments::on_input_paste_for(&target_paste, s, content, tx)
    })
    .on_submit(move |s: &mut AppState, tx: &mut Tx| send_group(s, gid_send.clone(), tx));

    let composer = ui::composer_card(&t).child(
        col()
            .pt(2.0)
            .gap(14.0)
            .children(attachments::composer_strip_for(s, &t, &target))
            .child(row().w_full().px(4.0).child(auto_grow(prompt, 1, 8)))
            .child(
                row()
                    .w_full()
                    .center_y()
                    .justify_between()
                    .child(
                        row()
                            .center_y()
                            .gap(10.0)
                            .child(
                                ui::composer_add(
                                    &t,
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
                                    .gap(5.0)
                                    .child(
                                        icon(&icons::NAV_AGENTS, 14.0)
                                            .color(b.foreground_icon_tertiary)
                                            .a11y_hidden(),
                                    )
                                    .child(
                                        text(texts::group_members_count(
                                            t.lang,
                                            group.members.len(),
                                        ))
                                        .font(body_2_regular())
                                        .color(b.text_secondary),
                                    ),
                            ),
                    )
                    .child(
                        ui::composer_send(
                            &t,
                            "group-composer-send",
                            texts::SEND_MESSAGE.get(t.lang),
                            false,
                        )
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            send_group(s, gid_btn.clone(), tx)
                        }),
                    ),
            ),
    );

    let _ = cx;
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .items_center()
        .on_drop_files(move |s: &mut AppState, paths, tx| {
            attachments::attach_paths_for(&target_drop, s, paths, tx);
        })
        .on_paste_content(move |s: &mut AppState, content, tx| {
            attachments::on_paste_for(&target_col_paste, s, content, tx);
        })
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
        .child(
            col()
                .key("group-chat-scroll")
                .grow(1.0)
                .min_h(0.0)
                .w_full()
                .items_center()
                .pt(12.0)
                .pb(8.0)
                .scroll(ScrollSpec::stick_bottom())
                .scroll_anchor()
                .child(stream),
        )
        .child(
            col()
                .w_full()
                .max_w(chat::COLUMN_W)
                .pt(6.0)
                .px(chat::COLUMN_PX)
                .pb(22.0)
                .child(activity_bar)
                .child(composer),
        )
}
