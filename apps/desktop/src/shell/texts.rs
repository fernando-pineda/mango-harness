use mh_i18n::Lang::{self, En, Es};
use mh_i18n::Text;
use mh_protocol::chat::{ActivityKind, ChiefActivity};
use mh_protocol::learning::Category;

use crate::keep_awake::{KeepAwakeIssue, KeepAwakeStatus};

pub const CONNECTING: Text =
    Text::new("Connecting to the daemon...", "Conectando con el daemon...");
pub const NO_DAEMON: Text = Text::new("No connection to the daemon", "Sin conexión con el daemon");
pub const OFFLINE: Text = Text::new(
    "Offline. Your messages will be sent when you reconnect.",
    "Sin conexión. Lo que envíes saldrá al reconectar.",
);
pub const CANCEL: Text = Text::new("Cancel", "Cancelar");
pub const CLOSE: Text = Text::new("Close", "Cerrar");
pub const SAVE: Text = Text::new("Save", "Guardar");

pub const KEEP_AWAKE: Text = Text::new("Keep awake", "Mantener despierto");
const AWAKE: Text = Text::new("on", "activo");
const NOT_AWAKE: Text = Text::new("off", "apagado");
const NOT_AUTHORIZED: Text = Text::new("authorization cancelled", "autorización cancelada");
pub const CLOSE_WINDOW: Text = Text::new("Close window", "Cerrar ventana");
pub const MINIMIZE_WINDOW: Text = Text::new("Minimize window", "Minimizar ventana");
pub const MAXIMIZE_WINDOW: Text = Text::new("Maximize window", "Maximizar ventana");
pub const USAGE: Text = Text::new("Usage", "Uso");
pub const JOURNEYS: Text = Text::new("Journeys", "Journeys");
pub const SETTINGS: Text = Text::new("Settings", "Configuración");
pub const CURRENT_WINDOW: Text =
    Text::new("Providers · current window", "Proveedores · ventana actual");
pub const PROVIDER_USAGE: Text = Text::new("Provider usage", "Uso de proveedores");

pub const CONVERSATION: Text = Text::new("Conversation", "Conversación");
pub const WAITING: Text = Text::new("Waiting", "En espera");
pub const VOICE: Text = Text::new("Voice message", "Nota de voz");
pub const MESSAGE_ACTIONS: Text = Text::new("Message actions", "Acciones del mensaje");
pub const COPY: Text = Text::new("Copy", "Copiar");
pub const COPIED: Text = Text::new("Copied", "Copiado");
pub const EDIT: Text = Text::new("Edit", "Editar");
pub const EDIT_MESSAGE: Text = Text::new("Edit message", "Editar mensaje");
pub const REPLY: Text = Text::new("Reply", "Responder");
pub const REGENERATE: Text = Text::new("Regenerate", "Regenerar");
pub const MORE: Text = Text::new("More actions", "Más acciones");
pub const COPY_QUOTE: Text = Text::new("Copy as quote", "Copiar como cita");
pub const REUSE: Text = Text::new("Use in the composer", "Usar en el composer");
pub const ROUTED: Text = Text::new("Routed", "Enrutado");
pub const WELCOME: Text = Text::new("What are we building today?", "¿Qué construimos hoy?");
pub const WELCOME_ABOUT: Text = Text::new(
    "Talk to Mango Harness or assign a task to any of your projects. The team appears on the right without interrupting the conversation.",
    "Habla con Mango Harness o asigna una tarea a cualquiera de tus proyectos. El equipo aparece a la derecha sin interrumpir la conversación.",
);
pub const FIRST_STEP: Text = Text::new(
    "The first step is to add the folder of a project. Then talk to Mango Harness here, or type # to give it a task.",
    "El primer paso es añadir la carpeta de un proyecto. Después habla aquí con Mango Harness, o escribe # para darle una tarea.",
);
pub const ADD_PROJECT: Text = Text::new("Add a project", "Añadir un proyecto");
pub const NO_PROJECTS: Text = Text::new("No projects yet", "Aún no hay proyectos");
pub const ASSIGNS: Text = Text::new(
    "assigns directly to a folder",
    "asigna directo a una carpeta",
);

pub const PLACEHOLDER: Text = Text::new(
    "Talk to Mango Harness or type # to assign a task...",
    "Habla con Mango Harness o escribe # para asignar una tarea...",
);
pub const MESSAGE: Text = Text::new("Message to Mango Harness", "Mensaje para Mango Harness");
pub const ATTACH_FILES: Text = Text::new("Attach files", "Adjuntar archivos");
pub const ATTACHMENTS_UPLOADING: Text = Text::new(
    "Wait for the attached files to finish uploading",
    "Espera a que terminen de subir los archivos adjuntos",
);
pub const ATTACHMENT_EMPTY: Text = Text::new("That file is empty", "Ese archivo está vacío");
pub const ATTACHMENT_TOO_LARGE: Text = Text::new(
    "Files larger than 256 MB cannot be attached",
    "No se pueden adjuntar archivos mayores a 256 MB",
);
pub const OPEN_ATTACHMENT: Text = Text::new("Open", "Abrir");
pub const ATTACHMENT_FALLBACK: Text = Text::new("Attachment", "Archivo adjunto");
pub const PLAY_MEDIA: Text = Text::new("Play", "Reproducir");
pub const PAUSE_MEDIA: Text = Text::new("Pause", "Pausar");
pub const REPLAY_MEDIA: Text = Text::new("Replay", "Volver a reproducir");
pub const SEEK_MEDIA: Text = Text::new("Seek", "Buscar posición");
pub const MUTE_MEDIA: Text = Text::new("Mute", "Silenciar");
pub const UNMUTE_MEDIA: Text = Text::new("Unmute", "Activar sonido");
pub const NO_AUDIO_TRACK: Text = Text::new("No audio", "Sin audio");
pub const EXPAND_MEDIA: Text = Text::new("Open viewer", "Abrir visor");
pub const LOADING_VIDEO: Text = Text::new("Loading video...", "Cargando video...");
pub const LOADING_AUDIO: Text = Text::new("Loading audio...", "Cargando audio...");
pub const VIDEO_LOAD_FAILED: Text =
    Text::new("Could not play video", "No se pudo reproducir el video");
pub const AUDIO_LOAD_FAILED: Text =
    Text::new("Could not play audio", "No se pudo reproducir el audio");
pub const RETRY_MEDIA: Text = Text::new("Retry", "Reintentar");
pub const OPEN_EXTERNALLY: Text = Text::new("Open externally", "Abrir externamente");
pub const VIDEO_OFFLINE_ERROR: Text = Text::new(
    "Connect to the daemon to play this video.",
    "Conéctate al daemon para reproducir este video.",
);
pub const AUDIO_OFFLINE_ERROR: Text = Text::new(
    "Connect to the daemon to play this audio.",
    "Conéctate al daemon para reproducir este audio.",
);
pub const VIDEO_UNAVAILABLE_ERROR: Text = Text::new(
    "This video file is not available locally.",
    "Este archivo de video no está disponible localmente.",
);
pub const AUDIO_UNAVAILABLE_ERROR: Text = Text::new(
    "This audio file is not available locally.",
    "Este archivo de audio no está disponible localmente.",
);
pub const MEDIA_AUTH_ERROR: Text = Text::new(
    "Authentication required to play this media.",
    "Se requiere autenticación para reproducir este archivo multimedia.",
);
pub const MEDIA_RANGE_ERROR: Text = Text::new(
    "Could not read the requested media range.",
    "No se pudo leer el rango solicitado del archivo multimedia.",
);
pub const MEDIA_CHANGED_ERROR: Text = Text::new(
    "The media file changed while playing. Retry to reload it.",
    "El archivo multimedia cambió durante la reproducción. Reintenta para recargarlo.",
);
pub const MEDIA_SERVER_ERROR: Text = Text::new(
    "The daemon could not stream this media right now.",
    "El daemon no pudo transmitir este archivo multimedia en este momento.",
);
pub const MEDIA_EMPTY_ERROR: Text = Text::new(
    "This media file is empty.",
    "Este archivo multimedia está vacío.",
);
pub const MEDIA_NOT_FOUND_ERROR: Text = Text::new("File not found.", "Archivo no encontrado.");
pub const MEDIA_PERMISSION_ERROR: Text = Text::new(
    "Permission denied for this file.",
    "Permiso denegado para este archivo.",
);
pub const MEDIA_OUTSIDE_ALLOWED_ERROR: Text = Text::new(
    "This path is outside allowed project folders.",
    "Esta ruta está fuera de las carpetas de proyecto permitidas.",
);
pub const MEDIA_INVALID_PATH_ERROR: Text =
    Text::new("Invalid file path.", "Ruta de archivo no válida.");
pub const MEDIA_STREAM_NETWORK_ERROR: Text = Text::new(
    "Could not reach the daemon to stream this media.",
    "No se pudo conectar con el daemon para transmitir este archivo multimedia.",
);
pub const PDF_BADGE: Text = Text::new("PDF", "PDF");
pub const AUDIO_BADGE: Text = Text::new("Audio", "Audio");
pub const VIDEO_BADGE: Text = Text::new("Video", "Video");
pub const PREVIOUS_PAGE: Text = Text::new("Previous page", "Página anterior");
pub const NEXT_PAGE: Text = Text::new("Next page", "Página siguiente");
pub const ZOOM_IN: Text = Text::new("Zoom in", "Acercar");
pub const ZOOM_OUT: Text = Text::new("Zoom out", "Alejar");
pub const ZOOM_RESET: Text = Text::new("Reset zoom", "Restablecer zoom");
pub const FIT_ZOOM: Text = Text::new("Fit", "Ajustar");
pub const MEDIA_UNAVAILABLE: Text = Text::new("Preview unavailable", "Vista previa no disponible");
pub const MEDIA_TOO_LARGE: Text = Text::new(
    "This media file exceeds the preview size limit.",
    "Este archivo multimedia supera el límite de vista previa.",
);
pub const MEDIA_UNSUPPORTED: Text = Text::new(
    "Unsupported media format.",
    "Formato multimedia no soportado.",
);

pub fn pdf_page_label(lang: Lang, page: usize, total: Option<usize>) -> String {
    match (lang, total) {
        (En, Some(total)) => format!("Page {page} of {total}"),
        (En, None) => format!("Page {page}"),
        (Es, Some(total)) => format!("Página {page} de {total}"),
        (Es, None) => format!("Página {page}"),
    }
}

pub fn pdf_pages_short(lang: Lang, count: usize) -> String {
    match (lang, count) {
        (En, 1) => "1 page".into(),
        (En, n) => format!("{n} pages"),
        (Es, 1) => "1 página".into(),
        (Es, n) => format!("{n} páginas"),
    }
}
pub const PROVIDER_AND_EFFORT: Text = Text::new("Provider and effort", "Proveedor y esfuerzo");
pub const PROVIDER: Text = Text::new("Provider", "Proveedor");
pub const MODEL: Text = Text::new("Models", "Modelos");
pub const OWN_MODEL: Text = Text::new("Provider's default", "El del proveedor");
pub const SEARCH_MODELS: Text = Text::new("Search models...", "Buscar modelos...");
pub const CLEAR_SEARCH: Text = Text::new("Clear search", "Limpiar búsqueda");
pub const NO_MATCHING_MODELS: Text = Text::new("No matching models", "Sin modelos que coincidan");
pub const SEND_MESSAGE: Text = Text::new("Send message", "Enviar mensaje");
pub const STOP: Text = Text::new("Stop", "Detener");
pub const SEND_AUDIO: Text = Text::new("Send voice message", "Enviar audio");
pub const REPLYING_TO_CHIEF: Text =
    Text::new("Replying to Mango Harness", "Respondiendo a Mango Harness");
pub const REPLYING_TO_YOU: Text = Text::new("Replying to yourself", "Respondiendo a ti");
pub const REPLYING: Text = Text::new("Replying to a message", "Respondiendo a un mensaje");
pub const CANCEL_REPLY: Text = Text::new("Cancel reply", "Cancelar respuesta");

pub fn replying_to(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("Replying to {name}"),
        Es => format!("Respondiendo a {name}"),
    }
}

pub const ASSIGN_PROJECT: Text = Text::new("Assign to a project", "Asignar proyecto");
pub const SEARCH_PROJECT: Text = Text::new("Search projects...", "Buscar proyecto...");
pub const FOLDERS: Text = Text::new("Folders", "Carpetas");
pub const MENTION_AGENT: Text = Text::new("Mention an agent", "Mencionar un agente");
pub const SEARCH_AGENT: Text = Text::new("Search agents...", "Buscar agente...");
pub const AGENTS: Text = Text::new("Agents", "Agentes");
pub const NO_AGENTS_TO_MENTION: Text =
    Text::new("No agents available yet", "Aún no hay agentes disponibles");
pub const PROVIDER_COMMANDS: Text = Text::new("Provider commands", "Comandos del proveedor");
pub const SEARCH_COMMANDS: Text = Text::new("Search commands...", "Buscar comandos...");
pub const COMMANDS: Text = Text::new("Commands", "Comandos");
pub const NO_COMMANDS: Text = Text::new("No commands available", "Sin comandos disponibles");
pub const NO_MATCHES: Text = Text::new("No matches", "Sin coincidencias");

pub const RECORDING: Text = Text::new("Recording", "Grabando audio");
pub const SENT_AS_AUDIO: Text =
    Text::new("Will be sent as a voice message", "Se enviará como audio");
pub const NO_MICROPHONE: Text = Text::new(
    "The microphone could not be opened",
    "No se pudo abrir el micrófono",
);
pub const MICROPHONE_LOST: Text = Text::new(
    "The microphone was disconnected. You can send what was recorded.",
    "Se desconectó el micrófono. Puedes enviar lo grabado.",
);
pub const RECORDING_FULL: Text = Text::new(
    "The voice message reached 5 minutes. You can send it now.",
    "La nota llegó a 5 minutos. Ya puedes enviarla.",
);
pub const NO_AUDIO: Text = Text::new("Nothing was recorded", "No se grabó audio");

pub const LEARNING: Text = Text::new("Learning", "Aprendiendo");
pub const LEARNING_ABOUT: Text = Text::new("See what it is learning", "Ver qué está aprendiendo");
pub const CLOSE_LEARNING: Text = Text::new("Close learning", "Cerrar aprendizajes");
pub const MEMORIES: Text = Text::new("Memories", "Memorias");
pub const WIKI: Text = Text::new("Wiki", "Wiki");
pub const MEMORIES_AND_WIKI: Text = Text::new("Memories & wiki", "Memorias y wiki");
pub const OPEN_ALL_MEMORIES: Text = Text::new("Open all", "Ver todo");
pub const NOTHING_LEARNED: Text = Text::new("Nothing learned yet.", "Sin aprendizajes todavía.");
pub const REVIEWING: Text = Text::new("in review", "en revisión");
pub const LOAD_OLDER_MESSAGES: Text =
    Text::new("Load older messages", "Cargar mensajes anteriores");
pub const LOADING_OLDER_MESSAGES: Text = Text::new(
    "Loading older messages...",
    "Cargando mensajes anteriores...",
);
pub const HISTORY_LOAD_FAILED: Text = Text::new(
    "Could not load older messages.",
    "No se pudieron cargar los mensajes anteriores.",
);

const TODAY: Text = Text::new("Today", "Hoy");
const YESTERDAY: Text = Text::new("Yesterday", "Ayer");
const MONTHS: [Text; 12] = [
    Text::new("Jan", "ene"),
    Text::new("Feb", "feb"),
    Text::new("Mar", "mar"),
    Text::new("Apr", "abr"),
    Text::new("May", "may"),
    Text::new("Jun", "jun"),
    Text::new("Jul", "jul"),
    Text::new("Aug", "ago"),
    Text::new("Sep", "sep"),
    Text::new("Oct", "oct"),
    Text::new("Nov", "nov"),
    Text::new("Dec", "dic"),
];

pub fn date(lang: Lang, days_ago: i64, day: u32, month: u32) -> String {
    let month = MONTHS[month as usize - 1].get(lang);
    match (days_ago, lang) {
        (0, _) => TODAY.get(lang).into(),
        (1, _) => YESTERDAY.get(lang).into(),
        (_, En) => format!("{month} {day}"),
        (_, Es) => format!("{day} {month}"),
    }
}

pub fn unreadable_config(lang: Lang, error: &str) -> String {
    match lang {
        En => format!("The configuration could not be read: {error}"),
        Es => format!("No se pudo leer la configuración: {error}"),
    }
}

pub fn local_daemon_failed(lang: Lang, error: &str) -> String {
    match lang {
        En => format!("The local daemon could not start: {error}"),
        Es => format!("No se pudo iniciar el daemon local: {error}"),
    }
}

pub fn failed(lang: Lang, error: &str) -> String {
    match lang {
        En => format!("The action could not be completed: {error}"),
        Es => format!("No se pudo completar: {error}"),
    }
}

pub fn remove_attachment(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("Remove {name}"),
        Es => format!("Quitar {name}"),
    }
}

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let value = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if value < MB {
        format!("{:.1} KB", value / KB)
    } else if value < GB {
        format!("{:.1} MB", value / MB)
    } else {
        format!("{:.1} GB", value / GB)
    }
}

pub fn unreadable_draft(lang: Lang, error: &str) -> String {
    match lang {
        En => format!("The draft could not be read: {error}"),
        Es => format!("No se pudo leer el borrador: {error}"),
    }
}

pub fn unsaved_draft(lang: Lang, error: &str) -> String {
    match lang {
        En => format!("The draft could not be saved: {error}"),
        Es => format!("No se pudo guardar el borrador: {error}"),
    }
}

pub fn working(lang: Lang, name: &str, activity: Option<&ChiefActivity>) -> String {
    let Some(activity) = activity else {
        return match lang {
            En => format!("{name} is working"),
            Es => format!("{name} está trabajando"),
        };
    };
    let target = activity
        .target
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    match (lang, activity.kind, target) {
        (En, ActivityKind::Thinking, _) => format!("{name} is thinking"),
        (Es, ActivityKind::Thinking, _) => format!("{name} está pensando"),
        (En, ActivityKind::Reading, Some(t)) => format!("{name} is reading {t}"),
        (Es, ActivityKind::Reading, Some(t)) => format!("{name} está leyendo {t}"),
        (En, ActivityKind::Reading, None) => format!("{name} is reading files"),
        (Es, ActivityKind::Reading, None) => format!("{name} está leyendo archivos"),
        (En, ActivityKind::Editing, Some(t)) => format!("{name} is editing {t}"),
        (Es, ActivityKind::Editing, Some(t)) => format!("{name} está editando {t}"),
        (En, ActivityKind::Editing, None) => format!("{name} is editing files"),
        (Es, ActivityKind::Editing, None) => format!("{name} está editando archivos"),
        (En, ActivityKind::Searching, Some(t)) => format!("{name} is searching for {t}"),
        (Es, ActivityKind::Searching, Some(t)) => format!("{name} está buscando {t}"),
        (En, ActivityKind::Searching, None) => format!("{name} is searching files"),
        (Es, ActivityKind::Searching, None) => format!("{name} está buscando archivos"),
        (En, ActivityKind::Running, Some(t)) => format!("{name} is running {t}"),
        (Es, ActivityKind::Running, Some(t)) => format!("{name} está ejecutando {t}"),
        (En, ActivityKind::Running, None) => format!("{name} is running a command"),
        (Es, ActivityKind::Running, None) => format!("{name} está ejecutando un comando"),
        (En, ActivityKind::Browsing, Some(t)) => format!("{name} is checking {t}"),
        (Es, ActivityKind::Browsing, Some(t)) => format!("{name} está consultando {t}"),
        (En, ActivityKind::Browsing, None) => format!("{name} is browsing the web"),
        (Es, ActivityKind::Browsing, None) => format!("{name} está consultando la web"),
        (En, ActivityKind::Delegating, Some(t)) => format!("{name} is delegating to {t}"),
        (Es, ActivityKind::Delegating, Some(t)) => format!("{name} está delegando en {t}"),
        (En, ActivityKind::Delegating, None) => format!("{name} is delegating a task"),
        (Es, ActivityKind::Delegating, None) => format!("{name} está delegando una tarea"),
        (En, ActivityKind::Replying, _) => format!("{name} is replying"),
        (Es, ActivityKind::Replying, _) => format!("{name} está respondiendo"),
    }
}

pub fn your_message(lang: Lang, content: &str) -> String {
    match lang {
        En => format!("Message from you: {content}"),
        Es => format!("Mensaje de ti: {content}"),
    }
}

pub fn message_from(lang: Lang, author: &str, content: &str) -> String {
    match lang {
        En => format!("Message from {author}: {content}"),
        Es => format!("Mensaje de {author}: {content}"),
    }
}

pub fn waiting_message(lang: Lang, content: &str) -> String {
    match lang {
        En => format!("Message from you, waiting: {content}"),
        Es => format!("Mensaje de ti, en espera: {content}"),
    }
}

pub fn open_agent(lang: Lang, name: &str, folder: &str) -> String {
    match lang {
        En => format!("Open {name}, {folder}"),
        Es => format!("Abrir {name}, {folder}"),
    }
}

pub fn usage_of(lang: Lang, title: &str) -> String {
    match lang {
        En => format!("Provider usage: {title}"),
        Es => format!("Uso de {title}"),
    }
}

pub fn keep_awake(lang: Lang, status: &KeepAwakeStatus) -> String {
    let state = match &status.issue {
        Some(KeepAwakeIssue::Cancelled) => NOT_AUTHORIZED.get(lang),
        Some(KeepAwakeIssue::Failed { message }) => message,
        None if status.active => AWAKE.get(lang),
        None => NOT_AWAKE.get(lang),
    };
    format!("{} ({state})", KEEP_AWAKE.get(lang))
}

fn count(lang: Lang, tasks: usize) -> String {
    match (lang, tasks) {
        (_, 0) => String::new(),
        (En, 1) => " · 1 task".into(),
        (En, _) => format!(" · {tasks} tasks"),
        (Es, 1) => " · 1 tarea".into(),
        (Es, _) => format!(" · {tasks} tareas"),
    }
}

pub fn learning(lang: Lang, tasks: usize) -> String {
    format!("{}{}", LEARNING.get(lang), count(lang, tasks))
}

pub fn open_learning(lang: Lang, tasks: usize) -> String {
    let tasks = count(lang, tasks);
    match lang {
        En => format!("Learning in the background{tasks} · open memories and wiki"),
        Es => format!("Aprendiendo en segundo plano{tasks} · abrir memorias y wiki"),
    }
}

pub fn bot_learning(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("{name} is learning"),
        Es => format!("{name} está aprendiendo"),
    }
}

pub fn open_bot_learning(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("{name} is learning in the background · open memories and wiki"),
        Es => format!("{name} está aprendiendo en segundo plano · abrir memorias y wiki"),
    }
}

pub fn category(category: Category) -> Text {
    match category {
        Category::Decision => Text::new("Decision", "Decisión"),
        Category::AvoidedMistake => Text::new("Avoided mistake", "Error evitado"),
        Category::Lesson => Text::new("Lesson", "Lección"),
    }
}

pub const BACK_TO_CHIEF: Text = Text::new("Back to Chief", "Volver al Chief");
pub const EMPTY_GROUP_CHAT: Text = Text::new(
    "Start the group conversation. The Group Chief answers and coordinates the team.",
    "Inicia la conversación grupal. El Group Chief responde y coordina al equipo.",
);
pub const DELETE_GROUP: Text = Text::new("Delete group", "Eliminar grupo");
pub const EDIT_GROUP: Text = Text::new("Edit group", "Editar grupo");
pub const CHIEF_DEFAULT_NAME: Text = Text::new("Chief", "Chief");
pub const GROUP_CHIEF: Text = Text::new("Group Chief", "Group Chief");
pub const NO_GROUP_CHIEF: Text = Text::new("No Group Chief", "Sin Group Chief");
pub const NO_GROUP_CHIEF_HINT: Text = Text::new(
    "Choose a Group Chief in Edit group so messages reach the team.",
    "Elige un Group Chief en Editar grupo para que los mensajes lleguen al equipo.",
);

pub fn group_chief_line(lang: Lang, chief: Option<&str>) -> String {
    match chief {
        Some(name) => format!("{} · {name}", GROUP_CHIEF.get(lang)),
        None => NO_GROUP_CHIEF.get(lang).to_owned(),
    }
}

pub fn message_group_placeholder(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("Message {name}..."),
        Es => format!("Escribe a {name}..."),
    }
}

pub fn group_members_count(lang: Lang, count: usize) -> String {
    match (lang, count) {
        (En, 1) => "1 agent".into(),
        (En, _) => format!("{count} agents"),
        (Es, 1) => "1 agente".into(),
        (Es, _) => format!("{count} agentes"),
    }
}

pub fn localize_window_label(lang: Lang, source: &str) -> String {
    if lang == En {
        return source.to_owned();
    }
    source
        .replace("5-hour", "5 horas")
        .replace("Weekly", "Semanal")
        .replace("Monthly", "Mensual")
}

pub const FILE_VIEWER: Text = Text::new("File viewer", "Visualizador de archivo");
pub const COPY_PATH: Text = Text::new("Copy path", "Copiar ruta");
pub const PATH_COPIED: Text = Text::new("Path copied", "Ruta copiada");
pub const LOADING_FILE: Text = Text::new("Loading file...", "Cargando archivo...");
pub const BINARY_FILE_TITLE: Text = Text::new("Binary file", "Archivo binario");
pub const BINARY_FILE_BODY: Text = Text::new(
    "This file is binary and cannot be displayed as text.",
    "Este archivo es binario y no se puede mostrar como texto.",
);
pub const EMPTY_FILE: Text = Text::new("This file is empty.", "Este archivo está vacío.");
pub const FILE_NOT_FOUND: Text = Text::new("File not found.", "Archivo no encontrado.");
pub const FILE_OUTSIDE_ALLOWED: Text = Text::new(
    "Access denied: this path is outside allowed folders.",
    "Acceso denegado: la ruta está fuera de las carpetas permitidas.",
);
pub const FILE_PERMISSION_DENIED: Text = Text::new(
    "Permission denied while reading this file.",
    "Permiso denegado al leer este archivo.",
);
pub const FILE_IS_DIRECTORY: Text = Text::new(
    "This path points to a folder, not a file.",
    "Esta ruta apunta a una carpeta, no a un archivo.",
);
pub const FILE_INVALID_PATH: Text = Text::new("Invalid file path.", "Ruta de archivo no válida.");
pub const FILE_READ_ONLY: Text = Text::new("Read-only", "Solo lectura");
pub const FILE_PLAIN_TEXT: Text = Text::new("Plain text", "Texto plano");
pub const FILE_ENCODING: Text = Text::new("UTF-8", "UTF-8");

pub fn file_truncated(lang: Lang, shown: u64, total: u64) -> String {
    let shown = format_size(shown);
    let total = format_size(total);
    match lang {
        En => format!("Large file: showing the first {shown} of {total}."),
        Es => format!("Archivo grande: mostrando los primeros {shown} de {total}."),
    }
}

pub fn file_lines_count(lang: Lang, count: usize) -> String {
    match (lang, count) {
        (En, 1) => "1 line".into(),
        (En, _) => format!("{count} lines"),
        (Es, 1) => "1 línea".into(),
        (Es, _) => format!("{count} líneas"),
    }
}

pub fn file_unreadable(lang: Lang, detail: &str) -> String {
    match lang {
        En => format!("Could not read file: {detail}"),
        Es => format!("No se pudo leer el archivo: {detail}"),
    }
}

pub const DEMO_COMMAND_TOKEN: Text = Text::new(
    "/compact keep only the key decisions",
    "/compact conserva solo las decisiones clave",
);

pub const DEMO_FILE_LINKS_MSG: Text = Text::new(
    "Updated [file_link.rs](file:///home/fernando/Documents/personal/mango-harness/apps/desktop/src/ui/file_link.rs#L44-L60) and [markdown.rs](file:///home/fernando/Documents/personal/mango-harness/apps/desktop/src/ui/markdown.rs) to parse local links.\n\n- Inline range: [file_link.rs#L44-L60](file:///home/fernando/Documents/personal/mango-harness/apps/desktop/src/ui/file_link.rs#L44-L60)\n- Bare path fallback: file:///home/fernando/Documents/personal/mango-harness/apps/desktop/src/ui/syntax.rs#L12\n- Literal in code span stays untouched: `[tree.rs](file:///home/fernando/tree.rs)`",
    "Actualicé [file_link.rs](file:///home/fernando/Documents/personal/mango-harness/apps/desktop/src/ui/file_link.rs#L44-L60) y [markdown.rs](file:///home/fernando/Documents/personal/mango-harness/apps/desktop/src/ui/markdown.rs) para renderizar links locales.\n\n- Rango en línea: [file_link.rs#L44-L60](file:///home/fernando/Documents/personal/mango-harness/apps/desktop/src/ui/file_link.rs#L44-L60)\n- Enlace sin etiqueta: file:///home/fernando/Documents/personal/mango-harness/apps/desktop/src/ui/syntax.rs#L12\n- Código literal intacto: `[tree.rs](file:///home/fernando/tree.rs)`",
);

pub const DEMO_INLINE_MEDIA_MSG: Text = Text::new(
    "Here are the creative previews and review assets:\n\n![](file:///home/demo/mockups/contact-sheet-all-8-creatives.png) ![](file:///home/demo/specs/launch-brief.pdf)\n\nWalkthrough clip: [checkout-walkthrough.mp4](file:///home/demo/recordings/checkout-walkthrough.mp4)\n\nAudio note: file:///home/demo/notes/stakeholder-feedback.mp3",
    "Aquí tienes las vistas previas y archivos de revisión:\n\n![](file:///home/demo/mockups/contact-sheet-all-8-creatives.png) ![](file:///home/demo/specs/launch-brief.pdf)\n\nVideo del flujo: [checkout-walkthrough.mp4](file:///home/demo/recordings/checkout-walkthrough.mp4)\n\nNota de audio: file:///home/demo/notes/stakeholder-feedback.mp3",
);

pub const WATCHERS: Text = Text::new("Watchers", "Watchers");
pub const CLOSE_WATCHERS: Text = Text::new("Close watchers", "Cerrar watchers");
pub const NO_WATCHERS_RUNNING: Text =
    Text::new("No watchers running", "Ningún watcher en ejecución");
pub const WATCHER_TRIAGING: Text = Text::new("Triaging", "Evaluando");
pub const WATCHER_DISMISSED: Text = Text::new("Dismissed", "Descartado");
pub const WATCHER_ESCALATED: Text = Text::new("Escalated", "Escalado");

pub fn open_watchers(lang: Lang, running: usize) -> String {
    match (lang, running) {
        (En, 0) => "Watchers, none running".into(),
        (En, 1) => "Watchers, 1 running".into(),
        (En, _) => format!("Watchers, {running} running"),
        (Es, 0) => "Watchers, ninguno en ejecución".into(),
        (Es, 1) => "Watchers, 1 en ejecución".into(),
        (Es, _) => format!("Watchers, {running} en ejecución"),
    }
}

pub fn watcher_status_line(lang: Lang, state_word: &str, detail: &str) -> String {
    if detail.is_empty() {
        state_word.to_owned()
    } else {
        match lang {
            En | Es => format!("{state_word} · {detail}"),
        }
    }
}

pub const DEMO_CHIEF_SUB_TARGET: Text = Text::new("security review", "revisión de seguridad");
pub const DEMO_CHIEF_SUB_1_NAME: Text = Text::new("RLS Audit", "Auditoría RLS");
pub const DEMO_CHIEF_SUB_1_TASK: Text =
    Text::new("Inspect tenant policies", "Revisar políticas por tenant");
pub const DEMO_CHIEF_SUB_2_NAME: Text = Text::new("Contract checks", "Pruebas contrato");
pub const DEMO_CHIEF_SUB_2_TASK: Text = Text::new("Validate Swift schema", "Validar esquema Swift");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_follow_the_order_of_each_language() {
        let both = |days_ago| Lang::ALL.map(|lang| date(lang, days_ago, 30, 11));
        assert_eq!(both(0), ["Today", "Hoy"]);
        assert_eq!(both(1), ["Yesterday", "Ayer"]);
        assert_eq!(both(27), ["Nov 30", "30 nov"]);
    }

    #[test]
    fn one_task_is_singular() {
        let both = |tasks| Lang::ALL.map(|lang| learning(lang, tasks));
        assert_eq!(both(0), ["Learning", "Aprendiendo"]);
        assert_eq!(both(1), ["Learning · 1 task", "Aprendiendo · 1 tarea"]);
        assert_eq!(both(2), ["Learning · 2 tasks", "Aprendiendo · 2 tareas"]);
    }
}
