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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FsReadError {
    NoDaemon,
    NotFound,
    OutsideAllowed,
    PermissionDenied,
    IsDirectory,
    NotAFile,
    InvalidPath,
    Unreadable(String),
}

#[derive(Deserialize)]
struct ErrorBody {
    code: String,
    error: String,
}

fn percent_encode_query(value: &str) -> String {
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

pub(crate) fn read_from(
    endpoint: Option<Endpoint>,
    path: String,
) -> Result<FsReadFile, FsReadError> {
    let Some(endpoint) = endpoint else {
        return Err(FsReadError::NoDaemon);
    };
    let encoded = percent_encode_query(&path);
    let url = endpoint.url(&format!("/v1/fs/read?path={encoded}"));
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
    if let Ok(body) = serde_json::from_slice::<ErrorBody>(&bytes) {
        return Err(match body.code.as_str() {
            "not_found" => FsReadError::NotFound,
            "outside_allowed" => FsReadError::OutsideAllowed,
            "permission_denied" => FsReadError::PermissionDenied,
            "is_directory" => FsReadError::IsDirectory,
            "not_a_file" => FsReadError::NotAFile,
            "invalid_path" => FsReadError::InvalidPath,
            _ => FsReadError::Unreadable(body.error),
        });
    }
    Err(match status {
        404 => FsReadError::NotFound,
        403 => FsReadError::PermissionDenied,
        400 => FsReadError::InvalidPath,
        _ => FsReadError::Unreadable(format!("HTTP {status}")),
    })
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
}
