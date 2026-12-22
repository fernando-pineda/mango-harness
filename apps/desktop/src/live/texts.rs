use std::io;

use mh_i18n::Lang::{self, En, Es};

pub fn not_shown(lang: Lang, error: &io::Error) -> String {
    match lang {
        En => format!("Could not show the browser: {error}"),
        Es => format!("No se pudo mostrar el browser: {error}"),
    }
}
