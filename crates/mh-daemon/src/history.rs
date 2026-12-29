use std::sync::Arc;

use axum::Json;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use mh_core::Hub;
use mh_protocol::history::{AgentActivityResponse, HISTORY_DEFAULT_LIMIT, bound_activity};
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

const MAX_ACTIVITY_FILE_BYTES: u64 = 2 * 1024 * 1024;

fn safe_agent_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
}

pub async fn agent_activity(State(app): State<Arc<App>>, UrlPath(id): UrlPath<String>) -> Response {
    if !safe_agent_id(&id) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let state = app.store.snapshot();
    let Some(agent) = state.agents.agents.iter().find(|a| a.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if agent.is_bot() {
        return Json(AgentActivityResponse {
            agent_id: id,
            tool_calls: Vec::new(),
            thinking: Vec::new(),
            subagents_count: 0,
            revision: 0,
        })
        .into_response();
    }
    let path = app
        .data_dir
        .join("sessions")
        .join(&id)
        .join("activity.json");
    let mut activity = match tokio::fs::metadata(&path).await {
        Ok(meta) if meta.len() <= MAX_ACTIVITY_FILE_BYTES => match tokio::fs::read(&path).await {
            Ok(bytes) => {
                serde_json::from_slice::<AgentActivityResponse>(&bytes).unwrap_or_default()
            }
            Err(_) => AgentActivityResponse::default(),
        },
        _ => AgentActivityResponse::default(),
    };
    activity.agent_id = id.clone();
    activity.subagents_count = state.agents.subagents(&id).count().min(u32::MAX as usize) as u32;
    bound_activity(&mut activity);
    Json(activity).into_response()
}
