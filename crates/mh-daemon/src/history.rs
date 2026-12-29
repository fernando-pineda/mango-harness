use std::sync::Arc;

use axum::Json;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use mh_protocol::history::HISTORY_DEFAULT_LIMIT;
use serde::Deserialize;

use crate::App;

#[derive(Deserialize)]
pub struct PageQuery {
    #[serde(default)]
    before: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

pub async fn chat(State(app): State<Arc<App>>, Query(query): Query<PageQuery>) -> Response {
    let limit = query.limit.unwrap_or(HISTORY_DEFAULT_LIMIT);
    let page = app.store.chat_history_page(query.before.as_deref(), limit);
    Json(page).into_response()
}

pub async fn agent(
    State(app): State<Arc<App>>,
    UrlPath(id): UrlPath<String>,
    Query(query): Query<PageQuery>,
) -> Response {
    let limit = query.limit.unwrap_or(HISTORY_DEFAULT_LIMIT);
    match app
        .store
        .agent_history_page(&id, query.before.as_deref(), limit)
    {
        Some(page) => Json(page).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn group(
    State(app): State<Arc<App>>,
    UrlPath(id): UrlPath<String>,
    Query(query): Query<PageQuery>,
) -> Response {
    let limit = query.limit.unwrap_or(HISTORY_DEFAULT_LIMIT);
    match app
        .store
        .group_history_page(&id, query.before.as_deref(), limit)
    {
        Some(page) => Json(page).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn agent_diff(State(app): State<Arc<App>>, UrlPath(id): UrlPath<String>) -> Response {
    match app.store.agent_diff(&id) {
        Some(diff) => Json(diff).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}
