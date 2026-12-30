use mh_protocol::Command as Workspace;
use mh_protocol::agents::{Agent, BotListItem, Command as AgentCommand, Group};
use mh_protocol::{AgentId, GroupId};
use rune::{
    Align, Color, Cursor, Cx, DragPayload, El, Path, PayloadHoverPhase, PointerEvent, ScrollSpec,
    Shape, Side, canvas, col, el, icon, row, text,
};

use super::{
    BotDragItem, BotDropHint, JoinedSelection, PanelTab, PendingLeaveGroup, open_edit_bot_modal,
    open_new_bot_modal, open_new_group_modal, texts,
};
use crate::app::AppState;
use crate::avatar;
use crate::panel::list::joined_rail_width;
use crate::shell::working;
use crate::theme::Tokens;
use crate::ui::{self, ContextEntry, MenuItem, caption_1_regular, context_menu, icons, menu, sans};

const BRIDGE_R: f32 = 14.0;

pub fn request_leave_or_move(
    s: &mut AppState,
    bot_id: AgentId,
    group_id: GroupId,
    target_group: Option<GroupId>,
    target_position: Option<usize>,
) {
    if target_group.as_deref() == Some(group_id.as_str()) {
        return;
    }
    let roles = s.client.state().agents.bot_group_roles(&group_id, &bot_id);
    if roles.has_any() {
        s.panel.bots.pending_leave = Some(PendingLeaveGroup {
            bot_id,
            group_id,
            target_group,
            target_position,
        });
    } else {
        execute_leave_or_move(s, bot_id, group_id, target_group, target_position);
    }
}

pub fn execute_leave_or_move(
    s: &mut AppState,
    bot_id: AgentId,
    group_id: GroupId,
    target_group: Option<GroupId>,
    target_position: Option<usize>,
) {
    s.client
        .send(Workspace::Agents(AgentCommand::RemoveBotFromGroup {
            bot: bot_id.clone(),
            group: group_id,
        }));
    if let Some(dest) = target_group {
        s.panel.bots.collapsed_bot_groups.remove(&dest);
        s.client
            .send(Workspace::Agents(AgentCommand::AssignBotToGroup {
                bot: bot_id,
                group: dest,
                position: target_position,
            }));
    }
}

pub fn reorder_top_item(
    s: &mut AppState,
    pinned: bool,
    dragged: &BotListItem,
    target: &BotListItem,
    after: bool,
) {
    if dragged == target {
        return;
    }
    let mut items = s.client.state().agents.ordered_bot_items(pinned);
    if !items.contains(dragged) || !items.contains(target) {
        return;
    }
    items.retain(|entry| entry != dragged);
    let Some(idx) = items.iter().position(|entry| entry == target) else {
        return;
    };
    let insert_at = if after { idx + 1 } else { idx };
    items.insert(insert_at.min(items.len()), dragged.clone());
    s.client.send(Workspace::Agents(AgentCommand::ReorderBots {
        pinned,
        items,
    }));
}

pub fn reorder_group_member(
    s: &mut AppState,
    group_id: &str,
    dragged_bot: &str,
    target_bot: &str,
    after: bool,
) {
    if dragged_bot == target_bot {
        return;
    }
    let agents = &s.client.state().agents;
    let Some(group) = agents.bot_groups().find(|g| g.id == group_id) else {
        return;
    };
    let mut members: Vec<AgentId> = agents
        .group_member_bots(group)
        .into_iter()
        .map(|b| b.id.clone())
        .collect();
    if !members.iter().any(|id| id == dragged_bot) || !members.iter().any(|id| id == target_bot) {
        return;
    }
    members.retain(|id| id != dragged_bot);
    let Some(idx) = members.iter().position(|id| id == target_bot) else {
        return;
    };
    let insert_at = if after { idx + 1 } else { idx };
    members.insert(insert_at.min(members.len()), dragged_bot.to_owned());
    s.client
        .send(Workspace::Agents(AgentCommand::ReorderGroupMembers {
            group: group_id.to_owned(),
            members,
        }));
}

pub fn segmented_switch(s: &AppState, t: &Tokens, is_joined: bool) -> El {
    let state = &s.client.state().agents;
    let bots_count = state.bots().count() + state.bot_groups().count();
    let deployed_count = state
        .agents
        .iter()
        .filter(|a| a.is_active_in_panel() && a.parent.is_none() && !a.is_bot())
        .count();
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
                    .font(sans(10.5, 400.0, 14.0, 0.0))
                    .color(if active { t.text_2 } else { t.text_3 })
                    .a11y_hidden(),
            )
            .on_press(move |s: &mut AppState| {
                s.panel.bots.tab = tab;
                s.panel.bots.add_menu_open = false;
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
    let now = s.now_ms(cx);
    let rail_w = joined_rail_width(cx.window_width());
    let agents_state = &s.client.state().agents;
    let order = s
        .panel
        .bots
        .sidebar_order(agents_state, s.client.revision());
    let pinned_items = &order.pinned_items;
    let unpinned_items = &order.unpinned_items;
    let is_empty = pinned_items.is_empty() && unpinned_items.is_empty();

    let add_trigger = el()
        .key("bots-add-btn")
        .role("button")
        .label(texts::ADD_MENU.get(t.lang))
        .expanded(s.panel.bots.add_menu_open)
        .size(28.0, 28.0)
        .radius(8.0)
        .center()
        .fill(if s.panel.bots.add_menu_open {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(icon(&icons::PLUS, 16.0).color(t.text_2).a11y_hidden())
        .on_press(|s: &mut AppState| {
            s.panel.bots.add_menu_open = !s.panel.bots.add_menu_open;
        });

    let add_btn = if s.panel.bots.add_menu_open {
        let popup = menu(&t, "bots-add-menu", texts::ADD_MENU.get(t.lang))
            .w(172.0)
            .child(
                MenuItem::new("bots-add-bot", texts::ADD_BOT.get(t.lang))
                    .leading(icon(&icons::NAV_CHIEF, 14.0).color(t.text_2).a11y_hidden())
                    .build(&t)
                    .on_press(|s: &mut AppState| {
                        s.panel.bots.add_menu_open = false;
                        open_new_bot_modal(s);
                    }),
            )
            .child(
                MenuItem::new("bots-add-group", texts::ADD_GROUP.get(t.lang))
                    .leading(icon(&icons::NAV_AGENTS, 14.0).color(t.text_2).a11y_hidden())
                    .build(&t)
                    .on_press(|s: &mut AppState| {
                        s.panel.bots.add_menu_open = false;
                        open_new_group_modal(s);
                    }),
            );
        let anchored = ui::attach(
            ui::dismissable(popup, "bots-add-btn", |s: &mut AppState, _| {
                s.panel.bots.add_menu_open = false;
            }),
            "bots-add-btn",
            Side::Bottom,
            Align::End,
            ui::MENU_GAP,
        );
        add_trigger.portal(ui::POPOVERS, anchored)
    } else {
        add_trigger
    };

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
        .child(add_btn);

    let mut scroll_items = col()
        .key("bots-list-scroll")
        .role("list")
        .label(texts::BOTS.get(t.lang))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pt(4.0)
        .gap(2.0)
        .scroll(ScrollSpec::default());

    if is_empty {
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
        let append_section = |mut container: El, items: &[BotListItem]| {
            for item in items {
                match item {
                    BotListItem::Group { id } => {
                        if let Some(group) = agents_state.bot_groups().find(|g| g.id == *id) {
                            let selected = matches!(
                                &s.panel.bots.joined,
                                Some(JoinedSelection::BotGroup(gid)) if gid == &group.id
                            );
                            let members: Vec<&Agent> = order
                                .group_members
                                .get(&group.id)
                                .map(|ids| {
                                    ids.iter()
                                        .filter_map(|mid| {
                                            agents_state.bots().find(|b| b.id == *mid)
                                        })
                                        .collect()
                                })
                                .unwrap_or_else(|| agents_state.ordered_group_member_bots(group));
                            container = container
                                .child(group_row(s, &t, group, &members, selected, is_joined));
                            let expanded = !s.panel.bots.collapsed_bot_groups.contains(&group.id);
                            if expanded && !members.is_empty() {
                                container = container.child(nested_group_bots(
                                    s, &t, group, &members, is_joined, now,
                                ));
                            }
                        }
                    }
                    BotListItem::Bot { id } => {
                        if let Some(bot) = agents_state.bots().find(|b| b.id == *id) {
                            let selected = matches!(
                                &s.panel.bots.joined,
                                Some(JoinedSelection::Bot(bid)) if bid == &bot.id
                            );
                            container =
                                container.child(bot_row(s, &t, bot, selected, is_joined, now));
                        }
                    }
                }
            }
            container
        };

        scroll_items = append_section(scroll_items, pinned_items);
        if !pinned_items.is_empty() && !unpinned_items.is_empty() {
            scroll_items = scroll_items.child(
                el().key("bots-pinned-divider")
                    .w_full()
                    .px(10.0)
                    .py(4.0)
                    .a11y_hidden()
                    .child(el().w_full().h(1.0).fill(t.board.separator_border)),
            );
        }
        scroll_items = append_section(scroll_items, unpinned_items);

        if matches!(s.panel.bots.active_drag, Some(BotDragItem::GroupBot { .. })) {
            let active = s.panel.bots.drop_hint == Some(BotDropHint::LeaveGroupToLoose);
            scroll_items = scroll_items.child(
                el().key("bots-leave-drop-zone")
                    .w_full()
                    .grow(1.0)
                    .min_h(52.0)
                    .mt(8.0)
                    .py(12.0)
                    .px(12.0)
                    .radius(10.0)
                    .center()
                    .fill(if active {
                        t.board.accent_500.alpha(0.10)
                    } else {
                        t.chip.alpha(0.55)
                    })
                    .border(
                        1.0,
                        if active {
                            t.board.accent_500
                        } else {
                            t.board.separator_border
                        },
                    )
                    .accepts_payload(|_: &AppState, payload: &DragPayload| {
                        matches!(
                            payload.downcast_ref::<BotDragItem>(),
                            Some(BotDragItem::GroupBot { .. })
                        )
                    })
                    .on_payload_hover(|s: &mut AppState, hover, _| {
                        if hover.left() {
                            if s.panel.bots.drop_hint == Some(BotDropHint::LeaveGroupToLoose) {
                                s.panel.bots.drop_hint = None;
                            }
                        } else {
                            s.panel.bots.drop_hint = Some(BotDropHint::LeaveGroupToLoose);
                        }
                    })
                    .on_payload_drop(|s: &mut AppState, payload: &DragPayload, _, _| {
                        s.panel.bots.drop_hint = None;
                        if let Some(BotDragItem::GroupBot { bot_id, group_id }) =
                            payload.downcast_ref::<BotDragItem>()
                        {
                            request_leave_or_move(s, bot_id.clone(), group_id.clone(), None, None);
                        }
                    })
                    .child(
                        text(texts::DROP_TO_REMOVE_FROM_GROUP.get(t.lang))
                            .font(sans(11.5, 500.0, 15.0, 0.0))
                            .color(if active { t.board.accent_500 } else { t.text_3 }),
                    ),
            );
        }
    }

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
        .child(scroll_items);

    if is_joined {
        base.w(rail_w).shrink().fill(Color::TRANSPARENT)
    } else {
        base.w_full().fill(t.sheet)
    }
}

pub(super) fn opaque_over(fg: Color, bg: Color) -> Color {
    let a = fg.a.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    Color {
        r: fg.r * a + bg.r * inv,
        g: fg.g * a + bg.g * inv,
        b: fg.b * a + bg.b * inv,
        a: 1.0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotDotState {
    Active,
    Working,
    Inactive,
}

impl BotDotState {
    pub fn color(self, t: &Tokens) -> Color {
        match self {
            Self::Active => t.green,
            Self::Working => t.orange_spinner,
            Self::Inactive => t.text_3,
        }
    }

    pub fn label(self, lang: mh_i18n::Lang) -> &'static str {
        match self {
            Self::Active => texts::BOT_STATUS_ACTIVE.get(lang),
            Self::Working => texts::BOT_STATUS_WORKING.get(lang),
            Self::Inactive => texts::BOT_STATUS_INACTIVE.get(lang),
        }
    }
}

#[cfg(test)]
pub fn bot_dot_state(agents: &mh_protocol::agents::State, bot: &Agent) -> BotDotState {
    if working::is_bot_working(agents, bot) {
        BotDotState::Working
    } else if bot.is_bot_paused() {
        BotDotState::Inactive
    } else {
        BotDotState::Active
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotPresence {
    Working,
    Active,
    Paused,
}

pub fn bot_has_working_subagent(agents: &mh_protocol::agents::State, bot_id: &str) -> bool {
    agents
        .subagents(bot_id)
        .any(|a| a.is_active_in_panel() && !a.is_bot() && working::is_agent_working(a))
}

pub fn bot_presence(agents: &mh_protocol::agents::State, bot: &Agent) -> BotPresence {
    if working::is_agent_working(bot) || bot_has_working_subagent(agents, &bot.id) {
        BotPresence::Working
    } else if bot.is_bot_paused() {
        BotPresence::Paused
    } else {
        BotPresence::Active
    }
}

pub fn bot_avatar_with_dot(s: &AppState, t: &Tokens, bot: &Agent, size: f32, ring_bg: Color) -> El {
    bot_avatar_with_dot_scoped(s, t, bot, size, ring_bg, None)
}

pub fn bot_avatar_with_dot_scoped(
    s: &AppState,
    t: &Tokens,
    bot: &Agent,
    size: f32,
    ring_bg: Color,
    scope: Option<&str>,
) -> El {
    let av = bot.bot_avatar();
    let is_working = working::is_bot_working_indexed(s, &bot.id);
    let dot_state = if is_working {
        BotDotState::Working
    } else if bot.is_bot_paused() {
        BotDotState::Inactive
    } else {
        BotDotState::Active
    };
    let allow_animation = s.frozen_now.is_none() && !s.disconnected();
    let (dot_size, border_w, pin_inset) = if size >= 48.0 {
        (12.0, 2.0, 2.0)
    } else if size >= 28.0 {
        (10.0, 2.0, -1.0)
    } else {
        (8.0, 1.5, -1.0)
    };
    let (avatar_key, dot_key) = match scope {
        Some(group_id) => (
            format!("bot-avatar-{group_id}-{}", bot.id),
            format!("bot-status-dot-{group_id}-{}", bot.id),
        ),
        None => (
            format!("bot-avatar-{}", bot.id),
            format!("bot-status-dot-{}", bot.id),
        ),
    };
    el().key(avatar_key)
        .size(size, size)
        .shrink()
        .child(avatar::bot_live(
            &av,
            size,
            &s.avatar_live,
            is_working,
            allow_animation,
        ))
        .child(
            el().key(dot_key)
                .role("status")
                .label(dot_state.label(t.lang))
                .size(dot_size, dot_size)
                .radius(dot_size * 0.5)
                .fill(dot_state.color(t))
                .border(border_w, ring_bg)
                .pin(None, None, Some(pin_inset), Some(pin_inset)),
        )
}

pub fn group_avatar_stack(s: &AppState, _t: &Tokens, group: &Group, item_size: f32) -> El {
    let agents_state = &s.client.state().agents;
    let idx = s.workspace_index();
    let mut bots: Vec<(&Agent, bool)> = idx
        .group_members
        .get(&group.id)
        .map(|indices| {
            indices
                .iter()
                .filter_map(|&i| agents_state.agents.get(i))
                .map(|b| (b, idx.is_bot_working(&b.id)))
                .collect()
        })
        .unwrap_or_default();
    bots.sort_by_key(|(b, is_working)| (!*is_working, !group.matches_chief(b)));
    bots.truncate(3);
    let allow_animation = s.frozen_now.is_none() && !s.disconnected();
    let slot_h = item_size + 4.0;
    let step_x = (item_size * 0.48).round();
    let total_w = if bots.is_empty() {
        slot_h
    } else {
        slot_h + step_x * (bots.len().saturating_sub(1) as f32)
    };
    let mut container = el().size(total_w, slot_h).shrink();
    if bots.is_empty() {
        container = container.child(el().absolute(2.0, 2.0).child(avatar::chief(
            &s.client.state().settings.chief.avatar,
            item_size,
        )));
    } else {
        for (idx, (bot, is_working)) in bots.into_iter().enumerate() {
            let av = bot.bot_avatar();
            let x = (idx as f32) * step_x;
            let badge = el().size(slot_h, slot_h).center().child(avatar::bot_live(
                &av,
                item_size,
                &s.avatar_live,
                is_working,
                allow_animation,
            ));
            container = container.child(el().absolute(x, 0.0).child(badge));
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

fn drop_bar(t: &Tokens, top: bool) -> El {
    let bar = el()
        .h(2.0)
        .radius(1.0)
        .fill(t.board.accent_500)
        .a11y_hidden();
    if top {
        bar.pin(Some(10.0), Some(-1.0), Some(10.0), None)
    } else {
        bar.pin(Some(10.0), None, Some(10.0), Some(-1.0))
    }
}

fn pin_button(
    t: &Tokens,
    key: String,
    pinned: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(if pinned {
            texts::UNPIN.get(t.lang)
        } else {
            texts::PIN.get(t.lang)
        })
        .checked(pinned)
        .size(24.0, 24.0)
        .radius(6.0)
        .center()
        .shrink()
        .hover_fill(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(
            icon(
                if pinned {
                    &icons::PIN_FILL
                } else {
                    &icons::PIN
                },
                13.0,
            )
            .color(if pinned {
                t.text_2
            } else {
                t.text_3.alpha(0.35)
            })
            .a11y_hidden(),
        )
        .on_press(on_press)
}

fn next_task_subtitle(t: &Tokens, bot_id: &str, group_id: Option<&str>, label: &str) -> El {
    let key = match group_id {
        Some(gid) => format!("group-bot-next-task-{gid}-{bot_id}"),
        None => format!("bot-next-task-{bot_id}"),
    };
    row()
        .key(key)
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .center_y()
        .child(icon(&icons::CLOCK, 11.0).color(t.text_3).a11y_hidden())
        .child(
            text(label.to_owned())
                .font(sans(11.0, 400.0, 15.0, 0.0))
                .color(t.text_3)
                .truncate(),
        )
}

fn attach_drag_lifecycle(el: El, payload: BotDragItem, preview_label: String) -> El {
    el.drag_payload(payload)
        .drag_preview_label(preview_label)
        .drag_preview_opacity(0.88)
        .on_payload_drag_start(|s: &mut AppState, payload: &DragPayload, _| {
            if let Some(item) = payload.downcast_ref::<BotDragItem>() {
                s.panel.bots.active_drag = Some(item.clone());
                s.panel.bots.drop_hint = None;
            }
        })
        .on_payload_drag_end(|s: &mut AppState, _, _| {
            s.panel.bots.active_drag = None;
            s.panel.bots.drop_hint = None;
        })
}

fn bot_row(s: &AppState, t: &Tokens, bot: &Agent, selected: bool, is_joined: bool, now: i64) -> El {
    let paused = bot.is_bot_paused();
    let pinned = bot.is_bot_pinned();
    let is_working = working::is_agent_working(bot);
    let next_label = s
        .client
        .state()
        .agents
        .next_task_for_bot(&bot.id)
        .map(|task| texts::format_next_task_compact(t.lang, task, now));
    let sub_line = if is_working {
        Some(
            el().key(format!("bot-working-{}", bot.id))
                .w_full()
                .min_w(0.0)
                .child(working::agent_activity_row(
                    s,
                    t,
                    &bot.name,
                    bot.activity.as_ref(),
                    true,
                )),
        )
    } else {
        next_label
            .as_deref()
            .map(|label| next_task_subtitle(t, &bot.id, None, label))
    };

    let ring_bg = if selected && is_joined {
        t.sheet
    } else if selected {
        opaque_over(t.selected, t.sheet)
    } else if is_joined {
        t.rail
    } else {
        t.sheet
    };

    let pin_id = bot.id.clone();
    let pin_el = pin_button(t, format!("bot-pin-{}", bot.id), pinned, move |s| {
        s.client.send(Workspace::Agents(AgentCommand::SetBotPinned {
            id: pin_id.clone(),
            pinned: !pinned,
        }));
    });

    let open_id = bot.id.clone();
    let ctx_bot = bot.clone();
    let lang = t.lang;

    let item_ref = BotListItem::Bot { id: bot.id.clone() };
    let show_before = s.panel.bots.drop_hint
        == Some(BotDropHint::TopBefore {
            item: item_ref.clone(),
            pinned,
        });
    let show_after = s.panel.bots.drop_hint
        == Some(BotDropHint::TopAfter {
            item: item_ref.clone(),
            pinned,
        });

    let drop_target_id = bot.id.clone();
    let hover_target_id = bot.id.clone();
    let accept_target_id = bot.id.clone();

    let mut base = row()
        .key(format!("bot-row-{}", bot.id))
        .role("button")
        .label(match next_label {
            Some(ref sub) => format!("{}, {sub}", bot.name),
            None => bot.name.clone(),
        })
        .a11y_selected(selected)
        .w_full()
        .py(8.0)
        .pl(if selected && is_joined {
            14.0
        } else if is_joined {
            12.0
        } else {
            10.0
        })
        .pr(8.0)
        .gap(10.0)
        .center_y()
        .opacity(if paused { 0.65 } else { 1.0 })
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
        .child(
            el().w(42.0)
                .shrink()
                .center_y()
                .child(bot_avatar_with_dot(s, t, bot, 30.0, ring_bg)),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(bot.name.clone())
                        .font(sans(13.0, 600.0, 17.0, -0.01))
                        .color(t.text)
                        .truncate(),
                )
                .children(sub_line),
        )
        .child(pin_el)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            let switching = !matches!(
                &s.panel.bots.joined,
                Some(JoinedSelection::Bot(cur)) if cur == &open_id
            );
            s.nav.drawer = None;
            s.panel.bots.open_bot(open_id.clone());
            if switching {
                tx.scroll_to_bottom("drawer-body");
            }
        })
        .on_secondary_press(move |s: &mut AppState, press, tx| {
            let b = ctx_bot.clone();
            let paused_now = b.is_bot_paused();
            let pinned_now = b.is_bot_pinned();
            let entries = vec![
                ContextEntry::item("open", texts::TAB_CHAT.get(lang))
                    .icon(&icons::CHAT)
                    .symbol("bubble.left"),
                ContextEntry::item(
                    "pin",
                    if pinned_now {
                        texts::UNPIN.get(lang)
                    } else {
                        texts::PIN.get(lang)
                    },
                )
                .icon(if pinned_now {
                    &icons::PIN_FILL
                } else {
                    &icons::PIN
                })
                .symbol(if pinned_now { "pin.slash" } else { "pin" }),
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
                move |s, picked, tx| match picked {
                    "open" => {
                        s.panel.bots.open_bot(b.id.clone());
                        tx.scroll_to_bottom("drawer-body");
                    }
                    "pin" => {
                        s.client.send(Workspace::Agents(AgentCommand::SetBotPinned {
                            id: b.id.clone(),
                            pinned: !pinned_now,
                        }));
                    }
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

    base = attach_drag_lifecycle(
        base,
        BotDragItem::LooseBot {
            id: bot.id.clone(),
            pinned,
        },
        bot.name.clone(),
    )
    .accepts_payload(move |_: &AppState, payload: &DragPayload| {
        match payload.downcast_ref::<BotDragItem>() {
            Some(BotDragItem::TopGroup { pinned: dp, .. }) => *dp == pinned,
            Some(BotDragItem::LooseBot { id, pinned: dp }) => {
                *dp == pinned && *id != accept_target_id
            }
            Some(BotDragItem::GroupBot { .. }) => true,
            None => false,
        }
    })
    .on_payload_hover(move |s: &mut AppState, hover, _| {
        let target = BotListItem::Bot {
            id: hover_target_id.clone(),
        };
        if hover.phase() == PayloadHoverPhase::Leave {
            if matches!(
                &s.panel.bots.drop_hint,
                Some(BotDropHint::TopBefore { item, .. } | BotDropHint::TopAfter { item, .. })
                    if item == &target
            ) || s.panel.bots.drop_hint == Some(BotDropHint::LeaveGroupToLoose)
            {
                s.panel.bots.drop_hint = None;
            }
            return;
        }
        match hover.downcast_ref::<BotDragItem>() {
            Some(BotDragItem::GroupBot { .. }) => {
                s.panel.bots.drop_hint = Some(BotDropHint::LeaveGroupToLoose);
            }
            Some(BotDragItem::TopGroup { .. } | BotDragItem::LooseBot { .. }) => {
                let after = hover.point().is_some_and(|p| p.y >= p.h * 0.5);
                s.panel.bots.drop_hint = Some(if after {
                    BotDropHint::TopAfter {
                        item: target,
                        pinned,
                    }
                } else {
                    BotDropHint::TopBefore {
                        item: target,
                        pinned,
                    }
                });
            }
            None => {}
        }
    })
    .on_payload_drop(
        move |s: &mut AppState, payload: &DragPayload, point: PointerEvent, _| {
            s.panel.bots.drop_hint = None;
            let target = BotListItem::Bot {
                id: drop_target_id.clone(),
            };
            let after = point.y >= point.h * 0.5;
            match payload.downcast_ref::<BotDragItem>() {
                Some(BotDragItem::TopGroup { id, pinned: dp }) if *dp == pinned => {
                    reorder_top_item(
                        s,
                        pinned,
                        &BotListItem::Group { id: id.clone() },
                        &target,
                        after,
                    );
                }
                Some(BotDragItem::LooseBot { id, pinned: dp })
                    if *dp == pinned && *id != drop_target_id =>
                {
                    reorder_top_item(
                        s,
                        pinned,
                        &BotListItem::Bot { id: id.clone() },
                        &target,
                        after,
                    );
                }
                Some(BotDragItem::GroupBot { bot_id, group_id }) => {
                    request_leave_or_move(s, bot_id.clone(), group_id.clone(), None, None);
                }
                _ => {}
            }
        },
    );

    if show_before {
        base = base.child(drop_bar(t, true));
    } else if show_after {
        base = base.child(drop_bar(t, false));
    }
    if selected && is_joined {
        base = base
            .child(concave_bridge(t.sheet, true).key("bridge-top"))
            .child(concave_bridge(t.sheet, false).key("bridge-bottom"));
    }
    base
}

fn group_toggle_pill(t: &Tokens, group: &Group, open: bool, count: usize) -> El {
    let gid = group.id.clone();
    row()
        .key(format!("bot-group-toggle-{}", group.id))
        .role("button")
        .label(texts::toggle_group_bots_label(
            t.lang,
            open,
            count,
            &group.name,
        ))
        .help(if open {
            texts::HIDE_GROUP_BOTS.get(t.lang)
        } else {
            texts::SHOW_GROUP_BOTS.get(t.lang)
        })
        .expanded(open)
        .h(18.0)
        .pl(1.0)
        .pr(5.0)
        .gap(2.0)
        .center_y()
        .radius(6.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .on_press(move |s: &mut AppState| {
            if !s.panel.bots.collapsed_bot_groups.remove(&gid) {
                s.panel.bots.collapsed_bot_groups.insert(gid.clone());
            }
        })
        .child(
            icon(&icons::CHEVRON_RIGHT, 14.0)
                .color(t.board.text_secondary)
                .group_color(t.board.foreground_icon_primary)
                .icon_rotation(if open {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                })
                .a11y_hidden(),
        )
        .child(
            text(count.to_string())
                .font(caption_1_regular())
                .color(t.board.text_secondary)
                .group_color(t.board.text_primary)
                .a11y_hidden(),
        )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupDropZone {
    Before,
    Into,
    After,
}

fn group_drop_zone(drag: &BotDragItem, group_pinned: bool, point: PointerEvent) -> GroupDropZone {
    match drag {
        BotDragItem::TopGroup { .. } => {
            if point.y < point.h * 0.5 {
                GroupDropZone::Before
            } else {
                GroupDropZone::After
            }
        }
        BotDragItem::LooseBot { pinned, .. } => {
            if *pinned == group_pinned {
                if point.y < point.h * 0.25 {
                    GroupDropZone::Before
                } else if point.y > point.h * 0.75 {
                    GroupDropZone::After
                } else {
                    GroupDropZone::Into
                }
            } else {
                GroupDropZone::Into
            }
        }
        BotDragItem::GroupBot { .. } => GroupDropZone::Into,
    }
}

fn group_row(
    s: &AppState,
    t: &Tokens,
    group: &Group,
    member_bots: &[&Agent],
    selected: bool,
    is_joined: bool,
) -> El {
    let agents_state = &s.client.state().agents;
    let working_bots = agents_state.group_working_bots(group);
    let member_count = member_bots.len();
    let expanded = !s.panel.bots.collapsed_bot_groups.contains(&group.id);
    let members_line = member_bots
        .iter()
        .map(|b| b.name.as_str())
        .collect::<Vec<_>>()
        .join(" · ");
    let working_summary = working_bots
        .first()
        .map(|lead| crate::shell::texts::working(t.lang, &lead.name, lead.activity.as_ref()));
    let working_sub = working_bots.first().map(|lead| {
        let is_chief_working = group.matches_chief(lead);
        let extra = working_bots.len().saturating_sub(1);
        row()
            .key(format!("bot-group-working-{}", group.id))
            .w_full()
            .min_w(0.0)
            .gap(6.0)
            .center_y()
            .child(working::agent_activity_row(
                s,
                t,
                &lead.name,
                lead.activity.as_ref(),
                true,
            ))
            .children(is_chief_working.then(|| {
                text(texts::SUPERVISOR.get(t.lang))
                    .font(sans(10.0, 500.0, 14.0, 0.0))
                    .color(t.board.accent_500)
            }))
            .children((extra > 0).then(|| {
                text(format!("+{extra}"))
                    .font(sans(10.0, 500.0, 14.0, 0.0))
                    .color(t.text_3)
            }))
    });

    let pinned = group.pinned;
    let pin_id = group.id.clone();
    let pin_el = pin_button(t, format!("bot-group-pin-{}", group.id), pinned, move |s| {
        s.client
            .send(Workspace::Agents(AgentCommand::SetGroupPinned {
                id: pin_id.clone(),
                pinned: !pinned,
            }));
    });

    let open_id = group.id.clone();
    let ctx_group = group.clone();
    let lang = t.lang;

    let item_ref = BotListItem::Group {
        id: group.id.clone(),
    };
    let show_before = s.panel.bots.drop_hint
        == Some(BotDropHint::TopBefore {
            item: item_ref.clone(),
            pinned,
        });
    let show_after = s.panel.bots.drop_hint
        == Some(BotDropHint::TopAfter {
            item: item_ref.clone(),
            pinned,
        });
    let show_into = s.panel.bots.drop_hint
        == Some(BotDropHint::IntoGroup {
            group_id: group.id.clone(),
        });

    let accept_gid = group.id.clone();
    let hover_gid = group.id.clone();
    let drop_gid = group.id.clone();

    let mut base = row()
        .key(format!("bot-group-row-{}", group.id))
        .role("button")
        .label(if let Some(ref work) = working_summary {
            format!("{}, {work}", group.name)
        } else if members_line.is_empty() {
            group.name.clone()
        } else {
            format!("{}, {members_line}", group.name)
        })
        .a11y_selected(selected)
        .w_full()
        .py(8.0)
        .pl(if selected && is_joined {
            14.0
        } else if is_joined {
            12.0
        } else {
            10.0
        })
        .pr(8.0)
        .gap(10.0)
        .center_y()
        .corners(if selected && is_joined {
            [0.0, 14.0, 14.0, 0.0]
        } else {
            [13.0, 13.0, 13.0, 13.0]
        })
        .fill(if show_into {
            t.board.accent_500.alpha(0.10)
        } else if selected && is_joined {
            t.sheet
        } else if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .border(
            if show_into { 1.5 } else { 0.0 },
            if show_into {
                t.board.accent_500
            } else {
                Color::TRANSPARENT
            },
        )
        .hover(if selected && is_joined {
            t.sheet
        } else {
            t.hover
        })
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, -2.0, t.board.border_focus_ring)
        .child(
            el().w(46.0)
                .shrink()
                .center_y()
                .child(group_avatar_stack(s, t, group, 21.0)),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    row()
                        .w_full()
                        .min_w(0.0)
                        .gap(6.0)
                        .center_y()
                        .child(
                            text(group.name.clone())
                                .font(sans(13.0, 600.0, 17.0, -0.01))
                                .color(t.text)
                                .truncate(),
                        )
                        .children(
                            (member_count > 0)
                                .then(|| group_toggle_pill(t, group, expanded, member_count)),
                        ),
                )
                .children(working_sub)
                .children((working_summary.is_none() && !expanded && !members_line.is_empty()).then(
                    || {
                        text(members_line)
                            .font(sans(11.5, 400.0, 15.0, 0.0))
                            .color(t.text_3)
                            .truncate()
                    },
                )),
        )
        .child(pin_el)
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            let switching = !matches!(
                &s.panel.bots.joined,
                Some(JoinedSelection::BotGroup(cur)) if cur == &open_id
            );
            s.nav.drawer = None;
            s.panel.bots.open_group(open_id.clone());
            if switching {
                tx.scroll_to_bottom(crate::shell::group_chat::GROUP_SCROLL);
            }
        })
        .on_secondary_press(move |s: &mut AppState, press, tx| {
            let g = ctx_group.clone();
            let pinned_now = g.pinned;
            let entries = vec![
                ContextEntry::item("open", texts::TAB_CHAT.get(lang))
                    .icon(&icons::CHAT)
                    .symbol("bubble.left"),
                ContextEntry::item(
                    "pin",
                    if pinned_now {
                        texts::UNPIN.get(lang)
                    } else {
                        texts::PIN.get(lang)
                    },
                )
                .icon(if pinned_now {
                    &icons::PIN_FILL
                } else {
                    &icons::PIN
                })
                .symbol(if pinned_now { "pin.slash" } else { "pin" }),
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
                move |s, picked, tx| match picked {
                    "open" => {
                        s.panel.bots.open_group(g.id.clone());
                        tx.scroll_to_bottom(crate::shell::group_chat::GROUP_SCROLL);
                    }
                    "pin" => {
                        s.client
                            .send(Workspace::Agents(AgentCommand::SetGroupPinned {
                                id: g.id.clone(),
                                pinned: !pinned_now,
                            }));
                    }
                    "edit" => s.panel.bots.group_editor.open_edit(&g),
                    "delete" => {
                        if matches!(&s.panel.bots.joined, Some(JoinedSelection::BotGroup(id)) if id == &g.id)
                        {
                            s.panel.bots.close_joined();
                        }
                        s.client
                            .send(Workspace::Agents(AgentCommand::RemoveGroup { id: g.id.clone() }));
                    }
                    _ => {}
                },
                tx,
            );
        });

    base = attach_drag_lifecycle(
        base,
        BotDragItem::TopGroup {
            id: group.id.clone(),
            pinned,
        },
        group.name.clone(),
    )
    .accepts_payload(move |_: &AppState, payload: &DragPayload| {
        match payload.downcast_ref::<BotDragItem>() {
            Some(BotDragItem::TopGroup { id, pinned: dp }) => *dp == pinned && *id != accept_gid,
            Some(BotDragItem::LooseBot { .. }) => true,
            Some(BotDragItem::GroupBot { group_id, .. }) => *group_id != accept_gid,
            None => false,
        }
    })
    .on_payload_hover(move |s: &mut AppState, hover, _| {
        let target = BotListItem::Group {
            id: hover_gid.clone(),
        };
        if hover.phase() == PayloadHoverPhase::Leave {
            let matches_me = match &s.panel.bots.drop_hint {
                Some(BotDropHint::TopBefore { item, .. } | BotDropHint::TopAfter { item, .. }) => {
                    item == &target
                }
                Some(BotDropHint::IntoGroup { group_id }) => group_id == &hover_gid,
                _ => false,
            };
            if matches_me {
                s.panel.bots.drop_hint = None;
            }
            return;
        }
        let Some(drag) = hover.downcast_ref::<BotDragItem>() else {
            return;
        };
        let Some(point) = hover.point() else {
            return;
        };
        let hint = match group_drop_zone(drag, pinned, point) {
            GroupDropZone::Before => BotDropHint::TopBefore {
                item: target,
                pinned,
            },
            GroupDropZone::After => BotDropHint::TopAfter {
                item: target,
                pinned,
            },
            GroupDropZone::Into => BotDropHint::IntoGroup {
                group_id: hover_gid.clone(),
            },
        };
        s.panel.bots.drop_hint = Some(hint);
    })
    .on_payload_drop(
        move |s: &mut AppState, payload: &DragPayload, point: PointerEvent, _| {
            s.panel.bots.drop_hint = None;
            let Some(drag) = payload.downcast_ref::<BotDragItem>() else {
                return;
            };
            let target = BotListItem::Group {
                id: drop_gid.clone(),
            };
            let zone = group_drop_zone(drag, pinned, point);
            match zone {
                GroupDropZone::Before | GroupDropZone::After => {
                    let after = matches!(zone, GroupDropZone::After);
                    match drag {
                        BotDragItem::TopGroup { id, pinned: dp }
                            if *dp == pinned && *id != drop_gid =>
                        {
                            reorder_top_item(
                                s,
                                pinned,
                                &BotListItem::Group { id: id.clone() },
                                &target,
                                after,
                            );
                        }
                        BotDragItem::LooseBot { id, pinned: dp } if *dp == pinned => {
                            reorder_top_item(
                                s,
                                pinned,
                                &BotListItem::Bot { id: id.clone() },
                                &target,
                                after,
                            );
                        }
                        _ => {}
                    }
                }
                GroupDropZone::Into => match drag {
                    BotDragItem::LooseBot { id, .. } => {
                        s.panel.bots.collapsed_bot_groups.remove(&drop_gid);
                        s.client
                            .send(Workspace::Agents(AgentCommand::AssignBotToGroup {
                                bot: id.clone(),
                                group: drop_gid.clone(),
                                position: None,
                            }));
                    }
                    BotDragItem::GroupBot { bot_id, group_id } if *group_id != drop_gid => {
                        request_leave_or_move(
                            s,
                            bot_id.clone(),
                            group_id.clone(),
                            Some(drop_gid.clone()),
                            None,
                        );
                    }
                    _ => {}
                },
            }
        },
    );

    if show_before {
        base = base.child(drop_bar(t, true));
    } else if show_after {
        base = base.child(drop_bar(t, false));
    }
    if selected && is_joined {
        base = base
            .child(concave_bridge(t.sheet, true).key("bridge-top"))
            .child(concave_bridge(t.sheet, false).key("bridge-bottom"));
    }
    base
}

fn nested_group_bots(
    s: &AppState,
    t: &Tokens,
    group: &Group,
    members: &[&Agent],
    is_joined: bool,
    now: i64,
) -> El {
    let rows = members.iter().enumerate().map(|(idx, bot)| {
        let selected = matches!(
            &s.panel.bots.joined,
            Some(JoinedSelection::Bot(id)) if id == &bot.id
        ) && (s.panel.bots.joined_source_group.is_none()
            || s.panel.bots.joined_source_group.as_deref() == Some(group.id.as_str()));
        nested_bot_row(s, t, group, bot, idx, selected, is_joined, now)
    });
    el().key(format!("bot-group-members-{}", group.id))
        .role("list")
        .label(group.name.clone())
        .w_full()
        .pb(4.0)
        .child(
            el().w(1.0)
                .fill(t.board.separator_border)
                .pin(Some(22.0), Some(2.0), None, Some(6.0))
                .a11y_hidden(),
        )
        .child(col().w_full().pl(26.0).gap(2.0).children(rows))
}

#[allow(clippy::too_many_arguments)]
fn nested_bot_row(
    s: &AppState,
    t: &Tokens,
    group: &Group,
    bot: &Agent,
    member_index: usize,
    selected: bool,
    is_joined: bool,
    now: i64,
) -> El {
    let paused = bot.is_bot_paused();
    let is_supervisor = group.matches_chief(bot);
    let is_working = working::is_agent_working(bot);
    let next_label = s
        .client
        .state()
        .agents
        .next_task_for_bot(&bot.id)
        .map(|task| texts::format_next_task_compact(t.lang, task, now));
    let sub_line = if is_working {
        Some(
            el().key(format!("group-bot-working-{}-{}", group.id, bot.id))
                .w_full()
                .min_w(0.0)
                .child(working::agent_activity_row(
                    s,
                    t,
                    &bot.name,
                    bot.activity.as_ref(),
                    true,
                )),
        )
    } else {
        next_label
            .as_deref()
            .map(|label| next_task_subtitle(t, &bot.id, Some(&group.id), label))
    };

    let ring_bg = if selected && is_joined {
        t.sheet
    } else if selected {
        opaque_over(t.selected, t.sheet)
    } else if is_joined {
        t.rail
    } else {
        t.sheet
    };

    let open_id = bot.id.clone();
    let open_gid = group.id.clone();
    let ctx_bot = bot.clone();
    let ctx_gid = group.id.clone();
    let lang = t.lang;

    let show_before = s.panel.bots.drop_hint
        == Some(BotDropHint::GroupMemberBefore {
            group_id: group.id.clone(),
            bot_id: bot.id.clone(),
        });
    let show_after = s.panel.bots.drop_hint
        == Some(BotDropHint::GroupMemberAfter {
            group_id: group.id.clone(),
            bot_id: bot.id.clone(),
        });

    let accept_gid = group.id.clone();
    let accept_bid = bot.id.clone();
    let hover_gid = group.id.clone();
    let hover_bid = bot.id.clone();
    let drop_gid = group.id.clone();
    let drop_bid = bot.id.clone();

    let mut title_line = row().w_full().min_w(0.0).gap(6.0).center_y().child(
        text(bot.name.clone())
            .font(sans(12.5, 600.0, 17.0, -0.006))
            .color(t.text)
            .truncate(),
    );
    if is_supervisor {
        title_line = title_line.child(
            text(texts::SUPERVISOR.get(t.lang))
                .font(sans(10.5, 500.0, 14.0, 0.0))
                .color(t.board.accent_500)
                .shrink(),
        );
    }

    let mut base = row()
        .key(format!("group-bot-row-{}-{}", group.id, bot.id))
        .role("button")
        .label(match next_label {
            Some(ref sub) => format!("{}, {sub}", bot.name),
            None => bot.name.clone(),
        })
        .a11y_selected(selected)
        .w_full()
        .py(6.0)
        .pl(8.0)
        .pr(8.0)
        .gap(9.0)
        .center_y()
        .opacity(if paused { 0.65 } else { 1.0 })
        .corners([11.0, 11.0, 11.0, 11.0])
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
        .child(bot_avatar_with_dot_scoped(
            s,
            t,
            bot,
            24.0,
            ring_bg,
            Some(&group.id),
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(title_line)
                .children(sub_line),
        )
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            let switching = !matches!(
                &s.panel.bots.joined,
                Some(JoinedSelection::Bot(cur)) if cur == &open_id
            );
            s.nav.drawer = None;
            s.panel
                .bots
                .open_bot_from_group(open_id.clone(), Some(open_gid.clone()));
            if switching {
                tx.scroll_to_bottom("drawer-body");
            }
        })
        .on_secondary_press(move |s: &mut AppState, press, tx| {
            let b = ctx_bot.clone();
            let gid = ctx_gid.clone();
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
                ContextEntry::item("leave", texts::REMOVE_FROM_GROUP.get(lang))
                    .icon(&icons::CLOSE)
                    .symbol("person.badge.minus"),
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
                move |s, picked, tx| match picked {
                    "open" => {
                        s.panel.bots.open_bot(b.id.clone());
                        tx.scroll_to_bottom("drawer-body");
                    }
                    "edit" => open_edit_bot_modal(s, &b),
                    "pause" => {
                        s.client.send(Workspace::Agents(AgentCommand::SetBotPaused {
                            id: b.id.clone(),
                            paused: !paused_now,
                        }));
                    }
                    "leave" => request_leave_or_move(s, b.id.clone(), gid.clone(), None, None),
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

    base = attach_drag_lifecycle(
        base,
        BotDragItem::GroupBot {
            bot_id: bot.id.clone(),
            group_id: group.id.clone(),
        },
        bot.name.clone(),
    )
    .accepts_payload(move |_: &AppState, payload: &DragPayload| {
        match payload.downcast_ref::<BotDragItem>() {
            Some(BotDragItem::GroupBot { bot_id, group_id }) => {
                !(*group_id == accept_gid && *bot_id == accept_bid)
            }
            Some(BotDragItem::LooseBot { .. }) => true,
            _ => false,
        }
    })
    .on_payload_hover(move |s: &mut AppState, hover, _| {
        if hover.phase() == PayloadHoverPhase::Leave {
            if matches!(
                &s.panel.bots.drop_hint,
                Some(
                    BotDropHint::GroupMemberBefore { group_id, bot_id }
                        | BotDropHint::GroupMemberAfter { group_id, bot_id }
                ) if group_id == &hover_gid && bot_id == &hover_bid
            ) {
                s.panel.bots.drop_hint = None;
            }
            return;
        }
        let after = hover.point().is_some_and(|p| p.y >= p.h * 0.5);
        s.panel.bots.drop_hint = Some(if after {
            BotDropHint::GroupMemberAfter {
                group_id: hover_gid.clone(),
                bot_id: hover_bid.clone(),
            }
        } else {
            BotDropHint::GroupMemberBefore {
                group_id: hover_gid.clone(),
                bot_id: hover_bid.clone(),
            }
        });
    })
    .on_payload_drop(
        move |s: &mut AppState, payload: &DragPayload, point: PointerEvent, _| {
            s.panel.bots.drop_hint = None;
            let after = point.y >= point.h * 0.5;
            let insert_pos = if after {
                member_index + 1
            } else {
                member_index
            };
            match payload.downcast_ref::<BotDragItem>() {
                Some(BotDragItem::GroupBot { bot_id, group_id }) if *group_id == drop_gid => {
                    reorder_group_member(s, &drop_gid, bot_id, &drop_bid, after);
                }
                Some(BotDragItem::GroupBot { bot_id, group_id }) => {
                    request_leave_or_move(
                        s,
                        bot_id.clone(),
                        group_id.clone(),
                        Some(drop_gid.clone()),
                        Some(insert_pos),
                    );
                }
                Some(BotDragItem::LooseBot { id, .. }) => {
                    s.panel.bots.collapsed_bot_groups.remove(&drop_gid);
                    s.client
                        .send(Workspace::Agents(AgentCommand::AssignBotToGroup {
                            bot: id.clone(),
                            group: drop_gid.clone(),
                            position: Some(insert_pos),
                        }));
                }
                _ => {}
            }
        },
    );

    if show_before {
        base = base.child(drop_bar(t, true));
    } else if show_after {
        base = base.child(drop_bar(t, false));
    }
    base
}
