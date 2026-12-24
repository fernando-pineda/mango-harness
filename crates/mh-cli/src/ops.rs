use std::time::Duration;

use anyhow::{Context, bail};
use mh_client::{Config, Endpoint};
use mh_protocol::envelope::ClientKind;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;

use crate::args::{DaemonVerb, SessionVerb};
use crate::retry::{Budget, is_transient_http_status, is_transient_ureq};

const CONNECT_LIMIT: Duration = Duration::from_secs(10);
const REPLY_LIMIT: Duration = Duration::from_secs(30);

#[derive(Debug)]
struct SessionSummary {
    key: String,
    provider: String,
    pid: u32,
    provider_pid: Option<u32>,
    alive: bool,
    attached: bool,
    in_flight: usize,
    tail_seq: u64,
}

fn parse_sessions(body: &str) -> anyhow::Result<Vec<SessionSummary>> {
    let items: Vec<Value> =
        serde_json::from_str(body.trim()).context("invalid sessions response")?;
    Ok(items
        .into_iter()
        .map(|item| SessionSummary {
            key: item["key"].as_str().unwrap_or_default().to_owned(),
            provider: item["provider"].as_str().unwrap_or_default().to_owned(),
            pid: item["pid"].as_u64().unwrap_or_default() as u32,
            provider_pid: item["provider_pid"].as_u64().map(|p| p as u32),
            alive: item["alive"].as_bool().unwrap_or(false),
            attached: item["attached"].as_bool().unwrap_or(false),
            in_flight: item["in_flight"].as_u64().unwrap_or_default() as usize,
            tail_seq: item["tail_seq"].as_u64().unwrap_or_default(),
        })
        .collect())
}

pub fn run_session(verb: SessionVerb, me: Option<&str>) -> anyhow::Result<String> {
    match verb {
        SessionVerb::List => {
            if me.is_some_and(|agent| agent != "chief") {
                bail!("only the owner and the Chief can inspect live sessions");
            }
            let endpoint = Config::load(ClientKind::Cli)?.endpoint;
            let body = request_get(&endpoint, "/v1/sessions")?;
            let sessions = parse_sessions(&body)?;
            Ok(format_sessions(&sessions))
        }
        SessionVerb::Stop { key, all } => {
            if me.is_some() {
                bail!("only the owner can stop sessions");
            }
            let endpoint = Config::load(ClientKind::Cli)?.endpoint;
            if all {
                let body = request_post(&endpoint, "/v1/sessions/stop-all")?;
                let parsed: Value = serde_json::from_str(body.trim()).unwrap_or(Value::Null);
                let count = parsed["stopped"].as_u64().unwrap_or(0);
                return Ok(format!("Stopped {count} live session(s)."));
            }
            let key = key.context("provide a session key or --all")?;
            let encoded = utf8_percent_encode(&key, NON_ALPHANUMERIC);
            let body = request_post(&endpoint, &format!("/v1/sessions/{encoded}/stop"))?;
            let parsed: Value = serde_json::from_str(body.trim()).unwrap_or(Value::Null);
            if parsed["stopped"].as_bool().unwrap_or(false) {
                Ok(format!("Stopped session {key}."))
            } else {
                Ok(format!("No live session found for {key}."))
            }
        }
    }
}

pub fn run_daemon(verb: DaemonVerb, me: Option<&str>) -> anyhow::Result<String> {
    if me.is_some() {
        bail!("only the owner can manage the daemon");
    }
    match verb {
        DaemonVerb::Restart => {
            let endpoint = Config::load(ClientKind::Cli)?.endpoint;
            let body = request_post_once(&endpoint, "/v1/daemon/restart")?;
            let parsed: Value = serde_json::from_str(body.trim()).unwrap_or(Value::Null);
            let exe = parsed["exe"].as_str().unwrap_or("mango-harnessd");
            Ok(format!(
                "Daemon restart requested ({exe}); live sessions preserved."
            ))
        }
    }
}

fn format_sessions(sessions: &[SessionSummary]) -> String {
    if sessions.is_empty() {
        return "No live sessions.".to_owned();
    }
    sessions
        .iter()
        .map(|s| {
            let state = match (s.alive, s.attached) {
                (true, true) => "attached",
                (true, false) => "detached",
                (false, _) => "exited",
            };
            let provider_pid = s
                .provider_pid
                .map_or_else(|| "-".to_owned(), |pid| pid.to_string());
            format!(
                "{}  {}  {}  pid={}  provider_pid={}  in_flight={}  seq={}",
                s.key, s.provider, state, s.pid, provider_pid, s.in_flight, s.tail_seq
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_LIMIT))
        .timeout_recv_response(Some(REPLY_LIMIT))
        .build()
        .into()
}

fn request_get(endpoint: &Endpoint, path: &str) -> anyhow::Result<String> {
    let url = endpoint.url(path);
    let agent = http_agent();
    let mut budget = Budget::start();
    loop {
        let response = agent
            .get(&url)
            .header("Authorization", format!("Bearer {}", endpoint.token))
            .call();
        match handle_response(endpoint, response, &mut budget)? {
            Some(body) => return Ok(body),
            None => continue,
        }
    }
}

fn request_post(endpoint: &Endpoint, path: &str) -> anyhow::Result<String> {
    let url = endpoint.url(path);
    let agent = http_agent();
    let mut budget = Budget::start();
    loop {
        let response = agent
            .post(&url)
            .header("Authorization", format!("Bearer {}", endpoint.token))
            .send_empty();
        match handle_response(endpoint, response, &mut budget)? {
            Some(body) => return Ok(body),
            None => continue,
        }
    }
}

fn request_post_once(endpoint: &Endpoint, path: &str) -> anyhow::Result<String> {
    let url = endpoint.url(path);
    let agent = http_agent();
    let mut response = agent
        .post(&url)
        .header("Authorization", format!("Bearer {}", endpoint.token))
        .send_empty()
        .with_context(|| format!("no answer from {}", endpoint.url))?;
    let status = response.status();
    let body = response
        .body_mut()
        .read_to_string()
        .with_context(|| format!("interrupted answer from {}", endpoint.url))?;
    if status.is_success() {
        return Ok(body);
    }
    match body.trim() {
        "" => bail!("the daemon answered {status}"),
        reason => bail!("{reason}"),
    }
}

fn handle_response(
    endpoint: &Endpoint,
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    budget: &mut Budget,
) -> anyhow::Result<Option<String>> {
    match response {
        Ok(mut response) => {
            let status = response.status();
            let body = match response.body_mut().read_to_string() {
                Ok(body) => body,
                Err(error) => {
                    let transient = is_transient_ureq(&error);
                    let wrapped = anyhow::Error::from(error)
                        .context(format!("interrupted answer from {}", endpoint.url));
                    if transient && let Some(delay) = budget.next_delay() {
                        std::thread::sleep(delay);
                        return Ok(None);
                    }
                    return Err(wrapped);
                }
            };
            if status.is_success() {
                return Ok(Some(body));
            }
            let err = match body.trim() {
                "" => anyhow::anyhow!("the daemon answered {status}"),
                reason => anyhow::anyhow!("{reason}"),
            };
            if is_transient_http_status(status.as_u16())
                && let Some(delay) = budget.next_delay()
            {
                std::thread::sleep(delay);
                return Ok(None);
            }
            Err(err)
        }
        Err(error) => {
            let transient = is_transient_ureq(&error);
            let wrapped =
                anyhow::Error::from(error).context(format!("no answer from {}", endpoint.url));
            if transient && let Some(delay) = budget.next_delay() {
                std::thread::sleep(delay);
                return Ok(None);
            }
            Err(wrapped)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_empty_and_active_sessions() {
        assert_eq!(format_sessions(&[]), "No live sessions.");
        let out = format_sessions(&[SessionSummary {
            key: "chief".into(),
            provider: "anthropic".into(),
            pid: 100,
            provider_pid: Some(101),
            alive: true,
            attached: true,
            in_flight: 1,
            tail_seq: 42,
        }]);
        assert_eq!(
            out,
            "chief  anthropic  attached  pid=100  provider_pid=101  in_flight=1  seq=42"
        );
    }
}
