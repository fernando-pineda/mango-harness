use mh_i18n::Text;
use mh_protocol::{Command, Event, ProjectId, UnixMs, settings};
use rune::{
    Color, Cursor, Cx, El, Icon, ScrollSpec, Shadow, TextEdit, Tx, Waker, col, el, icon, row,
};

use crate::app::{AppState, SettingsSection};
use crate::theme::Tokens;
use crate::ui::{CloseSize, close_button, icons, sans, scrim};

mod brands;
mod chief;
mod credentials;
mod drafts;
mod general;
mod login;
mod mobile;
mod parts;
mod projects;
mod rules;
mod servers;
#[cfg(test)]
mod tests;
mod texts;

const NAV: [(SettingsSection, &str, Text, &Icon); 8] = [
    (
        SettingsSection::General,
        "general",
        texts::GENERAL,
        &icons::NAV_GENERAL,
    ),
    (
        SettingsSection::Chief,
        "chief",
        texts::CHIEF,
        &icons::NAV_CHIEF,
    ),
    (
        SettingsSection::Projects,
        "projects",
        texts::PROJECTS,
        &icons::NAV_PROJECTS,
    ),
    (
        SettingsSection::Rules,
        "rules",
        texts::RULES,
        &icons::NAV_RULES,
    ),
    (
        SettingsSection::Providers,
        "providers",
        texts::PROVIDERS,
        &icons::NAV_PROVIDERS,
    ),
    (
        SettingsSection::Connectors,
        "connectors",
        texts::CONNECTORS,
        &icons::NAV_CONNECTORS,
    ),
    (
        SettingsSection::BrowserSession,
        "browser",
        texts::BROWSER,
        &icons::NAV_BROWSER,
    ),
    (
        SettingsSection::Shortcuts,
        "shortcuts",
        texts::SHORTCUTS,
        &icons::NAV_SHORTCUTS,
    ),
];

#[derive(Default)]
pub struct SettingsState {
    answers: credentials::Answers,
    asking: Option<String>,
    awaiting: Vec<servers::Awaited>,
    code_asked_at: UnixMs,
    drafts: drafts::Drafts,
    logins: login::Logins,
    open_popover: Option<&'static str>,
    project: Option<ProjectId>,
    tools_of: Option<String>,
    add_server: bool,
    add_credentials: bool,
    was_online: bool,
    only_connected: bool,
    query: TextEdit,
    server_name: TextEdit,
    server_target: TextEdit,
}

impl SettingsState {
    fn toggle_popover(&mut self, key: &'static str) {
        self.open_popover = (self.open_popover != Some(key)).then_some(key);
    }
}

pub fn open(s: &mut AppState, section: SettingsSection) {
    drafts::commit(s);
    s.settings.open_popover = None;
    s.settings.tools_of = None;
    servers::close_form(s);
    s.settings.awaiting.clear();
    s.nav.settings = Some(section);
}

pub fn close(s: &mut AppState) {
    open(s, SettingsSection::default());
    s.nav.settings = None;
}

pub fn setup(s: &mut AppState, waker: Waker) {
    s.settings.logins.wake_with(waker);
}

pub fn poll(s: &mut AppState, events: &[Event]) {
    servers::follow(s, events);
    servers::forward_logins(s);
}

pub fn restore(s: &mut AppState, command: &Command) {
    match command {
        Command::Connectors(command) => servers::restore(s, command),
        Command::Settings(command) => drafts::restore(s, command),
        _ => {}
    }
}

fn step_back(s: &mut AppState) {
    if s.settings.tools_of.take().is_none() && !servers::close_form(s) {
        close(s);
    }
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let Some(section) = s.nav.settings else {
        return el();
    };
    let t = s.tokens();
    let (backdrop, shadow) = if s.dark() {
        (Color::srgb(0x080808).alpha(0.46), Color::BLACK)
    } else {
        (Color::srgb(0x141419).alpha(0.24), Color::srgb(0x141419))
    };
    let (far, near) = if s.dark() { (0.48, 0.22) } else { (0.16, 0.06) };
    let drop = |y, blur, alpha| Shadow {
        x: 0.0,
        y,
        blur,
        spread: 0.0,
        color: shadow.alpha(alpha),
        inset: false,
    };
    let (width, height) = cx.window_size();
    let modal = row()
        .key("settings")
        .role("dialog")
        .label(texts::SETTINGS.get(t.lang))
        .size((width * 0.9).min(1080.0), (height * 0.84).min(700.0))
        .radius(16.0)
        .fill(t.canvas)
        .border(1.0, t.line_strong)
        .border_layout()
        .box_shadow(drop(28.0, 72.0, far))
        .box_shadow(drop(4.0, 16.0, near))
        .modal_tx(true, |s: &mut AppState, _| close(s))
        .on_escape(|s: &mut AppState, _: &mut Tx| step_back(s))
        .focus_return("topbar-settings")
        .child(
            row()
                .w_full()
                .h_full()
                .clip_rounded(15.0)
                .child(sidebar(&t, section))
                .child(content(s, cx, &t, section)),
        )
        .child(
            close_button(
                &t,
                "settings-close",
                texts::CLOSE.get(t.lang),
                CloseSize::Sm,
            )
            .help(texts::CLOSE.get(t.lang))
            .pin(None, Some(12.0), Some(12.0), None)
            .on_press(close),
        );
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .child(scrim("settings-scrim", backdrop).backdrop_blur(5.0))
        .child(modal)
}

fn sidebar(t: &Tokens, section: SettingsSection) -> El {
    let mut nav = col().gap(2.0);
    for (target, id, name, glyph) in NAV {
        nav = nav.child(
            nav_item(t, id, name.get(t.lang), glyph, target == section).on_press(
                move |s: &mut AppState| {
                    open(s, target);
                },
            ),
        );
    }
    col()
        .w(208.0)
        .h_full()
        .pt(18.0)
        .px(10.0)
        .pb(14.0)
        .fill(t.panel)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.line)
        .border_layout()
        .child(el().px(8.0).pb(14.0).child(parts::line(
            texts::SETTINGS.get(t.lang),
            sans(14.5, 600.0, 21.0, -0.012),
            t.text,
        )))
        .child(nav)
}

fn nav_item(t: &Tokens, id: &str, name: &str, glyph: &'static Icon, active: bool) -> El {
    let (fill, weight, ink, tint) = if active {
        (t.selected, 500.0, t.text, t.text_2)
    } else {
        (Color::TRANSPARENT, 400.0, t.text_2, t.muted)
    };
    row()
        .key(format!("settings-nav-{id}"))
        .role("tab")
        .label(name)
        .checked(active)
        .h(32.0)
        .px(9.0)
        .gap(9.0)
        .center_y()
        .radius(8.0)
        .fill(fill)
        .hover(t.hover)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, t.blue)
        .child(icon(glyph, 15.0).color(tint).a11y_hidden())
        .child(
            parts::line(name, sans(12.5, weight, 18.0, 0.0), ink)
                .group_color(t.text)
                .a11y_hidden(),
        )
}

fn content(s: &AppState, cx: &Cx<AppState>, t: &Tokens, section: SettingsSection) -> El {
    let page = match section {
        _ if s.client.state().settings == settings::State::default() => {
            parts::help(texts::OFFLINE.get(t.lang), t)
        }
        SettingsSection::General => general::general(s, cx, t),
        SettingsSection::Chief => chief::view(s, t),
        SettingsSection::Projects => projects::view(s, t),
        SettingsSection::Rules => rules::view(s, t),
        SettingsSection::Providers => general::providers(s, cx, t),
        SettingsSection::Connectors => servers::view(s, t),
        SettingsSection::BrowserSession => general::browser(s, t),
        SettingsSection::Shortcuts => general::shortcuts(s, t),
    };
    col()
        .key(format!("settings-{section:?}"))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .pt(20.0)
        .pr(52.0)
        .pb(18.0)
        .pl(28.0)
        .scroll(ScrollSpec::default())
        .child(page)
}

pub mod scenes {
    use mh_protocol::connectors::Credential;

    use super::open;
    use crate::app::{AppState, SettingsSection};

    pub fn settings_general(s: &mut AppState) {
        open(s, SettingsSection::General);
    }

    pub fn settings_chief(s: &mut AppState) {
        open(s, SettingsSection::Chief);
    }

    pub fn settings_projects(s: &mut AppState) {
        open(s, SettingsSection::Projects);
    }

    pub fn settings_rules_skill(s: &mut AppState) {
        open(s, SettingsSection::Rules);
    }

    pub fn settings_providers(s: &mut AppState) {
        open(s, SettingsSection::Providers);
    }

    pub fn settings_connectors(s: &mut AppState) {
        open(s, SettingsSection::Connectors);
    }

    pub fn settings_connector_tools(s: &mut AppState) {
        open(s, SettingsSection::Connectors);
        s.settings.tools_of = Some("slack".into());
    }

    pub fn settings_connector_asks(s: &mut AppState) {
        let credentials = [Credential::ClientId, Credential::ClientSecret];
        s.edit_offline(|state| {
            let server = &mut state.connectors.servers[2];
            server.missing = credentials.into();
        });
        ask(s, 2);
    }

    pub fn settings_connector_refused(s: &mut AppState) {
        let password = Credential::Variable("DATABASE_URL".into());
        s.edit_offline(|state| {
            let server = &mut state.connectors.servers[8];
            server.credentials = vec![password.clone()];
            server.missing = vec![password];
        });
        ask(s, 8);
    }

    fn ask(s: &mut AppState, at: usize) {
        open(s, SettingsSection::Connectors);
        s.settings.asking = Some(s.client.state().connectors.servers[at].id.clone());
    }

    pub fn settings_add_connector(s: &mut AppState) {
        open(s, SettingsSection::Connectors);
        s.settings.add_server = true;
        s.settings.add_credentials = true;
    }

    pub fn settings_browser_session(s: &mut AppState) {
        open(s, SettingsSection::BrowserSession);
    }

    pub fn settings_shortcuts(s: &mut AppState) {
        open(s, SettingsSection::Shortcuts);
    }
}
