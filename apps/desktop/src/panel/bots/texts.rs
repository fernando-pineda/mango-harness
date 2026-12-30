use mh_i18n::Lang::{self, En, Es};
use mh_i18n::Text;
use mh_protocol::UnixMs;
use mh_protocol::agents::{
    AgentCompletionNotice, RunStatus, SchedulePreset, ScheduledTask, TaskSchedule,
};

use crate::app::AppState;

pub fn clock(s: &AppState, at: UnixMs) -> String {
    let local = s.local_time(at);
    format!("{}:{:02}", local.hour, local.minute)
}

pub fn day_stamp(s: &AppState, lang: Lang, at: UnixMs, now: UnixMs) -> String {
    let local = s.local_time(at);
    let today = crate::shell::time::day(now, s.local_time(now));
    let days_ago = today - crate::shell::time::day(at, local);
    crate::shell::time::date_marker(lang, local, days_ago)
}

pub fn short_date(s: &AppState, lang: Lang, at: UnixMs, now: UnixMs) -> String {
    let local = s.local_time(at);
    let today = crate::shell::time::day(now, s.local_time(now));
    let days_ago = today - crate::shell::time::day(at, local);
    match (lang, days_ago) {
        (En, 0) => "Today".into(),
        (En, 1) => "Yesterday".into(),
        (Es, 0) => "Hoy".into(),
        (Es, 1) => "Ayer".into(),
        (En, _) => {
            const MONTHS: [&str; 12] = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            let m = MONTHS[(local.month.saturating_sub(1) as usize).min(11)];
            format!("{m} {}", local.day)
        }
        (Es, _) => {
            const MONTHS: [&str; 12] = [
                "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
            ];
            let m = MONTHS[(local.month.saturating_sub(1) as usize).min(11)];
            format!("{} {m}", local.day)
        }
    }
}

pub const BOTS: Text = Text::new("Bots", "Bots");
pub const DEPLOYED_AGENTS: Text = Text::new("Deployed agents", "Agentes desplegados");
pub const PANEL_SWITCH: Text = Text::new("Panel view", "Vista del panel");
pub const NEW_BOT: Text = Text::new("New bot", "Nuevo bot");
pub const ADD_MENU: Text = Text::new("Add", "Añadir");
pub const ADD_BOT: Text = Text::new("Add Bot", "Añadir Bot");
pub const ADD_GROUP: Text = Text::new("Add Group", "Añadir Grupo");
pub const PIN: Text = Text::new("Pin", "Fijar");
pub const UNPIN: Text = Text::new("Unpin", "Desfijar");
pub const SHOW_GROUP_BOTS: Text = Text::new("Show group bots", "Mostrar bots del grupo");
pub const HIDE_GROUP_BOTS: Text = Text::new("Hide group bots", "Ocultar bots del grupo");
pub const REMOVE_FROM_GROUP: Text = Text::new("Remove from group", "Sacar del grupo");
pub const MOVE_TO_GROUP: Text = Text::new("Move to group", "Mover al grupo");
pub const ADD_TO_GROUP: Text = Text::new("Add to group", "Agregar al grupo");
pub const MOVE_BOT: Text = Text::new("Move bot", "Mover bot");
pub const DROP_TO_REMOVE_FROM_GROUP: Text = Text::new(
    "Drop here to remove from group",
    "Suelta aquí para sacar del grupo",
);
pub const LEAVE_GROUP_SUB: Text = Text::new(
    "Confirm before updating group roles and scheduled tasks.",
    "Confirma antes de actualizar los roles y tareas programadas del grupo.",
);
pub const EDIT_BOT: Text = Text::new("Edit bot", "Editar bot");
pub const NEW_GROUP: Text = Text::new("New group", "Nuevo grupo");
pub const EDIT_BOT_GROUP: Text = Text::new("Edit bot group", "Editar grupo de bots");
pub const NEW_BOT_GROUP: Text = Text::new("New bot group", "Nuevo grupo de bots");
pub const GROUPS_HEAD: Text = Text::new("GROUPS", "GRUPOS");
pub const BOTS_HEAD: Text = Text::new("BOTS", "BOTS");
pub const RECURRING_TASKS: Text = Text::new("Recurring tasks", "Tareas recurrentes");
pub const NO_SCHEDULED_TASKS: Text = Text::new("No scheduled tasks", "Sin tareas programadas");
pub const PAUSED_TASKS: Text = Text::new("Paused · 0 active tasks", "Pausada · 0 tareas activas");
pub const NO_BOTS: Text = Text::new("No bots yet", "Aún no hay bots");
pub const NO_BOTS_ABOUT: Text = Text::new(
    "Create a persistent bot with its own memory, project folder, provider and recurring tasks.",
    "Crea un bot persistente con su memoria, carpeta de proyecto, proveedor y tareas recurrentes.",
);

pub const TAB_CHAT: Text = Text::new("Chat", "Chat");
pub const TAB_SCHEDULED: Text = Text::new("Scheduled", "Programadas");
pub const TAB_MEMORY: Text = Text::new("Memory", "Memoria");
pub const TAB_RULES: Text = Text::new("Rules", "Reglas");
pub const BACK_TO_BOTS: Text = Text::new("Back to Bots", "Volver a Bots");
pub const NOTIFICATIONS: Text = Text::new("Notifications", "Notificaciones");
pub const MORE_OPTIONS: Text = Text::new("More options", "Más opciones");
pub const PAUSE_BOT: Text = Text::new("Pause bot", "Pausar bot");
pub const RESUME_BOT: Text = Text::new("Resume bot", "Reanudar bot");
pub const BOT_STATUS_ACTIVE: Text = Text::new("Bot active", "Bot activo");
pub const BOT_STATUS_WORKING: Text = Text::new("Bot working", "Bot trabajando");
pub const BOT_STATUS_INACTIVE: Text = Text::new("Bot inactive", "Bot inactivo");
pub const DELETE_BOT: Text = Text::new("Delete bot", "Eliminar bot");
pub const DELETE_GROUP: Text = Text::new("Delete group", "Eliminar grupo");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentNoticeKind {
    Done,
    Failed,
    Running,
    Message,
}

impl From<RunStatus> for AgentNoticeKind {
    fn from(status: RunStatus) -> Self {
        match status {
            RunStatus::Done => Self::Done,
            RunStatus::Failed => Self::Failed,
            RunStatus::Running => Self::Running,
        }
    }
}

pub fn agent_completion_display_name(notice: &AgentCompletionNotice) -> &str {
    let name = notice.agent_name.trim();
    if !name.is_empty() {
        return name;
    }
    notice
        .task
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
}

pub fn agent_notice_sentence(lang: Lang, kind: AgentNoticeKind, name: &str) -> String {
    let name = name.trim();
    match (lang, kind, name.is_empty()) {
        (En, AgentNoticeKind::Done, true) => "Task is done".into(),
        (En, AgentNoticeKind::Done, false) => format!("Task {name} is done"),
        (Es, AgentNoticeKind::Done, true) => "La tarea está lista".into(),
        (Es, AgentNoticeKind::Done, false) => format!("La tarea {name} está lista"),
        (En, AgentNoticeKind::Failed, true) => "Task failed".into(),
        (En, AgentNoticeKind::Failed, false) => format!("Task {name} failed"),
        (Es, AgentNoticeKind::Failed, true) => "La tarea falló".into(),
        (Es, AgentNoticeKind::Failed, false) => format!("La tarea {name} falló"),
        (En, AgentNoticeKind::Running, true) => "Task is running".into(),
        (En, AgentNoticeKind::Running, false) => format!("Task {name} is running"),
        (Es, AgentNoticeKind::Running, true) => "La tarea está en curso".into(),
        (Es, AgentNoticeKind::Running, false) => format!("La tarea {name} está en curso"),
        (En, AgentNoticeKind::Message, true) => "Task sent a message".into(),
        (En, AgentNoticeKind::Message, false) => format!("Task {name} sent a message"),
        (Es, AgentNoticeKind::Message, true) => "La tarea envió un mensaje".into(),
        (Es, AgentNoticeKind::Message, false) => format!("La tarea {name} envió un mensaje"),
    }
}

pub fn agent_completion_sentence(lang: Lang, notice: &AgentCompletionNotice) -> String {
    agent_notice_sentence(
        lang,
        AgentNoticeKind::from(notice.status),
        agent_completion_display_name(notice),
    )
}

pub const SCHEDULED_TASK: Text = Text::new("Scheduled task", "Tarea programada");
pub const GROUP_TASK: Text = Text::new("Group task", "Tarea del grupo");
pub const COMPLETED: Text = Text::new("Completed", "Completada");
pub const FAILED: Text = Text::new("Failed", "Fallida");
pub const RUNNING: Text = Text::new("Running", "En curso");
pub const NEXT: Text = Text::new("Next", "Próxima");
pub const LAST: Text = Text::new("Last", "Última");
pub const PAUSED: Text = Text::new("Paused", "Pausada");
pub const PAUSED_BY_YOU: Text = Text::new("Paused by you", "Pausada por ti");
pub const RUN_NOW: Text = Text::new("Run now", "Ejecutar ahora");
pub const NEW_TASK: Text = Text::new("New task", "Nueva tarea");
pub const OPEN_IN_CHAT: Text = Text::new("Open in chat", "Abrir en el chat");
pub const EDIT_TASK: Text = Text::new("Edit task", "Editar tarea");
pub const DELETE: Text = Text::new("Delete", "Eliminar");
pub const CLOSE: Text = Text::new("Close", "Cerrar");
pub const CANCEL: Text = Text::new("Cancel", "Cancelar");
pub const SAVE_CHANGES: Text = Text::new("Save changes", "Guardar cambios");
pub const CREATE_TASK: Text = Text::new("Create task", "Crear tarea");
pub const TEST_NOW: Text = Text::new("Test now", "Probar ahora");

pub const NEW_RECURRING_TASK: Text = Text::new("New recurring task", "Nueva tarea recurrente");
pub const EDIT_RECURRING_TASK: Text = Text::new("Edit recurring task", "Editar tarea recurrente");
pub const FIELD_NAME: Text = Text::new("Name", "Nombre");
pub const FIELD_ROLE: Text = Text::new("Role", "Rol");
pub const FIELD_PROMPT: Text = Text::new("Instruction for the bot", "Instrucción para el bot");
pub const FIELD_REPEAT: Text = Text::new("Repeat", "Repetir");
pub const FIELD_DAYS: Text = Text::new("Days", "Días");
pub const FIELD_TIME: Text = Text::new("Time", "Hora");
pub const FIELD_TIMEZONE: Text = Text::new("Time zone", "Zona horaria");
pub const NOTIFY_ON_FINISH: Text = Text::new("Notify me when it finishes", "Avisarme al terminar");
pub const RECENT_RUNS: Text = Text::new("Recent runs", "Últimas ejecuciones");
pub const NO_RUNS_YET: Text = Text::new("No runs recorded yet.", "Aún no hay ejecuciones.");
pub const NO_TASKS_YET: Text = Text::new(
    "No recurring tasks yet. Create one to run on a schedule.",
    "Aún no hay tareas recurrentes. Crea una para ejecutarla automáticamente.",
);

pub const PRESET_DAILY: Text = Text::new("Daily", "Diario");
pub const PRESET_WEEKDAYS: Text = Text::new("Weekdays", "Días hábiles");
pub const PRESET_WEEKLY: Text = Text::new("Weekly", "Semanal");
pub const PRESET_MONTHLY: Text = Text::new("Monthly", "Mensual");
pub const PRESET_CUSTOM: Text = Text::new("Custom", "Personalizado");

pub const MEM_PLACEHOLDER: Text = Text::new("Add a memory...", "Agregar un recuerdo...");
pub const MEM_ADD: Text = Text::new("Add", "Agregar");
pub const ADDED_BY_YOU: Text = Text::new("Added by you", "Agregado por ti");
pub const NO_MEMORIES: Text = Text::new(
    "No saved memories yet. Add a fact above or let the bot save key context.",
    "Aún no hay recuerdos guardados. Agrega un dato arriba o deja que el bot guarde contexto clave.",
);

pub const BOT_SUB: Text = Text::new(
    "A bot is a persistent agent: it keeps its chat, memory, soul and instructions across tasks.",
    "Un bot es un agente persistente: conserva su chat, memoria, alma e instrucciones entre tareas.",
);
pub const PROVIDER_AND_MODEL: Text = Text::new("Provider and model", "Proveedor y modelo");
pub const PROVIDER_MODEL_HELP: Text = Text::new(
    "Choose provider, model and effort in one picker, just like the main chat.",
    "Se elige proveedor, modelo y esfuerzo en un solo selector, igual que en el chat principal.",
);
pub const SOUL: Text = Text::new("Soul", "Alma");
pub const SOUL_HELP: Text = Text::new(
    "Its character and tone. Injected when each session starts.",
    "Su carácter y tono. Se inyecta al iniciar cada sesión.",
);
pub const INSTRUCTIONS: Text = Text::new("Instructions", "Instrucciones");
pub const INSTRUCTIONS_PH: Text = Text::new(
    "Extra rules for this bot (optional)...",
    "Reglas adicionales para este bot (opcional)...",
);
pub const PROJECT_FOLDER: Text = Text::new("Project folder", "Carpeta de proyecto");
pub const BOT_NOTIFICATIONS_SUB: Text = Text::new(
    "Notify me when a task finishes or it replies in a group.",
    "Avisarme cuando termine una tarea o responda en un grupo.",
);
pub const CREATE_BOT: Text = Text::new("Create bot", "Crear bot");

pub const GROUP_SUB: Text = Text::new(
    "Bots in a group share one chat and its rules. They reply when you mention them with @.",
    "Los bots del grupo comparten un chat y reglas. Responden cuando los mencionas con @.",
);
pub const GROUP_MEMBERS: Text = Text::new("Members", "Miembros");
pub const GROUP_MEMBER_HINT: Text = Text::new(
    "Each bot keeps its own session, memory and provider.",
    "Cada bot conserva su propia sesión, memoria y proveedor.",
);
pub const GROUP_RULES: Text = Text::new("Group rules", "Reglas del grupo");
pub const SUPERVISOR: Text = Text::new("Supervisor", "Supervisor");
pub const OPTIONAL: Text = Text::new("Optional", "Opcional");
pub const NONE: Text = Text::new("None", "Ninguno");
pub const SUPERVISOR_HELP: Text = Text::new(
    "Optional. Wakes once after every mentioned bot finishes.",
    "Opcional. Se activa una sola vez cuando terminan todos los bots mencionados.",
);
pub const CREATE_GROUP: Text = Text::new("Create group", "Crear grupo");
pub const SUPERVISES: Text = Text::new("Supervises", "Supervisa");
pub const BOT_GROUP: Text = Text::new("Bot group", "Grupo de bots");
pub const MENTION_BOT: Text = Text::new("Mention a bot", "Mencionar a un bot");
pub const MENTION_ENTER: Text = Text::new("Enter to mention", "Enter para mencionar");
pub const GROUP_TASKS_HEAD: Text =
    Text::new("Group recurring tasks", "Tareas recurrentes del grupo");
pub const GROUP_TASKS_SUB: Text = Text::new(
    "Each task runs in the group chat and can be assigned to one bot or everyone.",
    "Cada tarea se ejecuta en el chat del grupo y puede asignarse a un bot o a todos.",
);
pub const ASSIGNED_TO: Text = Text::new("To", "Para");
pub const EVERYONE: Text = Text::new("Everyone", "Todos");

pub const OV_SUB: Text = Text::new(
    "Every task across your bots and groups, ordered by next run.",
    "Todas las tareas de tus bots y grupos, ordenadas por la próxima ejecución.",
);
pub const OV_ALL: Text = Text::new("All", "Todas");
pub const OV_GROUPS: Text = Text::new("Groups", "Grupos");
pub const OV_SEARCH: Text = Text::new("Search task or bot...", "Buscar tarea o bot...");
pub const OV_TODAY: Text = Text::new("TODAY", "HOY");
pub const OV_TOMORROW: Text = Text::new("TOMORROW", "MAÑANA");
pub const OV_UPCOMING: Text = Text::new("UPCOMING", "PRÓXIMAS");
pub const OV_PAUSED_GROUP: Text = Text::new("PAUSED", "PAUSADAS");
pub const OV_MANAGE: Text = Text::new("Manage bots", "Administrar bots");

pub const NEEDS_BOT_NAME: Text = Text::new("Enter a bot name", "Escribe un nombre para el bot");
pub const NEEDS_TASK_NAME: Text = Text::new("Enter a task name", "Escribe un nombre para la tarea");
pub const NEEDS_TASK_PROMPT: Text = Text::new(
    "Enter an instruction for the task",
    "Escribe una instrucción para la tarea",
);
pub const NEEDS_GROUP_MEMBERS: Text = Text::new(
    "Pick at least one bot for the group",
    "Elige al menos un bot para el grupo",
);
pub const BOT_SAVED: Text = Text::new("Bot saved", "Bot guardado");
pub const TASK_SAVED: Text = Text::new("Recurring task saved", "Tarea recurrente guardada");
pub const TASK_STARTED: Text = Text::new("Task run started", "Ejecución iniciada");
pub const RULES_SAVED: Text = Text::new("Group rules saved", "Reglas del grupo guardadas");

pub const DAY_LETTERS_EN: [&str; 7] = ["M", "T", "W", "T", "F", "S", "S"];
pub const DAY_LETTERS_ES: [&str; 7] = ["L", "M", "M", "J", "V", "S", "D"];

pub fn day_letters(lang: Lang) -> &'static [&'static str; 7] {
    match lang {
        En => &DAY_LETTERS_EN,
        Es => &DAY_LETTERS_ES,
    }
}

pub fn preset_label(lang: Lang, preset: SchedulePreset) -> &'static str {
    match preset {
        SchedulePreset::Daily => PRESET_DAILY.get(lang),
        SchedulePreset::Weekdays => PRESET_WEEKDAYS.get(lang),
        SchedulePreset::Weekly => PRESET_WEEKLY.get(lang),
        SchedulePreset::Monthly => PRESET_MONTHLY.get(lang),
        SchedulePreset::Custom => PRESET_CUSTOM.get(lang),
    }
}

pub fn bot_tasks_sub(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("{name} runs them in its chat, with its memory, folder and tools."),
        Es => {
            format!("{name} las ejecuta en su chat, con su memoria, su carpeta y sus herramientas.")
        }
    }
}

pub fn bot_memory_title(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("What {name} remembers"),
        Es => format!("Lo que {name} recuerda"),
    }
}

pub fn bot_memory_sub(lang: Lang, name: &str) -> String {
    match lang {
        En => format!(
            "Short facts {name} uses in every conversation and task. {name} saves them with tools; you can edit or delete them."
        ),
        Es => format!(
            "Datos breves que {name} usa en cada conversación y tarea. Los guarda con sus herramientas; tú puedes corregirlos o borrarlos."
        ),
    }
}

pub fn saved_by(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("Saved by {name}"),
        Es => format!("Guardado por {name}"),
    }
}

pub fn mem_foot(lang: Lang, folder: &str) -> String {
    match lang {
        En => format!("Memory and wiki for #{folder} load when each session starts."),
        Es => format!("La memoria y el wiki de #{folder} se cargan al iniciar cada sesión."),
    }
}

pub fn open_folder_wiki(lang: Lang, folder: &str) -> String {
    match lang {
        En => format!("Open #{folder} wiki"),
        Es => format!("Ver wiki de #{folder}"),
    }
}

pub fn message_bot_placeholder(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("Message {name}..."),
        Es => format!("Escríbele a {name}..."),
    }
}

pub fn message_group_placeholder(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("Message {name}... type @ to mention"),
        Es => format!("Mensaje para {name}... escribe @ para mencionar"),
    }
}

pub fn bots_count(lang: Lang, n: usize) -> String {
    match (lang, n) {
        (_, 1) => "1 bot".into(),
        (_, n) => format!("{n} bots"),
    }
}

pub fn active_paused_summary(lang: Lang, active: usize, paused: usize) -> String {
    match lang {
        En => format!("{active} active · {paused} paused"),
        Es => format!(
            "{active} activas · {paused} pausada{}",
            if paused == 1 { "" } else { "s" }
        ),
    }
}

pub const DEFAULT_BOT_NAME: &str = "Sol";
pub const DEFAULT_TIMEZONE: &str = "CDMX";

pub const VOICE: Text = Text::new("Voice", "Voz");
pub const SEND: Text = Text::new("Send", "Enviar");
pub const EDIT: Text = Text::new("Edit", "Editar");
pub const ROLE_PLACEHOLDER: Text = Text::new("Growth analyst", "Analista de crecimiento");
pub const GROUP_NAME_PLACEHOLDER: Text = Text::new("Growth", "Crecimiento");
pub const TASK_NAME_PLACEHOLDER: Text = Text::new("Morning recap", "Resumen matutino");
pub const BOT_FALLBACK: Text = Text::new("Bot", "Bot");
pub const GROUP_FALLBACK: Text = Text::new("Group", "Grupo");
pub const FIELD_DAYS_OF_MONTH: Text = Text::new("Days of month", "Días del mes");
pub const MONTHLY_END_OF_MONTH_HINT: Text = Text::new(
    "Days 29–31 run on the last day of shorter months.",
    "Los días 29–31 se ejecutan el último día en meses más cortos.",
);
pub const LONGER_MONTHS_DAYS: Text = Text::new("Longer months:", "Meses más largos:");
pub const NEEDS_MONTHLY_DAYS: Text = Text::new(
    "Pick at least one day of the month",
    "Elige al menos un día del mes",
);
pub const PICK_MONTHLY_DAY: Text = Text::new("Pick at least one day", "Elige al menos un día");
pub const NO_BOTS_FOR_GROUP: Text = Text::new(
    "Create a bot first to add members to a group.",
    "Crea un bot primero para agregar miembros a un grupo.",
);
pub const CREATE_BOT_FIRST: Text = Text::new(
    "Create a bot first to schedule a task.",
    "Crea un bot primero para programar una tarea.",
);

pub fn timezone_options() -> Vec<(String, String)> {
    vec![
        ("CDMX".into(), "CDMX".into()),
        ("America/New_York".into(), "New York".into()),
        ("America/Los_Angeles".into(), "Los Angeles".into()),
        ("Europe/Madrid".into(), "Madrid".into()),
        ("UTC".into(), "UTC".into()),
    ]
}

pub fn selected_count(lang: Lang, n: usize) -> String {
    match lang {
        En => format!("{n} selected"),
        Es => format!("{n} seleccionados"),
    }
}

pub fn task_editor_sub(lang: Lang, target: &str, folder: &str) -> String {
    match lang {
        En => format!("Runs in {target}'s chat, with memory, #{folder} folder and tools."),
        Es => format!(
            "Se ejecuta en el chat de {target}, con su memoria, su carpeta #{folder} y sus herramientas."
        ),
    }
}

pub fn task_prompt_help(lang: Lang, target: &str) -> String {
    match lang {
        En => format!(
            "Sent to {target} on the chosen day and time. Keeps session context and memory."
        ),
        Es => format!(
            "Se envía a {target} el día y hora elegidos. Conserva el contexto de sesión y su memoria."
        ),
    }
}

pub fn task_notify_sub(lang: Lang, target: &str) -> String {
    match lang {
        En => format!("The reply stays in {target}'s chat and arrives as a notification."),
        Es => format!("La respuesta queda en el chat de {target} y llega como notificación."),
    }
}

pub fn replying_status(lang: Lang, names: &[String]) -> String {
    match (lang, names) {
        (En, [one]) => format!("{one} is replying…"),
        (En, [a, b]) => format!("{a} and {b} are replying…"),
        (En, many) => format!("{} bots are replying…", many.len()),
        (Es, [one]) => format!("{one} está respondiendo…"),
        (Es, [a, b]) => format!("{a} y {b} están respondiendo…"),
        (Es, many) => format!("{} bots están respondiendo…", many.len()),
    }
}

pub fn format_schedule(lang: Lang, s: &TaskSchedule) -> String {
    if let Some(interval) = s.interval_hours.filter(|&h| h > 0) {
        let base = match lang {
            En => format!("Every {interval} h"),
            Es => format!("Cada {interval} h"),
        };
        if let (Some(a), Some(b)) = (s.window_start_hour, s.window_end_hour) {
            return format!("{base} · {a}:00–{b}:00");
        }
        return base;
    }
    let time = format!("{}:{:02}", s.hour, s.minute);
    match s.preset {
        SchedulePreset::Daily => match lang {
            En => format!("Every day · {time}"),
            Es => format!("Cada día · {time}"),
        },
        SchedulePreset::Weekdays => match lang {
            En => format!("Mon–Fri · {time}"),
            Es => format!("Lun–Vie · {time}"),
        },
        SchedulePreset::Weekly => {
            let day = s
                .days
                .first()
                .copied()
                .map(|d| weekday_name(lang, d))
                .unwrap_or_else(|| weekday_name(lang, 0));
            format!("{day} · {time}")
        }
        SchedulePreset::Monthly => {
            let days = s.normalized_monthly_days();
            match (lang, days.len()) {
                (En, 0) => format!("Monthly · {time}"),
                (Es, 0) => format!("Mensual · {time}"),
                (En, 1) => format!("Monthly · Day {} · {time}", days[0]),
                (Es, 1) => format!("Mensual · Día {} · {time}", days[0]),
                (En, _) => format!("Monthly · Days {} · {time}", format_day_list(&days, 4)),
                (Es, _) => format!("Mensual · Días {} · {time}", format_day_list(&days, 4)),
            }
        }
        SchedulePreset::Custom => {
            let short = short_days(lang, &s.days);
            if short.is_empty() {
                time
            } else {
                format!("{short} · {time}")
            }
        }
    }
}

pub fn format_cadence_short(lang: Lang, s: &TaskSchedule) -> String {
    if let Some(interval) = s.interval_hours.filter(|&h| h > 0) {
        return match lang {
            En => format!("Every {interval} h"),
            Es => format!("Cada {interval} h"),
        };
    }
    match s.preset {
        SchedulePreset::Daily => PRESET_DAILY.get(lang).into(),
        SchedulePreset::Weekdays => match lang {
            En => "Mon–Fri".into(),
            Es => "Lun–Vie".into(),
        },
        SchedulePreset::Weekly => PRESET_WEEKLY.get(lang).into(),
        SchedulePreset::Monthly => {
            let days = s.normalized_monthly_days();
            match (lang, days.len()) {
                (En, 0) | (Es, 0) => PRESET_MONTHLY.get(lang).into(),
                (En, 1) => format!("Day {}", days[0]),
                (Es, 1) => format!("Día {}", days[0]),
                (En, _) => format!("Days {}", format_day_list(&days, 3)),
                (Es, _) => format!("Días {}", format_day_list(&days, 3)),
            }
        }
        SchedulePreset::Custom => short_days(lang, &s.days),
    }
}

fn weekday_name(lang: Lang, day: u8) -> &'static str {
    match (lang, day % 7) {
        (En, 0) => "Monday",
        (En, 1) => "Tuesday",
        (En, 2) => "Wednesday",
        (En, 3) => "Thursday",
        (En, 4) => "Friday",
        (En, 5) => "Saturday",
        (En, _) => "Sunday",
        (Es, 0) => "Lunes",
        (Es, 1) => "Martes",
        (Es, 2) => "Miércoles",
        (Es, 3) => "Jueves",
        (Es, 4) => "Viernes",
        (Es, 5) => "Sábado",
        (Es, _) => "Domingo",
    }
}

fn short_days(lang: Lang, days: &[u8]) -> String {
    let letters = day_letters(lang);
    days.iter()
        .filter_map(|&d| letters.get(d as usize).copied())
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn format_duration_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    if mins > 0 {
        format!("{mins}m {secs:02}s")
    } else {
        format!("{secs}s")
    }
}

fn short_weekday_name(lang: Lang, day: u8) -> &'static str {
    match (lang, day % 7) {
        (En, 0) => "Mon",
        (En, 1) => "Tue",
        (En, 2) => "Wed",
        (En, 3) => "Thu",
        (En, 4) => "Fri",
        (En, 5) => "Sat",
        (En, _) => "Sun",
        (Es, 0) => "Lun",
        (Es, 1) => "Mar",
        (Es, 2) => "Mié",
        (Es, 3) => "Jue",
        (Es, 4) => "Vie",
        (Es, 5) => "Sáb",
        (Es, _) => "Dom",
    }
}

pub fn monthly_days_csv(days: &[u8]) -> String {
    let mut sorted: Vec<u8> = days
        .iter()
        .copied()
        .filter(|&d| (1..=31).contains(&d))
        .collect();
    sorted.sort_unstable();
    sorted.dedup();
    format_day_list(&sorted, 6)
}

fn format_day_list(days: &[u8], max_shown: usize) -> String {
    if days.len() <= max_shown {
        days.iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        let shown = days[..max_shown]
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let extra = days.len() - max_shown;
        format!("{shown} +{extra}")
    }
}

fn short_month_name(lang: Lang, month: u32) -> &'static str {
    const MONTHS_EN: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const MONTHS_ES: [&str; 12] = [
        "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
    ];
    let idx = month.saturating_sub(1).min(11) as usize;
    match lang {
        En => MONTHS_EN[idx],
        Es => MONTHS_ES[idx],
    }
}

pub fn calendar_days_ahead(at: UnixMs, now: UnixMs, timezone: &str) -> i64 {
    TaskSchedule::local_day_number(at, timezone) - TaskSchedule::local_day_number(now, timezone)
}

pub fn format_relative_next(lang: Lang, next_at: i64, now: i64, schedule: &TaskSchedule) -> String {
    let diff_ms = next_at - now;
    if diff_ms > 0 && diff_ms < 2 * 3_600_000 {
        let total_mins = (diff_ms / 60_000).max(1);
        let h = total_mins / 60;
        let m = total_mins % 60;
        return match (lang, h) {
            (En, 0) => format!("In {m} min"),
            (En, _) => format!("In {h} h {m} min"),
            (Es, 0) => format!("En {m} min"),
            (Es, _) => format!("En {h} h {m} min"),
        };
    }
    let (ty, tm, td, th, tmin, dow) = TaskSchedule::local_parts(next_at, &schedule.timezone);
    let (ny, _, _, _, _, _) = TaskSchedule::local_parts(now, &schedule.timezone);
    let days = calendar_days_ahead(next_at, now, &schedule.timezone);
    let time = format!("{th}:{tmin:02}");
    match (lang, days) {
        (En, ..=0) => format!("Today {time}"),
        (En, 1) => format!("Tomorrow {time}"),
        (Es, ..=0) => format!("Hoy {time}"),
        (Es, 1) => format!("Mañana {time}"),
        (lang, 2..=6) if schedule.preset != SchedulePreset::Monthly => {
            format!("{} {time}", short_weekday_name(lang, dow))
        }
        (En, _) => {
            let mon = short_month_name(En, tm);
            if ty != ny {
                format!("{mon} {td}, {ty} · {time}")
            } else {
                format!("{mon} {td} · {time}")
            }
        }
        (Es, _) => {
            let mon = short_month_name(Es, tm);
            if ty != ny {
                format!("{td} {mon} {ty} · {time}")
            } else {
                format!("{td} {mon} · {time}")
            }
        }
    }
}

pub fn format_next_task_compact(lang: Lang, task: &ScheduledTask, now: UnixMs) -> String {
    let when = match task.next_run_at.or_else(|| task.schedule.next_run_at(now)) {
        Some(next_at) => format_relative_next(lang, next_at, now, &task.schedule),
        None => format_schedule(lang, &task.schedule),
    };
    format!("{} · {when}", task.name)
}

pub fn toggle_group_bots_label(lang: Lang, open: bool, count: usize, name: &str) -> String {
    match (lang, open, count) {
        (En, true, 1) => format!("Hide 1 bot in {name}"),
        (En, true, n) => format!("Hide {n} bots in {name}"),
        (En, false, 1) => format!("Show 1 bot in {name}"),
        (En, false, n) => format!("Show {n} bots in {name}"),
        (Es, true, 1) => format!("Ocultar 1 bot de {name}"),
        (Es, true, n) => format!("Ocultar {n} bots de {name}"),
        (Es, false, 1) => format!("Mostrar 1 bot de {name}"),
        (Es, false, n) => format!("Mostrar {n} bots de {name}"),
    }
}

pub fn leave_group_title(lang: Lang, bot_name: &str, group_name: &str) -> String {
    match lang {
        En => format!("Remove {bot_name} from {group_name}?"),
        Es => format!("¿Sacar a {bot_name} de {group_name}?"),
    }
}

pub fn leave_group_supervisor_impact(lang: Lang, bot_name: &str, group_name: &str) -> String {
    match lang {
        En => format!(
            "{bot_name} is the Supervisor of {group_name}. Removing it will leave the group without a Supervisor."
        ),
        Es => format!(
            "{bot_name} es el Supervisor de {group_name}. Al sacarlo, el grupo quedará sin Supervisor."
        ),
    }
}

pub fn leave_group_tasks_impact(lang: Lang, tasks: &[String], sole_tasks: &[String]) -> String {
    let all = tasks.join(", ");
    if sole_tasks.is_empty() {
        match lang {
            En => format!("Assigned to scheduled task(s): {all}. It will be unassigned."),
            Es => {
                format!("Tiene asignadas las tareas programadas: {all}. Se quitará como asignado.")
            }
        }
    } else {
        let paused = sole_tasks.join(", ");
        match lang {
            En => format!(
                "Assigned to scheduled task(s): {all}. It will be unassigned and tasks with no remaining assignees will be paused ({paused})."
            ),
            Es => format!(
                "Tiene asignadas las tareas programadas: {all}. Se quitará como asignado y las tareas sin otros asignados quedarán pausadas ({paused})."
            ),
        }
    }
}

pub fn leave_group_last_member_impact(
    lang: Lang,
    bot_name: &str,
    group_name: &str,
    tasks: &[String],
) -> String {
    let list = tasks.join(", ");
    match lang {
        En => format!(
            "{bot_name} is the last member of {group_name}. Active group tasks ({list}) will be paused."
        ),
        Es => format!(
            "{bot_name} es el último miembro de {group_name}. Las tareas activas del grupo ({list}) quedarán pausadas."
        ),
    }
}

pub fn leave_group_move_impact(lang: Lang, bot_name: &str, dest_group: &str) -> String {
    match lang {
        En => format!("After leaving, {bot_name} will be added to {dest_group}."),
        Es => format!("Al salir, {bot_name} se agregará a {dest_group}."),
    }
}

pub const SEARCH_BOTS: Text = Text::new("Search bots...", "Buscar bots...");
pub const SEARCH_BOTS_BTN: Text = Text::new("Search bots", "Buscar bots");
pub const OPEN_BOT_SIDEBAR: Text = Text::new("Bot sidebar", "Panel del bot");
pub const OPEN_GROUP_SIDEBAR: Text = Text::new("Group sidebar", "Panel del grupo");
pub const GROUP_OPTIONS_HEAD: Text = Text::new("GROUP OPTIONS", "OPCIONES DEL GRUPO");
pub const GROUP_MEMBERS_HEAD: Text = Text::new("MEMBERS", "MIEMBROS");
pub const GROUP_SETTINGS: Text = Text::new("Group settings", "Ajustes del grupo");
pub const NO_GROUP_MEMBERS: Text = Text::new("No members yet", "Aún no hay miembros");
pub const BROWSER_HEAD: Text = Text::new("BROWSER", "NAVEGADOR");
pub const BROWSER_IDLE: Text = Text::new(
    "Browser preview appears here when the bot navigates.",
    "La vista del navegador aparece aquí cuando el bot navega.",
);
pub const BROWSER_NO_URL: Text = Text::new("No active session", "Sin sesión activa");
pub const TAKE_CONTROL: Text = Text::new("Take control", "Tomar control");
pub const RELEASE_CONTROL: Text = Text::new("Release control", "Soltar control");
pub const EXPAND_BROWSER: Text = Text::new("Expand browser", "Expandir navegador");
pub const BOT_OPTIONS_HEAD: Text = Text::new("BOT OPTIONS", "OPCIONES DEL BOT");
pub const OPT_TASKS: Text = Text::new("Scheduled tasks", "Tareas programadas");
pub const OPT_WATCHERS: Text = Text::new("Watchers", "Watchers");
pub const OPT_LEARNING: Text = Text::new("Memories & wiki", "Memorias y wiki");
pub const OPT_RULES: Text = Text::new("Rules & source of truth", "Reglas y fuente de verdad");
pub const OPT_RULES_SHORT: Text = Text::new("Rules", "Reglas");
pub const OPT_IDENTITY: Text = Text::new("Identity & model", "Identidad y modelo");
pub const OPT_IDENTITY_SHORT: Text = Text::new("Identity", "Identidad");
pub const DEPLOYED_FLOATING: Text = Text::new("Deployed agents", "Agentes desplegados");
pub const PAUSED_SUB: Text = Text::new(
    "This bot is paused. Scheduled tasks and watchers wait until you resume it.",
    "Este bot está pausado. Las tareas programadas y watchers esperan hasta que lo reanudes.",
);
pub const OPEN_OPTIONS: Text = Text::new("Bot options", "Opciones del bot");

pub const WATCHERS_SUB: Text = Text::new(
    "Watchers scoped to this bot filter incoming events and deliver only actionable summaries.",
    "Los watchers de este bot filtran eventos entrantes y entregan solo resúmenes accionables.",
);
pub const ADD_WATCHER: Text = Text::new("Add watcher", "Agregar watcher");
pub const CONFIGURE: Text = Text::new("Configure", "Configurar");
pub const WATCHER_SAVED: Text = Text::new("Watcher saved", "Watcher guardado");
pub const NO_WATCHERS_BOT: Text = Text::new(
    "No watchers assigned to this bot yet.",
    "Aún no hay watchers asignados a este bot.",
);
pub const WATCHER_PASSED: Text = Text::new("Passed", "Aprobado");
pub const WATCHER_FILTERED: Text = Text::new("Filtered", "Filtrado");
pub const RECENT_DECISIONS: Text = Text::new("Recent decisions", "Decisiones recientes");
pub const EVALUATOR_AGENT: Text = Text::new("Evaluator agent", "Agente evaluador");
pub const SUMMARIZE_EVENTS: Text = Text::new("Summarize digest", "Resumir digest");
pub const SUMMARIZE_EVENTS_SUB: Text = Text::new(
    "Compress matching events into a concise brief before notifying this bot.",
    "Comprime eventos relevantes en un resumen breve antes de avisar a este bot.",
);
pub const WATCHER_CRITERIA: Text = Text::new("Evaluation criteria", "Criterios de evaluación");
pub const WATCHER_SOURCE: Text = Text::new("Source", "Origen");
pub const WATCHER_CONNECTOR: Text = Text::new("Connector", "Conector");
pub const BACK_TO_LIST: Text = Text::new("Back", "Volver");
pub const SAVE_WATCHER: Text = Text::new("Save watcher", "Guardar watcher");

pub const MEMORIES_TAB: Text = Text::new("Memories", "Memorias");
pub const WIKI_TAB: Text = Text::new("Wiki", "Wiki");
pub const WIKI_TITLE_PH: Text = Text::new("Wiki page title...", "Título de página wiki...");
pub const WIKI_CONTENT_PH: Text = Text::new(
    "Document durable context, runbooks, or playbooks for this bot...",
    "Documenta contexto duradero, guías o playbooks para este bot...",
);
pub const WIKI_ADD: Text = Text::new("Add wiki page", "Agregar página wiki");
pub const WIKI_SAVE: Text = Text::new("Save wiki page", "Guardar página wiki");
pub const EDIT_ITEM: Text = Text::new("Edit", "Editar");
pub const CONFIRM_DELETE_BOT: Text = Text::new("Confirm delete", "Confirmar eliminación");
pub const DELETE_BOT_CONFIRM_SUB: Text = Text::new(
    "This permanently removes the bot, its chat history, memories and scheduled tasks.",
    "Esto elimina permanentemente el bot, su historial de chat, memorias y tareas programadas.",
);
pub const EDIT_GROUP_SHORT: Text = Text::new("Edit group", "Editar grupo");
pub const NO_WIKI: Text = Text::new(
    "No wiki pages yet. Add a page above or let self-learning build them.",
    "Aún no hay páginas wiki. Agrega una arriba o deja que el autoaprendizaje las genere.",
);
pub const CAT_LESSON: Text = Text::new("Lesson", "Lección");
pub const CAT_DECISION: Text = Text::new("Decision", "Decisión");
pub const CAT_AVOIDED_MISTAKE: Text = Text::new("Avoided mistake", "Error evitado");

pub const BOT_RULES_TITLE: Text = Text::new("Bot rules", "Reglas del bot");
pub const BOT_RULES_SUB: Text = Text::new(
    "Injected as ground-truth operating instructions for this bot and every agent it deploys.",
    "Se inyectan como instrucciones base para este bot y cada agente que despliega.",
);
pub const BOT_RULES_SAVED: Text = Text::new("Bot rules saved", "Reglas del bot guardadas");
pub const OVERRIDE_LOCAL: Text =
    Text::new("Override local setup", "Sobrescribir configuración local");
pub const OVERRIDE_LOCAL_SUB: Text = Text::new(
    "Ignore local dotfiles and repo instruction files when launching providers.",
    "Ignora dotfiles locales y archivos de instrucciones del repo al iniciar proveedores.",
);
pub const OVERRIDDEN_PATHS: Text =
    Text::new("Overridden local files", "Archivos locales sobrescritos");
pub const OVERRIDE_ON: Text = Text::new("Override on", "Activo");
pub const OVERRIDE_OFF: Text = Text::new("Override off", "Inactivo");

pub const FLOATING_RUNNING: Text = Text::new("Running", "Corriendo");
pub const FLOATING_COMPLETED_ONE: Text = Text::new("Completed", "Completado");
pub const FLOATING_COMPLETED: Text = Text::new("Completed", "Completados");
pub const FLOATING_NEEDS_REVIEW: Text = Text::new("Needs review", "Por revisar");
pub const FLOATING_FAILED_ONE: Text = Text::new("Failed", "Fallido");
pub const FLOATING_FAILED: Text = Text::new("Failed", "Fallidos");
pub const FLOATING_STOPPED_ONE: Text = Text::new("Stopped", "Detenido");
pub const FLOATING_STOPPED: Text = Text::new("Stopped", "Detenidos");

pub const AGENT_STATUS_COMPLETED: Text = Text::new("Completed", "Completado");
pub const AGENT_STATUS_RUNNING: Text = Text::new("Running", "Corriendo");
pub const AGENT_STATUS_PLANNING: Text = Text::new("Planning", "Planeando");
pub const AGENT_STATUS_GATE: Text = Text::new("Needs review", "Por revisar");
pub const AGENT_STATUS_FAILED: Text = Text::new("Failed", "Falló");
pub const AGENT_STATUS_STOPPED: Text = Text::new("Stopped", "Detenido");

pub fn floating_completed_label(lang: Lang, count: usize) -> &'static str {
    if count == 1 {
        FLOATING_COMPLETED_ONE.get(lang)
    } else {
        FLOATING_COMPLETED.get(lang)
    }
}

pub fn floating_failed_label(lang: Lang, count: usize) -> &'static str {
    if count == 1 {
        FLOATING_FAILED_ONE.get(lang)
    } else {
        FLOATING_FAILED.get(lang)
    }
}

pub fn floating_stopped_label(lang: Lang, count: usize) -> &'static str {
    if count == 1 {
        FLOATING_STOPPED_ONE.get(lang)
    } else {
        FLOATING_STOPPED.get(lang)
    }
}

pub fn floating_agents_a11y(lang: Lang, label: &str, count: usize) -> String {
    match lang {
        En => format!("Deployed agents, {label} {count}"),
        Es => format!("Agentes desplegados, {label} {count}"),
    }
}

pub fn floating_agent_row_a11y(title: &str, status: &str, elapsed: &str) -> String {
    format!("{title}, {status}, {elapsed}")
}

pub fn watcher_counts(lang: Lang, passed: u64, filtered: u64) -> String {
    match lang {
        En => format!("{passed} passed · {filtered} filtered"),
        Es => format!("{passed} aprobados · {filtered} filtrados"),
    }
}

pub fn from_agent_label(lang: Lang, agent: &str) -> String {
    match lang {
        En => format!("Learned from {agent}"),
        Es => format!("Aprendido de {agent}"),
    }
}

pub fn category_label(lang: Lang, cat: mh_protocol::learning::Category) -> &'static str {
    use mh_protocol::learning::Category;
    match cat {
        Category::Lesson => CAT_LESSON.get(lang),
        Category::Decision => CAT_DECISION.get(lang),
        Category::AvoidedMistake => CAT_AVOIDED_MISTAKE.get(lang),
    }
}

pub fn watcher_source_label(source: mh_protocol::connectors::WatcherSource) -> &'static str {
    use mh_protocol::connectors::WatcherSource;
    match source {
        WatcherSource::Webhook => "Webhook",
        WatcherSource::Github => "GitHub",
        WatcherSource::Sentry => "Sentry",
        WatcherSource::Slack => "Slack",
    }
}

pub fn delete_bot_title(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("Delete {name}?"),
        Es => format!("¿Eliminar a {name}?"),
    }
}
