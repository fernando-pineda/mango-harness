use mh_i18n::Lang::{self, En, Es};
use mh_i18n::Text;
use mh_protocol::journeys::{JourneyStatus, Platform};

use crate::panel::count;

pub const JOURNEYS: Text = Text::new("Journeys", "Journeys");
pub const BACK_TO_CHAT: Text = Text::new("Back to chat", "Volver al chat");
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
pub const ZOOM_RESET: Text = Text::new("Zoom to 100%", "Zoom al 100%");
pub const FIT: Text = Text::new("Fit", "Ajustar");
pub const FIT_SCREEN: Text = Text::new("Fit to screen (0)", "Ajustar a pantalla (0)");
pub const GO_START: Text = Text::new("Start", "Inicio");
pub const GO_START_TIP: Text = Text::new("Go to start (H)", "Ir al inicio (H)");
pub const MINIMAP: Text = Text::new("Minimap", "Minimapa");
pub const CANVAS_TOOLS: Text = Text::new("Canvas tools", "Herramientas del lienzo");
pub const CHIEF: Text = Text::new("Chief", "Chief");

pub const TOOL_COMMENT: Text = Text::new("Comment", "Comentar");
pub const TOOL_SELECT: Text = Text::new("Select frames", "Seleccionar");
pub const SEND_COMMENTS: Text = Text::new("Send comments", "Enviar comentarios");
pub const SAVE: Text = Text::new("Save", "Guardar");
pub const COMMENT_PLACEHOLDER: Text =
    Text::new("What should change here?", "¿Qué debería cambiar aquí?");
pub const CLEAR_SELECTION: Text = Text::new("Clear selection", "Limpiar selección");
pub const ENLARGE_SCREEN: Text = Text::new("Preview screen", "Ver pantalla completa");
pub const CLOSE: Text = Text::new("Close", "Cerrar");
pub const PREV: Text = Text::new("Prev", "Anterior");
pub const NEXT: Text = Text::new("Next", "Siguiente");
pub const PREV_SCREEN: Text = Text::new("Previous screen", "Pantalla anterior");
pub const NEXT_SCREEN: Text = Text::new("Next screen", "Siguiente pantalla");
pub const PENDING: Text = Text::new("Pending", "Pendiente");
pub const SENT: Text = Text::new("Sent", "Enviado");
pub const DELETE_COMMENT: Text = Text::new("Delete comment", "Eliminar comentario");
pub const COLLAPSE_BRANCH: Text = Text::new("Collapse flow", "Ocultar flujo");

pub const COMMENTS: Text = Text::new("Comments", "Comentarios");
pub const COMMENTS_LABEL: Text = Text::new("Journey comments", "Comentarios del journey");
pub const NO_COMMENTS: Text = Text::new("No comments yet.", "Sin comentarios aún.");
pub const NO_COMMENTS_ABOUT: Text = Text::new(
    "Click any screen in Comment mode (C) to pin feedback, then press Send comments.",
    "Haz clic en cualquier pantalla en modo Comentar (C) y luego pulsa Enviar comentarios.",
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

pub fn selected_count(lang: Lang, n: usize) -> String {
    count(
        lang,
        n,
        ["selected", "selected"],
        ["seleccionada", "seleccionadas"],
    )
}

pub fn comment_on_frames(lang: Lang, n: usize) -> String {
    match lang {
        En => format!("Comment on {}", screens(lang, n)),
        Es => format!("Comentar en {}", screens(lang, n)),
    }
}

pub fn to_recipient(lang: Lang, name: &str) -> String {
    match lang {
        En => format!("To {name}"),
        Es => format!("Para {name}"),
    }
}

pub fn sent_comments_toast(lang: Lang, n: usize, name: &str) -> String {
    match (lang, n) {
        (En, 1) => format!("Comment sent to {name}"),
        (En, _) => format!("{n} comments sent to {name}"),
        (Es, 1) => format!("Comentario enviado a {name}"),
        (Es, _) => format!("{n} comentarios enviados a {name}"),
    }
}

pub fn saved_comment_toast(lang: Lang) -> &'static str {
    match lang {
        En => "Comment saved. Press Send comments when ready.",
        Es => "Comentario guardado. Pulsa Enviar comentarios al terminar.",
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

pub fn on_screens(lang: Lang, n: usize) -> String {
    match lang {
        En => format!("On {}", screens(lang, n)),
        Es => format!("En {}", screens(lang, n)),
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

pub const COPY_JOURNEY_ID: Text = Text::new("Copy journey ID", "Copiar ID del journey");
pub const DELETE_JOURNEY: Text = Text::new("Delete journey", "Eliminar journey");
pub const CTX_FIT: Text = Text::new("Fit all screens", "Ajustar todas las pantallas");
pub const CTX_HOME: Text = Text::new("Reset view", "Restablecer vista");
pub const CTX_THEME: Text = Text::new("Toggle dark / light", "Cambiar oscuro / claro");
pub const CTX_PREVIEW: Text = Text::new("Open preview", "Abrir vista previa");
pub const CTX_COMMENT: Text = Text::new("Add comment", "Agregar comentario");
pub const CTX_COPY_SCREEN: Text = Text::new("Copy screen ID", "Copiar ID de pantalla");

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
