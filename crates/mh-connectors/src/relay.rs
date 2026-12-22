use std::sync::Arc;
use std::time::Duration;

use axum::http::HeaderMap;
use mh_protocol::connectors::{Credential, Credentials, Secret};
use reqwest::redirect::Policy;
use reqwest::{Client, Response, StatusCode, header};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use url::Url;

use crate::credentials;
use crate::session::Renewals;

pub const TOKEN_ENDPOINT: &str = "token_endpoint";
pub const REGISTRATION_ENDPOINT: &str = "registration_endpoint";

const RESOURCE: &str = "oauth-protected-resource";
const SERVER: &str = "oauth-authorization-server";
const OPENID: &str = "openid-configuration";
const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Login {
    pub resource: String,
    server: Map<String, Value>,
}

impl Login {
    pub fn endpoint(&self, name: &str) -> Option<&str> {
        self.server.get(name)?.as_str()
    }

    pub fn metadata(&self, relay: &str) -> Map<String, Value> {
        let mut metadata = self.server.clone();
        for (name, path) in [
            (TOKEN_ENDPOINT, "token"),
            (REGISTRATION_ENDPOINT, "register"),
        ] {
            if let Some(endpoint) = metadata.get_mut(name) {
                *endpoint = format!("{relay}/{path}").into();
            }
        }
        metadata
    }
}

#[derive(Debug)]
pub enum Access {
    Open,
    Login(Login),
    Missing(Vec<Credential>),
}

#[derive(Clone)]
pub struct Route {
    pub url: Url,
    pub key: String,
    pub login: Option<Login>,
    pub headers: HeaderMap,
    pub client_secret: Option<Secret>,
    pub renewals: Arc<Renewals>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Resource {
    resource: Option<String>,
    authorization_servers: Vec<Url>,
}

pub fn vendors() -> Client {
    let same_origin = Policy::custom(|attempt| {
        let asked = attempt.previous().first().map(Url::origin);
        if asked == Some(attempt.url().origin()) {
            Policy::default().redirect(attempt)
        } else {
            attempt.error("redirected to another origin")
        }
    });
    let client = Client::builder().redirect(same_origin);
    client.build().expect("the vendors' client is valid")
}

pub async fn probe(
    vendors: &Client,
    pages: &Client,
    url: &Url,
    credentials: &Credentials,
) -> Result<Access, reqwest::Error> {
    let own = credentials::headers(credentials);
    let signed = own.contains_key(header::AUTHORIZATION);
    let response = initialize(vendors, url, own).await?;
    let refused = response.status() == StatusCode::UNAUTHORIZED;
    if !refused && (signed || credentials.client_id.is_none()) {
        return Ok(Access::Open);
    }
    let sent = signing(&credentials.names());
    if refused && signed {
        return Ok(Access::Missing(sent));
    }

    let mut places = well_known(url, RESOURCE);
    places.splice(0..0, advertised(&response, url));
    let published: Option<Resource> = first(pages, places).await?;
    if !refused && published.is_none() {
        return Ok(Access::Open);
    }
    let says_how = published.is_some();
    let resource = published.unwrap_or_default();
    let issuer = resource.authorization_servers.into_iter().next();
    let issuer = issuer.unwrap_or_else(|| root(url));
    let server = match authorization_server(pages, &issuer).await? {
        Some(server) => server,
        None if says_how => usual_endpoints(&issuer),
        None if sent.is_empty() => return Ok(Access::Missing(vec![Credential::Token])),
        None => return Ok(Access::Missing(sent)),
    };
    if credentials.client_id.is_none() && !server.contains_key(REGISTRATION_ENDPOINT) {
        return Ok(Access::Missing(client()));
    }
    Ok(Access::Login(Login {
        resource: resource.resource.unwrap_or_else(|| public(url)),
        server,
    }))
}

pub fn signing(names: &[Credential]) -> Vec<Credential> {
    let authorizes = |c: &Credential| match c {
        Credential::Token => true,
        Credential::Header(name) => name.eq_ignore_ascii_case("authorization"),
        _ => false,
    };
    let signed = names.iter().any(authorizes);
    let is_header = |c: &Credential| matches!(c, Credential::Header(_));
    let signs = |c: &&Credential| authorizes(c) || (!signed && is_header(c));
    names.iter().filter(signs).cloned().collect()
}

pub fn client() -> Vec<Credential> {
    vec![Credential::ClientId, Credential::ClientSecret]
}

async fn initialize(http: &Client, url: &Url, own: HeaderMap) -> Result<Response, reqwest::Error> {
    http.post(url.clone())
        .timeout(TIMEOUT)
        .header(header::ACCEPT, "application/json, text/event-stream")
        .headers(own)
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
        .await
}

async fn authorization_server(
    http: &Client,
    issuer: &Url,
) -> Result<Option<Map<String, Value>>, reqwest::Error> {
    let mut places = well_known(issuer, SERVER);
    places.extend(well_known(issuer, OPENID));
    let mut appended = issuer.clone();
    let path = issuer.path().trim_end_matches('/');
    appended.set_path(&format!("{path}/.well-known/{OPENID}"));
    places.push(appended);
    let server: Option<Map<String, Value>> = first(http, places).await?;
    let usable = |server: &Map<String, Value>| {
        ["authorization_endpoint", TOKEN_ENDPOINT]
            .iter()
            .all(|name| server.get(*name).is_some_and(is_web_address))
    };
    Ok(server.filter(usable))
}

fn is_web_address(value: &Value) -> bool {
    let url = value.as_str().and_then(|url| Url::parse(url).ok());
    url.is_some_and(|url| ["http", "https"].contains(&url.scheme()))
}

fn usual_endpoints(issuer: &Url) -> Map<String, Value> {
    let at = |path: &str| {
        let mut url = root(issuer);
        url.set_path(path);
        json!(url.as_str())
    };
    Map::from_iter([
        ("issuer".into(), json!(issuer.as_str())),
        ("authorization_endpoint".into(), at("authorize")),
        (TOKEN_ENDPOINT.into(), at("token")),
        (REGISTRATION_ENDPOINT.into(), at("register")),
    ])
}

async fn first<T: DeserializeOwned>(
    http: &Client,
    places: Vec<Url>,
) -> Result<Option<T>, reqwest::Error> {
    for place in places {
        let response = http.get(place).timeout(TIMEOUT).send().await?;
        let status = response.status();
        if status.is_client_error() && status != StatusCode::TOO_MANY_REQUESTS {
            continue;
        }
        match response.error_for_status()?.json().await {
            Ok(found) => return Ok(Some(found)),
            Err(e) if e.is_decode() => {}
            Err(e) => return Err(e),
        }
    }
    Ok(None)
}

fn well_known(url: &Url, name: &str) -> Vec<Url> {
    let path = url.path().trim_end_matches('/');
    let mut paths = vec![format!("/.well-known/{name}{path}")];
    if !path.is_empty() {
        paths.push(format!("/.well-known/{name}"));
    }
    let at = |path: String| {
        let mut place = root(url);
        place.set_path(&path);
        place
    };
    paths.into_iter().map(at).collect()
}

fn root(url: &Url) -> Url {
    Url::parse(&url.origin().ascii_serialization()).expect("a web address has an origin")
}

fn public(url: &Url) -> String {
    url.origin().ascii_serialization() + url.path()
}

fn advertised(response: &Response, url: &Url) -> Option<Url> {
    let challenge = response.headers().get(header::WWW_AUTHENTICATE)?;
    advertised_in(challenge.to_str().ok()?, url)
}

fn advertised_in(challenge: &str, url: &Url) -> Option<Url> {
    let (_, rest) = challenge.split_once("resource_metadata=\"")?;
    let metadata = Url::parse(rest.split_once('"')?.0).ok()?;
    (metadata.origin() == url.origin()).then_some(metadata)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_vendor_never_sees_the_secrets_of_a_url_elsewhere() {
        let url = Url::parse("https://u:secret@h.dev/mcp?key=secret").unwrap();
        assert_eq!(public(&url), "https://h.dev/mcp");
        let places = well_known(&url, RESOURCE);
        let places: Vec<_> = places.iter().map(Url::as_str).collect();
        assert_eq!(
            places,
            [
                "https://h.dev/.well-known/oauth-protected-resource/mcp",
                "https://h.dev/.well-known/oauth-protected-resource"
            ]
        );
    }

    #[test]
    fn reads_the_metadata_url_from_the_challenge() {
        let server = Url::parse("https://mcp.example.com/mcp").unwrap();
        let url = "https://mcp.example.com/.well-known/oauth-protected-resource";
        let elsewhere = r#"Bearer resource_metadata="https://evil.example/metadata""#;
        for (challenge, expected) in [
            (format!(r#"Bearer resource_metadata="{url}""#), Some(url)),
            (
                format!(r#"Bearer realm="OAuth", resource_metadata="{url}", scope="read""#),
                Some(url),
            ),
            (r#"Bearer realm="OAuth""#.to_owned(), None),
            (elsewhere.to_owned(), None),
        ] {
            let found = advertised_in(&challenge, &server);
            assert_eq!(found.as_ref().map(Url::as_str), expected);
        }
    }
}
