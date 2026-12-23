use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use mh_runtime::IngestOutcome;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::App;

const MAX_WEBHOOK_BYTES: usize = 256 * 1024;
const BLOCK_SIZE: usize = 64;

pub fn route(app: Arc<App>) -> Router {
    Router::new()
        .route("/v1/watchers/{id}/events", post(ingest))
        .layer(DefaultBodyLimit::max(MAX_WEBHOOK_BYTES))
        .with_state(app)
}

async fn ingest(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(secret_opt) = app.domains.watcher_secret(&id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "watcher not found" })),
        )
            .into_response();
    };
    if let Some(secret) = secret_opt.as_deref().filter(|s| !s.is_empty())
        && !verify_secret(secret, &headers, &body)
    {
        tracing::warn!(watcher = %id, "rejected unauthorized watcher event");
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "invalid watcher token or signature" })),
        )
            .into_response();
    }
    let payload: Value = if body.is_empty() {
        json!({})
    } else {
        match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(_) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "invalid JSON payload" })),
                )
                    .into_response();
            }
        }
    };
    match app.domains.ingest_watcher(&id, payload) {
        IngestOutcome::Queued { grouped_events } => (
            StatusCode::ACCEPTED,
            Json(json!({ "status": "queued", "grouped_events": grouped_events })),
        )
            .into_response(),
        IngestOutcome::IgnoredDisabled => (
            StatusCode::ACCEPTED,
            Json(json!({ "status": "ignored", "reason": "disabled" })),
        )
            .into_response(),
        IngestOutcome::IgnoredFiltered => (
            StatusCode::ACCEPTED,
            Json(json!({ "status": "ignored", "reason": "filtered" })),
        )
            .into_response(),
        IngestOutcome::NotFound => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "watcher not found" })),
        )
            .into_response(),
    }
}

fn verify_secret(secret: &str, headers: &HeaderMap, body: &[u8]) -> bool {
    let header_str = |name| headers.get(name).and_then(|v| v.to_str().ok());
    if let Some(bearer) = header_str(header::AUTHORIZATION).and_then(|v| v.strip_prefix("Bearer "))
        && ct_eq(bearer.as_bytes(), secret.as_bytes())
    {
        return true;
    }
    if let Some(token) = header_str(header::HeaderName::from_static("x-watcher-token"))
        && ct_eq(token.as_bytes(), secret.as_bytes())
    {
        return true;
    }
    let digest = hmac_sha256_hex(secret.as_bytes(), body);
    if let Some(sig) = header_str(header::HeaderName::from_static("x-hub-signature-256"))
        .and_then(|v| v.strip_prefix("sha256="))
        && ct_eq(sig.to_ascii_lowercase().as_bytes(), digest.as_bytes())
    {
        return true;
    }
    if let Some(sig) = header_str(header::HeaderName::from_static("sentry-hook-signature"))
        && ct_eq(sig.to_ascii_lowercase().as_bytes(), digest.as_bytes())
    {
        return true;
    }
    if let (Some(sig), Some(ts)) = (
        header_str(header::HeaderName::from_static("x-slack-signature"))
            .and_then(|v| v.strip_prefix("v0=")),
        header_str(header::HeaderName::from_static("x-slack-request-timestamp")),
    ) {
        let mut signed = Vec::with_capacity(3 + ts.len() + 1 + body.len());
        signed.extend_from_slice(b"v0:");
        signed.extend_from_slice(ts.as_bytes());
        signed.push(b':');
        signed.extend_from_slice(body);
        let slack_digest = hmac_sha256_hex(secret.as_bytes(), &signed);
        if ct_eq(sig.to_ascii_lowercase().as_bytes(), slack_digest.as_bytes()) {
            return true;
        }
    }
    false
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

fn hmac_sha256_hex(key: &[u8], message: &[u8]) -> String {
    let mut padded = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let hashed = Sha256::digest(key);
        padded[..hashed.len()].copy_from_slice(&hashed);
    } else {
        padded[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= padded[i];
        opad[i] ^= padded[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(message);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    mh_update::hex::encode(&outer.finalize())
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::Request;
    use mh_protocol::connectors::{Command, WatcherConfig, WatcherSource};
    use tower::ServiceExt;

    use super::*;

    #[tokio::test]
    async fn webhook_validates_bearer_token_and_hmac_without_leaking_secret() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::for_test(dir.path());
        app.domains
            .handle(
                mh_core::Sender::Owner,
                mh_protocol::Command::Connectors(Command::UpsertWatcher(Box::new(WatcherConfig {
                    id: "sentry-1".into(),
                    name: "Sentry".into(),
                    enabled: true,
                    source: WatcherSource::Sentry,
                    filter: "level:fatal".into(),
                    debounce_secs: 60,
                    secret: Some("whsec-top-secret".into()),
                    ..WatcherConfig::default()
                }))),
            )
            .await
            .unwrap();
        let router = route(app);
        let body = br#"{"level":"fatal","message":"crash"}"#;

        let bad = Request::post("/v1/watchers/sentry-1/events")
            .header(header::AUTHORIZATION, "Bearer wrong")
            .body(Body::from(&body[..]))
            .unwrap();
        assert_eq!(
            router.clone().oneshot(bad).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );

        let missing = Request::post("/v1/watchers/sentry-1/events")
            .body(Body::from(&body[..]))
            .unwrap();
        assert_eq!(
            router.clone().oneshot(missing).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );

        let sig = format!("sha256={}", hmac_sha256_hex(b"whsec-top-secret", body));
        let ok_hmac = Request::post("/v1/watchers/sentry-1/events")
            .header("x-hub-signature-256", sig)
            .body(Body::from(&body[..]))
            .unwrap();
        let resp = router.clone().oneshot(ok_hmac).await.unwrap();
        assert_eq!(resp.status(), StatusCode::ACCEPTED);

        let ok_bearer = Request::post("/v1/watchers/sentry-1/events")
            .header(header::AUTHORIZATION, "Bearer whsec-top-secret")
            .body(Body::from(&body[..]))
            .unwrap();
        let resp = router.clone().oneshot(ok_bearer).await.unwrap();
        assert_eq!(resp.status(), StatusCode::ACCEPTED);

        let missing_id = Request::post("/v1/watchers/unknown/events")
            .body(Body::from(&body[..]))
            .unwrap();
        assert_eq!(
            router.oneshot(missing_id).await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
    }
}
