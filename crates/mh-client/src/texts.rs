use mh_i18n::Lang::{self, En, Es};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    Refused(String),
    Offline,
    Dropped { times: u32 },
    TooLarge,
}

impl Problem {
    pub fn text(&self, lang: Lang) -> String {
        match (self, lang) {
            (Self::Refused(reason), _) => reason.clone(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_is_told_in_both_languages() {
        for (problem, en, es) in [
            (
                Problem::Offline,
                "there was no connection to the daemon",
                "no hubo conexión con el daemon",
            ),
            (
                Problem::Dropped { times: 5 },
                "the connection dropped 5 times while sending it",
                "la conexión se cortó 5 veces al enviarlo",
            ),
            (
                Problem::TooLarge,
                "it is too large to send",
                "es demasiado grande para enviarlo",
            ),
        ] {
            assert_eq!([problem.text(En), problem.text(Es)], [en, es]);
        }
    }
}
