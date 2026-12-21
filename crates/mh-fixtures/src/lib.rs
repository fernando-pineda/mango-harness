mod agents;
mod browser;
mod chat;
mod connectors;
mod journeys;
mod learning;
mod providers;
mod settings;

use mh_protocol::WorkspaceState;

pub const NOW_MS: i64 = 1_798_368_360_000;

pub fn demo() -> WorkspaceState {
    WorkspaceState {
        chat: chat::demo(),
        agents: agents::demo(),
        providers: providers::demo(),
        learning: learning::demo(),
        connectors: connectors::demo(),
        browser: browser::demo(),
        settings: settings::demo(),
        journeys: journeys::demo(),
    }
}

pub fn empty() -> WorkspaceState {
    WorkspaceState {
        settings: settings::demo(),
        providers: providers::demo(),
        connectors: connectors::demo(),
        ..WorkspaceState::default()
    }
}
