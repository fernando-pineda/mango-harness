use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, bail};
use mh_client::{Config, Endpoint};
use mh_protocol::envelope::ClientKind;
use mh_protocol::journeys::Journey;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;
use ureq::unversioned::multipart::Form;

const CONNECT_LIMIT: Duration = Duration::from_secs(10);
const REPLY_LIMIT: Duration = Duration::from_secs(120);

pub fn publish(id: &str, file: &Path) -> anyhow::Result<String> {
    let endpoint = Config::load(ClientKind::Cli)?.endpoint;
    let shown = file.display();
    let text = std::fs::read_to_string(file).with_context(|| format!("cannot read {shown}"))?;
    let captures = captures(&text).with_context(|| format!("{shown} is not valid JSON"))?;
    let folder = file.parent().unwrap_or(Path::new(""));
    let mut form = Form::new().text("journey", &text);
    for capture in &captures {
        let path = folder.join(capture);
        form = form
            .file(capture, &path)
            .with_context(|| format!("cannot read the capture {}", path.display()))?;
    }
    let journey = send(&endpoint, id, form)?;
    Ok(format!(
        "Published \"{}\". Screens: {}. The owner reviews it in Journeys.",
        journey.title,
        journey.screens.len()
    ))
}

fn captures(journey: &str) -> serde_json::Result<BTreeSet<String>> {
    let journey: Value = serde_json::from_str(journey)?;
    let screens = journey["screens"].as_object().into_iter().flatten();
    let paths = screens.flat_map(|(_, screen)| [&screen["dark"], &screen["light"]]);
    Ok(paths
        .filter_map(|path| path.as_str().map(str::to_owned))
        .collect())
}

fn send(endpoint: &Endpoint, id: &str, form: Form) -> anyhow::Result<Journey> {
    let id = utf8_percent_encode(id, NON_ALPHANUMERIC);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_LIMIT))
        .timeout_recv_response(Some(REPLY_LIMIT))
        .build()
        .into();
    let mut response = agent
        .put(endpoint.url(&format!("/v1/journeys/{id}")))
        .header("Authorization", format!("Bearer {}", endpoint.token))
        .send(form)
        .with_context(|| format!("no answer from {}", endpoint.url))?;
    let status = response.status();
    let body = response.body_mut().read_to_string()?;
    match (status.is_success(), body.trim()) {
        (true, journey) => Ok(serde_json::from_str(journey)?),
        (false, "") => bail!("the daemon answered {status}"),
        (false, reason) => bail!("{reason}"),
    }
}
