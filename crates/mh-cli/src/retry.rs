use std::io::ErrorKind;
use std::time::{Duration, Instant};

const TOTAL_BUDGET: Duration = Duration::from_secs(15);
const BACKOFF: [Duration; 5] = [
    Duration::from_millis(100),
    Duration::from_millis(200),
    Duration::from_millis(400),
    Duration::from_millis(800),
    Duration::from_secs(1),
];

pub struct Budget {
    deadline: Instant,
    attempt: usize,
}

impl Budget {
    pub fn start() -> Self {
        Self::with_limit(TOTAL_BUDGET)
    }

    pub fn with_limit(limit: Duration) -> Self {
        Self {
            deadline: Instant::now() + limit,
            attempt: 0,
        }
    }

    pub fn next_delay(&mut self) -> Option<Duration> {
        let remaining = self.deadline.checked_duration_since(Instant::now())?;
        if remaining.is_zero() {
            return None;
        }
        let step = BACKOFF[self.attempt.min(BACKOFF.len() - 1)];
        self.attempt += 1;
        Some(step.min(remaining))
    }
}

pub fn is_transient_io(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::ConnectionRefused
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::BrokenPipe
            | ErrorKind::UnexpectedEof
            | ErrorKind::TimedOut
    )
}

pub fn is_transient_http_status(code: u16) -> bool {
    matches!(code, 502 | 503)
}

pub fn is_transient_ws(error: &tokio_tungstenite::tungstenite::Error) -> bool {
    use tokio_tungstenite::tungstenite::Error;
    use tokio_tungstenite::tungstenite::error::ProtocolError;

    match error {
        Error::Io(io) => is_transient_io(io.kind()),
        Error::ConnectionClosed | Error::AlreadyClosed => true,
        Error::Protocol(
            ProtocolError::ResetWithoutClosingHandshake | ProtocolError::HandshakeIncomplete,
        ) => true,
        Error::Http(response) => is_transient_http_status(response.status().as_u16()),
        _ => false,
    }
}

pub fn is_transient_ureq(error: &ureq::Error) -> bool {
    match error {
        ureq::Error::Io(io) => is_transient_io(io.kind()),
        ureq::Error::ConnectionFailed | ureq::Error::HostNotFound | ureq::Error::Timeout(_) => true,
        ureq::Error::StatusCode(code) => is_transient_http_status(*code),
        _ => false,
    }
}
