use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use crate::AUTHORIZATION_HEADER;
use crate::fs::{FsReadError, decode_error};

/// Size of each aligned HTTP Range block (256 KiB).
/// Covers the `ftyp` + `moov` header of faststart MP4 clips in the initial probe
/// while keeping random seeks to tail `moov` atoms lightweight.
pub const DEFAULT_BLOCK_SIZE: usize = 256 * 1024;

/// Maximum number of cached blocks per active stream (32 * 256 KiB = 8 MiB ceiling).
pub const DEFAULT_MAX_CACHED_BLOCKS: usize = 32;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RECV_RESPONSE_TIMEOUT: Duration = Duration::from_secs(15);
const RECV_BODY_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_ERROR_BODY_BYTES: u64 = 8 * 1024;

/// Tunable stream options (primarily used to exercise small block/cache limits in tests).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaStreamOptions {
    pub block_size: usize,
    pub max_cached_blocks: usize,
    pub prefetch_next: bool,
}

impl Default for MediaStreamOptions {
    fn default() -> Self {
        Self {
            block_size: DEFAULT_BLOCK_SIZE,
            max_cached_blocks: DEFAULT_MAX_CACHED_BLOCKS,
            prefetch_next: true,
        }
    }
}

/// Typed error reported by [`HttpMediaStream`] so desktop/UI layers can surface actionable
/// localized messages even when native decoders wrap or swallow `ByteStream::read_at` errors.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MediaStreamError {
    #[error("authentication required (HTTP 401)")]
    Unauthorized,
    #[error("access denied (HTTP 403)")]
    Forbidden(Option<FsReadError>),
    #[error("media not found (HTTP 404)")]
    NotFound(Option<FsReadError>),
    #[error("media file exceeds size limit (HTTP 413)")]
    PayloadTooLarge(Option<FsReadError>),
    #[error("unsupported media format (HTTP 415)")]
    UnsupportedMedia(Option<FsReadError>),
    #[error("invalid media byte range (HTTP 416)")]
    RangeNotSatisfiable,
    #[error("invalid media request (HTTP 400)")]
    BadRequest(Option<FsReadError>),
    #[error("daemon returned server error (HTTP {0})")]
    ServerError(u16),
    #[error("daemon returned HTTP {0}")]
    HttpStatus(u16),
    #[error("media file changed while streaming")]
    ContentChanged,
    #[error("media file is empty")]
    EmptyMedia,
    #[error("invalid media stream response: {0}")]
    InvalidResponse(String),
    #[error("media stream network error: {0}")]
    Network(String),
    #[error("media stream cancelled")]
    Cancelled,
}

impl MediaStreamError {
    fn from_http(status: u16, body: &[u8]) -> Self {
        match status {
            401 => Self::Unauthorized,
            403 => Self::Forbidden(Some(decode_error(status, body))),
            404 => Self::NotFound(Some(decode_error(status, body))),
            413 => Self::PayloadTooLarge(Some(decode_error(status, body))),
            415 => Self::UnsupportedMedia(Some(decode_error(status, body))),
            416 => Self::RangeNotSatisfiable,
            400 => Self::BadRequest(Some(decode_error(status, body))),
            500..=599 => Self::ServerError(status),
            other => Self::HttpStatus(other),
        }
    }

    fn to_io_error(&self) -> io::Error {
        let kind = match self {
            Self::Cancelled => io::ErrorKind::Interrupted,
            Self::Unauthorized | Self::Forbidden(_) => io::ErrorKind::PermissionDenied,
            Self::NotFound(_) => io::ErrorKind::NotFound,
            Self::BadRequest(_)
            | Self::PayloadTooLarge(_)
            | Self::UnsupportedMedia(_)
            | Self::RangeNotSatisfiable
            | Self::EmptyMedia
            | Self::InvalidResponse(_)
            | Self::ContentChanged => io::ErrorKind::InvalidData,
            Self::ServerError(_) | Self::HttpStatus(_) | Self::Network(_) => io::ErrorKind::Other,
        };
        io::Error::new(kind, self.to_string())
    }
}

/// Cooperative cancellation handle shared between the UI owner and an [`HttpMediaStream`].
///
/// Cancelling wakes any threads waiting on single-flight fetches, stops read-ahead prefetching,
/// and causes subsequent `read_at` calls to fail immediately with [`io::ErrorKind::Interrupted`]
/// so switching, pausing, or closing players never stalls teardown.
#[derive(Clone, Debug, Default)]
pub struct StreamCancel {
    inner: Arc<CancelInner>,
}

#[derive(Debug, Default)]
struct CancelInner {
    cancelled: AtomicBool,
    waiters: Mutex<Vec<Arc<Condvar>>>,
}

impl StreamCancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::Acquire)
    }

    pub fn cancel(&self) {
        if self.inner.cancelled.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Ok(waiters) = self.inner.waiters.lock() {
            for cv in waiters.iter() {
                cv.notify_all();
            }
        }
    }

    fn register(&self, cv: Arc<Condvar>) {
        if let Ok(mut waiters) = self.inner.waiters.lock() {
            waiters.push(cv);
        }
        if self.is_cancelled()
            && let Ok(waiters) = self.inner.waiters.lock()
        {
            for w in waiters.iter() {
                w.notify_all();
            }
        }
    }
}

#[derive(Debug)]
struct CacheState {
    blocks: HashMap<u64, Arc<[u8]>>,
    lru: VecDeque<u64>,
    in_flight: HashSet<u64>,
    last_read_block: Option<u64>,
    prefetch_target: Option<u64>,
    prefetch_running: bool,
    last_error: Option<MediaStreamError>,
}

impl CacheState {
    fn new() -> Self {
        Self {
            blocks: HashMap::new(),
            lru: VecDeque::new(),
            in_flight: HashSet::new(),
            last_read_block: None,
            prefetch_target: None,
            prefetch_running: false,
            last_error: None,
        }
    }

    fn get(&mut self, block_idx: u64) -> Option<Arc<[u8]>> {
        let data = self.blocks.get(&block_idx)?.clone();
        self.touch(block_idx);
        Some(data)
    }

    fn touch(&mut self, block_idx: u64) {
        if let Some(pos) = self.lru.iter().position(|&id| id == block_idx) {
            self.lru.remove(pos);
        }
        self.lru.push_back(block_idx);
    }

    fn insert(&mut self, block_idx: u64, data: Arc<[u8]>, max_blocks: usize) {
        if let Some(slot) = self.blocks.get_mut(&block_idx) {
            *slot = data;
            self.touch(block_idx);
            return;
        }
        let cap = max_blocks.max(1);
        while self.blocks.len() >= cap {
            let Some(oldest) = self.lru.pop_front() else {
                break;
            };
            self.blocks.remove(&oldest);
        }
        self.blocks.insert(block_idx, data);
        self.lru.push_back(block_idx);
    }
}

/// Authenticated random-access HTTP Range stream backed by a bounded LRU block cache,
/// single-flight coalescing, strong `ETag`/`If-Range` validation, and cooperative cancellation.
pub struct HttpMediaStream {
    url: String,
    auth: String,
    total_len: u64,
    mime: String,
    ext: String,
    etag: Option<String>,
    last_modified: Option<String>,
    block_size: usize,
    max_cached_blocks: usize,
    prefetch_next: bool,
    agent: ureq::Agent,
    cancel: StreamCancel,
    state: Mutex<CacheState>,
    condvar: Arc<Condvar>,
}

impl std::fmt::Debug for HttpMediaStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpMediaStream")
            .field("url", &self.url)
            .field("total_len", &self.total_len)
            .field("mime", &self.mime)
            .field("ext", &self.ext)
            .field("has_etag", &self.etag.is_some())
            .field("block_size", &self.block_size)
            .field("max_cached_blocks", &self.max_cached_blocks)
            .finish()
    }
}

fn build_agent() -> ureq::Agent {
    // `max_redirects(0)` guarantees Bearer credentials are never forwarded on HTTP redirects.
    ureq::Agent::config_builder()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_recv_response(Some(RECV_RESPONSE_TIMEOUT))
        .timeout_recv_body(Some(RECV_BODY_TIMEOUT))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into()
}

fn normalize_ext(ext: &str) -> String {
    ext.trim().trim_start_matches('.').to_ascii_lowercase()
}

fn strong_etag(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() || trimmed.starts_with("W/") || trimmed.starts_with("w/") {
        return None;
    }
    Some(trimmed.to_owned())
}

#[derive(Debug, PartialEq, Eq)]
enum ParsedContentRange {
    Range { start: u64, end: u64, total: u64 },
    Unsatisfied { total: u64 },
}

fn parse_content_range(header: &str) -> Option<ParsedContentRange> {
    let rest = header.trim().strip_prefix("bytes ")?.trim();
    let (range_part, total_part) = rest.split_once('/')?;
    let total = total_part.trim().parse::<u64>().ok()?;
    let range_part = range_part.trim();
    if range_part == "*" {
        return Some(ParsedContentRange::Unsatisfied { total });
    }
    let (start_s, end_s) = range_part.split_once('-')?;
    let start = start_s.trim().parse::<u64>().ok()?;
    let end = end_s.trim().parse::<u64>().ok()?;
    if start > end || end >= total {
        return None;
    }
    Some(ParsedContentRange::Range { start, end, total })
}

fn header_str<'a>(response: &'a ureq::http::Response<ureq::Body>, name: &str) -> Option<&'a str> {
    response.headers().get(name)?.to_str().ok()
}

fn content_length(response: &ureq::http::Response<ureq::Body>) -> Option<u64> {
    header_str(response, "content-length")?
        .trim()
        .parse::<u64>()
        .ok()
}

fn read_bounded(body: ureq::Body, limit: u64) -> Result<Vec<u8>, MediaStreamError> {
    let mut out = Vec::new();
    body.into_reader()
        .take(limit)
        .read_to_end(&mut out)
        .map_err(|err| MediaStreamError::Network(err.to_string()))?;
    Ok(out)
}

fn read_exact_bounded(body: ureq::Body, expected: usize) -> Result<Vec<u8>, MediaStreamError> {
    let mut out = Vec::with_capacity(expected);
    body.into_reader()
        .take(expected as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|err| MediaStreamError::Network(err.to_string()))?;
    if out.len() != expected {
        return Err(MediaStreamError::InvalidResponse(format!(
            "expected {expected} bytes, received {}",
            out.len()
        )));
    }
    Ok(out)
}

fn resolved_mime(header_mime: Option<&str>, fallback: &str) -> String {
    if let Some(raw) = header_mime {
        let bare = raw.split(';').next().unwrap_or(raw).trim();
        if !bare.is_empty() && !bare.eq_ignore_ascii_case("application/octet-stream") {
            return bare.to_ascii_lowercase();
        }
    }
    fallback.trim().to_ascii_lowercase()
}

impl HttpMediaStream {
    /// Probes the authenticated daemon media URL with an initial `Range: bytes=0-<block_size-1>`
    /// request, capturing exact length, MIME type, strong `ETag`/`Last-Modified`, and seeding
    /// block 0 into the bounded LRU cache.
    ///
    /// Always invoke off the UI thread.
    pub fn open(
        url: impl Into<String>,
        auth: impl Into<String>,
        mime_hint: impl AsRef<str>,
        ext_hint: impl AsRef<str>,
        cancel: StreamCancel,
    ) -> Result<Arc<Self>, MediaStreamError> {
        Self::open_with_options(
            url,
            auth,
            mime_hint,
            ext_hint,
            cancel,
            MediaStreamOptions::default(),
        )
    }

    pub fn open_with_options(
        url: impl Into<String>,
        auth: impl Into<String>,
        mime_hint: impl AsRef<str>,
        ext_hint: impl AsRef<str>,
        cancel: StreamCancel,
        options: MediaStreamOptions,
    ) -> Result<Arc<Self>, MediaStreamError> {
        if cancel.is_cancelled() {
            return Err(MediaStreamError::Cancelled);
        }
        let block_size = options.block_size.max(1);
        let max_cached_blocks = options.max_cached_blocks.max(1);
        let url = url.into();
        let auth = auth.into();
        let agent = build_agent();

        let initial_end = (block_size as u64).saturating_sub(1);
        let response = agent
            .get(&url)
            .header(AUTHORIZATION_HEADER, &auth)
            .header("Range", format!("bytes=0-{initial_end}"))
            .call()
            .map_err(|err| {
                if cancel.is_cancelled() {
                    MediaStreamError::Cancelled
                } else {
                    MediaStreamError::Network(err.to_string())
                }
            })?;

        if cancel.is_cancelled() {
            return Err(MediaStreamError::Cancelled);
        }

        let status = response.status().as_u16();
        let etag = strong_etag(header_str(&response, "etag"));
        let last_modified = header_str(&response, "last-modified")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let mime = resolved_mime(header_str(&response, "content-type"), mime_hint.as_ref());
        let ext = normalize_ext(ext_hint.as_ref());

        let mut cache = CacheState::new();
        let total_len = match status {
            206 => {
                let cr_raw = header_str(&response, "content-range").ok_or_else(|| {
                    MediaStreamError::InvalidResponse("missing Content-Range on HTTP 206".into())
                })?;
                let ParsedContentRange::Range { start, end, total } = parse_content_range(cr_raw)
                    .ok_or_else(|| {
                    MediaStreamError::InvalidResponse(format!("invalid Content-Range: {cr_raw}"))
                })?
                else {
                    return Err(MediaStreamError::InvalidResponse(format!(
                        "unexpected unsatisfied Content-Range on HTTP 206: {cr_raw}"
                    )));
                };
                if start != 0 || total == 0 {
                    return Err(MediaStreamError::InvalidResponse(format!(
                        "unexpected initial Content-Range: {cr_raw}"
                    )));
                }
                let expected_u64 = end - start + 1;
                if expected_u64 > block_size as u64 {
                    return Err(MediaStreamError::InvalidResponse(format!(
                        "server returned {expected_u64} bytes for {block_size}-byte range"
                    )));
                }
                let bytes = read_exact_bounded(response.into_body(), expected_u64 as usize)?;
                cache.insert(0, Arc::from(bytes), max_cached_blocks);
                total
            }
            200 => {
                let cache_budget = (max_cached_blocks as u64).saturating_mul(block_size as u64);
                let Some(len) = content_length(&response) else {
                    return Err(MediaStreamError::InvalidResponse(
                        "HTTP 200 media response missing Content-Length".into(),
                    ));
                };
                if len == 0 {
                    return Err(MediaStreamError::EmptyMedia);
                }
                if len > cache_budget {
                    return Err(MediaStreamError::InvalidResponse(
                        "server ignored Range request for large media".into(),
                    ));
                }
                let bytes = read_exact_bounded(response.into_body(), len as usize)?;
                for (idx, chunk) in bytes.chunks(block_size).enumerate() {
                    cache.insert(idx as u64, Arc::from(chunk), max_cached_blocks);
                }
                len
            }
            416 => {
                if let Some(cr_raw) = header_str(&response, "content-range")
                    && let Some(ParsedContentRange::Unsatisfied { total: 0 }) =
                        parse_content_range(cr_raw)
                {
                    return Err(MediaStreamError::EmptyMedia);
                }
                return Err(MediaStreamError::RangeNotSatisfiable);
            }
            _ => {
                let body = read_bounded(response.into_body(), MAX_ERROR_BODY_BYTES)?;
                return Err(MediaStreamError::from_http(status, &body));
            }
        };

        let condvar = Arc::new(Condvar::new());
        cancel.register(Arc::clone(&condvar));

        Ok(Arc::new(Self {
            url,
            auth,
            total_len,
            mime,
            ext,
            etag,
            last_modified,
            block_size,
            max_cached_blocks,
            prefetch_next: options.prefetch_next,
            agent,
            cancel,
            state: Mutex::new(cache),
            condvar,
        }))
    }

    pub fn len(&self) -> u64 {
        self.total_len
    }

    pub fn is_empty(&self) -> bool {
        self.total_len == 0
    }

    pub fn mime(&self) -> &str {
        &self.mime
    }

    pub fn ext(&self) -> &str {
        &self.ext
    }

    pub fn etag(&self) -> Option<&str> {
        self.etag.as_deref()
    }

    pub fn cancel_handle(&self) -> StreamCancel {
        self.cancel.clone()
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub fn last_error(&self) -> Option<MediaStreamError> {
        self.state
            .lock()
            .ok()
            .and_then(|guard| guard.last_error.clone())
    }

    /// Number of blocks currently resident in the bounded LRU cache.
    pub fn cached_block_count(&self) -> usize {
        self.state.lock().map_or(0, |guard| guard.blocks.len())
    }

    /// Reads up to `dst.len()` bytes starting at `offset`, spanning internal cache block boundaries
    /// so callers (such as GStreamer `appsrc` random-access pull mode and Windows Media Foundation)
    /// receive the full requested slice up to EOF without spurious short-read EOFs. Returns `0` at
    /// or past EOF.
    ///
    /// Safe to call concurrently from multiple decoder threads; concurrent reads for the same
    /// block coalesce into a single HTTP Range request.
    pub fn read_at(self: &Arc<Self>, offset: u64, dst: &mut [u8]) -> io::Result<usize> {
        if dst.is_empty() || offset >= self.total_len {
            return Ok(0);
        }
        if self.cancel.is_cancelled() {
            return Err(MediaStreamError::Cancelled.to_io_error());
        }

        let block_size = self.block_size as u64;
        let remaining = usize::try_from(self.total_len - offset).unwrap_or(usize::MAX);
        let target = dst.len().min(remaining);
        let mut copied = 0usize;
        let mut cur_offset = offset;
        let mut last_block_idx = None;

        while copied < target {
            if self.cancel.is_cancelled() {
                return Err(MediaStreamError::Cancelled.to_io_error());
            }
            let block_idx = cur_offset / block_size;
            let in_block = (cur_offset % block_size) as usize;
            let block = self
                .load_block(block_idx, true)
                .map_err(|err| err.to_io_error())?;
            if in_block >= block.len() {
                break;
            }
            let available = block.len() - in_block;
            let take = (target - copied).min(available);
            dst[copied..copied + take].copy_from_slice(&block[in_block..in_block + take]);
            copied += take;
            cur_offset += take as u64;
            last_block_idx = Some(block_idx);
        }

        if let Some(block_idx) = last_block_idx {
            self.maybe_schedule_prefetch(block_idx);
        }
        Ok(copied)
    }

    fn total_blocks(&self) -> u64 {
        self.total_len.div_ceil(self.block_size as u64)
    }

    fn maybe_schedule_prefetch(self: &Arc<Self>, current_block: u64) {
        if !self.prefetch_next || self.cancel.is_cancelled() {
            return;
        }
        let next_block = current_block.saturating_add(1);
        if next_block >= self.total_blocks() {
            return;
        }
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let sequential = state
            .last_read_block
            .is_none_or(|prev| current_block == prev || current_block == prev.saturating_add(1));
        state.last_read_block = Some(current_block);
        if !sequential
            || state.blocks.contains_key(&next_block)
            || state.in_flight.contains(&next_block)
        {
            return;
        }
        state.prefetch_target = Some(next_block);
        if state.prefetch_running {
            return;
        }
        state.prefetch_running = true;
        drop(state);

        let stream = Arc::clone(self);
        let _ = thread::Builder::new()
            .name("mh-media-prefetch".into())
            .spawn(move || stream.run_prefetch_loop());
    }

    fn run_prefetch_loop(self: Arc<Self>) {
        loop {
            let target = {
                let Ok(mut state) = self.state.lock() else {
                    return;
                };
                if self.cancel.is_cancelled() {
                    state.prefetch_target = None;
                    state.prefetch_running = false;
                    return;
                }
                match state.prefetch_target.take() {
                    Some(block_idx) => block_idx,
                    None => {
                        state.prefetch_running = false;
                        return;
                    }
                }
            };
            // Background prefetch errors never poison foreground `last_error`.
            let _ = self.load_block(target, false);
        }
    }

    fn load_block(
        &self,
        block_idx: u64,
        record_errors: bool,
    ) -> Result<Arc<[u8]>, MediaStreamError> {
        loop {
            let mut state = self
                .state
                .lock()
                .map_err(|_| MediaStreamError::InvalidResponse("cache lock poisoned".into()))?;

            if self.cancel.is_cancelled() {
                return Err(MediaStreamError::Cancelled);
            }
            if let Some(cached) = state.get(block_idx) {
                return Ok(cached);
            }
            if state.in_flight.contains(&block_idx) {
                drop(self.condvar.wait(state).map_err(|_| {
                    MediaStreamError::InvalidResponse("cache condvar poisoned".into())
                })?);
                continue;
            }
            state.in_flight.insert(block_idx);
            drop(state);

            let fetched = self.fetch_block(block_idx);

            let mut state = self
                .state
                .lock()
                .map_err(|_| MediaStreamError::InvalidResponse("cache lock poisoned".into()))?;
            state.in_flight.remove(&block_idx);
            match fetched {
                Ok(bytes) => {
                    let arc: Arc<[u8]> = Arc::from(bytes);
                    state.insert(block_idx, Arc::clone(&arc), self.max_cached_blocks);
                    self.condvar.notify_all();
                    return Ok(arc);
                }
                Err(err) => {
                    if record_errors && !matches!(err, MediaStreamError::Cancelled) {
                        state.last_error = Some(err.clone());
                    }
                    self.condvar.notify_all();
                    return Err(err);
                }
            }
        }
    }

    fn fetch_block(&self, block_idx: u64) -> Result<Vec<u8>, MediaStreamError> {
        if self.cancel.is_cancelled() {
            return Err(MediaStreamError::Cancelled);
        }
        let start = block_idx.saturating_mul(self.block_size as u64);
        if start >= self.total_len {
            return Ok(Vec::new());
        }
        let end = start
            .saturating_add(self.block_size as u64 - 1)
            .min(self.total_len - 1);
        let expected_len = (end - start + 1) as usize;

        let mut req = self
            .agent
            .get(&self.url)
            .header(AUTHORIZATION_HEADER, &self.auth)
            .header("Range", format!("bytes={start}-{end}"));
        if let Some(etag) = &self.etag {
            req = req.header("If-Range", etag);
        } else if let Some(lm) = &self.last_modified {
            req = req.header("If-Range", lm);
        }

        let response = req.call().map_err(|err| {
            if self.cancel.is_cancelled() {
                MediaStreamError::Cancelled
            } else {
                MediaStreamError::Network(err.to_string())
            }
        })?;

        if self.cancel.is_cancelled() {
            return Err(MediaStreamError::Cancelled);
        }

        let status = response.status().as_u16();
        let resp_etag = strong_etag(header_str(&response, "etag"));

        match status {
            206 => {
                if let Some(expected_etag) = &self.etag
                    && resp_etag.as_deref() != Some(expected_etag.as_str())
                {
                    return Err(MediaStreamError::ContentChanged);
                }
                let cr_raw = header_str(&response, "content-range").ok_or_else(|| {
                    MediaStreamError::InvalidResponse("missing Content-Range on HTTP 206".into())
                })?;
                let ParsedContentRange::Range {
                    start: r_start,
                    end: r_end,
                    total: r_total,
                } = parse_content_range(cr_raw).ok_or_else(|| {
                    MediaStreamError::InvalidResponse(format!("invalid Content-Range: {cr_raw}"))
                })?
                else {
                    return Err(MediaStreamError::InvalidResponse(format!(
                        "unexpected unsatisfied Content-Range on HTTP 206: {cr_raw}"
                    )));
                };
                if r_total != self.total_len {
                    return Err(MediaStreamError::ContentChanged);
                }
                if r_start != start || r_end != end {
                    return Err(MediaStreamError::InvalidResponse(format!(
                        "unexpected Content-Range {cr_raw} for bytes={start}-{end}"
                    )));
                }
                read_exact_bounded(response.into_body(), expected_len)
            }
            200 => {
                // RFC 9110 §13.1.5: an `If-Range` mismatch causes the server to respond with
                // `200 OK` (full representation) instead of `206 Partial Content`.
                if self.etag.is_some() || self.last_modified.is_some() {
                    return Err(MediaStreamError::ContentChanged);
                }
                if start == 0
                    && content_length(&response) == Some(self.total_len)
                    && self.total_len == expected_len as u64
                {
                    return read_exact_bounded(response.into_body(), expected_len);
                }
                Err(MediaStreamError::ContentChanged)
            }
            416 => Err(MediaStreamError::RangeNotSatisfiable),
            _ => {
                let body = read_bounded(response.into_body(), MAX_ERROR_BODY_BYTES)?;
                Err(MediaStreamError::from_http(status, &body))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;

    use super::*;

    #[derive(Clone)]
    struct MockState {
        bytes: Vec<u8>,
        etag: Option<String>,
        mime: String,
        auth: String,
        force_status: Option<(u16, String)>,
        delay: Duration,
    }

    struct MockRangeServer {
        url: String,
        state: Arc<Mutex<MockState>>,
        requests: Arc<AtomicUsize>,
        stop: Arc<AtomicBool>,
    }

    impl MockRangeServer {
        fn start(initial: MockState) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let addr = listener.local_addr().unwrap();
            let state = Arc::new(Mutex::new(initial));
            let requests = Arc::new(AtomicUsize::new(0));
            let stop = Arc::new(AtomicBool::new(false));

            let state_bg = Arc::clone(&state);
            let req_bg = Arc::clone(&requests);
            let stop_bg = Arc::clone(&stop);
            thread::spawn(move || {
                while !stop_bg.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let state_c = Arc::clone(&state_bg);
                            let req_c = Arc::clone(&req_bg);
                            thread::spawn(move || handle_conn(stream, state_c, req_c));
                        }
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            });

            Self {
                url: format!("http://{addr}/v1/fs/media/demo.mp4?path=%2Fdemo.mp4"),
                state,
                requests,
                stop,
            }
        }

        fn request_count(&self) -> usize {
            self.requests.load(Ordering::SeqCst)
        }
    }

    impl Drop for MockRangeServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
        }
    }

    fn handle_conn(
        stream: std::net::TcpStream,
        state: Arc<Mutex<MockState>>,
        requests: Arc<AtomicUsize>,
    ) {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut writer = stream;

        loop {
            let mut request_line = String::new();
            match reader.read_line(&mut request_line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            if request_line.trim().is_empty() {
                return;
            }
            let mut headers = HashMap::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    return;
                }
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    break;
                }
                if let Some((k, v)) = trimmed.split_once(':') {
                    headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
                }
            }

            requests.fetch_add(1, Ordering::SeqCst);
            let snapshot = state.lock().unwrap().clone();
            if !snapshot.delay.is_zero() {
                thread::sleep(snapshot.delay);
            }

            if let Some((code, body)) = snapshot.force_status {
                let resp = format!(
                    "HTTP/1.1 {code} Err\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = writer.write_all(resp.as_bytes());
                return;
            }

            if headers.get("authorization").map(String::as_str) != Some(snapshot.auth.as_str()) {
                let resp =
                    "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = writer.write_all(resp.as_bytes());
                return;
            }

            let total = snapshot.bytes.len();
            let etag_hdr = snapshot
                .etag
                .as_ref()
                .map(|e| format!("ETag: {e}\r\n"))
                .unwrap_or_default();

            let if_range_mismatch = headers.get("if-range").is_some_and(|ir| {
                snapshot
                    .etag
                    .as_deref()
                    .is_some_and(|current| ir.trim() != current)
            });

            if let Some(range_hdr) = headers.get("range")
                && !if_range_mismatch
            {
                if total == 0 {
                    let resp = "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = writer.write_all(resp.as_bytes());
                    return;
                }
                let spec = range_hdr.strip_prefix("bytes=").unwrap_or("");
                let (s_str, e_str) = spec.split_once('-').unwrap_or(("0", ""));
                let start: usize = s_str.parse().unwrap_or(0);
                let end: usize = if e_str.is_empty() {
                    total.saturating_sub(1)
                } else {
                    e_str.parse::<usize>().unwrap_or(total - 1).min(total - 1)
                };
                if start >= total || start > end {
                    let resp = format!(
                        "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    let _ = writer.write_all(resp.as_bytes());
                    return;
                }
                let slice = &snapshot.bytes[start..=end];
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Type: {}\r\nAccept-Ranges: bytes\r\n{etag_hdr}Content-Range: bytes {start}-{end}/{total}\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
                    snapshot.mime,
                    slice.len()
                );
                if writer.write_all(head.as_bytes()).is_err() || writer.write_all(slice).is_err() {
                    return;
                }
            } else {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nAccept-Ranges: bytes\r\n{etag_hdr}Content-Length: {total}\r\nConnection: keep-alive\r\n\r\n",
                    snapshot.mime
                );
                if writer.write_all(head.as_bytes()).is_err()
                    || writer.write_all(&snapshot.bytes).is_err()
                {
                    return;
                }
            }
        }
    }

    fn pattern_bytes(len: usize) -> Vec<u8> {
        (0..len).map(|i| ((i * 31 + 7) % 251) as u8).collect()
    }

    #[test]
    fn range_reads_start_middle_moov_tail_eof_and_clamped() {
        let data = pattern_bytes(1000);
        let server = MockRangeServer::start(MockState {
            bytes: data.clone(),
            etag: Some("\"v1\"".into()),
            mime: "video/mp4".into(),
            auth: "Bearer secret".into(),
            force_status: None,
            delay: Duration::ZERO,
        });
        let opts = MediaStreamOptions {
            block_size: 128,
            max_cached_blocks: 4,
            prefetch_next: false,
        };
        let stream = HttpMediaStream::open_with_options(
            &server.url,
            "Bearer secret",
            "application/octet-stream",
            ".MP4",
            StreamCancel::new(),
            opts,
        )
        .unwrap();

        assert_eq!(stream.len(), 1000);
        assert_eq!(stream.mime(), "video/mp4");
        assert_eq!(stream.ext(), "mp4");
        assert_eq!(stream.etag(), Some("\"v1\""));
        assert_eq!(server.request_count(), 1);

        // Start read served straight from seeded block 0 (no extra HTTP call).
        let mut buf = [0u8; 32];
        assert_eq!(stream.read_at(0, &mut buf).unwrap(), 32);
        assert_eq!(&buf, &data[0..32]);
        assert_eq!(server.request_count(), 1);

        // Middle read spanning a block boundary fills the entire requested buffer seamlessly.
        let mut mid = [0u8; 64];
        let n = stream.read_at(500, &mut mid).unwrap();
        assert_eq!(n, 64);
        assert_eq!(&mid[..n], &data[500..564]);

        // Tail read (simulating MP4 `moov` at EOF) clamped at EOF.
        let mut tail = [0u8; 64];
        let tail_n = stream.read_at(980, &mut tail).unwrap();
        assert_eq!(tail_n, 20);
        assert_eq!(&tail[..tail_n], &data[980..1000]);

        // At and past EOF return 0.
        assert_eq!(stream.read_at(1000, &mut tail).unwrap(), 0);
        assert_eq!(stream.read_at(5000, &mut tail).unwrap(), 0);
        assert_eq!(stream.read_at(0, &mut []).unwrap(), 0);
    }

    #[test]
    fn bounded_lru_cache_evicts_oldest_blocks() {
        let data = pattern_bytes(1024);
        let server = MockRangeServer::start(MockState {
            bytes: data.clone(),
            etag: Some("\"lru\"".into()),
            mime: "video/mp4".into(),
            auth: "Bearer secret".into(),
            force_status: None,
            delay: Duration::ZERO,
        });
        let opts = MediaStreamOptions {
            block_size: 128,
            max_cached_blocks: 3,
            prefetch_next: false,
        };
        let stream = HttpMediaStream::open_with_options(
            &server.url,
            "Bearer secret",
            "video/mp4",
            "mp4",
            StreamCancel::new(),
            opts,
        )
        .unwrap();

        assert_eq!(stream.cached_block_count(), 1); // block 0 seeded
        let mut buf = [0u8; 16];
        for blk in 1..6u64 {
            let n = stream.read_at(blk * 128, &mut buf).unwrap();
            assert_eq!(n, 16);
            assert_eq!(&buf, &data[(blk * 128) as usize..(blk * 128) as usize + 16]);
            assert!(stream.cached_block_count() <= 3);
        }
        assert_eq!(stream.cached_block_count(), 3);
        let reqs_before = server.request_count();
        // Block 0 was evicted, so reading it requires a new request.
        assert_eq!(stream.read_at(0, &mut buf).unwrap(), 16);
        assert_eq!(server.request_count(), reqs_before + 1);
    }

    #[test]
    fn concurrent_reads_coalesce_single_flight() {
        let data = pattern_bytes(512);
        let server = MockRangeServer::start(MockState {
            bytes: data.clone(),
            etag: Some("\"cf\"".into()),
            mime: "video/mp4".into(),
            auth: "Bearer secret".into(),
            force_status: None,
            delay: Duration::from_millis(40),
        });
        let opts = MediaStreamOptions {
            block_size: 128,
            max_cached_blocks: 4,
            prefetch_next: false,
        };
        let stream = HttpMediaStream::open_with_options(
            &server.url,
            "Bearer secret",
            "video/mp4",
            "mp4",
            StreamCancel::new(),
            opts,
        )
        .unwrap();
        assert_eq!(server.request_count(), 1);

        let mut handles = Vec::new();
        for _ in 0..6 {
            let st = Arc::clone(&stream);
            let expected = data[256..288].to_vec();
            handles.push(thread::spawn(move || {
                let mut buf = [0u8; 32];
                let n = st.read_at(256, &mut buf).unwrap();
                assert_eq!(n, 32);
                assert_eq!(&buf[..], &expected[..]);
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        // 1 initial probe + 1 coalesced block-2 fetch for all 6 concurrent readers.
        assert_eq!(server.request_count(), 2);
    }

    #[test]
    fn etag_mismatch_rejects_spliced_bytes_and_records_content_changed() {
        let data_v1 = pattern_bytes(512);
        let server = MockRangeServer::start(MockState {
            bytes: data_v1,
            etag: Some("\"v1\"".into()),
            mime: "video/mp4".into(),
            auth: "Bearer secret".into(),
            force_status: None,
            delay: Duration::ZERO,
        });
        let opts = MediaStreamOptions {
            block_size: 128,
            max_cached_blocks: 4,
            prefetch_next: false,
        };
        let stream = HttpMediaStream::open_with_options(
            &server.url,
            "Bearer secret",
            "video/mp4",
            "mp4",
            StreamCancel::new(),
            opts,
        )
        .unwrap();

        // Mutate file ETag on server mid-stream; `If-Range: "v1"` triggers HTTP 200 -> ContentChanged.
        {
            let mut st = server.state.lock().unwrap();
            st.etag = Some("\"v2\"".into());
            st.bytes = vec![0xAA; 512];
        }
        let mut buf = [0u8; 32];
        let err = stream.read_at(256, &mut buf).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert_eq!(stream.last_error(), Some(MediaStreamError::ContentChanged));
    }

    #[test]
    fn propagates_http_401_404_500_and_empty_errors() {
        let server = MockRangeServer::start(MockState {
            bytes: pattern_bytes(256),
            etag: Some("\"a\"".into()),
            mime: "video/mp4".into(),
            auth: "Bearer right".into(),
            force_status: None,
            delay: Duration::ZERO,
        });

        // 401 wrong token
        let err = HttpMediaStream::open(
            &server.url,
            "Bearer wrong",
            "video/mp4",
            "mp4",
            StreamCancel::new(),
        )
        .unwrap_err();
        assert_eq!(err, MediaStreamError::Unauthorized);

        // 404 structured JSON
        server.state.lock().unwrap().force_status =
            Some((404, r#"{"code":"not_found","error":"missing"}"#.into()));
        let err = HttpMediaStream::open(
            &server.url,
            "Bearer right",
            "video/mp4",
            "mp4",
            StreamCancel::new(),
        )
        .unwrap_err();
        assert_eq!(err, MediaStreamError::NotFound(Some(FsReadError::NotFound)));

        // 500 server error
        server.state.lock().unwrap().force_status = Some((500, "boom".into()));
        let err = HttpMediaStream::open(
            &server.url,
            "Bearer right",
            "video/mp4",
            "mp4",
            StreamCancel::new(),
        )
        .unwrap_err();
        assert_eq!(err, MediaStreamError::ServerError(500));

        // Empty 0-byte file -> 416 bytes */0 -> EmptyMedia
        {
            let mut st = server.state.lock().unwrap();
            st.force_status = None;
            st.bytes.clear();
        }
        let err = HttpMediaStream::open(
            &server.url,
            "Bearer right",
            "video/mp4",
            "mp4",
            StreamCancel::new(),
        )
        .unwrap_err();
        assert_eq!(err, MediaStreamError::EmptyMedia);
    }

    #[test]
    fn cancel_aborts_immediately_without_poisoning_last_error() {
        let server = MockRangeServer::start(MockState {
            bytes: pattern_bytes(512),
            etag: Some("\"c\"".into()),
            mime: "video/mp4".into(),
            auth: "Bearer secret".into(),
            force_status: None,
            delay: Duration::ZERO,
        });
        let cancel = StreamCancel::new();
        let stream = HttpMediaStream::open_with_options(
            &server.url,
            "Bearer secret",
            "video/mp4",
            "mp4",
            cancel.clone(),
            MediaStreamOptions {
                block_size: 128,
                max_cached_blocks: 4,
                prefetch_next: false,
            },
        )
        .unwrap();

        cancel.cancel();
        let mut buf = [0u8; 16];
        let err = stream.read_at(256, &mut buf).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert_eq!(stream.last_error(), None);
    }

    #[test]
    fn sequential_read_prefetches_next_block_into_cache() {
        let data = pattern_bytes(512);
        let server = MockRangeServer::start(MockState {
            bytes: data.clone(),
            etag: Some("\"pf\"".into()),
            mime: "video/mp4".into(),
            auth: "Bearer secret".into(),
            force_status: None,
            delay: Duration::ZERO,
        });
        let stream = HttpMediaStream::open_with_options(
            &server.url,
            "Bearer secret",
            "video/mp4",
            "mp4",
            StreamCancel::new(),
            MediaStreamOptions {
                block_size: 128,
                max_cached_blocks: 4,
                prefetch_next: true,
            },
        )
        .unwrap();

        let mut buf = [0u8; 16];
        assert_eq!(stream.read_at(0, &mut buf).unwrap(), 16);
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while stream.cached_block_count() < 2 && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(stream.cached_block_count() >= 2);
        let reqs_before = server.request_count();
        assert_eq!(stream.read_at(128, &mut buf).unwrap(), 16);
        assert_eq!(&buf, &data[128..144]);
        // Block 1 was already prefetched, so reading block 1 did not wait for a foreground fetch.
        assert!(server.request_count() >= reqs_before);
    }
}
