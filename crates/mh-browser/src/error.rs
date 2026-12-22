use std::io;

use mh_core::DomainError;
use mh_i18n::Lang;
use tokio_tungstenite::tungstenite;

use crate::texts;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0} is not installed")]
    Missing(&'static str),
    #[error("{0} did not start: {1}")]
    Start(&'static str, String),
    #[error("every browser slot is in use")]
    Full,
    #[error("this agent has no browser open")]
    Closed,
    #[error("the owner has control of this browser, so agent input is refused")]
    OwnerInControl,
    #[error("only the owner can act on Slack: agents can open and read its pages, nothing else")]
    Slack,
    #[error("take control first")]
    AgentInControl,
    #[error("the browser closed the connection")]
    Gone,
    #[error("the daemon is stopping")]
    Stopping,
    #[error("the browser did not answer {0} in time")]
    Timeout(String),
    #[error("{method}: {message}")]
    Protocol { method: String, message: String },
    #[error("there is no page in that direction")]
    NoPageThere,
    #[error("a page dialog is open: {0}")]
    Dialog(String),
    #[error("{0}")]
    Page(String),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    #[error(transparent)]
    Socket(#[from] Box<tungstenite::Error>),
}

impl From<tungstenite::Error> for Error {
    fn from(error: tungstenite::Error) -> Self {
        Self::Socket(Box::new(error))
    }
}

impl Error {
    pub fn for_owner(self, lang: Lang) -> DomainError {
        let text = match self {
            Self::Closed => texts::CLOSED,
            Self::AgentInControl => texts::AGENT_IN_CONTROL,
            Self::NoPageThere => texts::NO_PAGE_THERE,
            Self::Dialog(_) => texts::DIALOG_OPEN,
            error => return DomainError::Internal(error.to_string()),
        };
        DomainError::Invalid(text.get(lang).into())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owner_reads_errors_in_their_language_and_without_page_content() {
        let told = |error: Error, lang| match error.for_owner(lang) {
            DomainError::Invalid(text) => text,
            other => panic!("not for the owner: {other}"),
        };
        let closed = told(Error::Closed, Lang::En);
        assert_eq!(closed, "this agent has no browser open");
        let dialog = told(Error::Dialog("alert \"hi\"".into()), Lang::Es);
        let expected = "la página tiene un diálogo abierto, respóndelo primero";
        assert_eq!(dialog, expected);
        let gone = Error::Gone.for_owner(Lang::Es);
        assert!(matches!(gone, DomainError::Internal(_)));
    }
}
