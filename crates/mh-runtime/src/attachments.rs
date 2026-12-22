use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path as UrlPath, Request, State};
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, RequestExt, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use http_body_util::{BodyExt, LengthLimitError};
use infer::MatcherType;
use mh_protocol::chat::{Attachment, AttachmentKind};
use mime_guess::Mime;
use percent_encoding::percent_decode;
use serde_json::{Value, json};
use tempfile::NamedTempFile;
use tokio::io::AsyncWriteExt;
use tower_http::services::ServeFile;

use crate::error::{Refusal, failed};
use crate::git::{Env, run};
use crate::host::Host;
use crate::thread::write_atomic;
use crate::{now_ms, random};

const MAX_BYTES: usize = 256 << 20;
const MAX_INLINE_BYTES: u64 = 5 << 20;
const MAX_INLINE_TOTAL: u64 = 20 << 20;
const INLINE: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];
const HEAD_BYTES: usize = 8 << 10;
const MAX_ID_CHARS: usize = 64;
const MAX_EXTENSION_CHARS: usize = 8;
const MAX_NAME_CHARS: usize = 200;
const NAMELESS: &str = "attachment";
const FILENAME: HeaderName = HeaderName::from_static("x-filename");
const NEVER_CHANGES: &str = "private, max-age=31536000, immutable";
const THUMB_LIMIT: Duration = Duration::from_secs(30);
const THUMB_STARTS: [&str; 2] = ["00:00:00.5", "0"];

pub(crate) fn routes(host: Arc<Host>) -> Router {
    Router::new()
        .route("/v1/chat/attachments", post(upload))
        .route("/v1/chat/attachments/{id}", get(download))
        .route("/v1/chat/attachments/{id}/thumb", get(thumb))
        .layer(DefaultBodyLimit::max(MAX_BYTES))
        .with_state(host)
}

fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join("chat").join("attachments")
}

fn beside(file: &Path, suffix: &str) -> PathBuf {
    let mut path = file.as_os_str().to_owned();
    path.push(suffix);
    path.into()
}

fn sidecar(file: &Path) -> PathBuf {
    beside(file, ".json")
}

fn is_plain(part: &str) -> bool {
    !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn is_id(id: &str) -> bool {
    let (stem, extension) = id.split_once('.').unwrap_or((id, "none"));
    id.len() <= MAX_ID_CHARS && is_plain(stem) && is_plain(extension)
}

fn new_id(name: &str, head: &[u8]) -> String {
    let named = Path::new(name).extension().and_then(OsStr::to_str);
    let named = named.filter(|it| is_plain(it) && it.len() <= MAX_EXTENSION_CHARS);
    let seen = || infer::get(head).map(|kind| kind.extension());
    let stem = format!("{:x}{:08x}{:08x}", now_ms(), random(), random());
    match named.or_else(seen) {
        Some(extension) => format!("{stem}.{}", extension.to_ascii_lowercase()),
        None => stem,
    }
}

fn file_name(given: &[u8]) -> String {
    let given = percent_decode(given).decode_utf8_lossy();
    let last = given.rsplit(['/', '\\']).next().unwrap_or_default();
    let shown: String = last.chars().filter(|c| !c.is_control()).collect();
    let name: String = shown.trim().chars().take(MAX_NAME_CHARS).collect();
    match name.as_str() {
        "" | "." | ".." => NAMELESS.to_owned(),
        _ => name,
    }
}

fn mime_of(declared: Option<Mime>, name: &str, head: &[u8]) -> Mime {
    let vague = |mime: &Mime| mime.essence_str() == mime_guess::mime::APPLICATION_OCTET_STREAM;
    if let Some(declared) = declared.filter(|mime| !vague(mime)) {
        return declared;
    }
    let seen = infer::get(head);
    let is_media = |kind: &infer::Type| {
        use MatcherType::{Audio, Image, Video};
        matches!(kind.matcher_type(), Image | Video | Audio)
    };
    let parsed = |kind: infer::Type| kind.mime_type().parse().ok();
    seen.filter(is_media)
        .and_then(parsed)
        .or_else(|| mime_guess::from_path(name).first())
        .or_else(|| seen.and_then(parsed))
        .unwrap_or(mime_guess::mime::APPLICATION_OCTET_STREAM)
}

fn unread(error: axum::Error) -> Refusal {
    let first: &(dyn std::error::Error + 'static) = &error;
    let mut causes = std::iter::successors(Some(first), |error| error.source());
    if causes.any(|cause| cause.is::<LengthLimitError>()) {
        return Refusal::LargeFile;
    }
    failed(error)
}

async fn store(
    dir: &Path,
    name: String,
    declared: Option<Mime>,
    mut body: Body,
) -> Result<Attachment, Refusal> {
    std::fs::create_dir_all(dir).map_err(failed)?;
    let (file, staged) = NamedTempFile::new_in(dir).map_err(failed)?.into_parts();
    let mut file = tokio::fs::File::from_std(file);
    let mut head = Vec::new();
    let mut size = 0;
    while let Some(frame) = body.frame().await {
        let Ok(chunk) = frame.map_err(unread)?.into_data() else {
            continue;
        };
        let missing = HEAD_BYTES - head.len();
        head.extend_from_slice(&chunk[..chunk.len().min(missing)]);
        size += chunk.len() as u64;
        file.write_all(&chunk).await.map_err(failed)?;
    }
    if size == 0 {
        return Err(Refusal::EmptyFile);
    }
    file.flush().await.map_err(failed)?;
    file.sync_all().await.map_err(failed)?;

    let mime = mime_of(declared, &name, &head).to_string();
    let id = new_id(&name, &head);
    let attachment = Attachment {
        kind: AttachmentKind::of(&mime),
        path: format!("/v1/chat/attachments/{id}"),
        id,
        name,
        mime,
        size,
    };
    let kept = dir.join(&attachment.id);
    let details = serde_json::to_vec(&attachment).map_err(failed)?;
    staged.persist_noclobber(&kept).map_err(failed)?;
    write_atomic(&sidecar(&kept), &details).map_err(failed)?;
    Ok(attachment)
}

pub(crate) fn resolve(data_dir: &Path, id: &str) -> Result<Attachment, Refusal> {
    if !is_id(id) {
        return Err(Refusal::NoAttachment);
    }
    let file = folder(data_dir).join(id);
    let details = std::fs::read(sidecar(&file)).map_err(|_| Refusal::NoAttachment)?;
    if !file.is_file() {
        return Err(Refusal::NoAttachment);
    }
    serde_json::from_slice(&details).map_err(failed)
}

pub(crate) fn list(data_dir: &Path, attachments: &[Attachment]) -> String {
    let folder = folder(data_dir);
    let lines = attachments.iter().map(|it| {
        let path = folder.join(&it.id);
        format!(
            "\n- {} (mime: {}, size: {} bytes, path: {})",
            it.name,
            it.mime,
            it.size,
            path.display()
        )
    });
    format!("Attached files:{}", lines.collect::<String>())
}

pub(crate) async fn image_blocks(data_dir: &Path, attachments: &[Attachment]) -> Vec<Value> {
    let folder = folder(data_dir);
    let mut left = MAX_INLINE_TOTAL;
    let mut blocks = Vec::new();
    for image in attachments {
        let fits = image.size <= MAX_INLINE_BYTES.min(left);
        if image.kind != AttachmentKind::Image || !fits {
            continue;
        }
        let bytes = match tokio::fs::read(folder.join(&image.id)).await {
            Ok(bytes) => bytes,
            Err(error) => {
                tracing::warn!(%error, id = image.id, "cannot read an attached image");
                continue;
            }
        };
        let seen = infer::get(&bytes).map(|kind| kind.mime_type());
        if let Some(mime) = seen.filter(|mime| INLINE.contains(mime)) {
            left -= image.size;
            let data = STANDARD.encode(bytes);
            blocks.push(json!({ "type": "image", "mimeType": mime, "data": data }));
        }
    }
    blocks
}

async fn upload(State(host): State<Arc<Host>>, request: Request) -> Response {
    let headers = request.headers();
    let name = headers.get(FILENAME).map(HeaderValue::as_bytes);
    let name = file_name(name.unwrap_or_default());
    let declared = headers.get(header::CONTENT_TYPE);
    let declared = declared.and_then(|mime| mime.to_str().ok()?.parse().ok());
    let dir = folder(&host.ctx.data_dir);
    match store(&dir, name, declared, request.into_limited_body()).await {
        Ok(attachment) => (StatusCode::CREATED, Json(attachment)).into_response(),
        Err(refusal) => {
            let status = match refusal {
                Refusal::EmptyFile => StatusCode::BAD_REQUEST,
                Refusal::LargeFile => StatusCode::PAYLOAD_TOO_LARGE,
                _ => StatusCode::INTERNAL_SERVER_ERROR,
            };
            let reason = refusal.into_error(host.ctx.hub.lang()).to_string();
            (status, reason).into_response()
        }
    }
}

async fn download(
    State(host): State<Arc<Host>>,
    UrlPath(id): UrlPath<String>,
    request: Request,
) -> Response {
    match resolve(&host.ctx.data_dir, &id) {
        Ok(found) => {
            let file = folder(&host.ctx.data_dir).join(id);
            serve(&file, &found.mime, request).await
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn thumb(
    State(host): State<Arc<Host>>,
    UrlPath(id): UrlPath<String>,
    request: Request,
) -> Response {
    let Ok(found) = resolve(&host.ctx.data_dir, &id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let file = folder(&host.ctx.data_dir).join(id);
    match found.kind {
        AttachmentKind::Image => serve(&file, &found.mime, request).await,
        AttachmentKind::Video => match poster(&file, host.env().await).await {
            Ok(poster) => serve(&poster, "image/jpeg", request).await,
            Err(reason) => {
                tracing::warn!(reason, id = found.id, "a video has no thumbnail");
                StatusCode::NOT_FOUND.into_response()
            }
        },
        AttachmentKind::File => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn serve(file: &Path, mime: &str, request: Request) -> Response {
    let mime = mime.parse();
    let mime = mime.unwrap_or(mime_guess::mime::APPLICATION_OCTET_STREAM);
    let headers = [
        (header::CACHE_CONTROL, NEVER_CHANGES),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CONTENT_SECURITY_POLICY, "sandbox"),
    ];
    let served = ServeFile::new_with_mime(file, &mime).try_call(request);
    match served.await {
        Ok(response) => (headers, response.map(Body::new)).into_response(),
        Err(error) => {
            tracing::error!(%error, "cannot serve an attachment");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

async fn poster(video: &Path, env: Env<'_>) -> Result<PathBuf, String> {
    let kept = beside(video, ".thumb.jpg");
    if kept.is_file() {
        return Ok(kept);
    }
    let dir = video.parent().ok_or("the video has no folder")?;
    let staged = tempfile::Builder::new()
        .suffix(".jpg")
        .tempfile_in(dir)
        .map_err(|error| error.to_string())?
        .into_temp_path();
    let (input, output) = (video.to_string_lossy(), staged.to_string_lossy());
    let mut reason = "ffmpeg found no frame".to_owned();
    for start in THUMB_STARTS {
        let args = [
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-protocol_whitelist",
            "file",
            "-ss",
            start,
            "-i",
            &input,
            "-vframes",
            "1",
            "-vf",
            "scale='min(640,iw)':-2",
            &output,
        ];
        match run("ffmpeg", &args, dir, env, THUMB_LIMIT).await {
            Ok(_) if std::fs::metadata(&staged).is_ok_and(|made| made.len() > 0) => {
                staged.persist(&kept).map_err(|error| error.to_string())?;
                return Ok(kept);
            }
            Ok(_) => {}
            Err(error) => reason = error,
        }
    }
    Err(reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_id_names_a_file() {
        for id in [
            "19b2f",
            "19b2f.png",
            &new_id("a.PDF", b""),
            &new_id("", b""),
        ] {
            assert!(is_id(id), "{id}");
        }
        let long = "a".repeat(MAX_ID_CHARS + 1);
        for id in [
            "", ".", "..", ".png", "a.", "a.b.c", "../a", "a/b", "a\\b", "a b", "ñ", "a\0", &long,
        ] {
            assert!(!is_id(id), "{id}");
        }
    }

    #[test]
    fn an_id_keeps_the_extension_that_tools_go_by() {
        for (name, head, extension) in [
            ("Plan.PDF", &b""[..], Some("pdf")),
            ("photo", b"\xff\xd8\xff\xe0", Some("jpg")),
            ("notes.a b", b"hola", None),
            ("Makefile", b"all:", None),
        ] {
            let id = new_id(name, head);
            assert_eq!(id.split_once('.').map(|(_, it)| it), extension, "{name}");
        }
    }

    #[test]
    fn a_name_is_decoded_and_never_leads_out_of_its_line() {
        for (given, name) in [
            ("Informe%20a%C3%B1o.pdf", "Informe año.pdf"),
            ("año 100%.png", "año 100%.png"),
            ("..%2F..%2Fetc%2Fpasswd", "passwd"),
            ("C:\\fotos\\a.png", "a.png"),
            ("a%0A- b.png", "a- b.png"),
            ("%2E%2E", NAMELESS),
            ("  ", NAMELESS),
            ("", NAMELESS),
        ] {
            assert_eq!(file_name(given.as_bytes()), name, "{given}");
        }
    }

    #[test]
    fn a_vague_type_is_read_from_the_bytes_and_then_the_name() {
        let png = b"\x89PNG\r\n\x1a\n";
        for (declared, name, head, mime) in [
            (Some("text/x-log"), "a.png", &png[..], "text/x-log"),
            (Some("application/octet-stream"), "a", png, "image/png"),
            (None, "a.txt", png, "image/png"),
            (
                None,
                "a.svg",
                b"<?xml version=\"1.0\"?><svg/>",
                "image/svg+xml",
            ),
            (None, "a.mov", b"", "video/quicktime"),
            (None, "a", b"%PDF-1.7", "application/pdf"),
            (None, "a", b"hola", "application/octet-stream"),
        ] {
            let declared = declared.map(|mime| mime.parse().unwrap());
            assert_eq!(mime_of(declared, name, head), mime, "{name}");
        }
    }
}
