use mh_i18n::Lang::{self, En, Es};

#[derive(Debug)]
pub enum Problem {
    Refused(String),
    Offline,
    Dropped { times: u32 },
    TooLarge,
}

impl Problem {
    pub fn text(self, lang: Lang) -> String {
        match (self, lang) {
            (Self::Refused(reason), _) => reason,
            (Self::Offline, En) => "there was no connection to the daemon".into(),
            (Self::Offline, Es) => "no hubo conexión con el daemon".into(),
            (Self::Dropped { times }, En) => {
                format!("the connection dropped {times} times while sending it")
            }
            (Self::Dropped { times }, Es) => {
                format!("la conexión se cortó {times} veces al enviarlo")
            }
            (Self::TooLarge, En) => "it is too large to send".into(),
            (Self::TooLarge, Es) => "es demasiado grande para enviarlo".into(),
        }
    }
}
