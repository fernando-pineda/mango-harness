use mh_protocol::Command as Workspace;
use mh_protocol::agents::{Agent, Command as AgentCommand, Group, Status};
use rune::{
    Color, Cursor, Cx, El, Path, ScrollSpec, Shape, canvas, col, el, icon, row, spacer, text,
};

use super::{
    JoinedSelection, PanelTab, open_edit_bot_modal, open_new_bot_modal, open_new_group_modal, texts,
};
use crate::app::AppState;
use crate::avatar;
use crate::panel::list::{folder, joined_rail_width, separator};
use crate::theme::Tokens;
use crate::ui::{
    self, Button, ButtonKind, ButtonSize, ContextEntry, context_menu, icons, mono, sans,
};

const BRIDGE_R: f32 = 14.0;

pub fn segmented_switch(s: &AppState, t: &Tokens, is_joined: bool) -> El {
    let state = &s.client.state().agents;
    let bots_count = state.bots().count();
    let deployed_count = state
        .agents
        .iter()
        .filter(|a| {
            a.is_active_in_panel()
                && a.parent.is_none()
                && !a.is_bot()
                && !state.belongs_to_group(a)
        })
        .count()
        + state.deployed_groups().count();
    let active_tab = s.panel.bots.tab;

    let make_tab = |tab: PanelTab, key: &str, label: &str, count: usize| {
        let active = active_tab == tab;
        row()
            .key(key)
            .role("tab")
            .label(format!("{label} {count}"))
            .checked(active)
            .grow(1.0)
            .min_w(0.0)
            .h(28.0)
            .px(8.0)
            .gap(6.0)
            .center()
            .radius(8.0)
            .fill(if active { t.sheet } else { Color::TRANSPARENT })
            .border(
                if active { 1.0 } else { 0.0 },
                if active { t.line } else { Color::TRANSPARENT },
            )
            .cursor(Cursor::Pointer)
            .focusable(true)
            .press_on_return()
            .focus_ring(2.0, 0.0, t.board.border_focus_ring)
            .child(
                text(label)
                    .font(sans(12.0, 500.0, 16.0, -0.005))
                    .color(if active { t.text } else { t.text_3 })
                    .truncate()
                    .a11y_hidden(),
            )
            .child(
                text(count.to_string())
                    .font(mono(10.5, 400.0, 14.0, -0.02))
                    .color(if active { t.text_2 } else { t.text_3 })
                    .a11y_hidden(),
            )
            .on_press(move |s: &mut AppState| {
                s.panel.bots.tab = tab;
                if tab == PanelTab::Deployed {
                    s.panel.bots.close_joined();
                } else {
                    s.nav.drawer = None;
                }
            })
    };

    el().key("panel-tab-switch-wrap")
        .w_full()
        .pl(if is_joined { 12.0 } else { 0.0 })
        .pb(8.0)
        .child(
            row()
                .key("panel-tab-switch")
                .role("tablist")
                .label(texts::PANEL_SWITCH.get(t.lang))
                .w_full()
                .padding(3.0)
                .gap(2.0)
                .radius(10.0)
                .fill(t.chip)
                .child(make_tab(
                    PanelTab::Bots,
                    "panel-tab-bots",
                    texts::BOTS.get(t.lang),
                    bots_count,
                ))
                .child(make_tab(
                    PanelTab::Deployed,
                    "panel-tab-deployed",
                    texts::DEPLOYED_AGENTS.get(t.lang),
                    deployed_count,
                )),
        )
}

pub fn bots_list_pane(s: &AppState, cx: &mut Cx<AppState>, is_joined: bool) -> El {
    let t = s.tokens();
    let rail_w = joined_rail_width(cx.window_width());
    let agents_state = &s.client.state().agents;
    let bots: Vec<&Agent> = agents_state.bots().collect();
    let groups: Vec<&Group> = agents_state.bot_groups().collect();
    let now = s.now_ms(cx);

    let header = row()
        .key("bots-panel-head")
        .w_full()
        .h(36.0)
        .pl(if is_joined { 14.0 } else { 4.0 })
        .pr(2.0)
        .center_y()
        .justify_between()
        .child(
            text(texts::BOTS.get(t.lang))
                .role("heading")
                .font(sans(13.5, 600.0, 20.0, -0.008))
                .color(t.text),
        )
        .child(
            Button::new("bots-new-bot", texts::NEW_BOT.get(t.lang))
                .kind(ButtonKind::Primary)
                .size(ButtonSize::Xs)
                .leading_icon(&icons::PLUS)
                .build(&t)
                .on_press(|s: &mut AppState| open_new_bot_modal(s)),
        );

    let mut scroll_items = col()
        .key("bots-list-scroll")
        .role("list")
        .label(texts::BOTS.get(t.lang))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(2.0)
        .scroll(ScrollSpec::default());

    if bots.is_empty() && groups.is_empty() {
        scroll_items = scroll_items.child(
            col()
                .w_full()
                .py(36.0)
                .px(16.0)
                .gap(8.0)
                .items_center()
                .child(
                    text(texts::NO_BOTS.get(t.lang))
                        .font(sans(13.0, 600.0, 18.0, -0.005))
                        .color(t.text),
                )
                .child(
                    text(texts::NO_BOTS_ABOUT.get(t.lang))
                        .font(sans(12.0, 400.0, 17.0, 0.0))
                        .color(t.text_3)
                        .wrap(),
                ),
        );
    } else {
        // GROUPS section
        scroll_items = scroll_items.child(
            row()
                .key("bots-groups-head")
                .w_full()
                .pt(8.0)
                .pb(4.0)
                .pl(if is_joined { 14.0 } else { 8.0 })
                .pr(6.0)
                .center_y()
                .justify_between()
                .child(
                    text(texts::GROUPS_HEAD.get(t.lang))
                        .font(sans(11.0, 500.0, 14.0, 0.02))
                        .color(t.text_3),
                )
                .child(
                    row()
                        .key("bots-new-group")
                        .role("button")
                        .label(texts::NEW_GROUP.get(t.lang))
                        .gap(4.0)
                        .px(6.0)
                        .py(2.0)
                        .radius(6.0)
                        .center_y()
                        .cursor(Cursor::Pointer)
                        .hover_fill(t.hover)
                        .focusable(true)
                        .press_on_return()
                        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
                        .child(icon(&icons::PLUS, 11.0).color(t.blue).a11y_hidden())
                        .child(
                            text(texts::NEW_GROUP.get(t.lang))
                                .font(sans(11.5, 500.0, 15.0, 0.0))
                                .color(t.blue)
                                .a11y_hidden(),
                        )
                        .on_press(|s: &mut AppState| open_new_group_modal(s)),
                ),
        );
        for group in &groups {
            let selected = matches!(&s.panel.bots.joined, Some(JoinedSelection::BotGroup(id)) if id == &group.id);
            scroll_items = scroll_items.child(group_row(s, &t, group, now, selected, is_joined));
        }

        // BOTS section
        scroll_items = scroll_items.child(
            row()
                .key("bots-section-head")
                .w_full()
                .pt(10.0)
                .pb(4.0)
                .pl(if is_joined { 14.0 } else { 8.0 })
                .pr(8.0)
                .center_y()
                .justify_between()
                .child(
                    text(texts::BOTS_HEAD.get(t.lang))
                        .font(sans(11.0, 500.0, 14.0, 0.02))
                        .color(t.text_3),
                )
                .child(
                    text(bots.len().to_string())
                        .font(mono(10.5, 400.0, 14.0, -0.02))
                        .color(t.text_3),
                ),
        );
        for bot in &bots {
            let selected =
                matches!(&s.panel.bots.joined, Some(JoinedSelection::Bot(id)) if id == &bot.id);
            scroll_items = scroll_items.child(bot_row(s, &t, bot, now, selected, is_joined));
        }
    }

    let active_tasks = agents_state
        .scheduled_tasks
        .iter()
        .filter(|task| task.enabled)
        .count();
    let paused_tasks = agents_state
        .scheduled_tasks
        .len()
        .saturating_sub(active_tasks);

    let footer = row()
        .key("bots-panel-footer")
        .role("button")
        .label(format!(
            "{} · {}",
            texts::RECURRING_TASKS.get(t.lang),
            texts::active_paused_summary(t.lang, active_tasks, paused_tasks)
        ))
        .w_full()
        .mt(6.0)
        .pt(10.0)
        .pb(4.0)
        .pl(if is_joined { 14.0 } else { 8.0 })
        .pr(8.0)
        .gap(7.0)
        .center_y()
        .radius(8.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.board.separator_border)
        .border_layout()
        .hover_fill(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(icon(&icons::CLOCK, 13.0).color(t.text_3).a11y_hidden())
        .child(
            text(texts::RECURRING_TASKS.get(t.lang))
                .font(sans(11.5, 500.0, 15.0, 0.0))
                .color(t.text_2)
                .a11y_hidden(),
        )
        .child(spacer())
        .child(
            text(texts::active_paused_summary(
                t.lang,
                active_tasks,
                paused_tasks,
            ))
            .font(sans(11.0, 400.0, 15.0, 0.0))
            .color(t.text_3)
            .a11y_hidden(),
        )
        .child(
            icon(&icons::ARROW_RIGHT, 12.0)
                .color(t.text_3)
                .a11y_hidden(),
        )
        .on_press(|s: &mut AppState| {
            s.panel.bots.tasks_overview.open = true;
        });

    let base = col()
        .key("bots-pane-rail")
        .role("complementary")
        .label(texts::BOTS.get(t.lang))
        .h_full()
        .min_h(0.0)
        .pt(14.0)
        .pl(if is_joined { 0.0 } else { 12.0 })
        .pr(12.0)
        .pb(10.0)
        .child(segmented_switch(s, &t, is_joined))
        .child(header)
        .child(scroll_items)
        .child(footer);

    if is_joined {
        base.w(rail_w).shrink().fill(Color::TRANSPARENT)
    } else {
        base.w_full().fill(t.sheet)
    }
}

pub fn bot_avatar_with_dot(s: &AppState, t: &Tokens, bot: &Agent, size: f32, ring_bg: Color) -> El {
    let av = bot.bot_avatar();
    let working = matches!(bot.status, Status::Planning | Status::Running);
    let paused = bot.is_bot_paused();
    let dot_color = if paused {
        t.text_3
    } else if working {
        t.amber
    } else {
        t.green
    };
    let live = s.frozen_now.is_none() && !s.disconnected() && working;
    let dot_size = if size >= 28.0 { 9.0 } else { 7.0 };
    el().size(size, size)
        .shrink()
        .child(avatar::chief_live(&av, size, &s.avatar_live, live))
        .child(
            el().size(dot_size, dot_size)
                .radius(dot_size * 0.5)
                .fill(dot_color)
                .border(2.0, ring_bg)
                .pin(None, None, Some(-1.0), Some(-1.0))
                .a11y_hidden(),
        )
}

pub fn group_avatar_stack(s: &AppState, group: &Group, item_size: f32) -> El {
    let bots: Vec<&Agent> = group
        .members
        .iter()
        .filter_map(|id| {
            s.client
                .state()
                .agents
                .bots()
                .find(|b| b.id == *id || b.name.eq_ignore_ascii_case(id))
        })
        .take(3)
        .collect();
    let step = (item_size * 0.52).round();
    let total_w = if bots.is_empty() {
        item_size
    } else {
        item_size + step * (bots.len().saturating_sub(1) as f32)
    };
    let mut container = el().size(total_w, item_size + 4.0).shrink();
    if bots.is_empty() {
        container = container.child(el().absolute(0.0, 2.0).child(avatar::chief(
            &s.client.state().settings.chief.avatar,
            item_size,
        )));
    } else {
        for (idx, bot) in bots.into_iter().enumerate() {
            let av = bot.bot_avatar();
            container = container.child(
                el().absolute((idx as f32) * step, 2.0)
                    .child(avatar::chief(&av, item_size)),
            );
        }
    }
    container
}

fn concave_bridge(color: Color, top: bool) -> El {
    let r = BRIDGE_R;
    let shape = if top {
        let p = Path::new()
            .move_to([0.0, r])
            .line_to([0.0, 0.0])
            .cubic_to([0.0, r * 0.55], [r * 0.45, r], [r, r])
            .close();
        Shape::new().fill_path(&p, color)
    } else {
        let p = Path::new()
            .move_to([0.0, 0.0])
            .line_to([r, 0.0])
            .cubic_to([r * 0.45, 0.0], [0.0, r * 0.45], [0.0, r])
            .close();
        Shape::new().fill_path(&p, color)
    };
    let c = canvas(shape).size(r, r).a11y_hidden();
    if top {
        c.pin(Some(0.0), Some(-r), None, None)
    } else {
        c.pin(Some(0.0), None, None, Some(-r))
    }
}

fn bot_row(s: &AppState, t: &Tokens, bot: &Agent, now: i64, selected: bool, is_joined: bool) -> El {
    let state = s.client.state();
    let cfg = bot.bot.as_ref();
    let role = cfg.map(|c| c.role.as_str()).unwrap_or("");
    let paused = bot.is_bot_paused();
    let working = matches!(bot.status, Status::Planning | Status::Running);
    let provider_id = ui::canonical_provider_id(&bot.provider);
    let model_name = ui::provider_picker::active_model_display(
        state,
        provider_id,
        bot.model.as_deref().unwrap_or(""),
    );

    let ring_bg = if selected && is_joined {
        t.sheet
    } else if is_joined {
        t.rail
    } else {
        t.sheet
    };

    let line2 = if working {
        let act_text = bot
            .activity
            .as_ref()
            .and_then(|a| a.target.clone())
            .unwrap_or_else(|| role.to_owned());
        row()
            .gap(5.0)
            .center_y()
            .min_w(0.0)
            .child(ui::provider_icon(t, provider_id, 11.0))
            .child(
                text(model_name.clone())
                    .font(sans(11.5, 400.0, 15.0, 0.0))
                    .color(t.text_3)
                    .shrink(),
            )
            .child(separator(t, 11.0, 0.7))
            .child(
                text(act_text)
                    .font(sans(11.5, 500.0, 15.0, 0.0))
                    .color(t.text_2)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
    } else {
        let mut r = row().gap(5.0).center_y().min_w(0.0);
        if !role.is_empty() {
            r = r
                .child(
                    text(role)
                        .font(sans(11.5, 400.0, 15.0, 0.0))
                        .color(t.text_2)
                        .shrink()
                        .truncate(),
                )
                .child(separator(t, 11.0, 0.7));
        }
        r.child(ui::provider_icon(t, provider_id, 11.0)).child(
            text(model_name.clone())
                .font(sans(11.5, 400.0, 15.0, 0.0))
                .color(t.text_3)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
    };

    let next_task = state.agents.next_task_for_bot(&bot.id);
    let line3 = if paused {
        row().gap(5.0).center_y().child(
            text(texts::PAUSED_TASKS.get(t.lang))
                .font(sans(11.5, 400.0, 15.0, 0.0))
                .color(t.text_3)
                .truncate(),
        )
    } else if let Some(task) = next_task {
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
            .gap(5.0)
            .center_y()
            .min_w(0.0)
            .child(icon(&icons::CLOCK, 11.0).color(t.text_3).a11y_hidden())
            .child(
                text(when)
                    .font(sans(11.5, 500.0, 15.0, 0.0))
                    .color(t.text_2)
                    .shrink(),
            )
            .child(separator(t, 11.0, 0.6))
            .child(
                text(task.name.clone())
                    .font(sans(11.5, 400.0, 15.0, 0.0))
                    .color(t.text_3)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
    } else {
        row()
            .gap(5.0)
            .center_y()
            .child(icon(&icons::CLOCK, 11.0).color(t.text_3).a11y_hidden())
            .child(
                text(texts::NO_SCHEDULED_TASKS.get(t.lang))
                    .font(sans(11.5, 400.0, 15.0, 0.0))
                    .color(t.text_3)
                    .truncate(),
            )
    };

    let resume_id = bot.id.clone();
    let resume_mini = paused.then(|| {
        el().key(format!("bot-resume-mini-{}", bot.id))
            .role("button")
            .label(texts::RESUME_BOT.get(t.lang))
            .size(22.0, 22.0)
            .radius(6.0)
            .center()
            .hover_fill(t.hover)
            .cursor(Cursor::Pointer)
            .child(icon(&icons::PLAY_FILL, 12.0).color(t.text_3).a11y_hidden())
            .on_press(move |s: &mut AppState| {
                s.client.send(Workspace::Agents(AgentCommand::SetBotPaused {
                    id: resume_id.clone(),
                    paused: false,
                }));
            })
    });

    let open_id = bot.id.clone();
    let ctx_bot = bot.clone();
    let lang = t.lang;

    let mut base = row()
        .key(format!("bot-row-{}", bot.id))
        .role("button")
        .label(format!("{}, #{}, {role}", bot.name, bot.folder))
        .a11y_selected(selected)
        .w_full()
        .py(9.0)
        .pl(if selected && is_joined {
            14.0
        } else if is_joined {
            12.0
        } else {
            10.0
        })
        .pr(10.0)
        .gap(10.0)
        .items_start()
        .corners(if selected && is_joined {
            [0.0, 14.0, 14.0, 0.0]
        } else {
            [13.0, 13.0, 13.0, 13.0]
        })
        .fill(if selected && is_joined {
            t.sheet
        } else if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(if selected && is_joined {
            t.sheet
        } else {
            t.hover
        })
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, -2.0, t.board.border_focus_ring)
        .child(bot_avatar_with_dot(s, t, bot, 30.0, ring_bg))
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
                                .font(sans(13.0, 600.0, 17.0, -0.01))
                                .color(t.text)
                                .shrink(),
                        )
                        .child(folder(t, &format!("#{}", bot.folder), 10.0))
                        .child(spacer())
                        .children(resume_mini),
                )
                .child(line2)
                .child(line3),
        )
        .on_press(move |s: &mut AppState| {
            s.nav.drawer = None;
            s.panel.bots.open_bot(open_id.clone());
        })
        .on_secondary_press(move |s: &mut AppState, press, tx| {
            let b = ctx_bot.clone();
            let paused_now = b.is_bot_paused();
            let entries = vec![
                ContextEntry::item("open", texts::TAB_CHAT.get(lang))
                    .icon(&icons::CHAT)
                    .symbol("bubble.left"),
                ContextEntry::item("edit", texts::EDIT_BOT.get(lang))
                    .icon(&icons::EDIT)
                    .symbol("pencil"),
                ContextEntry::item(
                    "pause",
                    if paused_now {
                        texts::RESUME_BOT.get(lang)
                    } else {
                        texts::PAUSE_BOT.get(lang)
                    },
                )
                .icon(if paused_now {
                    &icons::PLAY_FILL
                } else {
                    &icons::PAUSE_FILL
                })
                .symbol(if paused_now { "play" } else { "pause" }),
                ContextEntry::Separator,
                ContextEntry::item("delete", texts::DELETE_BOT.get(lang))
                    .icon(&icons::DELETE)
                    .symbol("trash")
                    .destructive(),
            ];
            context_menu::open(
                s,
                press,
                entries,
                move |s, picked, _| match picked {
                    "open" => s.panel.bots.open_bot(b.id.clone()),
                    "edit" => open_edit_bot_modal(s, &b),
                    "pause" => {
                        s.client.send(Workspace::Agents(AgentCommand::SetBotPaused {
                            id: b.id.clone(),
                            paused: !paused_now,
                        }));
                    }
                    "delete" => {
                        if matches!(&s.panel.bots.joined, Some(JoinedSelection::Bot(id)) if id == &b.id)
                        {
                            s.panel.bots.close_joined();
                        }
                        s.client
                            .send(Workspace::Agents(AgentCommand::RemoveBot { id: b.id.clone() }));
                    }
                    _ => {}
                },
                tx,
            );
        });

    if selected && is_joined {
        base = base
            .child(concave_bridge(t.sheet, true))
            .child(concave_bridge(t.sheet, false));
    }
    base
}

fn group_row(
    s: &AppState,
    t: &Tokens,
    group: &Group,
    now: i64,
    selected: bool,
    is_joined: bool,
) -> El {
    let state = s.client.state();
    let member_bots: Vec<&Agent> = group
        .members
        .iter()
        .filter_map(|id| {
            state
                .agents
                .bots()
                .find(|b| b.id == *id || b.name.eq_ignore_ascii_case(id))
        })
        .collect();
    let members_line = member_bots
        .iter()
        .map(|b| b.name.as_str())
        .collect::<Vec<_>>()
        .join(" · ");
    let working_names: Vec<String> = member_bots
        .iter()
        .filter(|b| matches!(b.status, Status::Planning | Status::Running))
        .map(|b| b.name.clone())
        .collect();

    let next_task = state.agents.next_task_for_group(&group.id);
    let line3 = if !working_names.is_empty() {
        row()
            .gap(5.0)
            .center_y()
            .min_w(0.0)
            .child(icon(&icons::CLOCK, 11.0).color(t.text_3).a11y_hidden())
            .child(
                text(texts::replying_status(t.lang, &working_names))
                    .font(sans(11.5, 500.0, 15.0, 0.0))
                    .color(t.text_2)
                    .truncate(),
            )
    } else if let Some(task) = next_task {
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
            .gap(5.0)
            .center_y()
            .min_w(0.0)
            .child(icon(&icons::CLOCK, 11.0).color(t.text_3).a11y_hidden())
            .child(
                text(when)
                    .font(sans(11.5, 500.0, 15.0, 0.0))
                    .color(t.text_2)
                    .shrink(),
            )
            .child(separator(t, 11.0, 0.6))
            .child(
                text(task.name.clone())
                    .font(sans(11.5, 400.0, 15.0, 0.0))
                    .color(t.text_3)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
    } else {
        row()
            .gap(5.0)
            .center_y()
            .child(icon(&icons::CLOCK, 11.0).color(t.text_3).a11y_hidden())
            .child(
                text(texts::NO_SCHEDULED_TASKS.get(t.lang))
                    .font(sans(11.5, 400.0, 15.0, 0.0))
                    .color(t.text_3)
                    .truncate(),
            )
    };

    let open_id = group.id.clone();
    let ctx_group = group.clone();
    let lang = t.lang;

    let mut base = row()
        .key(format!("bot-group-row-{}", group.id))
        .role("button")
        .label(format!("{}, {}", group.name, members_line))
        .a11y_selected(selected)
        .w_full()
        .py(9.0)
        .pl(if selected && is_joined {
            14.0
        } else if is_joined {
            12.0
        } else {
            10.0
        })
        .pr(10.0)
        .gap(10.0)
        .items_start()
        .corners(if selected && is_joined {
            [0.0, 14.0, 14.0, 0.0]
        } else {
            [13.0, 13.0, 13.0, 13.0]
        })
        .fill(if selected && is_joined {
            t.sheet
        } else if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(if selected && is_joined {
            t.sheet
        } else {
            t.hover
        })
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, -2.0, t.board.border_focus_ring)
        .child(group_avatar_stack(s, group, 21.0))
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
                            text(group.name.clone())
                                .font(sans(13.0, 600.0, 17.0, -0.01))
                                .color(t.text)
                                .shrink(),
                        )
                        .child(folder(t, &texts::bots_count(t.lang, group.members.len()), 10.0)),
                )
                .child(
                    text(members_line)
                        .font(sans(11.5, 400.0, 15.0, 0.0))
                        .color(t.text_2)
                        .truncate(),
                )
                .child(line3),
        )
        .on_press(move |s: &mut AppState| {
            s.nav.drawer = None;
            s.panel.bots.open_group(open_id.clone());
        })
        .on_secondary_press(move |s: &mut AppState, press, tx| {
            let grp = ctx_group.clone();
            let entries = vec![
                ContextEntry::item("open", texts::TAB_CHAT.get(lang))
                    .icon(&icons::CHAT)
                    .symbol("bubble.left.and.bubble.right"),
                ContextEntry::item("edit", texts::EDIT_BOT_GROUP.get(lang))
                    .icon(&icons::EDIT)
                    .symbol("pencil"),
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
                    "open" => s.panel.bots.open_group(grp.id.clone()),
                    "edit" => s.panel.bots.group_editor.open_edit(&grp),
                    "delete" => {
                        if matches!(&s.panel.bots.joined, Some(JoinedSelection::BotGroup(id)) if id == &grp.id)
                        {
                            s.panel.bots.close_joined();
                        }
                        s.client.send(Workspace::Agents(AgentCommand::RemoveGroup {
                            id: grp.id.clone(),
                        }));
                    }
                    _ => {}
                },
                tx,
            );
        });

    if selected && is_joined {
        base = base
            .child(concave_bridge(t.sheet, true))
            .child(concave_bridge(t.sheet, false));
    }
    base
}
