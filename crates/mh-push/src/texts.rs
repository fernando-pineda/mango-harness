use mh_i18n::Text;

pub const NEEDS_YOU: Text = Text::new("needs you", "te necesita");
pub const AGENT_FALLBACK: Text = Text::new("Agent", "Agente");
pub const NEEDS_APPROVAL: Text = Text::new("needs your approval", "pide tu aprobación");
pub const FAILED: Text = Text::new("Could not reply", "No pudo responder");
pub const NOT_PAIRED: Text =
    Text::new("that phone is not paired", "ese teléfono no está vinculado");
pub const BAD_TOKEN: Text = Text::new(
    "the notification token is not valid",
    "el token de notificaciones no es válido",
);
pub const NOT_SAVED: Text = Text::new(
    "the daemon could not save which phones to notify, check the disk space",
    "el daemon no pudo guardar a qué teléfonos avisar, revisa el espacio en disco",
);
