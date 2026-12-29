use mh_i18n::Text;
use mh_protocol::{Command, Event, ProjectId, UnixMs, settings};
use rune::{Cx, El, Icon, TextEdit, Tx, Waker, el, row};

use crate::app::{AppState, SettingsSection};
use crate::theme::Tokens;
use crate::ui::{MODAL_RADIUS, icons, modal, modal_backdrop, modal_rail, rail_item};

mod agents;
mod brands;
pub(crate) mod chief;
mod credentials;
mod drafts;
mod general;
mod login;
mod machines;
mod mobile;
mod parts;
mod projects;
mod rules;
mod server_menu;
mod servers;
#[cfg(test)]
mod tests;
mod texts;
mod watchers;

pub use texts::NO_BROWSER;

pub fn open_add_agent(s: &mut AppState) {
    open(s, SettingsSection::Agents);
    agents::open_new_agent(s);
}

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
        SettingsSection::Agents,
        "agents",
        texts::AGENTS,
        &icons::NAV_AGENTS,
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
        SettingsSection::Machines,
        "machines",
        texts::MACHINES,
        &icons::NAV_MACHINES,
    ),
];

#[derive(Default)]
pub struct SettingsState {
    acting: Option<server_menu::Acting>,
    answers: credentials::Answers,
    asking: Option<String>,
    awaiting: Vec<servers::Awaited>,
    code_asked_at: UnixMs,
    drafts: drafts::Drafts,
    logins: login::Logins,
    open_popover: Option<String>,
    pub(super) model_query: TextEdit,
    project: Option<ProjectId>,
    adding_project: bool,
    removing_project: Option<ProjectId>,
    tools_of: Option<String>,
    add_server: bool,
    add_credentials: bool,
    was_online: bool,
    only_connected: bool,
    query: TextEdit,
    server_name: TextEdit,
    server_target: TextEdit,
    pub(super) avatar_anim: chief::AvatarCreatorState,
    pub(super) agent_editor: agents::AgentEditor,
    pub(super) machines: machines::MachinesState,
    pub(super) folder_browser: projects::FolderBrowser,
    pub(super) connectors_tab: usize,
    pub(super) providers_tab: usize,
    pub(super) watchers: watchers::WatchersUiState,
    pub(super) confirm_delete_agent: Option<String>,
    pub(super) deleting_agent: bool,
    pub(super) registry_query: TextEdit,
}

impl SettingsState {
    fn toggle_popover(&mut self, key: &str) {
        let is_open = self.open_popover.as_deref() == Some(key);
        self.open_popover = (!is_open).then(|| key.to_owned());
        self.model_query = TextEdit::default();
    }
}

pub fn open(s: &mut AppState, section: SettingsSection) {
    if s.nav.settings == Some(SettingsSection::Projects) {
        projects::close_form(s);
    }
    if s.nav.settings == Some(SettingsSection::Agents) {
        agents::close_form(s);
    }
    drafts::commit(s);
    s.settings.acting = None;
    s.settings.removing_project = None;
    s.settings.open_popover = None;
    s.settings.model_query = TextEdit::default();
    s.settings.tools_of = None;
    s.settings.avatar_anim.color_open = false;
    s.settings.folder_browser.close();
    s.settings.watchers.close_popovers();
    s.settings.confirm_delete_agent = None;
    s.settings.deleting_agent = false;
    servers::close_form(s);
    s.settings.awaiting.clear();
    s.nav.settings = Some(section);
    if section == SettingsSection::Chief {
        chief::sync_state(s);
    } else if section == SettingsSection::Machines {
        machines::refresh(s);
    }
}

pub fn close(s: &mut AppState) {
    open(s, SettingsSection::default());
    s.nav.settings = None;
}

pub fn setup(s: &mut AppState, waker: Waker) {
    s.settings.logins.wake_with(waker.clone());
    s.settings.machines.wake_with(waker.clone());
    s.settings.folder_browser.wake_with(waker);
}

pub fn poll(s: &mut AppState, events: &[Event], clock: f64, tx: &mut Tx) -> bool {
    servers::follow(s, events);
    servers::forward_logins(s);
    let mut changed = chief::tick(s, clock, tx);
    changed |= s.settings.machines.poll();
    changed |= s.settings.folder_browser.poll();
    changed
}

pub fn restore(s: &mut AppState, command: &Command) {
    match command {
        Command::Connectors(command) => servers::restore(s, command),
        Command::Settings(command) => drafts::restore(s, command),
        _ => {}
    }
}

fn step_back(s: &mut AppState, tx: &mut Tx) {
    if s.settings.confirm_delete_agent.take().is_some() {
        s.settings.deleting_agent = false;
        return;
    }
    if s.settings.folder_browser.close() {
        return;
    }
    let is_new = s.settings.adding_project;
    if is_new && s.nav.settings == Some(SettingsSection::Projects) {
        projects::cancel(s, tx);
    } else if s.nav.settings == Some(SettingsSection::Agents) && agents::close_form(s) {
    } else if s.settings.tools_of.take().is_none() && !servers::close_form(s) {
        close(s);
    }
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let layer = el()
        .key("settings-layer")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center();
    let Some(section) = s.nav.settings else {
        return layer;
    };
    let t = s.tokens();
    let title = texts::SETTINGS.get(t.lang);
    let nav = NAV.map(|(target, id, name, glyph)| {
        rail_item(
            &t,
            format!("settings-nav-{id}"),
            name.get(t.lang),
            glyph,
            target == section,
        )
        .on_press(move |s: &mut AppState| open(s, target))
    });
    let (width, height) = cx.window_size();
    let window = modal(&t, "settings", title)
        .size((width * 0.9).min(1080.0), (height * 0.84).min(700.0))
        .modal_tx(true, |s: &mut AppState, _| close(s))
        .modal_scope(crate::app::BELOW_TOPBAR)
        .on_escape(step_back)
        .focus_return("topbar-settings")
        .child(
            row()
                .w_full()
                .h_full()
                .clip_rounded(MODAL_RADIUS)
                .child(modal_rail(&t, width, title, nav.into()))
                .child(content(s, cx, &t, section)),
        );
    layer
        .child(modal_backdrop("settings-scrim"))
        .child(window)
        .children(agents::delete_dialog(s, &t))
}

fn content(s: &AppState, cx: &Cx<AppState>, t: &Tokens, section: SettingsSection) -> El {
    match section {
        _ if s.client.state().settings == settings::State::default() => parts::page(
            "settings-offline",
            parts::header(t, el(), None),
            parts::help(texts::OFFLINE.get(t.lang), t),
        ),
        SettingsSection::General => general::general(s, cx, t),
        SettingsSection::Chief => chief::view(s, cx, t),
        SettingsSection::Agents => agents::view(s, cx, t),
        SettingsSection::Projects => projects::view(s, cx, t),
        SettingsSection::Rules => rules::view(s, t),
        SettingsSection::Providers => general::providers(s, cx, t),
        SettingsSection::Connectors => servers::view(s, t),
        SettingsSection::Machines => machines::view(s, cx, t),
    }
}

pub mod scenes {
    use mh_protocol::connectors::Credential;

    use super::{open, texts};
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
        s.settings.connectors_tab = 0;
    }

    pub fn settings_watchers(s: &mut AppState) {
        open(s, SettingsSection::Connectors);
        s.settings.connectors_tab = 1;
        super::watchers::expand(s, "sentry-prod");
    }

    pub fn settings_watchers_slack(s: &mut AppState) {
        open(s, SettingsSection::Connectors);
        s.settings.connectors_tab = 1;
        s.edit_offline(|state| {
            let agent_id = state.agents.agents.first().map(|a| a.id.clone());
            if let Some(w) = state
                .connectors
                .watchers
                .iter_mut()
                .find(|w| w.id == "slack-alerts")
            {
                w.status = mh_protocol::connectors::WatcherStatus::Escalated;
                w.escalated_to = Some("shield".into());
                w.routed_agent = agent_id;
            }
        });
        super::watchers::expand(s, "slack-alerts");
    }

    pub fn settings_agents(s: &mut AppState) {
        let lang = s.lang();
        open(s, SettingsSection::Agents);
        s.edit_offline(|state| {
            state.settings.agents = vec![
                mh_protocol::settings::AgentProfile {
                    id: "builder".into(),
                    name: super::texts::DEMO_AGENT_BUILDER_NAME.get(lang).into(),
                    avatar: mh_protocol::settings::Avatar {
                        expression: "neutral".into(),
                        shape: "bean".into(),
                        color: "durazno".into(),
                    },
                    provider: "google".into(),
                    model: "gemini-2.5-flash".into(),
                    effort: "high".into(),
                    instructions: super::texts::DEMO_AGENT_BUILDER.get(lang).into(),
                    default_project: None,
                },
                mh_protocol::settings::AgentProfile {
                    id: "contador".into(),
                    name: super::texts::DEMO_AGENT_CONTADOR_NAME.get(lang).into(),
                    avatar: mh_protocol::settings::Avatar {
                        expression: "neutral".into(),
                        shape: "bean".into(),
                        color: "arena".into(),
                    },
                    provider: "anthropic".into(),
                    model: "claude-sonnet-4.5".into(),
                    effort: "high".into(),
                    instructions: super::texts::DEMO_AGENT_CONTADOR.get(lang).into(),
                    default_project: None,
                },
            ];
        });
    }

    pub fn settings_agents_delete(s: &mut AppState) {
        settings_agents(s);
        s.settings.confirm_delete_agent = Some("builder".into());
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

    pub fn settings_machines(s: &mut AppState) {
        open(s, SettingsSection::Machines);
    }

    pub fn settings_projects_folder(s: &mut AppState) {
        open(s, SettingsSection::Projects);
        super::projects::open_folder_browser(s);
    }

    pub fn settings_agent_editor(s: &mut AppState) {
        let lang = s.lang();
        open(s, SettingsSection::Agents);
        super::agents::open_new_agent(s);
        s.settings.agent_editor.name = rune::TextEdit::new(texts::DEMO_AGENT_NAME.get(lang));
        s.settings.agent_editor.instructions =
            rune::TextEdit::new(texts::DEMO_AGENT_INSTRUCTIONS.get(lang));
    }
}
