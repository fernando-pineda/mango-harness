use serde::{Deserialize, Serialize};

use crate::{Event, agents, browser, chat, connectors, journeys, learning, providers, settings};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceState {
    pub chat: chat::State,
    pub agents: agents::State,
    pub providers: providers::State,
    pub learning: learning::State,
    pub connectors: connectors::State,
    pub browser: browser::State,
    pub settings: settings::State,
    pub journeys: journeys::State,
}

impl WorkspaceState {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::Chat(e) => self.chat.apply(e),
            Event::Agents(e) => self.agents.apply(e),
            Event::Providers(e) => self.providers.apply(e),
            Event::Learning(e) => self.learning.apply(e),
            Event::Connectors(e) => self.connectors.apply(e),
            Event::Browser(e) => self.browser.apply(e),
            Event::Settings(e) => self.settings.apply(e),
            Event::Journeys(e) => self.journeys.apply(e),
        }
    }

    pub fn normalize(&mut self) {
        self.providers.normalize();
        self.settings.normalize();
        self.agents.compact_stored_diffs();
    }

    pub fn bounded_for_wire(&self) -> Self {
        let mut out = self.clone();
        crate::history::bound_state_for_wire(&mut out);
        out
    }
}
