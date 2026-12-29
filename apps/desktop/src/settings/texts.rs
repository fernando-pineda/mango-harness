use mh_i18n::Lang::{self, En, Es};
use mh_i18n::Text;
use mh_protocol::connectors::Credential;

pub const SETTINGS: Text = Text::new("Settings", "Configuración");
pub const CLOSE: Text = Text::new("Close Settings", "Cerrar Configuración");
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
pub const AGENTS: Text = Text::new("Agents", "Agentes");
pub const PROJECTS: Text = Text::new("Projects", "Proyectos");
pub const RULES: Text = Text::new("Rules and skill", "Reglas y skill");
pub const PROVIDERS: Text = Text::new("Providers", "Proveedores");
pub const CONNECTORS: Text = Text::new("Connectors", "Conectores");
pub const MACHINES: Text = Text::new("Machines", "Máquinas");
pub const BREADCRUMB: Text = Text::new("Breadcrumb", "Ruta de navegación");

pub const BROWSE: Text = Text::new("Browse", "Explorar");
pub const CHOOSE_FOLDER: Text = Text::new("Choose folder", "Elegir carpeta");
pub const SEARCH_FOLDERS: Text = Text::new("Search folders...", "Buscar carpetas...");
pub const PARENT_FOLDER: Text = Text::new("Parent folder", "Carpeta superior");
pub const USE_THIS_FOLDER: Text = Text::new("Use this folder", "Usar esta carpeta");
pub const NO_FOLDERS: Text = Text::new("No subfolders here", "No hay subcarpetas aquí");
pub const LOADING: Text = Text::new("Loading...", "Cargando...");

pub const MACHINES_ABOUT: Text = Text::new(
    "Where the daemon is running and which clients are connected right now.",
    "Dónde corre el daemon y qué clientes están conectados ahora mismo.",
);
pub const REFRESH: Text = Text::new("Refresh", "Actualizar");
pub const DAEMON_HOST: Text = Text::new("Daemon host", "Servidor del daemon");
pub const CONNECTED_CLIENTS: Text = Text::new("Connected clients", "Clientes conectados");
pub const PAIRED_DEVICES: Text = Text::new("Paired devices", "Dispositivos vinculados");
pub const NO_CLIENTS: Text = Text::new(
    "No active client sessions reported.",
    "No hay sesiones de clientes conectadas.",
);
pub const CLIENT_ACTIVE: Text = Text::new("Active", "Activo");
pub const CLIENT_CONNECTED: Text = Text::new("Connected", "Conectado");
pub const DAEMON_RUNNING: Text = Text::new("Running", "En ejecución");
pub const DAEMON_OFFLINE: Text = Text::new("Offline", "Sin conexión");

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
pub const DEFAULT_EFFORT: Text = Text::new("Default effort", "Esfuerzo por defecto");
pub const DEFAULT_MODEL: Text = Text::new("Model", "Modelo");
pub const CUSTOM_COLOR: Text = Text::new("Custom color", "Color personalizado");
pub const HEX_COLOR: Text = Text::new("Hex color", "Color hex");
pub const INSTRUCTIONS: Text = Text::new("Global instructions", "Instrucciones globales");
pub const INSTRUCTIONS_ABOUT: Text = Text::new(
    "Plain text · applies to every conversation and agent.",
    "Texto plano · se aplica a todas las conversaciones y agentes.",
);
pub const LEARNING: Text = Text::new("Self-learning", "Autoaprendizaje");
pub const LEARNING_TOGGLE: Text = Text::new(
    "Self-learning for all bots",
    "Autoaprendizaje para todos los bots",
);
pub const LEARNING_PROVIDER: Text =
    Text::new("Self-learning provider", "Proveedor de autoaprendizaje");
pub const LEARNING_MODEL: Text = Text::new("Self-learning model", "Modelo de autoaprendizaje");
pub const LEARNING_ABOUT: Text = Text::new(
    "Applies globally to all bots. Reviews finished tasks and updates memories and wiki in the background.",
    "Se aplica globalmente a todos los bots. Revisa tareas terminadas y actualiza memorias y wiki en segundo plano.",
);
pub const PROVIDER: Text = Text::new("Provider", "Proveedor");
pub const MODEL: Text = Text::new("Model", "Modelo");
pub const PROVIDER_AND_EFFORT: Text =
    Text::new("Provider, model and effort", "Proveedor, modelo y esfuerzo");
pub const SEARCH_MODELS: Text = Text::new("Search models...", "Buscar modelos...");
pub const CLEAR_SEARCH: Text = Text::new("Clear search", "Limpiar búsqueda");
pub const NO_MATCHING_MODELS: Text =
    Text::new("No matching models", "No hay modelos que coincidan");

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
    "The AI programs installed on the daemon machine that run the Chief and deployed agents.",
    "Los programas de IA instalados en la máquina del daemon con los que corren el Chief y los agentes.",
);
pub const PROVIDERS_HOW: Text = Text::new(
    "Mango Harness detects installed providers and reads their quota automatically. Choose which provider, model and effort to use from the main chat or in Main agent.",
    "Mango Harness detecta los proveedores instalados y lee su consumo automáticamente. El proveedor, modelo y esfuerzo se eligen desde el chat principal o en Agente principal.",
);
pub const AVAILABLE: Text = Text::new("Ready", "Disponible");
pub const UNAVAILABLE: Text = Text::new("Not installed", "No instalado");
pub const OWN_MODEL: Text = Text::new("Provider's default", "El del proveedor");
pub const NO_USAGE: Text = Text::new("No usage data", "Sin datos de consumo");
pub const NO_DATA: Text = Text::new("No data", "Sin datos");

pub const CONNECTORS_ABOUT: Text = Text::new(
    "Mango · one global endpoint shared by every agent",
    "Mango · un solo endpoint global compartido por todos los agentes",
);
pub const COPY_ENDPOINT: Text = Text::new("Copy endpoint", "Copiar endpoint");
pub const COPY_GATEWAY: Text = Text::new("Copy the Mango endpoint", "Copiar endpoint de Mango");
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
    "Mango exposes the allowed tools of this server to every agent in the workspace.",
    "Mango expone las herramientas permitidas de este servidor a todos los agentes del workspace.",
);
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

pub fn policy(lang: Lang, allowed: usize, disabled: usize) -> String {
    let plural = |count| if count == 1 { "" } else { "s" };
    match lang {
        En => format!("{allowed} allowed · {disabled} disabled"),
        Es => format!(
            "{allowed} permitida{} · {disabled} desactivada{}",
            plural(allowed),
            plural(disabled)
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

pub const AGENTS_ABOUT: Text = Text::new(
    "Saved agents you can reuse by name in any chat.",
    "Agentes guardados que puedes reutilizar por nombre en cualquier chat.",
);
pub const SAVED_AGENTS: Text = Text::new("SAVED AGENTS", "AGENTES GUARDADOS");
pub const ADD_AGENT: Text = Text::new("+ Add agent", "+ Añadir agente");
pub const NEW_AGENT: Text = Text::new("Add agent", "Nuevo agente");
pub const EDIT_AGENT: Text = Text::new("Edit agent", "Editar agente");
pub const AGENT_FORM_ABOUT: Text = Text::new(
    "The agent keeps these instructions every time you dispatch it by name.",
    "El agente conserva estas instrucciones cada vez que lo despachas por nombre.",
);
pub const NO_SAVED_AGENTS: Text = Text::new("No saved agents yet", "Aún no hay agentes guardados");
pub const NO_SAVED_AGENTS_ABOUT: Text = Text::new(
    "Create reusable agents with their own provider, model, avatar and instructions.",
    "Crea agentes reutilizables con su propio proveedor, modelo, avatar e instrucciones.",
);
pub const AGENT_INSTRUCTIONS: Text = Text::new("Instructions", "Instrucciones");
pub const AGENT_INSTRUCTIONS_ABOUT: Text = Text::new(
    "Plain text · the agent follows these instructions every time it is dispatched.",
    "Texto plano · el agente sigue estas instrucciones cada vez que se despacha.",
);
pub const SAVE_AGENT: Text = Text::new("Save agent", "Guardar agente");
pub const AGENT_SAVED: Text = Text::new("Agent saved", "Agente guardado");
pub const EFFORT: Text = Text::new("Effort", "Esfuerzo");
pub const EDIT: Text = Text::new("Edit", "Editar");
pub const DELETE: Text = Text::new("Delete", "Eliminar");
pub const DUPLICATE: Text = Text::new("Duplicate", "Duplicar");

pub fn agents_count(lang: Lang, count: usize) -> String {
    match (lang, count) {
        (En, 1) => "1 agent".into(),
        (En, _) => format!("{count} agents"),
        (Es, 1) => "1 agente".into(),
        (Es, _) => format!("{count} agentes"),
    }
}

pub const AGENT_NAME_EXAMPLE: Text = Text::new("Reviewer", "Revisor");
pub const DEMO_AGENT_NAME: Text = Text::new("Accountant", "Contador");
pub const DEMO_AGENT_INSTRUCTIONS: Text = Text::new(
    "Respond concisely with verified figures from project files.\nAlways inspect resumen-sat-2026-10-23.md, analisis-iva-2026-10-23.md, declaraciones/, cfdi/, pagos/, and documentos/ before answering.\nWhen asked to record an expense or draft a report, validate totals against the ledger and confirm the exact date range and currency.\nKeep explanations clear and avoid duplicating raw tables.",
    "Responde de forma concisa con cifras verificadas en los archivos del proyecto.\nRevisa resumen-sat-2026-10-23.md, analisis-iva-2026-10-23.md, declaraciones/, cfdi/, pagos/ y documentos/ antes de responder.\nAl registrar un gasto o borrador de reporte, valida los totales contra el libro y confirma el rango de fechas y la moneda.\nMantén las explicaciones claras sin duplicar tablas crudas.",
);
pub const NEEDS_NAME: Text = Text::new("Enter a name", "Escribe un nombre");
pub const NEEDS_SKILL_PATH: Text = Text::new("Enter the skill path", "Escribe la ruta de la skill");
pub const NEEDS_FULL_PATH: Text = Text::new(
    "The path must start with / or ~/",
    "La ruta debe empezar con / o ~/",
);

pub const ERROR: Text = Text::new("Error", "Error");
pub const CLIENT_DESKTOP: Text = Text::new("Desktop", "Escritorio");
pub const CLIENT_MOBILE: Text = Text::new("Mobile", "Móvil");
pub const CLIENT_CLI: Text = Text::new("CLI", "CLI");

pub fn provider_program(id: &str) -> &'static str {
    match id {
        "anthropic" => "Claude Code",
        "google" => "Antigravity CLI",
        "openai" => "Codex CLI",
        "opencode" | "fireworks" => "OpenCode CLI",
        "zcode" => "ZCode CLI",
        _ => "CLI",
    }
}

pub fn format_os(os: &str) -> &str {
    match os {
        "linux" => "Linux",
        "macos" => "macOS",
        "windows" => "Windows",
        other => other,
    }
}

pub fn localize_window_label(lang: Lang, raw: &str) -> String {
    if lang == Es {
        raw.replace("5-hour", "5 horas")
            .replace("Weekly", "Semanal")
            .replace("Monthly", "Mensual")
    } else {
        raw.to_owned()
    }
}

pub const CONNECTORS_SUBTITLE: Text = Text::new(
    "Global gateway shared by Chief and every deployed agent.",
    "Gateway global compartido por Chief y cada agente desplegado.",
);
pub const TAB_SERVERS: Text = Text::new("Servers", "Servidores");
pub const TAB_WATCHERS: Text = Text::new("Watchers", "Watchers");
pub const WATCHERS_ABOUT: Text = Text::new(
    "Group incoming events with debounce and run a lightweight triage session before notifying Chief.",
    "Agrupa eventos entrantes con debounce y corre una sesión ligera de triaje antes de avisar al Chief.",
);
pub const NEW_WATCHER: Text = Text::new("+ New watcher", "+ Nuevo watcher");
pub const WATCHER_EVENTS: Text = Text::new("Events to listen", "Eventos a escuchar");
pub const WATCHER_EVENTS_ALL_HINT: Text = Text::new(
    "Leave empty to listen to all events.",
    "Déjalo vacío para escuchar todos los eventos.",
);
pub const WATCHER_WEBHOOK_EVENTS_HINT: Text = Text::new(
    "Optional · e.g. deploy.failed, payment.error",
    "Opcional · ej. deploy.failed, payment.error",
);
pub const WATCHER_CHANNELS: Text = Text::new("Channels", "Canales");
pub const WATCHER_CHANNELS_HINT: Text = Text::new(
    "Optional · e.g. #general, #alerts",
    "Opcional · ej. #general, #alerts",
);
pub const WATCHER_CHANNELS_ABOUT: Text = Text::new(
    "Leave empty to monitor all accessible public and private channels, or enter channel names or IDs separated by commas. Includes your own messages; ignores bots.",
    "Déjalo vacío para monitorear todos los canales públicos y privados accesibles, o escribe nombres o IDs separados por comas. Incluye tus mensajes; ignora bots.",
);
pub const WATCHER_NEEDS_EVENT: Text = Text::new(
    "Select at least one event to listen to.",
    "Selecciona al menos un evento a escuchar.",
);
pub const WATCHER_EVENT_SLACK_DM: Text = Text::new("DMs", "Mensajes directos");
pub const WATCHER_EVENT_SLACK_MENTION: Text = Text::new("@mentions", "@menciones");
pub const WATCHER_EVENT_SLACK_CHANNELS: Text = Text::new("Channel messages", "Mensajes en canales");
pub const WATCHER_EVENT_GH_PR: Text = Text::new("Pull requests", "Pull requests");
pub const WATCHER_EVENT_GH_ISSUES: Text = Text::new("Issues", "Issues");
pub const WATCHER_EVENT_GH_CHECKS: Text = Text::new("CI checks", "Checks de CI");
pub const WATCHER_EVENT_GH_PUSH: Text = Text::new("Pushes", "Pushes");
pub const WATCHER_EVENT_GH_RELEASE: Text = Text::new("Releases", "Releases");
pub const WATCHER_EVENT_SENTRY_ERROR: Text = Text::new("Errors", "Errores");
pub const WATCHER_EVENT_SENTRY_ISSUE: Text = Text::new("Issues", "Issues");
pub const WATCHER_EVENT_SENTRY_METRIC: Text = Text::new("Metric alerts", "Alertas de métricas");
pub const WATCHER_EVENT_FILTER: Text = Text::new("Event filter", "Filtro de evento");
pub const WATCHER_DEBOUNCE: Text = Text::new("Debounce", "Debounce");
pub const WATCHER_POLL_INTERVAL: Text = Text::new("Poll interval", "Intervalo de sondeo");
pub const WATCHER_POLL_OFF: Text = Text::new("Manual", "Manual");
pub const WATCHER_CONNECTOR: Text = Text::new("Connector", "Conector");
pub const WATCHER_CONNECTOR_HINT: Text =
    Text::new("Connector id or MCP URL", "ID de conector o URL MCP");
pub const WATCHER_MODEL_EFFORT: Text =
    Text::new("Provider / Model / Effort", "Proveedor / Modelo / Esfuerzo");
pub const WATCHER_ROUTING: Text = Text::new("Routing rule", "Regla de enrutamiento");
pub const WATCHER_SOURCE: Text = Text::new("Source", "Origen");
pub const WATCHER_SECRET: Text = Text::new("Webhook secret", "Secreto del webhook");
pub const WATCHER_SECRET_HINT: Text = Text::new(
    "Optional · blank keeps current",
    "Opcional · vacío conserva actual",
);
pub const WATCHER_NAME_HINT: Text = Text::new("Production alerts", "Alertas de producción");
pub const WATCHER_FILTER_HINT: Text = Text::new(
    "level:fatal OR error.unhandled",
    "level:fatal OR error.unhandled",
);
pub const WATCHER_SAVE: Text = Text::new("Save watcher", "Guardar watcher");
pub const WATCHER_SAVED: Text = Text::new("Watcher saved", "Watcher guardado");
pub const WATCHER_EMPTY: Text = Text::new(
    "No watchers configured yet.",
    "Aún no hay watchers configurados.",
);
pub const WATCHER_ACTIVE: Text = Text::new("Active", "Activo");
pub const WATCHER_PAUSED: Text = Text::new("Paused", "Pausado");
pub const WATCHER_DEBOUNCING: Text = Text::new("Grouping events", "Agrupando eventos");
pub const WATCHER_EVALUATING: Text = Text::new("Evaluating", "Evaluando");
pub const WATCHER_DISMISSED: Text = Text::new("Dismissed", "Descartado");
pub const WATCHER_ESCALATED: Text = Text::new("Escalated", "Escalado");
pub const WATCHER_UPDATED_AGENT: Text = Text::new("Updated agent", "Agente actualizado");
pub const WATCHER_UPDATE_ACTIVE_AGENTS: Text =
    Text::new("Update running agents", "Actualizar agentes activos");
pub const WATCHER_UPDATE_ACTIVE_AGENTS_ABOUT: Text = Text::new(
    "Send matching follow-ups as live notes to running agents instead of starting a new one.",
    "Envía seguimientos relacionados como nota viva a agentes activos en vez de crear uno nuevo.",
);
pub const WATCHER_ERROR: Text = Text::new("Error", "Error");
pub const WATCHER_TARGET_PROJECT: Text = Text::new("Target #folder", "#folder destino");
pub const WATCHER_TARGET_HINT: Text = Text::new("Optional (e.g. shield)", "Opcional (ej. shield)");
pub const WATCHER_INSTRUCTIONS: Text = Text::new("Instructions", "Instrucciones");
pub const WATCHER_INSTRUCTIONS_ABOUT: Text = Text::new(
    "Watchers also follow your global rules and can use Mango's global MCP tools (e.g. save drafts when nothing needs delegation).",
    "Los watchers también siguen tus reglas globales y pueden usar las herramientas MCP globales de Mango (ej. dejar borradores si no hay nada que delegar).",
);
pub const WATCHER_SOURCE_WEBHOOK: Text = Text::new("Webhook", "Webhook");
pub const WATCHER_SOURCE_GITHUB: Text = Text::new("GitHub", "GitHub");
pub const WATCHER_SOURCE_SENTRY: Text = Text::new("Sentry", "Sentry");
pub const WATCHER_SOURCE_SLACK: Text = Text::new("Slack", "Slack");
pub const WATCHER_ROUTE_IF_ACTIONABLE: Text = Text::new(
    "Notify Chief only if actionable",
    "Avisar al Chief solo si es accionable",
);
pub const WATCHER_ROUTE_ALWAYS: Text = Text::new("Always notify Chief", "Avisar siempre al Chief");
pub const WATCHER_ROUTE_DISPATCH: Text = Text::new(
    "Dispatch to #folder project",
    "Despachar al proyecto #folder",
);
pub const WATCHER_ROUTE_BOT: Text = Text::new("Notify bot directly", "Avisar directo al bot");
pub const WATCHER_SECRET_SET: Text = Text::new("Secret configured", "Secreto configurado");

pub const PROVIDERS_TAB_INSTALLED: Text = Text::new("Installed", "Instalados");
pub const PROVIDER_REGISTRY: Text = Text::new("Provider Registry", "Registro de proveedores");
pub const PROVIDER_REGISTRY_ABOUT: Text = Text::new(
    "Install, launch and update providers from the remote catalog automatically.",
    "Instala, inicia y actualiza proveedores desde el catálogo remoto automáticamente.",
);
pub const REGISTRY_SYNC: Text = Text::new("Sync catalog", "Sincronizar catálogo");
pub const REGISTRY_SYNCED: Text = Text::new("Catalog sync requested", "Sincronización solicitada");
pub const REGISTRY_AUTO_UPDATE: Text = Text::new(
    "Auto-update providers",
    "Actualizar proveedores automáticamente",
);
pub const REGISTRY_AUTO_UPDATE_ABOUT: Text = Text::new(
    "Keep installed registry providers up to date automatically.",
    "Mantiene actualizados automáticamente los proveedores instalados del registro.",
);
pub const REGISTRY_SEARCH: Text = Text::new("Search providers...", "Buscar proveedores...");
pub const REGISTRY_EMPTY: Text = Text::new(
    "No registry providers match your search.",
    "Ningún proveedor del registro coincide con tu búsqueda.",
);
pub const REGISTRY_INSTALL: Text = Text::new("Install", "Instalar");
pub const REGISTRY_UPDATE: Text = Text::new("Update", "Actualizar");
pub const REGISTRY_INSTALLED: Text = Text::new("Installed", "Instalado");
pub const REGISTRY_INSTALLING: Text =
    Text::new("Installing provider...", "Instalando proveedor...");
pub const REGISTRY_UPDATING: Text = Text::new("Updating provider...", "Actualizando proveedor...");

pub const OVERRIDE_LOCAL_SETUP: Text =
    Text::new("Override local setup", "Sobrescribir configuración local");
pub const OVERRIDE_LOCAL_SETUP_ABOUT: Text = Text::new(
    "Mango Harness is the single source of truth: ignore local dotfiles, CLAUDE.md and AGENTS.md when launching providers.",
    "Mango Harness es la única fuente de verdad: ignora dotfiles locales, CLAUDE.md y AGENTS.md al iniciar proveedores.",
);

pub fn watcher_toggle(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("Toggle {name}"),
        Es => format!("Activar o pausar {name}"),
    }
}

pub fn watcher_grouped(lang: Lang, count: u64) -> String {
    match (lang, count) {
        (En, 1) => "1 event".into(),
        (En, _) => format!("{count} events"),
        (Es, 1) => "1 evento".into(),
        (Es, _) => format!("{count} eventos"),
    }
}

pub const DELETE_AGENT_TITLE: Text = Text::new("Delete agent?", "¿Eliminar agente?");
pub const DELETE_AGENT_CONFIRM: Text = Text::new("Delete agent", "Eliminar agente");
pub const DELETE_AGENT_PENDING: Text = Text::new("Deleting...", "Eliminando...");
pub const DEMO_AGENT_BUILDER_NAME: Text = Text::new("Builder", "Builder");
pub const DEMO_AGENT_BUILDER: Text = Text::new(
    "Implement code and ship verified changes in the assigned #folder.",
    "Implementa código y entrega cambios verificados en el #folder asignado.",
);
pub const DEMO_AGENT_CONTADOR_NAME: Text = Text::new("Contador", "Contador");
pub const DEMO_AGENT_CONTADOR: Text = Text::new(
    "Tax and accounting specialist for #fiscal.",
    "Especialista fiscal y contable para #fiscal.",
);

pub fn delete_agent_description(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("Are you sure you want to delete {name}? This action cannot be undone."),
        Es => format!("¿Seguro que quieres eliminar a {name}? Esta acción no se puede deshacer."),
    }
}

pub fn registry_description(lang: Lang, id: &str, fallback: &str) -> String {
    if lang == Es {
        match id {
            "claude" => return "Asistente de código Claude de Anthropic".into(),
            "codex" => return "Asistente de código de OpenAI".into(),
            "gemini" => return "CLI oficial de Google para Gemini".into(),
            "antigravity" => return "Agente de código con IA de Google".into(),
            "cursor" => return "Agente de código de Cursor".into(),
            "amp" => return "Agente de código Amp".into(),
            _ => {}
        }
    }
    fallback.to_owned()
}
