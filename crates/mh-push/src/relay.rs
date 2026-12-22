use std::time::Duration;

use mh_protocol::push::Environment;
use serde::Serialize;
use serde_json::Value;

const TIMEOUT: Duration = Duration::from_secs(20);
const PAUSES: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(15)];

#[derive(Clone)]
pub struct Relay {
    url: String,
    token: String,
    pub(crate) pauses: [Duration; 2],
}

#[derive(Serialize)]
struct Push<'a> {
    id: &'a str,
    token: &'a str,
    environment: Environment,
    payload: &'a Value,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Sent {
    Delivered,
    DeadToken,
    Refused(u16),
    Unreachable,
}

impl Relay {
    pub fn new(url: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            token: token.into(),
            pauses: PAUSES,
        }
    }

    pub fn with_pauses(self, pauses: [Duration; 2]) -> Self {
        Self { pauses, ..self }
    }

    pub fn send(&self, id: &str, token: &str, environment: Environment, payload: &Value) -> Sent {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .build()
            .into();
        let push = Push {
            id,
            token,
            environment,
            payload,
        };
        let body = serde_json::to_vec(&push).expect("a push has only strings");
        let answer = agent
            .post(format!("{}/v1/push", self.url.trim_end_matches('/')))
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Content-Type", "application/json")
            .send(&body);
        match answer.map(|answer| answer.status().as_u16()) {
            Ok(200) => Sent::Delivered,
            Ok(410) => Sent::DeadToken,
            Ok(status) => Sent::Refused(status),
            Err(_) => Sent::Unreachable,
        }
    }
}
