use std::time::Duration;

use reqwest::{Client, StatusCode, header};
use serde::{Deserialize, Serialize};
use serde_json::json;
use url::Url;

const METADATA_PATH: &str = "/.well-known/oauth-protected-resource";
const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relay {
    pub url: Url,
    pub resource: String,
    pub issuer: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ResourceMetadata {
    resource: Option<String>,
    authorization_servers: Vec<String>,
}

pub async fn discover(http: &Client, url: &Url) -> Result<Option<Relay>, reqwest::Error> {
    let response = http
        .post(url.clone())
        .timeout(TIMEOUT)
        .header(header::ACCEPT, "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "mcp-gateway", "version": "1" }
            }
        }))
        .send()
        .await?;
    if response.status() != StatusCode::UNAUTHORIZED {
        return Ok(None);
    }
    let advertised = response
        .headers()
        .get(header::WWW_AUTHENTICATE)
        .and_then(|challenge| advertised_metadata(challenge.to_str().ok()?))
        .filter(|metadata| metadata.origin() == url.origin());

    let mut discoverable = url.clone();
    discoverable.set_path(&format!(
        "{METADATA_PATH}{}",
        url.path().trim_end_matches('/')
    ));
    let get = |url: Url| http.get(url).timeout(TIMEOUT).send();
    if get(discoverable).await?.status().is_success() {
        return Ok(None);
    }

    let metadata: ResourceMetadata = match advertised {
        Some(advertised) => {
            let response = get(advertised).await?;
            response.error_for_status()?.json().await?
        }
        None => ResourceMetadata::default(),
    };
    let issuer = metadata.authorization_servers.into_iter().next();
    Ok(Some(Relay {
        url: url.clone(),
        resource: metadata.resource.unwrap_or_else(|| public(url)),
        issuer: issuer.unwrap_or_else(|| url.origin().ascii_serialization()),
    }))
}

fn public(url: &Url) -> String {
    url.origin().ascii_serialization() + url.path()
}

fn advertised_metadata(challenge: &str) -> Option<Url> {
    let (_, rest) = challenge.split_once("resource_metadata=\"")?;
    Url::parse(rest.split_once('"')?.0).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_resource_never_carries_credentials() {
        let url = Url::parse("https://u:secret@h.dev/mcp?key=secret").unwrap();
        assert_eq!(public(&url), "https://h.dev/mcp");
    }

    #[test]
    fn reads_the_metadata_url_from_the_challenge() {
        let url = "https://mcp.example.com/.well-known/oauth-protected-resource";
        for (challenge, expected) in [
            (format!(r#"Bearer resource_metadata="{url}""#), Some(url)),
            (
                format!(r#"Bearer realm="OAuth", resource_metadata="{url}", scope="read""#),
                Some(url),
            ),
            (r#"Bearer realm="OAuth""#.to_owned(), None),
        ] {
            let found = advertised_metadata(&challenge);
            assert_eq!(found.as_ref().map(Url::as_str), expected);
        }
    }
}
