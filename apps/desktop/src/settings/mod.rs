use mh_client::Failure;
use mh_protocol::{Command, ProjectId, settings};
use rune::{Color, Cursor, Cx, El, Icon, ScrollSpec, Shadow, TextEdit, Tx, col, el, icon, row};

use crate::app::{AppState, SettingsSection};
use crate::theme::Tokens;
use crate::ui::{icon_button, icons, sans, scrim};

mod brands;
mod chief;
mod drafts;
mod general;
mod mobile;
mod parts;
mod projects;
mod rules;
mod servers;
#[cfg(test)]
mod tests;

const NAV: [(SettingsSection, &str, &str, &Icon); 8] = [
    (
        SettingsSection::General,
        "general",
        "General",
        &icons::NAV_GENERAL,
    ),
    (
        SettingsSection::Chief,
        "chief",
        "Agente principal",
        &icons::NAV_CHIEF,
    ),
    (
        SettingsSection::Projects,
        "projects",
        "Proyectos",
        &icons::NAV_PROJECTS,
    ),
    (
        SettingsSection::Rules,
        "rules",
        "Reglas y skill",
        &icons::NAV_RULES,
    ),
    (
        SettingsSection::Providers,
        "providers",
        "Proveedores",
        &icons::NAV_PROVIDERS,
    ),
    (
        SettingsSection::Connectors,
        "connectors",
        "Conectores",
        &icons::NAV_CONNECTORS,
    ),
    (
        SettingsSection::BrowserSession,
        "browser",
        "Sesión browser",
        &icons::NAV_BROWSER,
    ),
    (
        SettingsSection::Shortcuts,
        "shortcuts",
        "Atajos",
        &icons::NAV_SHORTCUTS,
    ),
];

#[derive(Default)]
pub struct SettingsState {
    awaiting: Vec<servers::Awaited>,
    drafts: drafts::Drafts,
    open_popover: Option<&'static str>,
    pairing: Option<mobile::Pairing>,
    project: Option<ProjectId>,
    tools_of: Option<String>,
    add_server: bool,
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
    s.settings.add_server = false;
    s.settings.awaiting.clear();
    s.nav.settings = Some(section);
}

pub fn close(s: &mut AppState) {
    open(s, SettingsSection::default());
    s.nav.settings = None;
}

pub fn report_failures(s: &mut AppState, tx: &mut Tx) {
    servers::forget_connected(s);
    for failure in s.client.take_failures() {
        report(s, &failure, tx);
    }
}

fn report(s: &mut AppState, failure: &Failure, tx: &mut Tx) {
    match &failure.command {
        Command::Connectors(command) => servers::restore(s, command),
        Command::Settings(command) => drafts::restore(s, command),
        _ => {}
    }
    s.notify(format!("No se aplicó el cambio: {}", failure.error), tx);
}

fn step_back(s: &mut AppState) {
    if s.settings.tools_of.take().is_none() && !std::mem::take(&mut s.settings.add_server) {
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
        .label("Settings")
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
            icon_button(
                &t,
                "settings-close",
                "Cerrar Settings",
                &icons::CLOSE_SMALL,
                14.0,
                28.0,
            )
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
        nav = nav.child(nav_item(t, id, name, glyph, target == section).on_press(
            move |s: &mut AppState| {
                open(s, target);
            },
        ));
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
            "Settings",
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
            parts::help("Sin conexión con el daemon.", t)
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

    pub fn settings_browser_session(s: &mut AppState) {
        open(s, SettingsSection::BrowserSession);
    }

    pub fn settings_shortcuts(s: &mut AppState) {
        open(s, SettingsSection::Shortcuts);
    }
}
