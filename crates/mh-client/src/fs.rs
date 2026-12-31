use std::io::Read;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::Endpoint;

const PATIENCE: Duration = Duration::from_secs(30);
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsReadFile {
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
pub struct FsMediaInfo {
    pub path: String,
    pub name: String,
    pub kind: Option<String>,
    pub mime: String,
    pub size: u64,
    pub previewable: bool,
    #[serde(default)]
    pub page_count: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FsReadError {
    NoDaemon,
    NotFound,
    OutsideAllowed,
    PermissionDenied,
    IsDirectory,
    NotAFile,
    InvalidPath,
    UnsupportedMedia,
    TooLarge,
    Unreadable(String),
}

#[derive(Deserialize)]
struct ErrorBody {
    code: String,
    error: String,
}

pub fn percent_encode_query(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        let safe = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if safe {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn fs_media_path(path: &str) -> String {
    format!("/v1/fs/media?path={}", percent_encode_query(path))
}

/// Extension-bearing media URL path (`/v1/fs/media/<safe_name>?path=...`) so native media
/// backends (`AVURLAsset`, GStreamer) can infer the container format directly from the URL path.
pub fn fs_media_stream_path(path: &str) -> String {
    let encoded = percent_encode_query(path);
    let raw_name = path
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("");
    if let Some((_, ext)) = raw_name.rsplit_once('.')
        && !ext.is_empty()
        && ext.len() <= 8
        && ext.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        let mut safe_stem: String = raw_name[..raw_name.len() - ext.len() - 1]
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .take(48)
            .collect();
        if safe_stem.is_empty() {
            safe_stem.push_str("media");
        }
        return format!(
            "/v1/fs/media/{safe_stem}.{}?path={encoded}",
            ext.to_ascii_lowercase()
        );
    }
    format!("/v1/fs/media?path={encoded}")
}

pub fn fs_preview_path(path: &str, page: usize) -> String {
    format!(
        "/v1/fs/preview?path={}&page={}",
        percent_encode_query(path),
        page.max(1)
    )
}

pub fn fs_media_info_path(path: &str) -> String {
    format!("/v1/fs/media/info?path={}", percent_encode_query(path))
}

pub(crate) fn decode_error(status: u16, bytes: &[u8]) -> FsReadError {
    if let Ok(body) = serde_json::from_slice::<ErrorBody>(bytes) {
        return match body.code.as_str() {
            "not_found" => FsReadError::NotFound,
            "outside_allowed" => FsReadError::OutsideAllowed,
            "permission_denied" => FsReadError::PermissionDenied,
            "is_directory" => FsReadError::IsDirectory,
            "not_a_file" => FsReadError::NotAFile,
            "invalid_path" => FsReadError::InvalidPath,
            "unsupported_media" => FsReadError::UnsupportedMedia,
            "too_large" => FsReadError::TooLarge,
            _ => FsReadError::Unreadable(body.error),
        };
    }
    match status {
        404 => FsReadError::NotFound,
        403 => FsReadError::PermissionDenied,
        400 => FsReadError::InvalidPath,
        413 => FsReadError::TooLarge,
        415 => FsReadError::UnsupportedMedia,
        _ => FsReadError::Unreadable(format!("HTTP {status}")),
    }
}

fn fetch_json<T: for<'de> Deserialize<'de>>(
    endpoint: Option<Endpoint>,
    daemon_path: &str,
) -> Result<T, FsReadError> {
    let Some(endpoint) = endpoint else {
        return Err(FsReadError::NoDaemon);
    };
    let url = endpoint.url(daemon_path);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(PATIENCE))
        .timeout_recv_response(Some(PATIENCE))
        .timeout_per_read(Some(PATIENCE))
        .http_status_as_error(false)
        .build()
        .into();
    let response = agent
        .get(&url)
        .header("Authorization", format!("Bearer {}", endpoint.token))
        .call()
        .map_err(|error| FsReadError::Unreadable(error.to_string()))?;
    let status = response.status().as_u16();
    let mut bytes = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(MAX_RESPONSE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| FsReadError::Unreadable(error.to_string()))?;
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err(FsReadError::Unreadable("response too large".to_owned()));
    }
    if (200..300).contains(&status) {
        return serde_json::from_slice(&bytes)
            .map_err(|error| FsReadError::Unreadable(error.to_string()));
    }
    Err(decode_error(status, &bytes))
}

pub(crate) fn read_from(
    endpoint: Option<Endpoint>,
    path: String,
) -> Result<FsReadFile, FsReadError> {
    let encoded = percent_encode_query(&path);
    fetch_json(endpoint, &format!("/v1/fs/read?path={encoded}"))
}

pub(crate) fn media_info_from(
    endpoint: Option<Endpoint>,
    path: String,
) -> Result<FsMediaInfo, FsReadError> {
    fetch_json(endpoint, &fs_media_info_path(&path))
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    fn serve_once(status: &str, body: &str) -> Endpoint {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut req = [0u8; 2048];
            let _ = stream.read(&mut req);
            let _ = stream.write_all(response.as_bytes());
        });
        Endpoint {
            url: format!("http://{addr}"),
            token: "tok".into(),
        }
    }

    #[test]
    fn decodes_success_and_structured_errors() {
        assert_eq!(read_from(None, "/a".into()), Err(FsReadError::NoDaemon));

        let ok = serve_once(
            "200 OK",
            r#"{"path":"/tmp/a.rs","name":"a.rs","size":4,"shown_bytes":4,"total_lines":1,"truncated":false,"binary":false,"content":"hi()\n"}"#,
        );
        let file = read_from(Some(ok), "/tmp/a.rs".into()).unwrap();
        assert_eq!(file.name, "a.rs");
        assert_eq!(file.content, "hi()\n");

        let missing = serve_once(
            "404 Not Found",
            r#"{"code":"not_found","error":"file not found"}"#,
        );
        assert_eq!(
            read_from(Some(missing), "/tmp/missing".into()),
            Err(FsReadError::NotFound)
        );

        let outside = serve_once(
            "403 Forbidden",
            r#"{"code":"outside_allowed","error":"outside"}"#,
        );
        assert_eq!(
            read_from(Some(outside), "/etc/hosts".into()),
            Err(FsReadError::OutsideAllowed)
        );
    }

    #[test]
    fn fs_media_stream_path_preserves_safe_extension() {
        assert_eq!(
            fs_media_stream_path("/Users/fer/demo clip (1).MP4"),
            "/v1/fs/media/democlip1.mp4?path=%2FUsers%2Ffer%2Fdemo%20clip%20%281%29.MP4"
        );
        assert_eq!(
            fs_media_stream_path("/Users/fer/noext"),
            "/v1/fs/media?path=%2FUsers%2Ffer%2Fnoext"
        );
        assert_eq!(
            fs_media_stream_path("/Users/fer/.mov"),
            "/v1/fs/media/media.mov?path=%2FUsers%2Ffer%2F.mov"
        );
    }
}
