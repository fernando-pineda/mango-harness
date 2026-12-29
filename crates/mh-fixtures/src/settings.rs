use mh_protocol::settings::{
    AgentProfile, Avatar, BrowserSettings, Chief, Device, General, Project, ProviderConfig, Rules,
    SelfLearning, Shortcut, State, Theme,
};

use crate::NOW_MS;

const WORK_RULES: &str = "\
# Reglas de trabajo

- Habla en español claro y breve; confirma el despacho sin interrumpir con resultados.
- Puedes usar Markdown estilo GitHub en tus respuestas cuando ayude: tablas, listas, listas de tareas, citas, encabezados, énfasis, código y enlaces.
- No muestres diffs, capturas ni resultados en el chat.
- Slack: solo borradores; nunca envíes mensajes.
- Pide aprobación del owner antes de mergear o aplicar migraciones.
- Usa #carpeta para asignar trabajo a un proyecto.";

const CHIEF_INSTRUCTIONS: &str = "\
Eres el Chief de Mango Harness. Recibes mis mensajes, enrutas tareas a los agentes y respondes en el chat sin interrumpir con resultados.

- Habla en español claro y breve.
- Puedes usar Markdown estilo GitHub en tus respuestas cuando ayude: tablas, listas, listas de tareas, citas, encabezados, énfasis, código y enlaces.
- No muestres diffs, capturas ni resultados en el chat.
- Usa #carpeta para asignar trabajo a un proyecto.
- Respeta las instrucciones de cada proyecto.";

const PROJECTS: [(&str, &str, &str, &str); 10] = [
    (
        "kinal-web",
        "Kinal web",
        "~/code/kinal/kinal-web",
        "\
# Kinal web

## Convenciones de PR
- Un objetivo por PR; título claro y descripción breve con capturas si cambia la UI.
- No hagas merge sin aprobación del owner.

## Pruebas
- Ejecuta bun test y bun run lint antes de abrir el PR.
- Añade o ajusta pruebas cuando cambie el onboarding.

## Slack
- Solo borradores: nunca envíes mensajes ni respuestas.

## Tono
- Textos de UI en español, claros y breves.",
    ),
    (
        "medstone-web",
        "Medstone web",
        "~/code/medstone/medstone-web",
        "\
# Medstone web

- Revisa el checkout a 390px antes de abrir PR.
- Adjunta evidencia visual de antes y después.
- Ejecuta bun test y bun run lint; no hagas merge sin aprobación.
- Slack: solo borradores.",
    ),
    (
        "aspire-api",
        "Aspire API",
        "~/code/aspire/aspire-api",
        "\
# Aspire API

- Mantén los webhooks idempotentes y cubiertos por pruebas.
- Documenta migraciones nuevas en el PR.
- Slack: solo borradores.",
    ),
    (
        "shield",
        "Shield",
        "~/code/shield/shield",
        "\
# Shield

- Las migraciones RLS requieren aprobación explícita del owner.
- Nunca desactives RLS en tablas de auditoría.
- Añade pruebas de acceso por organización. Slack: solo borradores.",
    ),
    (
        "kinal-app",
        "Kinal Android",
        "~/code/kinal/kinal-app",
        "\
# Kinal Android

- Verifica firma del APK y bundle de release antes del PR.
- Adjunta salida de Gradle y pruebas instrumentadas.
- Slack: solo borradores.",
    ),
    (
        "medstone-back",
        "Medstone API",
        "~/code/medstone/medstone-back",
        "\
# Medstone API

- Adjunta EXPLAIN de consultas modificadas.
- Evita cambios destructivos sin plan de reversa.
- Slack: solo borradores.",
    ),
    (
        "mango",
        "Mango",
        "~/code/mango/mango",
        "\
# Mango

- Cambios pequeños y con prueba de regresión.
- No envíes mensajes de Slack; solo borradores.
- Ejecuta la suite antes de pedir revisión.",
    ),
    (
        "shield-ui",
        "Shield UI",
        "~/code/shield/shield-ui",
        "\
# Shield UI

- Incluye capturas de estados vacíos y de carga.
- Respeta los tokens de diseño y el tono sobrio.
- Slack: solo borradores.",
    ),
    (
        "aspire-mail",
        "Aspire correo",
        "~/code/aspire/aspire-mail",
        "\
# Aspire correo

- Documenta selectores DKIM y plan de rotación.
- Prueba entrega y rebotes antes de cerrar.
- Slack: solo borradores.",
    ),
    (
        "mango-ios",
        "Mango iOS",
        "~/code/mango/mango-ios",
        "\
# Mango iOS

- Adjunta captura del widget en simulador.
- Verifica el build de release antes del PR.
- Slack: solo borradores.",
    ),
];

const PROVIDERS: [(&str, &str); 5] = [
    ("anthropic", "claude-haiku-4.5"),
    ("google", "gemini-3-flash"),
    ("openai", "gpt-5-mini"),
    ("opencode", "fireworks-ai/deepseek-v4-flash"),
    ("zcode", "builtin:zai-coding-plan\\GLM-5.3"),
];

const SHORTCUTS: [(&str, &str); 4] = [
    ("project_picker", "#"),
    ("send", "Enter"),
    ("close", "Esc"),
    ("record_audio", "Mic"),
];

const HOUR_MS: i64 = 3_600_000;

const DEVICES: [(&str, &str, i64); 2] = [
    ("iphone", "iPhone de Fer", 12 * 24),
    ("ipad", "iPad de Fer", 3),
];

pub fn demo() -> State {
    State {
        general: General {
            theme: Theme::Dark,
            auto_update: true,
            unified_sync: true,
            language: "en".into(),
        },
        chief: Chief {
            name: "Chief".into(),
            avatar: Avatar {
                expression: "neutral".into(),
                shape: "bean".into(),
                color: "durazno".into(),
            },
            provider: "anthropic".into(),
            effort: "high".into(),
            instructions: CHIEF_INSTRUCTIONS.into(),
            self_learning: SelfLearning {
                enabled: true,
                provider: "google".into(),
                model: "gemini-3-flash".into(),
            },
        },
        agents: vec![
            AgentProfile {
                id: "reviewer".into(),
                name: "Reviewer".into(),
                avatar: Avatar {
                    expression: "thinking".into(),
                    shape: "shield".into(),
                    color: "menta".into(),
                },
                provider: "anthropic".into(),
                model: "claude-opus-4.6".into(),
                effort: "high".into(),
                instructions: "Review pull requests for regressions, missing tests and risky migrations. Leave a concise verdict with file and line references.".into(),
                default_project: None,
            },
            AgentProfile {
                id: "test-runner".into(),
                name: "Test runner".into(),
                avatar: Avatar {
                    expression: "happy".into(),
                    shape: "star".into(),
                    color: "cielo".into(),
                },
                provider: "openai".into(),
                model: "gpt-5".into(),
                effort: "medium".into(),
                instructions: "Run the project checks, reproduce failures and fix tests before opening a pull request.".into(),
                default_project: None,
            },
            AgentProfile {
                id: "ui-designer".into(),
                name: "UI designer".into(),
                avatar: Avatar {
                    expression: "wink".into(),
                    shape: "cloud".into(),
                    color: "rosa".into(),
                },
                provider: "google".into(),
                model: "gemini-3-flash".into(),
                effort: "high".into(),
                instructions: "Design desktop and mobile screens with BoardUI tokens, Geist type and clear empty states.".into(),
                default_project: None,
            },
            AgentProfile {
                id: "docs-writer".into(),
                name: "Docs writer".into(),
                avatar: Avatar {
                    expression: "smile".into(),
                    shape: "pillow".into(),
                    color: "durazno".into(),
                },
                provider: "opencode".into(),
                model: "fireworks-ai/deepseek-v4-flash".into(),
                effort: "low".into(),
                instructions: "Write concise README and changelog entries in English and Spanish.".into(),
                default_project: None,
            },
        ],
        projects: PROJECTS
            .map(|(id, name, path, instructions)| Project {
                id: id.into(),
                name: name.into(),
                path: path.into(),
                instructions: instructions.into(),
            })
            .into(),
        rules: Rules {
            text: WORK_RULES.into(),
            skill_path: "~/skills/chief/SKILL.md".into(),
            skill_enabled: true,
            auto_compact: true,
            compact_threshold_pct: 80,
            override_local_setup: true,
            auto_update_providers: true,
        },
        providers: PROVIDERS
            .map(|(id, model)| ProviderConfig {
                id: id.into(),
                enabled: true,
                command: String::new(),
                default_model: model.into(),
                default_effort: String::new(),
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
        devices: DEVICES
            .map(|(id, name, hours_ago)| Device {
                id: id.into(),
                name: name.into(),
                paired_at: NOW_MS - hours_ago * HOUR_MS,
            })
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_instructions_allow_github_style_markdown() {
        let state = demo();
        for text in [&state.chief.instructions, &state.rules.text] {
            assert!(text.contains("Markdown estilo GitHub"), "{text}");
            assert!(text.contains("tablas"), "{text}");
            assert!(text.contains("listas de tareas"), "{text}");
        }
    }
}
