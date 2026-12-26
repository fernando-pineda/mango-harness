use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use mh_protocol::Command as Workspace;
use mh_protocol::agents::{
    Agent, AgentMessage, AgentMessageSender, BotMemory, Command as AgentCommand, Group,
    GroupMessage, GroupSender, MemorySource, RunStatus, ScheduledRunNotice, ScheduledTask, Status,
    TaskTarget,
};
use rune::{
    Align, Color, Cursor, Cx, El, ScrollSpec, Side, TextEdit, Tx, auto_grow, col, el, icon, memo,
    row, spacer, text,
};

use super::panel::{bot_avatar_with_dot, group_avatar_stack};
use super::{BotGroupViewTab, BotViewTab, JoinedSelection, open_edit_bot_modal, texts};
use crate::app::{AppState, SettingsSection};
use crate::avatar;
use crate::panel::list::{folder, joined_rail_width, separator};
use crate::panel::texts as panel_texts;
use crate::settings;
use crate::shell::mentions;
use crate::theme::Tokens;
use crate::ui::provider_picker::{self, PickerLabels, PickerSpec, TriggerStyle};
use crate::ui::{
    self, Button, ButtonKind, ButtonSize, MenuItem, body_regular, icons, menu, menu_divider, mono,
    sans, switch, text_area, text_field,
};

const JOINED_RADIUS: f32 = 18.0;
const BOT_COMPOSER_KEY: &str = "bot-chat-composer";
const GROUP_COMPOSER_KEY: &str = "bot-group-composer";

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> Option<El> {
    let selected = s.panel.bots.joined.as_ref()?;
    match selected {
        JoinedSelection::Bot(id) => {
            let bot = s.client.state().agents.bots().find(|b| b.id == *id)?;
            Some(joined_bot_pane(s, cx, bot))
        }
        JoinedSelection::BotGroup(id) => {
            let group = s.client.state().agents.bot_groups().find(|g| g.id == *id)?;
            Some(joined_group_pane(s, cx, group))
        }
    }
}

fn joined_shell(t: &Tokens, key: &str, label: String) -> El {
    col()
        .key(key)
        .role("region")
        .label(label)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .corners([JOINED_RADIUS, 0.0, 0.0, JOINED_RADIUS])
        .fill(t.sheet)
        .on_press(rune::TxHandler::any(|tx| tx.live_only()))
        .on_escape(|s: &mut AppState, _| {
            s.panel.bots.close_joined();
        })
}

fn tab_bar_item(t: &Tokens, key: &str, label: &str, count: Option<usize>, active: bool) -> El {
    let mut r = row()
        .key(key)
        .role("tab")
        .label(match count {
            Some(n) => format!("{label} {n}"),
            None => label.to_owned(),
        })
        .checked(active)
        .h(35.0)
        .gap(5.0)
        .center_y()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(
            text(label)
                .font(sans(12.5, 500.0, 18.0, -0.005))
                .color(if active { t.text } else { t.text_3 })
                .a11y_hidden(),
        );
    if let Some(n) = count {
        r = r.child(
            text(n.to_string())
                .font(mono(10.5, 400.0, 14.0, -0.02))
                .color(if active { t.text_2 } else { t.text_3 })
                .a11y_hidden(),
        );
    }
    if active {
        r = r.border_sides([0.0, 0.0, 2.0, 0.0], t.text).border_layout();
    }
    r
}

fn run_notice_pill(
    t: &Tokens,
    notice: &ScheduledRunNotice,
    is_group: bool,
    time_str: String,
) -> El {
    let kind_label = if is_group {
        texts::GROUP_TASK.get(t.lang)
    } else {
        texts::SCHEDULED_TASK.get(t.lang)
    };
    let (status_color, status_icon, status_text) = match notice.status {
        RunStatus::Done => (t.green, &icons::CHECK, texts::COMPLETED.get(t.lang)),
        RunStatus::Failed => (t.red, &icons::CLOSE, texts::FAILED.get(t.lang)),
        RunStatus::Running => (t.amber, &icons::CLOCK, texts::RUNNING.get(t.lang)),
    };
    el().w_full().py(2.0).center().child(
        row()
            .h(25.0)
            .px(10.0)
            .gap(6.0)
            .center_y()
            .radius(9.0)
            .fill(t.chip)
            .child(icon(&icons::CLOCK, 12.0).color(t.text_3).a11y_hidden())
            .child(
                text(kind_label)
                    .font(sans(11.5, 500.0, 15.0, 0.0))
                    .color(t.text_2),
            )
            .child(separator(t, 11.0, 0.7))
            .child(
                text(notice.task_name.clone())
                    .font(sans(11.5, 500.0, 15.0, 0.0))
                    .color(t.text),
            )
            .child(separator(t, 11.0, 0.7))
            .child(
                text(time_str)
                    .font(mono(11.0, 400.0, 15.0, -0.02))
                    .color(t.text_2),
            )
            .child(separator(t, 11.0, 0.7))
            .child(
                row()
                    .gap(3.0)
                    .center_y()
                    .child(icon(status_icon, 12.0).color(status_color).a11y_hidden())
                    .child(
                        text(status_text)
                            .font(sans(11.5, 500.0, 15.0, 0.0))
                            .color(status_color),
                    ),
            ),
    )
}

/* ============================================================
BOT JOINED PANE
============================================================ */

fn joined_bot_pane(s: &AppState, cx: &mut Cx<AppState>, bot: &Agent) -> El {
    let t = s.tokens();
    let rail_w = joined_rail_width(cx.window_width());
    let joined_w = (cx.window_width() * 0.66 - 12.0 - rail_w).max(280.0);
    let content_w = (joined_w - 48.0).clamp(240.0, 560.0);
    let now = s.now_ms(cx);
    let state = s.client.state();

    let tasks_count = state
        .agents
        .tasks_for_bot(&bot.id)
        .filter(|task| task.enabled)
        .count();
    let mem_count = bot.bot.as_ref().map_or(0, |b| b.memories.len());
    let active_tab = s.panel.bots.bot_tab;

    let tabs = row()
        .key("bot-tabs")
        .role("tablist")
        .w_full()
        .h(35.0)
        .px(24.0)
        .gap(20.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.board.separator_border)
        .border_layout()
        .child(
            tab_bar_item(
                &t,
                "bot-tab-chat",
                texts::TAB_CHAT.get(t.lang),
                None,
                active_tab == BotViewTab::Chat,
            )
            .on_press(|s: &mut AppState| s.panel.bots.bot_tab = BotViewTab::Chat),
        )
        .child(
            tab_bar_item(
                &t,
                "bot-tab-scheduled",
                texts::TAB_SCHEDULED.get(t.lang),
                Some(tasks_count),
                active_tab == BotViewTab::Scheduled,
            )
            .on_press(|s: &mut AppState| s.panel.bots.bot_tab = BotViewTab::Scheduled),
        )
        .child(
            tab_bar_item(
                &t,
                "bot-tab-memory",
                texts::TAB_MEMORY.get(t.lang),
                Some(mem_count),
                active_tab == BotViewTab::Memory,
            )
            .on_press(|s: &mut AppState| s.panel.bots.bot_tab = BotViewTab::Memory),
        );

    let body = match active_tab {
        BotViewTab::Chat => bot_chat_body(s, &t, bot, content_w, now),
        BotViewTab::Scheduled => bot_tasks_body(s, &t, bot, now),
        BotViewTab::Memory => bot_memory_body(s, &t, bot, now),
    };

    joined_shell(&t, "bot-joined-pane", bot.name.clone())
        .child(bot_header(s, &t, bot))
        .child(tabs)
        .child(body)
}

fn bot_header(s: &AppState, t: &Tokens, bot: &Agent) -> El {
    let cfg = bot.bot.as_ref();
    let role = cfg.map(|c| c.role.as_str()).unwrap_or("");
    let notif_on = cfg.is_none_or(|c| c.notifications);
    let paused = bot.is_bot_paused();
    let provider_id = ui::canonical_provider_id(&bot.provider);
    let bot_id_prov = bot.id.clone();
    let bot_id_model = bot.id.clone();
    let bot_id_effort = bot.id.clone();
    let cur_provider_for_model = provider_id.to_owned();
    let cur_provider_for_effort = provider_id.to_owned();
    let cur_model_for_effort = bot.model.clone().unwrap_or_default();
    let cur_effort_for_model = bot.effort.clone().unwrap_or_default();

    let picker = provider_picker::build(PickerSpec {
        state: s.client.state(),
        t,
        labels: PickerLabels {
            trigger_title: panel_texts::PROVIDER_AND_EFFORT.get(t.lang),
            provider: panel_texts::PROVIDER.get(t.lang),
            model: panel_texts::MODEL.get(t.lang),
            own_model: panel_texts::OWN_MODEL.get(t.lang),
            search_models: panel_texts::SEARCH_MODELS.get(t.lang),
            clear_search: panel_texts::CLEAR_SEARCH.get(t.lang),
            no_matching_models: panel_texts::NO_MATCHING_MODELS.get(t.lang),
        },
        trigger_key: "bot-head-provider",
        menu_key: "bot-head-provider-menu",
        search_key: "bot-head-model-search",
        item_prefix: "bot-head",
        style: TriggerStyle::Compact,
        side: Side::Bottom,
        align: Align::End,
        open: s.panel.bots.header_provider_open,
        provider_id,
        selected_model: bot.model.as_deref().unwrap_or(""),
        selected_effort: bot.effort.as_deref().unwrap_or(""),
        query: &s.panel.bots.header_model_query,
        on_toggle: Rc::new(|s: &mut AppState| {
            s.panel.bots.header_provider_open = !s.panel.bots.header_provider_open;
            if !s.panel.bots.header_provider_open {
                s.panel.bots.header_model_query = TextEdit::default();
            }
        }),
        on_close: Rc::new(|s: &mut AppState| {
            s.panel.bots.header_provider_open = false;
            s.panel.bots.header_model_query = TextEdit::default();
        }),
        query_mut: Rc::new(|s: &mut AppState| &mut s.panel.bots.header_model_query),
        on_clear_query: Rc::new(|s: &mut AppState| {
            s.panel.bots.header_model_query = TextEdit::default();
        }),
        on_provider: Rc::new(move |s: &mut AppState, next_prov: String| {
            s.panel.bots.header_model_query = TextEdit::default();
            let default_model = s
                .client
                .state()
                .settings
                .providers
                .iter()
                .find(|p| ui::canonical_provider_id(&p.id) == next_prov)
                .map(|p| p.default_model.clone())
                .filter(|m| !m.is_empty());
            s.client
                .send(Workspace::Agents(AgentCommand::SetBotProvider {
                    id: bot_id_prov.clone(),
                    provider: next_prov,
                    model: default_model,
                    effort: None,
                }));
        }),
        on_model: Rc::new(move |s: &mut AppState, next_model: String| {
            s.client
                .send(Workspace::Agents(AgentCommand::SetBotProvider {
                    id: bot_id_model.clone(),
                    provider: cur_provider_for_model.clone(),
                    model: (!next_model.is_empty()).then_some(next_model),
                    effort: (!cur_effort_for_model.is_empty())
                        .then_some(cur_effort_for_model.clone()),
                }));
        }),
        on_effort: Rc::new(move |s: &mut AppState, next_effort: String| {
            s.client
                .send(Workspace::Agents(AgentCommand::SetBotProvider {
                    id: bot_id_effort.clone(),
                    provider: cur_provider_for_effort.clone(),
                    model: (!cur_model_for_effort.is_empty())
                        .then_some(cur_model_for_effort.clone()),
                    effort: (!next_effort.is_empty()).then_some(next_effort),
                }));
        }),
    });

    let notif_id = bot.id.clone();
    let bell_btn = el()
        .key("bot-head-notifications")
        .role("button")
        .label(texts::NOTIFICATIONS.get(t.lang))
        .checked(notif_on)
        .size(29.0, 29.0)
        .radius(8.0)
        .center()
        .fill(if notif_on {
            t.hover
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(
            icon(&icons::BELL_LINE, 15.0)
                .color(if notif_on { t.text_2 } else { t.text_3 })
                .a11y_hidden(),
        )
        .on_press(move |s: &mut AppState| {
            s.client
                .send(Workspace::Agents(AgentCommand::SetBotNotifications {
                    id: notif_id.clone(),
                    notifications: !notif_on,
                }));
        });

    let edit_bot = bot.clone();
    let pin_id = bot.id.clone();
    let pinned = bot.is_bot_pinned();
    let pause_id = bot.id.clone();
    let del_id = bot.id.clone();
    let more_trigger = el()
        .key("bot-head-more")
        .role("button")
        .label(texts::MORE_OPTIONS.get(t.lang))
        .size(29.0, 29.0)
        .radius(8.0)
        .center()
        .hover_fill(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(icon(&icons::MORE, 15.0).color(t.text_3).a11y_hidden())
        .on_press(|s: &mut AppState| {
            s.panel.bots.header_more_open = !s.panel.bots.header_more_open;
        });

    let more_btn = if s.panel.bots.header_more_open {
        let popup = menu(t, "bot-head-more-menu", texts::MORE_OPTIONS.get(t.lang))
            .w(184.0)
            .child(
                MenuItem::new(
                    "bot-more-pin",
                    if pinned {
                        texts::UNPIN.get(t.lang)
                    } else {
                        texts::PIN.get(t.lang)
                    },
                )
                .leading(
                    icon(
                        if pinned {
                            &icons::PIN_FILL
                        } else {
                            &icons::PIN
                        },
                        14.0,
                    )
                    .color(t.text_2)
                    .a11y_hidden(),
                )
                .build(t)
                .on_press(move |s: &mut AppState| {
                    s.panel.bots.header_more_open = false;
                    s.client.send(Workspace::Agents(AgentCommand::SetBotPinned {
                        id: pin_id.clone(),
                        pinned: !pinned,
                    }));
                }),
            )
            .child(
                MenuItem::new("bot-more-edit", texts::EDIT_BOT.get(t.lang))
                    .leading(icon(&icons::EDIT, 14.0).color(t.text_2).a11y_hidden())
                    .build(t)
                    .on_press(move |s: &mut AppState| {
                        s.panel.bots.header_more_open = false;
                        open_edit_bot_modal(s, &edit_bot);
                    }),
            )
            .child(
                MenuItem::new(
                    "bot-more-pause",
                    if paused {
                        texts::RESUME_BOT.get(t.lang)
                    } else {
                        texts::PAUSE_BOT.get(t.lang)
                    },
                )
                .leading(
                    icon(
                        if paused {
                            &icons::PLAY_FILL
                        } else {
                            &icons::PAUSE_FILL
                        },
                        14.0,
                    )
                    .color(t.text_2)
                    .a11y_hidden(),
                )
                .build(t)
                .on_press(move |s: &mut AppState| {
                    s.panel.bots.header_more_open = false;
                    s.client.send(Workspace::Agents(AgentCommand::SetBotPaused {
                        id: pause_id.clone(),
                        paused: !paused,
                    }));
                }),
            )
            .child(menu_divider(t))
            .child(
                MenuItem::new("bot-more-delete", texts::DELETE_BOT.get(t.lang))
                    .leading(icon(&icons::DELETE, 14.0).color(t.red).a11y_hidden())
                    .build(t)
                    .on_press(move |s: &mut AppState| {
                        s.panel.bots.header_more_open = false;
                        s.panel.bots.close_joined();
                        s.client.send(Workspace::Agents(AgentCommand::RemoveBot {
                            id: del_id.clone(),
                        }));
                    }),
            );
        let anchored = ui::attach(
            ui::dismissable(popup, "bot-head-more", |s: &mut AppState, _| {
                s.panel.bots.header_more_open = false;
            }),
            "bot-head-more",
            Side::Bottom,
            Align::End,
            ui::MENU_GAP,
        );
        more_trigger.portal(ui::POPOVERS, anchored)
    } else {
        more_trigger
    };

    row()
        .h(58.0)
        .pl(14.0)
        .pr(16.0)
        .gap(10.0)
        .center_y()
        .justify_between()
        .child(
            row()
                .gap(9.0)
                .center_y()
                .min_w(0.0)
                .child(
                    el().key("bot-head-back")
                        .role("button")
                        .label(texts::BACK_TO_BOTS.get(t.lang))
                        .size(28.0, 28.0)
                        .radius(8.0)
                        .center()
                        .hover_fill(t.hover)
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .press_on_return()
                        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
                        .child(icon(&icons::BACK, 15.0).color(t.text_3).a11y_hidden())
                        .on_press(|s: &mut AppState| s.panel.bots.close_joined()),
                )
                .child(bot_avatar_with_dot(s, t, bot, 30.0, t.sheet))
                .child(
                    col()
                        .min_w(0.0)
                        .gap(1.0)
                        .child(
                            row()
                                .gap(6.0)
                                .center_y()
                                .child(
                                    text(bot.name.clone())
                                        .font(sans(14.0, 600.0, 18.0, -0.012))
                                        .color(t.text),
                                )
                                .child(folder(t, &format!("#{}", bot.folder), 10.0)),
                        )
                        .children((!role.is_empty()).then(|| {
                            text(role)
                                .font(sans(11.5, 400.0, 15.0, 0.0))
                                .color(t.text_3)
                                .truncate()
                        })),
                ),
        )
        .child(
            row()
                .gap(6.0)
                .center_y()
                .shrink()
                .child(picker)
                .child(bell_btn)
                .child(more_btn),
        )
}

fn bot_chat_body(s: &AppState, t: &Tokens, bot: &Agent, content_w: f32, now: i64) -> El {
    let mut items: Vec<El> = Vec::new();
    if let Some(first) = bot.messages.first() {
        let stamp = texts::day_stamp(s, t.lang, first.at, now);
        items.push(
            el().w_full().py(4.0).center().child(
                text(stamp)
                    .font(mono(11.0, 400.0, 15.0, -0.02))
                    .color(t.text_3),
            ),
        );
    }

    let bot_av = bot.bot_avatar();
    for msg in &bot.messages {
        if let Some(notice) = &msg.scheduled_run {
            let time_str = texts::clock(s, notice.at);
            items.push(run_notice_pill(t, notice, false, time_str));
            continue;
        }
        let mut h = DefaultHasher::new();
        bot.id.hash(&mut h);
        bot.name.hash(&mut h);
        bot_av.shape.hash(&mut h);
        bot_av.color.hash(&mut h);
        bot_av.expression.hash(&mut h);
        msg.id.hash(&mut h);
        std::mem::discriminant(&msg.sender).hash(&mut h);
        msg.text.hash(&mut h);
        msg.error.hash(&mut h);
        msg.at.hash(&mut h);
        s.dark().hash(&mut h);
        std::mem::discriminant(&t.lang).hash(&mut h);
        content_w.to_bits().hash(&mut h);
        s.mentions.targets(s.client.state()).version().hash(&mut h);
        let key = format!("bot-msg-{}", msg.id);
        items.push(memo(key, h.finish(), || {
            bot_chat_message(s, t, bot, &bot_av, msg, content_w)
        }));
    }

    let thread = col()
        .key(format!("bot-chat-scroll-{}", bot.id))
        .role("list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(22.0)
        .pt(14.0)
        .pb(10.0)
        .items_center()
        .scroll(ScrollSpec::stick_bottom())
        .scroll_anchor()
        .child(col().w_full().max_w(content_w).gap(15.0).children(items));

    let next_task = s.client.state().agents.next_task_for_bot(&bot.id);
    let status_row = next_task.map(|task| {
        let when = task
            .next_run_at
            .map(|ts| {
                texts::format_relative_next(
                    s,
                    t.lang,
                    ts,
                    now,
                    task.schedule.hour,
                    task.schedule.minute,
                )
            })
            .unwrap_or_else(|| texts::format_schedule(t.lang, &task.schedule));
        row()
            .key("bot-next-task-status")
            .w_full()
            .h(24.0)
            .px(4.0)
            .mb(6.0)
            .gap(6.0)
            .center_y()
            .child(icon(&icons::CLOCK, 12.0).color(t.text_3).a11y_hidden())
            .child(
                text(format!("{}:", texts::NEXT.get(t.lang)))
                    .font(sans(11.5, 400.0, 15.0, 0.0))
                    .color(t.text_3),
            )
            .child(
                text(format!("{when} · {}", task.name))
                    .font(sans(11.5, 500.0, 15.0, 0.0))
                    .color(t.text_2)
                    .truncate(),
            )
    });

    let bot_id_edit = bot.id.clone();
    let bot_id_send = bot.id.clone();
    let bot_id_submit = bot.id.clone();
    let draft = s.panel.bots.bot_composer(&bot.id);
    let can_send = !draft.text.trim().is_empty();
    let placeholder = texts::message_bot_placeholder(t.lang, &bot.name);

    let prompt = ui::input(t, draft, body_regular(), &placeholder, "")
        .key(BOT_COMPOSER_KEY)
        .placeholder(placeholder, t.text_3)
        .caret_color(t.board.accent_500)
        .wrap_anywhere()
        .w_full()
        .on_edit(move |s: &mut AppState| s.panel.bots.bot_composer_mut(&bot_id_edit))
        .on_submit(move |s: &mut AppState, tx: &mut Tx| {
            send_bot_message(s, &bot_id_submit, tx);
        });

    let composer_card = ui::composer_card(t)
        .key("bot-composer-card")
        .px(15.0)
        .pt(13.0)
        .pb(10.0)
        .gap(10.0)
        .child(auto_grow(prompt, 1, 10))
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(ui::composer_add(t, "bot-composer-add", "+"))
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(ui::composer_mic(
                            t,
                            "bot-composer-mic",
                            texts::VOICE.get(t.lang),
                        ))
                        .child(
                            ui::composer_send(
                                t,
                                "bot-composer-send",
                                texts::SEND.get(t.lang),
                                !can_send,
                            )
                            .on_press(
                                move |s: &mut AppState, tx: &mut Tx| {
                                    send_bot_message(s, &bot_id_send, tx);
                                },
                            ),
                        ),
                ),
        );

    let composer_wrap = col()
        .w_full()
        .px(20.0)
        .pt(6.0)
        .pb(16.0)
        .items_center()
        .child(
            col()
                .w_full()
                .max_w(content_w)
                .children(status_row)
                .child(composer_card),
        );

    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(thread)
        .child(composer_wrap)
}

fn bot_chat_message(
    s: &AppState,
    t: &Tokens,
    bot: &Agent,
    bot_av: &mh_protocol::settings::Avatar,
    msg: &AgentMessage,
    content_w: f32,
) -> El {
    match msg.sender {
        AgentMessageSender::Owner => el().w_full().items_end().child(
            row()
                .max_w(content_w * 0.86)
                .px(14.0)
                .py(10.0)
                .corners([16.0, 16.0, 4.0, 16.0])
                .fill(t.bubble)
                .child(mentions::render_owner_text(s, t, &msg.text)),
        ),
        AgentMessageSender::Agent | AgentMessageSender::Chief => {
            let time_str = texts::clock(s, msg.at);
            row()
                .w_full()
                .gap(9.0)
                .items_start()
                .child(el().pt(1.0).child(avatar::chief(bot_av, 24.0)))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            row()
                                .w_full()
                                .gap(6.0)
                                .center_y()
                                .child(
                                    text(bot.name.clone())
                                        .font(sans(12.5, 600.0, 17.0, -0.005))
                                        .color(t.text),
                                )
                                .child(spacer())
                                .child(
                                    text(time_str)
                                        .font(mono(10.5, 400.0, 14.0, -0.02))
                                        .color(t.text_3),
                                ),
                        )
                        .children((!msg.text.is_empty()).then(|| {
                            mentions::render_prose(
                                s,
                                t,
                                &msg.text,
                                false,
                                (content_w - 36.0).max(160.0),
                            )
                        }))
                        .children(msg.error.as_deref().filter(|e| !e.trim().is_empty()).map(
                            |err| {
                                text(err.to_owned())
                                    .role("alert")
                                    .font(sans(12.0, 400.0, 17.0, 0.0))
                                    .color(t.red)
                                    .wrap()
                            },
                        )),
                )
        }
    }
}

fn send_bot_message(s: &mut AppState, bot_id: &str, tx: &mut Tx) {
    let text = s.panel.bots.bot_composer(bot_id).text.trim().to_owned();
    if text.is_empty() {
        return;
    }
    s.panel.bots.bot_composers.remove(bot_id);
    s.client.send(Workspace::Agents(AgentCommand::SendMessage {
        agent: bot_id.to_owned(),
        text,
        attachments: Vec::new(),
    }));
    tx.focus(BOT_COMPOSER_KEY, false);
}

/* ---------- Bot Scheduled Tasks Tab ---------- */

fn bot_tasks_body(s: &AppState, t: &Tokens, bot: &Agent, now: i64) -> El {
    let tasks: Vec<&ScheduledTask> = s.client.state().agents.tasks_for_bot(&bot.id).collect();
    let bot_id_new = bot.id.clone();

    let head = row()
        .w_full()
        .pb(12.0)
        .gap(14.0)
        .items_start()
        .justify_between()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(texts::RECURRING_TASKS.get(t.lang))
                        .font(sans(15.0, 600.0, 20.0, -0.015))
                        .color(t.text),
                )
                .child(
                    text(texts::bot_tasks_sub(t.lang, &bot.name))
                        .font(sans(12.0, 400.0, 17.0, 0.0))
                        .color(t.text_3)
                        .wrap(),
                ),
        )
        .child(
            Button::new("bot-new-task", texts::NEW_TASK.get(t.lang))
                .kind(ButtonKind::Primary)
                .size(ButtonSize::Xs)
                .leading_icon(&icons::PLUS)
                .build(t)
                .on_press(move |s: &mut AppState| {
                    s.panel.bots.task_editor.open_new(TaskTarget::Bot {
                        bot_id: bot_id_new.clone(),
                    });
                }),
        );

    let list = if tasks.is_empty() {
        el().w_full().py(32.0).center().child(
            text(texts::NO_TASKS_YET.get(t.lang))
                .font(sans(12.5, 400.0, 18.0, 0.0))
                .color(t.text_3),
        )
    } else {
        col()
            .key("bot-tasks-list")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .children(
                tasks
                    .into_iter()
                    .enumerate()
                    .map(|(idx, task)| task_row(s, t, task, now, idx > 0, false)),
            )
    };

    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(24.0)
        .py(16.0)
        .child(head)
        .child(list)
}

pub fn task_row(
    s: &AppState,
    t: &Tokens,
    task: &ScheduledTask,
    now: i64,
    divider: bool,
    is_group: bool,
) -> El {
    let sched_str = texts::format_schedule(t.lang, &task.schedule);
    let last_run = task.runs.first();
    let (last_icon, last_color, last_text) = if !task.enabled {
        (
            &icons::CLOCK,
            t.text_3,
            texts::PAUSED_BY_YOU.get(t.lang).to_owned(),
        )
    } else if let Some(run) = last_run {
        let (ic, col, status) = match run.status {
            RunStatus::Done => (&icons::CHECK, t.green, texts::COMPLETED.get(t.lang)),
            RunStatus::Failed => (&icons::ERROR, t.red, texts::FAILED.get(t.lang)),
            RunStatus::Running => (&icons::CLOCK, t.amber, texts::RUNNING.get(t.lang)),
        };
        let dur = run
            .duration_ms
            .map(|ms| format!(" · {}", texts::format_duration_ms(ms)))
            .unwrap_or_default();
        let when = texts::clock(s, run.started_at);
        (ic, col, format!("{when} · {status}{dur}"))
    } else {
        (
            &icons::CLOCK,
            t.text_3,
            texts::NO_RUNS_YET.get(t.lang).to_owned(),
        )
    };

    let next_text = task.enabled.then(|| {
        task.next_run_at
            .map(|ts| {
                texts::format_relative_next(
                    s,
                    t.lang,
                    ts,
                    now,
                    task.schedule.hour,
                    task.schedule.minute,
                )
            })
            .unwrap_or_else(|| sched_str.clone())
    });

    let assignees_el = if is_group {
        if let TaskTarget::Group { assignees, .. } = &task.target {
            let state = s.client.state();
            let pre = format!("{}:", texts::ASSIGNED_TO.get(t.lang));
            let mut r = row()
                .gap(4.0)
                .center_y()
                .child(
                    icon(&icons::ARROW_RIGHT, 11.0)
                        .color(t.text_3)
                        .a11y_hidden(),
                )
                .child(text(pre).font(sans(11.5, 400.0, 15.0, 0.0)).color(t.text_3));
            if assignees.is_empty() {
                r = r.child(
                    text(texts::EVERYONE.get(t.lang))
                        .font(sans(11.5, 500.0, 15.0, 0.0))
                        .color(t.text_2),
                );
            } else {
                for (i, aid) in assignees.iter().take(3).enumerate() {
                    if let Some(bot) = state
                        .agents
                        .bots()
                        .find(|b| b.id == *aid || b.name.eq_ignore_ascii_case(aid))
                    {
                        r = r.child(
                            el().ml(if i > 0 { -4.0 } else { 0.0 })
                                .child(avatar::chief(&bot.bot_avatar(), 17.0)),
                        );
                    }
                }
            }
            Some(r)
        } else {
            None
        }
    } else {
        None
    };

    let mut meta = row().gap(7.0).center_y().mt(2.0);
    if let Some(a) = assignees_el {
        meta = meta.child(a).child(separator(t, 11.0, 0.55));
    }
    meta = meta.child(
        row()
            .gap(4.0)
            .center_y()
            .child(icon(last_icon, 11.0).color(last_color).a11y_hidden())
            .child(
                text(if is_group {
                    last_text
                } else {
                    format!("{}: {last_text}", texts::LAST.get(t.lang))
                })
                .font(sans(11.5, 400.0, 15.0, 0.0))
                .color(last_color),
            ),
    );
    if let Some(next_str) = next_text {
        meta = meta.child(separator(t, 11.0, 0.55)).child(
            row()
                .gap(4.0)
                .center_y()
                .child(
                    icon(&icons::ARROW_RIGHT, 11.0)
                        .color(t.text_2)
                        .a11y_hidden(),
                )
                .child(
                    text(if is_group {
                        next_str
                    } else {
                        format!("{}: {next_str}", texts::NEXT.get(t.lang))
                    })
                    .font(sans(11.5, 400.0, 15.0, 0.0))
                    .color(t.text_2),
                ),
        );
    }
    if last_run.and_then(|r| r.message_id.as_ref()).is_some() && !is_group {
        meta = meta.child(separator(t, 11.0, 0.55)).child(
            text(texts::OPEN_IN_CHAT.get(t.lang))
                .font(sans(11.5, 500.0, 15.0, 0.0))
                .color(t.blue)
                .cursor(Cursor::Pointer)
                .on_press(|s: &mut AppState| {
                    s.panel.bots.bot_tab = BotViewTab::Chat;
                }),
        );
    }

    let hist_id = task.id.clone();
    let run_id = task.id.clone();
    let toggle_id = task.id.clone();
    let enabled = task.enabled;

    let mut row_el = row()
        .key(format!("task-row-{}", task.id))
        .w_full()
        .py(13.0)
        .px(2.0)
        .gap(11.0)
        .items_start()
        .opacity(if enabled { 1.0 } else { 0.65 })
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut AppState| {
            s.panel.bots.task_history = Some(hist_id.clone());
        })
        .child(
            el().size(30.0, 30.0)
                .radius(9.0)
                .fill(t.chip)
                .center()
                .shrink()
                .child(icon(&icons::REPEAT, 15.0).color(t.text_2).a11y_hidden()),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(
                            text(task.name.clone())
                                .font(sans(13.0, 600.0, 17.0, -0.008))
                                .color(t.text),
                        )
                        .child(
                            row()
                                .gap(4.0)
                                .center_y()
                                .child(icon(&icons::CLOCK, 11.0).color(t.text_3).a11y_hidden())
                                .child(
                                    text(sched_str)
                                        .font(sans(11.5, 400.0, 15.0, 0.0))
                                        .color(t.text_2),
                                ),
                        ),
                )
                .child(
                    text(task.prompt.clone())
                        .font(sans(12.0, 400.0, 17.0, 0.0))
                        .color(t.text_3)
                        .wrap()
                        .max_lines(2),
                )
                .child(meta),
        )
        .child(
            row()
                .gap(8.0)
                .center_y()
                .shrink()
                .child(
                    row()
                        .key(format!("task-run-{}", task.id))
                        .role("button")
                        .label(texts::RUN_NOW.get(t.lang))
                        .h(25.0)
                        .px(8.0)
                        .gap(4.0)
                        .center_y()
                        .radius(7.0)
                        .fill(t.hover)
                        .hover_fill(t.selected)
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .press_on_return()
                        .child(icon(&icons::PLAY_FILL, 11.0).color(t.text_2).a11y_hidden())
                        .child(
                            text(texts::RUN_NOW.get(t.lang))
                                .font(sans(11.5, 500.0, 15.0, 0.0))
                                .color(t.text_2)
                                .a11y_hidden(),
                        )
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            s.client
                                .send(Workspace::Agents(AgentCommand::RunScheduledTaskNow {
                                    id: run_id.clone(),
                                }));
                            s.notify(texts::TASK_STARTED.get(s.lang()), tx);
                        }),
                )
                .child(
                    switch(
                        t,
                        format!("task-switch-{}", task.id),
                        task.name.clone(),
                        enabled,
                    )
                    .on_press(move |s: &mut AppState| {
                        s.client
                            .send(Workspace::Agents(AgentCommand::SetScheduledTaskEnabled {
                                id: toggle_id.clone(),
                                enabled: !enabled,
                            }));
                    }),
                ),
        );

    if divider {
        row_el = row_el
            .border_sides([1.0, 0.0, 0.0, 0.0], t.board.separator_border)
            .border_layout();
    }
    row_el
}

/* ---------- Bot Memory Tab ---------- */

fn bot_memory_body(s: &AppState, t: &Tokens, bot: &Agent, now: i64) -> El {
    let memories: &[BotMemory] = bot
        .bot
        .as_ref()
        .map(|c| c.memories.as_slice())
        .unwrap_or(&[]);
    let bot_id_add = bot.id.clone();
    let bot_id_key = bot.id.clone();

    let head = col()
        .w_full()
        .pb(12.0)
        .gap(3.0)
        .child(
            text(texts::bot_memory_title(t.lang, &bot.name))
                .font(sans(15.0, 600.0, 20.0, -0.015))
                .color(t.text),
        )
        .child(
            text(texts::bot_memory_sub(t.lang, &bot.name))
                .font(sans(12.0, 400.0, 17.0, 0.0))
                .color(t.text_3)
                .wrap(),
        );

    let add_row = row()
        .w_full()
        .pb(12.0)
        .gap(8.0)
        .center_y()
        .child(
            el().grow(1.0).min_w(0.0).child(
                text_field(
                    t,
                    "bot-mem-input",
                    &s.panel.bots.memory_input,
                    texts::MEM_PLACEHOLDER.get(t.lang),
                    texts::MEM_PLACEHOLDER.get(t.lang),
                    false,
                    |s: &mut AppState| &mut s.panel.bots.memory_input,
                )
                .on_submit(move |s: &mut AppState, _: &mut Tx| {
                    add_bot_memory(s, &bot_id_key);
                }),
            ),
        )
        .child(
            Button::new("bot-mem-add", texts::MEM_ADD.get(t.lang))
                .kind(ButtonKind::Primary)
                .size(ButtonSize::Small)
                .leading_icon(&icons::PLUS)
                .build(t)
                .on_press(move |s: &mut AppState| add_bot_memory(s, &bot_id_add)),
        );

    let list = if memories.is_empty() {
        el().w_full().grow(1.0).py(24.0).center().child(
            text(texts::NO_MEMORIES.get(t.lang))
                .font(sans(12.5, 400.0, 18.0, 0.0))
                .color(t.text_3),
        )
    } else {
        col()
            .key("bot-mem-list")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .children(memories.iter().enumerate().map(|(idx, item)| {
                let is_editing = s
                    .panel
                    .bots
                    .editing_memory
                    .as_ref()
                    .is_some_and(|(eid, _)| eid == &item.id);
                let src_text = match item.source {
                    MemorySource::Bot => texts::saved_by(t.lang, &bot.name),
                    MemorySource::Owner => texts::ADDED_BY_YOU.get(t.lang).to_owned(),
                };
                let date_str = texts::day_stamp(s, t.lang, item.updated_at, now);
                let edit_id = item.id.clone();
                let edit_text = item.text.clone();
                let del_bot_id = bot.id.clone();
                let del_mem_id = item.id.clone();
                let save_bot_id = bot.id.clone();
                let save_mem_id = item.id.clone();

                let main_col = if is_editing {
                    let edit_val = &s.panel.bots.editing_memory.as_ref().unwrap().1;
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(6.0)
                        .center_y()
                        .child(el().grow(1.0).min_w(0.0).child(text_field(
                            t,
                            "bot-mem-edit-active",
                            edit_val,
                            texts::TAB_MEMORY.get(t.lang),
                            "",
                            false,
                            |s: &mut AppState| &mut s.panel.bots.editing_memory.as_mut().unwrap().1,
                        )))
                        .child(
                            Button::new(
                                format!("bot-mem-save-{}", item.id),
                                texts::SAVE_CHANGES.get(t.lang),
                            )
                            .kind(ButtonKind::Primary)
                            .size(ButtonSize::Xs)
                            .build(t)
                            .on_press(move |s: &mut AppState| {
                                if let Some((_, ed)) = s.panel.bots.editing_memory.take() {
                                    let trimmed = ed.text.trim().to_owned();
                                    if !trimmed.is_empty() {
                                        s.client.send(Workspace::Agents(
                                            AgentCommand::UpsertBotMemory {
                                                bot: save_bot_id.clone(),
                                                id: Some(save_mem_id.clone()),
                                                text: trimmed,
                                                source: None,
                                            },
                                        ));
                                    }
                                }
                            }),
                        )
                } else {
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            text(item.text.clone())
                                .font(sans(12.5, 400.0, 18.0, 0.0))
                                .color(t.text)
                                .wrap(),
                        )
                        .child(
                            row()
                                .gap(5.0)
                                .center_y()
                                .child(text(src_text).font(sans(11.0, 400.0, 15.0, 0.0)).color(
                                    if item.source == MemorySource::Bot {
                                        t.text_2
                                    } else {
                                        t.text_3
                                    },
                                ))
                                .child(separator(t, 11.0, 0.6))
                                .child(
                                    text(date_str)
                                        .font(sans(11.0, 400.0, 15.0, 0.0))
                                        .color(t.text_3),
                                ),
                        )
                };

                let mut r = row()
                    .key(format!("bot-mem-row-{}", item.id))
                    .w_full()
                    .py(12.0)
                    .px(2.0)
                    .gap(10.0)
                    .items_start()
                    .child(
                        el().size(5.0, 5.0)
                            .mt(7.0)
                            .radius(2.5)
                            .fill(t.text_3)
                            .shrink()
                            .a11y_hidden(),
                    )
                    .child(main_col)
                    .child(
                        row()
                            .gap(2.0)
                            .shrink()
                            .child(
                                el().key(format!("bot-mem-edit-btn-{}", item.id))
                                    .role("button")
                                    .label(texts::EDIT.get(t.lang))
                                    .size(24.0, 24.0)
                                    .radius(6.0)
                                    .center()
                                    .hover_fill(t.hover)
                                    .cursor(Cursor::Pointer)
                                    .child(icon(&icons::EDIT, 13.0).color(t.text_3).a11y_hidden())
                                    .on_press(move |s: &mut AppState| {
                                        s.panel.bots.editing_memory = Some((
                                            edit_id.clone(),
                                            TextEdit::new(edit_text.clone()),
                                        ));
                                    }),
                            )
                            .child(
                                el().key(format!("bot-mem-del-btn-{}", item.id))
                                    .role("button")
                                    .label(texts::DELETE.get(t.lang))
                                    .size(24.0, 24.0)
                                    .radius(6.0)
                                    .center()
                                    .hover_fill(t.hover)
                                    .cursor(Cursor::Pointer)
                                    .child(icon(&icons::DELETE, 13.0).color(t.text_3).a11y_hidden())
                                    .on_press(move |s: &mut AppState| {
                                        s.client.send(Workspace::Agents(
                                            AgentCommand::RemoveBotMemory {
                                                bot: del_bot_id.clone(),
                                                id: del_mem_id.clone(),
                                            },
                                        ));
                                    }),
                            ),
                    );
                if idx > 0 {
                    r = r
                        .border_sides([1.0, 0.0, 0.0, 0.0], t.board.separator_border)
                        .border_layout();
                }
                r
            }))
    };

    let footer = row()
        .w_full()
        .pt(10.0)
        .gap(10.0)
        .center_y()
        .justify_between()
        .border_sides([1.0, 0.0, 0.0, 0.0], t.board.separator_border)
        .border_layout()
        .child(
            text(texts::mem_foot(t.lang, &bot.folder))
                .font(sans(11.5, 400.0, 16.0, 0.0))
                .color(t.text_3)
                .truncate(),
        )
        .child(
            row()
                .key("bot-mem-open-wiki")
                .role("button")
                .label(texts::open_folder_wiki(t.lang, &bot.folder))
                .gap(5.0)
                .center_y()
                .cursor(Cursor::Pointer)
                .child(icon(&icons::ARROW_RIGHT, 11.0).color(t.blue).a11y_hidden())
                .child(
                    text(texts::open_folder_wiki(t.lang, &bot.folder))
                        .font(sans(11.5, 500.0, 16.0, 0.0))
                        .color(t.blue),
                )
                .on_press(|s: &mut AppState| {
                    settings::open(s, SettingsSection::Projects);
                }),
        );

    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(24.0)
        .py(16.0)
        .child(head)
        .child(add_row)
        .child(list)
        .child(footer)
}

fn add_bot_memory(s: &mut AppState, bot_id: &str) {
    let text = s.panel.bots.memory_input.text.trim().to_owned();
    if text.is_empty() {
        return;
    }
    s.panel.bots.memory_input = TextEdit::default();
    s.client
        .send(Workspace::Agents(AgentCommand::UpsertBotMemory {
            bot: bot_id.to_owned(),
            id: None,
            text,
            source: Some(MemorySource::Owner),
        }));
}

/* ============================================================
BOT GROUP JOINED PANE
============================================================ */

fn joined_group_pane(s: &AppState, cx: &mut Cx<AppState>, group: &Group) -> El {
    let t = s.tokens();
    let rail_w = joined_rail_width(cx.window_width());
    let joined_w = (cx.window_width() * 0.66 - 12.0 - rail_w).max(280.0);
    let content_w = (joined_w - 48.0).clamp(240.0, 560.0);
    let now = s.now_ms(cx);
    let state = s.client.state();

    let tasks_count = state
        .agents
        .tasks_for_group(&group.id)
        .filter(|task| task.enabled)
        .count();
    let active_tab = s.panel.bots.group_tab;

    let tabs = row()
        .key("bot-group-tabs")
        .role("tablist")
        .w_full()
        .h(35.0)
        .px(24.0)
        .gap(20.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.board.separator_border)
        .border_layout()
        .child(
            tab_bar_item(
                &t,
                "bot-group-tab-chat",
                texts::TAB_CHAT.get(t.lang),
                None,
                active_tab == BotGroupViewTab::Chat,
            )
            .on_press(|s: &mut AppState| s.panel.bots.group_tab = BotGroupViewTab::Chat),
        )
        .child(
            tab_bar_item(
                &t,
                "bot-group-tab-scheduled",
                texts::TAB_SCHEDULED.get(t.lang),
                Some(tasks_count),
                active_tab == BotGroupViewTab::Scheduled,
            )
            .on_press(|s: &mut AppState| s.panel.bots.group_tab = BotGroupViewTab::Scheduled),
        )
        .child(
            tab_bar_item(
                &t,
                "bot-group-tab-rules",
                texts::TAB_RULES.get(t.lang),
                None,
                active_tab == BotGroupViewTab::Rules,
            )
            .on_press(|s: &mut AppState| s.panel.bots.group_tab = BotGroupViewTab::Rules),
        );

    let members = group_members_strip(s, &t, group);
    let body = match active_tab {
        BotGroupViewTab::Chat => group_chat_body(s, &t, group, content_w, now),
        BotGroupViewTab::Scheduled => group_tasks_body(s, &t, group, now),
        BotGroupViewTab::Rules => group_rules_body(s, &t, group),
    };

    joined_shell(&t, "bot-group-joined-pane", group.name.clone())
        .child(group_header(s, &t, group))
        .child(tabs)
        .child(members)
        .child(body)
}

fn group_header(s: &AppState, t: &Tokens, group: &Group) -> El {
    let notif_on = group.notifications;
    let notif_group = group.clone();
    let edit_group = group.clone();
    let pin_id = group.id.clone();
    let pinned = group.pinned;
    let del_id = group.id.clone();

    let bell_btn = el()
        .key("bot-group-head-notifications")
        .role("button")
        .label(texts::NOTIFICATIONS.get(t.lang))
        .checked(notif_on)
        .size(29.0, 29.0)
        .radius(8.0)
        .center()
        .fill(if notif_on {
            t.hover
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .child(
            icon(&icons::BELL_LINE, 15.0)
                .color(if notif_on { t.text_2 } else { t.text_3 })
                .a11y_hidden(),
        )
        .on_press(move |s: &mut AppState| {
            s.client.send(Workspace::Agents(AgentCommand::UpsertGroup {
                id: Some(notif_group.id.clone()),
                name: notif_group.name.clone(),
                members: notif_group.members.clone(),
                chief: notif_group.chief.clone(),
                rules: Some(notif_group.rules.clone()),
                project: notif_group.project.clone(),
                is_bot_group: true,
                notifications: Some(!notif_on),
            }));
        });

    let more_trigger = el()
        .key("bot-group-head-more")
        .role("button")
        .label(texts::MORE_OPTIONS.get(t.lang))
        .size(29.0, 29.0)
        .radius(8.0)
        .center()
        .hover_fill(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .child(icon(&icons::MORE, 15.0).color(t.text_3).a11y_hidden())
        .on_press(|s: &mut AppState| {
            s.panel.bots.header_more_open = !s.panel.bots.header_more_open;
        });

    let more_btn = if s.panel.bots.header_more_open {
        let popup = menu(t, "bot-group-more-menu", texts::MORE_OPTIONS.get(t.lang))
            .w(184.0)
            .child(
                MenuItem::new(
                    "bot-group-more-pin",
                    if pinned {
                        texts::UNPIN.get(t.lang)
                    } else {
                        texts::PIN.get(t.lang)
                    },
                )
                .leading(
                    icon(
                        if pinned {
                            &icons::PIN_FILL
                        } else {
                            &icons::PIN
                        },
                        14.0,
                    )
                    .color(t.text_2)
                    .a11y_hidden(),
                )
                .build(t)
                .on_press(move |s: &mut AppState| {
                    s.panel.bots.header_more_open = false;
                    s.client
                        .send(Workspace::Agents(AgentCommand::SetGroupPinned {
                            id: pin_id.clone(),
                            pinned: !pinned,
                        }));
                }),
            )
            .child(
                MenuItem::new("bot-group-more-edit", texts::EDIT_BOT_GROUP.get(t.lang))
                    .leading(icon(&icons::EDIT, 14.0).color(t.text_2).a11y_hidden())
                    .build(t)
                    .on_press(move |s: &mut AppState| {
                        s.panel.bots.header_more_open = false;
                        s.panel.bots.group_editor.open_edit(&edit_group);
                    }),
            )
            .child(menu_divider(t))
            .child(
                MenuItem::new("bot-group-more-delete", texts::DELETE_GROUP.get(t.lang))
                    .leading(icon(&icons::DELETE, 14.0).color(t.red).a11y_hidden())
                    .build(t)
                    .on_press(move |s: &mut AppState| {
                        s.panel.bots.header_more_open = false;
                        s.panel.bots.close_joined();
                        s.client.send(Workspace::Agents(AgentCommand::RemoveGroup {
                            id: del_id.clone(),
                        }));
                    }),
            );
        let anchored = ui::attach(
            ui::dismissable(popup, "bot-group-head-more", |s: &mut AppState, _| {
                s.panel.bots.header_more_open = false;
            }),
            "bot-group-head-more",
            Side::Bottom,
            Align::End,
            ui::MENU_GAP,
        );
        more_trigger.portal(ui::POPOVERS, anchored)
    } else {
        more_trigger
    };

    row()
        .h(58.0)
        .pl(14.0)
        .pr(16.0)
        .gap(10.0)
        .center_y()
        .justify_between()
        .child(
            row()
                .gap(9.0)
                .center_y()
                .min_w(0.0)
                .child(
                    el().key("bot-group-head-back")
                        .role("button")
                        .label(texts::BACK_TO_BOTS.get(t.lang))
                        .size(28.0, 28.0)
                        .radius(8.0)
                        .center()
                        .hover_fill(t.hover)
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .press_on_return()
                        .child(icon(&icons::BACK, 15.0).color(t.text_3).a11y_hidden())
                        .on_press(|s: &mut AppState| s.panel.bots.close_joined()),
                )
                .child(group_avatar_stack(s, group, 21.0))
                .child(
                    col()
                        .min_w(0.0)
                        .gap(1.0)
                        .child(
                            row()
                                .gap(6.0)
                                .center_y()
                                .child(
                                    text(group.name.clone())
                                        .font(sans(14.0, 600.0, 18.0, -0.012))
                                        .color(t.text),
                                )
                                .children(
                                    group
                                        .project
                                        .as_deref()
                                        .map(|p| folder(t, &format!("#{p}"), 10.0)),
                                ),
                        )
                        .child(
                            text(format!(
                                "{} · {}",
                                texts::bots_count(t.lang, group.members.len()),
                                texts::BOT_GROUP.get(t.lang)
                            ))
                            .font(sans(11.5, 400.0, 15.0, 0.0))
                            .color(t.text_3),
                        ),
                ),
        )
        .child(row().gap(6.0).center_y().child(bell_btn).child(more_btn))
}

fn group_members_strip(s: &AppState, t: &Tokens, group: &Group) -> El {
    let state = s.client.state();
    let chips = group.members.iter().filter_map(|mid| {
        let bot = state
            .agents
            .bots()
            .find(|b| b.id == *mid || b.name.eq_ignore_ascii_case(mid))?;
        let role = bot.bot.as_ref().map(|c| c.role.as_str()).unwrap_or("");
        let working = matches!(bot.status, Status::Planning | Status::Running);
        let dot_color = if bot.is_bot_paused() {
            t.text_3
        } else if working {
            t.amber
        } else {
            t.green
        };
        let open_id = bot.id.clone();
        Some(
            row()
                .key(format!("group-member-chip-{}", bot.id))
                .h(24.0)
                .pl(4.0)
                .pr(8.0)
                .gap(5.0)
                .center_y()
                .radius(8.0)
                .fill(t.chip)
                .hover_fill(t.hover)
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut AppState| s.panel.bots.open_bot(open_id.clone()))
                .child(avatar::chief(&bot.bot_avatar(), 18.0))
                .child(
                    text(bot.name.clone())
                        .font(sans(11.5, 500.0, 15.0, 0.0))
                        .color(t.text_2),
                )
                .children((!role.is_empty()).then(|| {
                    text(role)
                        .font(sans(11.5, 400.0, 15.0, 0.0))
                        .color(t.text_3)
                }))
                .child(
                    el().size(6.0, 6.0)
                        .radius(3.0)
                        .fill(dot_color)
                        .a11y_hidden(),
                ),
        )
    });
    row()
        .w_full()
        .px(24.0)
        .pt(10.0)
        .gap(6.0)
        .center_y()
        .children(chips)
}

fn group_chat_body(s: &AppState, t: &Tokens, group: &Group, content_w: f32, now: i64) -> El {
    let state = s.client.state();
    let member_bots: Vec<&Agent> = group
        .members
        .iter()
        .filter_map(|mid| {
            state
                .agents
                .bots()
                .find(|b| b.id == *mid || b.name.eq_ignore_ascii_case(mid))
        })
        .collect();
    let working_names: Vec<String> = member_bots
        .iter()
        .filter(|b| matches!(b.status, Status::Planning | Status::Running))
        .map(|b| b.name.clone())
        .collect();

    let mut items: Vec<El> = Vec::new();
    if let Some(first) = group.messages.first() {
        items.push(
            el().w_full().py(4.0).center().child(
                text(texts::day_stamp(s, t.lang, first.at, now))
                    .font(mono(11.0, 400.0, 15.0, -0.02))
                    .color(t.text_3),
            ),
        );
    }
    for msg in &group.messages {
        if let Some(notice) = &msg.scheduled_run {
            let time_str = texts::clock(s, notice.at);
            items.push(run_notice_pill(t, notice, true, time_str));
            continue;
        }
        let mut h = DefaultHasher::new();
        group.id.hash(&mut h);
        group.chief.hash(&mut h);
        msg.id.hash(&mut h);
        std::mem::discriminant(&msg.sender).hash(&mut h);
        msg.text.hash(&mut h);
        msg.error.hash(&mut h);
        msg.at.hash(&mut h);
        s.dark().hash(&mut h);
        std::mem::discriminant(&t.lang).hash(&mut h);
        content_w.to_bits().hash(&mut h);
        s.mentions.targets(state).version().hash(&mut h);
        let key = format!("bot-group-msg-{}", msg.id);
        items.push(memo(key, h.finish(), || {
            group_chat_message(s, t, group, msg, content_w)
        }));
    }

    let thread = col()
        .key(format!("bot-group-scroll-{}", group.id))
        .role("list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(22.0)
        .pt(10.0)
        .pb(10.0)
        .items_center()
        .scroll(ScrollSpec::stick_bottom())
        .scroll_anchor()
        .child(col().w_full().max_w(content_w).gap(15.0).children(items));

    let draft = s.panel.bots.group_composer(&group.id);
    let mention_at_cursor = has_trigger_at_cursor(draft);
    let mention_visible = s.panel.bots.group_mention_open || mention_at_cursor;

    let mention_popover = (mention_visible && !member_bots.is_empty()).then(|| {
        let gid = group.id.clone();
        let active_idx = s.panel.bots.group_mention_index.min(member_bots.len() - 1);
        let rows = member_bots.iter().enumerate().map(|(idx, bot)| {
            let role = bot.bot.as_ref().map(|c| c.role.as_str()).unwrap_or("");
            let provider_id = ui::canonical_provider_id(&bot.provider);
            let gid_click = gid.clone();
            let bname = bot.name.clone();
            row()
                .key(format!("bot-mention-{}", bot.id))
                .role("option")
                .w_full()
                .px(8.0)
                .py(6.0)
                .gap(8.0)
                .center_y()
                .radius(9.0)
                .fill(if idx == active_idx {
                    t.selected
                } else {
                    Color::TRANSPARENT
                })
                .hover_fill(t.hover)
                .cursor(Cursor::Pointer)
                .child(avatar::chief(&bot.bot_avatar(), 22.0))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(
                            text(bot.name.clone())
                                .font(sans(12.5, 600.0, 16.0, -0.005))
                                .color(t.text),
                        )
                        .child(
                            text(format!("{role} · #{}", bot.folder))
                                .font(sans(11.0, 400.0, 14.0, 0.0))
                                .color(t.text_3)
                                .truncate(),
                        ),
                )
                .child(ui::provider_icon(t, provider_id, 13.0))
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    insert_group_mention(s, &gid_click, &bname);
                    tx.focus(GROUP_COMPOSER_KEY, false);
                })
        });
        ui::shadowed(
            col()
                .key("bot-group-mention-popover")
                .role("listbox")
                .label(texts::MENTION_BOT.get(t.lang))
                .w(320.0)
                .padding(6.0)
                .gap(1.0)
                .radius(15.0)
                .fill(t.board.background_primary_default)
                .border(1.0, t.board.border_button_default)
                .child(
                    row()
                        .w_full()
                        .px(8.0)
                        .py(5.0)
                        .center_y()
                        .justify_between()
                        .child(
                            text(texts::MENTION_BOT.get(t.lang))
                                .font(sans(10.5, 500.0, 14.0, 0.0))
                                .color(t.text_3),
                        )
                        .child(
                            el().px(5.0).py(1.0).radius(4.0).fill(t.chip).child(
                                text(texts::MENTION_ENTER.get(t.lang))
                                    .font(mono(10.0, 400.0, 13.0, -0.02))
                                    .color(t.text_3),
                            ),
                        ),
                )
                .children(rows),
            &t.board.shadow_dropdown,
        )
    });

    let working_row = (!working_names.is_empty()).then(|| {
        row()
            .key("bot-group-working-status")
            .w_full()
            .h(24.0)
            .px(4.0)
            .mb(6.0)
            .gap(6.0)
            .center_y()
            .child(icon(&icons::SPARKLE, 12.0).color(t.text_2).a11y_hidden())
            .child(
                text(texts::replying_status(t.lang, &working_names))
                    .font(sans(11.5, 400.0, 15.0, 0.0))
                    .color(t.text_2),
            )
    });

    let gid_edit = group.id.clone();
    let gid_send = group.id.clone();
    let gid_submit = group.id.clone();
    let first_mention_name = if mention_visible && !member_bots.is_empty() {
        let idx = s.panel.bots.group_mention_index.min(member_bots.len() - 1);
        Some(member_bots[idx].name.clone())
    } else {
        None
    };
    let can_send = !draft.text.trim().is_empty();
    let placeholder = texts::message_group_placeholder(t.lang, &group.name);

    let prompt = ui::input(t, draft, body_regular(), &placeholder, "")
        .key(GROUP_COMPOSER_KEY)
        .placeholder(placeholder, t.text_3)
        .caret_color(t.board.accent_500)
        .wrap_anywhere()
        .w_full()
        .on_edit(move |s: &mut AppState| s.panel.bots.group_composer_mut(&gid_edit))
        .on_escape(|s: &mut AppState, _| {
            if s.panel.bots.group_mention_open {
                s.panel.bots.group_mention_open = false;
            }
        })
        .on_submit(move |s: &mut AppState, tx: &mut Tx| {
            if let Some(name) = first_mention_name.as_deref() {
                insert_group_mention(s, &gid_submit, name);
                tx.focus(GROUP_COMPOSER_KEY, false);
            } else {
                send_group_message(s, &gid_submit, tx);
            }
        });

    let composer_card = ui::composer_card(t)
        .key("bot-group-composer-card")
        .px(15.0)
        .pt(13.0)
        .pb(10.0)
        .gap(10.0)
        .child(auto_grow(prompt, 1, 10))
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(ui::composer_add(t, "bot-group-composer-add", "+"))
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(ui::composer_mic(
                            t,
                            "bot-group-composer-mic",
                            texts::VOICE.get(t.lang),
                        ))
                        .child(
                            ui::composer_send(
                                t,
                                "bot-group-composer-send",
                                texts::SEND.get(t.lang),
                                !can_send,
                            )
                            .on_press(
                                move |s: &mut AppState, tx: &mut Tx| {
                                    send_group_message(s, &gid_send, tx);
                                },
                            ),
                        ),
                ),
        );

    let composer_wrap = col()
        .w_full()
        .px(20.0)
        .pt(6.0)
        .pb(16.0)
        .items_center()
        .child(
            col()
                .w_full()
                .max_w(content_w)
                .gap(8.0)
                .children(mention_popover)
                .children(working_row)
                .child(composer_card),
        );

    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(thread)
        .child(composer_wrap)
}

fn group_chat_message(
    s: &AppState,
    t: &Tokens,
    group: &Group,
    msg: &GroupMessage,
    content_w: f32,
) -> El {
    match &msg.sender {
        GroupSender::Owner => el().w_full().items_end().child(
            row()
                .max_w(content_w * 0.86)
                .px(14.0)
                .py(10.0)
                .corners([16.0, 16.0, 4.0, 16.0])
                .fill(t.bubble)
                .child(mentions::render_owner_text(s, t, &msg.text)),
        ),
        GroupSender::Chief => {
            let time_str = texts::clock(s, msg.at);
            row()
                .w_full()
                .gap(9.0)
                .items_start()
                .child(avatar::chief(&s.client.state().settings.chief.avatar, 24.0))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            row()
                                .w_full()
                                .gap(6.0)
                                .center_y()
                                .child(
                                    text(s.client.state().settings.chief.name.clone())
                                        .font(sans(12.5, 600.0, 17.0, -0.005))
                                        .color(t.text),
                                )
                                .child(spacer())
                                .child(
                                    text(time_str)
                                        .font(mono(10.5, 400.0, 14.0, -0.02))
                                        .color(t.text_3),
                                ),
                        )
                        .children((!msg.text.is_empty()).then(|| {
                            mentions::render_prose(
                                s,
                                t,
                                &msg.text,
                                false,
                                (content_w - 36.0).max(160.0),
                            )
                        }))
                        .children(msg.error.as_deref().filter(|e| !e.trim().is_empty()).map(
                            |err| {
                                text(err.to_owned())
                                    .role("alert")
                                    .font(sans(12.0, 400.0, 17.0, 0.0))
                                    .color(t.red)
                                    .wrap()
                            },
                        )),
                )
        }
        GroupSender::Agent {
            id,
            name,
            avatar: av,
            ..
        } => {
            let is_sup = group
                .chief
                .as_deref()
                .is_some_and(|c| c == id || c.eq_ignore_ascii_case(name));
            let resolved_av = s
                .client
                .state()
                .agents
                .bots()
                .find(|b| b.id == *id)
                .map(Agent::bot_avatar)
                .unwrap_or_else(|| mh_protocol::settings::Avatar {
                    expression: "neutral".into(),
                    shape: av.shape.clone(),
                    color: av.color.clone(),
                });
            let time_str = texts::clock(s, msg.at);
            row()
                .w_full()
                .gap(9.0)
                .items_start()
                .child(el().pt(1.0).child(avatar::chief(&resolved_av, 24.0)))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            row()
                                .w_full()
                                .gap(6.0)
                                .center_y()
                                .child(
                                    text(name.clone())
                                        .font(sans(12.5, 600.0, 17.0, -0.005))
                                        .color(t.text),
                                )
                                .children(is_sup.then(|| {
                                    el().h(17.0)
                                        .px(5.0)
                                        .radius(5.0)
                                        .fill(t.chip)
                                        .center()
                                        .child(
                                            text(texts::SUPERVISES.get(t.lang))
                                                .font(sans(10.0, 500.0, 13.0, 0.0))
                                                .color(t.blue),
                                        )
                                }))
                                .child(spacer())
                                .child(
                                    text(time_str)
                                        .font(mono(10.5, 400.0, 14.0, -0.02))
                                        .color(t.text_3),
                                ),
                        )
                        .children((!msg.text.is_empty()).then(|| {
                            mentions::render_prose(
                                s,
                                t,
                                &msg.text,
                                false,
                                (content_w - 36.0).max(160.0),
                            )
                        }))
                        .children(msg.error.as_deref().filter(|e| !e.trim().is_empty()).map(
                            |err| {
                                text(err.to_owned())
                                    .role("alert")
                                    .font(sans(12.0, 400.0, 17.0, 0.0))
                                    .color(t.red)
                                    .wrap()
                            },
                        )),
                )
        }
    }
}

fn has_trigger_at_cursor(draft: &TextEdit) -> bool {
    let Some(before) = draft.text.get(..draft.focus) else {
        return false;
    };
    let Some(prefix) = before.strip_suffix('@') else {
        return false;
    };
    prefix
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_alphanumeric() && !matches!(c, '_' | '-' | '.'))
}

fn insert_group_mention(s: &mut AppState, group_id: &str, name: &str) {
    let ed = s.panel.bots.group_composer_mut(group_id);
    let cursor = ed.focus.min(ed.text.len());
    let start = if ed
        .text
        .get(..cursor)
        .is_some_and(|before| before.ends_with('@'))
    {
        cursor - 1
    } else {
        cursor
    };
    let mut insert = String::new();
    if start > 0
        && ed
            .text
            .get(..start)
            .and_then(|s| s.chars().next_back())
            .is_some_and(|c| !c.is_whitespace())
    {
        insert.push(' ');
    }
    insert.push('@');
    insert.push_str(name);
    insert.push(' ');
    ed.text.replace_range(start..cursor, &insert);
    let next_pos = start + insert.len();
    ed.anchor = next_pos;
    ed.focus = next_pos;
    s.panel.bots.group_mention_open = false;
}

fn send_group_message(s: &mut AppState, group_id: &str, tx: &mut Tx) {
    let text = s.panel.bots.group_composer(group_id).text.trim().to_owned();
    if text.is_empty() {
        return;
    }
    s.panel.bots.group_composers.remove(group_id);
    s.panel.bots.group_mention_open = false;
    s.client
        .send(Workspace::Agents(AgentCommand::SendGroupMessage {
            group: group_id.to_owned(),
            text,
            attachments: Vec::new(),
        }));
    tx.focus(GROUP_COMPOSER_KEY, false);
}

/* ---------- Bot Group Scheduled Tab ---------- */

fn group_tasks_body(s: &AppState, t: &Tokens, group: &Group, now: i64) -> El {
    let tasks: Vec<&ScheduledTask> = s.client.state().agents.tasks_for_group(&group.id).collect();
    let gid_new = group.id.clone();

    let head = row()
        .w_full()
        .pb(12.0)
        .gap(14.0)
        .items_start()
        .justify_between()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(texts::GROUP_TASKS_HEAD.get(t.lang))
                        .font(sans(15.0, 600.0, 20.0, -0.015))
                        .color(t.text),
                )
                .child(
                    text(texts::GROUP_TASKS_SUB.get(t.lang))
                        .font(sans(12.0, 400.0, 17.0, 0.0))
                        .color(t.text_3)
                        .wrap(),
                ),
        )
        .child(
            Button::new("bot-group-new-task", texts::NEW_TASK.get(t.lang))
                .kind(ButtonKind::Primary)
                .size(ButtonSize::Xs)
                .leading_icon(&icons::PLUS)
                .build(t)
                .on_press(move |s: &mut AppState| {
                    s.panel.bots.task_editor.open_new(TaskTarget::Group {
                        group_id: gid_new.clone(),
                        assignees: Vec::new(),
                    });
                }),
        );

    let list = if tasks.is_empty() {
        el().w_full().py(32.0).center().child(
            text(texts::NO_TASKS_YET.get(t.lang))
                .font(sans(12.5, 400.0, 18.0, 0.0))
                .color(t.text_3),
        )
    } else {
        col()
            .key("bot-group-tasks-list")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .children(
                tasks
                    .into_iter()
                    .enumerate()
                    .map(|(idx, task)| task_row(s, t, task, now, idx > 0, true)),
            )
    };

    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(24.0)
        .py(12.0)
        .child(head)
        .child(list)
}

/* ---------- Bot Group Rules Tab ---------- */

fn group_rules_body(s: &AppState, t: &Tokens, group: &Group) -> El {
    let draft = s
        .panel
        .bots
        .group_rules_draft
        .as_ref()
        .filter(|(gid, _)| gid == &group.id)
        .map(|(_, ed)| ed.clone())
        .unwrap_or_else(|| TextEdit::new(group.rules.clone()));
    let gid_edit = group.id.clone();
    let initial_rules = group.rules.clone();
    let save_group = group.clone();

    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(24.0)
        .py(14.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(
                    text(texts::GROUP_RULES.get(t.lang))
                        .font(sans(15.0, 600.0, 20.0, -0.015))
                        .color(t.text),
                )
                .child(
                    Button::new("bot-group-rules-save", texts::SAVE_CHANGES.get(t.lang))
                        .kind(ButtonKind::Primary)
                        .size(ButtonSize::Xs)
                        .build(t)
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            let rules = s
                                .panel
                                .bots
                                .group_rules_draft
                                .as_ref()
                                .filter(|(gid, _)| gid == &save_group.id)
                                .map(|(_, ed)| ed.text.trim().to_owned())
                                .unwrap_or_else(|| save_group.rules.clone());
                            s.panel.bots.group_rules_draft = None;
                            s.client.send(Workspace::Agents(AgentCommand::UpsertGroup {
                                id: Some(save_group.id.clone()),
                                name: save_group.name.clone(),
                                members: save_group.members.clone(),
                                chief: save_group.chief.clone(),
                                rules: Some(rules),
                                project: save_group.project.clone(),
                                is_bot_group: true,
                                notifications: Some(save_group.notifications),
                            }));
                            s.notify(texts::RULES_SAVED.get(s.lang()), tx);
                        }),
                ),
        )
        .child(text_area(
            t,
            "bot-group-rules-area",
            &draft,
            texts::GROUP_RULES.get(t.lang),
            body_regular(),
            160.0,
            move |s: &mut AppState| {
                let needs_init = !s
                    .panel
                    .bots
                    .group_rules_draft
                    .as_ref()
                    .is_some_and(|(gid, _)| gid == &gid_edit);
                if needs_init {
                    s.panel.bots.group_rules_draft =
                        Some((gid_edit.clone(), TextEdit::new(initial_rules.clone())));
                }
                &mut s.panel.bots.group_rules_draft.as_mut().unwrap().1
            },
        ))
        .child(
            text(texts::SUPERVISOR_HELP.get(t.lang))
                .font(sans(12.0, 400.0, 17.0, 0.0))
                .color(t.text_3),
        )
}
