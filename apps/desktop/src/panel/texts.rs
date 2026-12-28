use mh_i18n::Lang::{self, En, Es};
use mh_i18n::Text;

use super::count;

pub const OFFLINE: Text = Text::new(
    "Offline. It has not been sent yet.",
    "Sin conexión. Todavía no se ha enviado.",
);
pub const LOADING: Text = Text::new("Loading agents", "Cargando agentes");
pub const CANCEL: Text = Text::new("Cancel", "Cancelar");
pub const CLOSE: Text = Text::new("Close", "Cerrar");
pub const NO_IMAGE: Text = Text::new("Image not available", "Captura no disponible");

pub const AGENTS: Text = Text::new("Agents", "Agents");
pub const SEARCH: Text = Text::new("Search agents...", "Buscar agentes...");
pub const FILTER: Text = Text::new("Filter agents", "Filtrar agentes");
pub const STATUS: Text = Text::new("Status", "Estado");
pub const PROVIDER: Text = Text::new("Provider", "Proveedor");
pub const ANY: Text = Text::new("Any", "Cualquiera");
pub const CLEAR_FILTERS: Text = Text::new("Clear filters", "Limpiar filtros");
pub const CLEAR_FILTER: Text = Text::new("Clear filter", "Limpiar filtro");
pub const ONLY_ACTIVE: Text = Text::new("Active only", "Solo activos");
pub const FILTERED: Text = Text::new("Filter applied", "Filtro aplicado");
pub const NO_MATCHES: Text = Text::new("No matches", "Sin coincidencias");
pub const NO_MATCHES_ABOUT: Text = Text::new(
    "No agent matches this filter.",
    "Ningún agente coincide con este filtro.",
);
pub const NO_AGENTS: Text = Text::new("No agents deployed", "No agents deployed");
pub const NO_AGENTS_ABOUT: Text = Text::new(
    "When you start a task, it appears here with its folder, progress and provider.",
    "Cuando lances una tarea, aparecerá aquí con su carpeta, avance y proveedor.",
);

pub fn filter_by(lang: Lang, filter: &str) -> String {
    match lang {
        En => format!("Filter agents, {filter}"),
        Es => format!("Filtrar agentes, {filter}"),
    }
}

pub fn agents(lang: Lang, n: usize) -> String {
    count(lang, n, ["agent", "agents"], ["agente", "agentes"])
}

pub const CLOSE_CHAT: Text = Text::new("Close chat", "Cerrar chat");

pub fn chat(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("{agent}'s chat"),
        Es => format!("Chat de {agent}"),
    }
}

pub const STOP: Text = Text::new("Stop", "Detener");
pub const REMOVE: Text = Text::new("Remove", "Quitar");

pub fn stop_agent(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Stop {agent}"),
        Es => format!("Detener a {agent}"),
    }
}

pub fn close_agent(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Close {agent}"),
        Es => format!("Cerrar a {agent}"),
    }
}

pub fn removing(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Removing {agent}. Its branch stays."),
        Es => format!("Quitando a {agent}. Su rama se conserva."),
    }
}

pub const NEW_GROUP: Text = Text::new("New group", "Nuevo grupo");
pub const EDIT_GROUP: Text = Text::new("Edit group", "Editar grupo");
pub const GROUP_NAME: Text = Text::new("Group name", "Nombre del grupo");
pub const GROUP_NAME_EXAMPLE: Text = Text::new("Release crew", "Equipo de release");
pub const GROUP_PROJECT: Text = Text::new("Project", "Proyecto");
pub const SELECT_GROUP_PROJECT: Text = Text::new("Select project", "Elegir proyecto");
pub const NO_GROUP_PROJECTS: Text = Text::new(
    "No projects in Settings > Projects yet.",
    "Todavía no hay proyectos en Settings > Projects.",
);
pub const GROUP_RULES: Text = Text::new("Group rules", "Reglas del grupo");
pub const GROUP_RULES_ABOUT: Text = Text::new(
    "Instructions shared with every member of this group.",
    "Instrucciones compartidas con todos los miembros del grupo.",
);
pub const GROUP_MEMBERS: Text = Text::new("Members", "Miembros");
pub const GROUP_CHIEF: Text = Text::new("Group Chief", "Group Chief");
pub const NO_GROUP_CHIEF: Text = Text::new("No Group Chief", "Sin Group Chief");
pub const NEEDS_GROUP_CHIEF: Text = Text::new("Choose a Group Chief", "Elige un Group Chief");
pub const GROUP_CHIEF_HINT: Text = Text::new(
    "Choose one of the members as Group Chief.",
    "Elige a uno de los miembros como Group Chief.",
);
pub const SHOW_GROUP_AGENTS: Text = Text::new("Show group agents", "Mostrar agentes del grupo");
pub const HIDE_GROUP_AGENTS: Text = Text::new("Hide group agents", "Ocultar agentes del grupo");
pub const SAVE_GROUP: Text = Text::new("Save group", "Guardar grupo");
pub const NEEDS_GROUP_NAME: Text =
    Text::new("Enter a group name", "Escribe un nombre para el grupo");

pub fn group_chief_for(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("Make {name} Group Chief"),
        Es => format!("Hacer Group Chief a {name}"),
    }
}

pub fn group_chief_line(lang: Lang, chief: Option<&str>) -> String {
    match chief {
        Some(name) => format!("{} · {name}", GROUP_CHIEF.get(lang)),
        None => NO_GROUP_CHIEF.get(lang).to_owned(),
    }
}

pub fn toggle_group_agents(lang: Lang, open: bool, n: usize, name: &str) -> String {
    let agents = agents(lang, n);
    match (lang, open) {
        (En, true) => format!("Hide {name}'s {agents}"),
        (En, false) => format!("Show {name}'s {agents}"),
        (Es, true) => format!("Ocultar {agents} de {name}"),
        (Es, false) => format!("Mostrar {agents} de {name}"),
    }
}
pub const NO_GROUP_MEMBERS: Text = Text::new(
    "No saved agents in Settings > Agents yet.",
    "Todavía no hay agentes guardados en Settings > Agents.",
);
pub const ADD_AGENT: Text = Text::new("+ Add agent", "+ Añadir agente");
pub const OPEN_CHAT: Text = Text::new("Open chat", "Abrir chat");
pub const OPEN_GROUP: Text = Text::new("Open group chat", "Abrir chat grupal");
pub const DELETE_GROUP: Text = Text::new("Delete group", "Eliminar grupo");
pub const ADD_TO_GROUP: Text = Text::new("New group with agent", "Crear grupo con agente");
pub const COPY_ID: Text = Text::new("Copy ID", "Copiar ID");
pub const MANAGE_AGENTS: Text = Text::new("Manage saved agents", "Gestionar agentes guardados");
pub const YOU: Text = Text::new("You", "Tú");
pub const EFFORT: Text = Text::new("Effort", "Esfuerzo");
pub const USING_BROWSER: Text = Text::new("Using browser", "Usando navegador");
pub const ALL_STEPS_COMPLETED: Text =
    Text::new("All steps completed", "Todos los pasos completados");
pub const MINIMIZE_PROGRESS: Text = Text::new("Minimize progress", "Minimizar progreso");
pub const MINIMIZE_SUBAGENTS: Text = Text::new("Minimize subagents", "Minimizar subagentes");
pub const SUBAGENT_DONE: Text = Text::new("Done", "Listo");
pub const SUBAGENT_FAILED: Text = Text::new("Failed", "Falló");
pub const SUBAGENT_GATE: Text = Text::new("Needs review", "Por revisar");
pub const SUBAGENT_WORKING: Text = Text::new("Working", "Trabajando");
pub const MODEL: Text = Text::new("Models", "Modelos");
pub const OWN_MODEL: Text = Text::new("Provider's default", "El del proveedor");
pub const SEARCH_MODELS: Text = Text::new("Search models...", "Buscar modelos...");
pub const CLEAR_SEARCH: Text = Text::new("Clear search", "Limpiar búsqueda");
pub const NO_MATCHING_MODELS: Text = Text::new("No matching models", "Sin modelos que coincidan");
pub const PROVIDER_AND_EFFORT: Text = Text::new("Provider and effort", "Proveedor y esfuerzo");

pub fn steps_left(lang: Lang, n: usize) -> String {
    match (lang, n) {
        (En, 0) => ALL_STEPS_COMPLETED.get(lang).to_owned(),
        (En, 1) => "1 step left".into(),
        (En, n) => format!("{n} steps left"),
        (Es, 0) => ALL_STEPS_COMPLETED.get(lang).to_owned(),
        (Es, 1) => "Falta 1 paso".into(),
        (Es, n) => format!("Faltan {n} pasos"),
    }
}

pub fn subagents_pill_label(lang: Lang, active: usize, total: usize) -> String {
    let count = if active > 0 { active } else { total };
    match (lang, count) {
        (En, 1) => "1 subagent".into(),
        (En, n) => format!("{n} subagents"),
        (Es, 1) => "1 subagente".into(),
        (Es, n) => format!("{n} subagentes"),
    }
}

pub fn subagents_popover_title(lang: Lang, active: usize, total: usize) -> String {
    if active > 0 {
        match (lang, active) {
            (En, 1) => "1 active subagent".into(),
            (En, n) => format!("{n} active subagents"),
            (Es, 1) => "1 subagente activo".into(),
            (Es, n) => format!("{n} subagentes activos"),
        }
    } else {
        match (lang, total) {
            (En, 1) => "1 subagent".into(),
            (En, n) => format!("{n} subagents"),
            (Es, 1) => "1 subagente".into(),
            (Es, n) => format!("{n} subagentes"),
        }
    }
}

pub fn tool_group_summary(lang: Lang, count: usize, running: usize) -> String {
    if running > 0 {
        match (lang, count) {
            (En, 1) => "Running 1 tool".into(),
            (En, n) => format!("Using {n} tools"),
            (Es, 1) => "Ejecutando 1 herramienta".into(),
            (Es, n) => format!("Usando {n} herramientas"),
        }
    } else {
        match (lang, count) {
            (En, 1) => "Used 1 tool".into(),
            (En, n) => format!("Used {n} tools"),
            (Es, 1) => "Usó 1 herramienta".into(),
            (Es, n) => format!("Usó {n} herramientas"),
        }
    }
}

pub fn tool_call_label(
    lang: Lang,
    kind: mh_protocol::chat::ActivityKind,
    status: mh_protocol::agents::ToolCallStatus,
    title: &str,
    target: Option<&str>,
) -> String {
    use mh_protocol::agents::ToolCallStatus;
    use mh_protocol::chat::ActivityKind;
    let running = status == ToolCallStatus::Running;
    let failed = status == ToolCallStatus::Failed;
    let target = target.map(str::trim).filter(|s| !s.is_empty());
    let title = title.trim();
    let base = match (lang, kind, running, target) {
        (En, ActivityKind::Reading, true, Some(t)) => format!("Reading {t}"),
        (En, ActivityKind::Reading, false, Some(t)) => format!("Read {t}"),
        (En, ActivityKind::Reading, true, None) => "Reading files".into(),
        (En, ActivityKind::Reading, false, None) => "Read files".into(),
        (Es, ActivityKind::Reading, true, Some(t)) => format!("Leyendo {t}"),
        (Es, ActivityKind::Reading, false, Some(t)) => format!("Leyó {t}"),
        (Es, ActivityKind::Reading, true, None) => "Leyendo archivos".into(),
        (Es, ActivityKind::Reading, false, None) => "Leyó archivos".into(),

        (En, ActivityKind::Editing, true, Some(t)) => format!("Editing {t}"),
        (En, ActivityKind::Editing, false, Some(t)) => format!("Edited {t}"),
        (En, ActivityKind::Editing, true, None) => "Editing files".into(),
        (En, ActivityKind::Editing, false, None) => "Edited files".into(),
        (Es, ActivityKind::Editing, true, Some(t)) => format!("Editando {t}"),
        (Es, ActivityKind::Editing, false, Some(t)) => format!("Editó {t}"),
        (Es, ActivityKind::Editing, true, None) => "Editando archivos".into(),
        (Es, ActivityKind::Editing, false, None) => "Editó archivos".into(),

        (En, ActivityKind::Searching, true, Some(t)) => format!("Searching {t}"),
        (En, ActivityKind::Searching, false, Some(t)) => format!("Searched {t}"),
        (En, ActivityKind::Searching, true, None) => "Searching files".into(),
        (En, ActivityKind::Searching, false, None) => "Searched files".into(),
        (Es, ActivityKind::Searching, true, Some(t)) => format!("Buscando {t}"),
        (Es, ActivityKind::Searching, false, Some(t)) => format!("Buscó {t}"),
        (Es, ActivityKind::Searching, true, None) => "Buscando archivos".into(),
        (Es, ActivityKind::Searching, false, None) => "Buscó archivos".into(),

        (En, ActivityKind::Running, true, Some(t)) => format!("Running {t}"),
        (En, ActivityKind::Running, false, Some(t)) => format!("Ran {t}"),
        (Es, ActivityKind::Running, true, Some(t)) => format!("Ejecutando {t}"),
        (Es, ActivityKind::Running, false, Some(t)) => format!("Ejecutó {t}"),

        (En, ActivityKind::Browsing, true, Some(t)) => format!("Checking {t}"),
        (En, ActivityKind::Browsing, false, Some(t)) => format!("Checked {t}"),
        (En, ActivityKind::Browsing, true, None) => "Browsing web".into(),
        (En, ActivityKind::Browsing, false, None) => "Checked web".into(),
        (Es, ActivityKind::Browsing, true, Some(t)) => format!("Consultando {t}"),
        (Es, ActivityKind::Browsing, false, Some(t)) => format!("Consultó {t}"),
        (Es, ActivityKind::Browsing, true, None) => "Consultando la web".into(),
        (Es, ActivityKind::Browsing, false, None) => "Consultó la web".into(),

        (En, ActivityKind::Delegating, true, Some(t)) => format!("Delegating to {t}"),
        (En, ActivityKind::Delegating, false, Some(t)) => format!("Delegated to {t}"),
        (En, ActivityKind::Delegating, true, None) => "Delegating task".into(),
        (En, ActivityKind::Delegating, false, None) => "Delegated task".into(),
        (Es, ActivityKind::Delegating, true, Some(t)) => format!("Delegando en {t}"),
        (Es, ActivityKind::Delegating, false, Some(t)) => format!("Delegó en {t}"),
        (Es, ActivityKind::Delegating, true, None) => "Delegando tarea".into(),
        (Es, ActivityKind::Delegating, false, None) => "Delegó tarea".into(),

        (_, _, _, Some(t)) => {
            if title.is_empty() {
                t.to_owned()
            } else {
                format!("{title} {t}")
            }
        }
        (En, _, true, None) if !title.is_empty() => format!("Running {title}"),
        (Es, _, true, None) if !title.is_empty() => format!("Ejecutando {title}"),
        (_, _, _, None) if !title.is_empty() => title.to_owned(),
        (En, _, true, None) => "Running tool".into(),
        (En, _, false, None) => "Ran tool".into(),
        (Es, _, true, None) => "Ejecutando herramienta".into(),
        (Es, _, false, None) => "Ejecutó herramienta".into(),
    };
    if failed {
        match lang {
            En => format!("Failed · {base}"),
            Es => format!("Error · {base}"),
        }
    } else {
        base
    }
}

pub fn activity_short(lang: Lang, activity: &mh_protocol::chat::ChiefActivity) -> String {
    use mh_protocol::chat::ActivityKind;
    let target = activity
        .target
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    match (lang, activity.kind, target) {
        (En, ActivityKind::Thinking, _) => "Thinking".into(),
        (Es, ActivityKind::Thinking, _) => "Pensando".into(),
        (En, ActivityKind::Reading, Some(t)) => format!("Reading {t}"),
        (Es, ActivityKind::Reading, Some(t)) => format!("Leyendo {t}"),
        (En, ActivityKind::Reading, None) => "Reading files".into(),
        (Es, ActivityKind::Reading, None) => "Leyendo archivos".into(),
        (En, ActivityKind::Editing, Some(t)) => format!("Editing {t}"),
        (Es, ActivityKind::Editing, Some(t)) => format!("Editando {t}"),
        (En, ActivityKind::Editing, None) => "Editing files".into(),
        (Es, ActivityKind::Editing, None) => "Editando archivos".into(),
        (En, ActivityKind::Searching, Some(t)) => format!("Searching {t}"),
        (Es, ActivityKind::Searching, Some(t)) => format!("Buscando {t}"),
        (En, ActivityKind::Searching, None) => "Searching files".into(),
        (Es, ActivityKind::Searching, None) => "Buscando archivos".into(),
        (En, ActivityKind::Running, Some(t)) => format!("Running {t}"),
        (Es, ActivityKind::Running, Some(t)) => format!("Ejecutando {t}"),
        (En, ActivityKind::Running, None) => "Running command".into(),
        (Es, ActivityKind::Running, None) => "Ejecutando comando".into(),
        (En, ActivityKind::Browsing, Some(t)) => format!("Checking {t}"),
        (Es, ActivityKind::Browsing, Some(t)) => format!("Consultando {t}"),
        (En, ActivityKind::Browsing, None) => "Browsing web".into(),
        (Es, ActivityKind::Browsing, None) => "Consultando la web".into(),
        (En, ActivityKind::Delegating, Some(t)) => format!("Delegating to {t}"),
        (Es, ActivityKind::Delegating, Some(t)) => format!("Delegando en {t}"),
        (En, ActivityKind::Delegating, None) => "Delegating task".into(),
        (Es, ActivityKind::Delegating, None) => "Delegando tarea".into(),
        (En, ActivityKind::Replying, _) => "Replying".into(),
        (Es, ActivityKind::Replying, _) => "Respondiendo".into(),
    }
}

pub fn task_files_changed(lang: Lang, n: usize) -> String {
    count(lang, n, ["file", "files"], ["archivo", "archivos"])
}

pub fn task_checks(lang: Lang, passed: u32, total: u32) -> String {
    match lang {
        En => format!("Checks {passed}/{total}"),
        Es => format!("Checks {passed}/{total}"),
    }
}

pub const INSPECTOR_GATE_TITLE: Text = Text::new("Gate checklist", "Lista de revisión");
pub const INSPECTOR_PR_TITLE: Text = Text::new("Pull request files", "Archivos del PR");
pub const INSPECTOR_VISUAL_TITLE: Text = Text::new("Visual verification", "Verificación visual");
pub const INSPECTOR_SEARCH_TITLE: Text = Text::new("Ran searches", "Búsquedas ejecutadas");
pub const INSPECTOR_SOURCES: Text = Text::new("Sources", "Fuentes");
pub const STATUS_IN_PROGRESS: Text = Text::new("In progress", "En progreso");
pub const STATUS_NEEDS_REVIEW: Text = Text::new("Needs review", "Por revisar");
pub const STATUS_FAILED: Text = Text::new("Failed", "Falló");

pub const DEMO_NORI_ACTIVITY: Text = Text::new("tenant isolation rules", "reglas de aislamiento");
pub const DEMO_NORI_TASK: Text = Text::new(
    "Draft row-level security policies for Shield tenants, validate isolation checks, and keep read paths indexed.",
    "Redacta políticas RLS para Shield, valida los checks de aislamiento y mantén los índices de lectura.",
);
pub const DEMO_STEER_DRAFT: Text = Text::new(
    "Keep the Shield migration backward compatible with v0.0.10",
    "Mantén la migración de Shield compatible con v0.0.10",
);
pub const DEMO_MILO_STEPS: [Text; 4] = [
    Text::new(
        "Sync Gradle dependencies",
        "Sincronizar dependencias Gradle",
    ),
    Text::new("Compile release bundle", "Compilar bundle de release"),
    Text::new("Sign APK artifacts", "Firmar artefactos APK"),
    Text::new("Verify bundle checksums", "Verificar checksums del bundle"),
];
pub const DEMO_NORI_STEPS: [Text; 5] = [
    Text::new(
        "Read tenant schema and auth hooks",
        "Leer esquema tenant y auth hooks",
    ),
    Text::new(
        "Inspect existing RLS policy rules",
        "Inspeccionar reglas RLS existentes",
    ),
    Text::new(
        "Draft tenant isolation migration",
        "Redactar migración de aislamiento",
    ),
    Text::new("Run isolation test suite", "Ejecutar suite de aislamiento"),
    Text::new(
        "Summarize changes for review",
        "Resumir cambios para revisión",
    ),
];
pub const DEMO_FOUND_TITLE: Text =
    Text::new("Found migration files", "Archivos de migración encontrados");
pub const DEMO_FOUND_NOTE: Text = Text::new(
    "Scanning 18 schema files",
    "Analizando 18 archivos de esquema",
);
pub const DEMO_DRAFT_TITLE: Text = Text::new("Drafting RLS policies", "Redactando políticas RLS");
pub const DEMO_DRAFT_NOTE: Text =
    Text::new("Updating read policy", "Actualizando política de lectura");
pub const DEMO_SEARCH_TITLE: Text = Text::new("Ran 2 searches", "2 búsquedas ejecutadas");
pub const DEMO_SEARCH_Q1: Text = Text::new(
    "postgres rls tenant_id policy",
    "postgres rls tenant_id policy",
);
pub const DEMO_SEARCH_Q2: Text = Text::new(
    "Postgres RLS index performance",
    "Postgres RLS index performance",
);
pub const DEMO_SEARCH_R1: Text = Text::new("4 results", "4 resultados");
pub const DEMO_SEARCH_R2: Text = Text::new("3 results", "3 resultados");

pub fn message_agent_placeholder(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("Message {name}..."),
        Es => format!("Escribe a {name}..."),
    }
}

pub const FULL_SCREEN: Text = Text::new("Open full screen", "Abrir en pantalla completa");
pub const BROWSER: Text = Text::new("Full screen browser", "Browser en pantalla completa");
pub const CLOSE_BROWSER: Text = Text::new("Close browser (Esc)", "Cerrar browser (Esc)");
pub const BROWSER_CLOSED: Text = Text::new(
    "This agent's browser is closed",
    "El browser de este agente está cerrado",
);
pub const IN_CONTROL: Text = Text::new("You have control", "Tú tienes el control");
pub const TAKE_CONTROL: Text = Text::new("Take control", "Take control");
pub const GIVE_BACK: Text = Text::new("Give back control", "Devolver control");
pub const BACK: Text = Text::new("Back", "Atrás");
pub const FORWARD: Text = Text::new("Forward", "Adelante");
pub const RELOAD: Text = Text::new("Reload", "Recargar");
pub const SHARED_SESSION: Text = Text::new("Shared session", "Sesión compartida");
pub const SHARED_SESSION_ABOUT: Text = Text::new(
    "Cookies and logins that every agent shares",
    "Cookies y sesiones persistentes entre agentes",
);

pub fn open_browser(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Open {agent}'s live browser"),
        Es => format!("Abrir el browser en vivo de {agent}"),
    }
}

pub fn address(lang: Lang, url: &str) -> String {
    match lang {
        En => format!("Address {url}"),
        Es => format!("Dirección {url}"),
    }
}

pub fn using_browser(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("{agent} is using the browser"),
        Es => format!("{agent} está usando el browser"),
    }
}

pub const DEMO_CPA_METRICS: Text = Text::new("CPA metrics", "métricas de CPA");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_is_never_plural() {
        let both = |n| Lang::ALL.map(|lang| agents(lang, n));
        assert_eq!(both(0), ["0 agents", "0 agentes"]);
        assert_eq!(both(1), ["1 agent", "1 agente"]);
        assert_eq!(
            Lang::ALL.map(|lang| toggle_group_agents(lang, false, 1, "Crew")),
            ["Show Crew's 1 agent", "Mostrar 1 agente de Crew"]
        );
    }
}
