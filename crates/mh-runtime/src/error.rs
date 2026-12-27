use std::fmt;

use mh_core::{DomainError, Hub, Sender};
use mh_i18n::Lang;

use crate::texts;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Early {
    Silent,
    Background,
    Refused,
    Requests,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderError {
    Unknown,
    Off(&'static str),
    Disabled(&'static str),
    OpenQuote(&'static str),
    NotInstalled(&'static str),
    CustomCommand(&'static str),
    OldCli {
        label: &'static str,
        reported: String,
        needed: String,
    },
    LiftedRules,
    NoRules,
    NoToken,
    Spawn(&'static str),
    SlowToOpen(&'static str),
    NoModels(&'static str),
    SignIn,
    Stopped,
    Refused {
        code: i64,
        message: String,
    },
    EndedEarly(Early),
    Rejected(String),
    NoAnswer,
    NotSaved,
    NoSkill,
    NoRepository,
    NoWorktree,
    NoMessage,
    NoTranscript,
    UnclearVoice,
    LongVoice,
    NoListener,
}

impl ProviderError {
    pub fn say(&self, lang: Lang) -> String {
        let text = texts::provider(self, lang);
        if text.to_ascii_lowercase().contains("acp") {
            tracing::warn!(error = %text, "provider error with internal wording");
            return texts::PROVIDER_FAILED.get(lang).to_owned();
        }
        text
    }
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&texts::provider(self, Lang::En))
    }
}

impl std::error::Error for ProviderError {}

pub(crate) fn because(kept: ProviderError) -> impl FnOnce(std::io::Error) -> ProviderError {
    move |error| {
        tracing::error!(%error, "{kept}");
        kept
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoAgent,
    NoBot,
    EmptyBotName,
    BotPaused,
    NoTask,
    EmptyTaskName,
    InvalidMonthlyDays,
    InvalidWeekday,
    EmptyMemory,
    NoGroup,
    NotBotGroup,
    CrossSectionReorder,
    EmptyGroupName,
    ChiefNotMember,
    NotGroupChief,
    NoFolder,
    FolderWithAt,
    NoMessage,
    NoQuestion,
    NotEditable,
    EmptyMessage,
    EmptyTask,
    EmptyNote,
    EmptyFile,
    LargeFile,
    NoAttachment,
    BadVoice,
    OnlyOwnerWrites,
    OlderGate,
    OpenGate,
    ClosedGate,
    NothingToReview,
    OwnerSilent,
    Ended,
    AgentStopped,
    Nested,
    NoSubagentDispatch,
    NoChanges,
    NoDiff,
    NoPullRequest,
    NoWorktree,
    NoCapture,
    BadCapture,
    NoJourney,
    NoPendingComments,
    Failed,
    Provider(ProviderError),
}

impl Refusal {
    pub(crate) fn into_error(self, lang: Lang) -> DomainError {
        let text = match &self {
            Self::Provider(error) => error.say(lang),
            other => texts::refusal(other).get(lang).to_owned(),
        };
        match self {
            Self::Failed => DomainError::Internal(text),
            _ => DomainError::Invalid(text),
        }
    }
}

impl From<ProviderError> for Refusal {
    fn from(error: ProviderError) -> Self {
        Self::Provider(error)
    }
}

pub(crate) fn failed(error: impl fmt::Display) -> Refusal {
    tracing::error!(%error, "a command failed");
    Refusal::Failed
}

pub fn lang_of(hub: &dyn Hub, sender: &Sender) -> Lang {
    match sender {
        Sender::Owner => hub.lang(),
        Sender::Agent(_) => Lang::En,
    }
}
