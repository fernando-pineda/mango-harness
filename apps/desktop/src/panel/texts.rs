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

pub const AGENTS: Text = Text::new("Deployed agents", "Deployed agents");
pub const SEARCH: Text = Text::new("Filter by folder…", "Filtrar por carpeta…");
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
pub const SHOW_SUBAGENTS: Text = Text::new("Show subagents", "Mostrar subagentes");
pub const HIDE_SUBAGENTS: Text = Text::new("Hide subagents", "Ocultar subagentes");

pub fn filter_by(lang: Lang, filter: &str) -> String {
    match lang {
        En => format!("Filter agents, {filter}"),
        Es => format!("Filtrar agentes, {filter}"),
    }
}

pub fn agents(lang: Lang, n: usize) -> String {
    count(lang, n, ["agent", "agents"], ["agente", "agentes"])
}

fn subagents(lang: Lang, n: usize) -> String {
    count(
        lang,
        n,
        ["subagent", "subagents"],
        ["subagente", "subagentes"],
    )
}

pub fn toggle_subagents(lang: Lang, open: bool, n: usize, agent: &str) -> String {
    let subagents = subagents(lang, n);
    match (lang, open) {
        (En, true) => format!("Hide {agent}'s {subagents}"),
        (En, false) => format!("Show {agent}'s {subagents}"),
        (Es, true) => format!("Ocultar {subagents} de {agent}"),
        (Es, false) => format!("Mostrar {subagents} de {agent}"),
    }
}

pub fn subagents_of(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("{agent}'s subagents"),
        Es => format!("Subagentes de {agent}"),
    }
}

pub const CLOSE_INSPECTOR: Text = Text::new("Close inspector", "Cerrar inspector");
pub const PULL_REQUEST: Text = Text::new("Pull request", "Pull request");
pub const OPEN_PR: Text = Text::new("Open PR", "Open PR");
pub const EVIDENCE: Text = Text::new("Visual evidence", "Evidencia visual");
pub const BEFORE: Text = Text::new("before", "antes");
pub const AFTER: Text = Text::new("after", "después");
pub const APPROVE: Text = Text::new("Approve", "Approve");
pub const APPROVE_PR: Text = Text::new("Approve PR", "Approve PR");
pub const REQUEST: Text = Text::new("Request changes", "Pedir cambios");
pub const REPLY: Text = Text::new("Reply", "Responder");
pub const APPROVED: Text = Text::new("Approved", "Aprobado");
pub const LAST_ANSWER: Text = Text::new("Last answer", "Última respuesta");
pub const ELAPSED: Text = Text::new("elapsed", "elapsed");
pub const CUT_DIFF: Text = Text::new(
    "Truncated diff: some lines are not shown here.",
    "Diff recortado: hay líneas que no se muestran aquí.",
);
pub const GATE_NOTE: Text = Text::new("Approving opens the gate", "El gate se abre al aprobar");
pub const TASK_NOTE: Text = Text::new(
    "Details live here, outside the conversation",
    "El detalle vive aquí, fuera de la conversación",
);
pub const TIME: Text = Text::new("Time", "Tiempo");
pub const FOLDER: Text = Text::new("Folder", "Carpeta");

pub fn inspector(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("{agent}'s inspector"),
        Es => format!("Inspector de {agent}"),
    }
}

pub fn files(lang: Lang, n: usize) -> String {
    count(lang, n, ["file", "files"], ["archivo", "archivos"])
}

pub fn migrations(lang: Lang, n: usize) -> String {
    count(
        lang,
        n,
        ["migration", "migrations"],
        ["migración", "migraciones"],
    )
}

pub fn ci(lang: Lang, passed: u32, total: u32) -> String {
    match (lang, total) {
        (En, 0) => "No checks".into(),
        (Es, 0) => "Sin checks".into(),
        (En, _) if passed == total => format!("CI green · {passed}/{total} checks"),
        (Es, _) if passed == total => format!("CI en verde · {passed}/{total} checks"),
        (En, _) => format!("CI not green · {passed}/{total} checks"),
        (Es, _) => format!("CI sin verde · {passed}/{total} checks"),
    }
}

pub fn conflicts(lang: Lang, mergeable: bool, base: &str) -> String {
    match (lang, mergeable) {
        (En, true) => format!("No conflicts with {base}"),
        (En, false) => format!("Conflicts with {base}"),
        (Es, true) => format!("Sin conflictos con {base}"),
        (Es, false) => format!("Con conflictos con {base}"),
    }
}

pub fn branch_updated(lang: Lang, ago: &str) -> String {
    match lang {
        En => format!("branch updated {ago}"),
        Es => format!("rama actualizada {ago}"),
    }
}

pub fn pr_approved(lang: Lang, number: u32, agent: &str) -> String {
    match lang {
        En => format!("PR #{number} approved. {agent} can continue."),
        Es => format!("PR #{number} aprobado. {agent} puede continuar."),
    }
}

pub fn evidence_approved(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Evidence approved. {agent} can continue."),
        Es => format!("Evidencia aprobada. {agent} puede continuar."),
    }
}

pub fn migration_approved(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Migration approved. {agent} will apply the gate."),
        Es => format!("Migración aprobada. {agent} aplicará el gate."),
    }
}

pub fn gate_approved(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Gate approved. {agent} can continue."),
        Es => format!("Gate aprobado. {agent} puede continuar."),
    }
}

pub fn pr_opened(lang: Lang, number: u32) -> String {
    match lang {
        En => format!("PR #{number} opened in the browser"),
        Es => format!("PR #{number} abierto en el navegador"),
    }
}

pub fn pr_not_opened(lang: Lang, number: u32, reason: &str) -> String {
    match lang {
        En => format!("PR #{number} could not be opened: {reason}"),
        Es => format!("No se pudo abrir el PR #{number}: {reason}"),
    }
}

pub fn options_of(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Options for {agent}"),
        Es => format!("Opciones de {agent}"),
    }
}

pub const STOP: Text = Text::new("Stop", "Detener");
pub const REMOVE: Text = Text::new("Remove", "Quitar");
pub const REMOVE_ABOUT: Text = Text::new(
    "Its worktree is deleted. Its branch stays, and so does a worktree with uncommitted changes.",
    "Se borra su worktree. Su rama se conserva, y también un worktree con cambios sin commit.",
);

pub fn also_removes(lang: Lang, n: usize) -> String {
    let subagents = subagents(lang, n);
    match lang {
        En => format!("This also removes {subagents}."),
        Es => format!("Esto también quita {subagents}."),
    }
}

pub fn removes(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Remove {agent}?"),
        Es => format!("¿Quitar a {agent}?"),
    }
}

pub fn removing(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Removing {agent}. Its branch stays."),
        Es => format!("Quitando a {agent}. Su rama se conserva."),
    }
}

pub fn enlarge(lang: Lang, image: &str) -> String {
    match lang {
        En => format!("Enlarge {image}"),
        Es => format!("Ampliar {image}"),
    }
}

pub const CANCEL_REQUEST: Text = Text::new("Cancel change request", "Cancelar pedir cambios");
pub const CANCEL_REPLY: Text = Text::new("Cancel reply", "Cancelar respuesta");
pub const WAITING: Text = Text::new("Waiting for confirmation", "Esperando confirmación");
pub const STALE_GATE: Text = Text::new(
    "The gate changed. Cancel and review it before you answer.",
    "El gate cambió. Cancela y revísalo antes de responder.",
);
pub const CLOSED_GATE: Text = Text::new(
    "That gate closed, so this can no longer answer it.",
    "Ese gate se cerró, esto ya no puede responderlo.",
);
pub const AT_WORK: Text = Text::new(
    "It is working again. Send this when it finishes.",
    "Está trabajando de nuevo. Envíalo cuando termine.",
);

pub const TRANSCRIBING: Text = Text::new(
    "Transcribing your voice message",
    "Transcribiendo tu nota de voz",
);
pub const ANSWER_AFTER_TRANSCRIPT: Text = Text::new(
    "It can take up to 2 minutes",
    "Puede tardar hasta 2 minutos",
);
pub const VOICE_NOT_SENT: Text = Text::new(
    "Your voice message was not delivered",
    "Tu nota de voz no se entregó",
);
pub const RETRY: Text = Text::new("Try again", "Reintentar");

pub const NEW_GROUP: Text = Text::new("New group", "Nuevo grupo");
pub const EDIT_GROUP: Text = Text::new("Edit group", "Editar grupo");
pub const GROUP_NAME: Text = Text::new("Group name", "Nombre del grupo");
pub const GROUP_NAME_EXAMPLE: Text = Text::new("Release crew", "Equipo de release");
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
    "No deployed or saved agents available yet.",
    "Todavía no hay agentes disponibles.",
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

pub fn message_agent_placeholder(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("Message {name}..."),
        Es => format!("Escribe a {name}..."),
    }
}

pub fn not_delivered(lang: Lang, reason: &str) -> String {
    match lang {
        En => format!("Not delivered: {reason}"),
        Es => format!("No se entregó: {reason}"),
    }
}

pub const DELETE: Text = Text::new("Delete", "Borrar");

pub fn voice_sent(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Voice message sent to {agent}"),
        Es => format!("Nota de voz enviada a {agent}"),
    }
}

pub fn request_from(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Request changes from {agent}"),
        Es => format!("Pedir cambios a {agent}"),
    }
}

pub fn reply_to(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Reply to {agent}"),
        Es => format!("Responder a {agent}"),
    }
}

pub fn note_for(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Comment for {agent}"),
        Es => format!("Comentario para {agent}"),
    }
}

pub fn what_to_change(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("What {agent} should change"),
        Es => format!("Qué debe cambiar {agent}"),
    }
}

pub fn write_to(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Write to {agent}"),
        Es => format!("Escribe a {agent}"),
    }
}

pub fn send_to(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Send to {agent}"),
        Es => format!("Enviar a {agent}"),
    }
}

pub fn reply_sent(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Message sent to {agent}"),
        Es => format!("Mensaje enviado a {agent}"),
    }
}

pub fn changes_sent(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Changes sent to {agent}"),
        Es => format!("Cambios enviados a {agent}"),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ci_is_green_only_when_every_check_passed() {
        let both = |passed, total| Lang::ALL.map(|lang| ci(lang, passed, total));
        assert_eq!(
            both(9, 9),
            ["CI green · 9/9 checks", "CI en verde · 9/9 checks"]
        );
        assert_eq!(
            both(3, 4),
            ["CI not green · 3/4 checks", "CI sin verde · 3/4 checks"]
        );
        assert_eq!(both(0, 0), ["No checks", "Sin checks"]);
    }

    #[test]
    fn one_is_never_plural() {
        let both = |n| Lang::ALL.map(|lang| files(lang, n));
        assert_eq!(both(0), ["0 files", "0 archivos"]);
        assert_eq!(both(1), ["1 file", "1 archivo"]);
        assert_eq!(
            Lang::ALL.map(|lang| toggle_subagents(lang, false, 1, "Sora")),
            ["Show Sora's 1 subagent", "Mostrar 1 subagente de Sora"]
        );
    }
}
