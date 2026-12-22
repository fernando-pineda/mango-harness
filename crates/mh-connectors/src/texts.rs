use mh_i18n::Lang::{self, En, Es};
use mh_i18n::Text;

pub const NO_SERVER: Text = Text::new("that server does not exist", "no existe ese servidor");
pub const NO_TOOL: Text = Text::new("that tool does not exist", "no existe esa herramienta");
pub const TOOL_BLOCKED: Text = Text::new(
    "that tool is blocked at the gateway and cannot be turned on",
    "esa herramienta está bloqueada en el gateway y no se puede activar",
);
pub const NO_TARGET: Text = Text::new(
    "add the server's remote URL or its command",
    "agrega la URL remota o el comando del servidor",
);
pub const BAD_URL: Text = Text::new("the remote URL is not valid", "la URL remota no es válida");
pub const OPEN_QUOTES: Text = Text::new(
    "the command has an open quote",
    "el comando tiene comillas sin cerrar",
);
pub const BAD_CALLBACK: Text = Text::new(
    "the return URL is not valid",
    "la URL de retorno no es válida",
);
pub const LOGIN_EXPIRED: Text = Text::new(
    "the login expired; connect again",
    "el inicio de sesión venció; vuelve a conectar",
);
pub const LOGIN_DENIED: Text = Text::new(
    "access was not authorized; connect again",
    "no se autorizó el acceso; vuelve a conectar",
);
pub const LOGIN_REJECTED: Text = Text::new(
    "the server rejected the login; connect again",
    "el servidor rechazó el inicio de sesión; vuelve a conectar",
);
pub const NO_COMMAND: Text = Text::new(
    "the server's command is not installed on the daemon's computer",
    "el comando del servidor no está instalado en la computadora del daemon",
);
pub const TIMED_OUT: Text = Text::new(
    "the server did not answer in time",
    "el servidor no respondió a tiempo",
);
pub const UNREACHABLE: Text = Text::new(
    "could not connect to the server; check the daemon's log",
    "no se pudo conectar con el servidor; revisa el registro del daemon",
);
pub const NOT_SAVED: Text = Text::new(
    "the change could not be saved",
    "no se pudo guardar el cambio",
);
pub const NOT_READ: Text = Text::new(
    "the saved servers could not be read; check the daemon's log",
    "no se pudieron leer los servidores guardados; revisa el registro del daemon",
);
pub const GATEWAY_MISSING: Text = Text::new(
    "the gateway could not be started; check the daemon's log",
    "no se pudo iniciar el gateway; revisa el registro del daemon",
);
pub const GATEWAY_FOLDER: Text = Text::new(
    "the gateway's folder could not be prepared",
    "no se pudo preparar la carpeta del gateway",
);
pub const GATEWAY_EXITED: Text = Text::new(
    "the gateway stopped while starting; check mcpjungle.log",
    "el gateway se cerró al iniciar; revisa mcpjungle.log",
);
pub const GATEWAY_SILENT: Text = Text::new("the gateway did not answer", "el gateway no respondió");
pub const GATEWAY_LOST: Text = Text::new(
    "the gateway's own credential was lost; its database is being rebuilt",
    "se perdió la credencial del gateway; se está recreando su base de datos",
);
pub const GATEWAY_REFUSED: Text = Text::new(
    "the gateway could not apply the change",
    "el gateway no pudo aplicar el cambio",
);
pub const INTERNAL: Text = Text::new("internal error", "error interno");
pub const NEEDS_CLIENT: Text = Text::new(
    "the server needs its own OAuth client; add it to credentials.json",
    "el servidor pide un cliente OAuth propio; agrégalo en credentials.json",
);
pub const BAD_CREDENTIALS: Text = Text::new(
    "credentials.json could not be read; check the daemon's log",
    "no se pudo leer credentials.json; revisa el registro del daemon",
);

pub fn connected(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("{name} is connected. You can close this tab."),
        Es => format!("{name} está conectado. Ya puedes cerrar esta pestaña."),
    }
}
