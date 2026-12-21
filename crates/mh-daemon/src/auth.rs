use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, bail};
use axum::extract::{Query, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use subtle::ConstantTimeEq;

use crate::App;

const MIN_TOKEN_LEN: usize = 32;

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
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)?;
    let token = mh_update::hex::encode(&bytes);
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

pub async fn require_token(State(app): State<Arc<App>>, request: Request, next: Next) -> Response {
    let bearer = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let query = Query::<TokenQuery>::try_from_uri(request.uri()).ok();
    let given = bearer.or(query.as_ref().map(|q| q.token.as_str()));
    let valid = given.is_some_and(|given| given.as_bytes().ct_eq(app.token.as_bytes()).into());
    if valid {
        next.run(request).await
    } else {
        StatusCode::UNAUTHORIZED.into_response()
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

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
