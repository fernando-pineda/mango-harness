use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path as UrlPath, Query, Request, State};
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
use serde::Deserialize;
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
const MAX_INLINE_BYTES: u64 = 3 << 20;
const MAX_INLINE_TOTAL: u64 = 8 << 20;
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
const MAX_PDF_PAGE: usize = 500;
const PDF_PAGES_HEADER: &str = "x-pdf-pages";

#[derive(Deserialize)]
struct ThumbQuery {
    #[serde(default)]
    page: Option<usize>,
}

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
    Query(query): Query<ThumbQuery>,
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
        AttachmentKind::File if is_valid_pdf(&found, &file) => {
            let page = query.page.unwrap_or(1).clamp(1, MAX_PDF_PAGE);
            let pages = cached_pdf_page_count(&file).await;
            let clamped = pages.map_or(page, |total| page.min(total).max(1));
            match pdf_preview(&file, clamped, host.env().await).await {
                Ok(rendered) => {
                    let mut response = serve(&rendered, "image/png", request).await;
                    if let Some(total) = pages
                        && let Ok(val) = HeaderValue::from_str(&total.to_string())
                    {
                        response.headers_mut().insert(PDF_PAGES_HEADER, val);
                    }
                    response
                }
                Err(reason) => {
                    tracing::warn!(reason, id = found.id, "a pdf has no thumbnail");
                    StatusCode::NOT_FOUND.into_response()
                }
            }
        }
        AttachmentKind::File => StatusCode::NOT_FOUND.into_response(),
    }
}

fn is_valid_pdf(attachment: &Attachment, file: &Path) -> bool {
    let matches_type = attachment.mime.eq_ignore_ascii_case("application/pdf")
        || attachment
            .name
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("pdf"));
    if !matches_type {
        return false;
    }
    let Ok(mut f) = std::fs::File::open(file) else {
        return false;
    };
    let mut head = [0u8; 1024];
    let n = std::io::Read::read(&mut f, &mut head).unwrap_or(0);
    head[..n]
        .windows(6)
        .any(|w| &w[..5] == b"%PDF-" && w[5].is_ascii_digit())
}

async fn cached_pdf_page_count(pdf: &Path) -> Option<usize> {
    let sidecar = beside(pdf, ".pages");
    if let Ok(raw) = std::fs::read_to_string(&sidecar)
        && let Ok(pages) = raw.trim().parse::<usize>()
        && pages > 0
    {
        return Some(pages);
    }
    let mut cmd = tokio::process::Command::new("pdfinfo");
    cmd.arg(pdf)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    if let Ok(Ok(output)) = tokio::time::timeout(Duration::from_secs(5), cmd.output()).await
        && output.status.success()
        && let Ok(text) = std::str::from_utf8(&output.stdout)
    {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("Pages:")
                && let Ok(pages) = rest.trim().parse::<usize>()
                && pages > 0
            {
                let _ = write_atomic(&sidecar, pages.to_string().as_bytes());
                return Some(pages);
            }
        }
    }
    None
}

async fn pdf_preview(pdf: &Path, page: usize, env: Env<'_>) -> Result<PathBuf, String> {
    let kept = beside(pdf, &format!(".p{page}.png"));
    if kept.is_file() {
        return Ok(kept);
    }
    let dir = pdf.parent().ok_or("the pdf has no folder")?;
    let stem = format!(".pdf-preview-{}-p{page}-{}", std::process::id(), random());
    let prefix = dir.join(&stem);
    let made = dir.join(format!("{stem}.png"));
    let input = pdf.to_string_lossy();
    let prefix_str = prefix.to_string_lossy();
    let page_str = page.to_string();
    let args = [
        "-png",
        "-r",
        "144",
        "-scale-to",
        "1280",
        "-f",
        &page_str,
        "-l",
        &page_str,
        "-singlefile",
        &input,
        &prefix_str,
    ];
    if run("pdftoppm", &args, dir, env, THUMB_LIMIT).await.is_ok()
        && std::fs::metadata(&made).is_ok_and(|m| m.len() > 0)
    {
        std::fs::rename(&made, &kept).map_err(|error| error.to_string())?;
        return Ok(kept);
    }
    let _ = std::fs::remove_file(&made);
    let out_arg = format!("-sOutputFile={}", made.display());
    let first_arg = format!("-dFirstPage={page}");
    let last_arg = format!("-dLastPage={page}");
    let gs_args = [
        "-q",
        "-dNOPAUSE",
        "-dBATCH",
        "-dSAFER",
        "-sDEVICE=png16m",
        "-dPDFFitPage",
        "-g1280x1280",
        &first_arg,
        &last_arg,
        &out_arg,
        &input,
    ];
    match run("gs", &gs_args, dir, env, THUMB_LIMIT).await {
        Ok(_) if std::fs::metadata(&made).is_ok_and(|m| m.len() > 0) => {
            std::fs::rename(&made, &kept).map_err(|error| error.to_string())?;
            Ok(kept)
        }
        Ok(_) => {
            let _ = std::fs::remove_file(&made);
            Err("pdf renderer produced no image".to_owned())
        }
        Err(error) => {
            let _ = std::fs::remove_file(&made);
            Err(error)
        }
    }
}

fn normalize_suffix_range(request: &mut Request, file_size: u64) {
    if file_size == 0 {
        return;
    }
    let Some(raw) = request
        .headers()
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
    else {
        return;
    };
    let trimmed = raw.trim();
    let Some(prefix) = trimmed.get(..6) else {
        return;
    };
    if !prefix.eq_ignore_ascii_case("bytes=") {
        return;
    }
    let spec = trimmed[6..].trim();
    let Some(suffix) = spec.strip_prefix('-') else {
        return;
    };
    if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return;
    }
    let oversized = match suffix.parse::<u64>() {
        Ok(n) => n > 0 && n >= file_size,
        Err(_) => suffix.bytes().any(|b| b != b'0'),
    };
    if oversized && let Ok(val) = HeaderValue::from_str(&format!("bytes=0-{}", file_size - 1)) {
        request.headers_mut().insert(header::RANGE, val);
    }
}

async fn serve(file: &Path, mime: &str, mut request: Request) -> Response {
    let mime = mime.parse();
    let mime = mime.unwrap_or(mime_guess::mime::APPLICATION_OCTET_STREAM);
    if let Ok(meta) = std::fs::metadata(file) {
        normalize_suffix_range(&mut request, meta.len());
    }
    let served = ServeFile::new_with_mime(file, &mime).try_call(request);
    match served.await {
        Ok(mut response) => {
            if response.status().is_success() {
                let headers = response.headers_mut();
                headers.insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static(NEVER_CHANGES),
                );
                headers.insert(
                    header::X_CONTENT_TYPE_OPTIONS,
                    HeaderValue::from_static("nosniff"),
                );
                headers.insert(
                    header::CONTENT_SECURITY_POLICY,
                    HeaderValue::from_static("sandbox"),
                );
            } else {
                response.headers_mut().remove(header::CONTENT_TYPE);
            }
            response.map(Body::new).into_response()
        }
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

    #[tokio::test]
    async fn serve_normalizes_suffix_ranges_and_omits_cache_headers_on_errors() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("clip.mp4");
        let payload = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom0123456789abcdef";
        std::fs::write(&file, payload).unwrap();

        let suffix_req = Request::builder()
            .uri("/v1/chat/attachments/clip.mp4")
            .header(header::RANGE, "bytes=-999999")
            .body(Body::empty())
            .unwrap();
        let suffix_resp = serve(&file, "video/mp4", suffix_req).await;
        assert_eq!(suffix_resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            suffix_resp.headers().get(header::CONTENT_RANGE).unwrap(),
            format!("bytes 0-{}/{}", payload.len() - 1, payload.len()).as_str()
        );
        assert_eq!(
            suffix_resp.headers().get(header::CACHE_CONTROL).unwrap(),
            NEVER_CHANGES
        );
        assert_eq!(
            suffix_resp
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .unwrap(),
            "nosniff"
        );
        assert_eq!(
            suffix_resp
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .unwrap(),
            "sandbox"
        );
        let body = axum::body::to_bytes(suffix_resp.into_body(), 1024)
            .await
            .unwrap();
        assert_eq!(&body[..], &payload[..]);

        let oor_req = Request::builder()
            .uri("/v1/chat/attachments/clip.mp4")
            .header(header::RANGE, "bytes=999999-")
            .body(Body::empty())
            .unwrap();
        let oor_resp = serve(&file, "video/mp4", oor_req).await;
        assert_eq!(oor_resp.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert!(oor_resp.headers().get(header::CACHE_CONTROL).is_none());
        assert!(oor_resp.headers().get(header::CONTENT_TYPE).is_none());
        assert!(
            oor_resp
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .is_none()
        );
        assert!(
            oor_resp
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .is_none()
        );
    }
}
