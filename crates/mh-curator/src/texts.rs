use mh_i18n::Text;

pub const GONE: Text = Text::new("that entry no longer exists", "esa entrada ya no existe");
pub const KEPT: Text = Text::new(
    "that entry could not be deleted; check the daemon's log",
    "esa entrada no se pudo borrar; revisa el registro del daemon",
);
