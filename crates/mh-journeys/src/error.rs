use std::io;

use axum::extract::multipart::{MultipartError, MultipartRejection};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use crate::png::MAX_SIDE;
use crate::routes::MAX_UPLOAD_MB;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("that capture no longer exists")]
    NoCapture,
    #[error(
        "only the owner, the Chief or the agent that first published this journey may replace it"
    )]
    NotPublisher,
    #[error("only the owner approves a journey, publish it without that status")]
    NotApprover,
    #[error("a journey id has only lowercase letters, digits and hyphens, up to 64")]
    BadId,
    #[error("the `journey` part with the JSON is missing")]
    NoManifest,
    #[error("the journey JSON is not valid: {0}")]
    BadManifest(#[from] serde_json::Error),
    #[error("the journey has no screens")]
    NoScreens,
    #[error("the screen {0} is repeated")]
    RepeatedScreen(String),
    #[error("the screen {0} has no capture")]
    BareScreen(String),
    #[error("the capture {0} was not sent")]
    MissingCapture(String),
    #[error("the JSON does not name the capture {0}")]
    UnknownCapture(String),
    #[error("the part {0} is repeated")]
    RepeatedPart(String),
    #[error("{0} is not a whole PNG image")]
    NotPng(String),
    #[error("{0} is over {MAX_SIDE} px on one side")]
    BigImage(String),
    #[error("{0} is over {1} MB")]
    LargePart(String, usize),
    #[error("the request is over {MAX_UPLOAD_MB} MB")]
    LargeUpload,
    #[error("the request is not multipart/form-data: {0}")]
    NotMultipart(#[from] MultipartRejection),
    #[error("the request arrived incomplete: {0}")]
    BadUpload(MultipartError),
    #[error("the journey could not be saved")]
    Unsaved,
    #[error("the captures folder failed: {0}")]
    Disk(#[from] io::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoJourney,
    NoScreen,
    NoComment,
    NoAgent,
    EmptyText,
    LongText,
    PinOutside,
    NoId,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    fn status(&self) -> StatusCode {
        match self {
            Self::NoCapture => StatusCode::NOT_FOUND,
            Self::NotPublisher | Self::NotApprover => StatusCode::FORBIDDEN,
            Self::LargePart(..) | Self::LargeUpload => StatusCode::PAYLOAD_TOO_LARGE,
            Self::Unsaved | Self::Disk(_) => StatusCode::INTERNAL_SERVER_ERROR,
            _ => StatusCode::BAD_REQUEST,
        }
    }
}

impl From<MultipartError> for Error {
    fn from(error: MultipartError) -> Self {
        if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            Self::LargeUpload
        } else {
            Self::BadUpload(error)
        }
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = self.status();
        if status.is_server_error() {
            tracing::error!(error = %self, "a journey request failed");
        }
        (status, self.to_string()).into_response()
    }
}
