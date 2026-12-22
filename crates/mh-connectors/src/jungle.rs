use std::sync::Arc;
use std::time::Duration;

use mh_i18n::Text;
use reqwest::{Client, Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

use crate::failed;
use crate::texts;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const REGISTER_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{message}")]
    Api { status: StatusCode, message: String },
    #[error("MCPJungle did not answer: {0}")]
    Transport(#[from] reqwest::Error),
}

impl Error {
    fn is(&self, expected: StatusCode) -> bool {
        matches!(self, Self::Api { status, .. } if *status == expected)
    }

    fn says(&self, texts: [&str; 2]) -> bool {
        let Self::Api { message, .. } = self else {
            return false;
        };
        texts.iter().any(|text| message.contains(text))
    }

    pub fn is_vendor_in_trouble(&self) -> bool {
        self.says(["with status 5", "with status 429"])
    }

    pub fn needs_client(&self) -> bool {
        !self.is_vendor_in_trouble()
            && self.says(["dynamic client registration", "dynamically register"])
    }

    pub fn is_unauthorized(&self) -> bool {
        self.is(StatusCode::UNAUTHORIZED)
    }
}

impl From<Error> for Text {
    fn from(error: Error) -> Self {
        failed(texts::GATEWAY_REFUSED, error)
    }
}

#[derive(Default, Serialize)]
pub struct ServerInput {
    pub name: String,
    pub transport: &'static str,
    pub description: String,
    pub session_mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bearer_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oauth_redirect_uri: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oauth_client_id: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub oauth_scopes: Vec<String>,
}

#[derive(Deserialize)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub enabled: bool,
}

pub enum Registration {
    Done,
    Authorize { session: String, url: Url },
}

#[derive(Deserialize)]
struct RegisterResponse {
    authorization_required: Option<AuthorizationRequired>,
}

#[derive(Deserialize)]
struct AuthorizationRequired {
    session_id: String,
    authorization_url: Url,
}

#[derive(Deserialize)]
pub struct Registered {
    pub name: String,
    #[serde(default)]
    pub url: String,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct Issued {
    access_token: String,
}

#[derive(Deserialize)]
struct Initialized {
    admin_access_token: String,
}

#[derive(Deserialize)]
struct Failure {
    error: String,
}

#[derive(Clone)]
pub struct Jungle {
    http: Client,
    base: Url,
    token: Arc<str>,
}

impl Jungle {
    pub fn new(http: Client, base: Url, token: &str) -> Self {
        Self {
            http,
            base,
            token: token.into(),
        }
    }

    pub fn mcp_url(&self) -> Url {
        self.path(&["mcp"])
    }

    pub async fn healthy(http: &Client, base: &Url) -> bool {
        let mut url = base.clone();
        url.set_path("health");
        let response = http.get(url).timeout(Duration::from_secs(5)).send().await;
        response.is_ok_and(|r| r.status().is_success())
    }

    pub async fn initialize(http: &Client, base: &Url) -> Result<Option<String>, Error> {
        let mut url = base.clone();
        url.set_path("init");
        let response = http
            .post(url)
            .timeout(REQUEST_TIMEOUT)
            .json(&json!({ "mode": "enterprise" }))
            .send()
            .await?;
        if response.status() == StatusCode::BAD_REQUEST {
            return Ok(None);
        }
        let body: Initialized = checked(response).await?.json().await?;
        Ok(Some(body.admin_access_token))
    }

    pub async fn servers(&self) -> Result<Vec<Registered>, Error> {
        self.get(&["servers"], &[]).await
    }

    pub async fn register(&self, input: &ServerInput) -> Result<Registration, Error> {
        let response: RegisterResponse = self
            .send(Method::POST, &["servers"], &[], Some(json!(input)))
            .await?
            .json()
            .await?;
        Ok(match response.authorization_required {
            Some(required) => Registration::Authorize {
                session: required.session_id,
                url: required.authorization_url,
            },
            None => Registration::Done,
        })
    }

    pub async fn complete_authorization(
        &self,
        session: &str,
        code: &str,
        state: &str,
    ) -> Result<(), Error> {
        let path = ["upstream_oauth", "sessions", session, "complete"];
        let body = json!({ "code": code, "state": state });
        self.send(Method::POST, &path, &[], Some(body)).await?;
        Ok(())
    }

    pub async fn deregister(&self, server: &str) -> Result<(), Error> {
        match self
            .send(Method::DELETE, &["servers", server], &[], None)
            .await
        {
            Err(e) if !e.is(StatusCode::NOT_FOUND) => Err(e),
            _ => Ok(()),
        }
    }

    pub async fn tools(&self, server: &str) -> Result<Vec<Tool>, Error> {
        let mut tools: Vec<Tool> = self.get(&["tools"], &[("server", server)]).await?;
        let prefix = canonical(server, "");
        for tool in &mut tools {
            if let Some(name) = tool.name.strip_prefix(&prefix) {
                tool.name = name.to_owned();
            }
        }
        Ok(tools)
    }

    pub async fn set_tool(&self, server: &str, tool: &str, enabled: bool) -> Result<(), Error> {
        let action = if enabled { "enable" } else { "disable" };
        let entity = canonical(server, tool);
        self.send(
            Method::POST,
            &["tools", action],
            &[("entity", &entity)],
            None,
        )
        .await?;
        Ok(())
    }

    pub async fn set_server(&self, server: &str, enabled: bool) -> Result<(), Error> {
        let action = if enabled { "enable" } else { "disable" };
        self.send(Method::POST, &["servers", server, action], &[], None)
            .await?;
        Ok(())
    }

    pub async fn disable_server_tools(&self, server: &str) -> Result<(), Error> {
        let query = [("entity", server)];
        self.send(Method::POST, &["tools", "disable"], &query, None)
            .await?;
        Ok(())
    }

    pub async fn clients(&self) -> Result<Vec<String>, Error> {
        let clients: Vec<Named> = self.get(&["clients"], &[]).await?;
        Ok(clients.into_iter().map(|c| c.name).collect())
    }

    pub async fn create_client(&self, name: &str, servers: &[&str]) -> Result<String, Error> {
        let body = json!({ "name": name, "allow_list": servers });
        let client: Issued = self
            .send(Method::POST, &["clients"], &[], Some(body))
            .await?
            .json()
            .await?;
        Ok(client.access_token)
    }

    pub async fn delete_client(&self, name: &str) -> Result<(), Error> {
        self.send(Method::DELETE, &["clients", name], &[], None)
            .await?;
        Ok(())
    }

    async fn get<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &[(&str, &str)],
    ) -> Result<T, Error> {
        let response = self.send(Method::GET, path, query, None).await?;
        Ok(response.json().await?)
    }

    async fn send(
        &self,
        method: Method,
        path: &[&str],
        query: &[(&str, &str)],
        body: Option<Value>,
    ) -> Result<reqwest::Response, Error> {
        let mut url = self.path(&[&["api", "v0"], path].concat());
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        let mut request = self
            .http
            .request(method, url)
            .bearer_auth(&self.token)
            .timeout(match body {
                Some(_) => REGISTER_TIMEOUT,
                None => REQUEST_TIMEOUT,
            });
        if let Some(body) = body {
            request = request.json(&body);
        }
        checked(request.send().await?).await
    }

    fn path(&self, segments: &[&str]) -> Url {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .expect("the gateway base is an http URL")
            .clear()
            .extend(segments);
        url
    }
}

fn canonical(server: &str, tool: &str) -> String {
    format!("{server}__{tool}")
}

async fn checked(response: reqwest::Response) -> Result<reqwest::Response, Error> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body = response.text().await?;
    let message = serde_json::from_str::<Failure>(&body).map_or(body, |f| f.error);
    Err(Error::Api { status, message })
}
