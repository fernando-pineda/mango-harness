use std::cell::RefCell;

use mh_i18n::Lang;
use mh_protocol::agents::Agent;
use mh_protocol::chat::Role;
use mh_protocol::{AgentId, GroupId, MessageId, ProjectId, UnixMs};
use rune::{
    Color, Cursor, Curve, Easing, El, Key, KeyEvent, ScrollSpec, TextEdit, Transition, Tx,
    TxHandler, col, el, icon, row, text,
};

use super::{composer, texts};
use crate::app::{AppState, Drawer, JourneysView, SettingsSection};
use crate::avatar;
use crate::settings;
use crate::theme::Tokens;
use crate::ui::{self, icons, mono, sans};

pub const TRIGGER_KEY: &str = "command-palette-trigger";
pub const OVERLAY_KEY: &str = "command-palette-overlay";
pub const PANEL_KEY: &str = "command-palette";
pub const INPUT_KEY: &str = "command-palette-input";
const FADE: Curve = Curve::tween(0.15, Easing::cubic(0.0, 0.0, 0.2, 1.0));
const MAX_MESSAGES: usize = 5;
const MAX_AGENTS: usize = 6;
const MAX_PROJECTS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteSection {
    Messages,
    AgentsAndGroups,
    Projects,
    Actions,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteTarget {
    ChiefMessage(MessageId),
    Agent(AgentId),
    Group(GroupId),
    Project(ProjectId),
    NewGroup,
    OpenJourneys,
    OpenSettings,
    ToggleSidebar,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteItem {
    pub section: PaletteSection,
    pub target: PaletteTarget,
    pub label: String,
    pub sub: Option<String>,
    pub desc: String,
    pub shortcut: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CacheKey {
    revision: u64,
    lang: Lang,
}

#[derive(Default)]
pub struct CommandPaletteState {
    pub open: bool,
    pub query: TextEdit,
    pub selected: usize,
    pub focus_input: bool,
    cache: RefCell<Option<(String, CacheKey, Vec<PaletteItem>)>>,
}

impl CommandPaletteState {
    pub fn open_fresh(&mut self) {
        self.open = true;
        self.query = TextEdit::default();
        self.selected = 0;
        self.focus_input = true;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.query = TextEdit::default();
        self.selected = 0;
        self.focus_input = false;
    }

    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open_fresh();
        }
    }

    fn results(&self, s: &AppState, lang: Lang, now: UnixMs) -> Vec<PaletteItem> {
        let key = CacheKey {
            revision: s.client.revision(),
            lang,
        };
        let q = self.query.text.trim().to_lowercase();
        if let Some((cached_q, cached_key, items)) = self.cache.borrow().as_ref()
            && *cached_q == q
            && *cached_key == key
        {
            return items.clone();
        }
        let items = compute_items(s, lang, now, &q);
        *self.cache.borrow_mut() = Some((q, key, items.clone()));
        items
    }
}

pub fn is_toggle_shortcut(ev: &KeyEvent) -> bool {
    ev.mods.cmd
        && !ev.mods.alt
        && !ev.mods.shift
        && matches!(&ev.key, Key::Text(s) if s.eq_ignore_ascii_case("p"))
}

pub fn on_key_preview(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if is_toggle_shortcut(ev) {
        s.command_palette.toggle();
        if s.command_palette.open {
            tx.focus_when_shown(INPUT_KEY, false);
        } else {
            tx.focus(composer::COMPOSER, false);
        }
        return true;
    }
    if !s.command_palette.open {
        return false;
    }
    match ev.key {
        Key::Escape => {
            s.command_palette.close();
            tx.focus(composer::COMPOSER, false);
            true
        }
        Key::Down => {
            let count = s
                .command_palette
                .results(s, s.lang(), s.frozen_now.unwrap_or(0))
                .len();
            if count > 0 {
                s.command_palette.selected = (s.command_palette.selected + 1) % count;
            }
            true
        }
        Key::Up => {
            let count = s
                .command_palette
                .results(s, s.lang(), s.frozen_now.unwrap_or(0))
                .len();
            if count > 0 {
                s.command_palette.selected = (s.command_palette.selected + count - 1) % count;
            }
            true
        }
        Key::Enter => {
            let items = s
                .command_palette
                .results(s, s.lang(), s.frozen_now.unwrap_or(0));
            if let Some(item) = items.get(s.command_palette.selected) {
                execute(s, item.target.clone(), tx);
            }
            true
        }
        _ => false,
    }
}

pub fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    if std::mem::take(&mut s.command_palette.focus_input) && s.command_palette.open {
        tx.focus_when_shown(INPUT_KEY, false);
    }
    false
}

fn matches_q(hay: &str, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let hay = hay.to_lowercase();
    q.split_whitespace().all(|tok| hay.contains(tok))
}

fn agent_status_text(lang: Lang, agent: &Agent) -> String {
    let base = texts::cmd_agent_status(lang, agent.status);
    if let Some(summary) = crate::panel::progress::short_label(lang, agent) {
        format!("{base} · {summary}")
    } else {
        base.to_owned()
    }
}

fn compute_items(s: &AppState, lang: Lang, now: UnixMs, q: &str) -> Vec<PaletteItem> {
    let state = s.client.state();
    let mut items = Vec::new();
    let chief_name = if state.settings.chief.name.trim().is_empty() {
        texts::CHIEF_DEFAULT_NAME.get(lang)
    } else {
        state.settings.chief.name.as_str()
    };

    let mut msg_count = 0usize;
    for msg in state.chat.messages.iter().rev() {
        let plain = match msg.role {
            Role::Chief => ui::plain(&msg.text),
            Role::Owner => msg.text.clone(),
        };
        let snippet = plain.split_whitespace().collect::<Vec<_>>().join(" ");
        if snippet.is_empty() {
            continue;
        }
        if !matches_q(&snippet, q) {
            continue;
        }
        let who = match msg.role {
            Role::Chief => chief_name,
            Role::Owner => texts::CMD_YOU.get(lang),
        };
        let local = s.local_time(msg.at);
        let desc = format!("{who} · {}:{:02}", local.hour, local.minute);
        items.push(PaletteItem {
            section: PaletteSection::Messages,
            target: PaletteTarget::ChiefMessage(msg.id.clone()),
            label: snippet,
            sub: None,
            desc,
            shortcut: None,
        });
        msg_count += 1;
        if msg_count >= MAX_MESSAGES {
            break;
        }
    }

    let mut ag_count = 0usize;
    for agent in state
        .agents
        .agents
        .iter()
        .filter(|a| a.parent.is_none() && a.is_active_in_panel())
    {
        let hay = format!("{} #{} {}", agent.name, agent.folder, agent.task);
        if !matches_q(&hay, q) {
            continue;
        }
        items.push(PaletteItem {
            section: PaletteSection::AgentsAndGroups,
            target: PaletteTarget::Agent(agent.id.clone()),
            label: agent.name.clone(),
            sub: Some(format!("#{}", agent.folder)),
            desc: agent_status_text(lang, agent),
            shortcut: None,
        });
        ag_count += 1;
        if ag_count >= MAX_AGENTS {
            break;
        }
    }
    for group in state.agents.bot_groups() {
        if ag_count >= MAX_AGENTS + 2 {
            break;
        }
        let hay = format!("{} {}", group.name, group.project.as_deref().unwrap_or(""));
        if !matches_q(&hay, q) {
            continue;
        }
        items.push(PaletteItem {
            section: PaletteSection::AgentsAndGroups,
            target: PaletteTarget::Group(group.id.clone()),
            label: group.name.clone(),
            sub: group.project.as_deref().map(|p| format!("#{p}")),
            desc: texts::cmd_group_desc(lang, group.members.len()),
            shortcut: None,
        });
        ag_count += 1;
    }

    let mut proj_count = 0usize;
    for project in &state.settings.projects {
        let hay = format!("{} #{} {}", project.name, project.id, project.path);
        if !matches_q(&hay, q) {
            continue;
        }
        items.push(PaletteItem {
            section: PaletteSection::Projects,
            target: PaletteTarget::Project(project.id.clone()),
            label: format!("#{}", project.id),
            sub: None,
            desc: texts::CMD_DESC_PROJECT.get(lang).to_owned(),
            shortcut: None,
        });
        proj_count += 1;
        if proj_count >= MAX_PROJECTS {
            break;
        }
    }

    let _ = now;
    let actions = [
        (
            PaletteTarget::NewGroup,
            texts::CMD_ACT_NEW_GROUP.get(lang),
            Some("⌘G"),
        ),
        (
            PaletteTarget::OpenJourneys,
            texts::CMD_ACT_JOURNEYS.get(lang),
            Some("⌘J"),
        ),
        (
            PaletteTarget::OpenSettings,
            texts::CMD_ACT_SETTINGS.get(lang),
            Some("⌘,"),
        ),
        (
            PaletteTarget::ToggleSidebar,
            texts::CMD_ACT_TOGGLE_SIDEBAR.get(lang),
            Some("⌘B"),
        ),
    ];
    for (target, label, shortcut) in actions {
        if matches_q(label, q) {
            items.push(PaletteItem {
                section: PaletteSection::Actions,
                target,
                label: label.to_owned(),
                sub: None,
                desc: String::new(),
                shortcut,
            });
        }
    }

    items
}

pub fn execute(s: &mut AppState, target: PaletteTarget, tx: &mut Tx) {
    s.command_palette.close();
    match target {
        PaletteTarget::ChiefMessage(_id) => {
            settings::close(s);
            s.nav.journeys = None;
            s.nav.drawer = None;
            tx.focus(composer::COMPOSER, false);
        }
        PaletteTarget::Agent(id) => {
            settings::close(s);
            s.nav.journeys = None;
            s.nav.panel_open = true;
            let is_bot = s
                .client
                .state()
                .agents
                .agents
                .iter()
                .any(|a| a.id == id && a.is_bot());
            if is_bot {
                s.nav.drawer = None;
                s.panel.progress_popover = None;
                s.panel.subagents_popover = None;
                s.panel.bots.tab = crate::panel::bots::PanelTab::Bots;
                s.panel.bots.open_bot(id);
                tx.scroll_to_bottom("drawer-body");
            } else {
                s.panel.bots.tab = crate::panel::bots::PanelTab::Deployed;
                s.panel.progress_popover = None;
                s.panel.subagents_popover = None;
                s.nav.drawer = Some(Drawer::Inspector(id));
                tx.scroll_to_bottom("drawer-body");
                tx.focus(crate::panel::drawer::CLOSE_KEY, false);
            }
        }
        PaletteTarget::Group(id) => {
            settings::close(s);
            s.nav.journeys = None;
            s.nav.drawer = None;
            s.nav.panel_open = true;
            s.panel.progress_popover = None;
            s.panel.subagents_popover = None;
            s.panel.bots.tab = crate::panel::bots::PanelTab::Bots;
            s.panel.bots.open_group(id);
            tx.scroll_to_bottom(crate::shell::group_chat::GROUP_SCROLL);
        }
        PaletteTarget::Project(id) => {
            settings::close(s);
            s.nav.journeys = None;
            s.nav.drawer = None;
            let token = format!("#{id} ");
            s.shell.composer.set_caret(s.shell.composer.text.len());
            s.shell.composer.insert(&token);
            tx.focus(composer::COMPOSER, false);
        }
        PaletteTarget::NewGroup => {
            settings::close(s);
            s.nav.journeys = None;
            s.nav.panel_open = true;
            s.panel.bots.tab = crate::panel::bots::PanelTab::Bots;
            crate::panel::bots::open_new_group_modal(s);
        }
        PaletteTarget::OpenJourneys => {
            settings::close(s);
            s.nav.journeys = Some(JourneysView::List);
        }
        PaletteTarget::OpenSettings => {
            settings::open(s, SettingsSection::default());
        }
        PaletteTarget::ToggleSidebar => {
            s.nav.panel_open = !s.nav.panel_open;
        }
    }
}

pub fn inline_trigger(s: &AppState) -> El {
    let t = s.tokens();
    let label = texts::CMD_PALETTE_OPEN.get(t.lang);
    el().key(TRIGGER_KEY)
        .role("button")
        .label(label)
        .help(label)
        .px(6.0)
        .py(3.0)
        .radius(6.0)
        .opacity(0.68)
        .hover_fill(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .child(
            row()
                .gap(1.5)
                .center_y()
                .a11y_hidden()
                .child(text("⌘").font(sans(11.0, 500.0, 14.0, 0.0)).color(t.text_3))
                .child(text("P").font(mono(11.0, 500.0, 14.0, 0.0)).color(t.text_3)),
        )
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.command_palette.toggle();
            if s.command_palette.open {
                tx.focus_when_shown(INPUT_KEY, false);
            }
        })
}

pub fn trigger(s: &AppState) -> El {
    inline_trigger(s).pin(Some(14.0), None, None, Some(12.0))
}

fn kbd_cap(t: &Tokens, keys: &str) -> El {
    let content = if let Some(rest) = keys.strip_prefix('⌘') {
        row()
            .gap(1.0)
            .center_y()
            .child(text("⌘").font(sans(10.5, 500.0, 13.0, 0.0)).color(t.text_3))
            .child(
                text(rest.to_owned())
                    .font(mono(10.5, 500.0, 13.0, 0.0))
                    .color(t.text_3),
            )
    } else {
        row().center_y().child(
            text(keys.to_owned())
                .font(sans(11.0, 500.0, 13.0, 0.0))
                .color(t.text_3),
        )
    };
    el().min_w(20.0)
        .h(20.0)
        .px(5.0)
        .center()
        .radius(5.0)
        .fill(t.chip)
        .child(content)
}

fn section_title(t: &Tokens, section: PaletteSection) -> &'static str {
    match section {
        PaletteSection::Messages => texts::CMD_SEC_MESSAGES.get(t.lang),
        PaletteSection::AgentsAndGroups => texts::CMD_SEC_AGENTS.get(t.lang),
        PaletteSection::Projects => texts::CMD_SEC_PROJECTS.get(t.lang),
        PaletteSection::Actions => texts::CMD_SEC_ACTIONS.get(t.lang),
    }
}

fn item_leading(s: &AppState, t: &Tokens, item: &PaletteItem) -> El {
    let state = s.client.state();
    match &item.target {
        PaletteTarget::ChiefMessage(_) => avatar::chief(&state.settings.chief.avatar, 18.0),
        PaletteTarget::Agent(id) => state
            .agents
            .agents
            .iter()
            .find(|a| &a.id == id)
            .map(|a| avatar::deployed_live(a, &state.settings, 18.0, &s.avatar_live, false))
            .unwrap_or_else(|| icon(&icons::NAV_AGENTS, 15.0).color(t.text_3)),
        PaletteTarget::Group(id) => state
            .agents
            .groups
            .iter()
            .find(|g| &g.id == id)
            .map(|g| super::group_chat::stacked_avatars(s, g, 18.0))
            .unwrap_or_else(|| icon(&icons::NAV_AGENTS, 15.0).color(t.text_3)),
        PaletteTarget::Project(_) => icon(&icons::FOLDER, 15.0).color(t.text_3).a11y_hidden(),
        PaletteTarget::NewGroup => icon(&icons::PLUS, 15.0).color(t.text_3).a11y_hidden(),
        PaletteTarget::OpenJourneys => icon(&icons::JOURNEYS, 15.0).color(t.text_3).a11y_hidden(),
        PaletteTarget::OpenSettings => icon(&icons::SETTINGS, 15.0).color(t.text_3).a11y_hidden(),
        PaletteTarget::ToggleSidebar => icon(&icons::PANEL, 15.0).color(t.text_3).a11y_hidden(),
    }
}

pub fn overlay(s: &AppState, now: UnixMs) -> Option<El> {
    if !s.command_palette.open {
        return None;
    }
    let t = s.tokens();
    let items = s.command_palette.results(s, t.lang, now);
    let selected = if items.is_empty() {
        0
    } else {
        s.command_palette.selected.min(items.len() - 1)
    };

    let search = ui::input(
        &t,
        &s.command_palette.query,
        sans(14.0, 400.0, 20.0, -0.008),
        texts::CMD_PALETTE_SEARCH.get(t.lang),
        "",
    )
    .key(INPUT_KEY)
    .autofocus()
    .single_line()
    .placeholder(texts::CMD_PALETTE_SEARCH.get(t.lang), t.text_3)
    .caret_color(t.board.accent_500)
    .w_full()
    .on_edit(|s: &mut AppState| &mut s.command_palette.query)
    .on_input_change(|s: &mut AppState, _: &mut Tx| s.command_palette.selected = 0);

    let search_row = row()
        .w_full()
        .h(44.0)
        .pl(14.0)
        .pr(12.0)
        .gap(10.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.palette_sep)
        .border_layout()
        .child(icon(&icons::SEARCH, 16.0).color(t.text_3).a11y_hidden())
        .child(el().grow(1.0).min_w(0.0).child(search))
        .child(kbd_cap(&t, "⌘P"));

    let mut list = col()
        .key("command-palette-list")
        .role("listbox")
        .w_full()
        .max_h(440.0)
        .padding(6.0)
        .gap(2.0)
        .scroll(ScrollSpec::default());

    if items.is_empty() {
        list = list.child(
            el().w_full().py(28.0).center().child(
                text(texts::CMD_PALETTE_EMPTY.get(t.lang))
                    .font(sans(13.0, 400.0, 18.0, 0.0))
                    .color(t.text_3),
            ),
        );
    } else {
        let mut last_section: Option<PaletteSection> = None;
        for (idx, item) in items.iter().enumerate() {
            if last_section != Some(item.section) {
                let top_pad = if last_section.is_some() { 8.0 } else { 4.0 };
                list = list.child(
                    el().w_full().pt(top_pad).px(8.0).pb(3.0).child(
                        text(section_title(&t, item.section))
                            .font(sans(11.5, 500.0, 15.0, 0.005))
                            .color(t.text_3),
                    ),
                );
                last_section = Some(item.section);
            }
            let active = idx == selected;
            let target = item.target.clone();
            let mut left = row()
                .grow(1.0)
                .min_w(0.0)
                .gap(9.0)
                .center_y()
                .child(
                    el().size(18.0, 18.0)
                        .center()
                        .shrink()
                        .child(item_leading(s, &t, item)),
                )
                .child(
                    text(item.label.clone())
                        .font(sans(13.0, 500.0, 18.0, -0.004))
                        .color(t.text)
                        .truncate()
                        .shrink(),
                );
            if let Some(sub) = &item.sub {
                left = left.child(
                    el().px(5.0)
                        .py(1.5)
                        .radius(4.0)
                        .fill(t.chip)
                        .shrink()
                        .child(
                            text(sub.clone())
                                .font(mono(10.5, 400.0, 13.0, -0.02))
                                .color(t.chip_text),
                        ),
                );
            }
            let right = if let Some(shortcut) = item.shortcut {
                Some(kbd_cap(&t, shortcut))
            } else if !item.desc.is_empty() {
                Some(
                    text(item.desc.clone())
                        .font(sans(12.0, 400.0, 16.0, 0.0))
                        .color(t.text_3)
                        .shrink()
                        .truncate(),
                )
            } else {
                None
            };
            list = list.child(
                row()
                    .key(format!("command-palette-item-{idx}"))
                    .role("option")
                    .a11y_selected(active)
                    .label(item.label.clone())
                    .w_full()
                    .h(36.0)
                    .px(9.0)
                    .gap(10.0)
                    .center_y()
                    .justify_between()
                    .radius(10.0)
                    .fill(if active {
                        t.selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .hover_fill(t.selected)
                    .cursor(Cursor::Pointer)
                    .on_hover_change(move |s: &mut AppState, inside, _| {
                        if inside {
                            s.command_palette.selected = idx;
                        }
                    })
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        execute(s, target.clone(), tx);
                    })
                    .child(left)
                    .children(right),
            );
        }
    }

    let footer = row()
        .w_full()
        .h(36.0)
        .px(14.0)
        .center_y()
        .justify_between()
        .border_sides([1.0, 0.0, 0.0, 0.0], t.palette_sep)
        .border_layout()
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(kbd_cap(&t, "↑"))
                .child(kbd_cap(&t, "↓"))
                .child(
                    text(texts::CMD_FOOT_NAV.get(t.lang))
                        .font(sans(11.5, 400.0, 14.0, 0.0))
                        .color(t.text_3),
                ),
        )
        .child(
            row()
                .gap(12.0)
                .center_y()
                .child(
                    row().gap(6.0).center_y().child(kbd_cap(&t, "↵")).child(
                        text(texts::CMD_FOOT_SELECT.get(t.lang))
                            .font(sans(11.5, 400.0, 14.0, 0.0))
                            .color(t.text_3),
                    ),
                )
                .child(
                    row().gap(6.0).center_y().child(kbd_cap(&t, "Esc")).child(
                        text(texts::CMD_FOOT_CLOSE.get(t.lang))
                            .font(sans(11.5, 400.0, 14.0, 0.0))
                            .color(t.text_3),
                    ),
                ),
        );

    let panel = ui::shadowed(col(), &t.board.shadow_dropdown)
        .key(PANEL_KEY)
        .role("dialog")
        .label(texts::CMD_PALETTE_OPEN.get(t.lang))
        .w(536.0)
        .max_h(540.0)
        .radius(16.0)
        .clip_rounded(16.0)
        .fill(t.panel)
        .border(1.0, t.board.border_button_default)
        .border_layout()
        .on_press(TxHandler::any(|tx| tx.live_only()))
        .on_key_preview(on_key_preview)
        .transition(Transition::scale(0.96).combined(Transition::opacity()))
        .transition_motion(FADE, FADE)
        .child(search_row)
        .child(list)
        .child(footer);

    Some(
        col()
            .key(OVERLAY_KEY)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .pt(108.0)
            .items_center()
            .fill(t.palette_scrim)
            .paint_order(2)
            .modal_exempt(true)
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                s.command_palette.close();
                tx.focus(composer::COMPOSER, false);
            })
            .on_escape(|s: &mut AppState, tx: &mut Tx| {
                s.command_palette.close();
                tx.focus(composer::COMPOSER, false);
            })
            .on_key(on_key_preview)
            .focusable(true)
            .transition(Transition::opacity())
            .transition_motion(FADE, FADE)
            .child(panel),
    )
}

#[cfg(test)]
mod tests {
    use rune::{Env, Mods, Runtime};

    use super::*;
    use crate::app;

    fn shortcut(cmd: bool, key: Key) -> KeyEvent {
        KeyEvent {
            key,
            mods: Mods {
                cmd,
                ..Mods::default()
            },
        }
    }

    #[test]
    fn command_palette_toggles_filters_navigates_and_executes() {
        let mut state = AppState::demo();
        state.nav.bots_v2 = false;
        let mut rt = Runtime::new(state, app::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(!rt.state.command_palette.open);

        rt.click(TRIGGER_KEY);
        rt.frame(0.0);
        rt.frame(0.0);
        assert!(rt.state.command_palette.open);
        let focused_key = rt
            .elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key);
        assert_eq!(focused_key.as_deref(), Some(INPUT_KEY));

        let before_count = rt
            .state
            .command_palette
            .results(&rt.state, Lang::En, mh_fixtures::NOW_MS)
            .len();
        assert!(before_count >= 6);

        rt.key(KeyEvent::from(Key::Text("journeys".into())));
        rt.frame(0.0);
        let filtered = rt
            .state
            .command_palette
            .results(&rt.state, Lang::En, mh_fixtures::NOW_MS);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].target, PaletteTarget::OpenJourneys);

        rt.key(KeyEvent::from(Key::Enter));
        rt.frame(0.0);
        assert!(!rt.state.command_palette.open);
        assert_eq!(rt.state.nav.journeys, Some(JourneysView::List));

        rt.key(shortcut(true, Key::Text("p".into())));
        rt.frame(0.0);
        assert!(rt.state.command_palette.open);

        rt.key(KeyEvent::from(Key::Down));
        rt.frame(0.0);
        assert_eq!(rt.state.command_palette.selected, 1);

        rt.key(KeyEvent::from(Key::Escape));
        rt.frame(0.0);
        assert!(!rt.state.command_palette.open);
    }

    #[test]
    fn topbar_uses_3d_icon_and_hides_controls_in_fullscreen() {
        let mut rt = Runtime::new(
            AppState::demo(),
            app::view,
            (1440.0, 900.0),
            Env::new(true, 1.0),
        );
        rt.update(|s, _| s.demo_fullscreen = Some(false));
        rt.frame(0.5);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("topbar-app-icon"))
        );
        assert!(
            !rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("Mango Harness"))
        );
        let windowed_x = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("topbar-app-icon"))
            .unwrap()
            .rect[0];

        rt.update(|s, _| s.demo_fullscreen = Some(true));
        rt.frame(0.5);
        let fullscreen_x = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("topbar-app-icon"))
            .unwrap()
            .rect[0];
        assert!(fullscreen_x < windowed_x);
    }
}
