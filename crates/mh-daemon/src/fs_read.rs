use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use mh_core::Hub;
use serde::{Deserialize, Serialize};

use crate::App;

pub const MAX_READ_BYTES: usize = 512 * 1024;
const BINARY_SAMPLE_BYTES: usize = 8192;

#[derive(Deserialize)]
pub struct FsReadQuery {
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsReadResponse {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub shown_bytes: u64,
    pub total_lines: usize,
    pub truncated: bool,
    pub binary: bool,
    pub content: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsReadErrorBody {
    pub code: String,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FsReadError {
    InvalidPath(String),
    NotFound,
    OutsideAllowed,
    PermissionDenied,
    IsDirectory,
    NotAFile,
    Unreadable(String),
}

impl FsReadError {
    fn status_and_code(&self) -> (StatusCode, &'static str, String) {
        match self {
            Self::InvalidPath(msg) => (StatusCode::BAD_REQUEST, "invalid_path", msg.clone()),
            Self::NotFound => (
                StatusCode::NOT_FOUND,
                "not_found",
                "file not found".to_owned(),
            ),
            Self::OutsideAllowed => (
                StatusCode::FORBIDDEN,
                "outside_allowed",
                "path is outside allowed folders".to_owned(),
            ),
            Self::PermissionDenied => (
                StatusCode::FORBIDDEN,
                "permission_denied",
                "permission denied".to_owned(),
            ),
            Self::IsDirectory => (
                StatusCode::BAD_REQUEST,
                "is_directory",
                "path is a directory".to_owned(),
            ),
            Self::NotAFile => (
                StatusCode::BAD_REQUEST,
                "not_a_file",
                "path is not a regular file".to_owned(),
            ),
            Self::Unreadable(msg) => (StatusCode::INTERNAL_SERVER_ERROR, "unreadable", msg.clone()),
        }
    }
}

impl IntoResponse for FsReadError {
    fn into_response(self) -> Response {
        let (status, code, error) = self.status_and_code();
        (
            status,
            Json(FsReadErrorBody {
                code: code.to_owned(),
                error,
            }),
        )
            .into_response()
    }
}

fn expand_root(raw: &str, home: Option<&Path>) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == "~" {
        return home.map(Path::to_path_buf);
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        return home.map(|h| h.join(rest));
    }
    let path = PathBuf::from(trimmed);
    path.is_absolute().then_some(path)
}

fn collect_allowed_roots(app: &App) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let home = std::env::home_dir();
    if let Some(h) = &home
        && let Ok(canon) = std::fs::canonicalize(h)
    {
        roots.push(canon);
    }
    if let Ok(canon) = std::fs::canonicalize(&app.data_dir)
        && !roots.contains(&canon)
    {
        roots.push(canon);
    }
    let projects = app.hub.snapshot().settings.projects;
    for project in projects {
        if let Some(expanded) = expand_root(&project.path, home.as_deref())
            && let Ok(canon) = std::fs::canonicalize(&expanded)
            && !roots.contains(&canon)
        {
            roots.push(canon);
        }
    }
    roots
}

fn looks_binary(bytes: &[u8]) -> bool {
    let sample_len = bytes.len().min(BINARY_SAMPLE_BYTES);
    let sample = &bytes[..sample_len];
    if sample.contains(&0) {
        return true;
    }
    if sample.is_empty() {
        return false;
    }
    let suspicious = sample
        .iter()
        .filter(|&&b| (b < 0x09) || (b > 0x0d && b < 0x20) || b == 0x7f)
        .count();
    suspicious * 10 > sample.len()
}

fn decode_utf8_prefix(bytes: &[u8], truncated: bool) -> Option<String> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Some(text.to_owned()),
        Err(err) => {
            if truncated && err.error_len().is_none() {
                let valid = &bytes[..err.valid_up_to()];
                std::str::from_utf8(valid).ok().map(str::to_owned)
            } else {
                None
            }
        }
    }
}

pub fn read_file_within(
    raw_path: &str,
    allowed_roots: &[PathBuf],
    max_bytes: usize,
) -> Result<FsReadResponse, FsReadError> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(FsReadError::InvalidPath("path is empty or invalid".into()));
    }
    let requested = Path::new(trimmed);
    if !requested.is_absolute() {
        return Err(FsReadError::InvalidPath("path must be absolute".to_owned()));
    }

    let canonical = std::fs::canonicalize(requested).map_err(|error| match error.kind() {
        ErrorKind::NotFound => FsReadError::NotFound,
        ErrorKind::PermissionDenied => FsReadError::PermissionDenied,
        _ => FsReadError::Unreadable(error.to_string()),
    })?;

    if !allowed_roots.iter().any(|root| canonical.starts_with(root)) {
        return Err(FsReadError::OutsideAllowed);
    }

    let meta = std::fs::metadata(&canonical).map_err(|error| match error.kind() {
        ErrorKind::NotFound => FsReadError::NotFound,
        ErrorKind::PermissionDenied => FsReadError::PermissionDenied,
        _ => FsReadError::Unreadable(error.to_string()),
    })?;

    if meta.is_dir() {
        return Err(FsReadError::IsDirectory);
    }
    if !meta.is_file() {
        return Err(FsReadError::NotAFile);
    }

    let size = meta.len();
    let name = canonical
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned)
        .unwrap_or_else(|| canonical.display().to_string());
    let path_str = canonical.display().to_string();

    let file = std::fs::File::open(&canonical).map_err(|error| match error.kind() {
        ErrorKind::NotFound => FsReadError::NotFound,
        ErrorKind::PermissionDenied => FsReadError::PermissionDenied,
        _ => FsReadError::Unreadable(error.to_string()),
    })?;

    let mut buffer = Vec::new();
    let limit = (max_bytes as u64).saturating_add(1);
    file.take(limit)
        .read_to_end(&mut buffer)
        .map_err(|error| match error.kind() {
            ErrorKind::PermissionDenied => FsReadError::PermissionDenied,
            _ => FsReadError::Unreadable(error.to_string()),
        })?;

    let truncated = buffer.len() > max_bytes;
    let slice = if truncated {
        &buffer[..max_bytes]
    } else {
        &buffer[..]
    };

    if looks_binary(slice) {
        return Ok(FsReadResponse {
            path: path_str,
            name,
            size,
            shown_bytes: 0,
            total_lines: 0,
            truncated: false,
            binary: true,
            content: String::new(),
        });
    }

    let Some(content) = decode_utf8_prefix(slice, truncated) else {
        return Ok(FsReadResponse {
            path: path_str,
            name,
            size,
            shown_bytes: 0,
            total_lines: 0,
            truncated: false,
            binary: true,
            content: String::new(),
        });
    };

    let shown_bytes = content.len() as u64;
    let total_lines = if content.is_empty() {
        0
    } else {
        content.lines().count()
    };

    Ok(FsReadResponse {
        path: path_str,
        name,
        size,
        shown_bytes,
        total_lines,
        truncated,
        binary: false,
        content,
    })
}

pub async fn read_file(State(app): State<Arc<App>>, Query(query): Query<FsReadQuery>) -> Response {
    let roots = collect_allowed_roots(&app);
    let path = query.path;
    let result =
        tokio::task::spawn_blocking(move || read_file_within(&path, &roots, MAX_READ_BYTES)).await;
    match result {
        Ok(Ok(file)) => Json(file).into_response(),
        Ok(Err(error)) => error.into_response(),
        Err(error) => FsReadError::Unreadable(error.to_string()).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use axum::body::Body;
    use axum::http::{Request, header};
    use tempfile::tempdir;
    use tower::ServiceExt;

    use super::*;

    #[test]
    fn reads_text_file_inside_allowed_root() {
        let dir = tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let file = root.join("sample.rs");
        std::fs::write(&file, "fn main() {\n    println!(\"hi\");\n}\n").unwrap();

        let res = read_file_within(file.to_str().unwrap(), &[root], MAX_READ_BYTES).unwrap();
        assert_eq!(res.name, "sample.rs");
        assert!(!res.binary);
        assert!(!res.truncated);
        assert_eq!(res.total_lines, 3);
        assert_eq!(res.content, "fn main() {\n    println!(\"hi\");\n}\n");
    }

    #[test]
    fn rejects_relative_empty_and_missing_paths() {
        let dir = tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        assert!(matches!(
            read_file_within("", std::slice::from_ref(&root), MAX_READ_BYTES),
            Err(FsReadError::InvalidPath(_))
        ));
        assert!(matches!(
            read_file_within("src/lib.rs", std::slice::from_ref(&root), MAX_READ_BYTES),
            Err(FsReadError::InvalidPath(_))
        ));
        assert!(matches!(
            read_file_within(
                root.join("nope.rs").to_str().unwrap(),
                std::slice::from_ref(&root),
                MAX_READ_BYTES
            ),
            Err(FsReadError::NotFound)
        ));
    }

    #[test]
    fn rejects_paths_and_symlinks_outside_allowed_roots() {
        let allowed = tempdir().unwrap();
        let outside = tempdir().unwrap();
        let allowed_root = std::fs::canonicalize(allowed.path()).unwrap();
        let outside_file = outside.path().join("secret.txt");
        std::fs::write(&outside_file, "secret").unwrap();

        assert_eq!(
            read_file_within(
                outside_file.to_str().unwrap(),
                std::slice::from_ref(&allowed_root),
                MAX_READ_BYTES
            ),
            Err(FsReadError::OutsideAllowed)
        );

        let escape_link = allowed_root.join("escape.txt");
        symlink(&outside_file, &escape_link).unwrap();
        assert_eq!(
            read_file_within(
                escape_link.to_str().unwrap(),
                std::slice::from_ref(&allowed_root),
                MAX_READ_BYTES
            ),
            Err(FsReadError::OutsideAllowed)
        );

        let safe_target = allowed_root.join("inner.txt");
        std::fs::write(&safe_target, "ok").unwrap();
        let safe_link = allowed_root.join("safe.txt");
        symlink(&safe_target, &safe_link).unwrap();
        let res = read_file_within(
            safe_link.to_str().unwrap(),
            std::slice::from_ref(&allowed_root),
            MAX_READ_BYTES,
        )
        .unwrap();
        assert_eq!(res.content, "ok");
    }

    #[test]
    fn rejects_directories_and_detects_binary_files() {
        let dir = tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        assert_eq!(
            read_file_within(
                root.to_str().unwrap(),
                std::slice::from_ref(&root),
                MAX_READ_BYTES
            ),
            Err(FsReadError::IsDirectory)
        );

        let bin = root.join("image.png");
        std::fs::write(&bin, [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00]).unwrap();
        let res = read_file_within(
            bin.to_str().unwrap(),
            std::slice::from_ref(&root),
            MAX_READ_BYTES,
        )
        .unwrap();
        assert!(res.binary);
        assert!(res.content.is_empty());
        assert_eq!(res.size, 9);
    }

    #[test]
    fn truncates_large_utf8_files_cleanly_at_char_boundary() {
        let dir = tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let file = root.join("big.txt");
        // Each 'ñ' is 2 bytes; cap at 5 bytes so byte 5 splits a character.
        std::fs::write(&file, "ññññ").unwrap();
        let res = read_file_within(file.to_str().unwrap(), &[root], 5).unwrap();
        assert!(!res.binary);
        assert!(res.truncated);
        assert_eq!(res.size, 8);
        assert_eq!(res.content, "ññ");
        assert_eq!(res.shown_bytes, 4);
    }

    #[tokio::test]
    async fn endpoint_requires_owner_auth_and_blocks_agents() {
        let dir = tempdir().unwrap();
        let app = App::for_test(dir.path());
        let file = dir.path().join("hello.rs");
        std::fs::write(&file, "pub fn hi() {}\n").unwrap();
        let encoded: String = form_urlencoded::Serializer::new(String::new())
            .append_pair("path", file.to_str().unwrap())
            .finish();
        let uri = format!("/v1/fs/read?{encoded}");

        let make_router = || {
            let feed = dir.path().join("feed");
            crate::router(&app, &feed)
        };

        let unauth = Request::builder()
            .uri(&uri)
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let resp = make_router().oneshot(unauth).await.unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        let agent_token = app.hub.issue_agent_token("builder-1").unwrap();
        let agent_req = Request::builder()
            .uri(&uri)
            .header(header::AUTHORIZATION, format!("Bearer {agent_token}"))
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let resp = make_router().oneshot(agent_req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);

        let owner_req = Request::builder()
            .uri(&uri)
            .header(header::AUTHORIZATION, "Bearer owner")
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let resp = make_router().oneshot(owner_req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let parsed: FsReadResponse = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(parsed.name, "hello.rs");
        assert_eq!(parsed.content, "pub fn hi() {}\n");
    }
}
