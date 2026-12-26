use mh_protocol::Command as Workspace;
use mh_protocol::agents::{Agent, Command as AgentCommand, Group, Status};
use rune::{
    Align, Color, Cursor, Cx, El, Path, ScrollSpec, Shape, Side, canvas, col, el, icon, row, text,
};

use super::{
    JoinedSelection, PanelTab, open_edit_bot_modal, open_new_bot_modal, open_new_group_modal, texts,
};
use crate::app::AppState;
use crate::avatar;
use crate::panel::list::joined_rail_width;
use crate::theme::Tokens;
use crate::ui::{self, ContextEntry, MenuItem, context_menu, icons, menu, mono, sans};

const BRIDGE_R: f32 = 14.0;

pub fn segmented_switch(s: &AppState, t: &Tokens, is_joined: bool) -> El {
    let state = &s.client.state().agents;
    let bots_count = state.bots().count() + state.bot_groups().count();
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

enum MixedItem<'a> {
    Bot(&'a Agent),
    Group(&'a Group),
}

impl MixedItem<'_> {
    fn pinned(&self) -> bool {
        match self {
            MixedItem::Bot(b) => b.is_bot_pinned(),
            MixedItem::Group(g) => g.pinned,
        }
    }
}

pub fn bots_list_pane(s: &AppState, cx: &mut Cx<AppState>, is_joined: bool) -> El {
    let t = s.tokens();
    let rail_w = joined_rail_width(cx.window_width());
    let agents_state = &s.client.state().agents;

    let mut entries: Vec<MixedItem<'_>> = Vec::new();
    for group in agents_state.bot_groups() {
        entries.push(MixedItem::Group(group));
    }
    for bot in agents_state.bots() {
        entries.push(MixedItem::Bot(bot));
    }
    // Keep pinned entries first while preserving relative order within each bucket.
    entries.sort_by_key(|item| !item.pinned());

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

    if entries.is_empty() {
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
        for item in entries {
            match item {
                MixedItem::Group(group) => {
                    let selected = matches!(
                        &s.panel.bots.joined,
                        Some(JoinedSelection::BotGroup(id)) if id == &group.id
                    );
                    scroll_items = scroll_items.child(group_row(s, &t, group, selected, is_joined));
                }
                MixedItem::Bot(bot) => {
                    let selected = matches!(
                        &s.panel.bots.joined,
                        Some(JoinedSelection::Bot(id)) if id == &bot.id
                    );
                    scroll_items = scroll_items.child(bot_row(s, &t, bot, selected, is_joined));
                }
            }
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

fn bot_row(s: &AppState, t: &Tokens, bot: &Agent, selected: bool, is_joined: bool) -> El {
    let cfg = bot.bot.as_ref();
    let role = cfg.map(|c| c.role.as_str()).unwrap_or("");
    let paused = bot.is_bot_paused();
    let pinned = bot.is_bot_pinned();

    let ring_bg = if selected && is_joined {
        t.sheet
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

    let mut base = row()
        .key(format!("bot-row-{}", bot.id))
        .role("button")
        .label(if role.is_empty() {
            bot.name.clone()
        } else {
            format!("{}, {role}", bot.name)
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
                .children((!role.is_empty()).then(|| {
                    text(role)
                        .font(sans(11.5, 400.0, 15.0, 0.0))
                        .color(t.text_3)
                        .truncate()
                })),
        )
        .child(pin_el)
        .on_press(move |s: &mut AppState| {
            s.nav.drawer = None;
            s.panel.bots.open_bot(open_id.clone());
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
                move |s, picked, _| match picked {
                    "open" => s.panel.bots.open_bot(b.id.clone()),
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

    if selected && is_joined {
        base = base
            .child(concave_bridge(t.sheet, true))
            .child(concave_bridge(t.sheet, false));
    }
    base
}

fn group_row(s: &AppState, t: &Tokens, group: &Group, selected: bool, is_joined: bool) -> El {
    let state = s.client.state();
    let members_line = group
        .members
        .iter()
        .filter_map(|id| {
            state
                .agents
                .bots()
                .find(|b| b.id == *id || b.name.eq_ignore_ascii_case(id))
                .map(|b| b.name.as_str())
        })
        .collect::<Vec<_>>()
        .join(" · ");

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

    let mut base = row()
        .key(format!("bot-group-row-{}", group.id))
        .role("button")
        .label(if members_line.is_empty() {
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
                .child(group_avatar_stack(s, group, 21.0)),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(group.name.clone())
                        .font(sans(13.0, 600.0, 17.0, -0.01))
                        .color(t.text)
                        .truncate(),
                )
                .children((!members_line.is_empty()).then(|| {
                    text(members_line)
                        .font(sans(11.5, 400.0, 15.0, 0.0))
                        .color(t.text_3)
                        .truncate()
                })),
        )
        .child(pin_el)
        .on_press(move |s: &mut AppState| {
            s.nav.drawer = None;
            s.panel.bots.open_group(open_id.clone());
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
                move |s, picked, _| match picked {
                    "open" => s.panel.bots.open_group(g.id.clone()),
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

    if selected && is_joined {
        base = base
            .child(concave_bridge(t.sheet, true))
            .child(concave_bridge(t.sheet, false));
    }
    base
}
