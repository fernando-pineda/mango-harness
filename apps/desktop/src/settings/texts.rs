use mh_i18n::Lang::{self, En, Es};
use mh_i18n::Text;
use mh_protocol::connectors::Credential;

pub const SETTINGS: Text = Text::new("Settings", "Settings");
pub const CLOSE: Text = Text::new("Close Settings", "Cerrar Settings");
pub const OFFLINE: Text = Text::new(
    "No connection to the daemon.",
    "Sin conexión con el daemon.",
);
pub const SAVE: Text = Text::new("Save changes", "Guardar cambios");
pub const SAVED: Text = Text::new("Changes saved", "Cambios guardados");
pub const ON: Text = Text::new("On", "Activa");
pub const OFF: Text = Text::new("Off", "Inactiva");
pub const NAME: Text = Text::new("Name", "Nombre");
pub const PLAIN_TEXT: Text = Text::new("Plain text", "Texto plano");
pub const RETRY: Text = Text::new("Try again", "Reintentar");

pub const GENERAL: Text = Text::new("General", "General");
pub const CHIEF: Text = Text::new("Main agent", "Agente principal");
pub const PROJECTS: Text = Text::new("Projects", "Proyectos");
pub const RULES: Text = Text::new("Rules and skill", "Reglas y skill");
pub const PROVIDERS: Text = Text::new("Providers", "Proveedores");
pub const CONNECTORS: Text = Text::new("Connectors", "Conectores");
pub const BREADCRUMB: Text = Text::new("Breadcrumb", "Ruta de navegación");
pub const BROWSER: Text = Text::new("Browser session", "Sesión browser");
pub const SHORTCUTS: Text = Text::new("Shortcuts", "Atajos");

pub const GENERAL_ABOUT: Text = Text::new(
    "Appearance, updates and sync for Mango Harness.",
    "Apariencia, actualización y sincronización de Mango Harness.",
);
pub const THEME: Text = Text::new("Theme", "Tema");
pub const THEME_ABOUT: Text = Text::new(
    "Switch between dark and light.",
    "Cambia entre oscuro y claro.",
);
pub const DARK: Text = Text::new("Dark", "Oscuro");
pub const LIGHT: Text = Text::new("Light", "Claro");
pub const UPDATES: Text = Text::new("Auto-update", "Auto-update");
pub const UPDATES_ABOUT: Text = Text::new(
    "Updates the client and the daemon together · no notifications · no version mismatch",
    "Actualiza cliente y daemon juntos · sin notificaciones · sin mismatch",
);
pub const ALWAYS_ON: Text = Text::new("Always on", "Siempre activo");
pub const SYNC: Text = Text::new("Sync", "Sincronización");
pub const SYNC_ABOUT: Text = Text::new(
    "The VPS, the Mac and other devices always see the same state",
    "VPS, Mac y otros dispositivos ven siempre el mismo estado",
);
pub const ONE_WORKSPACE: Text = Text::new("Continuous workspace", "Workspace continuo");
pub const LANGUAGE: Text = Text::new("Language", "Idioma");
pub const LANGUAGE_ABOUT: Text = Text::new("Interface language.", "Idioma de la interfaz.");

pub const PHONE: Text = Text::new("Connect phone", "Conectar móvil");
pub const PHONE_ABOUT: Text = Text::new(
    "Scan the code with the app on your phone",
    "Escanea el código desde la app en tu teléfono",
);
pub const SHOW_CODE: Text = Text::new("Show code", "Mostrar código");
pub const MAKING_CODE: Text = Text::new("Creating the code...", "Generando el código...");
pub const NO_CODE: Text = Text::new(
    "The code could not be created",
    "No se pudo crear el código",
);
pub const QR: Text = Text::new(
    "QR code to connect the phone",
    "Código QR para conectar el teléfono",
);
pub const COPY_LINK: Text = Text::new("Copy link", "Copiar enlace");
pub const LINK_COPIED: Text = Text::new("Link copied", "Enlace copiado");
pub const REVOKE: Text = Text::new("Revoke", "Revocar");

pub fn revoke(lang: Lang, device: &str) -> String {
    match lang {
        En => format!("Revoke {device}"),
        Es => format!("Revocar {device}"),
    }
}

pub fn paired(lang: Lang, ago: &str) -> String {
    match lang {
        En => format!("Paired {ago}"),
        Es => format!("Vinculado {ago}"),
    }
}

pub const CHIEF_ABOUT: Text = Text::new(
    "The Chief reads your messages, routes tasks and answers in the chat.",
    "El Chief recibe tus mensajes, enruta tareas y responde en el chat.",
);
pub const AVATAR: Text = Text::new("Chief avatar picker", "Selector de avatar del Chief");
pub const AVATAR_SHAPE: Text = Text::new("Avatar shape", "Silueta del avatar");
pub const AVATAR_COLOR: Text = Text::new("Avatar color", "Color del avatar");
pub const DEFAULT_PROVIDER: Text = Text::new("Default provider", "Proveedor por defecto");
pub const INSTRUCTIONS: Text = Text::new("Global instructions", "Instrucciones globales");
pub const INSTRUCTIONS_ABOUT: Text = Text::new(
    "Plain text · applies to every conversation and agent.",
    "Texto plano · se aplica a todas las conversaciones y agentes.",
);
pub const LEARNING: Text = Text::new("Self-learning", "Autoaprendizaje");
pub const LEARNING_TOGGLE: Text = Text::new(
    "Self-learning in the background",
    "Autoaprendizaje en segundo plano",
);
pub const LEARNING_PROVIDER: Text =
    Text::new("Self-learning provider", "Proveedor de autoaprendizaje");
pub const LEARNING_MODEL: Text = Text::new("Self-learning model", "Modelo de autoaprendizaje");
pub const LEARNING_ABOUT: Text = Text::new(
    "Reviews mistakes after each task and improves memories and wiki in the background.",
    "Revisa errores al terminar cada tarea y enriquece memorias y wiki sin bloquear el chat.",
);
pub const PROVIDER: Text = Text::new("Provider", "Proveedor");
pub const MODEL: Text = Text::new("Model", "Modelo");

pub fn model_of(lang: Lang, provider: &str) -> String {
    match lang {
        En => format!("Model of {provider}"),
        Es => format!("Modelo de {provider}"),
    }
}

pub fn uses_model(lang: Lang, model: &str) -> String {
    match (lang, model) {
        (En, "") => "It uses the provider's default model. Change it in Providers.".into(),
        (En, _) => format!("It uses the model {model}. Change it in Providers."),
        (Es, "") => "Usa el modelo por defecto del proveedor. Se cambia en Proveedores.".into(),
        (Es, _) => format!("Usa el modelo {model}. Se cambia en Proveedores."),
    }
}

pub fn expression(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("{name} expression"),
        Es => format!("Expresión {name}"),
    }
}

pub fn shape(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("{name} shape"),
        Es => format!("Silueta {name}"),
    }
}

pub fn color(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("{name} color"),
        Es => format!("Color {name}"),
    }
}

pub const PROJECT_TEMPLATE: Text = Text::new(
    "\
# New project

- Describe the PR, testing and communication conventions here.
- Slack: drafts only.",
    "\
# Nuevo proyecto

- Describe aquí las convenciones de PR, pruebas y comunicación.
- Slack: solo borradores.",
);
pub const PROJECTS_ABOUT: Text = Text::new(
    "Registered folders and plain-text instructions for each team.",
    "Carpetas registradas e instrucciones en texto plano para cada equipo.",
);
pub const ADD_PROJECT: Text = Text::new("+ Add project", "+ Añadir proyecto");
pub const NEW_PROJECT: Text = Text::new("New project", "Nuevo proyecto");
pub const FOLDER_ABOUT: Text = Text::new(
    "The folder must exist on the computer where the daemon runs.",
    "La carpeta debe existir en la computadora donde corre el daemon.",
);
pub const REMOVE_PROJECT: Text = Text::new("Remove project", "Quitar proyecto");
pub const REMOVES_PROJECT: Text = Text::new(
    "Its instructions are deleted here. The folder on disk is not touched.",
    "Aquí se borran sus instrucciones. La carpeta en disco no se toca.",
);
pub const AGENTS_STAY: Text = Text::new(
    "Its agents stay in the panel and can finish, without these instructions.",
    "Sus agentes siguen en el panel y pueden terminar, ya sin estas instrucciones.",
);
pub const EDIT_PROJECT: Text = Text::new("Edit project", "Editar proyecto");
pub const PROJECT_LIST: Text = Text::new("Registered projects", "Proyectos registrados");
pub const FOLDERS: Text = Text::new("Registered folders", "Carpetas registradas");
pub const PATH: Text = Text::new("Path", "Ruta");
pub const PROJECT_INSTRUCTIONS: Text =
    Text::new("Project instructions", "Instrucciones del proyecto");
pub const PROJECT_INSTRUCTIONS_ABOUT: Text = Text::new(
    "Plain text · applies to every agent of the project.",
    "Texto plano · se aplica a todos los agentes del proyecto.",
);
pub const PROJECT_SAVE_ABOUT: Text = Text::new(
    "Saved in the daemon, not in the folder.",
    "Se guarda en el daemon, no en la carpeta.",
);
pub const SAVE_INSTRUCTIONS: Text = Text::new("Save instructions", "Guardar instrucciones");
pub const INSTRUCTIONS_SAVED: Text = Text::new("Instructions saved", "Instrucciones guardadas");

pub fn removes(lang: Lang, project: &str) -> String {
    match lang {
        En => format!("Remove {project}?"),
        Es => format!("¿Quitar {project}?"),
    }
}

pub fn folders(lang: Lang, count: usize) -> String {
    match (lang, count) {
        (En, 1) => "1 folder".into(),
        (En, _) => format!("{count} folders"),
        (Es, 1) => "1 carpeta".into(),
        (Es, _) => format!("{count} carpetas"),
    }
}

pub const RULES_ABOUT: Text = Text::new(
    "Work rules and the main skill that go with the Chief.",
    "Reglas de trabajo y skill principal que acompañan al Chief.",
);
pub const WORK_RULES: Text = Text::new("Work rules", "Reglas de trabajo");
pub const WORK_RULES_ABOUT: Text = Text::new(
    "The Chief gets them as base context in every conversation.",
    "Se aplican como contexto base del Chief en todas las conversaciones.",
);
pub const SKILL: Text = Text::new("Main skill", "Skill principal");
pub const SKILL_TOGGLE: Text = Text::new("Main skill", "Skill principal activa");
pub const SKILL_PATH: Text = Text::new("Skill path", "Ruta de la skill");
pub const COMPACTION: Text = Text::new("Auto-compaction", "Auto-compactación");
pub const COMPACTION_ABOUT: Text = Text::new(
    "Compacts the context when it reaches the threshold. Same behavior as Mango ADE.",
    "Compacta el contexto automáticamente cuando llega al umbral. Heredado de Mango ADE.",
);
pub const COMPACTION_THRESHOLD: Text =
    Text::new("Auto-compaction threshold", "Umbral de auto-compactación");
pub const CONTEXT_THRESHOLD: Text = Text::new("Context threshold", "Umbral de contexto");
pub const CONTEXT_ABOUT: Text = Text::new(
    "The only context the Chief gets under the hood; the daemon only relays and stores sessions.",
    "Único contexto que recibe Chief por debajo; el daemon solo comunica y persiste sesiones.",
);

pub fn skill_note(lang: Lang, state: &str) -> String {
    match lang {
        En => {
            format!("{state} · context and skill path only; it does not change provider harnesses.")
        }
        Es => format!(
            "{state} · solo contexto y ruta de la skill; no modifica harnesses de proveedores."
        ),
    }
}

pub const PROVIDERS_ABOUT: Text = Text::new(
    "Usage in the current window and model of each provider.",
    "Consumo en la ventana actual y modelo de cada proveedor.",
);
pub const MODELS_ABOUT: Text = Text::new(
    "The Chief and the agents use this model. An agent that is already working keeps the one it started with.",
    "El Chief y los agentes usan este modelo. Un agente que ya trabaja sigue con el modelo con el que empezó.",
);
pub const OWN_MODEL: Text = Text::new("Provider's default", "El del proveedor");
pub const NO_USAGE: Text = Text::new("No usage data", "Sin datos de consumo");
pub const NO_DATA: Text = Text::new("No data", "Sin datos");

pub const BROWSER_ABOUT: Text = Text::new(
    "One session for every agent.",
    "Una sola sesión para todos los agentes.",
);
pub const SHARED_SESSION: Text = Text::new("Shared session", "Sesión compartida");
pub const SHARED_SESSION_ABOUT: Text = Text::new(
    "Cookies and logins are kept across agents.",
    "Cookies y sesiones persistentes entre agentes.",
);
pub const SITES: Text = Text::new("Sites with a session", "Sitios con sesión");
pub const CONTROL: Text = Text::new("Control", "Control");
pub const CONTROL_ABOUT: Text = Text::new(
    "Take control from any browser window.",
    "Toma el control desde cualquier ventana de browser.",
);
pub const TAKE_CONTROL: Text = Text::new("Take control", "Take control");

pub fn sites(lang: Lang, count: usize) -> String {
    match (lang, count) {
        (En, 1) => "1 site".into(),
        (En, _) => format!("{count} sites"),
        (Es, 1) => "1 sitio".into(),
        (Es, _) => format!("{count} sitios"),
    }
}

pub fn site_names(lang: Lang, names: &[&str]) -> String {
    match (lang, names) {
        (En, []) => "No agent has a site open.".into(),
        (Es, []) => "Ningún agente tiene un sitio abierto.".into(),
        (_, [one]) => format!("{one}."),
        (En, [one, two]) => format!("{one} and {two}."),
        (Es, [one, two]) => format!("{one} y {two}."),
        (En, [one, two, rest @ ..]) => format!("{one}, {two} and {} more.", rest.len()),
        (Es, [one, two, rest @ ..]) => format!("{one}, {two} y {} más.", rest.len()),
    }
}

pub const SHORTCUTS_ABOUT: Text = Text::new(
    "The gestures you use most in Mango Harness.",
    "Los gestos que más usas en Mango Harness.",
);

pub fn shortcut(id: &str) -> Option<Text> {
    Some(match id {
        "project_picker" => Text::new(
            "Open the project picker in the composer",
            "Abrir el selector de proyecto en el composer",
        ),
        "send" => Text::new(
            "Send the message or insert the active project",
            "Enviar mensaje o insertar el proyecto activo",
        ),
        "close" => Text::new(
            "Close menus, drawers, the browser or Settings",
            "Cerrar menús, drawers, browser o Settings",
        ),
        "record_audio" => Text::new(
            "Record and send a voice message",
            "Grabar y enviar un mensaje de audio",
        ),
        _ => return None,
    })
}

pub const CONNECTORS_ABOUT: Text = Text::new(
    "MCPJungle · one global endpoint shared by every agent",
    "MCPJungle · un solo endpoint global compartido por todos los agentes",
);
pub const COPY_ENDPOINT: Text = Text::new("Copy endpoint", "Copiar endpoint");
pub const COPY_GATEWAY: Text =
    Text::new("Copy the MCPJungle endpoint", "Copiar endpoint MCPJungle");
pub const ENDPOINT_COPIED: Text = Text::new("Endpoint copied", "Endpoint copiado");
pub const SEARCH: Text = Text::new(
    "Search servers or tools...",
    "Buscar servidor o herramienta...",
);
pub const FILTER: Text = Text::new("Filter servers", "Filtrar servidores");
pub const FILTER_ACTIVE: Text = Text::new("Active", "Activos");
pub const FILTER_ALL: Text = Text::new("All", "Todos");
pub const NO_MATCH: Text = Text::new("No servers match", "Sin servidores que coincidan");
pub const NO_MATCH_ABOUT: Text = Text::new(
    "Try another name or change the filter.",
    "Prueba con otro nombre o cambia el filtro.",
);
pub const NEW_SERVER: Text = Text::new("+ Add server", "+ Agregar servidor");
pub const ADD_SERVER: Text = Text::new("Add server", "Agregar servidor");
pub const ADD: Text = Text::new("Add", "Agregar");
pub const CANCEL: Text = Text::new("Cancel", "Cancelar");
pub const SERVER_NAME: Text = Text::new("Server name", "Nombre del servidor");
pub const OPTIONAL_NAME: Text = Text::new("Name (optional)", "Nombre (opcional)");
pub const TARGET: Text = Text::new("Remote URL or stdio command", "URL remota o comando stdio");
pub const ACTIVE: Text = Text::new("Active", "Activo");
pub const MANAGE: Text = Text::new("Manage", "Gestionar");
pub const CONNECT: Text = Text::new("Connect", "Conectar");
pub const CONNECTING: Text = Text::new("Connecting", "Conectando");
pub const AUTHORIZE: Text = Text::new("Authorize", "Autorizar");
pub const AUTHORIZE_ABOUT: Text = Text::new(
    "Authorize access in your browser",
    "Autoriza el acceso en tu navegador",
);
pub const NO_BROWSER: Text = Text::new(
    "The browser could not be opened",
    "No se pudo abrir el navegador",
);
pub const TOOLS: Text = Text::new("Tools", "Herramientas");
pub const GLOBAL: Text = Text::new("Global", "Global");
pub const EXPOSED: Text = Text::new("Exposed to every agent", "Expuesto a todos los agentes");
pub const EXPOSED_ABOUT: Text = Text::new(
    "MCPJungle exposes the allowed tools of this server to every agent in the workspace.",
    "MCPJungle expone las herramientas permitidas de este servidor a todos los agentes del workspace.",
);
pub const BLOCKED: Text = Text::new("Blocked at the gateway", "Bloqueada en gateway");
pub const NEEDS: Text = Text::new(
    "This server needs these details to connect.",
    "Este servidor necesita estos datos para conectar.",
);
pub const REFUSED: Text = Text::new(
    "The server refused the saved details. Enter them again, or leave them empty to remove them.",
    "El servidor rechazó los datos guardados. Escríbelos otra vez o déjalos vacíos para borrarlos.",
);
pub const NEEDS_SHORT: Text = Text::new("Needs details to connect", "Necesita datos para conectar");
pub const REFUSED_SHORT: Text =
    Text::new("Refused the saved details", "Rechazó los datos guardados");
pub const USE_TOKEN: Text = Text::new("Use a token", "Usar un token");
pub const USE_CLIENT: Text = Text::new("Use a client ID", "Usar un ID de cliente");
pub const SCOPES_HINT: Text = Text::new("Separated by spaces", "Separados por espacios");
pub const CREDENTIALS: Text = Text::new("+ Credentials (optional)", "+ Credenciales (opcional)");
pub const OPTIONAL_DETAILS: Text = Text::new(
    "Optional. A URL can use a client, a token, scopes or headers. A command uses variables.",
    "Opcional. Una URL puede usar cliente, token, scopes o encabezados. Un comando usa variables.",
);
pub const ADD_VARIABLE: Text = Text::new("+ Variable", "+ Variable");
pub const ADD_HEADER: Text = Text::new("+ Header", "+ Encabezado");
pub const VARIABLE_NAME: Text = Text::new("Variable name", "Nombre de la variable");
pub const HEADER_NAME: Text = Text::new("Header name", "Nombre del encabezado");
pub const VALUE: Text = Text::new("Value", "Valor");
pub const CUSTOM_NAME: Text = Text::new("Custom MCP", "Custom MCP");
pub const CUSTOM_ENDPOINT: Text = Text::new("Remote URL or stdio", "URL remota o stdio");
pub const CUSTOM_ABOUT: Text = Text::new("Connect any server", "Conectar cualquier servidor");

pub const CHANGE_DETAILS: Text = Text::new("Change details", "Cambiar datos");
pub const CHANGES: Text = Text::new(
    "Only what you type changes. The rest stays as you saved it.",
    "Solo cambia lo que escribas. Lo demás se queda como lo guardaste.",
);
pub const DISCONNECT: Text = Text::new("Disconnect", "Desconectar");
pub const LEAVES: Text = Text::new(
    "It leaves the list and its saved details are deleted.",
    "Se quita de la lista y se borran sus datos guardados.",
);
pub const STAYS: Text = Text::new(
    "Its saved session is deleted. It stays in the list.",
    "Se borra su sesión guardada. Sigue en la lista.",
);
pub const STAYS_WITH_DETAILS: Text = Text::new(
    "Its saved session is deleted. It stays in the list, with the details you entered.",
    "Se borra su sesión guardada. Sigue en la lista, con los datos que escribiste.",
);

pub fn options_of(lang: Lang, server: &str) -> String {
    match lang {
        En => format!("Options for {server}"),
        Es => format!("Opciones de {server}"),
    }
}

pub fn disconnects(lang: Lang, server: &str) -> String {
    match lang {
        En => format!("Disconnect {server}?"),
        Es => format!("¿Desconectar {server}?"),
    }
}

pub fn details_of(lang: Lang, server: &str) -> String {
    match lang {
        En => format!("Details for {server}"),
        Es => format!("Datos de {server}"),
    }
}

pub fn credential(lang: Lang, credential: &Credential) -> String {
    let fixed = match credential {
        Credential::ClientId => Text::new("Client ID", "ID de cliente"),
        Credential::ClientSecret => {
            Text::new("Client secret (optional)", "Secreto de cliente (opcional)")
        }
        Credential::Token => Text::new("Token", "Token"),
        Credential::Scopes => Text::new("Scopes", "Scopes"),
        Credential::Variable(name) => return format!("Variable {name}"),
        Credential::Header(name) => {
            return match lang {
                En => format!("Header {name}"),
                Es => format!("Encabezado {name}"),
            };
        }
    };
    fixed.get(lang).into()
}

pub fn manage(lang: Lang, server: &str) -> String {
    match lang {
        En => format!("Manage {server}"),
        Es => format!("Gestionar {server}"),
    }
}

pub fn connect(lang: Lang, server: &str) -> String {
    match lang {
        En => format!("Connect {server}"),
        Es => format!("Conectar {server}"),
    }
}

pub fn authorize(lang: Lang, server: &str) -> String {
    match lang {
        En => format!("Authorize {server}"),
        Es => format!("Autorizar {server}"),
    }
}

pub fn allow(lang: Lang, tool: &str) -> String {
    match lang {
        En => format!("Allow {tool}"),
        Es => format!("Permitir {tool}"),
    }
}

pub fn connecting(lang: Lang, server: Option<&str>) -> String {
    match lang {
        En => format!("Connecting {}", server.unwrap_or("server")),
        Es => format!("Conectando {}", server.unwrap_or("servidor")),
    }
}

pub fn servers(lang: Lang, count: usize) -> String {
    match (lang, count) {
        (En, 1) => "1 server".into(),
        (En, _) => format!("{count} servers"),
        (Es, 1) => "1 servidor".into(),
        (Es, _) => format!("{count} servidores"),
    }
}

pub fn tools(lang: Lang, count: usize) -> String {
    match (lang, count) {
        (En, 1) => "1 tool".into(),
        (En, _) => format!("{count} tools"),
        (Es, 1) => "1 herramienta".into(),
        (Es, _) => format!("{count} herramientas"),
    }
}

pub fn policy(lang: Lang, allowed: usize, blocked: usize) -> String {
    let plural = |count| if count == 1 { "" } else { "s" };
    match lang {
        En => format!("{allowed} allowed · {blocked} blocked"),
        Es => format!(
            "{allowed} permitida{} · {blocked} bloqueada{}",
            plural(allowed),
            plural(blocked)
        ),
    }
}

pub const LOGIN_DONE: Text = Text::new("Go back to Mango Harness", "Vuelve a Mango Harness");
pub const LOGIN_DONE_ABOUT: Text =
    Text::new("You can close this tab.", "Ya puedes cerrar esta pestaña.");
pub const LOGIN_INVALID: Text = Text::new("This link is not valid", "Este enlace no es válido");
pub const LOGIN_INVALID_ABOUT: Text = Text::new(
    "Go back to Mango Harness and press Authorize again.",
    "Vuelve a Mango Harness y pulsa Autorizar otra vez.",
);

pub fn port_busy(lang: Lang, port: u16) -> String {
    match lang {
        En => format!("Port {port} is in use on this computer"),
        Es => format!("El puerto {port} está ocupado en esta computadora"),
    }
}

pub fn port_unusable(lang: Lang, port: u16) -> String {
    match lang {
        En => format!("Port {port} on this computer could not be used"),
        Es => format!("No se pudo usar el puerto {port} de esta computadora"),
    }
}

pub const NEEDS_NAME: Text = Text::new("Enter a name", "Escribe un nombre");
pub const NEEDS_SKILL_PATH: Text = Text::new("Enter the skill path", "Escribe la ruta de la skill");
pub const NEEDS_FULL_PATH: Text = Text::new(
    "The path must start with / or ~/",
    "La ruta debe empezar con / o ~/",
);
