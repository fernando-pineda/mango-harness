use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde_json::json;

use crate::App;
use crate::auth::Caller;

pub async fn list(State(app): State<std::sync::Arc<App>>) -> Response {
    let data_dir = app.data_dir.clone();
    match tokio::task::spawn_blocking(move || mh_runtime::live_sessions(&data_dir)).await {
        Ok(sessions) => Json(sessions).into_response(),
        Err(error) => {
            tracing::error!(%error, "cannot list live sessions");
            (StatusCode::INTERNAL_SERVER_ERROR, "cannot list sessions").into_response()
        }
    }
}

pub async fn stop_one(
    State(app): State<std::sync::Arc<App>>,
    Extension(caller): Extension<Caller>,
    Path(key): Path<String>,
) -> Response {
    if matches!(caller, Caller::Agent { .. }) {
        return (StatusCode::FORBIDDEN, "only the owner can stop sessions").into_response();
    }
    if !safe_key(&key) {
        return (StatusCode::BAD_REQUEST, "invalid session key").into_response();
    }
    let data_dir = app.data_dir.clone();
    let key_c = key.clone();
    match tokio::task::spawn_blocking(move || mh_runtime::stop_session(&data_dir, &key_c)).await {
        Ok(stopped) => Json(json!({ "key": key, "stopped": stopped })).into_response(),
        Err(error) => {
            tracing::error!(%error, key, "cannot stop session");
            (StatusCode::INTERNAL_SERVER_ERROR, "cannot stop session").into_response()
        }
    }
}

pub async fn stop_all(
    State(app): State<std::sync::Arc<App>>,
    Extension(caller): Extension<Caller>,
) -> Response {
    if matches!(caller, Caller::Agent { .. }) {
        return (StatusCode::FORBIDDEN, "only the owner can stop sessions").into_response();
    }
    let data_dir = app.data_dir.clone();
    match tokio::task::spawn_blocking(move || mh_runtime::stop_all_sessions(&data_dir)).await {
        Ok(stopped) => Json(json!({ "stopped": stopped })).into_response(),
        Err(error) => {
            tracing::error!(%error, "cannot stop all sessions");
            (StatusCode::INTERNAL_SERVER_ERROR, "cannot stop sessions").into_response()
        }
    }
}

pub async fn restart(
    State(app): State<std::sync::Arc<App>>,
    Extension(caller): Extension<Caller>,
) -> Response {
    if matches!(caller, Caller::Agent { .. }) {
        return (
            StatusCode::FORBIDDEN,
            "only the owner can restart the daemon",
        )
            .into_response();
    }
    let exe = match std::env::current_exe() {
        Ok(exe) => mh_update::launch_path(exe),
        Err(error) => {
            tracing::error!(%error, "cannot determine daemon executable");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                "cannot determine daemon executable",
            )
                .into_response();
        }
    };
    *app.restart_exe.lock().await = Some(exe.clone());
    let app_c = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(25)).await;
        app_c.restart.cancel();
    });
    Json(json!({
        "restarting": true,
        "exe": exe.display().to_string(),
    }))
    .into_response()
}

fn safe_key(key: &str) -> bool {
    !key.is_empty()
        && !key.starts_with('.')
        && key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}
