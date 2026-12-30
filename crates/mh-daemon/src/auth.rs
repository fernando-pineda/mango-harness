use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, bail};
use axum::extract::{ConnectInfo, Query, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use mh_core::Sender;
use mh_protocol::AgentId;
use mh_store::StoreError;
use mh_update::hex;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::App;
use crate::sockets::Connection;

const MIN_TOKEN_LEN: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Caller {
    Owner,
    Device(String),
    Agent { id: AgentId, grant: u64 },
}

impl Caller {
    pub fn sender(&self) -> Sender {
        match self {
            Self::Owner | Self::Device(_) => Sender::Owner,
            Self::Agent { id, .. } => Sender::Agent(id.clone()),
        }
    }
}

#[derive(Deserialize)]
struct TokenQuery {
    token: String,
}

pub fn load_or_create_token(path: &Path) -> anyhow::Result<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let token = text.trim();
            let safe = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
            if token.len() < MIN_TOKEN_LEN || !token.chars().all(safe) {
                bail!(
                    "{} must hold at least {MIN_TOKEN_LEN} letters or digits",
                    path.display()
                );
            }
            Ok(token.into())
        }
        Err(error) if error.kind() == ErrorKind::NotFound => create_token(path),
        Err(error) => Err(error).with_context(|| format!("cannot read {}", path.display())),
    }
}

fn create_token(path: &Path) -> anyhow::Result<String> {
    let token = random_hex::<32>()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("cannot create {}", path.display()))?
        .write_all(token.as_bytes())?;
    Ok(token)
}

pub fn random_hex<const BYTES: usize>() -> anyhow::Result<String> {
    let mut bytes = [0; BYTES];
    getrandom::fill(&mut bytes)?;
    Ok(hex::encode(&bytes))
}

pub fn token_hash(token: &str) -> String {
    hex::encode(&Sha256::digest(token))
}

fn parse_bearer_token(value: &str) -> Option<&str> {
    let prefix = value.get(..7)?;
    prefix
        .eq_ignore_ascii_case("bearer ")
        .then_some(&value[7..])
}

pub async fn require_token(
    State(app): State<Arc<App>>,
    ConnectInfo(connection): ConnectInfo<Connection>,
    mut request: Request,
    next: Next,
) -> Response {
    let bearer = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(parse_bearer_token);
    let query = Query::<TokenQuery>::try_from_uri(request.uri()).ok();
    let given = bearer.or(query.as_ref().map(|q| q.token.as_str()));
    match given
        .map(|given| admit(&app, given, &connection))
        .transpose()
    {
        Ok(Some(Some(caller))) => {
            request.extensions_mut().insert(caller.sender());
            request.extensions_mut().insert(caller);
            tokio::select! {
                response = next.run(request) => response,
                () = connection.is_cut() => StatusCode::UNAUTHORIZED.into_response(),
            }
        }
        Ok(_) => StatusCode::UNAUTHORIZED.into_response(),
        Err(error) => {
            tracing::error!(%error, "cannot check a token");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

fn admit(app: &App, token: &str, connection: &Connection) -> Result<Option<Caller>, StoreError> {
    let caller = if token.as_bytes().ct_eq(app.token.as_bytes()).into() {
        Caller::Owner
    } else if let Some(agent) = app.hub.agent_with_token(token) {
        agent
    } else {
        match app.store.device_with_token(&token_hash(token))? {
            Some(device) => Caller::Device(device),
            None => return Ok(None),
        }
    };
    app.hub.sockets.assign(&caller, connection);
    Ok(app.allows(&caller)?.then_some(caller))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use axum::body::{Body, to_bytes};
    use axum::extract::connect_info::MockConnectInfo;
    use axum::middleware::from_fn_with_state;
    use axum::routing::get;
    use axum::{Extension, Router};
    use mh_core::Hub;
    use tower::ServiceExt;

    use super::*;

    #[tokio::test]
    async fn a_route_reads_who_asks_from_the_request() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::for_test(dir.path());
        let who = |Extension(sender): Extension<Sender>| async move { format!("{sender:?}") };
        let routes = Router::new()
            .route("/v1/who", get(who))
            .layer(from_fn_with_state(app.clone(), require_token))
            .layer(MockConnectInfo(Connection::new()));
        let token = app.hub.issue_agent_token("nico").unwrap();
        for (token, sender) in [
            ("owner", Sender::Owner),
            (token.as_str(), Sender::Agent("nico".into())),
        ] {
            let request =
                Request::get("/v1/who").header("Authorization", format!("Bearer {token}"));
            let request = request.body(Body::empty()).unwrap();
            let response = routes.clone().oneshot(request).await.unwrap();
            let body = to_bytes(response.into_body(), 1024).await.unwrap();
            assert_eq!(body, format!("{sender:?}"));
        }
    }

    #[tokio::test]
    async fn bearer_scheme_is_case_insensitive_and_rejects_invalid_prefixes() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::for_test(dir.path());
        let who = |Extension(sender): Extension<Sender>| async move { format!("{sender:?}") };
        let routes = Router::new()
            .route("/v1/who", get(who))
            .layer(from_fn_with_state(app.clone(), require_token))
            .layer(MockConnectInfo(Connection::new()));

        for header_val in [
            "Bearer owner",
            "bearer owner",
            "BEARER owner",
            "BeArEr owner",
        ] {
            let request = Request::get("/v1/who")
                .header(header::AUTHORIZATION, header_val)
                .body(Body::empty())
                .unwrap();
            let response = routes.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{header_val}");
            let body = to_bytes(response.into_body(), 1024).await.unwrap();
            assert_eq!(body, "Owner", "{header_val}");
        }

        for bad in [
            "Basic owner",
            "Token owner",
            "Bearerowner",
            "Bearer",
            "Bearer ",
            "bearer",
            "",
        ] {
            let request = Request::get("/v1/who")
                .header(header::AUTHORIZATION, bad)
                .body(Body::empty())
                .unwrap();
            let response = routes.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{bad:?}");
        }

        assert_eq!(parse_bearer_token("éééééé"), None);
    }

    #[test]
    fn the_token_is_created_once_and_private() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mango-harness/token");
        let token = load_or_create_token(&path).unwrap();
        assert_eq!(token.len(), 64);
        assert_eq!(load_or_create_token(&path).unwrap(), token);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn an_empty_or_short_token_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("token");
        for text in ["", "\n", "short"] {
            std::fs::write(&path, text).unwrap();
            assert!(load_or_create_token(&path).is_err());
        }
    }
}
