use mh_i18n::Lang;
use mh_protocol::settings::{
    Avatar, BrowserSettings, Chief, General, ProviderConfig, Rules, SelfLearning, Shortcut, State,
    Theme,
};

const WORK_RULES: &str = "\
# Reglas de trabajo

- Habla en español claro y breve; confirma el despacho sin interrumpir con resultados.
- No muestres diffs, capturas ni resultados en el chat.
- Slack: solo borradores; nunca envíes mensajes.
- Pide aprobación del owner antes de mergear o aplicar migraciones.
- Usa #carpeta para asignar trabajo a un proyecto.";

const CHIEF_INSTRUCTIONS: &str = "\
Eres el Chief de Mango Harness. Recibes mis mensajes, enrutas tareas a los agentes y respondes en el chat sin interrumpir con resultados.

- Habla en español claro y breve.
- No muestres diffs, capturas ni resultados en el chat.
- Usa #carpeta para asignar trabajo a un proyecto.
- Respeta las instrucciones de cada proyecto.";

const PROVIDERS: [&str; 4] = ["anthropic", "google", "openai", "fireworks"];

const SHORTCUTS: [(&str, &str); 4] = [
    ("Abrir el selector de proyecto en el composer", "#"),
    ("Enviar mensaje o insertar el proyecto activo", "Enter"),
    ("Cerrar menús, drawers, browser o Settings", "Esc"),
    ("Grabar y enviar un mensaje de audio", "Mic"),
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
            instructions: CHIEF_INSTRUCTIONS.into(),
            self_learning: SelfLearning {
                enabled: true,
                provider: "google".into(),
                model: "gemini-3-flash".into(),
            },
        },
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
