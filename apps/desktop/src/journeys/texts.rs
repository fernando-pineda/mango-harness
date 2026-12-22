use mh_i18n::Lang::{self, En, Es};
use mh_i18n::Text;
use mh_protocol::journeys::{JourneyStatus, Platform};

use crate::panel::count;

pub const JOURNEYS: Text = Text::new("Journeys", "Journeys");
pub const ABOUT: Text = Text::new(
    "Visual review of real captures, comments and decisions.",
    "Revisión visual de capturas reales, comentarios y decisiones.",
);
pub const SEARCH: Text = Text::new("Search journeys...", "Buscar journeys...");
pub const LOADING: Text = Text::new("Loading journeys", "Cargando journeys");
pub const RECENT: Text = Text::new("RECENT", "RECIENTES");
pub const NO_MATCHES: Text = Text::new("No journeys match", "Sin journeys que coincidan");
pub const NO_MATCHES_ABOUT: Text = Text::new(
    "Try another title or platform.",
    "Prueba con otro título o plataforma.",
);
pub const EMPTY: Text = Text::new("No journeys yet", "Aún no hay journeys");
pub const EMPTY_ABOUT: Text = Text::new(
    "When an agent publishes a journey, it appears here.",
    "Cuando un agente publique un journey, aparecerá aquí.",
);
pub const OPEN: Text = Text::new("Open", "Abrir");

pub fn status(status: JourneyStatus) -> Text {
    match status {
        JourneyStatus::Published => Text::new("Published", "Publicado"),
        JourneyStatus::Review => Text::new("In review", "En revisión"),
        JourneyStatus::Approved => Text::new("Approved", "Aprobado"),
        JourneyStatus::Changes => Text::new("Changes requested", "Cambios solicitados"),
    }
}

pub fn platform(platform: Platform) -> Text {
    match platform {
        Platform::DesktopWeb => Text::new("Desktop web", "Desktop web"),
        Platform::Mobile => Text::new("Mobile", "Mobile"),
    }
}

pub fn journeys(lang: Lang, n: usize) -> String {
    let nouns = ["journey", "journeys"];
    count(lang, n, nouns, nouns)
}

pub fn screens(lang: Lang, n: usize) -> String {
    count(lang, n, ["screen", "screens"], ["pantalla", "pantallas"])
}

pub fn open_comments(lang: Lang, n: usize) -> String {
    match (lang, n) {
        (En, 0) => "No open comments".into(),
        (Es, 0) => "Sin comentarios abiertos".into(),
        _ => count(
            lang,
            n,
            ["open comment", "open comments"],
            ["comentario abierto", "comentarios abiertos"],
        ),
    }
}

pub fn open_journey(lang: Lang, title: &str) -> String {
    match lang {
        En => format!("Open {title}"),
        Es => format!("Abrir {title}"),
    }
}

pub fn updated(lang: Lang, ago: &str) -> String {
    match lang {
        En => format!("Updated {ago}"),
        Es => format!("Actualizado {ago}"),
    }
}

pub const BACK: Text = Text::new("Back to Journeys", "Volver a Journeys");
pub const THEME: Text = Text::new("Journey theme", "Tema del journey");
pub const DARK: Text = Text::new("Dark", "Oscuro");
pub const LIGHT: Text = Text::new("Light", "Claro");
pub const ZOOM: Text = Text::new("Canvas zoom", "Zoom del lienzo");
pub const ZOOM_OUT: Text = Text::new("Zoom out", "Alejar");
pub const ZOOM_IN: Text = Text::new("Zoom in", "Acercar");

pub const COMMENTS: Text = Text::new("Comments", "Comentarios");
pub const COMMENTS_LABEL: Text = Text::new("Journey comments", "Comentarios del journey");
pub const NO_COMMENTS: Text = Text::new("No open comments.", "Sin comentarios abiertos.");
pub const NO_COMMENTS_ABOUT: Text = Text::new(
    "When the owner comments on a screen, the comment appears here.",
    "Cuando el owner deje un comentario en una pantalla, aparecerá aquí.",
);
pub const OWNER: Text = Text::new("Owner", "Owner");
pub const AGENT: Text = Text::new("Agent", "Agente");
pub const REPLY: Text = Text::new("Reply", "Responder");
pub const RESOLVE: Text = Text::new("Resolve", "Resolver");
pub const RESOLVED: Text = Text::new("Resolved", "Resuelto");
pub const REOPEN: Text = Text::new("Reopen", "Reabrir");
pub const CANCEL: Text = Text::new("Cancel", "Cancelar");
pub const SEND: Text = Text::new("Send", "Enviar");

pub fn open(lang: Lang, n: usize) -> String {
    match (lang, n) {
        (En, 0) => "None open".into(),
        (Es, 0) => "Sin abiertos".into(),
        _ => count(lang, n, ["open", "open"], ["abierto", "abiertos"]),
    }
}

pub fn on_screen(lang: Lang, screen: Option<&str>) -> String {
    match (lang, screen) {
        (En, Some(screen)) => format!("On {screen}"),
        (Es, Some(screen)) => format!("En {screen}"),
        (En, None) => "On the journey".into(),
        (Es, None) => "En el journey".into(),
    }
}

pub fn pin(lang: Lang, screen: &str, body: &str) -> String {
    match lang {
        En => format!("Comment on {screen}: {body}"),
        Es => format!("Comentario en {screen}: {body}"),
    }
}

pub fn comment_by(lang: Lang, author: &str) -> String {
    match lang {
        En => format!("Comment by {author}"),
        Es => format!("Comentario de {author}"),
    }
}

pub fn reply_to(lang: Lang, author: &str) -> String {
    match lang {
        En => format!("Reply to {author}"),
        Es => format!("Respuesta para {author}"),
    }
}

pub fn write_reply(lang: Lang, author: &str) -> String {
    match lang {
        En => format!("Write a reply to {author}..."),
        Es => format!("Escribe una respuesta para {author}..."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_read_well_at_zero_one_and_more() {
        let both = |write: fn(Lang, usize) -> String, n| Lang::ALL.map(|lang| write(lang, n));
        assert_eq!(
            both(open_comments, 0),
            ["No open comments", "Sin comentarios abiertos"]
        );
        assert_eq!(
            both(open_comments, 1),
            ["1 open comment", "1 comentario abierto"]
        );
        assert_eq!(both(open, 0), ["None open", "Sin abiertos"]);
        assert_eq!(both(open, 2), ["2 open", "2 abiertos"]);
    }
}
