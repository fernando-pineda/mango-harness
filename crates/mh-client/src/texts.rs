use mh_i18n::Lang::{self, En, Es};

use crate::update::{Outdated, UpdateProblem};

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

impl Outdated {
    pub fn text(&self, lang: Lang) -> String {
        let Self { app, daemon, .. } = self;
        let versions = match lang {
            En => format!("This app is version {app} and the daemon runs {daemon}."),
            Es => format!("Esta app es la versión {app} y el daemon usa la {daemon}."),
        };
        let (reason, action) = self.problem.texts(lang, daemon);
        format!("{versions}\n{reason}\n{action}")
    }
}

impl UpdateProblem {
    fn texts(&self, lang: Lang, daemon: &str) -> (String, String) {
        let install = match lang {
            En => format!("Install version {daemon} of the app."),
            Es => format!("Instala la versión {daemon} de la app."),
        };
        match (self, lang) {
            (Self::NoUpdater, En) => ("This copy cannot update itself.".into(), install),
            (Self::NoUpdater, Es) => ("Esta copia no puede actualizarse sola.".into(), install),
            (Self::NotOffered(_), En) => (
                "The daemon has no copy of that version to give.".into(),
                install,
            ),
            (Self::NotOffered(_), Es) => (
                "El daemon no tiene una copia de esa versión para darle.".into(),
                install,
            ),
            (Self::NotForPlatform(platform), En) => (
                format!("That version has no app for this computer ({platform})."),
                "Publish a new version that includes it.".into(),
            ),
            (Self::NotForPlatform(platform), Es) => (
                format!("Esa versión no trae app para esta computadora ({platform})."),
                "Publica una versión nueva que la incluya.".into(),
            ),
            (Self::WrongKey, En) => (
                "The update is signed with a key that this app does not trust.".into(),
                install,
            ),
            (Self::WrongKey, Es) => (
                "Esta app no reconoce la firma de la actualización.".into(),
                install,
            ),
            (Self::ReadOnly(folder), En) => (
                format!("The app cannot write in {}.", folder.display()),
                "Move the app to a folder where you can write, and open it there.".into(),
            ),
            (Self::ReadOnly(folder), Es) => (
                format!("La app no puede escribir en {}.", folder.display()),
                "Mueve la app a una carpeta donde puedas escribir y ábrela ahí.".into(),
            ),
            (Self::DiskFull, En) => (
                "There is no space left on the disk for the update.".into(),
                "Free some space. The app keeps trying.".into(),
            ),
            (Self::DiskFull, Es) => (
                "No queda espacio en el disco para la actualización.".into(),
                "Libera espacio. La app sigue intentando.".into(),
            ),
            (Self::Download(_), En) => (
                "The update could not be downloaded from the daemon.".into(),
                "Check the connection with that computer. The app keeps trying.".into(),
            ),
            (Self::Download(_), Es) => (
                "No se pudo descargar la actualización desde el daemon.".into(),
                "Revisa la conexión con esa computadora. La app sigue intentando.".into(),
            ),
            (Self::Unchanged, En) => (
                "The update was installed, but this is still the old version.".into(),
                install,
            ),
            (Self::Unchanged, Es) => (
                "La actualización se instaló, pero esta sigue siendo la versión anterior.".into(),
                install,
            ),
            (Self::NotRestarted(_), En) => (
                "The update is installed, but the app could not start again.".into(),
                "Close the app and open it again.".into(),
            ),
            (Self::NotRestarted(_), Es) => (
                "La actualización está instalada, pero la app no pudo reiniciarse.".into(),
                "Cierra la app y vuelve a abrirla.".into(),
            ),
            (Self::Failed(reason), En) => (
                format!("The update could not be installed: {reason}."),
                install,
            ),
            (Self::Failed(reason), Es) => (
                format!("No se pudo instalar la actualización: {reason}."),
                install,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_that_cannot_update_says_why_and_what_to_do() {
        use UpdateProblem::*;
        for (problem, [happened_en, happened_es], [action_en, action_es]) in [
            (NoUpdater, ["copy", "copia"], ["Install", "Instala"]),
            (
                NotOffered("404".into()),
                ["give", "darle"],
                ["Install", "Instala"],
            ),
            (
                NotForPlatform("macos".into()),
                ["(macos)"; 2],
                ["Publish", "Publica"],
            ),
            (WrongKey, ["key", "firma"], ["Install", "Instala"]),
            (ReadOnly("/opt".into()), ["/opt"; 2], ["Move", "Mueve"]),
            (DiskFull, ["disk", "disco"], ["Free", "Libera"]),
            (
                Download("cut".into()),
                ["downloaded", "descargar"],
                ["Check", "Revisa"],
            ),
            (Unchanged, ["still", "sigue"], ["Install", "Instala"]),
            (
                NotRestarted("gone".into()),
                ["start again", "reiniciarse"],
                ["Close", "Cierra"],
            ),
            (
                Failed("no folder".into()),
                ["no folder"; 2],
                ["Install", "Instala"],
            ),
        ] {
            let outdated = Outdated {
                app: "0.0.1".into(),
                daemon: "0.0.2".into(),
                problem,
            };
            for (lang, versions, expected, action) in [
                (
                    En,
                    "This app is version 0.0.1 and the daemon runs 0.0.2.",
                    happened_en,
                    action_en,
                ),
                (
                    Es,
                    "Esta app es la versión 0.0.1 y el daemon usa la 0.0.2.",
                    happened_es,
                    action_es,
                ),
            ] {
                let text = outdated.text(lang);
                let [first, reason, next] = text.split('\n').collect::<Vec<_>>()[..] else {
                    panic!("{text}");
                };
                assert_eq!(first, versions);
                assert!(reason.contains(expected), "{text}");
                assert!(next.starts_with(action), "{text}");
            }
        }
    }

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
