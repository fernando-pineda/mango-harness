use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use mh_core::Hub;
use mh_protocol::UnixMs;
use mh_protocol::envelope::ClientKind;
use mh_protocol::settings::Device;
use serde::{Deserialize, Serialize};

use crate::App;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DaemonHostInfo {
    pub hostname: String,
    pub os: String,
    pub arch: String,
    pub build: String,
    pub addrs: Vec<String>,
    pub public_url: Option<String>,
    pub data_dir: String,
    pub started_at: UnixMs,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConnectedClient {
    pub client_id: String,
    pub kind: ClientKind,
    pub device: Option<String>,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MachinesResponse {
    pub daemon: DaemonHostInfo,
    pub clients: Vec<ConnectedClient>,
    pub devices: Vec<Device>,
}

#[derive(Deserialize)]
pub struct FsListQuery {
    pub path: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FsListResponse {
    pub home: String,
    pub path: String,
    pub parent: Option<String>,
    pub folders: Vec<String>,
}

fn host_name() -> String {
    if let Ok(name) = std::env::var("HOSTNAME")
        && !name.trim().is_empty()
    {
        return name.trim().to_owned();
    }
    if let Ok(name) = std::fs::read_to_string("/etc/hostname")
        && !name.trim().is_empty()
    {
        return name.trim().to_owned();
    }
    std::process::Command::new("hostname")
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "localhost".to_owned())
}

pub async fn machines(State(app): State<Arc<App>>) -> Json<MachinesResponse> {
    let devices = app.hub.snapshot().settings.devices;
    let clients = app
        .hub
        .presence()
        .into_iter()
        .map(|p| ConnectedClient {
            client_id: p.client_id,
            kind: p.client,
            device: p.device,
            active: p.active,
        })
        .collect();
    Json(MachinesResponse {
        daemon: DaemonHostInfo {
            hostname: host_name(),
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            build: app.build.clone(),
            addrs: app
                .bound_addrs()
                .into_iter()
                .map(|addr| addr.to_string())
                .collect(),
            public_url: app.effective_public_url(),
            data_dir: app.data_dir.display().to_string(),
            started_at: app.started_at,
        },
        clients,
        devices,
    })
}

fn expand_dir(raw: Option<&str>, home: &Path) -> PathBuf {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return home.to_path_buf();
    };
    if trimmed == "~" {
        return home.to_path_buf();
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        return home.join(rest);
    }
    PathBuf::from(trimmed)
}

fn existing_dir(mut path: PathBuf, home: &Path) -> PathBuf {
    loop {
        if path.is_dir() {
            return std::fs::canonicalize(&path).unwrap_or(path);
        }
        if !path.pop() {
            return std::fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
        }
    }
}

pub async fn fs_list(Query(query): Query<FsListQuery>) -> Response {
    let home = std::env::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    let target = expand_dir(query.path.as_deref(), &home);
    let resolved = existing_dir(target, &home);
    let entries = match std::fs::read_dir(&resolved) {
        Ok(entries) => entries,
        Err(error) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": error.to_string() })),
            )
                .into_response();
        }
    };
    let mut folders = Vec::new();
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let is_dir = file_type.is_dir()
            || (file_type.is_symlink()
                && std::fs::metadata(entry.path()).is_ok_and(|m| m.is_dir()));
        if !is_dir {
            continue;
        }
        if let Ok(name) = entry.file_name().into_string() {
            folders.push(name);
        }
    }
    folders.sort_by_key(|a| a.to_ascii_lowercase());
    let parent = resolved
        .parent()
        .map(|p| p.display().to_string())
        .filter(|p| p != &resolved.display().to_string());
    Json(FsListResponse {
        home: home.display().to_string(),
        path: resolved.display().to_string(),
        parent,
        folders,
    })
    .into_response()
}
