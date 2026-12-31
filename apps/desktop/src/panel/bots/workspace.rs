use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use mh_protocol::Command as Workspace;
use mh_protocol::agents::{
    Agent, BotInput, BotListItem, Command as AgentCommand, Group, MemorySource, Status, TaskTarget,
};
use mh_protocol::browser::Controller;
use mh_protocol::connectors::{
    Command as ConnectorCommand, Watcher, WatcherConfig, WatcherRouting, WatcherSource,
};
use mh_protocol::learning::Category;
use mh_protocol::{AgentId, UnixMs};
use rune::{
    Align, Color, Cursor, Cx, El, GrowthSpec, Icon, LineCap, Path, PointerPress, ScrollSpec, Shape,
    Side, TextEdit, Tx, canvas, col, el, icon, memo, row, spacer, text,
};

use super::pane::task_row;
use super::panel::{
    bot_avatar_with_dot, bot_avatar_with_dot_scoped, group_avatar_stack, opaque_over,
    request_leave_or_move,
};
use super::{
    BotModalSection, JoinedSelection, LearningViewTab, open_new_bot_modal, open_new_group_modal,
    texts,
};
use crate::app::AppState;
use crate::avatar;
use crate::panel::actions;
use crate::panel::drawer::{self, ChatOptions};
use crate::panel::texts as panel_texts;
use crate::panel::time;
use crate::settings::avatar_creator::{self, AvatarTarget};
use crate::shell::group_chat::{self, GroupChatOptions};
use crate::shell::{texts as shell_texts, topbar, working};
use crate::theme::Tokens;
use crate::ui::provider_picker::{self, PickerLabels, PickerSpec, TriggerStyle};
use crate::ui::{
    self, Button, ButtonKind, ButtonSize, CloseSize, ContextEntry, FieldSize, MODAL_RADIUS,
    MenuItem, Select, body_regular, close_button, context_menu, icons, menu, modal, modal_backdrop,
    modal_rail, rail_item, sans, search_field, segment, segmented_control, shadowed, switch,
    text_area, text_field,
};

const SIDEBAR_W: f32 = 296.0;
const RIGHT_SIDEBAR_W: f32 = 296.0;
const WORKSPACE_INSET: f32 = 12.0;
const CARD_GAP: f32 = 12.0;
const CARD_RADIUS: f32 = 24.0;
const CHAT_MAX_W: f32 = 860.0;
const CHAT_PX: f32 = 36.0;
const BROWSER_PREVIEW_W: f32 = 264.0;
const BROWSER_PREVIEW_H: f32 = 156.0;

fn sidebar_card(t: &Tokens, el: El) -> El {
    let card = el
        .radius(CARD_RADIUS)
        .clip_rounded(CARD_RADIUS)
        .fill(t.board.background_secondary_default)
        .border(1.0, t.board.border_button_white);
    shadowed(card, &t.board.shadow_sidebar)
}

fn workspace_card(s: &AppState, t: &Tokens, el: El) -> El {
    let card = el
        .radius(CARD_RADIUS)
        .clip_rounded(CARD_RADIUS)
        .fill(t.board.background_secondary_default);
    if s.dark() {
        card.border(1.0, Color::WHITE.alpha(0.05))
    } else {
        card
    }
}

const OVERRIDDEN_FILES: [&str; 4] = [
    "~/.claude/CLAUDE.md",
    ".claude/settings.json",
    "AGENTS.md",
    ".codex/config.toml",
];

pub fn active_selection<'a>(s: &'a AppState) -> Option<ActiveTarget<'a>> {
    let agents = &s.client.state().agents;
    match &s.panel.bots.joined {
        Some(JoinedSelection::Bot(id)) => {
            agents.bots().find(|b| b.id == *id).map(ActiveTarget::Bot)
        }
        Some(JoinedSelection::BotGroup(id)) => agents
            .bot_groups()
            .find(|g| g.id == *id)
            .map(ActiveTarget::Group),
        None => None,
    }
    .or_else(|| {
        let order = s.panel.bots.sidebar_order(agents, s.client.revision());
        order
            .pinned_bots
            .first()
            .and_then(|id| agents.bots().find(|b| b.id == *id))
            .map(ActiveTarget::Bot)
            .or_else(|| {
                order
                    .pinned_items
                    .iter()
                    .chain(order.unpinned_items.iter())
                    .find_map(|item| match item {
                        BotListItem::Bot { id } => {
                            agents.bots().find(|b| b.id == *id).map(ActiveTarget::Bot)
                        }
                        BotListItem::Group { id } => agents
                            .bot_groups()
                            .find(|g| g.id == *id)
                            .map(ActiveTarget::Group),
                    })
            })
            .or_else(|| agents.bots().next().map(ActiveTarget::Bot))
            .or_else(|| agents.bot_groups().next().map(ActiveTarget::Group))
    })
}

pub enum ActiveTarget<'a> {
    Bot(&'a Agent),
    Group(&'a Group),
}

pub fn open_bot_modal(s: &mut AppState, bot_id: &str, section: BotModalSection) {
    let Some(bot) = s
        .client
        .state()
        .agents
        .bots()
        .find(|b| b.id == bot_id)
        .cloned()
    else {
        return;
    };
    s.panel.bots.joined = Some(JoinedSelection::Bot(bot.id.clone()));
    s.panel.bots.bot_modal = Some(section);
    s.panel.bots.learning_popover = None;
    s.panel.bots.group_tasks_modal = false;
    s.panel.bots.watcher_editor.close();
    s.settings.avatar_anim.color_open = false;
    if section == BotModalSection::Rules {
        let rules = bot
            .bot
            .as_ref()
            .map(|c| c.rules.clone())
            .unwrap_or_default();
        s.panel.bots.bot_rules_draft = Some((bot.id.clone(), TextEdit::new(rules)));
    } else if section == BotModalSection::Identity {
        s.panel.bots.bot_editor.open_edit(&bot);
        s.panel.bots.bot_editor.open = false;
        let av = s.panel.bots.bot_editor.avatar.clone();
        avatar_creator::sync_avatar_state(s, &av);
    }
}

pub fn close_bot_modal(s: &mut AppState) {
    s.panel.bots.bot_modal = None;
    s.panel.bots.watcher_editor.close();
    s.settings.avatar_anim.color_open = false;
    s.panel.bots.bot_editor.provider_open = false;
    s.panel.bots.bot_editor.folder_open = false;
    s.panel.bots.editing_memory = None;
    s.panel.bots.editing_wiki_id = None;
    s.panel.bots.confirm_delete_bot = None;
    s.panel.bots.learning_popover = None;
    s.panel.bots.group_tasks_modal = false;
    avatar_creator::reset_creator_interaction(s);
}

pub fn open_group_tasks_modal(s: &mut AppState, group_id: &str) {
    if !s
        .client
        .state()
        .agents
        .bot_groups()
        .any(|g| g.id == group_id)
    {
        return;
    }
    s.panel.bots.joined = Some(JoinedSelection::BotGroup(group_id.to_owned()));
    s.panel.bots.bot_modal = None;
    s.panel.bots.group_tasks_modal = true;
}

pub fn close_group_tasks_modal(s: &mut AppState) {
    s.panel.bots.group_tasks_modal = false;
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let t = s.tokens();
    let fullscreen = s.demo_fullscreen.unwrap_or_else(|| cx.is_full_screen());
    let target = active_selection(s);
    let now = if s.panel.bots.floating_agents_open {
        let state = &s.client.state().agents;
        let idx = s.workspace_index();
        let parents: &[AgentId] = match &target {
            Some(ActiveTarget::Bot(bot)) => std::slice::from_ref(&bot.id),
            Some(ActiveTarget::Group(group)) => &group.members,
            None => &[],
        };
        let agents = parents
            .iter()
            .filter_map(|pid| idx.children_by_parent.get(pid))
            .flat_map(|indices| indices.iter().filter_map(|&i| state.agents.get(i)));
        time::ticking_now(s, cx, agents)
    } else {
        s.now_ms(cx)
    };

    let right_sidebar = if s.panel.bots.right_sidebar_open {
        match &target {
            Some(ActiveTarget::Bot(bot)) => Some(right_bot_sidebar(s, cx, &t, bot)),
            Some(ActiveTarget::Group(group)) => Some(right_group_sidebar(s, &t, group)),
            None => None,
        }
    } else {
        None
    };

    let gaps = if right_sidebar.is_some() {
        CARD_GAP * 2.0
    } else {
        CARD_GAP
    };
    let main_w = (cx.window_width()
        - WORKSPACE_INSET * 2.0
        - gaps
        - SIDEBAR_W
        - if right_sidebar.is_some() {
            RIGHT_SIDEBAR_W
        } else {
            0.0
        })
    .max(320.0);

    let sidebar_el = if s.panel.bots.sidebar_search_open {
        left_sidebar(s, &t, target.as_ref(), now).key("bots-v2-sidebar")
    } else {
        let hash = left_sidebar_hash(s, &t, target.as_ref(), now);
        memo("bots-v2-sidebar", hash, || {
            left_sidebar(s, &t, target.as_ref(), now)
        })
    };

    row()
        .key("bots-v2-workspace")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.board.background_full)
        .px(WORKSPACE_INSET)
        .pb(WORKSPACE_INSET)
        .pt(if fullscreen { WORKSPACE_INSET } else { 0.0 })
        .gap(CARD_GAP)
        .child(sidebar_el)
        .child(main_pane(s, &t, target.as_ref(), main_w, now))
        .children(right_sidebar)
}

fn left_sidebar_hash(
    s: &AppState,
    t: &Tokens,
    active: Option<&ActiveTarget<'_>>,
    now: UnixMs,
) -> u64 {
    let mut h = DefaultHasher::new();
    let revs = s.client.revs();
    s.client_epoch().hash(&mut h);
    revs.roster.hash(&mut h);
    revs.agents.hash(&mut h);
    revs.schedules.hash(&mut h);
    revs.settings.hash(&mut h);
    revs.providers.hash(&mut h);
    revs.journeys.hash(&mut h);
    match active {
        Some(ActiveTarget::Bot(b)) => {
            1u8.hash(&mut h);
            b.id.hash(&mut h);
        }
        Some(ActiveTarget::Group(g)) => {
            2u8.hash(&mut h);
            g.id.hash(&mut h);
        }
        None => 0u8.hash(&mut h),
    }
    s.panel.bots.joined_source_group.hash(&mut h);
    s.panel.bots.add_menu_open.hash(&mut h);
    s.panel.bots.sidebar_search_open.hash(&mut h);
    s.panel.bots.collapsed_bot_groups.len().hash(&mut h);
    let mut collapsed_xor = 0u64;
    for gid in &s.panel.bots.collapsed_bot_groups {
        let mut gh = DefaultHasher::new();
        gid.hash(&mut gh);
        collapsed_xor ^= gh.finish();
    }
    collapsed_xor.hash(&mut h);
    s.nav.journeys.is_some().hash(&mut h);
    s.nav.settings.is_some().hash(&mut h);
    s.shell.usage.hash(&mut h);
    let ka = s.keep_awake.status();
    ka.supported.hash(&mut h);
    ka.active.hash(&mut h);
    ka.issue.hash(&mut h);
    s.keep_awake.pending().hash(&mut h);
    now.div_euclid(60_000).hash(&mut h);
    s.dark().hash(&mut h);
    std::mem::discriminant(&t.lang).hash(&mut h);
    s.frozen_now.is_some().hash(&mut h);
    s.disconnected().hash(&mut h);
    s.client.online().hash(&mut h);
    h.finish()
}

/* ============================================================
LEFT BOTS SIDEBAR (~296px floating BoardUI card)
============================================================ */

fn bot_matches_query(bot: &Agent, query: &str) -> bool {
    let role = bot
        .bot
        .as_ref()
        .map(|c| c.role.as_str())
        .unwrap_or_default();
    bot.name.to_lowercase().contains(query)
        || role.to_lowercase().contains(query)
        || bot.folder.to_lowercase().contains(query)
}

fn group_matches_query(group: &Group, query: &str) -> bool {
    group.name.to_lowercase().contains(query)
        || group
            .project
            .as_deref()
            .is_some_and(|p| p.to_lowercase().contains(query))
}

fn left_sidebar(s: &AppState, t: &Tokens, active: Option<&ActiveTarget<'_>>, now: UnixMs) -> El {
    let agents = &s.client.state().agents;
    let query = s.panel.bots.sidebar_search.text.trim().to_lowercase();
    let searching = s.panel.bots.sidebar_search_open && !query.is_empty();
    let order = s.panel.bots.sidebar_order(agents, s.client.revision());

    let pinned_bots: Vec<&Agent> = {
        let idx = s.workspace_index();
        order
            .pinned_bots
            .iter()
            .take(3)
            .filter_map(|id| idx.agent(agents, id).filter(|b| b.is_bot()))
            .collect()
    };
    let pinned_ids: Vec<&str> = pinned_bots.iter().map(|b| b.id.as_str()).collect();

    let search_btn = el()
        .key("bots-v2-search-btn")
        .role("button")
        .label(texts::SEARCH_BOTS_BTN.get(t.lang))
        .checked(s.panel.bots.sidebar_search_open)
        .size(30.0, 30.0)
        .radius(15.0)
        .center()
        .fill(if s.panel.bots.sidebar_search_open {
            t.board.background_tertiary_hover
        } else {
            t.board.background_tertiary_default
        })
        .hover_fill(t.board.background_tertiary_hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(
            icon(&icons::SEARCH, 15.0)
                .color(t.board.foreground_icon_secondary)
                .a11y_hidden(),
        )
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.panel.bots.sidebar_search_open = !s.panel.bots.sidebar_search_open;
            if s.panel.bots.sidebar_search_open {
                tx.focus("bots-v2-search-input", false);
            } else {
                s.panel.bots.sidebar_search = TextEdit::default();
            }
        });

    let new_trigger = el()
        .key("bots-v2-new-btn")
        .role("button")
        .label(texts::NEW_BOT.get(t.lang))
        .expanded(s.panel.bots.add_menu_open)
        .size(30.0, 30.0)
        .radius(15.0)
        .center()
        .fill(if s.panel.bots.add_menu_open {
            t.board.background_tertiary_hover
        } else {
            t.board.background_tertiary_default
        })
        .hover_fill(t.board.background_tertiary_hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(
            icon(&icons::PLUS, 15.0)
                .color(t.board.foreground_icon_secondary)
                .a11y_hidden(),
        )
        .on_press(|s: &mut AppState| {
            s.panel.bots.add_menu_open = !s.panel.bots.add_menu_open;
        });

    let new_btn = if s.panel.bots.add_menu_open {
        let popup = menu(t, "bots-v2-add-menu", texts::ADD_MENU.get(t.lang))
            .w(172.0)
            .child(
                MenuItem::new("bots-v2-add-bot", texts::ADD_BOT.get(t.lang))
                    .leading(icon(&icons::NAV_CHIEF, 14.0).color(t.text_2).a11y_hidden())
                    .build(t)
                    .on_press(|s: &mut AppState| {
                        s.panel.bots.add_menu_open = false;
                        open_new_bot_modal(s);
                    }),
            )
            .child(
                MenuItem::new("bots-v2-add-group", texts::ADD_GROUP.get(t.lang))
                    .leading(icon(&icons::NAV_AGENTS, 14.0).color(t.text_2).a11y_hidden())
                    .build(t)
                    .on_press(|s: &mut AppState| {
                        s.panel.bots.add_menu_open = false;
                        open_new_group_modal(s);
                    }),
            );
        let anchored = ui::attach(
            ui::dismissable(popup, "bots-v2-new-btn", |s: &mut AppState, _| {
                s.panel.bots.add_menu_open = false;
            }),
            "bots-v2-new-btn",
            Side::Bottom,
            Align::End,
            ui::MENU_GAP,
        );
        new_trigger.portal(ui::POPOVERS, anchored)
    } else {
        new_trigger
    };

    let top_row = row()
        .key("bots-v2-sidebar-header")
        .w_full()
        .px(16.0)
        .pt(14.0)
        .pb(10.0)
        .center_y()
        .justify_between()
        .child(
            row()
                .key("bots-v2-brand")
                .center_y()
                .gap(8.0)
                .child(topbar::app_icon(s, 24.0))
                .child(
                    text(texts::BOTS.get(t.lang))
                        .key("bots-v2-title")
                        .role("heading")
                        .font(sans(15.0, 600.0, 20.0, -0.015))
                        .color(t.board.text_primary),
                ),
        )
        .child(row().gap(6.0).center_y().child(search_btn).child(new_btn));

    let search_bar = s.panel.bots.sidebar_search_open.then(|| {
        el().w_full().px(14.0).pb(10.0).child(search_field(
            t,
            "bots-v2-search-input",
            &s.panel.bots.sidebar_search,
            texts::SEARCH_BOTS.get(t.lang),
            FieldSize::Small,
            |s: &mut AppState| &mut s.panel.bots.sidebar_search,
        ))
    });

    let pinned_grid = (!searching && !pinned_bots.is_empty()).then(|| {
        let mut grid = row()
            .key("bots-v2-pinned-grid")
            .w_full()
            .px(12.0)
            .pb(12.0)
            .gap(6.0)
            .items_start();
        for bot in &pinned_bots {
            let selected = matches!(active, Some(ActiveTarget::Bot(cur)) if cur.id == bot.id)
                && s.panel.bots.joined_source_group.is_none();
            let bid = bot.id.clone();
            let ctx_bid = bot.id.clone();
            let role_short = bot
                .bot
                .as_ref()
                .map(|c| c.role.split_whitespace().next().unwrap_or(""))
                .filter(|r| !r.is_empty())
                .unwrap_or(&bot.folder);
            let ring_bg = if selected {
                opaque_over(t.selected, t.rail)
            } else {
                t.rail
            };
            grid = grid.child(
                col()
                    .key(format!("bots-v2-pin-{}", bot.id))
                    .role("button")
                    .label(bot.name.clone())
                    .checked(selected)
                    .grow(1.0)
                    .min_w(0.0)
                    .py(8.0)
                    .px(4.0)
                    .gap(5.0)
                    .items_center()
                    .radius(12.0)
                    .fill(if selected {
                        t.board.background_secondary_hover
                    } else {
                        Color::TRANSPARENT
                    })
                    .hover_fill(t.board.background_secondary_hover)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .press_on_return()
                    .focus_ring(2.0, 0.0, t.board.border_focus_ring)
                    .child(bot_avatar_with_dot(s, t, bot, 54.0, ring_bg))
                    .child(
                        text(bot.name.clone())
                            .font(sans(12.5, 500.0, 16.0, -0.008))
                            .color(t.text)
                            .truncate(),
                    )
                    .child(
                        text(if bot.is_bot_paused() {
                            texts::PAUSED.get(t.lang).to_owned()
                        } else {
                            role_short.to_owned()
                        })
                        .font(sans(10.5, 400.0, 14.0, 0.0))
                        .color(t.text_3)
                        .truncate(),
                    )
                    .on_press(move |s: &mut AppState| {
                        s.panel.bots.joined = Some(JoinedSelection::Bot(bid.clone()));
                        s.panel.bots.joined_source_group = None;
                        close_bot_modal(s);
                    })
                    .on_secondary_press(move |s: &mut AppState, press, tx| {
                        open_bot_context_menu(s, press, tx, &ctx_bid, None);
                    }),
            );
        }
        col().w_full().child(grid).child(
            el().w_full()
                .px(16.0)
                .a11y_hidden()
                .child(el().w_full().h(1.0).fill(t.guide)),
        )
    });

    let mut list_col = col()
        .key("bots-v2-list")
        .role("list")
        .label(texts::BOTS.get(t.lang))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(10.0)
        .py(8.0)
        .gap(2.0)
        .scroll(ScrollSpec::default());

    for item in order.pinned_items.iter().chain(order.unpinned_items.iter()) {
        match item {
            BotListItem::Bot { id } => {
                let Some(bot) = s.workspace_index().agent(agents, id).filter(|b| b.is_bot()) else {
                    continue;
                };
                if !searching && pinned_ids.contains(&bot.id.as_str()) {
                    continue;
                }
                if searching && !bot_matches_query(bot, &query) {
                    continue;
                }
                let selected = matches!(active, Some(ActiveTarget::Bot(cur)) if cur.id == bot.id);
                list_col = list_col.child(sidebar_bot_row(s, t, bot, selected, now));
            }
            BotListItem::Group { id } => {
                let (group, member_indices) = {
                    let idx = s.workspace_index();
                    let Some(group) = idx.group(agents, id).filter(|g| g.is_bot_group) else {
                        continue;
                    };
                    let members = idx
                        .group_members
                        .get(&group.id)
                        .cloned()
                        .unwrap_or_default();
                    (group, members)
                };
                let all_members: Vec<&Agent> = {
                    let idx = s.workspace_index();
                    order
                        .group_members
                        .get(&group.id)
                        .map(|ids| {
                            ids.iter()
                                .filter_map(|mid| idx.agent(agents, mid).filter(|b| b.is_bot()))
                                .collect()
                        })
                        .unwrap_or_else(|| {
                            member_indices
                                .iter()
                                .filter_map(|&i| agents.agents.get(i))
                                .collect()
                        })
                };
                let is_collapsed = s.panel.bots.collapsed_bot_groups.contains(&group.id);
                let (expanded, visible_members, allow_toggle): (bool, Vec<&Agent>, bool) =
                    if searching {
                        let group_matched = group_matches_query(group, &query);
                        let matching_members: Vec<&Agent> = all_members
                            .iter()
                            .copied()
                            .filter(|b| bot_matches_query(b, &query))
                            .collect();
                        if !group_matched && matching_members.is_empty() {
                            continue;
                        }
                        let has_member_matches = !matching_members.is_empty();
                        if !group_matched || (is_collapsed && has_member_matches) {
                            (true, matching_members, false)
                        } else {
                            (!is_collapsed, all_members, !has_member_matches)
                        }
                    } else {
                        (!is_collapsed, all_members, true)
                    };

                let selected =
                    matches!(active, Some(ActiveTarget::Group(cur)) if cur.id == group.id);
                list_col = list_col.child(sidebar_group_row(
                    s,
                    t,
                    group,
                    &visible_members,
                    selected,
                    expanded,
                    !visible_members.is_empty() && allow_toggle,
                ));
                if expanded && !visible_members.is_empty() {
                    list_col = list_col.child(sidebar_nested_group_bots(
                        s,
                        t,
                        group,
                        &visible_members,
                        active,
                        &pinned_ids,
                        searching,
                        now,
                    ));
                }
            }
        }
    }

    let sidebar_nav_row = |key: &str,
                           glyph: &'static Icon,
                           label: &str,
                           is_active: bool,
                           action: fn(&mut AppState)| {
        row()
            .key(key)
            .role("button")
            .label(label)
            .w_full()
            .min_h(36.0)
            .px(10.0)
            .py(4.0)
            .gap(10.0)
            .center_y()
            .radius(10.0)
            .fill(if is_active {
                t.board.background_secondary_hover
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(t.board.background_secondary_hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .press_on_return()
            .focus_ring(2.0, 0.0, t.board.border_focus_ring)
            .child(
                icon(glyph, 17.0)
                    .color(if is_active {
                        t.board.foreground_icon_primary
                    } else {
                        t.board.foreground_icon_secondary
                    })
                    .a11y_hidden(),
            )
            .child(
                text(label)
                    .font(sans(13.0, 500.0, 17.0, -0.008))
                    .color(if is_active {
                        t.board.text_primary
                    } else {
                        t.board.text_secondary
                    })
                    .truncate(),
            )
            .on_press(action)
    };

    let has_usage = topbar::has_usage(s);
    let keep_awake_btn = topbar::keep_awake(s, t);
    let utilities = (has_usage || keep_awake_btn.is_some()).then(|| {
        let halos = has_usage
            .then(|| topbar::usage_halos(s, t, now, "bots-v2-sidebar", Side::Right, Align::End));
        let bar = row()
            .key("bots-v2-sidebar-utilities")
            .w_full()
            .mt(4.0)
            .px(8.0)
            .py(6.0)
            .gap(8.0)
            .center_y()
            .radius(14.0)
            .fill(t.board.background_inner_default)
            .children(halos)
            .child(spacer())
            .children(keep_awake_btn);
        shadowed(bar, &t.board.shadow_card)
    });

    let footer = col()
        .key("bots-v2-sidebar-footer")
        .w_full()
        .px(10.0)
        .pt(6.0)
        .pb(10.0)
        .gap(2.0)
        .child(sidebar_nav_row(
            topbar::JOURNEYS,
            &icons::JOURNEYS,
            shell_texts::JOURNEYS.get(t.lang),
            s.nav.journeys.is_some(),
            topbar::toggle_journeys,
        ))
        .child(sidebar_nav_row(
            topbar::SETTINGS,
            &icons::SETTINGS,
            shell_texts::SETTINGS.get(t.lang),
            s.nav.settings.is_some(),
            topbar::toggle_settings,
        ))
        .children(utilities);

    sidebar_card(
        t,
        col()
            .role("navigation")
            .label(texts::BOTS.get(t.lang))
            .w(SIDEBAR_W)
            .shrink()
            .h_full()
            .min_h(0.0)
            .child(top_row)
            .children(search_bar)
            .children(pinned_grid)
            .child(list_col)
            .child(footer),
    )
}

const MAX_PREVIEW_CHARS: usize = 240;
const MAX_LOOKAHEAD_BYTES: usize = 1024;
const MAX_INLINE_STEPS: usize = 4096;
const PREVIEW_CACHE_LIMIT: usize = 1024;
const PREVIEW_CACHE_MAX_INPUT: usize = 4096;

thread_local! {
    static PREVIEW_CACHE: std::cell::RefCell<
        std::collections::HashMap<u64, (String, String, String)>,
    > = std::cell::RefCell::new(std::collections::HashMap::new());
}

fn preview_cache_hash(attachment_hint: &str, raw: &str) -> u64 {
    let mut h = DefaultHasher::new();
    attachment_hint.hash(&mut h);
    raw.len().hash(&mut h);
    raw.hash(&mut h);
    h.finish()
}

fn push_preview_char(out: &mut String, out_chars: &mut usize, pending_space: &mut bool, ch: char) {
    if ch.is_whitespace() {
        if !out.is_empty() {
            *pending_space = true;
        }
        return;
    }
    if *out_chars >= MAX_PREVIEW_CHARS {
        return;
    }
    if *pending_space {
        if *out_chars + 1 >= MAX_PREVIEW_CHARS {
            return;
        }
        out.push(' ');
        *out_chars += 1;
        *pending_space = false;
    }
    out.push(ch);
    *out_chars += 1;
}

fn push_preview_str(out: &mut String, out_chars: &mut usize, pending_space: &mut bool, s: &str) {
    for ch in s.chars() {
        if *out_chars >= MAX_PREVIEW_CHARS {
            break;
        }
        push_preview_char(out, out_chars, pending_space, ch);
    }
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_decode_lossy(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_owned())
}

fn file_url_basename(url: &str) -> String {
    let rest = &url[7..];
    let rest = if rest
        .as_bytes()
        .get(..10)
        .is_some_and(|p| p.eq_ignore_ascii_case(b"localhost/"))
    {
        &rest[9..]
    } else {
        rest
    };
    let path = rest.split_once('#').map_or(rest, |(p, _)| p);
    let path = path.split_once('?').map_or(path, |(p, _)| p);
    let trimmed = path.trim_end_matches(['/', '\\']);
    let raw_base = trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(if trimmed.is_empty() { "/" } else { trimmed });
    let decoded = percent_decode_lossy(raw_base);
    let decoded_trimmed = decoded.trim_end_matches(['/', '\\']);
    decoded_trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(if decoded_trimmed.is_empty() {
            "/"
        } else {
            decoded_trimmed
        })
        .to_owned()
}

fn scan_file_url_end(s: &str) -> usize {
    let mut end = 0;
    for (idx, ch) in s.char_indices() {
        if ch.is_whitespace() || matches!(ch, ')' | ']' | '>' | '"' | '\'' | '`') {
            break;
        }
        end = idx + ch.len_utf8();
    }
    while end > 7 {
        let last = s[..end].chars().next_back().unwrap_or('\0');
        if matches!(last, '.' | ',' | ';' | ':' | '!' | '?') {
            end -= last.len_utf8();
        } else {
            break;
        }
    }
    end
}

fn push_plain_with_file_urls(
    s: &str,
    out: &mut String,
    out_chars: &mut usize,
    pending_space: &mut bool,
) {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut steps = 0usize;
    while i < bytes.len() && *out_chars < MAX_PREVIEW_CHARS && steps < MAX_INLINE_STEPS {
        steps += 1;
        let rest = &s[i..];
        let prev_alnum = s[..i]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric);
        if !prev_alnum
            && rest
                .as_bytes()
                .get(..7)
                .is_some_and(|p| p.eq_ignore_ascii_case(b"file://"))
        {
            let url_end = scan_file_url_end(rest);
            if url_end > 7 {
                let base = file_url_basename(&rest[..url_end]);
                push_preview_str(out, out_chars, pending_space, &base);
                i += url_end;
                continue;
            }
        }
        let ch = rest.chars().next().unwrap_or('\0');
        push_preview_char(out, out_chars, pending_space, ch);
        i += ch.len_utf8();
    }
}

fn parse_bracket_link(s: &str) -> Option<(&str, usize)> {
    let bytes = s.as_bytes();
    if bytes.first() != Some(&b'[') {
        return None;
    }
    let limit = bytes.len().min(MAX_LOOKAHEAD_BYTES);
    let mut i = 1;
    let mut bracket_depth = 1usize;
    let mut close_bracket = None;
    while i < limit {
        match bytes[i] {
            b'\\' if i + 1 < limit => i += 2,
            b'`' => {
                let n = bytes[i..limit].iter().take_while(|&&b| b == b'`').count();
                i += n;
                if let Some(close) = find_closing_backticks(&bytes[..limit], i, n) {
                    i = close + n;
                }
            }
            b'[' => {
                bracket_depth += 1;
                i += 1;
            }
            b']' => {
                bracket_depth -= 1;
                if bracket_depth == 0 {
                    close_bracket = Some(i);
                    break;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    let close_bracket = close_bracket?;
    if bytes.get(close_bracket + 1) != Some(&b'(') {
        return None;
    }
    let paren_limit = bytes.len().min(close_bracket + 2 + MAX_LOOKAHEAD_BYTES);
    let mut j = close_bracket + 2;
    let mut paren_depth = 1usize;
    while j < paren_limit {
        match bytes[j] {
            b'\\' if j + 1 < paren_limit => j += 2,
            b'(' => {
                paren_depth += 1;
                j += 1;
            }
            b')' => {
                paren_depth -= 1;
                if paren_depth == 0 {
                    return Some((&s[1..close_bracket], j + 1));
                }
                j += 1;
            }
            _ => j += 1,
        }
    }
    None
}

fn find_closing_backticks(bytes: &[u8], start: usize, count: usize) -> Option<usize> {
    let limit = bytes.len().min(start + MAX_LOOKAHEAD_BYTES);
    let mut i = start;
    while i < limit {
        if bytes[i] == b'`' {
            let run = bytes[i..limit].iter().take_while(|&&b| b == b'`').count();
            if run == count {
                return Some(i);
            }
            i += run;
        } else {
            i += 1;
        }
    }
    None
}

fn is_thematic_break(line: &str) -> bool {
    let mut marker: Option<u8> = None;
    let mut count = 0usize;
    for b in line.bytes() {
        match b {
            b' ' | b'\t' => {}
            b'-' | b'*' | b'_' => {
                if let Some(m) = marker {
                    if m != b {
                        return false;
                    }
                } else {
                    marker = Some(b);
                }
                count += 1;
            }
            _ => return false,
        }
    }
    count >= 3
}

fn is_table_separator(line: &str) -> bool {
    let mut has_pipe = false;
    let mut has_dash = false;
    for b in line.bytes() {
        match b {
            b'|' => has_pipe = true,
            b'-' => has_dash = true,
            b':' | b' ' | b'\t' => {}
            _ => return false,
        }
    }
    has_pipe && has_dash
}

fn strip_closing_atx_hashes(line: &str) -> &str {
    let trimmed = line.trim_end_matches([' ', '\t']);
    let without_hashes = trimmed.trim_end_matches('#');
    if without_hashes.len() < trimmed.len()
        && (without_hashes.is_empty() || without_hashes.ends_with([' ', '\t']))
    {
        without_hashes.trim_end_matches([' ', '\t'])
    } else {
        trimmed
    }
}

fn strip_list_marker(line: &str) -> Option<&str> {
    let bytes = line.as_bytes();
    if bytes.len() >= 2
        && matches!(bytes[0], b'-' | b'*' | b'+')
        && matches!(bytes[1], b' ' | b'\t')
    {
        return Some(line[2..].trim_start_matches([' ', '\t']));
    }
    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0
        && digits <= 9
        && bytes.get(digits).is_some_and(|&b| b == b'.' || b == b')')
        && bytes
            .get(digits + 1)
            .is_some_and(|&b| b == b' ' || b == b'\t')
    {
        return Some(line[digits + 2..].trim_start_matches([' ', '\t']));
    }
    None
}

fn strip_task_checkbox(line: &str) -> Option<&str> {
    let bytes = line.as_bytes();
    if bytes.len() >= 3
        && bytes[0] == b'['
        && matches!(bytes[1], b' ' | b'x' | b'X')
        && bytes[2] == b']'
    {
        let rest = &line[3..];
        if rest.is_empty() || rest.starts_with([' ', '\t']) {
            return Some(rest.trim_start_matches([' ', '\t']));
        }
    }
    None
}

fn format_inline_into(
    s: &str,
    attachment_hint: &str,
    out: &mut String,
    out_chars: &mut usize,
    pending_space: &mut bool,
    depth: u8,
) {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut steps = 0usize;
    while i < bytes.len() && *out_chars < MAX_PREVIEW_CHARS && steps < MAX_INLINE_STEPS {
        steps += 1;
        let rest = &s[i..];
        match bytes[i] {
            b'\\'
                if i + 1 < bytes.len()
                    && matches!(
                        bytes[i + 1],
                        b'\\'
                            | b'*'
                            | b'_'
                            | b'`'
                            | b'['
                            | b']'
                            | b'('
                            | b')'
                            | b'#'
                            | b'+'
                            | b'-'
                            | b'.'
                            | b'!'
                            | b'>'
                            | b'~'
                            | b'|'
                    ) =>
            {
                push_preview_char(out, out_chars, pending_space, bytes[i + 1] as char);
                i += 2;
            }
            b'`' => {
                let n = bytes[i..].iter().take_while(|&&b| b == b'`').count();
                if let Some(close) = find_closing_backticks(bytes, i + n, n) {
                    let mut inner = &s[i + n..close];
                    if inner.len() >= 2
                        && inner.starts_with(' ')
                        && inner.ends_with(' ')
                        && !inner.bytes().all(|b| b == b' ')
                    {
                        inner = &inner[1..inner.len() - 1];
                    }
                    push_plain_with_file_urls(inner, out, out_chars, pending_space);
                    i = close + n;
                } else {
                    i += n;
                }
            }
            b'!' if i + 1 < bytes.len() && bytes[i + 1] == b'[' => {
                if let Some((alt, consumed)) = parse_bracket_link(&s[i + 1..]) {
                    let mut alt_clean = String::new();
                    let mut alt_chars = 0usize;
                    let mut alt_space = false;
                    if depth < 4 {
                        format_inline_into(
                            alt,
                            attachment_hint,
                            &mut alt_clean,
                            &mut alt_chars,
                            &mut alt_space,
                            depth + 1,
                        );
                    } else {
                        push_plain_with_file_urls(
                            alt,
                            &mut alt_clean,
                            &mut alt_chars,
                            &mut alt_space,
                        );
                    }
                    if alt_clean.is_empty() {
                        push_preview_str(out, out_chars, pending_space, attachment_hint);
                    } else {
                        push_preview_str(out, out_chars, pending_space, &alt_clean);
                    }
                    i += 1 + consumed;
                } else {
                    push_preview_char(out, out_chars, pending_space, '!');
                    i += 1;
                }
            }
            b'[' => {
                if let Some((label, consumed)) = parse_bracket_link(rest) {
                    if depth < 4 {
                        format_inline_into(
                            label,
                            attachment_hint,
                            out,
                            out_chars,
                            pending_space,
                            depth + 1,
                        );
                    } else {
                        push_plain_with_file_urls(label, out, out_chars, pending_space);
                    }
                    i += consumed;
                } else {
                    push_preview_char(out, out_chars, pending_space, '[');
                    i += 1;
                }
            }
            b'~' if bytes.get(i + 1) == Some(&b'~') => {
                let run = bytes[i..].iter().take_while(|&&b| b == b'~').count();
                i += run;
            }
            b'*' => {
                let run = bytes[i..].iter().take_while(|&&b| b == b'*').count();
                if run == 1 {
                    let prev_ws = s[..i].chars().next_back().is_none_or(char::is_whitespace);
                    let next_ws = s[i + 1..].chars().next().is_none_or(char::is_whitespace);
                    if prev_ws && next_ws {
                        push_preview_char(out, out_chars, pending_space, '*');
                    }
                }
                i += run;
            }
            b'_' => {
                let run = bytes[i..].iter().take_while(|&&b| b == b'_').count();
                let prev = s[..i].chars().next_back();
                let next = s[i + run..].chars().next();
                let intraword = prev.is_some_and(char::is_alphanumeric)
                    && next.is_some_and(char::is_alphanumeric);
                let isolated = run == 1
                    && prev.is_none_or(char::is_whitespace)
                    && next.is_none_or(char::is_whitespace);
                if intraword || isolated {
                    for _ in 0..run {
                        push_preview_char(out, out_chars, pending_space, '_');
                    }
                }
                i += run;
            }
            b'f' | b'F'
                if rest
                    .as_bytes()
                    .get(..7)
                    .is_some_and(|p| p.eq_ignore_ascii_case(b"file://"))
                    && !s[..i]
                        .chars()
                        .next_back()
                        .is_some_and(char::is_alphanumeric) =>
            {
                let url_end = scan_file_url_end(rest);
                if url_end > 7 {
                    let base = file_url_basename(&rest[..url_end]);
                    push_preview_str(out, out_chars, pending_space, &base);
                    i += url_end;
                } else {
                    let ch = rest.chars().next().unwrap_or('f');
                    push_preview_char(out, out_chars, pending_space, ch);
                    i += ch.len_utf8();
                }
            }
            _ => {
                let ch = rest.chars().next().unwrap_or('\0');
                push_preview_char(out, out_chars, pending_space, ch);
                i += ch.len_utf8();
            }
        }
    }
}

// Format a raw Markdown message into a clean single-line plain preview.
pub(crate) fn format_message_preview(raw: &str, attachment_hint: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let cacheable = raw.len() <= PREVIEW_CACHE_MAX_INPUT;
    let cache_key = cacheable.then(|| preview_cache_hash(attachment_hint, raw));
    if let Some(key) = cache_key
        && let Some(hit) = PREVIEW_CACHE.with(|cache| {
            cache
                .borrow()
                .get(&key)
                .filter(|(h, r, _)| h == attachment_hint && r == raw)
                .map(|(_, _, out)| out.clone())
        })
    {
        return hit;
    }
    let mut out = String::with_capacity(raw.len().min(MAX_PREVIEW_CHARS));
    let mut out_chars = 0usize;
    let mut pending_space = false;
    let mut fence: Option<(u8, usize)> = None;

    for raw_line in raw.lines() {
        if out_chars >= MAX_PREVIEW_CHARS {
            break;
        }
        let trimmed_start = raw_line.trim_start_matches([' ', '\t']);

        if let Some((fence_ch, fence_len)) = fence {
            let run = trimmed_start.bytes().take_while(|&b| b == fence_ch).count();
            if run >= fence_len
                && trimmed_start[run..]
                    .bytes()
                    .all(|b| b == b' ' || b == b'\t')
            {
                fence = None;
                continue;
            }
            if !trimmed_start.is_empty() {
                push_plain_with_file_urls(
                    trimmed_start,
                    &mut out,
                    &mut out_chars,
                    &mut pending_space,
                );
                if !out.is_empty() {
                    pending_space = true;
                }
            }
            continue;
        }

        if let Some(&first) = trimmed_start.as_bytes().first()
            && (first == b'`' || first == b'~')
        {
            let run = trimmed_start.bytes().take_while(|&b| b == first).count();
            let rest = &trimmed_start[run..];
            if run >= 3 && (first == b'~' || !rest.as_bytes().contains(&b'`')) {
                fence = Some((first, run));
                continue;
            }
        }

        if trimmed_start.is_empty() {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }

        let mut line = trimmed_start;
        while let Some(rest) = line.strip_prefix('>') {
            line = rest.trim_start_matches([' ', '\t']);
        }
        if line.is_empty() || is_thematic_break(line) || is_table_separator(line) {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }

        let hashes = line.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) {
            let after = &line[hashes..];
            if after.is_empty() || after.starts_with([' ', '\t']) {
                line = strip_closing_atx_hashes(after.trim_start_matches([' ', '\t']));
            }
        } else if let Some(after_list) = strip_list_marker(line) {
            line = after_list;
            if let Some(after_cb) = strip_task_checkbox(line) {
                line = after_cb;
            }
            let inner_hashes = line.bytes().take_while(|&b| b == b'#').count();
            if (1..=6).contains(&inner_hashes) {
                let after = &line[inner_hashes..];
                if after.is_empty() || after.starts_with([' ', '\t']) {
                    line = strip_closing_atx_hashes(after.trim_start_matches([' ', '\t']));
                }
            }
        }

        if !line.is_empty() {
            format_inline_into(
                line,
                attachment_hint,
                &mut out,
                &mut out_chars,
                &mut pending_space,
                0,
            );
            if !out.is_empty() {
                pending_space = true;
            }
        }
    }

    if let Some(key) = cache_key {
        PREVIEW_CACHE.with(|cache| {
            let mut map = cache.borrow_mut();
            if map.len() >= PREVIEW_CACHE_LIMIT {
                map.clear();
            }
            map.insert(
                key,
                (attachment_hint.to_owned(), raw.to_owned(), out.clone()),
            );
        });
    }

    out
}

pub(crate) fn bot_sidebar_preview(bot: &Agent, lang: mh_i18n::Lang) -> String {
    let attachment_hint = shell_texts::ATTACHMENT_FALLBACK.get(lang);
    for msg in bot.messages.iter().rev() {
        let formatted = format_message_preview(&msg.text, attachment_hint);
        if !formatted.is_empty() {
            return formatted;
        }
        if let Some(ac) = &msg.agent_completion {
            return texts::agent_completion_sentence(lang, ac);
        }
        if let Some(att) = msg.attachments.first() {
            let name = att.name.trim();
            return if name.is_empty() {
                attachment_hint.to_owned()
            } else {
                name.to_owned()
            };
        }
    }
    if let Some(role) = bot
        .bot
        .as_ref()
        .map(|c| c.role.trim())
        .filter(|r| !r.is_empty())
    {
        return role.to_owned();
    }
    bot.folder.clone()
}

fn sidebar_bot_row(s: &AppState, t: &Tokens, bot: &Agent, selected: bool, now: UnixMs) -> El {
    let bid = bot.id.clone();
    let ctx_bid = bot.id.clone();
    let preview = bot_sidebar_preview(bot, t.lang);
    let next_task = s
        .workspace_index()
        .next_task(&s.client.state().agents, &bot.id)
        .map(|task| texts::format_next_task_compact(t.lang, task, now));
    let paused = bot.is_bot_paused();
    let label = match next_task.as_deref() {
        Some(next) => format!("{}, {next}", bot.name),
        None => bot.name.clone(),
    };

    let ring_bg = if selected {
        opaque_over(t.selected, t.rail)
    } else {
        t.rail
    };

    row()
        .key(format!("bots-v2-row-{}", bot.id))
        .role("button")
        .label(label)
        .checked(selected)
        .w_full()
        .px(10.0)
        .py(8.0)
        .gap(10.0)
        .center_y()
        .radius(10.0)
        .fill(if selected {
            t.board.background_secondary_hover
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(t.board.background_secondary_hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(
            el().w(44.0)
                .shrink()
                .center_y()
                .child(bot_avatar_with_dot(s, t, bot, 34.0, ring_bg)),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .justify_between()
                        .child(
                            text(bot.name.clone())
                                .font(sans(13.0, 500.0, 17.0, -0.008))
                                .color(t.text)
                                .truncate(),
                        )
                        .children(paused.then(|| {
                            text(texts::PAUSED.get(t.lang))
                                .font(sans(10.5, 400.0, 14.0, 0.0))
                                .color(t.text_3)
                                .shrink()
                        })),
                )
                .children((!preview.is_empty()).then(|| {
                    text(preview)
                        .key(format!("bots-v2-row-preview-{}", bot.id))
                        .font(sans(11.5, 400.0, 15.0, 0.0))
                        .color(t.text_2)
                        .truncate()
                }))
                .children(next_task.map(|next| {
                    row()
                        .key(format!("bots-v2-row-next-task-{}", bot.id))
                        .w_full()
                        .min_w(0.0)
                        .gap(4.0)
                        .center_y()
                        .child(
                            icon(&icons::CLOCK, 11.0)
                                .color(t.text_3)
                                .shrink()
                                .a11y_hidden(),
                        )
                        .child(
                            text(next)
                                .font(sans(11.0, 400.0, 15.0, 0.0))
                                .color(t.text_3)
                                .truncate(),
                        )
                })),
        )
        .on_press(move |s: &mut AppState| {
            s.panel.bots.joined = Some(JoinedSelection::Bot(bid.clone()));
            s.panel.bots.joined_source_group = None;
            close_bot_modal(s);
        })
        .on_secondary_press(move |s: &mut AppState, press, tx| {
            open_bot_context_menu(s, press, tx, &ctx_bid, None);
        })
}

pub(crate) fn preview_bot_context_menu(
    s: &mut AppState,
    bot_id: &str,
    x: f32,
    y: f32,
    open_submenu: Option<usize>,
) {
    let Some((entries, _)) = build_bot_context_menu(s, bot_id, None) else {
        return;
    };
    s.context_menu = Some(crate::ui::ContextMenuState {
        x,
        y,
        entries,
        open_submenu,
        on_pick: Rc::new(|_, _, _| {}),
    });
}

fn build_bot_context_menu(
    s: &AppState,
    bot_id: &str,
    source_group: Option<&str>,
) -> Option<(Vec<ContextEntry>, crate::ui::context_menu::ContextHandler)> {
    let agents = &s.client.state().agents;
    let bot = agents.bots().find(|b| b.id == bot_id).cloned()?;
    let lang = s.tokens().lang;
    let pinned_now = bot.is_bot_pinned();
    let paused_now = bot.is_bot_paused();

    let current_groups: Vec<(String, String)> = agents
        .bot_groups()
        .filter(|g| agents.bot_belongs_to_group(g, &bot))
        .map(|g| (g.id.clone(), g.name.clone()))
        .collect();
    let other_groups: Vec<(String, String)> = agents
        .bot_groups()
        .filter(|g| !agents.bot_belongs_to_group(g, &bot))
        .map(|g| (g.id.clone(), g.name.clone()))
        .collect();

    let explicit_source = source_group.map(str::to_owned);
    let move_source_group = explicit_source
        .clone()
        .or_else(|| (current_groups.len() == 1).then(|| current_groups[0].0.clone()));

    let mut entries = vec![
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
    ];

    if !other_groups.is_empty() {
        let group_label = if move_source_group.is_some() {
            texts::MOVE_TO_GROUP.get(lang)
        } else {
            texts::ADD_TO_GROUP.get(lang)
        };
        let sub_entries: Vec<ContextEntry> = other_groups
            .iter()
            .map(|(gid, gname)| {
                ContextEntry::item(format!("move-group:{gid}"), gname.clone())
                    .icon(&icons::NAV_AGENTS)
                    .symbol("person.2")
            })
            .collect();
        entries.push(
            ContextEntry::submenu("move-group", group_label, sub_entries).icon(&icons::NAV_AGENTS),
        );
    }

    if let Some(src_gid) = &explicit_source {
        entries.push(
            ContextEntry::item(
                format!("leave-group:{src_gid}"),
                texts::REMOVE_FROM_GROUP.get(lang),
            )
            .icon(&icons::CLOSE)
            .symbol("person.badge.minus"),
        );
    } else if current_groups.len() == 1 {
        let (gid, _) = &current_groups[0];
        entries.push(
            ContextEntry::item(
                format!("leave-group:{gid}"),
                texts::REMOVE_FROM_GROUP.get(lang),
            )
            .icon(&icons::CLOSE)
            .symbol("person.badge.minus"),
        );
    } else if current_groups.len() > 1 {
        let sub_entries: Vec<ContextEntry> = current_groups
            .iter()
            .map(|(gid, gname)| {
                ContextEntry::item(format!("leave-group:{gid}"), gname.clone())
                    .icon(&icons::CLOSE)
                    .symbol("person.badge.minus")
            })
            .collect();
        entries.push(
            ContextEntry::submenu(
                "leave-group",
                texts::REMOVE_FROM_GROUP.get(lang),
                sub_entries,
            )
            .icon(&icons::CLOSE),
        );
    }

    entries.push(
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
    );
    entries.push(
        ContextEntry::item("edit", texts::EDIT_BOT.get(lang))
            .icon(&icons::EDIT)
            .symbol("pencil"),
    );
    entries.push(ContextEntry::Separator);
    entries.push(
        ContextEntry::item("delete", texts::DELETE_BOT.get(lang))
            .icon(&icons::DELETE)
            .symbol("trash")
            .destructive(),
    );

    let bot_id = bot.id;
    let handler: crate::ui::context_menu::ContextHandler = Rc::new(move |s, picked, _tx| {
        if picked == "pin" {
            s.client.send(Workspace::Agents(AgentCommand::SetBotPinned {
                id: bot_id.clone(),
                pinned: !pinned_now,
            }));
        } else if let Some(dest_gid) = picked.strip_prefix("move-group:") {
            if let Some(src_gid) = &move_source_group {
                request_leave_or_move(
                    s,
                    bot_id.clone(),
                    src_gid.clone(),
                    Some(dest_gid.to_owned()),
                    None,
                );
            } else {
                s.panel.bots.collapsed_bot_groups.remove(dest_gid);
                s.client
                    .send(Workspace::Agents(AgentCommand::AssignBotToGroup {
                        bot: bot_id.clone(),
                        group: dest_gid.to_owned(),
                        position: None,
                    }));
            }
        } else if let Some(src_gid) = picked.strip_prefix("leave-group:") {
            request_leave_or_move(s, bot_id.clone(), src_gid.to_owned(), None, None);
        } else if picked == "pause" {
            s.client.send(Workspace::Agents(AgentCommand::SetBotPaused {
                id: bot_id.clone(),
                paused: !paused_now,
            }));
        } else if picked == "edit" {
            open_bot_modal(s, &bot_id, BotModalSection::Identity);
        } else if picked == "delete" {
            s.panel.bots.pending_delete_bot = Some(bot_id.clone());
        }
    });

    Some((entries, handler))
}

pub(super) fn open_bot_context_menu(
    s: &mut AppState,
    press: PointerPress,
    tx: &mut Tx,
    bot_id: &str,
    source_group: Option<&str>,
) {
    let Some((entries, handler)) = build_bot_context_menu(s, bot_id, source_group) else {
        return;
    };
    context_menu::open(
        s,
        press,
        entries,
        move |s, picked, tx| handler(s, picked, tx),
        tx,
    );
}

fn sidebar_group_toggle(t: &Tokens, group: &Group, open: bool) -> El {
    let gid = group.id.clone();
    let label = if open {
        texts::HIDE_GROUP_BOTS.get(t.lang)
    } else {
        texts::SHOW_GROUP_BOTS.get(t.lang)
    };
    el().key(format!("bots-v2-group-toggle-{}", group.id))
        .role("button")
        .label(label)
        .help(label)
        .expanded(open)
        .size(24.0, 24.0)
        .radius(6.0)
        .center()
        .shrink()
        .hover_fill(t.hover)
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
                .icon_rotation(if open {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                })
                .a11y_hidden(),
        )
}

#[allow(clippy::too_many_arguments)]
fn sidebar_group_row(
    s: &AppState,
    t: &Tokens,
    group: &Group,
    members: &[&Agent],
    selected: bool,
    expanded: bool,
    show_toggle: bool,
) -> El {
    let gid = group.id.clone();
    let members_line = (!expanded && !members.is_empty()).then(|| {
        members
            .iter()
            .map(|b| b.name.as_str())
            .collect::<Vec<_>>()
            .join(" · ")
    });
    let accessible_label = match &members_line {
        Some(line) => format!("{}, {line}", group.name),
        None => group.name.clone(),
    };
    row()
        .key(format!("bots-v2-group-{}", group.id))
        .role("button")
        .label(accessible_label)
        .checked(selected)
        .w_full()
        .px(10.0)
        .py(8.0)
        .gap(10.0)
        .center_y()
        .radius(10.0)
        .fill(if selected {
            t.board.background_secondary_hover
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(t.board.background_secondary_hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(
            el().w(44.0)
                .shrink()
                .center_y()
                .child(group_avatar_stack(s, t, group, 20.0)),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(group.name.clone())
                        .font(sans(13.0, 500.0, 17.0, -0.008))
                        .color(t.text)
                        .truncate(),
                )
                .children(members_line.map(|line| {
                    text(line)
                        .font(sans(11.5, 400.0, 15.0, 0.0))
                        .color(t.text_3)
                        .truncate()
                })),
        )
        .children(show_toggle.then(|| sidebar_group_toggle(t, group, expanded)))
        .on_press(move |s: &mut AppState| {
            s.panel.bots.joined = Some(JoinedSelection::BotGroup(gid.clone()));
            s.panel.bots.joined_source_group = None;
            close_bot_modal(s);
        })
}

#[allow(clippy::too_many_arguments)]
fn sidebar_nested_group_bots(
    s: &AppState,
    t: &Tokens,
    group: &Group,
    members: &[&Agent],
    active: Option<&ActiveTarget<'_>>,
    pinned_ids: &[&str],
    searching: bool,
    now: UnixMs,
) -> El {
    let rows = members.iter().map(|bot| {
        let is_active_bot = matches!(active, Some(ActiveTarget::Bot(cur)) if cur.id == bot.id);
        let in_visible_pinned_grid = !searching && pinned_ids.contains(&bot.id.as_str());
        let selected = is_active_bot
            && match s.panel.bots.joined_source_group.as_deref() {
                Some(src) => src == group.id.as_str(),
                None => !in_visible_pinned_grid,
            };
        sidebar_nested_bot_row(s, t, group, bot, selected, now)
    });
    el().key(format!("bots-v2-group-members-{}", group.id))
        .role("list")
        .label(group.name.clone())
        .w_full()
        .pb(4.0)
        .child(
            el().w(1.0)
                .fill(t.guide)
                .pin(Some(22.0), Some(2.0), None, Some(6.0))
                .a11y_hidden(),
        )
        .child(col().w_full().pl(26.0).gap(2.0).children(rows))
}

fn sidebar_nested_bot_row(
    s: &AppState,
    t: &Tokens,
    group: &Group,
    bot: &Agent,
    selected: bool,
    now: UnixMs,
) -> El {
    let bid = bot.id.clone();
    let gid = group.id.clone();
    let is_supervisor = group.matches_chief(bot);
    let paused = bot.is_bot_paused();
    let preview = bot_sidebar_preview(bot, t.lang);
    let next_task = s
        .workspace_index()
        .next_task(&s.client.state().agents, &bot.id)
        .map(|task| texts::format_next_task_compact(t.lang, task, now));

    let mut name_row = row().w_full().min_w(0.0).gap(6.0).center_y().child(
        text(bot.name.clone())
            .font(sans(12.5, 500.0, 17.0, -0.008))
            .color(t.text)
            .truncate(),
    );
    if is_supervisor {
        name_row = name_row.child(
            text(texts::SUPERVISOR.get(t.lang))
                .font(sans(10.5, 500.0, 14.0, 0.0))
                .color(t.board.accent_500)
                .shrink(),
        );
    }
    if paused {
        name_row = name_row.child(
            text(texts::PAUSED.get(t.lang))
                .font(sans(10.5, 400.0, 14.0, 0.0))
                .color(t.text_3)
                .shrink(),
        );
    }

    row()
        .key(format!("bots-v2-group-bot-{}-{}", group.id, bot.id))
        .role("button")
        .label(bot.name.clone())
        .checked(selected)
        .w_full()
        .px(8.0)
        .py(6.0)
        .gap(9.0)
        .center_y()
        .radius(10.0)
        .opacity(if paused { 0.65 } else { 1.0 })
        .fill(if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(if selected { t.selected } else { t.hover })
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(bot_avatar_with_dot_scoped(
            s,
            t,
            bot,
            26.0,
            t.rail,
            Some(&group.id),
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(name_row)
                .children((!preview.is_empty()).then(|| {
                    text(preview)
                        .key(format!("bots-v2-group-preview-{}-{}", group.id, bot.id))
                        .font(sans(11.0, 400.0, 15.0, 0.0))
                        .color(t.text_2)
                        .truncate()
                }))
                .children(next_task.map(|next| {
                    row()
                        .key(format!("bots-v2-group-next-task-{}-{}", group.id, bot.id))
                        .w_full()
                        .min_w(0.0)
                        .gap(3.0)
                        .center_y()
                        .child(
                            icon(&icons::CLOCK, 10.0)
                                .color(t.text_3)
                                .shrink()
                                .a11y_hidden(),
                        )
                        .child(
                            text(next)
                                .font(sans(10.5, 400.0, 14.0, 0.0))
                                .color(t.text_3)
                                .truncate(),
                        )
                })),
        )
        .on_press(move |s: &mut AppState| {
            s.panel.bots.joined = Some(JoinedSelection::Bot(bid.clone()));
            s.panel.bots.joined_source_group = Some(gid.clone());
            s.panel.bots.bot_modal = None;
            s.panel.bots.learning_popover = None;
            s.panel.bots.group_tasks_modal = false;
        })
}

/* ============================================================
MAIN BOT CHAT PANE (Ultra-Minimal Header + Floating Agents + Native Chat)
============================================================ */

fn main_pane(
    s: &AppState,
    t: &Tokens,
    active: Option<&ActiveTarget<'_>>,
    main_w: f32,
    now: UnixMs,
) -> El {
    let waits_at_startup = s.startup_notice.is_some() && s.client.queued().next().is_some();
    let link_notice: Option<String> = if s.link_lost && (s.disconnected() || waits_at_startup) {
        Some(match s.client.outdated() {
            Some(outdated) => outdated.text(t.lang).replace('\n', " "),
            None => shell_texts::OFFLINE.get(t.lang).into(),
        })
    } else {
        None
    };

    if !s.ready {
        return workspace_card(
            s,
            t,
            col()
                .key("bots-v2-starting")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .center()
                .px(36.0)
                .gap(10.0)
                .children(s.startup_notice.as_deref().map(|notice| {
                    text(notice.to_owned())
                        .key("bots-v2-startup-notice")
                        .role("status")
                        .font(sans(13.5, 400.0, 22.0, 0.0))
                        .color(t.muted)
                        .max_w(430.0)
                        .wrap()
                        .align(Align::Center)
                }))
                .children(link_notice.map(|notice| {
                    text(notice)
                        .key("bots-v2-startup-link-notice")
                        .role("status")
                        .font(sans(12.0, 500.0, 16.0, 0.0))
                        .color(t.text_2)
                        .max_w(430.0)
                        .wrap()
                        .align(Align::Center)
                })),
        );
    }

    let offline_banner = link_notice.map(|notice| {
        el().key("bots-v2-offline-banner")
            .w_full()
            .py(6.0)
            .px(16.0)
            .center()
            .border_sides([0.0, 0.0, 1.0, 0.0], t.board.separator_border)
            .border_layout()
            .child(
                text(notice)
                    .role("status")
                    .font(sans(12.0, 500.0, 16.0, 0.0))
                    .color(t.text_2),
            )
    });

    let Some(target) = active else {
        return workspace_card(
            s,
            t,
            col()
                .key("bots-v2-empty")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .children(offline_banner)
                .child(
                    col()
                        .key("bots-v2-empty-body")
                        .grow(1.0)
                        .w_full()
                        .center()
                        .px(36.0)
                        .gap(10.0)
                        .child(
                            text(texts::NO_BOTS.get(t.lang))
                                .font(sans(22.0, 600.0, 28.0, -0.02))
                                .color(t.text),
                        )
                        .child(
                            text(texts::NO_BOTS_ABOUT.get(t.lang))
                                .font(sans(13.5, 400.0, 21.0, 0.0))
                                .color(t.muted)
                                .max_w(420.0)
                                .wrap()
                                .align(Align::Center),
                        )
                        .child(
                            el().mt(8.0).child(
                                Button::new("bots-v2-empty-new", texts::NEW_BOT.get(t.lang))
                                    .kind(ButtonKind::Primary)
                                    .size(ButtonSize::Small)
                                    .leading_icon(&icons::PLUS)
                                    .build(t)
                                    .on_press(|s: &mut AppState| open_new_bot_modal(s)),
                            ),
                        ),
                ),
        );
    };

    let content_w = (main_w.min(CHAT_MAX_W) - 2.0 * CHAT_PX).max(280.0);

    let (header, body) = match target {
        ActiveTarget::Bot(bot) => (
            minimal_bot_header(s, t, bot, now),
            bot_chat_or_paused(s, t, bot, content_w, now),
        ),
        ActiveTarget::Group(group) => (
            minimal_group_header(s, t, group, now),
            col().w_full().grow(1.0).min_h(0.0).items_center().child(
                col().w_full().max_w(CHAT_MAX_W).grow(1.0).min_h(0.0).child(
                    group_chat::embedded_chat(
                        s,
                        t,
                        group,
                        now,
                        content_w,
                        GroupChatOptions::bot_group_v2(),
                    ),
                ),
            ),
        ),
    };

    let escape_target = match target {
        ActiveTarget::Bot(bot) => (true, bot.id.clone()),
        ActiveTarget::Group(group) => (false, group.id.clone()),
    };
    workspace_card(
        s,
        t,
        col()
            .key("bots-v2-main")
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .min_h(0.0)
            .on_escape(move |s: &mut AppState, _| {
                if escape_target.0 {
                    drawer::clear_visible_agent_reply(s, &escape_target.1);
                } else {
                    group_chat::clear_visible_group_reply(s, &escape_target.1);
                }
            })
            .children(offline_banner)
            .child(header)
            .child(body),
    )
}

fn sidebar_toggle_button(t: &Tokens, sidebar_open: bool, label: &str) -> El {
    el().key("bots-v2-sidebar-toggle")
        .role("button")
        .label(label)
        .checked(sidebar_open)
        .size(32.0, 32.0)
        .radius(8.0)
        .center()
        .fill(if sidebar_open {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(
            icon(&icons::PANEL, 17.0)
                .color(if sidebar_open { t.text } else { t.text_3 })
                .a11y_hidden(),
        )
        .on_press(|s: &mut AppState| {
            s.panel.bots.right_sidebar_open = !s.panel.bots.right_sidebar_open;
        })
}

fn minimal_bot_header(s: &AppState, t: &Tokens, bot: &Agent, now: UnixMs) -> El {
    let bot_id = bot.id.clone();
    let sidebar_open = s.panel.bots.right_sidebar_open;
    let floating_pill = floating_deployed_agents(s, t, std::slice::from_ref(&bot.id), now);

    let center_pill = shadowed(
        row()
            .key("bots-v2-head-pill")
            .role("button")
            .label(bot.name.clone())
            .min_h(34.0)
            .px(12.0)
            .py(4.0)
            .gap(8.0)
            .center_y()
            .radius(17.0)
            .fill(t.board.background_inner_default)
            .hover_fill(t.board.background_primary_hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .press_on_return()
            .focus_ring(2.0, 0.0, t.board.border_focus_ring)
            .child(bot_avatar_with_dot_scoped(
                s,
                t,
                bot,
                22.0,
                t.board.background_inner_default,
                Some("header"),
            ))
            .child(
                text(bot.name.clone())
                    .font(sans(13.5, 600.0, 18.0, -0.01))
                    .color(t.board.text_primary),
            )
            .on_press(move |s: &mut AppState| {
                open_bot_modal(s, &bot_id, BotModalSection::Identity);
            }),
        &t.board.shadow_card,
    );

    let toggle_sidebar =
        sidebar_toggle_button(t, sidebar_open, texts::OPEN_BOT_SIDEBAR.get(t.lang));

    let right_controls = row()
        .gap(8.0)
        .center_y()
        .children(floating_pill)
        .child(toggle_sidebar);

    row()
        .key("bots-v2-header")
        .w_full()
        .min_h(52.0)
        .px(16.0)
        .py(4.0)
        .center_y()
        .justify_between()
        .child(el().grow(1.0).min_w(0.0).a11y_hidden())
        .child(center_pill)
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .justify_end()
                .child(right_controls),
        )
}

fn minimal_group_header(s: &AppState, t: &Tokens, group: &Group, now: UnixMs) -> El {
    let sidebar_open = s.panel.bots.right_sidebar_open;
    let floating_pill = floating_deployed_agents(s, t, &group.members, now);
    let gid_edit = group.id.clone();
    let center_pill = shadowed(
        row()
            .key("bots-v2-group-head-pill")
            .role("button")
            .label(group.name.clone())
            .min_h(34.0)
            .px(12.0)
            .py(4.0)
            .gap(8.0)
            .center_y()
            .radius(17.0)
            .fill(t.board.background_inner_default)
            .hover_fill(t.board.background_primary_hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .press_on_return()
            .focus_ring(2.0, 0.0, t.board.border_focus_ring)
            .child(group_avatar_stack(s, t, group, 18.0))
            .child(
                text(group.name.clone())
                    .font(sans(13.5, 600.0, 18.0, -0.01))
                    .color(t.board.text_primary),
            )
            .on_press(move |s: &mut AppState| {
                if let Some(grp) = s
                    .client
                    .state()
                    .agents
                    .groups
                    .iter()
                    .find(|g| g.id == gid_edit)
                    .cloned()
                {
                    s.panel.bots.group_editor.open_edit(&grp);
                }
            }),
        &t.board.shadow_card,
    );

    let toggle_sidebar =
        sidebar_toggle_button(t, sidebar_open, texts::OPEN_GROUP_SIDEBAR.get(t.lang));

    let right_controls = row()
        .gap(8.0)
        .center_y()
        .children(floating_pill)
        .child(toggle_sidebar);

    row()
        .key("bots-v2-header")
        .w_full()
        .min_h(52.0)
        .px(16.0)
        .py(4.0)
        .center_y()
        .justify_between()
        .child(el().grow(1.0).min_w(0.0).a11y_hidden())
        .child(center_pill)
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .justify_end()
                .child(right_controls),
        )
}

fn is_agent_stopped(agent: &Agent) -> bool {
    if agent.status != Status::Failed {
        return false;
    }
    let out = agent.output.trim();
    out.eq_ignore_ascii_case("stopped") || out.eq_ignore_ascii_case("detenido")
}

fn floating_status_rank(agent: &Agent) -> u8 {
    match agent.status {
        Status::Running => 0,
        Status::Planning => 1,
        Status::Gate => 2,
        Status::Done => 3,
        Status::Failed => 4,
    }
}

fn floating_agent_status_word(lang: mh_i18n::Lang, agent: &Agent) -> &'static str {
    match agent.status {
        Status::Done => texts::AGENT_STATUS_COMPLETED.get(lang),
        Status::Running => texts::AGENT_STATUS_RUNNING.get(lang),
        Status::Planning => texts::AGENT_STATUS_PLANNING.get(lang),
        Status::Gate => texts::AGENT_STATUS_GATE.get(lang),
        Status::Failed if is_agent_stopped(agent) => texts::AGENT_STATUS_STOPPED.get(lang),
        Status::Failed => texts::AGENT_STATUS_FAILED.get(lang),
    }
}

fn floating_pill_summary_indices(
    lang: mh_i18n::Lang,
    agents: &[Agent],
    indices: &[usize],
) -> (&'static str, usize) {
    let mut active = 0usize;
    let mut gate = 0usize;
    let mut done = 0usize;
    let mut stopped = 0usize;
    let mut failed = 0usize;
    for &i in indices {
        let Some(agent) = agents.get(i) else {
            continue;
        };
        match agent.status {
            Status::Running | Status::Planning => active += 1,
            Status::Gate => gate += 1,
            Status::Done => done += 1,
            Status::Failed if is_agent_stopped(agent) => stopped += 1,
            Status::Failed => failed += 1,
        }
    }
    if active > 0 {
        (texts::FLOATING_RUNNING.get(lang), active)
    } else if gate > 0 {
        (texts::FLOATING_NEEDS_REVIEW.get(lang), gate)
    } else if done > 0 {
        (texts::floating_completed_label(lang, done), done)
    } else if stopped > 0 && failed == 0 {
        (texts::floating_stopped_label(lang, stopped), stopped)
    } else {
        let total = failed + stopped;
        (texts::floating_failed_label(lang, total), total)
    }
}

pub fn has_floating_deployed_agents(s: &AppState) -> bool {
    let Some(target) = active_selection(s) else {
        return false;
    };
    let parents: &[AgentId] = match target {
        ActiveTarget::Bot(bot) => std::slice::from_ref(&bot.id),
        ActiveTarget::Group(group) => &group.members,
    };
    let idx = s.workspace_index();
    parents.iter().any(|pid| {
        idx.children_by_parent
            .get(pid)
            .is_some_and(|c| !c.is_empty())
    })
}

fn deployed_fold_avatar<'a>(
    agent: &Agent,
    settings: &'a mh_protocol::settings::State,
) -> std::borrow::Cow<'a, mh_protocol::settings::Avatar> {
    if let Some(pid) = &agent.profile_id
        && let Some(profile) = settings.agents.iter().find(|p| &p.id == pid)
    {
        return std::borrow::Cow::Borrowed(&profile.avatar);
    }
    if let Some(profile) = settings
        .agents
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(&agent.name))
    {
        return std::borrow::Cow::Borrowed(&profile.avatar);
    }
    let shape = if avatar::FoldShape::ALL
        .iter()
        .any(|s| s.id() == agent.avatar.shape)
    {
        agent.avatar.shape.clone()
    } else {
        "pocket".to_owned()
    };
    std::borrow::Cow::Owned(mh_protocol::settings::Avatar {
        expression: "neutral".to_owned(),
        shape,
        color: agent.avatar.color.clone(),
    })
}

fn draw_state_badge_glyph(
    agent: &Agent,
    t: &Tokens,
    dark: bool,
    size: f32,
    cutout: Color,
) -> Shape {
    let inset = 1.4;
    let inner = (size - inset * 2.0).max(4.0);
    let glyph_ink = if dark {
        Color::srgb(0x111113)
    } else {
        Color::WHITE
    };
    let mut shape = Shape::new().rounded_rect([0.0, 0.0, size, size], size * 0.5, cutout);
    let circle_rect = [inset, inset, inner, inner];
    match agent.status {
        Status::Done => {
            shape = shape
                .rounded_rect(circle_rect, inner * 0.5, t.green_ring)
                .stroke_path(
                    &Path::new()
                        .move_to([inset + inner * 0.27, inset + inner * 0.53])
                        .line_to([inset + inner * 0.43, inset + inner * 0.69])
                        .line_to([inset + inner * 0.74, inset + inner * 0.35]),
                    (inner * 0.16).max(1.25),
                    LineCap::Round,
                    glyph_ink,
                );
        }
        Status::Gate => {
            shape = shape
                .rounded_rect(circle_rect, inner * 0.5, t.amber)
                .line(
                    [size * 0.5, inset + inner * 0.26],
                    [size * 0.5, inset + inner * 0.55],
                    (inner * 0.16).max(1.2),
                    LineCap::Round,
                    glyph_ink,
                )
                .rounded_rect(
                    [
                        size * 0.5 - inner * 0.09,
                        inset + inner * 0.67,
                        inner * 0.18,
                        inner * 0.18,
                    ],
                    inner * 0.09,
                    glyph_ink,
                );
        }
        Status::Failed if is_agent_stopped(agent) => {
            let sq = inner * 0.36;
            let sq_pos = (size - sq) * 0.5;
            shape = shape
                .rounded_rect(circle_rect, inner * 0.5, t.text_3)
                .rounded_rect([sq_pos, sq_pos, sq, sq], 1.0, glyph_ink);
        }
        Status::Failed => {
            let p0 = inset + inner * 0.31;
            let p1 = inset + inner * 0.69;
            let stroke = (inner * 0.15).max(1.2);
            shape = shape
                .rounded_rect(circle_rect, inner * 0.5, t.red)
                .line([p0, p0], [p1, p1], stroke, LineCap::Round, Color::WHITE)
                .line([p1, p0], [p0, p1], stroke, LineCap::Round, Color::WHITE);
        }
        Status::Running | Status::Planning => {}
    }
    shape
}

fn state_badge_icon(
    s: &AppState,
    t: &Tokens,
    agent: &Agent,
    size: f32,
    cutout: Color,
    animated: bool,
) -> El {
    if matches!(agent.status, Status::Running | Status::Planning) {
        let inset = 1.4;
        let inner = (size - inset * 2.0).max(6.0);
        let (rev, step) = s.shell.working.agent_spinner_live();
        return el()
            .size(size, size)
            .radius(size * 0.5)
            .fill(cutout)
            .center()
            .a11y_hidden()
            .child(ui::spinner_ring_live(
                t.orange_spinner,
                inner,
                1.6,
                rev,
                step,
                animated,
            ));
    }
    canvas(draw_state_badge_glyph(agent, t, s.dark(), size, cutout))
        .size(size, size)
        .shrink()
        .a11y_hidden()
}

fn agent_avatar_with_badge(
    s: &AppState,
    t: &Tokens,
    agent: &Agent,
    avatar_size: f32,
    badge_size: f32,
    cutout: Color,
    animated: bool,
) -> El {
    let slot = avatar_size + 2.0;
    let face_animated = animated && working::is_agent_working(agent);
    let fold_av = deployed_fold_avatar(agent, &s.client.state().settings);
    let face = avatar::chief_live(&fold_av, avatar_size, &s.avatar_live, face_animated);
    let badge = state_badge_icon(s, t, agent, badge_size, cutout, face_animated);
    el().size(slot, slot)
        .shrink()
        .a11y_hidden()
        .child(el().absolute(2.0, 0.0).child(face))
        .child(el().absolute(0.0, slot - badge_size).child(badge))
}

fn floating_agent_sort_key(a: &Agent) -> (u8, std::cmp::Reverse<UnixMs>, &str) {
    (
        floating_status_rank(a),
        std::cmp::Reverse(a.finished_at.unwrap_or(a.started_at)),
        a.id.as_str(),
    )
}

fn build_floating_agent_row(
    s: &AppState,
    t: &Tokens,
    agent: &Agent,
    now: UnixMs,
    total_deployed: usize,
    popover_bg: Color,
    animated: bool,
) -> El {
    let aid = agent.id.clone();
    let aid_action = agent.id.clone();
    let name_action = agent.name.clone();
    let title = {
        let trimmed = agent.task.trim();
        if trimmed.is_empty() {
            agent.name.as_str()
        } else {
            trimmed
        }
    };
    let status_word = floating_agent_status_word(t.lang, agent);
    let elapsed = time::elapsed(agent, now);
    let is_running = working::is_agent_working(agent);

    let main_btn = row()
        .key(format!("bots-v2-floating-agent-{}", agent.id))
        .role("button")
        .label(texts::floating_agent_row_a11y(title, status_word, &elapsed))
        .grow(1.0)
        .min_w(0.0)
        .gap(11.0)
        .items_start()
        .radius(8.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(el().mt(1.0).child(agent_avatar_with_badge(
            s, t, agent, 24.0, 12.0, popover_bg, animated,
        )))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(title.to_owned())
                        .font(sans(13.5, 500.0, 18.0, -0.008))
                        .color(t.text)
                        .truncate(),
                )
                .child(
                    row()
                        .gap(10.0)
                        .center_y()
                        .child(
                            text(status_word)
                                .font(sans(12.5, 400.0, 16.0, 0.0))
                                .color(t.text_3),
                        )
                        .child(
                            text(elapsed)
                                .font(sans(12.5, 400.0, 16.0, 0.0))
                                .color(t.text_3),
                        ),
                ),
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.panel.bots.floating_agents_open = false;
            s.panel.bots.floating_agents_hovered = None;
            s.panel.bots.floating_agents_focused = None;
            actions::open_agent(s, aid.clone(), tx);
        });

    let row_action = if is_running {
        el().key(format!("bots-v2-floating-agent-stop-{}", agent.id))
            .role("button")
            .label(panel_texts::stop_agent(t.lang, &agent.name))
            .help(panel_texts::STOP.get(t.lang))
            .size(24.0, 24.0)
            .mt(6.0)
            .shrink()
            .radius(6.0)
            .center()
            .hover_fill(t.selected)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .press_on_return()
            .focus_ring(2.0, 0.0, t.board.border_focus_ring)
            .group_opacity(0.0, 1.0)
            .child(icon(&icons::STOP, 11.0).color(t.text_2).a11y_hidden())
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                actions::stop(s, aid_action.clone(), tx);
            })
    } else {
        el().key(format!("bots-v2-floating-agent-close-{}", agent.id))
            .role("button")
            .label(panel_texts::close_agent(t.lang, &agent.name))
            .help(panel_texts::CLOSE.get(t.lang))
            .size(24.0, 24.0)
            .mt(6.0)
            .shrink()
            .radius(6.0)
            .center()
            .hover_fill(t.selected)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .press_on_return()
            .focus_ring(2.0, 0.0, t.board.border_focus_ring)
            .group_opacity(0.0, 1.0)
            .child(icon(&icons::CLOSE, 13.0).color(t.text_3).a11y_hidden())
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.client.send(Workspace::Agents(AgentCommand::Dismiss {
                    agent: aid_action.clone(),
                }));
                if matches!(
                    &s.nav.drawer,
                    Some(crate::app::Drawer::Inspector(cur)) if cur == &aid_action
                ) {
                    actions::close_drawer(s, tx);
                }
                if total_deployed <= 1 {
                    s.panel.bots.floating_agents_open = false;
                    s.panel.bots.floating_agents_hovered = None;
                    s.panel.bots.floating_agents_focused = None;
                }
                if s.disconnected() {
                    s.notify(panel_texts::OFFLINE.get(s.lang()), tx);
                } else {
                    s.notify(panel_texts::removing(s.lang(), &name_action), tx);
                }
            })
    };

    row()
        .key(format!("bots-v2-floating-agent-row-{}", agent.id))
        .w_full()
        .px(10.0)
        .py(9.0)
        .gap(6.0)
        .items_start()
        .radius(10.0)
        .hover_group()
        .hover_fill(t.board.dropdown_item_hover_background)
        .child(main_btn)
        .child(row_action)
}

fn floating_deployed_agents(
    s: &AppState,
    t: &Tokens,
    parent_bots: &[AgentId],
    now: UnixMs,
) -> Option<El> {
    let agents_state = &s.client.state().agents;
    let deployed_indices: Vec<usize> = {
        let idx = s.workspace_index();
        let mut out = Vec::new();
        for pid in parent_bots {
            if let Some(indices) = idx.children_by_parent.get(pid) {
                out.extend_from_slice(indices);
            }
        }
        out
    };
    if deployed_indices.is_empty() {
        return None;
    }

    let animated = s.frozen_now.is_none() && !s.disconnected();
    let open = s.panel.bots.floating_agents_open;
    let (pill_label, pill_count) =
        floating_pill_summary_indices(t.lang, &agents_state.agents, &deployed_indices);

    // Fast path when popover is closed: single O(K) pass for top 3 without sorting.
    let (top_three_indices, sorted_indices) = if !open {
        let mut top: Vec<usize> = Vec::with_capacity(4);
        for &i in &deployed_indices {
            let Some(a) = agents_state.agents.get(i) else {
                continue;
            };
            let key = floating_agent_sort_key(a);
            let pos = top
                .iter()
                .position(|&ti| key < floating_agent_sort_key(&agents_state.agents[ti]))
                .unwrap_or(top.len());
            if pos < 3 {
                top.insert(pos, i);
                if top.len() > 3 {
                    top.truncate(3);
                }
            }
        }
        (top, Vec::new())
    } else {
        let mut sorted = deployed_indices;
        sorted.sort_by(|&a, &b| {
            floating_agent_sort_key(&agents_state.agents[a])
                .cmp(&floating_agent_sort_key(&agents_state.agents[b]))
        });
        let top: Vec<usize> = sorted.iter().copied().take(3).collect();
        (top, sorted)
    };

    let pill_bg = if open {
        opaque_over(t.board.background_primary_hover, t.canvas)
    } else {
        opaque_over(t.board.background_secondary_default, t.canvas)
    };

    let shown_avatars = top_three_indices.len();
    let avatar_size = 20.0;
    let badge_size = 11.0;
    let slot = avatar_size + 2.0;
    let step_x = 15.0;
    let stack_w = slot + step_x * (shown_avatars.saturating_sub(1) as f32);
    let mut avatars = el().size(stack_w, slot).shrink().a11y_hidden();
    for (idx, &agent_idx) in top_three_indices.iter().enumerate() {
        let agent = &agents_state.agents[agent_idx];
        avatars = avatars.child(el().absolute((idx as f32) * step_x, 0.0).child(
            agent_avatar_with_badge(s, t, agent, avatar_size, badge_size, pill_bg, animated),
        ));
    }

    let trigger = row()
        .key("bots-v2-floating-agents")
        .role("button")
        .label(texts::floating_agents_a11y(t.lang, pill_label, pill_count))
        .expanded(open)
        .min_h(32.0)
        .pl(7.0)
        .pr(12.0)
        .py(4.0)
        .gap(8.0)
        .center_y()
        .radius(16.0)
        .fill(pill_bg)
        .border(
            1.0,
            if open {
                t.board.border_button_hover
            } else {
                t.board.border_button_default
            },
        )
        .border_layout()
        .hover_fill(t.board.background_primary_hover)
        .hover_border(t.board.border_button_hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(avatars)
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(
                    text(pill_label)
                        .font(sans(13.0, 500.0, 17.0, -0.008))
                        .color(t.text),
                )
                .child(
                    text(pill_count.to_string())
                        .font(sans(13.0, 400.0, 17.0, 0.0))
                        .color(t.text_3),
                ),
        )
        .on_press(|s: &mut AppState| {
            s.panel.bots.floating_agents_open = !s.panel.bots.floating_agents_open;
            if !s.panel.bots.floating_agents_open {
                s.panel.bots.floating_agents_hovered = None;
                s.panel.bots.floating_agents_focused = None;
            }
        });

    if !open {
        return Some(trigger);
    }

    let popover_bg = t.board.background_primary_default;
    let total_sorted = sorted_indices.len();
    let list = if total_sorted > 24 {
        let sorted_ids: Rc<Vec<AgentId>> = Rc::new(
            sorted_indices
                .iter()
                .map(|&i| agents_state.agents[i].id.clone())
                .collect(),
        );
        let ids_key = Rc::clone(&sorted_ids);
        let ids_build = Rc::clone(&sorted_ids);
        let list_version = (
            s.client_epoch(),
            s.client.revs().roster,
            total_sorted,
            s.dark(),
            std::mem::discriminant(&t.lang),
            animated,
        );
        let inner = col()
            .key("bots-v2-floating-agents-list")
            .w_full()
            .gap(2.0)
            .growth(GrowthSpec::default())
            .virtual_rows_version(list_version)
            .virtual_rows_key_with(
                total_sorted,
                60.0,
                move |_s: &AppState, index, emit| {
                    if let Some(id) = ids_key.get(index) {
                        emit(&format!("bots-v2-floating-agent-row-{id}"));
                    } else {
                        emit("");
                    }
                },
                move |s: &AppState, index| {
                    let Some(id) = ids_build.get(index) else {
                        return el();
                    };
                    let idx = s.workspace_index();
                    let Some(agent) = idx.agent(&s.client.state().agents, id) else {
                        return el();
                    };
                    drop(idx);
                    let t = s.tokens();
                    let elapsed_sec =
                        (agent.finished_at.unwrap_or(now) - agent.started_at).max(0) / 1000;
                    let mut h = DefaultHasher::new();
                    agent.id.hash(&mut h);
                    agent.name.hash(&mut h);
                    agent.task.hash(&mut h);
                    std::mem::discriminant(&agent.status).hash(&mut h);
                    elapsed_sec.hash(&mut h);
                    total_sorted.hash(&mut h);
                    s.dark().hash(&mut h);
                    std::mem::discriminant(&t.lang).hash(&mut h);
                    animated.hash(&mut h);
                    memo(
                        format!("bots-v2-floating-agent-row-{}", agent.id),
                        h.finish(),
                        || {
                            build_floating_agent_row(
                                s,
                                &t,
                                agent,
                                now,
                                total_sorted,
                                t.board.background_primary_default,
                                animated,
                            )
                        },
                    )
                },
            );
        col()
            .key("bots-v2-floating-agents-scroll")
            .w(356.0)
            .max_h(312.0)
            .scroll(ScrollSpec::default())
            .child(inner)
    } else {
        let mut list = col()
            .key("bots-v2-floating-agents-list")
            .w(356.0)
            .max_h(312.0)
            .gap(2.0)
            .scroll(ScrollSpec::default());
        for &i in &sorted_indices {
            let agent = &agents_state.agents[i];
            list = list.child(build_floating_agent_row(
                s,
                t,
                agent,
                now,
                total_sorted,
                popover_bg,
                animated,
            ));
        }
        list
    };

    let popup = ui::popover(
        t,
        "bots-v2-floating-agents-popover",
        texts::DEPLOYED_FLOATING.get(t.lang),
    )
    .radius(16.0)
    .padding(8.0)
    .gap(2.0)
    .child(list);
    let anchored = ui::attach(
        ui::dismissable(popup, "bots-v2-floating-agents", |s: &mut AppState, _| {
            s.panel.bots.floating_agents_open = false;
            s.panel.bots.floating_agents_hovered = None;
            s.panel.bots.floating_agents_focused = None;
        }),
        "bots-v2-floating-agents",
        Side::Bottom,
        Align::End,
        ui::POPOVER_GAP,
    );
    Some(trigger.portal(ui::POPOVERS, anchored))
}

fn bot_chat_or_paused(s: &AppState, t: &Tokens, bot: &Agent, content_w: f32, now: UnixMs) -> El {
    if bot.is_bot_paused() && bot.messages.is_empty() {
        let resume_id = bot.id.clone();
        return col()
            .key("bots-v2-paused-empty")
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .center()
            .px(36.0)
            .gap(10.0)
            .child(avatar::bot_live(
                &bot.bot_avatar(),
                64.0,
                &s.avatar_live,
                false,
                false,
            ))
            .child(
                text(bot.name.clone())
                    .font(sans(22.0, 600.0, 28.0, -0.02))
                    .color(t.text),
            )
            .child(
                text(texts::PAUSED_SUB.get(t.lang))
                    .font(sans(13.5, 400.0, 21.0, 0.0))
                    .color(t.muted)
                    .max_w(420.0)
                    .wrap()
                    .align(Align::Center),
            )
            .child(
                row()
                    .mt(8.0)
                    .gap(8.0)
                    .child(
                        Button::new("bots-v2-resume-btn", texts::RESUME_BOT.get(t.lang))
                            .kind(ButtonKind::Primary)
                            .size(ButtonSize::Small)
                            .leading_icon(&icons::PLAY_FILL)
                            .build(t)
                            .on_press(move |s: &mut AppState| {
                                s.client.send(Workspace::Agents(AgentCommand::SetBotPaused {
                                    id: resume_id.clone(),
                                    paused: false,
                                }));
                            }),
                    )
                    .child(
                        Button::new("bots-v2-paused-options", texts::OPEN_OPTIONS.get(t.lang))
                            .kind(ButtonKind::Secondary)
                            .size(ButtonSize::Small)
                            .build(t)
                            .on_press(|s: &mut AppState| {
                                s.panel.bots.right_sidebar_open = true;
                            }),
                    ),
            );
    }

    let next_task = s.client.state().agents.next_task_for_bot(&bot.id);
    let status_row = next_task.map(|task| {
        let when = task
            .next_run_at
            .or_else(|| task.schedule.next_run_at(now))
            .map(|ts| texts::format_relative_next(t.lang, ts, now, &task.schedule))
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

    let paused_banner = bot.is_bot_paused().then(|| {
        let resume_id = bot.id.clone();
        row()
            .key("bots-v2-paused-banner")
            .w_full()
            .max_w(CHAT_MAX_W)
            .px(CHAT_PX)
            .py(10.0)
            .gap(12.0)
            .center_y()
            .justify_between()
            .border_sides([0.0, 0.0, 1.0, 0.0], t.board.separator_border)
            .border_layout()
            .child(
                text(texts::PAUSED_SUB.get(t.lang))
                    .font(sans(12.5, 400.0, 18.0, 0.0))
                    .color(t.text_2)
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap(),
            )
            .child(
                Button::new(
                    "bots-v2-paused-banner-resume",
                    texts::RESUME_BOT.get(t.lang),
                )
                .kind(ButtonKind::Primary)
                .size(ButtonSize::Xs)
                .leading_icon(&icons::PLAY_FILL)
                .build(t)
                .on_press(move |s: &mut AppState| {
                    s.client.send(Workspace::Agents(AgentCommand::SetBotPaused {
                        id: resume_id.clone(),
                        paused: false,
                    }));
                }),
            )
    });

    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .children(paused_banner)
        .child(
            col()
                .w_full()
                .max_w(CHAT_MAX_W)
                .grow(1.0)
                .min_h(0.0)
                .child(drawer::embedded_chat(
                    s,
                    t,
                    bot,
                    content_w,
                    now,
                    ChatOptions::bot_v2(status_row),
                )),
        )
}

/* ============================================================
COLLAPSIBLE RIGHT BOT SIDEBAR (Browser at Top + Flat Bot Options)
============================================================ */

fn browser_session_for_bot<'a>(
    s: &'a AppState,
    bot: &Agent,
) -> Option<(AgentId, &'a mh_protocol::browser::Session)> {
    let state = s.client.state();
    if let Some(session) = state.browser.session(&bot.id) {
        return Some((bot.id.clone(), session));
    }
    let idx = s.workspace_index();
    if let Some(children) = idx.children_by_parent.get(&bot.id) {
        for &ci in children {
            if let Some(agent) = state.agents.agents.get(ci)
                && let Some(session) = state.browser.session(&agent.id)
            {
                return Some((agent.id.clone(), session));
            }
        }
    }
    None
}

fn right_bot_sidebar(s: &AppState, cx: &mut Cx<AppState>, t: &Tokens, bot: &Agent) -> El {
    let state = s.client.state();
    let browser = browser_session_for_bot(s, bot);

    let browser_expand = browser.as_ref().map(|(aid, _)| {
        let aid = aid.clone();
        el().key("bots-v2-browser-expand")
            .role("button")
            .label(texts::EXPAND_BROWSER.get(t.lang))
            .size(24.0, 24.0)
            .radius(6.0)
            .center()
            .hover_fill(t.hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .press_on_return()
            .child(icon(&icons::EXPAND, 13.0).color(t.text_3).a11y_hidden())
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                actions::open_browser(s, aid.clone(), tx);
            })
    });

    let browser_url = browser
        .as_ref()
        .map(|(_, sess)| sess.url.clone())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| texts::BROWSER_NO_URL.get(t.lang).to_owned());

    let browser_viewport = if let Some((aid, _)) = &browser {
        el().key("bots-v2-browser-viewport")
            .w(BROWSER_PREVIEW_W)
            .h(BROWSER_PREVIEW_H)
            .radius(12.0)
            .clip_rounded(12.0)
            .fill(t.board.background_full)
            .child(crate::panel::browser::preview(
                s,
                aid,
                BROWSER_PREVIEW_W,
                BROWSER_PREVIEW_H,
                cx,
            ))
    } else {
        col()
            .key("bots-v2-browser-idle")
            .w(BROWSER_PREVIEW_W)
            .h(120.0)
            .px(16.0)
            .gap(6.0)
            .center()
            .radius(12.0)
            .fill(t.board.background_inner_default)
            .child(icon(&icons::GLOBE, 18.0).color(t.text_3).a11y_hidden())
            .child(
                text(texts::BROWSER_IDLE.get(t.lang))
                    .font(sans(11.5, 400.0, 16.0, 0.0))
                    .color(t.text_3)
                    .wrap()
                    .align(Align::Center),
            )
    };

    let browser_control = browser.as_ref().map(|(aid, sess)| {
        let aid = aid.clone();
        let in_control = sess.controller == Controller::Owner;
        Button::new(
            "bots-v2-browser-control",
            if in_control {
                texts::RELEASE_CONTROL.get(t.lang)
            } else {
                texts::TAKE_CONTROL.get(t.lang)
            },
        )
        .kind(if in_control {
            ButtonKind::Primary
        } else {
            ButtonKind::Secondary
        })
        .size(ButtonSize::Xs)
        .leading_icon(&icons::POINTER)
        .build(t)
        .on_press(move |s: &mut AppState| {
            actions::toggle_control(s, aid.clone());
        })
    });

    let browser_section = col()
        .key("bots-v2-browser-section")
        .w_full()
        .px(16.0)
        .pt(14.0)
        .pb(14.0)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(
                    text(texts::BROWSER_HEAD.get(t.lang))
                        .font(sans(10.5, 600.0, 14.0, 0.06))
                        .color(t.text_3),
                )
                .children(browser_expand),
        )
        .child(
            row()
                .w_full()
                .h(26.0)
                .px(8.0)
                .gap(6.0)
                .center_y()
                .radius(7.0)
                .fill(t.chip)
                .child(icon(&icons::GLOBE, 12.0).color(t.text_3).a11y_hidden())
                .child(
                    text(browser_url)
                        .font(sans(11.0, 400.0, 14.0, 0.0))
                        .color(t.text_2)
                        .truncate(),
                ),
        )
        .child(browser_viewport)
        .children(browser_control);

    let tasks_count = state.agents.tasks_for_bot(&bot.id).count();
    let watchers_count = state
        .connectors
        .watchers
        .iter()
        .filter(|w| w.bot_id.as_deref() == Some(bot.id.as_str()))
        .count();
    let learning_count = bot
        .bot
        .as_ref()
        .map_or(0, |cfg| cfg.memories.len() + cfg.wiki.len());
    let override_meta = if bot.bot.as_ref().is_none_or(|c| c.override_local_setup) {
        texts::OVERRIDE_ON.get(t.lang)
    } else {
        texts::OVERRIDE_OFF.get(t.lang)
    };
    let bot_provider_info = state
        .providers
        .providers
        .iter()
        .find(|p| ui::canonical_provider_id(&p.id) == ui::canonical_provider_id(&bot.provider));
    let model_info = bot
        .model
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(|m| ui::model_display(bot_provider_info, m));
    let model_meta = model_info
        .as_ref()
        .map(|m| m.name.clone())
        .unwrap_or_else(|| ui::provider_label(&bot.provider));
    let model_tooltip = model_info.map(|m| m.full);

    let option_row =
        |key: &str, glyph: &'static Icon, label: &str, meta: String, section: BotModalSection| {
            let bot_id = bot.id.clone();
            row()
                .key(key)
                .role("button")
                .label(label)
                .w_full()
                .h(38.0)
                .px(10.0)
                .gap(10.0)
                .center_y()
                .radius(10.0)
                .hover_fill(t.board.background_secondary_hover)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .press_on_return()
                .focus_ring(2.0, 0.0, t.board.border_focus_ring)
                .child(icon(glyph, 15.0).color(t.text_2).a11y_hidden())
                .child(
                    text(label)
                        .font(sans(13.0, 500.0, 17.0, -0.008))
                        .color(t.text)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    text(meta)
                        .font(sans(11.0, 400.0, 14.0, 0.0))
                        .color(t.text_3)
                        .max_w(140.0)
                        .truncate(),
                )
                .child(
                    icon(&icons::CHEVRON_RIGHT, 14.0)
                        .color(t.text_3)
                        .a11y_hidden(),
                )
                .on_press(move |s: &mut AppState| {
                    open_bot_modal(s, &bot_id, section);
                })
        };

    let options_section = col()
        .key("bots-v2-options-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(10.0)
        .py(12.0)
        .gap(2.0)
        .scroll(ScrollSpec::default())
        .child(
            el().px(6.0).pb(6.0).child(
                text(texts::BOT_OPTIONS_HEAD.get(t.lang))
                    .font(sans(10.5, 600.0, 14.0, 0.06))
                    .color(t.text_3),
            ),
        )
        .child(option_row(
            "bots-v2-opt-tasks",
            &icons::REPEAT,
            texts::OPT_TASKS.get(t.lang),
            tasks_count.to_string(),
            BotModalSection::Tasks,
        ))
        .child(option_row(
            "bots-v2-opt-watchers",
            &icons::BELL_LINE,
            texts::OPT_WATCHERS.get(t.lang),
            watchers_count.to_string(),
            BotModalSection::Watchers,
        ))
        .child(option_row(
            "bots-v2-opt-learning",
            &icons::SPARKLE,
            texts::OPT_LEARNING.get(t.lang),
            learning_count.to_string(),
            BotModalSection::Learning,
        ))
        .child(option_row(
            "bots-v2-opt-rules",
            &icons::NAV_RULES,
            texts::OPT_RULES_SHORT.get(t.lang),
            override_meta.to_owned(),
            BotModalSection::Rules,
        ))
        .child({
            let row = option_row(
                "bots-v2-opt-identity",
                &icons::NAV_CHIEF,
                texts::OPT_IDENTITY_SHORT.get(t.lang),
                model_meta,
                BotModalSection::Identity,
            );
            if let Some(tip) = model_tooltip {
                row.help(tip)
            } else {
                row
            }
        });

    workspace_card(
        s,
        t,
        col()
            .key("bots-v2-right-sidebar")
            .role("complementary")
            .label(texts::OPEN_BOT_SIDEBAR.get(t.lang))
            .w(RIGHT_SIDEBAR_W)
            .shrink()
            .h_full()
            .min_h(0.0)
            .child(browser_section)
            .child(
                el().w_full()
                    .px(16.0)
                    .a11y_hidden()
                    .child(el().w_full().h(1.0).fill(t.board.separator_border)),
            )
            .child(options_section),
    )
}

fn member_avatar_with_dot(s: &AppState, t: &Tokens, bot: &Agent, size: f32, ring_bg: Color) -> El {
    let paused = bot.is_bot_paused();
    let animated =
        !paused && s.frozen_now.is_none() && !s.disconnected() && working::is_agent_working(bot);
    let dot_tone = if paused {
        ui::DotTone::Gray
    } else if bot.status == Status::Failed {
        ui::DotTone::Red
    } else if working::is_agent_working(bot) {
        ui::DotTone::Yellow
    } else {
        ui::DotTone::Green
    };
    el().size(size, size)
        .shrink()
        .child(avatar::chief_live(
            &bot.bot_avatar(),
            size,
            &s.avatar_live,
            animated,
        ))
        .child(
            el().size(9.0, 9.0)
                .radius(4.5)
                .fill(dot_tone.color(t))
                .border(1.5, ring_bg)
                .pin(None, None, Some(-1.0), Some(-1.0))
                .a11y_hidden(),
        )
}

fn right_group_sidebar(s: &AppState, t: &Tokens, group: &Group) -> El {
    let state = s.client.state();
    let tasks_count = state.agents.tasks_for_group(&group.id).count();
    let mut members: Vec<&Agent> = state.agents.group_member_bots(group);
    members.sort_by_key(|b| !group.matches_chief(b));

    let gid_tasks = group.id.clone();
    let gid_edit = group.id.clone();
    let gid_members_edit = group.id.clone();
    let project_meta = group
        .project
        .as_deref()
        .filter(|p| !p.trim().is_empty())
        .map(|p| format!("#{}", p.trim()))
        .unwrap_or_default();

    let option_row = |key: &str, glyph: &'static Icon, label: &str, meta: String| {
        row()
            .key(key)
            .role("button")
            .label(label)
            .w_full()
            .h(38.0)
            .px(10.0)
            .gap(10.0)
            .center_y()
            .radius(8.0)
            .hover_fill(t.hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .press_on_return()
            .focus_ring(2.0, 0.0, t.board.border_focus_ring)
            .child(icon(glyph, 15.0).color(t.text_2).a11y_hidden())
            .child(
                text(label)
                    .font(sans(13.0, 500.0, 17.0, -0.008))
                    .color(t.text)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .children((!meta.is_empty()).then(|| {
                text(meta)
                    .font(sans(12.0, 400.0, 15.0, 0.0))
                    .color(t.text_3)
                    .max_w(90.0)
                    .truncate()
            }))
            .child(
                icon(&icons::CHEVRON_RIGHT, 14.0)
                    .color(t.text_3)
                    .a11y_hidden(),
            )
    };

    let options_section = col()
        .key("bots-v2-group-options")
        .w_full()
        .px(10.0)
        .pt(14.0)
        .pb(12.0)
        .gap(2.0)
        .child(
            el().px(6.0).pb(6.0).child(
                text(texts::GROUP_OPTIONS_HEAD.get(t.lang))
                    .font(sans(10.5, 600.0, 14.0, 0.06))
                    .color(t.text_3),
            ),
        )
        .child(
            option_row(
                "bots-v2-group-opt-tasks",
                &icons::REPEAT,
                texts::OPT_TASKS.get(t.lang),
                tasks_count.to_string(),
            )
            .on_press(move |s: &mut AppState| {
                open_group_tasks_modal(s, &gid_tasks);
            }),
        )
        .child(
            option_row(
                "bots-v2-group-opt-edit",
                &icons::SETTINGS,
                texts::GROUP_SETTINGS.get(t.lang),
                project_meta,
            )
            .on_press(move |s: &mut AppState| {
                if let Some(grp) = s
                    .client
                    .state()
                    .agents
                    .groups
                    .iter()
                    .find(|g| g.id == gid_edit)
                    .cloned()
                {
                    s.panel.bots.group_editor.open_edit(&grp);
                }
            }),
        );

    let members_header = row()
        .w_full()
        .px(6.0)
        .pb(6.0)
        .center_y()
        .justify_between()
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(
                    text(texts::GROUP_MEMBERS_HEAD.get(t.lang))
                        .font(sans(10.5, 600.0, 14.0, 0.06))
                        .color(t.text_3),
                )
                .child(
                    text(members.len().to_string())
                        .font(sans(11.0, 400.0, 14.0, 0.0))
                        .color(t.text_3),
                ),
        )
        .child(
            el().key("bots-v2-group-members-edit")
                .role("button")
                .label(texts::EDIT_GROUP_SHORT.get(t.lang))
                .size(24.0, 24.0)
                .radius(6.0)
                .center()
                .hover_fill(t.hover)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .press_on_return()
                .focus_ring(2.0, 0.0, t.board.border_focus_ring)
                .child(icon(&icons::EDIT, 13.0).color(t.text_3).a11y_hidden())
                .on_press(move |s: &mut AppState| {
                    if let Some(grp) = s
                        .client
                        .state()
                        .agents
                        .groups
                        .iter()
                        .find(|g| g.id == gid_members_edit)
                        .cloned()
                    {
                        s.panel.bots.group_editor.open_edit(&grp);
                    }
                }),
        );

    let mut members_section = col()
        .key("bots-v2-group-members")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(10.0)
        .py(12.0)
        .gap(2.0)
        .scroll(ScrollSpec::default())
        .child(members_header);

    if members.is_empty() {
        members_section = members_section.child(
            el().px(6.0).py(8.0).child(
                text(texts::NO_GROUP_MEMBERS.get(t.lang))
                    .font(sans(12.0, 400.0, 16.0, 0.0))
                    .color(t.text_3),
            ),
        );
    } else {
        for bot in members {
            let bid = bot.id.clone();
            let is_supervisor = group.matches_chief(bot);
            let sub = if bot.is_bot_paused() {
                texts::PAUSED.get(t.lang).to_owned()
            } else {
                bot.bot
                    .as_ref()
                    .map(|c| c.role.trim())
                    .filter(|r| !r.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("#{}", bot.folder))
            };
            members_section = members_section.child(
                row()
                    .key(format!("bots-v2-group-member-{}", bot.id))
                    .role("button")
                    .label(bot.name.clone())
                    .w_full()
                    .px(10.0)
                    .py(7.0)
                    .gap(10.0)
                    .center_y()
                    .radius(8.0)
                    .hover_fill(t.hover)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .press_on_return()
                    .focus_ring(2.0, 0.0, t.board.border_focus_ring)
                    .child(member_avatar_with_dot(s, t, bot, 28.0, t.rail))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(1.0)
                            .child(
                                row()
                                    .w_full()
                                    .gap(6.0)
                                    .center_y()
                                    .child(
                                        text(bot.name.clone())
                                            .font(sans(13.0, 500.0, 17.0, -0.008))
                                            .color(t.text)
                                            .truncate(),
                                    )
                                    .children(is_supervisor.then(|| {
                                        el().px(5.0)
                                            .py(1.0)
                                            .radius(4.0)
                                            .fill(t.chip)
                                            .shrink()
                                            .child(
                                                text(texts::SUPERVISOR.get(t.lang))
                                                    .font(sans(10.0, 500.0, 13.0, 0.0))
                                                    .color(t.blue),
                                            )
                                    })),
                            )
                            .child(
                                text(sub)
                                    .font(sans(11.5, 400.0, 15.0, 0.0))
                                    .color(t.text_3)
                                    .truncate(),
                            ),
                    )
                    .child(
                        icon(&icons::CHEVRON_RIGHT, 13.0)
                            .color(t.text_3)
                            .a11y_hidden(),
                    )
                    .on_press(move |s: &mut AppState| {
                        s.panel.bots.joined = Some(JoinedSelection::Bot(bid.clone()));
                        s.panel.bots.bot_modal = None;
                        s.panel.bots.group_tasks_modal = false;
                    }),
            );
        }
    }

    workspace_card(
        s,
        t,
        col()
            .key("bots-v2-right-sidebar")
            .role("complementary")
            .label(texts::OPEN_GROUP_SIDEBAR.get(t.lang))
            .w(RIGHT_SIDEBAR_W)
            .shrink()
            .h_full()
            .min_h(0.0)
            .child(options_section)
            .child(
                el().w_full()
                    .px(16.0)
                    .a11y_hidden()
                    .child(el().w_full().h(1.0).fill(t.board.separator_border)),
            )
            .child(members_section),
    )
}

/* ============================================================
SETTINGS-STYLE PER-BOT & GROUP MODALS
============================================================ */

pub fn modal_overlay(s: &AppState, cx: &mut Cx<AppState>, t: &Tokens) -> Option<El> {
    if let Some(section) = s.panel.bots.bot_modal {
        let ActiveTarget::Bot(bot) = active_selection(s)? else {
            return None;
        };
        return Some(bot_modal_overlay(s, cx, t, bot, section));
    }
    if s.panel.bots.group_tasks_modal {
        let ActiveTarget::Group(group) = active_selection(s)? else {
            return None;
        };
        return Some(group_tasks_modal_overlay(s, cx, t, group));
    }
    None
}

fn group_tasks_modal_overlay(s: &AppState, cx: &mut Cx<AppState>, t: &Tokens, group: &Group) -> El {
    let (win_w, win_h) = cx.window_size();
    let now = s.now_ms(cx);
    let tasks: Vec<_> = s.client.state().agents.tasks_for_group(&group.id).collect();
    let gid_new = group.id.clone();

    let add_btn = Button::new("group-modal-new-task", texts::NEW_TASK.get(t.lang))
        .kind(ButtonKind::Primary)
        .size(ButtonSize::Xs)
        .leading_icon(&icons::PLUS)
        .build(t)
        .on_press(move |s: &mut AppState| {
            s.panel.bots.task_editor.open_new(TaskTarget::Group {
                group_id: gid_new.clone(),
                assignees: Vec::new(),
            });
        });

    let header = row()
        .w_full()
        .pb(16.0)
        .gap(12.0)
        .items_start()
        .justify_between()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(group_avatar_stack(s, t, group, 18.0))
                        .child(
                            text(group.name.clone())
                                .font(sans(12.0, 500.0, 16.0, 0.0))
                                .color(t.text_3)
                                .truncate(),
                        ),
                )
                .child(
                    text(texts::OPT_TASKS.get(t.lang))
                        .font(sans(18.0, 600.0, 24.0, -0.02))
                        .color(t.text),
                )
                .child(
                    text(texts::GROUP_TASKS_SUB.get(t.lang))
                        .font(sans(12.5, 400.0, 18.0, 0.0))
                        .color(t.text_3)
                        .wrap(),
                ),
        )
        .child(
            row().gap(8.0).center_y().child(add_btn).child(
                close_button(
                    t,
                    "group-modal-close",
                    texts::CLOSE.get(t.lang),
                    CloseSize::Sm,
                )
                .on_press(|s: &mut AppState| close_group_tasks_modal(s)),
            ),
        );

    let list = if tasks.is_empty() {
        el().w_full().py(32.0).center().child(
            text(texts::NO_TASKS_YET.get(t.lang))
                .font(sans(12.5, 400.0, 18.0, 0.0))
                .color(t.text_3),
        )
    } else {
        col().w_full().children(
            tasks
                .into_iter()
                .enumerate()
                .map(|(i, tk)| task_row(s, t, tk, now, i > 0, true)),
        )
    };

    let body = col()
        .key("group-modal-tasks-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(28.0)
        .py(24.0)
        .scroll(ScrollSpec::default())
        .child(header)
        .child(list);

    let window = modal(t, "group-tasks-modal", group.name.clone())
        .size((win_w * 0.84).min(860.0), (win_h * 0.80).min(640.0))
        .modal_tx(true, |s: &mut AppState, _| close_group_tasks_modal(s))
        .modal_scope(crate::app::BELOW_TOPBAR)
        .on_escape(|s: &mut AppState, _| close_group_tasks_modal(s))
        .child(
            col()
                .w_full()
                .h_full()
                .clip_rounded(MODAL_RADIUS)
                .child(body),
        );

    el().key("group-tasks-modal-layer")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .child(modal_backdrop("group-tasks-modal-scrim"))
        .child(window)
}

fn bot_modal_overlay(
    s: &AppState,
    cx: &mut Cx<AppState>,
    t: &Tokens,
    bot: &Agent,
    section: BotModalSection,
) -> El {
    let (win_w, win_h) = cx.window_size();
    let now = s.now_ms(cx);

    let nav_spec = [
        (
            BotModalSection::Tasks,
            "tasks",
            texts::OPT_TASKS.get(t.lang),
            &icons::REPEAT,
        ),
        (
            BotModalSection::Watchers,
            "watchers",
            texts::OPT_WATCHERS.get(t.lang),
            &icons::BELL_LINE,
        ),
        (
            BotModalSection::Learning,
            "learning",
            texts::OPT_LEARNING.get(t.lang),
            &icons::SPARKLE,
        ),
        (
            BotModalSection::Rules,
            "rules",
            texts::OPT_RULES.get(t.lang),
            &icons::NAV_RULES,
        ),
        (
            BotModalSection::Identity,
            "identity",
            texts::OPT_IDENTITY.get(t.lang),
            &icons::NAV_CHIEF,
        ),
    ];

    let nav_items: Vec<El> = nav_spec
        .into_iter()
        .map(|(target, id, label, glyph)| {
            let bot_id = bot.id.clone();
            rail_item(
                t,
                format!("bot-modal-nav-{id}"),
                label,
                glyph,
                target == section,
            )
            .on_press(move |s: &mut AppState| open_bot_modal(s, &bot_id, target))
        })
        .collect();

    let body = match section {
        BotModalSection::Tasks => modal_tasks_page(s, t, bot, now),
        BotModalSection::Watchers => modal_watchers_page(s, t, bot),
        BotModalSection::Learning => modal_learning_page(s, t, bot, now),
        BotModalSection::Rules => modal_rules_page(s, t, bot),
        BotModalSection::Identity => modal_identity_page(s, t, bot),
    };

    let window = modal(t, "bot-options-modal", bot.name.clone())
        .size((win_w * 0.88).min(1020.0), (win_h * 0.84).min(680.0))
        .modal_tx(true, |s: &mut AppState, _| close_bot_modal(s))
        .modal_scope(crate::app::BELOW_TOPBAR)
        .on_escape(|s: &mut AppState, _| {
            if s.panel.bots.watcher_editor.open {
                s.panel.bots.watcher_editor.close();
            } else {
                close_bot_modal(s);
            }
        })
        .child(
            row()
                .w_full()
                .h_full()
                .clip_rounded(MODAL_RADIUS)
                .child(modal_rail(t, win_w, &bot.name, nav_items))
                .child(col().grow(1.0).min_w(0.0).h_full().min_h(0.0).child(body)),
        );

    el().key("bot-options-modal-layer")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .child(modal_backdrop("bot-options-modal-scrim"))
        .child(window)
}

fn page_header(t: &Tokens, title: &str, subtitle: &str, action: Option<El>) -> El {
    row()
        .w_full()
        .pb(16.0)
        .gap(12.0)
        .items_start()
        .justify_between()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(title)
                        .font(sans(18.0, 600.0, 24.0, -0.02))
                        .color(t.text),
                )
                .child(
                    text(subtitle)
                        .font(sans(12.5, 400.0, 18.0, 0.0))
                        .color(t.text_3)
                        .wrap(),
                ),
        )
        .child(
            row().gap(8.0).center_y().children(action).child(
                close_button(
                    t,
                    "bot-modal-close",
                    texts::CLOSE.get(t.lang),
                    CloseSize::Sm,
                )
                .on_press(|s: &mut AppState| close_bot_modal(s)),
            ),
        )
}

fn modal_tasks_page(s: &AppState, t: &Tokens, bot: &Agent, now: UnixMs) -> El {
    let tasks: Vec<_> = s.client.state().agents.tasks_for_bot(&bot.id).collect();
    let bot_id = bot.id.clone();
    let add_btn = Button::new("bot-modal-new-task", texts::NEW_TASK.get(t.lang))
        .kind(ButtonKind::Primary)
        .size(ButtonSize::Xs)
        .leading_icon(&icons::PLUS)
        .build(t)
        .on_press(move |s: &mut AppState| {
            s.panel.bots.task_editor.open_new(TaskTarget::Bot {
                bot_id: bot_id.clone(),
            });
        });

    let list = if tasks.is_empty() {
        el().w_full().py(32.0).center().child(
            text(texts::NO_TASKS_YET.get(t.lang))
                .font(sans(12.5, 400.0, 18.0, 0.0))
                .color(t.text_3),
        )
    } else {
        col().w_full().children(
            tasks
                .into_iter()
                .enumerate()
                .map(|(i, tk)| task_row(s, t, tk, now, i > 0, false)),
        )
    };

    col()
        .key("bot-modal-tasks-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(28.0)
        .py(24.0)
        .scroll(ScrollSpec::default())
        .child(page_header(
            t,
            texts::OPT_TASKS.get(t.lang),
            &texts::bot_tasks_sub(t.lang, &bot.name),
            Some(add_btn),
        ))
        .child(list)
}

fn modal_watchers_page(s: &AppState, t: &Tokens, bot: &Agent) -> El {
    if s.panel.bots.watcher_editor.open {
        return modal_watcher_configure(s, t, bot);
    }

    let watchers: Vec<&Watcher> = s
        .client
        .state()
        .connectors
        .watchers
        .iter()
        .filter(|w| w.bot_id.as_deref() == Some(bot.id.as_str()))
        .collect();

    let add_btn = Button::new("bot-modal-add-watcher", texts::ADD_WATCHER.get(t.lang))
        .kind(ButtonKind::Primary)
        .size(ButtonSize::Xs)
        .leading_icon(&icons::PLUS)
        .build(t)
        .on_press(|s: &mut AppState| s.panel.bots.watcher_editor.open_new());

    let content = if watchers.is_empty() {
        el().w_full().py(32.0).center().child(
            text(texts::NO_WATCHERS_BOT.get(t.lang))
                .font(sans(12.5, 400.0, 18.0, 0.0))
                .color(t.text_3),
        )
    } else {
        let mut list = col().w_full();
        for (idx, w) in watchers.iter().enumerate() {
            let w_edit = (*w).clone();
            let toggle_id = w.id.clone();
            let enabled = w.enabled;
            let eval_label = w
                .evaluator_agent
                .as_deref()
                .filter(|e| !e.is_empty())
                .unwrap_or(&w.provider);
            let meta = format!(
                "{} · {} · {}",
                texts::watcher_source_label(w.source),
                eval_label,
                texts::watcher_counts(t.lang, w.passed_count, w.filtered_count)
            );
            let mut item = col()
                .key(format!("bot-watcher-row-{}", w.id))
                .w_full()
                .py(12.0)
                .gap(8.0);
            if idx > 0 {
                item = item
                    .border_sides([1.0, 0.0, 0.0, 0.0], t.board.separator_border)
                    .border_layout();
            }
            item = item.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(12.0)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(w.name.clone())
                                    .font(sans(13.5, 600.0, 18.0, -0.01))
                                    .color(t.text),
                            )
                            .child(
                                text(meta)
                                    .font(sans(11.5, 400.0, 16.0, 0.0))
                                    .color(t.text_3),
                            ),
                    )
                    .child(
                        Button::new(
                            format!("bot-watcher-cfg-{}", w.id),
                            texts::CONFIGURE.get(t.lang),
                        )
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Xs)
                        .build(t)
                        .on_press(move |s: &mut AppState| {
                            s.panel.bots.watcher_editor.open_edit(&w_edit);
                        }),
                    )
                    .child(
                        switch(
                            t,
                            format!("bot-watcher-toggle-{}", w.id),
                            w.name.clone(),
                            enabled,
                        )
                        .on_press(move |s: &mut AppState| {
                            s.client.send(Workspace::Connectors(
                                ConnectorCommand::SetWatcherEnabled {
                                    id: toggle_id.clone(),
                                    enabled: !enabled,
                                },
                            ));
                        }),
                    ),
            );
            if !w.recent_decisions.is_empty() {
                let mut decs = col().w_full().pl(12.0).gap(4.0);
                for dec in w.recent_decisions.iter().take(3) {
                    let badge_txt = if dec.passed {
                        texts::WATCHER_PASSED.get(t.lang)
                    } else {
                        texts::WATCHER_FILTERED.get(t.lang)
                    };
                    let badge_color = if dec.passed { t.green } else { t.text_3 };
                    decs = decs.child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .center_y()
                            .child(
                                text(badge_txt)
                                    .font(sans(10.5, 500.0, 14.0, 0.0))
                                    .color(badge_color),
                            )
                            .child(
                                text(dec.summary.clone())
                                    .font(sans(11.5, 400.0, 16.0, 0.0))
                                    .color(t.text_2)
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .truncate(),
                            ),
                    );
                }
                item = item.child(decs);
            }
            list = list.child(item);
        }
        list
    };

    col()
        .key("bot-modal-watchers-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(28.0)
        .py(24.0)
        .scroll(ScrollSpec::default())
        .child(page_header(
            t,
            texts::OPT_WATCHERS.get(t.lang),
            texts::WATCHERS_SUB.get(t.lang),
            Some(add_btn),
        ))
        .child(content)
}

fn modal_watcher_configure(s: &AppState, t: &Tokens, bot: &Agent) -> El {
    let ed = &s.panel.bots.watcher_editor;
    let bot_id = bot.id.clone();
    let bot_folder = bot.folder.clone();
    let bot_provider = bot.provider.clone();
    let bot_model = bot.model.clone().unwrap_or_default();

    let back_btn = Button::new("bot-watcher-back", texts::BACK_TO_LIST.get(t.lang))
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Xs)
        .leading_icon(&icons::BACK)
        .build(t)
        .on_press(|s: &mut AppState| s.panel.bots.watcher_editor.close());

    let sources = [
        (WatcherSource::Slack, "slack"),
        (WatcherSource::Github, "github"),
        (WatcherSource::Sentry, "sentry"),
        (WatcherSource::Webhook, "webhook"),
    ];
    let selected_src = sources.iter().position(|(src, _)| *src == ed.source);
    let src_segments = sources.map(|(src, id)| {
        segment(
            t,
            format!("bot-watcher-src-{id}"),
            texts::watcher_source_label(src),
            None,
            ed.source == src,
        )
        .on_press(move |s: &mut AppState| {
            s.panel.bots.watcher_editor.source = src;
        })
    });
    let source_control = segmented_control(
        t,
        "bot-watcher-source",
        texts::WATCHER_SOURCE.get(t.lang),
        selected_src,
        src_segments.into(),
    );

    let save_btn = Button::new("bot-watcher-save", texts::SAVE_WATCHER.get(t.lang))
        .kind(ButtonKind::Primary)
        .size(ButtonSize::Small)
        .build(t)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            let ed = &s.panel.bots.watcher_editor;
            let name = ed.name.text.trim().to_owned();
            if name.is_empty() {
                return;
            }
            let evaluator = ed.evaluator_agent.text.trim().to_owned();
            let existing = ed.editing_id.as_deref().and_then(|wid| {
                s.client
                    .state()
                    .connectors
                    .watchers
                    .iter()
                    .find(|w| w.id == wid)
                    .cloned()
            });
            let config = WatcherConfig {
                id: ed.editing_id.clone().unwrap_or_default(),
                name,
                enabled: ed.enabled,
                source: ed.source,
                connector: ed.connector.text.trim().to_owned(),
                filter: existing
                    .as_ref()
                    .map(|w| w.filter.clone())
                    .unwrap_or_default(),
                events: existing.as_ref().map(|w| w.events.clone()),
                channels: existing.as_ref().map(|w| w.channels.clone()),
                debounce_secs: existing.as_ref().map_or(30, |w| w.debounce_secs),
                poll_secs: existing.as_ref().map(|w| w.poll_secs),
                provider: existing
                    .as_ref()
                    .map(|w| w.provider.clone())
                    .unwrap_or_else(|| bot_provider.clone()),
                model: existing
                    .as_ref()
                    .map(|w| w.model.clone())
                    .unwrap_or_else(|| bot_model.clone()),
                effort: existing
                    .as_ref()
                    .map(|w| w.effort.clone())
                    .unwrap_or_else(|| "low".into()),
                routing: existing
                    .as_ref()
                    .map_or(WatcherRouting::NotifyBot, |w| w.routing),
                bot_id: Some(bot_id.clone()),
                evaluator_agent: Some(evaluator),
                summarize: Some(ed.summarize),
                update_active_agents: existing
                    .as_ref()
                    .map(|w| w.update_active_agents)
                    .or(Some(true)),
                target_project: existing
                    .as_ref()
                    .and_then(|w| w.target_project.clone())
                    .or_else(|| Some(bot_folder.clone())),
                instructions: Some(ed.instructions.text.trim().to_owned()),
                secret: None,
            };
            s.panel.bots.watcher_editor.close();
            s.client
                .send(Workspace::Connectors(ConnectorCommand::UpsertWatcher(
                    Box::new(config),
                )));
            s.notify(texts::WATCHER_SAVED.get(s.lang()), tx);
        });

    col()
        .key("bot-modal-watcher-config")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(28.0)
        .py(24.0)
        .gap(14.0)
        .scroll(ScrollSpec::default())
        .child(page_header(
            t,
            texts::CONFIGURE.get(t.lang),
            texts::WATCHERS_SUB.get(t.lang),
            Some(back_btn),
        ))
        .child(text_field(
            t,
            "bot-watcher-name",
            &ed.name,
            texts::FIELD_NAME.get(t.lang),
            texts::FIELD_NAME.get(t.lang),
            false,
            |s: &mut AppState| &mut s.panel.bots.watcher_editor.name,
        ))
        .child(row().child(source_control))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(el().grow(1.0).min_w(0.0).child(text_field(
                    t,
                    "bot-watcher-connector",
                    &ed.connector,
                    texts::WATCHER_CONNECTOR.get(t.lang),
                    texts::WATCHER_CONNECTOR.get(t.lang),
                    false,
                    |s: &mut AppState| &mut s.panel.bots.watcher_editor.connector,
                )))
                .child(el().grow(1.0).min_w(0.0).child(text_field(
                    t,
                    "bot-watcher-evaluator",
                    &ed.evaluator_agent,
                    texts::EVALUATOR_AGENT.get(t.lang),
                    texts::EVALUATOR_AGENT.get(t.lang),
                    false,
                    |s: &mut AppState| &mut s.panel.bots.watcher_editor.evaluator_agent,
                ))),
        )
        .child(text_area(
            t,
            "bot-watcher-instructions",
            &ed.instructions,
            texts::WATCHER_CRITERIA.get(t.lang),
            body_regular(),
            96.0,
            |s: &mut AppState| &mut s.panel.bots.watcher_editor.instructions,
        ))
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .gap(12.0)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(texts::SUMMARIZE_EVENTS.get(t.lang))
                                .font(sans(13.0, 500.0, 17.0, -0.008))
                                .color(t.text),
                        )
                        .child(
                            text(texts::SUMMARIZE_EVENTS_SUB.get(t.lang))
                                .font(sans(11.5, 400.0, 16.0, 0.0))
                                .color(t.text_3)
                                .wrap(),
                        ),
                )
                .child(
                    switch(
                        t,
                        "bot-watcher-summarize",
                        texts::SUMMARIZE_EVENTS.get(t.lang),
                        ed.summarize,
                    )
                    .on_press(|s: &mut AppState| {
                        s.panel.bots.watcher_editor.summarize =
                            !s.panel.bots.watcher_editor.summarize;
                    }),
                ),
        )
        .child(row().w_full().justify_end().child(save_btn))
}

fn modal_learning_page(s: &AppState, t: &Tokens, bot: &Agent, now: UnixMs) -> El {
    let cfg = bot.bot.as_ref();
    let memories = cfg.map(|c| c.memories.as_slice()).unwrap_or(&[]);
    let wiki = cfg.map(|c| c.wiki.as_slice()).unwrap_or(&[]);

    let active_tab = s.panel.bots.learning_tab;
    let tabs = segmented_control(
        t,
        "bot-modal-learning-tabs",
        texts::OPT_LEARNING.get(t.lang),
        Some(usize::from(active_tab == LearningViewTab::Wiki)),
        vec![
            segment(
                t,
                "bot-modal-tab-memories",
                format!("{} ({})", texts::MEMORIES_TAB.get(t.lang), memories.len()),
                None,
                active_tab == LearningViewTab::Memories,
            )
            .on_press(|s: &mut AppState| {
                s.panel.bots.learning_tab = LearningViewTab::Memories;
            }),
            segment(
                t,
                "bot-modal-tab-wiki",
                format!("{} ({})", texts::WIKI_TAB.get(t.lang), wiki.len()),
                None,
                active_tab == LearningViewTab::Wiki,
            )
            .on_press(|s: &mut AppState| {
                s.panel.bots.learning_tab = LearningViewTab::Wiki;
            }),
        ],
    );

    let tab_body = match active_tab {
        LearningViewTab::Memories => {
            let bot_id_add = bot.id.clone();
            let bot_id_submit = bot.id.clone();
            let cats = [
                (Category::Lesson, "lesson"),
                (Category::Decision, "decision"),
                (Category::AvoidedMistake, "mistake"),
            ];
            let selected_cat = cats
                .iter()
                .position(|(c, _)| *c == s.panel.bots.memory_category);
            let cat_picker = segmented_control(
                t,
                "bot-modal-mem-cat",
                texts::MEMORIES_TAB.get(t.lang),
                selected_cat,
                cats.into_iter()
                    .map(|(cat, id)| {
                        segment(
                            t,
                            format!("bot-modal-mem-cat-{id}"),
                            texts::category_label(t.lang, cat),
                            None,
                            s.panel.bots.memory_category == cat,
                        )
                        .on_press(move |s: &mut AppState| s.panel.bots.memory_category = cat)
                    })
                    .collect(),
            );

            let add_row = row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    el().grow(1.0).min_w(0.0).child(
                        text_field(
                            t,
                            "bot-modal-mem-input",
                            &s.panel.bots.memory_input,
                            texts::MEM_PLACEHOLDER.get(t.lang),
                            texts::MEM_PLACEHOLDER.get(t.lang),
                            false,
                            |s: &mut AppState| &mut s.panel.bots.memory_input,
                        )
                        .on_submit(move |s: &mut AppState, _| submit_bot_memory(s, &bot_id_submit)),
                    ),
                )
                .child(
                    Button::new("bot-modal-mem-add", texts::MEM_ADD.get(t.lang))
                        .kind(ButtonKind::Primary)
                        .size(ButtonSize::Small)
                        .leading_icon(&icons::PLUS)
                        .build(t)
                        .on_press(move |s: &mut AppState| submit_bot_memory(s, &bot_id_add)),
                );

            let list = if memories.is_empty() {
                el().w_full().py(24.0).center().child(
                    text(texts::NO_MEMORIES.get(t.lang))
                        .font(sans(12.5, 400.0, 18.0, 0.0))
                        .color(t.text_3),
                )
            } else {
                col()
                    .w_full()
                    .children(memories.iter().enumerate().map(|(i, m)| {
                        let del_bot = bot.id.clone();
                        let del_id = m.id.clone();
                        let edit_id = m.id.clone();
                        let edit_text = m.text.clone();
                        let is_editing = matches!(
                            &s.panel.bots.editing_memory,
                            Some((id, _)) if id == &m.id
                        );
                        let attr = if let Some(agent) = &m.from_agent {
                            texts::from_agent_label(t.lang, agent)
                        } else if m.source == MemorySource::Bot {
                            texts::saved_by(t.lang, &bot.name)
                        } else {
                            texts::ADDED_BY_YOU.get(t.lang).to_owned()
                        };
                        let main_col = if is_editing {
                            let save_bot = bot.id.clone();
                            let save_id = m.id.clone();
                            let save_cat = m.category;
                            let save_src = m.source;
                            let save_from = m.from_agent.clone();
                            let ed_ref = &s.panel.bots.editing_memory.as_ref().unwrap().1;
                            row()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(8.0)
                                .center_y()
                                .child(el().grow(1.0).min_w(0.0).child(text_field(
                                    t,
                                    &format!("bot-modal-mem-edit-input-{}", m.id),
                                    ed_ref,
                                    texts::MEM_PLACEHOLDER.get(t.lang),
                                    texts::MEM_PLACEHOLDER.get(t.lang),
                                    false,
                                    |s: &mut AppState| {
                                        &mut s.panel.bots.editing_memory.as_mut().unwrap().1
                                    },
                                )))
                                .child(
                                    Button::new(
                                        format!("bot-modal-mem-save-{}", m.id),
                                        texts::SAVE_CHANGES.get(t.lang),
                                    )
                                    .kind(ButtonKind::Primary)
                                    .size(ButtonSize::Xs)
                                    .build(t)
                                    .on_press(
                                        move |s: &mut AppState| {
                                            let Some((_, ed)) = s.panel.bots.editing_memory.take()
                                            else {
                                                return;
                                            };
                                            let next = ed.text.trim().to_owned();
                                            if next.is_empty() {
                                                return;
                                            }
                                            s.client.send(Workspace::Agents(
                                                AgentCommand::UpsertBotMemory {
                                                    bot: save_bot.clone(),
                                                    id: Some(save_id.clone()),
                                                    text: next,
                                                    source: Some(save_src),
                                                    category: Some(save_cat),
                                                    from_agent: save_from.clone(),
                                                },
                                            ));
                                        },
                                    ),
                                )
                                .child(
                                    Button::new(
                                        format!("bot-modal-mem-cancel-{}", m.id),
                                        texts::CANCEL.get(t.lang),
                                    )
                                    .kind(ButtonKind::Ghost)
                                    .size(ButtonSize::Xs)
                                    .build(t)
                                    .on_press(
                                        |s: &mut AppState| {
                                            s.panel.bots.editing_memory = None;
                                        },
                                    ),
                                )
                        } else {
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(3.0)
                                .child(
                                    text(m.text.clone())
                                        .font(sans(13.0, 400.0, 18.0, 0.0))
                                        .color(t.text)
                                        .wrap(),
                                )
                                .child(
                                    row()
                                        .gap(8.0)
                                        .center_y()
                                        .child(
                                            text(texts::category_label(t.lang, m.category))
                                                .font(sans(10.5, 500.0, 14.0, 0.0))
                                                .color(t.text_2),
                                        )
                                        .child(
                                            text(format!(
                                                "{attr} · {}",
                                                texts::day_stamp(s, t.lang, m.updated_at, now)
                                            ))
                                            .font(sans(11.0, 400.0, 15.0, 0.0))
                                            .color(t.text_3),
                                        ),
                                )
                        };
                        let mut r = row()
                            .key(format!("bot-modal-mem-{}", m.id))
                            .w_full()
                            .py(11.0)
                            .gap(6.0)
                            .items_start()
                            .child(main_col)
                            .children((!is_editing).then(|| {
                                el().key(format!("bot-modal-mem-edit-{}", m.id))
                                    .role("button")
                                    .label(texts::EDIT_ITEM.get(t.lang))
                                    .size(26.0, 26.0)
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
                                    })
                            }))
                            .child(
                                el().key(format!("bot-modal-mem-del-{}", m.id))
                                    .role("button")
                                    .label(texts::DELETE.get(t.lang))
                                    .size(26.0, 26.0)
                                    .radius(6.0)
                                    .center()
                                    .hover_fill(t.hover)
                                    .cursor(Cursor::Pointer)
                                    .child(icon(&icons::DELETE, 13.0).color(t.text_3).a11y_hidden())
                                    .on_press(move |s: &mut AppState| {
                                        s.client.send(Workspace::Agents(
                                            AgentCommand::RemoveBotMemory {
                                                bot: del_bot.clone(),
                                                id: del_id.clone(),
                                            },
                                        ));
                                    }),
                            );
                        if i > 0 {
                            r = r
                                .border_sides([1.0, 0.0, 0.0, 0.0], t.board.separator_border)
                                .border_layout();
                        }
                        r
                    }))
            };

            col()
                .w_full()
                .gap(10.0)
                .child(row().child(cat_picker))
                .child(add_row)
                .child(list)
        }
        LearningViewTab::Wiki => {
            let bot_id_wiki = bot.id.clone();
            let editing_wiki = s.panel.bots.editing_wiki_id.is_some();
            let add_wiki = col()
                .w_full()
                .gap(8.0)
                .child(text_field(
                    t,
                    "bot-modal-wiki-title",
                    &s.panel.bots.wiki_title_input,
                    texts::WIKI_TITLE_PH.get(t.lang),
                    texts::WIKI_TITLE_PH.get(t.lang),
                    false,
                    |s: &mut AppState| &mut s.panel.bots.wiki_title_input,
                ))
                .child(text_area(
                    t,
                    "bot-modal-wiki-content",
                    &s.panel.bots.wiki_content_input,
                    texts::WIKI_CONTENT_PH.get(t.lang),
                    body_regular(),
                    72.0,
                    |s: &mut AppState| &mut s.panel.bots.wiki_content_input,
                ))
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .justify_end()
                        .children(editing_wiki.then(|| {
                            Button::new("bot-modal-wiki-cancel", texts::CANCEL.get(t.lang))
                                .kind(ButtonKind::Ghost)
                                .size(ButtonSize::Xs)
                                .build(t)
                                .on_press(|s: &mut AppState| {
                                    s.panel.bots.editing_wiki_id = None;
                                    s.panel.bots.wiki_title_input = TextEdit::default();
                                    s.panel.bots.wiki_content_input = TextEdit::default();
                                })
                        }))
                        .child(
                            Button::new(
                                "bot-modal-wiki-add",
                                if editing_wiki {
                                    texts::WIKI_SAVE.get(t.lang)
                                } else {
                                    texts::WIKI_ADD.get(t.lang)
                                },
                            )
                            .kind(ButtonKind::Primary)
                            .size(ButtonSize::Xs)
                            .leading_icon(if editing_wiki {
                                &icons::CHECK
                            } else {
                                &icons::PLUS
                            })
                            .build(t)
                            .on_press(move |s: &mut AppState| {
                                let title = s.panel.bots.wiki_title_input.text.trim().to_owned();
                                let content =
                                    s.panel.bots.wiki_content_input.text.trim().to_owned();
                                if title.is_empty() || content.is_empty() {
                                    return;
                                }
                                let id = s.panel.bots.editing_wiki_id.take();
                                s.panel.bots.wiki_title_input = TextEdit::default();
                                s.panel.bots.wiki_content_input = TextEdit::default();
                                s.client
                                    .send(Workspace::Agents(AgentCommand::UpsertBotWiki {
                                        bot: bot_id_wiki.clone(),
                                        id,
                                        title,
                                        content,
                                        updated_by: None,
                                    }));
                            }),
                        ),
                );

            let list = if wiki.is_empty() {
                el().w_full().py(24.0).center().child(
                    text(texts::NO_WIKI.get(t.lang))
                        .font(sans(12.5, 400.0, 18.0, 0.0))
                        .color(t.text_3),
                )
            } else {
                col()
                    .w_full()
                    .children(wiki.iter().enumerate().map(|(i, page)| {
                        let del_bot = bot.id.clone();
                        let del_id = page.id.clone();
                        let edit_id = page.id.clone();
                        let edit_title = page.title.clone();
                        let edit_content = page.content.clone();
                        let mut r = row()
                            .key(format!("bot-modal-wiki-{}", page.id))
                            .w_full()
                            .py(12.0)
                            .gap(6.0)
                            .items_start()
                            .child(
                                col()
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .gap(4.0)
                                    .child(
                                        text(page.title.clone())
                                            .font(sans(13.5, 600.0, 18.0, -0.01))
                                            .color(t.text),
                                    )
                                    .child(
                                        text(page.content.clone())
                                            .font(sans(12.5, 400.0, 18.0, 0.0))
                                            .color(t.text_2)
                                            .wrap(),
                                    )
                                    .children(page.updated_by.as_deref().map(|who| {
                                        text(texts::from_agent_label(t.lang, who))
                                            .font(sans(11.0, 400.0, 15.0, 0.0))
                                            .color(t.text_3)
                                    })),
                            )
                            .child(
                                el().key(format!("bot-modal-wiki-edit-{}", page.id))
                                    .role("button")
                                    .label(texts::EDIT_ITEM.get(t.lang))
                                    .size(26.0, 26.0)
                                    .radius(6.0)
                                    .center()
                                    .hover_fill(t.hover)
                                    .cursor(Cursor::Pointer)
                                    .child(icon(&icons::EDIT, 13.0).color(t.text_3).a11y_hidden())
                                    .on_press(move |s: &mut AppState| {
                                        s.panel.bots.editing_wiki_id = Some(edit_id.clone());
                                        s.panel.bots.wiki_title_input =
                                            TextEdit::new(edit_title.clone());
                                        s.panel.bots.wiki_content_input =
                                            TextEdit::new(edit_content.clone());
                                    }),
                            )
                            .child(
                                el().key(format!("bot-modal-wiki-del-{}", page.id))
                                    .role("button")
                                    .label(texts::DELETE.get(t.lang))
                                    .size(26.0, 26.0)
                                    .radius(6.0)
                                    .center()
                                    .hover_fill(t.hover)
                                    .cursor(Cursor::Pointer)
                                    .child(icon(&icons::DELETE, 13.0).color(t.text_3).a11y_hidden())
                                    .on_press(move |s: &mut AppState| {
                                        s.client.send(Workspace::Agents(
                                            AgentCommand::RemoveBotWiki {
                                                bot: del_bot.clone(),
                                                id: del_id.clone(),
                                            },
                                        ));
                                    }),
                            );
                        if i > 0 {
                            r = r
                                .border_sides([1.0, 0.0, 0.0, 0.0], t.board.separator_border)
                                .border_layout();
                        }
                        r
                    }))
            };

            col().w_full().gap(12.0).child(add_wiki).child(list)
        }
    };

    col()
        .key("bot-modal-learning-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(28.0)
        .py(24.0)
        .gap(14.0)
        .scroll(ScrollSpec::default())
        .child(page_header(
            t,
            texts::OPT_LEARNING.get(t.lang),
            &texts::bot_memory_sub(t.lang, &bot.name),
            None,
        ))
        .child(row().child(tabs))
        .child(tab_body)
}

fn submit_bot_memory(s: &mut AppState, bot_id: &str) {
    let text = s.panel.bots.memory_input.text.trim().to_owned();
    if text.is_empty() {
        return;
    }
    let category = s.panel.bots.memory_category;
    s.panel.bots.memory_input = TextEdit::default();
    s.client
        .send(Workspace::Agents(AgentCommand::UpsertBotMemory {
            bot: bot_id.to_owned(),
            id: None,
            text,
            source: Some(MemorySource::Owner),
            category: Some(category),
            from_agent: None,
        }));
}

fn modal_rules_page(s: &AppState, t: &Tokens, bot: &Agent) -> El {
    static EMPTY_EDIT: std::sync::LazyLock<TextEdit> = std::sync::LazyLock::new(TextEdit::default);
    let cfg = bot.bot.as_ref();
    let override_local = cfg.is_none_or(|c| c.override_local_setup);
    let draft = match &s.panel.bots.bot_rules_draft {
        Some((id, ed)) if id == &bot.id => ed,
        _ => &EMPTY_EDIT,
    };
    let bot_id_edit = bot.id.clone();
    let bot_id_save = bot.id.clone();
    let bot_id_override = bot.id.clone();

    let save_btn = Button::new("bot-modal-rules-save", texts::SAVE_CHANGES.get(t.lang))
        .kind(ButtonKind::Primary)
        .size(ButtonSize::Xs)
        .build(t)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            let rules = s
                .panel
                .bots
                .bot_rules_draft
                .as_ref()
                .filter(|(id, _)| id == &bot_id_save)
                .map(|(_, ed)| ed.text.clone())
                .unwrap_or_default();
            s.client.send(Workspace::Agents(AgentCommand::SetBotRules {
                id: bot_id_save.clone(),
                rules,
                override_local_setup: None,
            }));
            s.notify(texts::BOT_RULES_SAVED.get(s.lang()), tx);
        });

    let paths_row = row().w_full().gap(8.0).children(OVERRIDDEN_FILES.map(|p| {
        el().px(8.0)
            .py(4.0)
            .radius(6.0)
            .fill(t.chip)
            .child(text(p).font(sans(11.0, 400.0, 14.0, 0.0)).color(t.text_3))
    }));

    col()
        .key("bot-modal-rules-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(28.0)
        .py(24.0)
        .gap(16.0)
        .scroll(ScrollSpec::default())
        .child(page_header(
            t,
            texts::OPT_RULES.get(t.lang),
            texts::BOT_RULES_SUB.get(t.lang),
            Some(save_btn),
        ))
        .child(
            row()
                .w_full()
                .pb(14.0)
                .gap(12.0)
                .center_y()
                .justify_between()
                .border_sides([0.0, 0.0, 1.0, 0.0], t.board.separator_border)
                .border_layout()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(texts::OVERRIDE_LOCAL.get(t.lang))
                                .font(sans(13.0, 500.0, 17.0, -0.008))
                                .color(t.text),
                        )
                        .child(
                            text(texts::OVERRIDE_LOCAL_SUB.get(t.lang))
                                .font(sans(12.0, 400.0, 17.0, 0.0))
                                .color(t.text_3)
                                .wrap(),
                        ),
                )
                .child(
                    switch(
                        t,
                        "bot-modal-override-local",
                        texts::OVERRIDE_LOCAL.get(t.lang),
                        override_local,
                    )
                    .on_press(move |s: &mut AppState| {
                        let rules = s
                            .panel
                            .bots
                            .bot_rules_draft
                            .as_ref()
                            .filter(|(id, _)| id == &bot_id_override)
                            .map(|(_, ed)| ed.text.clone())
                            .or_else(|| {
                                s.client
                                    .state()
                                    .agents
                                    .bots()
                                    .find(|b| b.id == bot_id_override)
                                    .and_then(|b| b.bot.as_ref())
                                    .map(|c| c.rules.clone())
                            })
                            .unwrap_or_default();
                        s.client.send(Workspace::Agents(AgentCommand::SetBotRules {
                            id: bot_id_override.clone(),
                            rules,
                            override_local_setup: Some(!override_local),
                        }));
                    }),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(
                    text(texts::OVERRIDDEN_PATHS.get(t.lang))
                        .font(sans(11.5, 500.0, 15.0, 0.0))
                        .color(t.text_2),
                )
                .child(paths_row),
        )
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(
                    text(texts::BOT_RULES_TITLE.get(t.lang))
                        .font(sans(11.5, 500.0, 15.0, 0.0))
                        .color(t.text_2),
                )
                .child(text_area(
                    t,
                    "bot-modal-rules-text",
                    draft,
                    texts::BOT_RULES_TITLE.get(t.lang),
                    body_regular(),
                    210.0,
                    move |s: &mut AppState| {
                        let needs_init = !matches!(
                            &s.panel.bots.bot_rules_draft,
                            Some((id, _)) if id == &bot_id_edit
                        );
                        if needs_init {
                            let cur = s
                                .client
                                .state()
                                .agents
                                .bots()
                                .find(|b| b.id == bot_id_edit)
                                .and_then(|b| b.bot.as_ref())
                                .map(|c| c.rules.clone())
                                .unwrap_or_default();
                            s.panel.bots.bot_rules_draft =
                                Some((bot_id_edit.clone(), TextEdit::new(cur)));
                        }
                        &mut s.panel.bots.bot_rules_draft.as_mut().unwrap().1
                    },
                )),
        )
}

fn modal_identity_page(s: &AppState, t: &Tokens, bot: &Agent) -> El {
    let ed = &s.panel.bots.bot_editor;
    let display_name = if ed.name.text.trim().is_empty() {
        bot.name.clone()
    } else {
        ed.name.text.trim().to_owned()
    };
    let state = s.client.state();
    let provider_id = ui::canonical_provider_id(&ed.provider);
    let provider_info = state
        .providers
        .providers
        .iter()
        .find(|p| ui::canonical_provider_id(&p.id) == provider_id);
    let config_default_model = state
        .settings
        .providers
        .iter()
        .find(|p| ui::canonical_provider_id(&p.id) == provider_id)
        .map(|p| p.default_model.as_str())
        .unwrap_or("");
    let effective_model = if !ed.model.trim().is_empty() {
        ed.model.trim()
    } else {
        config_default_model.trim()
    };
    let reconciled_effort =
        mh_protocol::providers::reconcile_effort_for(provider_info, effective_model, &ed.effort)
            .unwrap_or_default();

    let avatar_creator = avatar_creator::avatar_creator(
        s,
        t,
        AvatarTarget::Bot,
        &ed.avatar,
        display_name,
        provider_id,
        &ed.model,
        &reconciled_effort,
    );

    let provider_control = provider_picker::build(PickerSpec {
        state,
        t,
        labels: PickerLabels {
            trigger_title: texts::PROVIDER_AND_MODEL.get(t.lang),
            provider: panel_texts::PROVIDER.get(t.lang),
            model: panel_texts::MODEL.get(t.lang),
            own_model: panel_texts::OWN_MODEL.get(t.lang),
            search_models: panel_texts::SEARCH_MODELS.get(t.lang),
            clear_search: panel_texts::CLEAR_SEARCH.get(t.lang),
            no_matching_models: panel_texts::NO_MATCHING_MODELS.get(t.lang),
        },
        trigger_key: "bot-modal-id-provider",
        menu_key: "bot-modal-id-provider-menu",
        search_key: "bot-modal-id-model-search",
        item_prefix: "bot-modal-id",
        style: TriggerStyle::Field,
        side: Side::Bottom,
        align: Align::Start,
        open: ed.provider_open,
        provider_id,
        selected_model: &ed.model,
        selected_effort: &reconciled_effort,
        query: &ed.model_query,
        on_toggle: Rc::new(|s: &mut AppState| {
            s.panel.bots.bot_editor.provider_open = !s.panel.bots.bot_editor.provider_open;
        }),
        on_close: Rc::new(|s: &mut AppState| {
            s.panel.bots.bot_editor.provider_open = false;
            s.panel.bots.bot_editor.model_query = TextEdit::default();
        }),
        query_mut: Rc::new(|s: &mut AppState| &mut s.panel.bots.bot_editor.model_query),
        on_clear_query: Rc::new(|s: &mut AppState| {
            s.panel.bots.bot_editor.model_query = TextEdit::default();
        }),
        on_provider: Rc::new(|s: &mut AppState, id: String| {
            let canonical = ui::canonical_provider_id(&id).to_owned();
            let state = s.client.state();
            let default_model = state
                .settings
                .providers
                .iter()
                .find(|p| ui::canonical_provider_id(&p.id) == canonical)
                .map(|p| p.default_model.clone())
                .unwrap_or_default();
            let pinfo = state
                .providers
                .providers
                .iter()
                .find(|p| ui::canonical_provider_id(&p.id) == canonical);
            let next_effort = mh_protocol::providers::reconcile_effort_for(
                pinfo,
                &default_model,
                &s.panel.bots.bot_editor.effort,
            )
            .unwrap_or_default();
            s.panel.bots.bot_editor.model_query = TextEdit::default();
            s.panel.bots.bot_editor.provider = canonical;
            s.panel.bots.bot_editor.model = default_model;
            s.panel.bots.bot_editor.effort = next_effort;
        }),
        on_model: Rc::new(|s: &mut AppState, m: String| {
            let provider = ui::canonical_provider_id(&s.panel.bots.bot_editor.provider).to_owned();
            let pinfo = s
                .client
                .state()
                .providers
                .providers
                .iter()
                .find(|p| ui::canonical_provider_id(&p.id) == provider);
            let next_effort = mh_protocol::providers::reconcile_effort_for(
                pinfo,
                &m,
                &s.panel.bots.bot_editor.effort,
            )
            .unwrap_or_default();
            s.panel.bots.bot_editor.model = m;
            s.panel.bots.bot_editor.effort = next_effort;
        }),
        on_effort: Rc::new(|s: &mut AppState, e: String| {
            s.panel.bots.bot_editor.effort = e;
        }),
    });

    let mut folder_opts: Vec<(String, String)> = s
        .client
        .state()
        .settings
        .projects
        .iter()
        .map(|p| (p.id.clone(), format!("#{}", p.id)))
        .collect();
    if !ed.folder.is_empty() && !folder_opts.iter().any(|(id, _)| id == &ed.folder) {
        folder_opts.insert(0, (ed.folder.clone(), format!("#{}", ed.folder)));
    }
    let folder_current = if ed.folder.is_empty() {
        format!("#{}", bot.folder)
    } else {
        format!("#{}", ed.folder)
    };
    let folder_select = Select::new(
        "bot-modal-id-folder",
        texts::PROJECT_FOLDER.get(t.lang),
        folder_current,
        folder_opts,
        |s: &mut AppState, _| {
            s.panel.bots.bot_editor.folder_open = !s.panel.bots.bot_editor.folder_open;
        },
        |s: &mut AppState, picked, _| {
            s.panel.bots.bot_editor.folder = picked.to_owned();
            s.panel.bots.bot_editor.folder_open = false;
        },
    )
    .open(ed.folder_open)
    .menu_width(220.0)
    .build(t);

    let del_id = bot.id.clone();
    let bot_id_save = bot.id.clone();

    let save_btn = Button::new("bot-modal-id-save", texts::SAVE_CHANGES.get(t.lang))
        .kind(ButtonKind::Primary)
        .size(ButtonSize::Xs)
        .build(t)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            let name = s.panel.bots.bot_editor.name.text.trim().to_owned();
            if name.is_empty() {
                s.notify(texts::NEEDS_BOT_NAME.get(s.lang()), tx);
                return;
            }
            let ed = &s.panel.bots.bot_editor;
            let state = s.client.state();
            let canonical = ui::canonical_provider_id(&ed.provider);
            let pinfo = state
                .providers
                .providers
                .iter()
                .find(|p| ui::canonical_provider_id(&p.id) == canonical);
            let cfg_default_model = state
                .settings
                .providers
                .iter()
                .find(|p| ui::canonical_provider_id(&p.id) == canonical)
                .map(|p| p.default_model.as_str())
                .unwrap_or("");
            let effective_model = if !ed.model.trim().is_empty() {
                ed.model.trim()
            } else {
                cfg_default_model.trim()
            };
            let effort =
                mh_protocol::providers::reconcile_effort_for(pinfo, effective_model, &ed.effort);
            let input = BotInput {
                id: Some(bot_id_save.clone()),
                name,
                role: ed.role.text.trim().to_owned(),
                folder: ed.folder.clone(),
                provider: ed.provider.clone(),
                model: (!ed.model.trim().is_empty()).then(|| ed.model.trim().to_owned()),
                effort,
                shape: ed.avatar.shape.clone(),
                color: ed.avatar.color.clone(),
                expression: ed.avatar.expression.clone(),
                soul: ed.soul.text.trim().to_owned(),
                instructions: ed.instructions.text.trim().to_owned(),
                rules: None,
                notifications: ed.notifications,
                paused: None,
                pinned: None,
                self_learning: None,
                override_local_setup: None,
            };
            s.client
                .send(Workspace::Agents(AgentCommand::UpsertBot(Box::new(input))));
            s.notify(texts::BOT_SAVED.get(s.lang()), tx);
        });

    let labeled = |label: &str, control: El| {
        col()
            .w_full()
            .min_w(0.0)
            .gap(5.0)
            .child(
                text(label)
                    .font(sans(11.5, 500.0, 15.0, 0.0))
                    .color(t.text_2),
            )
            .child(control)
    };

    let form_col = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .child(el().grow(1.0).min_w(0.0).child(labeled(
                    texts::FIELD_NAME.get(t.lang),
                    text_field(
                        t,
                        "bot-modal-id-name",
                        &ed.name,
                        texts::FIELD_NAME.get(t.lang),
                        texts::DEFAULT_BOT_NAME,
                        false,
                        |s: &mut AppState| &mut s.panel.bots.bot_editor.name,
                    ),
                )))
                .child(el().grow(1.0).min_w(0.0).child(labeled(
                    texts::FIELD_ROLE.get(t.lang),
                    text_field(
                        t,
                        "bot-modal-id-role",
                        &ed.role,
                        texts::FIELD_ROLE.get(t.lang),
                        texts::ROLE_PLACEHOLDER.get(t.lang),
                        false,
                        |s: &mut AppState| &mut s.panel.bots.bot_editor.role,
                    ),
                ))),
        )
        .child(labeled(
            texts::PROVIDER_AND_MODEL.get(t.lang),
            provider_control,
        ))
        .child(labeled(texts::PROJECT_FOLDER.get(t.lang), folder_select))
        .child(labeled(
            texts::SOUL.get(t.lang),
            text_area(
                t,
                "bot-modal-id-soul",
                &ed.soul,
                texts::SOUL.get(t.lang),
                body_regular(),
                92.0,
                |s: &mut AppState| &mut s.panel.bots.bot_editor.soul,
            ),
        ))
        .child(labeled(
            texts::INSTRUCTIONS.get(t.lang),
            text_area(
                t,
                "bot-modal-id-instructions",
                &ed.instructions,
                texts::INSTRUCTIONS_PH.get(t.lang),
                body_regular(),
                84.0,
                |s: &mut AppState| &mut s.panel.bots.bot_editor.instructions,
            ),
        ))
        .child({
            let confirming = s.panel.bots.confirm_delete_bot.as_deref() == Some(bot.id.as_str());
            let arm_id = del_id.clone();
            if confirming {
                row()
                    .w_full()
                    .pt(8.0)
                    .gap(8.0)
                    .center_y()
                    .child(
                        Button::new(
                            "bot-modal-id-delete-confirm",
                            texts::CONFIRM_DELETE_BOT.get(t.lang),
                        )
                        .kind(ButtonKind::Danger)
                        .size(ButtonSize::Xs)
                        .leading_icon(&icons::DELETE)
                        .build(t)
                        .on_press(move |s: &mut AppState| {
                            close_bot_modal(s);
                            s.panel.bots.close_joined();
                            s.client.send(Workspace::Agents(AgentCommand::RemoveBot {
                                id: del_id.clone(),
                            }));
                        }),
                    )
                    .child(
                        Button::new("bot-modal-id-delete-cancel", texts::CANCEL.get(t.lang))
                            .kind(ButtonKind::Ghost)
                            .size(ButtonSize::Xs)
                            .build(t)
                            .on_press(|s: &mut AppState| {
                                s.panel.bots.confirm_delete_bot = None;
                            }),
                    )
                    .child(spacer())
            } else {
                row()
                    .w_full()
                    .pt(8.0)
                    .justify_between()
                    .center_y()
                    .child(
                        Button::new("bot-modal-id-delete", texts::DELETE_BOT.get(t.lang))
                            .kind(ButtonKind::Danger)
                            .size(ButtonSize::Xs)
                            .leading_icon(&icons::DELETE)
                            .build(t)
                            .on_press(move |s: &mut AppState| {
                                s.panel.bots.confirm_delete_bot = Some(arm_id.clone());
                            }),
                    )
                    .child(spacer())
            }
        });

    col()
        .key("bot-modal-identity-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(28.0)
        .py(24.0)
        .gap(16.0)
        .scroll(ScrollSpec::default())
        .child(page_header(
            t,
            texts::OPT_IDENTITY.get(t.lang),
            texts::BOT_SUB.get(t.lang),
            Some(save_btn),
        ))
        .child(
            row()
                .w_full()
                .gap(20.0)
                .items_start()
                .child(avatar_creator)
                .child(form_col),
        )
}
