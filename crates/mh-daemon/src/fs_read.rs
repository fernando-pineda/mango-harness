use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use axum::Json;
use axum::body::Body;
use axum::extract::{Query, Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use mh_core::Hub;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::process::Command;
use tower_http::services::ServeFile;

use crate::App;

pub const MAX_READ_BYTES: usize = 512 * 1024;
pub const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_SVG_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_PDF_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_AUDIO_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_VIDEO_BYTES: u64 = 512 * 1024 * 1024;
const BINARY_SAMPLE_BYTES: usize = 8192;
const MAGIC_SAMPLE_BYTES: usize = 4096;
const PREVIEW_TIMEOUT: Duration = Duration::from_secs(30);
const PDFINFO_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PDF_PAGE: usize = 500;
const MAX_PREVIEW_CACHE_FILES: usize = 128;
const PDF_PAGES_HEADER: &str = "x-pdf-pages";
static TMP_NONCE: AtomicU64 = AtomicU64::new(1);

#[derive(Deserialize)]
pub struct FsReadQuery {
    pub path: String,
}

#[derive(Deserialize)]
pub struct FsPreviewQuery {
    pub path: String,
    #[serde(default)]
    pub page: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Image,
    Video,
    Audio,
    Pdf,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsMediaInfo {
    pub path: String,
    pub name: String,
    pub kind: Option<MediaKind>,
    pub mime: String,
    pub size: u64,
    pub previewable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_count: Option<usize>,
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
    UnsupportedMedia,
    TooLarge(u64),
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
            Self::UnsupportedMedia => (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "unsupported_media",
                "file type is not a supported media format".to_owned(),
            ),
            Self::TooLarge(limit) => (
                StatusCode::PAYLOAD_TOO_LARGE,
                "too_large",
                format!("file exceeds the media size limit of {limit} bytes"),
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

struct ResolvedFile {
    canonical: PathBuf,
    path_str: String,
    name: String,
    size: u64,
    mtime_ns: u128,
}

fn resolve_allowed_file(
    raw_path: &str,
    allowed_roots: &[PathBuf],
) -> Result<ResolvedFile, FsReadError> {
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
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let name = canonical
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned)
        .unwrap_or_else(|| canonical.display().to_string());
    let path_str = canonical.display().to_string();

    Ok(ResolvedFile {
        canonical,
        path_str,
        name,
        size,
        mtime_ns,
    })
}

pub fn classify_media_extension(path: &Path) -> Option<(MediaKind, &'static str)> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some((MediaKind::Image, "image/png")),
        "jpg" | "jpeg" => Some((MediaKind::Image, "image/jpeg")),
        "webp" => Some((MediaKind::Image, "image/webp")),
        "gif" => Some((MediaKind::Image, "image/gif")),
        "svg" => Some((MediaKind::Image, "image/svg+xml")),
        "avif" => Some((MediaKind::Image, "image/avif")),
        "heic" => Some((MediaKind::Image, "image/heic")),
        "heif" => Some((MediaKind::Image, "image/heif")),
        "mp4" => Some((MediaKind::Video, "video/mp4")),
        "webm" => Some((MediaKind::Video, "video/webm")),
        "mov" => Some((MediaKind::Video, "video/quicktime")),
        "m4v" => Some((MediaKind::Video, "video/x-m4v")),
        "mkv" => Some((MediaKind::Video, "video/x-matroska")),
        "avi" => Some((MediaKind::Video, "video/x-msvideo")),
        "mp3" => Some((MediaKind::Audio, "audio/mpeg")),
        "m4a" => Some((MediaKind::Audio, "audio/mp4")),
        "wav" => Some((MediaKind::Audio, "audio/wav")),
        "ogg" => Some((MediaKind::Audio, "audio/ogg")),
        "flac" => Some((MediaKind::Audio, "audio/flac")),
        "aac" => Some((MediaKind::Audio, "audio/aac")),
        "pdf" => Some((MediaKind::Pdf, "application/pdf")),
        _ => None,
    }
}

pub fn media_size_limit(kind: MediaKind, mime: &str) -> u64 {
    match kind {
        MediaKind::Image if mime == "image/svg+xml" => MAX_SVG_BYTES,
        MediaKind::Image => MAX_IMAGE_BYTES,
        MediaKind::Pdf => MAX_PDF_BYTES,
        MediaKind::Audio => MAX_AUDIO_BYTES,
        MediaKind::Video => MAX_VIDEO_BYTES,
    }
}

pub fn validate_media_magic(mime: &str, head: &[u8]) -> bool {
    if head.is_empty() {
        return false;
    }
    match mime {
        "image/png" => head.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => head.len() >= 3 && head[0] == 0xff && head[1] == 0xd8 && head[2] == 0xff,
        "image/gif" => head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a"),
        "image/webp" => head.len() >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"WEBP",
        "image/svg+xml" => {
            let valid_utf8 = match std::str::from_utf8(head) {
                Ok(text) => text,
                Err(err) if err.error_len().is_none() => {
                    std::str::from_utf8(&head[..err.valid_up_to()]).unwrap_or("")
                }
                Err(_) => return false,
            };
            looks_like_svg_root(valid_utf8)
        }
        "image/avif" | "image/heic" | "image/heif" => head.len() >= 8 && &head[4..8] == b"ftyp",
        "video/mp4" | "video/quicktime" | "video/x-m4v" | "audio/mp4" => {
            head.len() >= 8
                && matches!(
                    &head[4..8],
                    b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip" | b"pnot"
                )
        }
        "video/webm" | "video/x-matroska" => head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]),
        "video/x-msvideo" => head.len() >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"AVI ",
        "audio/wav" => head.len() >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"WAVE",
        "audio/ogg" => head.starts_with(b"OggS"),
        "audio/flac" => head.starts_with(b"fLaC"),
        "audio/mpeg" => {
            head.starts_with(b"ID3")
                || (head.len() >= 2 && head[0] == 0xff && (head[1] & 0xe0) == 0xe0)
        }
        "audio/aac" => {
            head.starts_with(b"ID3")
                || (head.len() >= 2 && head[0] == 0xff && (head[1] & 0xf0) == 0xf0)
        }
        "application/pdf" => {
            let prefix = &head[..head.len().min(1024)];
            prefix
                .windows(6)
                .any(|w| &w[..5] == b"%PDF-" && w[5].is_ascii_digit())
        }
        _ => false,
    }
}

fn looks_like_svg_root(input: &str) -> bool {
    let mut rest = input.trim_start_matches('\u{feff}').trim_start();
    loop {
        if rest.starts_with("<?") {
            let Some(end) = rest.find("?>") else {
                return false;
            };
            rest = rest[end + 2..].trim_start();
        } else if rest.starts_with("<!--") {
            let Some(end) = rest.find("-->") else {
                return false;
            };
            rest = rest[end + 3..].trim_start();
        } else if rest
            .get(..9)
            .is_some_and(|head| head.eq_ignore_ascii_case("<!doctype"))
        {
            let Some(end) = rest.find('>') else {
                return false;
            };
            if !rest[..end].to_ascii_lowercase().contains("svg") {
                return false;
            }
            rest = rest[end + 1..].trim_start();
        } else {
            break;
        }
    }
    rest.get(..4)
        .is_some_and(|head| head.eq_ignore_ascii_case("<svg"))
        && rest
            .as_bytes()
            .get(4)
            .is_some_and(|&b| b.is_ascii_whitespace() || b == b'>' || b == b'/')
}

struct ValidatedMedia {
    file: ResolvedFile,
    kind: MediaKind,
    mime: &'static str,
}

fn read_head(path: &Path) -> Result<Vec<u8>, FsReadError> {
    let file = std::fs::File::open(path).map_err(|error| match error.kind() {
        ErrorKind::NotFound => FsReadError::NotFound,
        ErrorKind::PermissionDenied => FsReadError::PermissionDenied,
        _ => FsReadError::Unreadable(error.to_string()),
    })?;
    let mut head = Vec::new();
    file.take(MAGIC_SAMPLE_BYTES as u64)
        .read_to_end(&mut head)
        .map_err(|error| match error.kind() {
            ErrorKind::PermissionDenied => FsReadError::PermissionDenied,
            _ => FsReadError::Unreadable(error.to_string()),
        })?;
    Ok(head)
}

fn resolve_media_within(
    raw_path: &str,
    allowed_roots: &[PathBuf],
) -> Result<ValidatedMedia, FsReadError> {
    resolve_media_within_limit(raw_path, allowed_roots, None)
}

fn resolve_media_within_limit(
    raw_path: &str,
    allowed_roots: &[PathBuf],
    max_override: Option<u64>,
) -> Result<ValidatedMedia, FsReadError> {
    let file = resolve_allowed_file(raw_path, allowed_roots)?;
    let Some((kind, mime)) = classify_media_extension(&file.canonical) else {
        return Err(FsReadError::UnsupportedMedia);
    };
    let limit = max_override.unwrap_or_else(|| media_size_limit(kind, mime));
    if file.size > limit {
        return Err(FsReadError::TooLarge(limit));
    }
    let head = read_head(&file.canonical)?;
    if !validate_media_magic(mime, &head) {
        return Err(FsReadError::UnsupportedMedia);
    }
    Ok(ValidatedMedia { file, kind, mime })
}

pub fn inspect_media_within(
    raw_path: &str,
    allowed_roots: &[PathBuf],
) -> Result<FsMediaInfo, FsReadError> {
    let file = resolve_allowed_file(raw_path, allowed_roots)?;
    let Some((kind, mime)) = classify_media_extension(&file.canonical) else {
        return Ok(FsMediaInfo {
            path: file.path_str,
            name: file.name,
            kind: None,
            mime: "application/octet-stream".to_owned(),
            size: file.size,
            previewable: false,
            page_count: None,
        });
    };
    let limit = media_size_limit(kind, mime);
    let head = read_head(&file.canonical)?;
    let valid = file.size <= limit && validate_media_magic(mime, &head);
    let page_count = if valid && kind == MediaKind::Pdf {
        pdf_page_count_heuristic(&file.canonical)
    } else {
        None
    };
    Ok(FsMediaInfo {
        path: file.path_str,
        name: file.name,
        kind: valid.then_some(kind),
        mime: if valid {
            mime.to_owned()
        } else {
            "application/octet-stream".to_owned()
        },
        size: file.size,
        previewable: valid,
        page_count,
    })
}

async fn pdf_page_count(path: &Path) -> Option<usize> {
    let mut cmd = Command::new("pdfinfo");
    cmd.arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    if let Ok(Ok(output)) = tokio::time::timeout(PDFINFO_TIMEOUT, cmd.output()).await
        && output.status.success()
        && let Ok(text) = std::str::from_utf8(&output.stdout)
    {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("Pages:")
                && let Ok(pages) = rest.trim().parse::<usize>()
                && pages > 0
            {
                return Some(pages);
            }
        }
    }
    let path_owned = path.to_path_buf();
    tokio::task::spawn_blocking(move || pdf_page_count_heuristic(&path_owned))
        .await
        .ok()
        .flatten()
}

fn pdf_page_count_heuristic(path: &Path) -> Option<usize> {
    // Lightweight fallback: scan for /Type /Page (excluding /Type /Pages) in files <= 8 MiB.
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > 8 * 1024 * 1024 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let count = count_pdf_page_objects(&bytes);
    (count > 0).then_some(count)
}

fn count_pdf_page_objects(bytes: &[u8]) -> usize {
    let mut count = 0usize;
    let mut i = 0usize;
    while i + 10 <= bytes.len() {
        if &bytes[i..i + 5] == b"/Type" {
            let mut j = i + 5;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j + 5 <= bytes.len() && &bytes[j..j + 5] == b"/Page" {
                let next = bytes.get(j + 5).copied();
                if !matches!(next, Some(b's' | b'S' | b'L' | b'M'))
                    && !next.is_some_and(|b| b.is_ascii_alphabetic())
                {
                    count += 1;
                }
                i = j + 5;
                continue;
            }
        }
        i += 1;
    }
    count
}

fn preview_cache_key(file: &ResolvedFile, tag: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(file.path_str.as_bytes());
    hasher.update(b"\0");
    hasher.update(file.size.to_le_bytes());
    hasher.update(file.mtime_ns.to_le_bytes());
    hasher.update(tag.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(32);
    for byte in &digest[..16] {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

async fn run_cmd_with_timeout(program: &str, args: &[&str]) -> Result<(), String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let output = tokio::time::timeout(PREVIEW_TIMEOUT, cmd.output())
        .await
        .map_err(|_| format!("{program} timed out"))?
        .map_err(|error| format!("cannot run {program}: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!("{program} failed: {}", stderr.trim()))
    }
}

fn prune_preview_cache(cache_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u128)> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let path = entry.path();
            if !path.is_file() {
                return None;
            }
            let modified = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            Some((path, modified))
        })
        .collect();
    if files.len() <= MAX_PREVIEW_CACHE_FILES {
        return;
    }
    files.sort_by_key(|(_, ts)| *ts);
    let drop_count = files.len() - MAX_PREVIEW_CACHE_FILES;
    for (path, _) in files.into_iter().take(drop_count) {
        let _ = std::fs::remove_file(path);
    }
}

async fn render_video_poster(cache_dir: &Path, file: &ResolvedFile) -> Result<PathBuf, String> {
    let dest = cache_dir.join(format!("{}.jpg", preview_cache_key(file, "video")));
    if dest.is_file() {
        return Ok(dest);
    }
    std::fs::create_dir_all(cache_dir).map_err(|e| e.to_string())?;
    let nonce = TMP_NONCE.fetch_add(1, Ordering::Relaxed);
    let tmp = cache_dir.join(format!(
        "{}.{}.{nonce}.tmp.jpg",
        preview_cache_key(file, "video"),
        std::process::id()
    ));
    let input = file.canonical.to_string_lossy();
    let output = tmp.to_string_lossy();
    let mut last_err = "ffmpeg produced no frame".to_owned();
    for start in ["00:00:00.5", "0"] {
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
        match run_cmd_with_timeout("ffmpeg", &args).await {
            Ok(()) if std::fs::metadata(&tmp).is_ok_and(|m| m.len() > 0) => {
                let _ = std::fs::rename(&tmp, &dest);
                if dest.is_file() {
                    prune_preview_cache(cache_dir);
                    return Ok(dest);
                }
            }
            Ok(()) => {}
            Err(error) => last_err = error,
        }
    }
    let _ = std::fs::remove_file(&tmp);
    Err(last_err)
}

async fn render_pdf_page(
    cache_dir: &Path,
    file: &ResolvedFile,
    page: usize,
) -> Result<PathBuf, String> {
    let page = page.clamp(1, MAX_PDF_PAGE);
    let key = preview_cache_key(file, &format!("pdf-p{page}"));
    let dest = cache_dir.join(format!("{key}.png"));
    if dest.is_file() {
        return Ok(dest);
    }
    std::fs::create_dir_all(cache_dir).map_err(|e| e.to_string())?;
    let nonce = TMP_NONCE.fetch_add(1, Ordering::Relaxed);
    let prefix = cache_dir.join(format!("{key}.{}.{nonce}.tmp", std::process::id()));
    let made = cache_dir.join(format!("{key}.{}.{nonce}.tmp.png", std::process::id()));
    let input = file.canonical.to_string_lossy();
    let prefix_str = prefix.to_string_lossy();
    let page_str = page.to_string();
    let pdftoppm_args = [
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
    if run_cmd_with_timeout("pdftoppm", &pdftoppm_args)
        .await
        .is_ok()
        && std::fs::metadata(&made).is_ok_and(|m| m.len() > 0)
    {
        let _ = std::fs::rename(&made, &dest);
        if dest.is_file() {
            prune_preview_cache(cache_dir);
            return Ok(dest);
        }
    }
    let _ = std::fs::remove_file(&made);

    // Fallback to Ghostscript (`gs`) with bounded dimensions if `pdftoppm` is unavailable.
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
    match run_cmd_with_timeout("gs", &gs_args).await {
        Ok(()) if std::fs::metadata(&made).is_ok_and(|m| m.len() > 0) => {
            let _ = std::fs::rename(&made, &dest);
            if dest.is_file() {
                prune_preview_cache(cache_dir);
                return Ok(dest);
            }
            Err("could not persist rendered PDF preview".to_owned())
        }
        Ok(()) => {
            let _ = std::fs::remove_file(&made);
            Err("PDF renderer produced no output".to_owned())
        }
        Err(error) => {
            let _ = std::fs::remove_file(&made);
            Err(error)
        }
    }
}

fn format_etag(size: u64, mtime_ns: u128) -> String {
    format!("\"{size:x}-{mtime_ns:x}\"")
}

async fn file_meta_for_serve(path: &Path) -> (Option<String>, u64) {
    match tokio::fs::metadata(path).await {
        Ok(meta) => {
            let size = meta.len();
            let mtime_ns = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            (Some(format_etag(size, mtime_ns)), size)
        }
        Err(_) => (None, 0),
    }
}

fn format_http_date(secs: u64) -> Option<String> {
    if secs >= 253_402_300_800 {
        return None;
    }
    const WDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let days = secs / 86_400;
    let secs_of_day = secs % 86_400;
    let wday = WDAYS[((days + 4) % 7) as usize];
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    let hour = secs_of_day / 3600;
    let min = (secs_of_day % 3600) / 60;
    let sec = secs_of_day % 60;
    let mon = MONTHS[(month - 1) as usize];
    Some(format!(
        "{wday}, {day:02} {mon} {year:04} {hour:02}:{min:02}:{sec:02} GMT"
    ))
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

fn if_none_match_matches(request: &Request, etag: &str) -> bool {
    for value in request.headers().get_all(header::IF_NONE_MATCH) {
        let Ok(text) = value.to_str() else {
            continue;
        };
        for candidate in text.split(',') {
            let tag = candidate.trim();
            if tag == "*" {
                return true;
            }
            let normalized = tag.strip_prefix("W/").unwrap_or(tag);
            if normalized == etag {
                return true;
            }
        }
    }
    false
}

fn not_modified_response(etag: Option<&str>, cache_control: &'static str) -> Response {
    let mut response = StatusCode::NOT_MODIFIED.into_response();
    let headers = response.headers_mut();
    headers.remove(header::CONTENT_TYPE);
    if let Some(tag) = etag
        && let Ok(val) = HeaderValue::from_str(tag)
    {
        headers.insert(header::ETAG, val);
    }
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control),
    );
    response
}

async fn apply_if_range(request: &mut Request, path: &Path, etag: Option<&str>) {
    if !request.headers().contains_key(header::RANGE) {
        return;
    }
    let Some(raw) = request.headers().get(header::IF_RANGE) else {
        return;
    };
    let matches = match raw.to_str() {
        Ok(value) => {
            let trimmed = value.trim();
            if trimmed.starts_with('"') {
                // Strong entity-tag comparison per RFC 9110 §13.1.5.
                etag == Some(trimmed)
            } else if trimmed.starts_with("W/") || trimmed.starts_with("w/") {
                // Weak entity-tags never match If-Range.
                false
            } else {
                let last_modified = tokio::fs::metadata(path)
                    .await
                    .ok()
                    .and_then(|meta| meta.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .and_then(|d| format_http_date(d.as_secs()));
                last_modified.as_deref() == Some(trimmed)
            }
        }
        Err(_) => false,
    };
    if !matches {
        request.headers_mut().remove(header::RANGE);
    }
}

async fn serve_file_with_headers(
    path: &Path,
    mime: &str,
    cache_control: &'static str,
    pdf_pages: Option<usize>,
    etag: Option<&str>,
    file_size: u64,
    mut request: Request,
) -> Response {
    if request.headers().contains_key(header::IF_NONE_MATCH) {
        if let Some(tag) = etag
            && matches!(*request.method(), Method::GET | Method::HEAD)
            && if_none_match_matches(&request, tag)
        {
            return not_modified_response(etag, cache_control);
        }
        // RFC 9110 §13.1.3: ignore If-Modified-Since when If-None-Match is present.
        request.headers_mut().remove(header::IF_MODIFIED_SINCE);
    }
    apply_if_range(&mut request, path, etag).await;
    normalize_suffix_range(&mut request, file_size);

    match ServeFile::new(path).try_call(request).await {
        Ok(mut response) => {
            let status = response.status();
            let headers = response.headers_mut();
            if status.is_success() {
                if let Ok(ct) = HeaderValue::from_str(mime) {
                    headers.insert(header::CONTENT_TYPE, ct);
                }
                headers.insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static(cache_control),
                );
                headers.insert(
                    header::X_CONTENT_TYPE_OPTIONS,
                    HeaderValue::from_static("nosniff"),
                );
                headers.insert(
                    header::CONTENT_SECURITY_POLICY,
                    HeaderValue::from_static("sandbox"),
                );
                if let Some(tag) = etag
                    && let Ok(val) = HeaderValue::from_str(tag)
                {
                    headers.insert(header::ETAG, val);
                }
                if let Some(pages) = pdf_pages
                    && let Ok(val) = HeaderValue::from_str(&pages.to_string())
                {
                    headers.insert(PDF_PAGES_HEADER, val);
                }
            } else if status == StatusCode::NOT_MODIFIED {
                headers.remove(header::CONTENT_TYPE);
                if let Some(tag) = etag
                    && let Ok(val) = HeaderValue::from_str(tag)
                {
                    headers.insert(header::ETAG, val);
                }
                headers.insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static(cache_control),
                );
            } else {
                // Never stamp media Content-Type or Cache-Control onto 4xx/5xx responses.
                headers.remove(header::CONTENT_TYPE);
            }
            response.map(Body::new).into_response()
        }
        Err(error) => FsReadError::Unreadable(error.to_string()).into_response(),
    }
}

pub fn read_file_within(
    raw_path: &str,
    allowed_roots: &[PathBuf],
    max_bytes: usize,
) -> Result<FsReadResponse, FsReadError> {
    let resolved = resolve_allowed_file(raw_path, allowed_roots)?;
    let size = resolved.size;
    let name = resolved.name;
    let path_str = resolved.path_str;

    let file = std::fs::File::open(&resolved.canonical).map_err(|error| match error.kind() {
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

pub async fn serve_media(
    State(app): State<Arc<App>>,
    Query(query): Query<FsReadQuery>,
    request: Request,
) -> Response {
    let roots = collect_allowed_roots(&app);
    let path = query.path;
    let resolved = tokio::task::spawn_blocking(move || resolve_media_within(&path, &roots)).await;
    match resolved {
        Ok(Ok(media)) => {
            let etag = format_etag(media.file.size, media.file.mtime_ns);
            serve_file_with_headers(
                &media.file.canonical,
                media.mime,
                "private, no-cache",
                None,
                Some(&etag),
                media.file.size,
                request,
            )
            .await
        }
        Ok(Err(error)) => error.into_response(),
        Err(error) => FsReadError::Unreadable(error.to_string()).into_response(),
    }
}

pub async fn serve_preview(
    State(app): State<Arc<App>>,
    Query(query): Query<FsPreviewQuery>,
    request: Request,
) -> Response {
    let roots = collect_allowed_roots(&app);
    let path = query.path;
    let page = query.page.unwrap_or(1).clamp(1, MAX_PDF_PAGE);
    let resolved = tokio::task::spawn_blocking(move || resolve_media_within(&path, &roots)).await;
    let media = match resolved {
        Ok(Ok(media)) => media,
        Ok(Err(error)) => return error.into_response(),
        Err(error) => return FsReadError::Unreadable(error.to_string()).into_response(),
    };
    let cache_dir = app.data_dir.join("media-cache");
    match media.kind {
        MediaKind::Image => {
            let etag = format_etag(media.file.size, media.file.mtime_ns);
            serve_file_with_headers(
                &media.file.canonical,
                media.mime,
                "private, no-cache",
                None,
                Some(&etag),
                media.file.size,
                request,
            )
            .await
        }
        MediaKind::Video => match render_video_poster(&cache_dir, &media.file).await {
            Ok(poster) => {
                let (etag, size) = file_meta_for_serve(&poster).await;
                serve_file_with_headers(
                    &poster,
                    "image/jpeg",
                    "private, max-age=3600",
                    None,
                    etag.as_deref(),
                    size,
                    request,
                )
                .await
            }
            Err(reason) => {
                tracing::warn!(%reason, path = media.file.path_str, "video preview failed");
                FsReadError::Unreadable(reason).into_response()
            }
        },
        MediaKind::Pdf => {
            let pages = pdf_page_count(&media.file.canonical).await;
            let clamped_page = pages.map_or(page, |total| page.min(total).max(1));
            match render_pdf_page(&cache_dir, &media.file, clamped_page).await {
                Ok(rendered) => {
                    let (etag, size) = file_meta_for_serve(&rendered).await;
                    serve_file_with_headers(
                        &rendered,
                        "image/png",
                        "private, max-age=3600",
                        pages,
                        etag.as_deref(),
                        size,
                        request,
                    )
                    .await
                }
                Err(reason) => {
                    tracing::warn!(%reason, path = media.file.path_str, "pdf preview failed");
                    FsReadError::Unreadable(reason).into_response()
                }
            }
        }
        MediaKind::Audio => FsReadError::UnsupportedMedia.into_response(),
    }
}

pub async fn media_info(State(app): State<Arc<App>>, Query(query): Query<FsReadQuery>) -> Response {
    let roots = collect_allowed_roots(&app);
    let path = query.path;
    let result = tokio::task::spawn_blocking(move || inspect_media_within(&path, &roots)).await;
    match result {
        Ok(Ok(mut info)) => {
            if info.previewable && info.kind == Some(MediaKind::Pdf) {
                let p = PathBuf::from(&info.path);
                if let Some(pages) = pdf_page_count(&p).await {
                    info.page_count = Some(pages);
                }
            }
            Json(info).into_response()
        }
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
    async fn endpoint_requires_auth_and_allows_agents_and_owner() {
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
        assert_eq!(resp.status(), StatusCode::OK);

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

    #[test]
    fn media_validation_enforces_allowlist_and_magic_bytes() {
        let dir = tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();

        let png = root.join("shot.png");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR").unwrap();
        let resolved =
            resolve_media_within(png.to_str().unwrap(), std::slice::from_ref(&root)).unwrap();
        assert_eq!(resolved.kind, MediaKind::Image);
        assert_eq!(resolved.mime, "image/png");

        let svg = root.join("icon.svg");
        std::fs::write(&svg, "<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>").unwrap();
        let resolved =
            resolve_media_within(svg.to_str().unwrap(), std::slice::from_ref(&root)).unwrap();
        assert_eq!(resolved.kind, MediaKind::Image);
        assert_eq!(resolved.mime, "image/svg+xml");

        let pdf = root.join("brief.pdf");
        std::fs::write(
            &pdf,
            b"%PDF-1.4\n1 0 obj<</Type /Page>>endobj\n2 0 obj<</Type /Page>>endobj\n",
        )
        .unwrap();
        let info =
            inspect_media_within(pdf.to_str().unwrap(), std::slice::from_ref(&root)).unwrap();
        assert_eq!(info.kind, Some(MediaKind::Pdf));
        assert!(info.previewable);
        assert_eq!(info.page_count, Some(2));

        // Spoofed secret file renamed to .png or .svg must be rejected.
        let fake_png = root.join("secrets.png");
        std::fs::write(&fake_png, "AWS_SECRET_ACCESS_KEY=supersecret\n").unwrap();
        assert!(matches!(
            resolve_media_within(fake_png.to_str().unwrap(), std::slice::from_ref(&root)),
            Err(FsReadError::UnsupportedMedia)
        ));

        let fake_svg = root.join("secrets.svg");
        std::fs::write(
            &fake_svg,
            "API_KEY=secret\n# comment mentioning <svg> tag\n",
        )
        .unwrap();
        assert!(matches!(
            resolve_media_within(fake_svg.to_str().unwrap(), std::slice::from_ref(&root)),
            Err(FsReadError::UnsupportedMedia)
        ));

        let xml_svg = root.join("banner.svg");
        std::fs::write(
            &xml_svg,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- ok --><svg viewBox=\"0 0 10 10\"/>",
        )
        .unwrap();
        assert!(
            resolve_media_within(xml_svg.to_str().unwrap(), std::slice::from_ref(&root)).is_ok()
        );

        // Size limit override returns 413 TooLarge.
        assert!(matches!(
            resolve_media_within_limit(png.to_str().unwrap(), std::slice::from_ref(&root), Some(4)),
            Err(FsReadError::TooLarge(4))
        ));

        // Symlink escaping allowed root must be rejected on media endpoint.
        let outside = tempdir().unwrap();
        let outside_png = outside.path().join("outside.png");
        std::fs::write(&outside_png, b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR").unwrap();
        let escape_png = root.join("escape.png");
        symlink(&outside_png, &escape_png).unwrap();
        assert_eq!(
            resolve_media_within(escape_png.to_str().unwrap(), std::slice::from_ref(&root)).err(),
            Some(FsReadError::OutsideAllowed)
        );

        // Plain .env / .rs is not allowed on media endpoint.
        let env_file = root.join(".env");
        std::fs::write(&env_file, "TOKEN=abc\n").unwrap();
        assert!(matches!(
            resolve_media_within(env_file.to_str().unwrap(), std::slice::from_ref(&root)),
            Err(FsReadError::UnsupportedMedia)
        ));
    }

    #[tokio::test]
    async fn media_endpoints_stream_with_range_for_all_authenticated_callers() {
        let dir = tempdir().unwrap();
        let app = App::for_test(dir.path());
        let mp4 = dir.path().join("demo.mp4");
        let payload = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom0123456789abcdef";
        std::fs::write(&mp4, payload).unwrap();
        let encoded: String = form_urlencoded::Serializer::new(String::new())
            .append_pair("path", mp4.to_str().unwrap())
            .finish();
        let media_uri = format!("/v1/fs/media?{encoded}");
        let preview_uri = format!("/v1/fs/preview?{encoded}");
        let info_uri = format!("/v1/fs/media/info?{encoded}");

        let make_router = || {
            let feed = dir.path().join("feed");
            crate::router(&app, &feed)
        };

        // Deployed agents can access /v1/fs/media and /v1/fs/media/info without permission blocks.
        let agent_token = app.hub.issue_agent_token("builder-1").unwrap();
        for uri in [&media_uri, &info_uri] {
            let req = Request::builder()
                .uri(uri)
                .header(header::AUTHORIZATION, format!("Bearer {agent_token}"))
                .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
                .body(Body::empty())
                .unwrap();
            let resp = make_router().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "{uri}");
        }

        // Chief can inspect metadata and stream media as well.
        let chief_token = app.hub.issue_agent_token("chief").unwrap();
        let chief_info_req = Request::builder()
            .uri(&info_uri)
            .header(header::AUTHORIZATION, format!("Bearer {chief_token}"))
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let resp = make_router().oneshot(chief_info_req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let info: FsMediaInfo = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(info.kind, Some(MediaKind::Video));
        assert_eq!(info.mime, "video/mp4");
        assert!(info.previewable);

        let chief_media_req = Request::builder()
            .uri(&media_uri)
            .header(header::AUTHORIZATION, format!("Bearer {chief_token}"))
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let resp = make_router().oneshot(chief_media_req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "{media_uri}");
        // Unauthenticated requests are still rejected with 401.
        let unauth_req = Request::builder()
            .uri(&media_uri)
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let resp = make_router().oneshot(unauth_req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        let preview_req = Request::builder()
            .uri(&preview_uri)
            .header(header::AUTHORIZATION, format!("Bearer {agent_token}"))
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let resp = make_router().oneshot(preview_req).await.unwrap();
        assert_ne!(resp.status(), StatusCode::FORBIDDEN, "{preview_uri}");

        // Owner receives HTTP 206 Partial Content for Range requests with security headers.
        let range_req = Request::builder()
            .uri(&media_uri)
            .header(header::AUTHORIZATION, "Bearer owner")
            .header(header::RANGE, "bytes=0-11")
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let resp = make_router().oneshot(range_req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            resp.headers().get(header::CONTENT_TYPE).unwrap(),
            "video/mp4"
        );
        assert_eq!(
            resp.headers().get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
            "nosniff"
        );
        assert_eq!(
            resp.headers().get(header::CONTENT_SECURITY_POLICY).unwrap(),
            "sandbox"
        );
        let chunk = axum::body::to_bytes(resp.into_body(), 1024).await.unwrap();
        assert_eq!(&chunk[..], &payload[..12]);

        // Extension-bearing media stream route (/v1/fs/media/{name}?path=...) supports Range & HEAD
        // so AVFoundation/GStreamer can identify the container format from the URL path.
        let named_uri = format!("/v1/fs/media/demo.mp4?{encoded}");
        let named_range_req = Request::builder()
            .uri(&named_uri)
            .header(header::AUTHORIZATION, "Bearer owner")
            .header(header::RANGE, "bytes=0-11")
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let resp = make_router().oneshot(named_range_req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            resp.headers().get(header::CONTENT_TYPE).unwrap(),
            "video/mp4"
        );
        assert_eq!(resp.headers().get(header::ACCEPT_RANGES).unwrap(), "bytes");
        let named_chunk = axum::body::to_bytes(resp.into_body(), 1024).await.unwrap();
        assert_eq!(&named_chunk[..], &payload[..12]);

        let named_head_req = Request::builder()
            .method(axum::http::Method::HEAD)
            .uri(&named_uri)
            .header(header::AUTHORIZATION, "Bearer owner")
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let head_resp = make_router().oneshot(named_head_req).await.unwrap();
        assert_eq!(head_resp.status(), StatusCode::OK);
        assert_eq!(
            head_resp.headers().get(header::CONTENT_TYPE).unwrap(),
            "video/mp4"
        );
        assert_eq!(
            head_resp.headers().get(header::ACCEPT_RANGES).unwrap(),
            "bytes"
        );

        // `/v1/fs/media/info` must remain routed to JSON metadata, not `/v1/fs/media/{name}`.
        let info_check_req = Request::builder()
            .uri(&info_uri)
            .header(header::AUTHORIZATION, "Bearer owner")
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let info_resp = make_router().oneshot(info_check_req).await.unwrap();
        assert_eq!(info_resp.status(), StatusCode::OK);
        assert_eq!(
            info_resp.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/json"
        );

        // Real PDF preview endpoint renders page 1 to PNG and reports X-Pdf-Pages.
        let pdf = dir.path().join("sample.pdf");
        let minimal_pdf = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Count 1/Kids[3 0 R]>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj\nxref\n0 4\n0000000000 65535 f \n0000000009 00000 n \n0000000054 00000 n \n0000000105 00000 n \ntrailer<</Size 4/Root 1 0 R>>\nstartxref\n171\n%%EOF\n";
        std::fs::write(&pdf, minimal_pdf).unwrap();
        let pdf_encoded: String = form_urlencoded::Serializer::new(String::new())
            .append_pair("path", pdf.to_str().unwrap())
            .finish();
        let preview_req = Request::builder()
            .uri(format!("/v1/fs/preview?{pdf_encoded}&page=1"))
            .header(header::AUTHORIZATION, "Bearer owner")
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let resp = make_router().oneshot(preview_req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers().get(header::CONTENT_TYPE).unwrap(),
            "image/png"
        );
        assert_eq!(resp.headers().get(PDF_PAGES_HEADER).unwrap(), "1");
        let png = axum::body::to_bytes(resp.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn formats_imf_fixdate_timestamps() {
        assert_eq!(
            format_http_date(0).as_deref(),
            Some("Thu, 01 Jan 1970 00:00:00 GMT")
        );
        assert_eq!(
            format_http_date(784_111_777).as_deref(),
            Some("Sun, 06 Nov 1994 08:49:37 GMT")
        );
        assert_eq!(format_http_date(253_402_300_800), None);
    }

    #[tokio::test]
    async fn media_serving_hardens_head_ranges_etags_and_errors() {
        let dir = tempdir().unwrap();
        let app = App::for_test(dir.path());
        let mp4 = dir.path().join("clip.mp4");
        let payload = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom0123456789abcdef";
        std::fs::write(&mp4, payload).unwrap();
        let encoded: String = form_urlencoded::Serializer::new(String::new())
            .append_pair("path", mp4.to_str().unwrap())
            .finish();
        let media_uri = format!("/v1/fs/media/clip.mp4?{encoded}");

        let make_router = || {
            let feed = dir.path().join("feed");
            crate::router(&app, &feed)
        };

        // HEAD returns 200 with Accept-Ranges, Content-Type, ETag, Content-Length, and empty body.
        let head_req = Request::builder()
            .method(Method::HEAD)
            .uri(&media_uri)
            .header(header::AUTHORIZATION, "Bearer owner")
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let head_resp = make_router().oneshot(head_req).await.unwrap();
        assert_eq!(head_resp.status(), StatusCode::OK);
        assert_eq!(
            head_resp.headers().get(header::ACCEPT_RANGES).unwrap(),
            "bytes"
        );
        assert_eq!(
            head_resp.headers().get(header::CONTENT_TYPE).unwrap(),
            "video/mp4"
        );
        assert_eq!(
            head_resp.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-cache"
        );
        assert_eq!(
            head_resp.headers().get(header::CONTENT_LENGTH).unwrap(),
            payload.len().to_string().as_str()
        );
        let etag = head_resp
            .headers()
            .get(header::ETAG)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let last_modified = head_resp
            .headers()
            .get(header::LAST_MODIFIED)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let head_body = axum::body::to_bytes(head_resp.into_body(), 1024)
            .await
            .unwrap();
        assert!(head_body.is_empty());

        // Range: bytes=0-1 returns 206 with Content-Range, ETag, and private, no-cache.
        let range_req = Request::builder()
            .uri(&media_uri)
            .header(header::AUTHORIZATION, "Bearer owner")
            .header(header::RANGE, "bytes=0-1")
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let range_resp = make_router().oneshot(range_req).await.unwrap();
        assert_eq!(range_resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            range_resp.headers().get(header::CONTENT_RANGE).unwrap(),
            format!("bytes 0-1/{}", payload.len()).as_str()
        );
        assert_eq!(
            range_resp.headers().get(header::ETAG).unwrap(),
            etag.as_str()
        );
        assert_eq!(
            range_resp.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-cache"
        );
        let chunk = axum::body::to_bytes(range_resp.into_body(), 1024)
            .await
            .unwrap();
        assert_eq!(&chunk[..], &payload[..2]);

        // Oversized suffix Range returns 206 with full file rather than 416.
        let suffix_req = Request::builder()
            .uri(&media_uri)
            .header(header::AUTHORIZATION, "Bearer owner")
            .header(header::RANGE, "bytes=-999999")
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let suffix_resp = make_router().oneshot(suffix_req).await.unwrap();
        assert_eq!(suffix_resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            suffix_resp.headers().get(header::CONTENT_RANGE).unwrap(),
            format!("bytes 0-{}/{}", payload.len() - 1, payload.len()).as_str()
        );
        let full = axum::body::to_bytes(suffix_resp.into_body(), 1024)
            .await
            .unwrap();
        assert_eq!(&full[..], &payload[..]);

        // If-None-Match matching ETag (exact, weak, list, and wildcard) returns 304 without Content-Type.
        for inm in [
            etag.clone(),
            format!("W/{etag}"),
            format!("\"other\", {etag}"),
            "*".to_owned(),
        ] {
            let inm_req = Request::builder()
                .uri(&media_uri)
                .header(header::AUTHORIZATION, "Bearer owner")
                .header(header::IF_NONE_MATCH, inm.as_str())
                .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
                .body(Body::empty())
                .unwrap();
            let inm_resp = make_router().oneshot(inm_req).await.unwrap();
            assert_eq!(inm_resp.status(), StatusCode::NOT_MODIFIED, "{inm}");
            assert_eq!(inm_resp.headers().get(header::ETAG).unwrap(), etag.as_str());
            assert_eq!(
                inm_resp.headers().get(header::CACHE_CONTROL).unwrap(),
                "private, no-cache"
            );
            assert!(inm_resp.headers().get(header::CONTENT_TYPE).is_none());
            let body = axum::body::to_bytes(inm_resp.into_body(), 1024)
                .await
                .unwrap();
            assert!(body.is_empty());
        }

        // Non-matching If-None-Match suppresses If-Modified-Since (RFC 9110 §13.1.3).
        let mismatch_req = Request::builder()
            .uri(&media_uri)
            .header(header::AUTHORIZATION, "Bearer owner")
            .header(header::IF_NONE_MATCH, "\"stale\"")
            .header(header::IF_MODIFIED_SINCE, "Wed, 01 Jan 2099 00:00:00 GMT")
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let mismatch_resp = make_router().oneshot(mismatch_req).await.unwrap();
        assert_eq!(mismatch_resp.status(), StatusCode::OK);

        // Matching strong If-Range ETag serves 206.
        let good_if_range = Request::builder()
            .uri(&media_uri)
            .header(header::AUTHORIZATION, "Bearer owner")
            .header(header::IF_RANGE, etag.as_str())
            .header(header::RANGE, "bytes=0-3")
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let good_resp = make_router().oneshot(good_if_range).await.unwrap();
        assert_eq!(good_resp.status(), StatusCode::PARTIAL_CONTENT);
        let slice = axum::body::to_bytes(good_resp.into_body(), 1024)
            .await
            .unwrap();
        assert_eq!(&slice[..], &payload[..4]);

        // Stale strong ETag or weak ETag in If-Range ignores Range and serves 200 full body.
        for bad_if_range in ["\"stale-etag\"".to_owned(), format!("W/{etag}")] {
            let stale_req = Request::builder()
                .uri(&media_uri)
                .header(header::AUTHORIZATION, "Bearer owner")
                .header(header::IF_RANGE, bad_if_range.as_str())
                .header(header::RANGE, "bytes=0-3")
                .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
                .body(Body::empty())
                .unwrap();
            let stale_resp = make_router().oneshot(stale_req).await.unwrap();
            assert_eq!(stale_resp.status(), StatusCode::OK, "{bad_if_range}");
            let body = axum::body::to_bytes(stale_resp.into_body(), 1024)
                .await
                .unwrap();
            assert_eq!(&body[..], &payload[..]);
        }

        // Matching Last-Modified HTTP-date in If-Range serves 206; mismatched serves 200.
        let date_ok_req = Request::builder()
            .uri(&media_uri)
            .header(header::AUTHORIZATION, "Bearer owner")
            .header(header::IF_RANGE, last_modified.as_str())
            .header(header::RANGE, "bytes=0-3")
            .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
            .body(Body::empty())
            .unwrap();
        let date_ok_resp = make_router().oneshot(date_ok_req).await.unwrap();
        assert_eq!(date_ok_resp.status(), StatusCode::PARTIAL_CONTENT);

        for bad_date in ["Thu, 01 Jan 1970 00:00:00 GMT", "not-a-date"] {
            let date_bad_req = Request::builder()
                .uri(&media_uri)
                .header(header::AUTHORIZATION, "Bearer owner")
                .header(header::IF_RANGE, bad_date)
                .header(header::RANGE, "bytes=0-3")
                .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
                .body(Body::empty())
                .unwrap();
            let date_bad_resp = make_router().oneshot(date_bad_req).await.unwrap();
            assert_eq!(date_bad_resp.status(), StatusCode::OK, "{bad_date}");
        }

        // Out-of-range Range returns 416 without Content-Type or Cache-Control.
        for bad_range in ["bytes=999999-", "bytes=-0"] {
            let oor_req = Request::builder()
                .uri(&media_uri)
                .header(header::AUTHORIZATION, "Bearer owner")
                .header(header::RANGE, bad_range)
                .extension(axum::extract::ConnectInfo(crate::sockets::Connection::new()))
                .body(Body::empty())
                .unwrap();
            let oor_resp = make_router().oneshot(oor_req).await.unwrap();
            assert_eq!(
                oor_resp.status(),
                StatusCode::RANGE_NOT_SATISFIABLE,
                "{bad_range}"
            );
            assert!(oor_resp.headers().get(header::CONTENT_TYPE).is_none());
            assert!(oor_resp.headers().get(header::CACHE_CONTROL).is_none());
        }
    }
}
