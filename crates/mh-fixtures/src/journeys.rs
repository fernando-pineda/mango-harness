use mh_protocol::UnixMs;
use mh_protocol::journeys::{
    Branch, Comment, Journey, JourneyStatus, Platform, Reply, Screen, State,
};

use crate::NOW_MS;

const HARNESS_SCREENS: [(&str, &str); 21] = [
    ("main-chat", "Chat principal"),
    ("browser-fullscreen", "Browser fullscreen"),
    ("settings-connectors", "Settings · Conectores"),
    ("filter-open", "Filtro de agentes desplegado"),
    ("filtered-active", "Agentes filtrados: Active (4)"),
    ("agent-pr-drawer", "Inspector de PR: Brisa (aspire-api)"),
    (
        "agent-visual-drawer",
        "Inspector de evidencia visual: Tito (medstone-web)",
    ),
    ("agent-gate-drawer", "Gate de aprobación: Nori (shield)"),
    ("agent-request-changes", "Pedir cambios: Nori (shield)"),
    ("composer-dispatch", "Despacho rápido desde composer"),
    ("empty-idle", "Estado inicial sin agentes"),
    ("voice-recording", "Grabación de audio en el composer"),
    ("usage-popover", "Uso de proveedores en el topbar"),
    (
        "settings-connector-tools",
        "Settings · Herramientas de Slack en Mango",
    ),
    ("settings-chief", "Settings · Agente principal (Chief)"),
    ("settings-projects", "Settings · Proyectos e instrucciones"),
    ("settings-rules-skill", "Settings · Reglas y skill"),
    ("journeys-list", "Journeys · lista de revisiones"),
    ("journey-viewer", "Journey viewer: Kinal · Onboarding web"),
    ("chief-learning-bg", "Autoaprendizaje en segundo plano"),
    ("chief-memory-wiki", "Autoaprendizaje: memorias y wiki"),
];

pub fn demo() -> State {
    State {
        journeys: vec![
            Journey {
                id: "mango-harness".into(),
                title: "Mango Harness · Desktop (1440×900)".into(),
                platform: Platform::DesktopWeb,
                status: JourneyStatus::Published,
                updated_at: minutes_ago(120),
                screens: HARNESS_SCREENS
                    .iter()
                    .map(|(id, title)| screen(id, title, "matte", None, [612, 384]))
                    .collect(),
                branches: vec![Branch {
                    id: "settings-flow".into(),
                    from: "main-chat".into(),
                    title: "Settings".into(),
                    action: "Abrir Settings".into(),
                    screens: vec![
                        "settings-connectors".into(),
                        "settings-connector-tools".into(),
                        "settings-chief".into(),
                        "settings-projects".into(),
                        "settings-rules-skill".into(),
                    ],
                }],
                comments: Vec::new(),
                published_by: Some("chief".into()),
            },
            Journey {
                id: "kinal-onboarding".into(),
                title: "Kinal · Onboarding web".into(),
                platform: Platform::DesktopWeb,
                status: JourneyStatus::Review,
                updated_at: minutes_ago(12),
                screens: vec![
                    screen("bienvenida", "Bienvenida", "kinal-1", Some("Empezar"), [612, 384]),
                    screen("cuenta", "Cuenta", "kinal-2", Some("Continuar"), [612, 384]),
                    screen("intencion", "Tu intención", "kinal-3", Some("Siguiente"), [612, 384]),
                    screen("rutina", "Primera rutina", "kinal-4", None, [612, 384]),
                ],
                branches: Vec::new(),
                comments: vec![Comment {
                    replies: vec![Reply {
                        author: "Chief".into(),
                        body: "Listo. Lo cambio a correo o Google y dejo el nombre del espacio para después.".into(),
                        at: minutes_ago(9),
                        by_agent: true,
                        delivered: true,
                    }],
                    ..comment(
                        "kn-c1",
                        "cuenta",
                        [0.63, 0.5],
                        12,
                        "El paso de empresa sobra para el lunes; probemos solo correo o Google.",
                    )
                }],
                published_by: Some("chief".into()),
            },
            Journey {
                id: "medstone-checkout".into(),
                title: "Medstone · Checkout móvil 390px".into(),
                platform: Platform::Mobile,
                status: JourneyStatus::Approved,
                updated_at: minutes_ago(38),
                screens: vec![
                    screen("carrito", "Carrito", "checkout-cart", Some("Ir a datos"), [436, 736]),
                    screen("datos", "Datos", "checkout-cart", Some("Pagar"), [436, 736]),
                    screen("pago", "Pago", "checkout-pay", Some("Revisar"), [436, 736]),
                    screen("revision", "Revisión", "checkout-pay", Some("Confirmar"), [436, 736]),
                    screen("listo", "Listo", "checkout-done", None, [436, 736]),
                ],
                branches: Vec::new(),
                comments: Vec::new(),
                published_by: Some("tito".into()),
            },
            Journey {
                id: "shield-rls".into(),
                title: "Shield · Auditoría RLS".into(),
                platform: Platform::DesktopWeb,
                status: JourneyStatus::Changes,
                updated_at: minutes_ago(60),
                screens: vec![
                    screen("politicas", "Políticas", "rls", Some("Migración"), [612, 384]),
                    screen("migracion", "Migración", "rls", Some("Abrir gate"), [612, 384]),
                    screen("gate", "Gate", "rls", None, [612, 384]),
                ],
                branches: Vec::new(),
                comments: vec![
                    comment(
                        "sh-c1",
                        "gate",
                        [0.56, 0.54],
                        60,
                        "Falta política explícita de DELETE solo para admin.",
                    ),
                    comment(
                        "sh-c2",
                        "politicas",
                        [0.64, 0.42],
                        60,
                        "Añadir prueba de aislamiento entre organizaciones.",
                    ),
                ],
                published_by: Some("nori".into()),
            },
        ],
    }
}

fn screen(id: &str, title: &str, art: &str, next: Option<&str>, size: [u32; 2]) -> Screen {
    Screen {
        id: id.into(),
        title: title.into(),
        subtitle: String::new(),
        dark: Some(format!("demo:{art}-dark")),
        light: Some(format!("demo:{art}-light")),
        next_label: next.map(Into::into),
        dark_size: Some(size),
        light_size: Some(size),
    }
}

fn comment(id: &str, screen: &str, pin: [f32; 2], minutes: i64, body: &str) -> Comment {
    Comment {
        id: id.into(),
        screen: screen.into(),
        screens: Vec::new(),
        pin_x: pin[0],
        pin_y: pin[1],
        bulk: false,
        author: "Fernando".into(),
        body: body.into(),
        at: minutes_ago(minutes),
        resolved: false,
        replies: Vec::new(),
        by_agent: false,
        delivered: true,
    }
}

fn minutes_ago(minutes: i64) -> UnixMs {
    NOW_MS - minutes * 60_000
}
