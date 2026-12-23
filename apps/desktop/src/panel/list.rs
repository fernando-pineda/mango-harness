use mh_i18n::{Text, Units, ago};
use mh_protocol::Command as Workspace;
use mh_protocol::agents::{Agent, Command as AgentCommand, Group, GroupSender, State, Status};
use rune::{
    Align, Color, Cursor, Cx, El, HasPopup, Icon, ScrollSpec, Side, Tx, col, el, icon, row, spacer,
    text,
};

use super::filter::{PROVIDERS, StatusFilter, provider_count};
use super::tree::Branch;
use super::{actions, browser, drawer, texts, time, tree, voice};
use crate::app::{ActiveChat, AppState};
use crate::avatar;
use crate::settings;
use crate::shell::{group_chat, working};
use crate::theme::{ROW_H, Tokens};
use crate::ui::{
    self, Button, ButtonKind, ButtonSize, ContextEntry, DotTone, Elbow, Guides, LinkButton,
    LinkKind, MenuItem, caption_1_regular, context_menu, icons, mono, sans, skeleton_circle,
    skeleton_text, tree_group, tree_guides, tree_row,
};

pub const FILTER_KEY: &str = "agents-filter";
const PANEL_SHARE: f32 = 0.36;
const LIST_GAP: f32 = 2.0;
const AVATAR: f32 = 38.0;
const SUB_AVATAR: f32 = 24.0;
const AXIS: f32 = 10.0 + AVATAR / 2.0;
const REACH: f32 = 16.0;
const STEP: f32 = REACH + SUB_AVATAR / 2.0;

pub fn row_key(agent: &str) -> String {
    format!("agent-row-{agent}")
}

pub fn browser_key(agent: &str) -> String {
    format!("agent-browser-{agent}")
}

pub fn width(s: &AppState, cx: &Cx<AppState>) -> f32 {
    if s.nav.panel_open {
        cx.window_width() * PANEL_SHARE
    } else {
        0.0
    }
}

fn expanded(s: &AppState, agent: &Agent) -> bool {
    let surfaced = s.panel.filter.status == StatusFilter::Gate
        && tree::waits_for_owner(&s.client.state().agents, &agent.id);
    surfaced != s.panel.expanded.contains(&agent.id)
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let t = s.tokens();
    let agents = &s.client.state().agents;
    let idle = agents.agents.is_empty() && agents.groups.is_empty();
    let pane = col()
        .key("agents-pane")
        .role("complementary")
        .label(texts::AGENTS.get(t.lang))
        .w_full()
        .h_full()
        .min_h(0.0)
        .pt(16.0)
        .px(20.0)
        .pb(14.0)
        .fill(t.panel)
        .border_sides([0.0, 0.0, 0.0, 1.0], t.line)
        .border_layout()
        .child(title_row(&t, s, agents, idle));
    if idle {
        let waiting = s.startup_notice.is_none().then(|| placeholders(&t));
        return pane.children(if s.ready {
            Some(no_agents(&t, s.client.state().settings.agents.is_empty()))
        } else {
            waiting
        });
    }
    let shown = s.panel.filter.apply(&s.panel.query.text, agents);
    let q = s.panel.query.text.trim().to_lowercase();
    let shown_groups: Vec<&Group> = agents
        .groups
        .iter()
        .filter(|g| {
            q.is_empty()
                || g.name.to_lowercase().contains(&q)
                || g.members.iter().any(|m| m.to_lowercase().contains(&q))
                || g.chief
                    .as_ref()
                    .is_some_and(|c| c.to_lowercase().contains(&q))
                || agents.group_agents(g).iter().any(|a| {
                    format!("{} {} {}", a.name, a.folder, a.task)
                        .to_lowercase()
                        .contains(&q)
                })
        })
        .collect();
    let pane = pane.child(
        el().pt(8.0).px(2.0).child(
            ui::search_field(
                &t,
                "agents-search",
                &s.panel.query,
                texts::SEARCH.get(t.lang),
                ui::FieldSize::Small,
                |s: &mut AppState| &mut s.panel.query,
            )
            .grow(1.0),
        ),
    );
    if shown.is_empty() && shown_groups.is_empty() {
        return pane.child(no_matches(&t));
    }
    let now = time::ticking_now(s, cx, &agents.agents);
    let mut rows = Vec::new();
    for agent in shown {
        rows.push(agent_row(&t, s, agent, now, cx));
        if expanded(s, agent) {
            rows.push(subagents(&t, s, agent, now));
        }
    }
    for group in shown_groups {
        rows.push(group_row(&t, s, group, now));
        if s.panel.expanded_groups.contains(&group.id) {
            rows.push(group_agents(&t, s, group, now));
        }
    }
    pane.child(
        col()
            .key("agents-list")
            .role("list")
            .mt(8.0)
            .gap(LIST_GAP)
            .min_h(0.0)
            .shrink()
            .scroll(ScrollSpec::default())
            .children(rows),
    )
    .children(foot(&t, s))
}

fn title_row(t: &Tokens, s: &AppState, agents: &State, idle: bool) -> El {
    let open = s.panel.menu_open && !idle;
    let button = Button::new(FILTER_KEY, s.panel.filter.label(agents))
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Xs)
        .trailing_icon(&icons::CHEVRON_DOWN)
        .disabled(idle)
        .build(t)
        .label(texts::filter_by(t.lang, &s.panel.filter.label(agents)))
        .has_popup(HasPopup::Menu)
        .expanded(open);
    let button = if idle {
        button
    } else {
        button.on_press(actions::toggle_menu)
    };
    let button = if open {
        button.portal(ui::POPOVERS, menu(t, s, agents))
    } else {
        button
    };
    let new_group_btn = Button::new("agents-new-group", texts::NEW_GROUP.get(t.lang))
        .kind(ButtonKind::Ghost)
        .size(ButtonSize::Xs)
        .leading_icon(&icons::PLUS)
        .build(t)
        .on_press(|s: &mut AppState| s.panel.group_modal.open_new(None));
    row()
        .h(26.0)
        .px(2.0)
        .gap(8.0)
        .center_y()
        .justify_between()
        .child(
            text(texts::AGENTS.get(t.lang))
                .role("heading")
                .font(sans(13.5, 600.0, 26.0, -0.006))
                .color(t.text),
        )
        .child(row().center_y().gap(6.0).child(new_group_btn).child(button))
}

fn menu(t: &Tokens, s: &AppState, agents: &State) -> El {
    let filter = &s.panel.filter;
    let statuses = StatusFilter::EVERY.map(|status| {
        MenuItem::new(status_key(status), status.name())
            .detail(status.count(agents).to_string())
            .checked(filter.status == status)
            .build(t)
            .role("menuitemradio")
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.panel.filter.status = status;
                actions::close_menu(s, tx);
            })
    });
    let any = provider_item(
        t,
        None,
        tree::roots(agents).count(),
        filter.provider.is_none(),
    );
    let providers = PROVIDERS.map(|p| {
        provider_item(
            t,
            Some(p),
            provider_count(p, agents),
            filter.provider == Some(p),
        )
    });
    let foot = row()
        .px(8.0)
        .py(6.0)
        .gap(10.0)
        .center_y()
        .justify_between()
        .child(clear_button(
            t,
            "filter-clear",
            texts::CLEAR_FILTERS,
            filter.is_set(),
        ))
        .child(
            text(texts::agents(t.lang, tree::roots(agents).count()))
                .font(caption_1_regular())
                .color(t.board.text_tertiary),
        );
    let surface = ui::menu(t, "agents-menu", texts::FILTER.get(t.lang))
        .w(266.0)
        .child(ui::menu_label(t, texts::STATUS.get(t.lang)))
        .children(statuses)
        .child(ui::menu_divider(t))
        .child(ui::menu_label(t, texts::PROVIDER.get(t.lang)))
        .child(any)
        .children(providers)
        .child(ui::menu_divider(t))
        .child(foot);
    let surface = ui::attach(surface, FILTER_KEY, Side::Bottom, Align::End, ui::MENU_GAP);
    ui::dismissable(surface, FILTER_KEY, actions::close_menu)
}

pub fn status_key(status: StatusFilter) -> String {
    format!("filter-{}", status.name().to_lowercase())
}

fn provider_item(t: &Tokens, provider: Option<&'static str>, count: usize, active: bool) -> El {
    let name = provider.unwrap_or(texts::ANY.get(t.lang));
    let swatch = provider.map_or(t.board.foreground_icon_tertiary, |p| t.provider(p));
    MenuItem::new(format!("filter-{}", provider.unwrap_or("any")), name)
        .leading(ui::dot(swatch, 6.0))
        .detail(count.to_string())
        .checked(active)
        .build(t)
        .role("menuitemradio")
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.panel.filter.provider = provider;
            actions::close_menu(s, tx);
        })
}

pub fn status_tone(status: Status) -> DotTone {
    match status {
        Status::Done => DotTone::Green,
        Status::Running | Status::Planning => DotTone::Blue,
        Status::Gate => DotTone::Yellow,
        Status::Failed => DotTone::Red,
    }
}

pub fn status_name(status: Status) -> &'static str {
    match status {
        Status::Planning => "Planning",
        Status::Running => "Running",
        Status::Gate => "Gate",
        Status::Done => "Done",
        Status::Failed => "Failed",
    }
}

pub fn status_line(s: &AppState, agent: &Agent) -> String {
    let status = status_name(agent.status);
    if let Some(voice) = voice::status(s, &agent.id) {
        format!("{status} · {}", voice.get(s.lang()))
    } else if agent.output.is_empty() {
        status.into()
    } else {
        format!("{status} · {}", agent.output)
    }
}

pub fn folder(t: &Tokens, folder: &str, size: f32) -> El {
    el().pt(2.0)
        .px(if size < 10.0 { 5.0 } else { 6.0 })
        .pb(1.5)
        .max_w(136.0)
        .shrink()
        .radius(4.0)
        .fill(t.chip)
        .child(
            text(folder.to_string())
                .font(mono(size, 400.0, size * 1.3, -0.025))
                .color(t.chip_text)
                .truncate(),
        )
}

pub fn separator(t: &Tokens, size: f32, opacity: f32) -> El {
    text("·")
        .font(sans(size, 400.0, size * 1.45, 0.0))
        .color(t.muted)
        .opacity(opacity)
        .a11y_hidden()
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

fn group_toggle(t: &Tokens, s: &AppState, group: &Group, count: usize) -> El {
    let open = s.panel.expanded_groups.contains(&group.id);
    let help = if open {
        texts::HIDE_GROUP_AGENTS
    } else {
        texts::SHOW_GROUP_AGENTS
    };
    let id = group.id.clone();
    row()
        .key(format!("group-expand-{}", group.id))
        .role("button")
        .label(texts::toggle_group_agents(t.lang, open, count, &group.name))
        .help(help.get(t.lang))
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
        .on_press(move |s: &mut AppState, tx: &mut Tx| actions::toggle_group(s, &id, tx))
        .child(
            icon(&icons::CHEVRON_RIGHT, 16.0)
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
            text(texts::agents(t.lang, count))
                .font(caption_1_regular())
                .color(t.board.text_secondary)
                .group_color(t.board.text_primary)
                .a11y_hidden(),
        )
}

fn group_row(t: &Tokens, s: &AppState, group: &Group, now: i64) -> El {
    let state = s.client.state();
    let selected = matches!(&s.nav.active_chat, ActiveChat::Group(id) if id == &group.id);
    let member_names: Vec<String> = group
        .members
        .iter()
        .filter(|mid| group.chief.as_deref() != Some(mid.as_str()))
        .map(|mid| member_name(s, mid))
        .collect();
    let names_line = member_names.join(" · ");
    let chief_name = group.chief.as_deref().map(|id| member_name(s, id));
    let chief_line = texts::group_chief_line(t.lang, chief_name.as_deref());
    let group_agents = state.agents.group_agents(group);
    let live = group_agents
        .iter()
        .copied()
        .find(|agent| {
            state.agents.agent_is_group_chief(agent, group)
                && matches!(agent.status, Status::Planning | Status::Running)
        })
        .or_else(|| {
            group_agents
                .iter()
                .copied()
                .find(|agent| matches!(agent.status, Status::Planning | Status::Running))
        });
    let count_str = texts::agents(t.lang, group.members.len());
    let snippet = match group.messages.last() {
        Some(last) => {
            let who = match &last.sender {
                GroupSender::Owner => texts::YOU.get(t.lang),
                GroupSender::Chief => state.settings.chief.name.as_str(),
                GroupSender::Agent { name, .. } => name.as_str(),
            };
            let first = last.text.lines().next().unwrap_or("").trim();
            format!("{count_str} · {who}: {first}")
        }
        None => count_str,
    };
    let when = ago(t.lang, Units::Short, group.updated_at, now);
    let open_id = group.id.clone();
    let ctx_group = group.clone();
    let lang = t.lang;
    let agent_count = group_agents.len();
    let mut meta = row().h(16.0).gap(6.0).center_y().child(
        text(chief_line.clone())
            .font(sans(11.75, 500.0, 16.0, 0.001))
            .color(if chief_name.is_some() {
                t.board.accent_500
            } else {
                t.muted
            })
            .shrink()
            .truncate(),
    );
    if !names_line.is_empty() {
        meta = meta.child(separator(t, 11.0, 0.7)).child(
            text(names_line.clone())
                .font(sans(11.75, 400.0, 16.0, 0.001))
                .color(t.text_2)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );
    }

    row()
        .key(format!("group-row-{}", group.id))
        .role("button")
        .label(format!("{}, {}, {}", group.name, chief_line, names_line))
        .a11y_selected(selected)
        .w_full()
        .h(ROW_H)
        .px(10.0)
        .gap(12.0)
        .center_y()
        .radius(12.0)
        .fill(if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, -2.0, t.board.border_focus_ring)
        .child(group_chat::stacked_avatars(s, group, 28.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    row()
                        .h(18.0)
                        .gap(7.0)
                        .center_y()
                        .child(
                            text(group.name.clone())
                                .font(sans(13.0, 600.0, 18.0, -0.006))
                                .color(t.text)
                                .truncate(),
                        )
                        .children((agent_count > 0).then(|| group_toggle(t, s, group, agent_count)))
                        .child(spacer())
                        .child(
                            text(when)
                                .font(mono(10.5, 400.0, 16.0, -0.03))
                                .color(t.muted),
                        ),
                )
                .child(meta)
                .child(match live {
                    Some(agent) => row().h(15.0).center_y().child(working::agent_activity_row(
                        s,
                        t,
                        &agent.name,
                        agent.activity.as_ref(),
                        true,
                    )),
                    None => row().h(15.0).center_y().child(
                        text(snippet)
                            .font(sans(10.75, 400.0, 15.0, 0.002))
                            .color(t.text_3)
                            .truncate(),
                    ),
                }),
        )
        .on_press(move |s: &mut AppState| {
            s.nav.drawer = None;
            s.nav.active_chat = ActiveChat::Group(open_id.clone());
        })
        .on_secondary_press(move |s: &mut AppState, press, tx| {
            let grp = ctx_group.clone();
            let entries = vec![
                ContextEntry::item("open", texts::OPEN_GROUP.get(lang))
                    .icon(&icons::CHAT)
                    .symbol("bubble.left.and.bubble.right"),
                ContextEntry::item("edit", texts::EDIT_GROUP.get(lang))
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
                    "open" => {
                        s.nav.drawer = None;
                        s.nav.active_chat = ActiveChat::Group(grp.id.clone());
                    }
                    "edit" => s.panel.group_modal.open_edit(&grp),
                    "delete" => {
                        if matches!(&s.nav.active_chat, ActiveChat::Group(id) if id == &grp.id) {
                            s.nav.active_chat = ActiveChat::Chief;
                        }
                        s.client.send(Workspace::Agents(AgentCommand::RemoveGroup {
                            id: grp.id.clone(),
                        }));
                    }
                    _ => {}
                },
                tx,
            );
        })
}

fn group_agents(t: &Tokens, s: &AppState, group: &Group, now: i64) -> El {
    let state = s.client.state();
    let found = state.agents.group_agents(group);
    let mut ordered: Vec<&Agent> = Vec::new();
    if let Some(chief) = state.agents.group_chief_for(group)
        && found.iter().any(|agent| agent.id == chief.id)
    {
        ordered.push(chief);
    }
    for agent in found {
        if !ordered.iter().any(|seen| seen.id == agent.id) {
            ordered.push(agent);
        }
    }
    let rows = ordered
        .into_iter()
        .map(|agent| group_agent_row(t, s, agent, now));
    col()
        .key(format!("group-agents-{}", group.id))
        .role("list")
        .label(group.name.clone())
        .w_full()
        .gap(LIST_GAP)
        .pl(12.0)
        .pb(2.0)
        .children(rows)
}

fn group_agent_row(t: &Tokens, s: &AppState, agent: &Agent, now: i64) -> El {
    let working = matches!(agent.status, Status::Planning | Status::Running);
    let head = row()
        .h(18.0)
        .gap(7.0)
        .center_y()
        .child(
            text(agent.name.clone())
                .font(sans(12.5, 600.0, 18.0, -0.004))
                .color(t.text),
        )
        .child(folder(t, &agent.folder, 10.0))
        .child(spacer())
        .child(
            text(time::elapsed(agent, now))
                .font(mono(10.5, 400.0, 16.0, -0.03))
                .color(t.muted),
        );
    let meta = if working {
        row().h(16.0).center_y().child(working::agent_activity_row(
            s,
            t,
            &agent.name,
            agent.activity.as_ref(),
            true,
        ))
    } else {
        row()
            .h(15.0)
            .gap(6.0)
            .center_y()
            .child(ui::status_dot(t, status_tone(agent.status)))
            .child(
                text(status_line(s, agent))
                    .font(sans(10.75, 400.0, 15.0, 0.002))
                    .color(t.text_3)
                    .truncate(),
            )
            .child(separator(t, 10.75, 0.7))
            .child(
                text(agent.provider.clone())
                    .font(mono(10.0, 400.0, 15.0, -0.02))
                    .color(t.muted),
            )
    };
    pressable_row(t, s, agent)
        .w_full()
        .items_start()
        .gap(10.0)
        .pt(4.0)
        .pr(8.0)
        .pb(4.0)
        .pl(18.0)
        .child(avatar::deployed(
            agent,
            &s.client.state().settings,
            SUB_AVATAR,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(head)
                .child(
                    text(agent.task.clone())
                        .font(sans(11.5, 400.0, 15.0, 0.0))
                        .color(t.text_2)
                        .truncate(),
                )
                .child(meta),
        )
}

fn pressable_row(t: &Tokens, s: &AppState, agent: &Agent) -> El {
    let selected = drawer::agent(s).is_some_and(|a| a.id == agent.id);
    let id = agent.id.clone();
    let ctx_id = agent.id.clone();
    let is_working = matches!(agent.status, Status::Planning | Status::Running);
    let lang = t.lang;
    row()
        .key(row_key(&agent.id))
        .role("button")
        .label(format!(
            "{}, {}, {}",
            agent.name,
            agent.folder,
            status_line(s, agent)
        ))
        .a11y_selected(selected)
        .radius(12.0)
        .fill(if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, -2.0, t.board.border_focus_ring)
        .on_press(move |s: &mut AppState, tx: &mut Tx| actions::open_agent(s, id.clone(), tx))
        .on_secondary_press(move |s: &mut AppState, press, tx| {
            let aid = ctx_id.clone();
            let mut entries = vec![
                ContextEntry::item("open", texts::OPEN_CHAT.get(lang))
                    .icon(&icons::CHAT)
                    .symbol("bubble.left"),
                ContextEntry::item("group", texts::ADD_TO_GROUP.get(lang))
                    .icon(&icons::NAV_AGENTS)
                    .symbol("person.2"),
                ContextEntry::item("settings", texts::MANAGE_AGENTS.get(lang))
                    .icon(&icons::SETTINGS)
                    .symbol("gear"),
                ContextEntry::item("copy_id", texts::COPY_ID.get(lang))
                    .icon(&icons::COPY)
                    .symbol("doc.on.doc"),
                ContextEntry::Separator,
            ];
            if is_working {
                entries.push(
                    ContextEntry::item("stop", texts::STOP.get(lang))
                        .icon(&icons::CLOSE)
                        .symbol("stop.circle")
                        .destructive(),
                );
            }
            entries.push(
                ContextEntry::item("dismiss", texts::REMOVE.get(lang))
                    .icon(&icons::DELETE)
                    .symbol("trash")
                    .destructive(),
            );
            context_menu::open(
                s,
                press,
                entries,
                move |s, picked, tx| match picked {
                    "open" => actions::open_agent(s, aid.clone(), tx),
                    "group" => s.panel.group_modal.open_new(Some(aid.clone())),
                    "settings" => settings::open(s, crate::app::SettingsSection::Agents),
                    "copy_id" => {
                        tx.copy_then(aid.clone(), |_: &mut AppState, _, _| {});
                    }
                    "stop" => {
                        s.client
                            .send(Workspace::Agents(AgentCommand::Stop { agent: aid.clone() }));
                    }
                    "dismiss" => {
                        if drawer::agent(s).is_some_and(|a| a.id == aid) {
                            s.nav.drawer = None;
                        }
                        s.client.send(Workspace::Agents(AgentCommand::Dismiss {
                            agent: aid.clone(),
                        }));
                    }
                    _ => {}
                },
                tx,
            );
        })
}

fn agent_row(t: &Tokens, s: &AppState, agent: &Agent, now: i64, cx: &mut Cx<AppState>) -> El {
    let subs = tree::descendants(&s.client.state().agents, &agent.id).len();
    let head = row()
        .h(18.0)
        .gap(7.0)
        .center_y()
        .child(
            text(agent.name.clone())
                .font(sans(13.0, 600.0, 18.0, -0.006))
                .color(t.text),
        )
        .child(folder(t, &agent.folder, 10.0))
        .children((subs > 0).then(|| sub_toggle(t, s, agent, subs)))
        .child(spacer())
        .child(
            text(time::elapsed(agent, now))
                .font(mono(10.5, 400.0, 16.0, -0.03))
                .color(t.muted),
        );
    let meta = if matches!(agent.status, Status::Planning | Status::Running) {
        row().h(16.0).center_y().child(working::agent_activity_row(
            s,
            t,
            &agent.name,
            agent.activity.as_ref(),
            true,
        ))
    } else {
        row()
            .h(15.0)
            .gap(6.0)
            .center_y()
            .child(ui::status_dot(t, status_tone(agent.status)))
            .child(
                text(status_line(s, agent))
                    .font(sans(10.75, 400.0, 15.0, 0.002))
                    .color(t.text_3)
                    .truncate(),
            )
            .child(separator(t, 10.75, 0.7))
            .child(
                text(agent.provider.clone())
                    .font(mono(10.0, 400.0, 15.0, -0.02))
                    .color(t.muted),
            )
    };
    pressable_row(t, s, agent)
        .w_full()
        .h(ROW_H)
        .px(10.0)
        .gap(12.0)
        .center_y()
        .child(avatar::deployed(agent, &s.client.state().settings, AVATAR))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(head)
                .child(
                    text(agent.task.clone())
                        .font(sans(11.75, 400.0, 16.0, 0.001))
                        .color(t.text_2)
                        .truncate(),
                )
                .child(meta),
        )
        .children(
            s.client
                .state()
                .browser
                .session(&agent.id)
                .is_some()
                .then(|| browser::thumbnail(t, s, agent, cx)),
        )
        .children((subs > 0 && expanded(s, agent)).then(|| bridge(t)))
}

fn bridge(t: &Tokens) -> El {
    let bridge = Some((AXIS, (ROW_H + AVATAR) / 2.0));
    let guides = Guides {
        bridge,
        ..Guides::default()
    };
    tree_guides(t, guides).key("bridge")
}

fn sub_toggle(t: &Tokens, s: &AppState, agent: &Agent, count: usize) -> El {
    let open = expanded(s, agent);
    let ink = if tree::waits_for_owner(&s.client.state().agents, &agent.id) {
        t.board.status_dot_yellow
    } else {
        t.board.text_secondary
    };
    let help = if open {
        texts::HIDE_SUBAGENTS
    } else {
        texts::SHOW_SUBAGENTS
    };
    let id = agent.id.clone();
    row()
        .key(format!("agent-subs-{}", agent.id))
        .role("button")
        .label(texts::toggle_subagents(t.lang, open, count, &agent.name))
        .help(help.get(t.lang))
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
        .on_press(move |s: &mut AppState, tx: &mut Tx| actions::toggle_subagents(s, &id, tx))
        .child(
            icon(&icons::CHEVRON_RIGHT, 16.0)
                .color(ink)
                .group_color(t.board.foreground_icon_primary)
                .icon_rotation(if open {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                })
                .a11y_hidden(),
        )
        .child(
            text(format!("{count} sub"))
                .font(caption_1_regular())
                .color(ink)
                .group_color(t.board.text_primary)
                .a11y_hidden(),
        )
}

fn subagents(t: &Tokens, s: &AppState, parent: &Agent, now: i64) -> El {
    let branches = tree::branches(&s.client.state().agents, &parent.id);
    let rows = branches
        .iter()
        .map(|branch| tree_row(subagent(t, s, branch, now)).child(guides(t, branch)));
    tree_group(rows)
        .key(format!("agent-children-{}", parent.id))
        .label(texts::subagents_of(t.lang, &parent.name))
        .mt(-LIST_GAP)
        .mb(4.0)
}

fn axis(level: usize) -> f32 {
    AXIS + STEP * level as f32
}

fn guides(t: &Tokens, branch: &Branch) -> El {
    let level = branch.lasts.len() - 1;
    let top = 5.0;
    let guides = Guides {
        trunks: (0..level)
            .filter(|above| !branch.lasts[*above])
            .map(axis)
            .collect(),
        elbow: Some(Elbow {
            axis: axis(level),
            reach: REACH,
            middle: top + SUB_AVATAR / 2.0,
            last: branch.lasts[level],
        }),
        bridge: branch.parent.then(|| (axis(level + 1), top + SUB_AVATAR)),
    };
    tree_guides(t, guides)
}

fn subagent(t: &Tokens, s: &AppState, branch: &Branch, now: i64) -> El {
    let agent = branch.agent;
    let told = match voice::status(s, &agent.id) {
        Some(_) => status_line(s, agent),
        None => status_name(agent.status).into(),
    };
    pressable_row(t, s, agent)
        .items_start()
        .gap(8.0)
        .pt(4.0)
        .pr(8.0)
        .pb(4.0)
        .pl(axis(branch.lasts.len() - 1) + REACH)
        .child(avatar::agent(&agent.avatar, SUB_AVATAR))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    row()
                        .h(15.0)
                        .center_y()
                        .justify_between()
                        .child(
                            text(agent.name.clone())
                                .font(sans(11.5, 600.0, 15.0, -0.004))
                                .color(t.text),
                        )
                        .child(
                            text(time::elapsed(agent, now))
                                .font(mono(9.5, 400.0, 15.0, -0.03))
                                .color(t.muted),
                        ),
                )
                .child(
                    text(agent.task.clone())
                        .font(sans(11.0, 400.0, 14.0, 0.0))
                        .color(t.text_2)
                        .truncate(),
                )
                .child(
                    row()
                        .h(13.0)
                        .gap(6.0)
                        .center_y()
                        .child(ui::status_dot(t, status_tone(agent.status)))
                        .child(
                            text(told)
                                .font(sans(10.0, 400.0, 13.0, 0.0))
                                .color(t.text_3)
                                .truncate(),
                        )
                        .child(separator(t, 10.0, 0.65))
                        .child(
                            text(agent.provider.clone())
                                .font(mono(9.5, 400.0, 13.0, -0.02))
                                .color(t.muted),
                        ),
                ),
        )
}

fn placeholders(t: &Tokens) -> El {
    let row = |name: f32, task: f32| {
        row()
            .h(ROW_H)
            .px(10.0)
            .gap(12.0)
            .center_y()
            .child(skeleton_circle(t, AVATAR))
            .child(
                col()
                    .gap(8.0)
                    .child(skeleton_text(t, name, 14.0))
                    .child(skeleton_text(t, task, 12.0)),
            )
    };
    col()
        .key("agents-loading")
        .role("status")
        .label(texts::LOADING.get(t.lang))
        .busy(true)
        .mt(8.0)
        .gap(LIST_GAP)
        .children(
            [(96.0, 260.0), (72.0, 220.0), (110.0, 240.0), (84.0, 180.0)].map(|(a, b)| row(a, b)),
        )
}

fn foot(t: &Tokens, s: &AppState) -> Option<El> {
    let filter = &s.panel.filter;
    let searching = !s.panel.query.text.trim().is_empty();
    if !filter.is_set() && !searching {
        return None;
    }
    let only_active =
        filter.status == StatusFilter::Active && filter.provider.is_none() && !searching;
    let applied = if only_active {
        texts::ONLY_ACTIVE
    } else {
        texts::FILTERED
    };
    Some(
        row()
            .h(22.0)
            .mt(10.0)
            .px(10.0)
            .gap(12.0)
            .center_y()
            .justify_between()
            .child(
                text(applied.get(t.lang))
                    .font(sans(11.0, 400.0, 16.0, 0.0))
                    .color(t.muted),
            )
            .child(clear_button(t, "agents-clear", texts::CLEAR_FILTER, true)),
    )
}

fn clear_button(t: &Tokens, key: &str, label: Text, enabled: bool) -> El {
    LinkButton::new(key, label.get(t.lang))
        .kind(LinkKind::Secondary)
        .size(ButtonSize::Xs)
        .disabled(!enabled)
        .build(t)
        .on_press(actions::clear_filters)
}

fn no_matches(t: &Tokens) -> El {
    col()
        .mt(76.0)
        .px(30.0)
        .gap(8.0)
        .items_center()
        .child(
            text(texts::NO_MATCHES.get(t.lang))
                .font(sans(12.5, 600.0, 19.4, 0.0))
                .color(t.text),
        )
        .child(
            text(texts::NO_MATCHES_ABOUT.get(t.lang))
                .font(sans(12.0, 400.0, 18.6, 0.0))
                .color(t.muted),
        )
        .child(clear_button(t, "agents-clear", texts::CLEAR_FILTERS, true))
}

static EMPTY_EDGE: Icon = Icon::svg(
    "agents-empty-edge",
    r#"<svg viewBox="0 0 44 44"><path transform="translate(1.7 1.7)" d="M14 7h16c3.9 0 7 3.1 7 7v16c0 3.9-3.1 7-7 7H14c-3.9 0-7-3.1-7-7V14c0-3.9 3.1-7 7-7Z" fill="currentColor"/></svg>"#,
);
static EMPTY_PAPER: Icon = Icon::svg(
    "agents-empty-paper",
    r#"<svg viewBox="0 0 44 44"><path d="M14 7h16c3.9 0 7 3.1 7 7v16c0 3.9-3.1 7-7 7H14c-3.9 0-7-3.1-7-7V14c0-3.9 3.1-7 7-7Z" fill="currentColor"/></svg>"#,
);
static EMPTY_FACE: Icon = Icon::svg(
    "agents-empty-face",
    r#"<svg viewBox="0 0 44 44" fill="none" stroke="currentColor" stroke-linecap="round"><path d="M15.8 23.2Q18.1 25.6 20.4 23.2M23.6 23.2Q25.9 25.6 28.2 23.2" stroke-width="1.9"/><path d="M19.6 28.4Q22 29.8 24.4 28.4" stroke-width="1.7" opacity=".7"/></svg>"#,
);

fn no_agents(t: &Tokens, no_saved_agents: bool) -> El {
    let art = [
        (&EMPTY_EDGE, t.empty_edge),
        (&EMPTY_PAPER, t.empty_paper),
        (&EMPTY_FACE, t.empty_ink),
    ]
    .map(|(layer, color)| icon(layer, 56.0).absolute(0.0, 0.0).color(color));
    col()
        .grow(1.0)
        .items_center()
        .justify_center()
        .px(34.0)
        .pb(72.0)
        .child(el().size(56.0, 56.0).mb(18.0).a11y_hidden().children(art))
        .child(
            text(texts::NO_AGENTS.get(t.lang))
                .role("heading")
                .font(sans(13.5, 600.0, 20.0, -0.006))
                .color(t.text),
        )
        .child(
            text(texts::NO_AGENTS_ABOUT.get(t.lang))
                .font(sans(12.0, 400.0, 19.4, 0.0))
                .color(t.muted)
                .align(Align::Center)
                .mt(6.0)
                .max_w(248.0)
                .wrap(),
        )
        .children(no_saved_agents.then(|| {
            el().mt(16.0).child(
                Button::new("agents-empty-add", texts::ADD_AGENT.get(t.lang))
                    .kind(ButtonKind::Secondary)
                    .size(ButtonSize::Small)
                    .build(t)
                    .on_press(|s: &mut AppState| settings::open_add_agent(s)),
            )
        }))
}
