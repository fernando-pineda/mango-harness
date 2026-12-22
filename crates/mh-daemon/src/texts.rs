use mh_i18n::Text;

pub const NO_ADDRESS: Text = Text::new(
    "Your phone cannot reach this daemon. Add the tailnet address to `bind` or set `public_url` in daemon.toml.",
    "Tu teléfono no puede llegar a este daemon. Agrega la dirección del tailnet a `bind` o define `public_url` en daemon.toml.",
);
pub const PHONE_CANNOT_PAIR: Text = Text::new(
    "A paired phone cannot pair another one. Do it from the computer.",
    "Un teléfono vinculado no puede vincular otro. Hazlo desde la computadora.",
);
pub const UNKNOWN_REQUEST: Text = Text::new(
    "this daemon does not know that feature yet, it has to be updated",
    "este daemon todavía no conoce esa función, hay que actualizarlo",
);
pub const REVOKED: Text = Text::new(
    "this device is no longer paired",
    "este dispositivo ya no está vinculado",
);
pub const INTERNAL: Text = Text::new(
    "the daemon had an internal error, check its log",
    "el daemon tuvo un error interno, revisa su registro",
);
pub const NOT_SAVED: Text = Text::new(
    "the daemon could not save the change, check the disk space",
    "el daemon no pudo guardar el cambio, revisa el espacio en disco",
);
pub const CODE_EXPIRED: Text = Text::new(
    "The code expired or was already used. Create another one on the computer.",
    "El código venció o ya se usó. Genera otro en la computadora.",
);
pub const TOO_MANY_CODES: Text = Text::new(
    "Too many wrong codes. Wait a minute.",
    "Demasiados códigos equivocados. Espera un minuto.",
);
pub const INVALID_PAIRING: Text = Text::new(
    "The pairing request is not valid.",
    "La solicitud para vincular no es válida.",
);
pub const NO_PHONE_NAME: Text = Text::new(
    "The name of the phone is missing.",
    "Falta el nombre del teléfono.",
);
