use mh_client::Client;
use mh_protocol::AgentId;
use rune::{Cx, El, col, row};

use crate::{journeys, panel, settings, shell, theme};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsSection {
    #[default]
    General,
    Chief,
    Projects,
    Rules,
    Providers,
    Connectors,
    BrowserSession,
    Shortcuts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drawer {
    Inspector(AgentId),
    RequestChanges(AgentId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JourneysView {
    List,
    Viewer(String),
}

#[derive(Clone, Debug)]
pub struct Nav {
    pub dark: bool,
    pub panel_open: bool,
    pub settings: Option<SettingsSection>,
    pub drawer: Option<Drawer>,
    pub browser: Option<AgentId>,
    pub journeys: Option<JourneysView>,
}

impl Default for Nav {
    fn default() -> Self {
        Self {
            dark: true,
            panel_open: true,
            settings: None,
            drawer: None,
            browser: None,
            journeys: None,
        }
    }
}

pub struct AppState {
    pub client: Client,
    pub nav: Nav,
    pub shell: shell::ShellState,
    pub panel: panel::PanelState,
    pub journeys: journeys::JourneysState,
    pub settings: settings::SettingsState,
}

impl AppState {
    pub fn demo() -> Self {
        Self::with(mh_fixtures::demo())
    }

    pub fn with(state: mh_protocol::WorkspaceState) -> Self {
        Self {
            client: Client::offline(state),
            nav: Nav::default(),
            shell: shell::ShellState::default(),
            panel: panel::PanelState::default(),
            journeys: journeys::JourneysState::default(),
            settings: settings::SettingsState::default(),
        }
    }

    pub fn tokens(&self) -> theme::Tokens {
        theme::tokens(self.nav.dark)
    }
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let t = s.tokens();
    let body = row()
        .w_full()
        .h_full()
        .child(shell::chat_column(s, cx))
        .child(panel::view(s, cx));
    col()
        .w_full()
        .h_full()
        .fill(t.canvas)
        .child(shell::topbar(s, cx))
        .child(body)
        .child(panel::overlays(s, cx))
        .child(journeys::view(s, cx))
        .child(settings::view(s, cx))
}
