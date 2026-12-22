use mh_i18n::Lang;
use mh_protocol::settings::{
    Avatar, BrowserSettings, Chief, General, ProviderConfig, Rules, SelfLearning, Shortcut, State,
    Theme,
};

const WORK_RULES: &str = "\
# Work rules

- Answer in the language the owner writes in, clearly and briefly. Confirm the dispatch without interrupting with results.
- Do not show diffs, screenshots or results in the chat.
- Slack: drafts only, never send messages.
- Ask the owner for approval before you merge or apply migrations.
- Use #folder to assign work to a project.";

const CHIEF_INSTRUCTIONS: &str = "\
You are the Chief of Mango Harness. You receive my messages, route tasks to the agents and answer in the chat without interrupting with results.

- Answer in the language I write in, clearly and briefly.
- Do not show diffs, screenshots or results in the chat.
- Use #folder to assign work to a project.
- Follow the instructions of each project.";

const PROVIDERS: [&str; 4] = ["anthropic", "google", "openai", "fireworks"];

const SHORTCUTS: [(&str, &str); 4] = [
    ("project_picker", "#"),
    ("send", "Enter"),
    ("close", "Esc"),
    ("record_audio", "Mic"),
];

pub fn settings() -> State {
    State {
        general: General {
            theme: Theme::Dark,
            auto_update: true,
            unified_sync: true,
            language: Lang::default().code().into(),
        },
        chief: Chief {
            name: "Chief".into(),
            avatar: Avatar {
                expression: "neutral".into(),
                shape: "bean".into(),
                color: "durazno".into(),
            },
            provider: "anthropic".into(),
            effort: String::new(),
            instructions: CHIEF_INSTRUCTIONS.into(),
            self_learning: SelfLearning {
                enabled: true,
                provider: "google".into(),
                model: "gemini-3-flash".into(),
            },
        },
        agents: Vec::new(),
        projects: Vec::new(),
        rules: Rules {
            text: WORK_RULES.into(),
            skill_path: "~/skills/chief/SKILL.md".into(),
            skill_enabled: true,
            auto_compact: true,
            compact_threshold_pct: 80,
        },
        providers: PROVIDERS
            .map(|id| ProviderConfig {
                id: id.into(),
                enabled: true,
                ..ProviderConfig::default()
            })
            .into(),
        browser: BrowserSettings {
            shared_profile: true,
            home_url: String::new(),
        },
        shortcuts: SHORTCUTS
            .map(|(action, keys)| Shortcut {
                action: action.into(),
                keys: keys.into(),
            })
            .into(),
        devices: Vec::new(),
    }
}
