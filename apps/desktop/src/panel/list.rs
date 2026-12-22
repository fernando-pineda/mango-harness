use mh_i18n::Text;
use mh_protocol::agents::{Agent, State, Status};
use rune::{
    Align, Color, Cursor, Cx, El, HasPopup, Icon, ScrollSpec, Side, Tx, col, el, icon, row, spacer,
    text,
};

use super::filter::{PROVIDERS, StatusFilter, provider_count};
use super::{actions, browser, drawer, texts, time, tree};
use crate::app::AppState;
use crate::avatar;
use crate::theme::{ROW_H, Tokens};
use crate::ui::{self, ButtonSize, LinkButton, LinkKind, icons, mono, sans};

pub const FILTER_KEY: &str = "agents-filter";
const PANEL_SHARE: f32 = 0.36;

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
    let idle = agents.agents.is_empty();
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
        return pane.children(s.ready.then(|| no_agents(&t)));
    }
    let shown = s.panel.filter.apply(&s.panel.query.text, agents);
    let pane = pane.child(
        el().pt(8.0).px(2.0).child(
            ui::search_field(
                &t,
                "agents-search",
                &s.panel.query,
                texts::SEARCH.get(t.lang),
                26.0,
                |s: &mut AppState| &mut s.panel.query,
            )
            .grow(1.0),
        ),
    );
    if shown.is_empty() {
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
    pane.child(
        col()
            .key("agents-list")
            .role("list")
            .mt(8.0)
            .gap(2.0)
            .min_h(0.0)
            .shrink()
            .scroll(ScrollSpec::default())
            .children(rows),
    )
    .children(foot(&t, s))
}

fn title_row(t: &Tokens, s: &AppState, agents: &State, idle: bool) -> El {
    let open = s.panel.menu_open && !idle;
    let button = row()
        .key(FILTER_KEY)
        .role("button")
        .label(texts::filter_by(t.lang, &s.panel.filter.label(agents)))
        .has_popup(HasPopup::Menu)
        .expanded(open)
        .h(26.0)
        .pl(10.0)
        .pr(8.0)
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .border(1.0, t.line_strong)
        .border_layout()
        .fill(if open { t.selected } else { Color::TRANSPARENT })
        .hover(t.hover)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.blue)
        .child(
            text(s.panel.filter.label(agents))
                .font(sans(11.5, 500.0, 16.7, -0.002))
                .color(if open { t.text } else { t.text_2 })
                .group_color(t.text)
                .a11y_hidden(),
        )
        .child(
            icon(&icons::CHEVRON_DOWN, 16.0)
                .color(t.muted)
                .icon_rotation(if open { std::f32::consts::PI } else { 0.0 })
                .a11y_hidden(),
        );
    let button = if idle {
        button.opacity(0.55).disabled(true)
    } else {
        button.on_press(actions::toggle_menu)
    };
    let button = if open {
        button.portal(ui::POPOVERS, menu(t, s, agents))
    } else {
        button
    };
    row()
        .h(26.0)
        .px(2.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .child(
            text(texts::AGENTS.get(t.lang))
                .role("heading")
                .font(sans(13.5, 600.0, 26.0, -0.006))
                .color(t.text),
        )
        .child(button)
}

fn menu(t: &Tokens, s: &AppState, agents: &State) -> El {
    let filter = &s.panel.filter;
    let statuses = StatusFilter::EVERY.map(|status| {
        menu_item(
            t,
            &format!("filter-{}", status.name().to_lowercase()),
            status.label(agents),
            None,
            filter.status == status,
        )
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
        .mt(4.0)
        .pt(8.0)
        .px(8.0)
        .pb(3.0)
        .gap(10.0)
        .center_y()
        .justify_between()
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line_soft)
        .border_layout()
        .child(clear_button(
            t,
            "filter-clear",
            texts::CLEAR_FILTERS,
            filter.is_set(),
        ))
        .child(
            text(texts::agents(t.lang, tree::roots(agents).count()))
                .font(mono(10.0, 400.0, 14.5, 0.0))
                .color(t.muted),
        );
    let surface = ui::popover_surface(t, "agents-menu", texts::FILTER.get(t.lang), 12.0)
        .role("menu")
        .w(260.0)
        .padding(6.0)
        .border_layout()
        .child(ui::menu_label(t, texts::STATUS.get(t.lang)))
        .children(statuses)
        .child(
            el().h(1.0)
                .mt(6.0)
                .mx(6.0)
                .mb(4.0)
                .fill(t.line_soft)
                .a11y_hidden(),
        )
        .child(ui::menu_label(t, texts::PROVIDER.get(t.lang)))
        .child(any)
        .children(providers)
        .child(foot)
        .anchored(FILTER_KEY, Side::Bottom, Align::End, 8.0);
    ui::dismissable(surface, FILTER_KEY, actions::close_menu)
}

fn provider_item(t: &Tokens, provider: Option<&'static str>, count: usize, active: bool) -> El {
    let name = provider.unwrap_or(texts::ANY.get(t.lang));
    let swatch = provider.map_or(t.muted.alpha(0.7), |p| t.provider(p));
    menu_item(
        t,
        &format!("filter-{}", provider.unwrap_or("any")),
        name.to_string(),
        Some((swatch, count)),
        active,
    )
    .on_press(move |s: &mut AppState, tx: &mut Tx| {
        s.panel.filter.provider = provider;
        actions::close_menu(s, tx);
    })
}

fn menu_item(
    t: &Tokens,
    key: &str,
    label: String,
    swatch: Option<(Color, usize)>,
    active: bool,
) -> El {
    let weight = if active { 500.0 } else { 400.0 };
    let style = |weight| sans(12.0, weight, 17.4, 0.0);
    let ink = if active { t.text } else { t.text_2 };
    let item = ui::menu_item(t, key, label.clone(), active)
        .role("menuitemradio")
        .pr(8.0)
        .gap(7.0)
        .children(swatch.map(|(color, _)| ui::dot(color, 6.0)))
        .child(
            text(label)
                .font(style(weight))
                .color(ink)
                .group_color(t.text)
                .a11y_hidden(),
        )
        .children(
            swatch.map(|(_, count)| text(format!("({count})")).font(style(400.0)).color(t.muted)),
        )
        .child(spacer());
    if active {
        item.child(icon(&icons::CHECK, 14.0).color(t.blue).a11y_hidden())
    } else {
        item
    }
}

pub fn status_color(t: &Tokens, status: Status) -> Color {
    match status {
        Status::Done => t.green,
        Status::Running | Status::Planning => t.blue,
        Status::Gate => t.amber,
        Status::Failed => t.red,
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

pub fn status_line(agent: &Agent) -> String {
    let status = status_name(agent.status);
    if agent.output.is_empty() {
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

fn pressable_row(t: &Tokens, s: &AppState, agent: &Agent) -> El {
    let selected = drawer::agent(s).is_some_and(|a| a.id == agent.id);
    let id = agent.id.clone();
    row()
        .key(row_key(&agent.id))
        .role("button")
        .label(format!(
            "{}, {}, {}",
            agent.name,
            agent.folder,
            status_line(agent)
        ))
        .a11y_selected(selected)
        .fill(if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, -2.0, t.blue)
        .on_press(move |s: &mut AppState, tx: &mut Tx| actions::open_agent(s, id.clone(), tx))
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
    let meta = row()
        .h(15.0)
        .gap(6.0)
        .center_y()
        .child(ui::dot(status_color(t, agent.status), 5.0))
        .child(
            text(status_line(agent))
                .font(sans(10.75, 400.0, 15.0, 0.002))
                .color(t.text_3)
                .truncate(),
        )
        .child(separator(t, 10.75, 0.7))
        .child(
            text(agent.provider.clone())
                .font(mono(10.0, 400.0, 15.0, -0.02))
                .color(t.muted),
        );
    pressable_row(t, s, agent)
        .w_full()
        .h(ROW_H)
        .px(10.0)
        .gap(12.0)
        .center_y()
        .radius(11.0)
        .child(avatar::agent(&agent.avatar, 38.0))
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
            agent
                .browser_active
                .then(|| browser::thumbnail(t, s, agent, cx)),
        )
}

fn sub_toggle(t: &Tokens, s: &AppState, agent: &Agent, count: usize) -> El {
    let open = expanded(s, agent);
    let ink = if tree::waits_for_owner(&s.client.state().agents, &agent.id) {
        t.amber
    } else {
        t.muted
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
        .h(16.0)
        .pl(3.0)
        .pr(5.0)
        .gap(3.0)
        .center_y()
        .radius(5.0)
        .hover(t.hover)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 2.0, t.blue)
        .on_press(move |s: &mut AppState| actions::toggle_subagents(s, &id))
        .child(
            icon(&icons::CHEVRON_RIGHT, 14.0)
                .color(ink)
                .group_color(t.text)
                .icon_rotation(if open {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                })
                .a11y_hidden(),
        )
        .child(
            text(format!("{count} sub"))
                .font(mono(9.0, 400.0, 9.0, -0.02))
                .color(ink)
                .group_color(t.text)
                .a11y_hidden(),
        )
}

fn subagents(t: &Tokens, s: &AppState, parent: &Agent, now: i64) -> El {
    let children = tree::descendants(&s.client.state().agents, &parent.id);
    col()
        .key(format!("agent-children-{}", parent.id))
        .role("group")
        .label(texts::subagents_of(t.lang, &parent.name))
        .mt(-1.0)
        .ml(29.0)
        .mb(5.0)
        .pl(14.0)
        .py(2.0)
        .gap(2.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], t.line)
        .border_layout()
        .children(children.into_iter().map(|a| subagent(t, s, a, now)))
}

fn subagent(t: &Tokens, s: &AppState, agent: &Agent, now: i64) -> El {
    pressable_row(t, s, agent)
        .items_start()
        .gap(8.0)
        .pt(4.0)
        .pr(8.0)
        .pb(4.0)
        .pl(2.0)
        .radius(8.0)
        .child(avatar::agent(&agent.avatar, 24.0))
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
                        .child(ui::dot(status_color(t, agent.status), 4.0))
                        .child(
                            text(status_name(agent.status))
                                .font(sans(10.0, 400.0, 13.0, 0.0))
                                .color(t.text_3),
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

fn no_agents(t: &Tokens) -> El {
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
}
