mod agents;
mod browser;
mod chat;
mod connectors;
mod journeys;
mod learning;
mod providers;
mod settings;

use mh_i18n::Lang;
use mh_protocol::WorkspaceState;

pub use providers::{
    opencode_composite_model_efforts, opencode_composite_models, opencode_per_model_effort_map,
    opencode_per_model_effort_models,
};

pub const NOW_MS: i64 = 1_798_368_360_000;

pub fn demo() -> WorkspaceState {
    demo_in(Lang::default())
}

pub fn demo_in(lang: Lang) -> WorkspaceState {
    let mut settings = settings::demo();
    settings.general.language = lang.code().into();
    WorkspaceState {
        chat: chat::demo(lang),
        agents: agents::demo(lang),
        providers: providers::demo(),
        learning: learning::demo(lang),
        connectors: connectors::demo(),
        browser: browser::demo(),
        settings,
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

pub fn first_start() -> WorkspaceState {
    let mut state = empty();
    state.settings.projects.clear();
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chat_and_the_lessons_change_with_the_language() {
        let [en, es] = Lang::ALL.map(demo_in);
        assert_eq!(en.settings.general.language, "en");
        assert_eq!(es.settings.general.language, "es");
        for (en, es) in en.chat.messages.iter().zip(&es.chat.messages) {
            assert_eq!(en.id, es.id);
            assert_ne!(en.text, es.text);
        }
        for (en, es) in en.learning.entries.iter().zip(&es.learning.entries) {
            assert_eq!(en.id, es.id);
            assert_ne!(en.text, es.text);
        }
    }
}
