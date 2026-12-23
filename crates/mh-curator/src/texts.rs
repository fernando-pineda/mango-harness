use mh_i18n::Text;

pub const GONE: Text = Text::new("that entry no longer exists", "esa entrada ya no existe");
pub const KEPT: Text = Text::new(
    "that entry could not be deleted; check the daemon's log",
    "esa entrada no se pudo borrar; revisa el registro del daemon",
);
pub const EMPTY: Text = Text::new(
    "entry text cannot be empty",
    "el texto de la entrada no puede estar vacío",
);
pub const NO_FOLDER: Text = Text::new(
    "project folder is required",
    "se requiere una carpeta de proyecto",
);
pub const NOT_SAVED: Text = Text::new(
    "that entry could not be saved; check the daemon's log",
    "esa entrada no se pudo guardar; revisa el registro del daemon",
);
