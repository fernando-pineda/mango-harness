use mh_i18n::Text;

use crate::error::Refusal;

pub fn refusal(refusal: Refusal) -> Text {
    match refusal {
        Refusal::NoJourney => {
            Text::new("that journey no longer exists", "ese journey ya no existe")
        }
        Refusal::NoScreen => Text::new(
            "that screen is no longer in the journey",
            "esa pantalla ya no está en el journey",
        ),
        Refusal::NoComment => Text::new(
            "that comment no longer exists",
            "ese comentario ya no existe",
        ),
        Refusal::NoAgent => Text::new(
            "that agent is no longer in the workspace",
            "ese agente ya no está en el workspace",
        ),
        Refusal::EmptyText => Text::new("the text is empty", "el texto está vacío"),
        Refusal::LongText => Text::new(
            "the text is over 10,000 characters",
            "el texto pasa de 10,000 caracteres",
        ),
        Refusal::PinOutside => Text::new(
            "the pin is outside the screen",
            "el pin está fuera de la pantalla",
        ),
        Refusal::NoId => Text::new(
            "the comment could not be saved",
            "el comentario no se pudo guardar",
        ),
    }
}
