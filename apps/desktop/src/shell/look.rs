use std::path::{Path, PathBuf};

use mh_i18n::Lang;
use mh_protocol::settings::{General, Theme};
use serde_json::{Value, json};

use super::draft;
use crate::app::AppState;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub lang: Lang,
    pub theme: Theme,
}

impl From<&General> for Look {
    fn from(general: &General) -> Self {
        Self {
            lang: Lang::from_code(&general.language),
            theme: general.theme,
        }
    }
}

#[derive(Default)]
pub struct LastLook {
    path: Option<PathBuf>,
    pub look: Look,
}

pub fn open(s: &mut AppState, folder: &Path) {
    let path = folder.join("look.json");
    let saved: Value = draft::read(&path).unwrap_or_default();
    s.shell.last_look = LastLook {
        look: Look {
            lang: Lang::from_code(saved["language"].as_str().unwrap_or_default()),
            theme: serde_json::from_value(saved["theme"].clone()).unwrap_or_default(),
        },
        path: Some(path),
    };
}

pub fn keep(s: &mut AppState) {
    let look = s.look();
    let last = &mut s.shell.last_look;
    if last.look == look {
        return;
    }
    last.look = look;
    if let Some(path) = &last.path {
        let _ = draft::write(
            path,
            &json!({ "language": look.lang.code(), "theme": look.theme }),
        );
    }
}
