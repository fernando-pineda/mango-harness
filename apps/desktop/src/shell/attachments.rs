use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use mh_client::{
    Endpoint, FsMediaInfo, FsReadError, HttpMediaStream, MediaStreamError, StreamCancel,
    fs_media_path, fs_media_stream_path, fs_preview_path,
};
use mh_protocol::chat::{Attachment, AttachmentKind};
use rune::{
    ByteStream, ClipboardContent, Color, Cursor, Cx, Drag, El, FileDialogFilesResult,
    FileDialogOptions, Icon, Image, ImageError, ImageId, Key, KeyEvent, Live, LiveRev,
    MagnifyEvent, MediaSource as RuneMediaSource, MediaStream, Phase, PhysicalKeyCode, Player,
    PlayerState, PointerButton, SurfaceFit, Tx, WheelEvent, col, el, icon, row, text,
};
use rune_kit_core::image_zoom::math::{self as zoom_math, FIT_VIEW, STEP, ZoomBounds, ZoomView};

use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::file_link::{
    FileTarget, InlineFileMedia, InlineMediaSource, MediaKind, contains_inline_media_candidate,
    extract_file_media,
};
use crate::ui::video_player::{
    self, CONTROLS_BAR_H, DEFAULT_INLINE_H, DEFAULT_INLINE_W, MAX_INLINE_H, MIN_INLINE_H,
    MIN_INLINE_W, VideoPlayer, VideoPlayerActions, VideoPlayerLabels, VideoPlayerState,
};
use crate::ui::{self, Button, ButtonKind, ButtonSize, CloseSize, icons, mono, sans};

const MAX_UPLOAD_BYTES: u64 = 256 << 20;
const MAX_VIDEO_FETCH_BYTES: usize = 512 * 1024 * 1024;
const DENSITY: f32 = 2.0;
const SMALLEST_PX: f32 = 256.0;
const WHOLE: u32 = 0;
const TILE: f32 = 56.0;
const MAX_CHAT_IMAGE_W: f32 = 360.0;
const MAX_CHAT_IMAGE_H: f32 = 300.0;
const AUDIO_CARD_W: f32 = 320.0;
const PDF_CARD_W: f32 = 248.0;
const PDF_PREVIEW_H: f32 = 176.0;
const PLAYER_POLL_SECS: f64 = 0.25;
const MAX_LIGHTBOX_ZOOM: f32 = 6.0;
const ZOOM_EPS: f32 = 0.01;
static TMP_NONCE: AtomicU64 = AtomicU64::new(1);

static PLUGIN_DOCUMENTS: Icon = Icon::svg(
    "attachment-documents",
    include_str!("../../assets/attachments/plugin-documents.svg"),
);
static PLUGIN_DOCUMENTS_DARK: Icon = Icon::svg(
    "attachment-documents-dark",
    include_str!("../../assets/attachments/plugin-documents-dark.svg"),
);
static PLUGIN_SPREADSHEETS: Icon = Icon::svg(
    "attachment-spreadsheets",
    include_str!("../../assets/attachments/plugin-spreadsheets.svg"),
);
static PLUGIN_PRESENTATIONS: Icon = Icon::svg(
    "attachment-presentations",
    include_str!("../../assets/attachments/plugin-presentations.svg"),
);
static PLUGIN_CODEBLOCKS: Icon = Icon::svg(
    "attachment-codeblocks",
    include_str!("../../assets/attachments/plugin-codeblocks.svg"),
);
static PLUGIN_VIDEOS: Icon = Icon::svg(
    "attachment-videos",
    include_str!("../../assets/attachments/plugin-videos.svg"),
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileKind {
    Image,
    Video,
    Audio,
    Document,
    Spreadsheet,
    Presentation,
    Code,
    File,
}

impl TileKind {
    pub fn classify(name: &str, mime: &str) -> Self {
        let lower_mime = mime.to_ascii_lowercase();
        if lower_mime.starts_with("image/") {
            return Self::Image;
        }
        if lower_mime.starts_with("video/") {
            return Self::Video;
        }
        if lower_mime.starts_with("audio/") {
            return Self::Audio;
        }
        let ext = extension_of(name);
        if matches!(
            ext.as_str(),
            ".png" | ".jpg" | ".jpeg" | ".webp" | ".gif" | ".heic" | ".heif" | ".avif" | ".svg"
        ) {
            return Self::Image;
        }
        if matches!(
            ext.as_str(),
            ".mp4" | ".mov" | ".webm" | ".m4v" | ".mkv" | ".avi"
        ) {
            return Self::Video;
        }
        if matches!(
            ext.as_str(),
            ".mp3" | ".m4a" | ".wav" | ".ogg" | ".flac" | ".aac"
        ) {
            return Self::Audio;
        }
        if matches!(
            ext.as_str(),
            ".csv" | ".tsv" | ".xls" | ".xlsx" | ".xlsm" | ".ods" | ".numbers"
        ) || lower_mime.contains("spreadsheet")
            || lower_mime.contains("excel")
            || lower_mime == "text/csv"
        {
            return Self::Spreadsheet;
        }
        if matches!(ext.as_str(), ".ppt" | ".pptx" | ".odp" | ".key")
            || lower_mime.contains("presentation")
            || lower_mime.contains("powerpoint")
        {
            return Self::Presentation;
        }
        if matches!(
            ext.as_str(),
            ".ts"
                | ".tsx"
                | ".js"
                | ".jsx"
                | ".mjs"
                | ".cjs"
                | ".py"
                | ".rs"
                | ".go"
                | ".java"
                | ".kt"
                | ".swift"
                | ".c"
                | ".h"
                | ".cpp"
                | ".cs"
                | ".rb"
                | ".php"
                | ".sh"
                | ".zsh"
                | ".sql"
                | ".css"
                | ".scss"
                | ".html"
                | ".json"
                | ".yaml"
                | ".yml"
                | ".toml"
                | ".xml"
        ) || lower_mime.starts_with("text/x-")
            || lower_mime == "application/json"
            || lower_mime == "application/xml"
            || lower_mime.contains("javascript")
        {
            return Self::Code;
        }
        if matches!(
            ext.as_str(),
            ".pdf" | ".doc" | ".docx" | ".rtf" | ".odt" | ".pages" | ".txt" | ".md" | ".mdx"
        ) || lower_mime.starts_with("text/")
            || lower_mime == "application/pdf"
            || lower_mime.contains("word")
        {
            return Self::Document;
        }
        Self::File
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaSource {
    Attachment { id: String, path: String },
    LocalFile { path: String },
    RemoteUrl { url: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaItem {
    pub key: String,
    pub name: String,
    pub mime: String,
    pub size: Option<u64>,
    pub kind: Option<MediaKind>,
    pub source: MediaSource,
}

impl MediaItem {
    pub fn from_attachment(attachment: &Attachment) -> Self {
        let kind = MediaKind::classify(&attachment.name, &attachment.mime);
        Self {
            key: format!("att:{}", attachment.id),
            name: attachment.name.clone(),
            mime: attachment.mime.clone(),
            size: (attachment.size > 0).then_some(attachment.size),
            kind,
            source: MediaSource::Attachment {
                id: attachment.id.clone(),
                path: attachment.path.clone(),
            },
        }
    }

    pub fn from_file_media(file: &InlineFileMedia) -> Self {
        let name = file.display_name().to_owned();
        match &file.source {
            InlineMediaSource::Local(target) => {
                let mime = guess_mime(target.file_name()).to_owned();
                Self {
                    key: format!("file:{}", target.path),
                    name,
                    mime,
                    size: None,
                    kind: file.kind,
                    source: MediaSource::LocalFile {
                        path: target.path.clone(),
                    },
                }
            }
            InlineMediaSource::Remote(url) => {
                let mime = guess_mime(url.split(['?', '#']).next().unwrap_or(url)).to_owned();
                Self {
                    key: format!("remote:{url}"),
                    name,
                    mime,
                    size: None,
                    kind: Some(MediaKind::Image),
                    source: MediaSource::RemoteUrl { url: url.clone() },
                }
            }
        }
    }

    pub fn from_file_target(target: &FileTarget) -> Self {
        let mime = guess_mime(target.file_name()).to_owned();
        Self {
            key: format!("file:{}", target.path),
            name: target.file_name().to_owned(),
            mime,
            size: None,
            kind: target.media_kind(),
            source: MediaSource::LocalFile {
                path: target.path.clone(),
            },
        }
    }

    pub fn media_fetch_path(&self) -> String {
        match &self.source {
            MediaSource::Attachment { path, .. } => path.clone(),
            MediaSource::LocalFile { path } => fs_media_path(path),
            MediaSource::RemoteUrl { url } => url.clone(),
        }
    }

    pub fn preview_fetch_path(&self, page: usize) -> String {
        match (&self.source, self.kind) {
            (MediaSource::Attachment { path, .. }, Some(MediaKind::Image)) => path.clone(),
            (MediaSource::Attachment { path, .. }, Some(MediaKind::Video)) => {
                format!("{path}/thumb")
            }
            (MediaSource::Attachment { path, .. }, Some(MediaKind::Pdf)) => {
                let p = page.max(1);
                if p == 1 {
                    format!("{path}/thumb")
                } else {
                    format!("{path}/thumb?page={p}")
                }
            }
            (MediaSource::Attachment { path, .. }, _) => path.clone(),
            (MediaSource::LocalFile { path }, Some(MediaKind::Image)) => fs_media_path(path),
            (MediaSource::LocalFile { path }, Some(MediaKind::Video | MediaKind::Pdf)) => {
                fs_preview_path(path, page.max(1))
            }
            (MediaSource::LocalFile { path }, _) => fs_media_path(path),
            (MediaSource::RemoteUrl { url }, _) => url.clone(),
        }
    }

    pub fn local_file_path(&self) -> Option<&str> {
        match &self.source {
            MediaSource::LocalFile { path } => Some(path.as_str()),
            MediaSource::Attachment { .. } | MediaSource::RemoteUrl { .. } => None,
        }
    }

    pub fn remote_url(&self) -> Option<&str> {
        match &self.source {
            MediaSource::RemoteUrl { url } => Some(url.as_str()),
            MediaSource::Attachment { .. } | MediaSource::LocalFile { .. } => None,
        }
    }

    pub fn safe_extension(&self) -> Option<String> {
        let raw_name = match &self.source {
            MediaSource::LocalFile { path } | MediaSource::Attachment { path, .. } => {
                path.rsplit(['/', '\\']).next().unwrap_or(path)
            }
            MediaSource::RemoteUrl { url } => {
                let clean = url.split(['?', '#']).next().unwrap_or(url);
                clean.rsplit('/').next().unwrap_or(clean)
            }
        };
        let (_, ext) = raw_name.rsplit_once('.')?;
        if ext.is_empty() || ext.len() > 8 || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        Some(ext.to_ascii_lowercase())
    }

    fn key_slug(&self) -> String {
        let mut hasher = DefaultHasher::new();
        self.key.hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    }
}

#[derive(Debug)]
pub struct ImageZoomState {
    view: ZoomView,
    pan_live: Live<[f32; 2]>,
    drag_origin: Option<[f32; 2]>,
    bounds: Cell<ZoomBounds>,
    fit_ratio: Cell<f32>,
}

impl Default for ImageZoomState {
    fn default() -> Self {
        Self {
            view: FIT_VIEW,
            pan_live: Live::new([0.0, 0.0]),
            drag_origin: None,
            bounds: Cell::new(ZoomBounds::default()),
            fit_ratio: Cell::new(1.0),
        }
    }
}

impl ImageZoomState {
    fn is_zoomed(&self) -> bool {
        self.view.scale > 1.0 + ZOOM_EPS
    }

    fn sync_pan_live(&self) {
        self.pan_live.set([self.view.x, self.view.y]);
    }

    fn reset(&mut self) {
        self.view = FIT_VIEW;
        self.drag_origin = None;
        self.sync_pan_live();
    }
}

#[derive(Debug)]
pub struct LightboxState {
    pub item: MediaItem,
    pub pdf_page: usize,
    pub pdf_total_pages: Option<usize>,
    pub zoom: ImageZoomState,
}

impl LightboxState {
    fn is_zoomable(&self) -> bool {
        !matches!(
            self.item.kind,
            Some(MediaKind::Video | MediaKind::Audio | MediaKind::Pdf)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PlayerSnapshot {
    state_tag: u8,
    error_hash: u64,
    is_playing: bool,
    muted: bool,
    has_sound: Option<bool>,
    duration_bits: Option<u64>,
    natural_size: Option<(u32, u32)>,
    tick_bucket: u64,
}

fn hash_str(s: &str) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn snapshot_player_from(player: &Player, state: &PlayerState) -> PlayerSnapshot {
    let (state_tag, error_hash) = match state {
        PlayerState::Loading => (0, 0),
        PlayerState::Ready => (1, 0),
        PlayerState::Playing => (2, 0),
        PlayerState::Ended => (3, 0),
        PlayerState::Failed(msg) => (4, hash_str(msg)),
        _ => (5, 0),
    };
    let time = player.time();
    let tick_bucket = if time.is_finite() && time > 0.0 {
        (time * 4.0) as u64
    } else {
        0
    };
    PlayerSnapshot {
        state_tag,
        error_hash,
        is_playing: player.is_playing(),
        muted: player.muted(),
        has_sound: player.has_sound(),
        duration_bits: player
            .duration()
            .filter(|d| d.is_finite())
            .map(f64::to_bits),
        natural_size: player.natural_size(),
        tick_bucket,
    }
}

fn snapshot_player(player: &Player) -> PlayerSnapshot {
    let state = player.state();
    snapshot_player_from(player, &state)
}

// Adapts `mh_client::HttpMediaStream` to Rune's random-access `ByteStream` trait so macOS
// AVFoundation (via `AVAssetResourceLoaderDelegate`), Linux GStreamer (`appsrc`), and Windows
// Media Foundation stream authenticated daemon media without private `AVURLAssetHTTPHeaderFieldsKey`.
struct DesktopMediaByteStream(Arc<HttpMediaStream>);

impl ByteStream for DesktopMediaByteStream {
    fn len(&self) -> u64 {
        self.0.len()
    }

    fn mime(&self) -> &str {
        self.0.mime()
    }

    fn ext(&self) -> &str {
        self.0.ext()
    }

    fn read_at(&self, offset: u64, dst: &mut [u8]) -> io::Result<usize> {
        let read = self.0.read_at(offset, dst)?;
        // Work around pinned Rune's Linux GStreamer `appsrc` (`element.rs:711`), which clamps
        // `need-data` lengths `< 4096` up to `4096`. When `qtdemux` pulls a faststart `moov`
        // atom smaller than 4096 bytes, GStreamer rejects a 4096-byte buffer (`received 4096,
        // wanted <moov_size>`). Returning the exact atom size satisfies `qtdemux` while keeping
        // sequential `appsrc` reads accurate (GStreamer advances `offset` by the returned count).
        #[cfg(target_os = "linux")]
        if dst.len() == 4096 && read == 4096 && matches!(&dst[4..8], b"moov" | b"moof") {
            let box_size = u32::from_be_bytes([dst[0], dst[1], dst[2], dst[3]]) as usize;
            if (16..4096).contains(&box_size)
                && offset.saturating_add(box_size as u64) <= self.0.len()
            {
                return Ok(box_size);
            }
        }
        Ok(read)
    }
}

struct PendingPlayer {
    request_id: u64,
    key: String,
    kind: MediaKind,
    autoplay: bool,
    pending_seek: Option<f64>,
    cancel: StreamCancel,
}

impl PendingPlayer {
    fn cancel(&self) {
        self.cancel.cancel();
    }
}

struct ActivePlayer {
    key: String,
    kind: MediaKind,
    player: Player,
    snapshot: PlayerSnapshot,
    stream: Option<Arc<HttpMediaStream>>,
    cancel: Option<StreamCancel>,
    pending_seek: Option<f64>,
}

impl ActivePlayer {
    fn stop_and_cancel(&self) {
        if let Some(cancel) = &self.cancel {
            cancel.cancel();
        }
        self.player.pause();
    }
}

pub enum StageState {
    Uploading,
    Ready(Attachment),
}

pub struct StagedAttachment {
    pub local_id: u64,
    pub name: String,
    pub kind: TileKind,
    pub preview: Option<Image>,
    pub state: StageState,
}

struct Held {
    image: Image,
    drawn: bool,
    settled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ComposerTarget {
    Chief,
    Group(mh_protocol::GroupId),
    Agent(mh_protocol::AgentId),
}

enum WorkDone {
    Uploaded {
        target: ComposerTarget,
        local_id: u64,
        result: Result<Attachment, String>,
        local_bytes: Option<Vec<u8>>,
    },
    Opened {
        result: Result<PathBuf, String>,
    },
    MediaInfo {
        path: String,
        info: FsMediaInfo,
    },
    StreamOpened {
        request_id: u64,
        key: String,
        kind: MediaKind,
        autoplay: bool,
        cancel: StreamCancel,
        result: Result<Arc<HttpMediaStream>, MediaStreamError>,
    },
}

pub struct AttachmentsState {
    next_id: u64,
    next_player_req_id: u64,
    staged: HashMap<ComposerTarget, Vec<StagedAttachment>>,
    pub lightbox: Option<LightboxState>,
    focus_lightbox: bool,
    local_bytes: HashMap<String, Vec<u8>>,
    images: RefCell<HashMap<(String, u32), Held>>,
    path_buckets: RefCell<HashMap<String, Vec<u32>>>,
    media_info: HashMap<String, FsMediaInfo>,
    pending_player: Option<PendingPlayer>,
    active_player: Option<ActivePlayer>,
    failed_player: Option<(String, String)>,
    video_muted: bool,
    spinner_rev: LiveRev,
    spinner_step: Rc<Cell<u64>>,
    media_rev: u64,
    done_tx: Sender<WorkDone>,
    done_rx: Receiver<WorkDone>,
}

impl Default for AttachmentsState {
    fn default() -> Self {
        let (done_tx, done_rx) = channel();
        Self {
            next_id: 1,
            next_player_req_id: 1,
            staged: HashMap::new(),
            lightbox: None,
            focus_lightbox: false,
            local_bytes: HashMap::new(),
            images: RefCell::new(HashMap::new()),
            path_buckets: RefCell::new(HashMap::new()),
            media_info: HashMap::new(),
            pending_player: None,
            active_player: None,
            failed_player: None,
            video_muted: false,
            spinner_rev: LiveRev::new(),
            spinner_step: Rc::new(Cell::new(0)),
            media_rev: 0,
            done_tx,
            done_rx,
        }
    }
}

impl AttachmentsState {
    pub fn staged_for(&self, target: &ComposerTarget) -> &[StagedAttachment] {
        self.staged.get(target).map_or(&[], Vec::as_slice)
    }

    pub fn has_uploading(&self, target: &ComposerTarget) -> bool {
        self.staged_for(target)
            .iter()
            .any(|item| matches!(item.state, StageState::Uploading))
    }

    pub fn ready(&self, target: &ComposerTarget) -> Vec<Attachment> {
        self.staged_for(target)
            .iter()
            .filter_map(|item| match &item.state {
                StageState::Ready(attachment) => Some(attachment.clone()),
                StageState::Uploading => None,
            })
            .collect()
    }

    pub fn clear_staged(&mut self, target: &ComposerTarget) {
        self.staged.remove(target);
    }

    pub fn stage_demo(&mut self, path: &str, bytes: Vec<u8>) {
        self.local_bytes.insert(path.to_owned(), bytes);
    }

    pub fn stage_demo_info(&mut self, info: FsMediaInfo) {
        self.media_info.insert(info.path.clone(), info);
    }

    #[cfg(test)]
    pub fn stage_demo_bytes(&mut self, path: &str, bytes: Vec<u8>) {
        self.stage_demo(path, bytes);
    }

    #[cfg(test)]
    pub fn held_image_count(&self) -> usize {
        self.images.borrow().len()
    }

    #[cfg(test)]
    pub fn lightbox_zoom_for_test(&self) -> Option<(f32, [f32; 2])> {
        self.lightbox
            .as_ref()
            .map(|lb| (lb.zoom.view.scale, [lb.zoom.view.x, lb.zoom.view.y]))
    }

    pub fn open_lightbox_demo(&mut self, item: MediaItem, pdf_total_pages: Option<usize>) {
        self.lightbox = Some(LightboxState {
            item,
            pdf_page: 1,
            pdf_total_pages,
            zoom: ImageZoomState::default(),
        });
        self.focus_lightbox = true;
    }

    pub fn set_lightbox_demo_zoom(&mut self, scale: f32, pan: [f32; 2]) {
        if let Some(lb) = &mut self.lightbox {
            lb.zoom.view = ZoomView {
                scale: scale.clamp(1.0, MAX_LIGHTBOX_ZOOM),
                x: pan[0],
                y: pan[1],
            };
            lb.zoom.sync_pan_live();
        }
    }

    pub fn stage_demo_video_error(&mut self, key: &str, message: &str) {
        self.failed_player = Some((key.to_owned(), message.to_owned()));
        self.media_rev += 1;
    }

    pub fn restore(&mut self, target: ComposerTarget, attachments: Vec<Attachment>) {
        let list = self.staged.entry(target).or_default();
        for attachment in attachments {
            if list.iter().any(|item| match &item.state {
                StageState::Ready(existing) => existing.id == attachment.id,
                StageState::Uploading => false,
            }) {
                continue;
            }
            let local_id = self.next_id;
            self.next_id += 1;
            let kind = TileKind::classify(&attachment.name, &attachment.mime);
            list.push(StagedAttachment {
                local_id,
                name: attachment.name.clone(),
                kind,
                preview: None,
                state: StageState::Ready(attachment),
            });
        }
    }
}

pub fn media_row_hash(s: &AppState, attachments: &[Attachment], text: &str, writing: bool) -> u64 {
    let visible_text = if writing {
        text.rfind('\n').map_or("", |i| &text[..i])
    } else {
        text
    };
    let has_inline_media = contains_inline_media_candidate(visible_text.as_bytes());
    if attachments.is_empty() && !has_inline_media {
        return 0;
    }
    let mut h = DefaultHasher::new();
    let pending = s.shell.attachments.pending_player.as_ref();
    let active = s.shell.attachments.active_player.as_ref();
    let failed = s.shell.attachments.failed_player.as_ref();
    let mut images = s.shell.attachments.images.borrow_mut();
    let buckets = s.shell.attachments.path_buckets.borrow();
    let mut hash_item = |h: &mut DefaultHasher, item: &MediaItem| {
        item.key.hash(h);
        if let Some(kind) = item.kind {
            kind.hash(h);
            if matches!(kind, MediaKind::Image | MediaKind::Video | MediaKind::Pdf) {
                let preview = item.preview_fetch_path(1);
                let mut found = false;
                if let Some(sizes) = buckets.get(&preview) {
                    for &px in sizes {
                        if let Some(held) = images.get_mut(&(preview.clone(), px)) {
                            // Keep images resident for visible memoized rows that skip render.
                            held.drawn = true;
                            found = true;
                            held.image.is_ready().hash(h);
                            held.image.error().is_some().hash(h);
                            held.image.size().hash(h);
                        }
                    }
                }
                found.hash(h);
            }
        }
        if let Some(info) = item
            .local_file_path()
            .and_then(|p| s.shell.attachments.media_info.get(p))
        {
            info.size.hash(h);
            info.page_count.hash(h);
        }
        if let Some(ap) = active
            && ap.key == item.key
            && Some(ap.kind) == item.kind
        {
            1u8.hash(h);
            snapshot_player(&ap.player).hash(h);
            ap.stream
                .as_ref()
                .and_then(|st| st.last_error())
                .is_some()
                .hash(h);
        } else if let Some(pp) = pending
            && pp.key == item.key
            && Some(pp.kind) == item.kind
        {
            3u8.hash(h);
            pp.request_id.hash(h);
        } else if let Some((fkey, ferr)) = failed
            && *fkey == item.key
        {
            2u8.hash(h);
            ferr.hash(h);
        } else {
            0u8.hash(h);
        }
    };
    for attachment in attachments {
        let item = MediaItem::from_attachment(attachment);
        hash_item(&mut h, &item);
    }
    if has_inline_media {
        for fm in extract_file_media(visible_text) {
            let item = MediaItem::from_file_media(&fm);
            hash_item(&mut h, &item);
        }
    }
    h.finish()
}

pub fn open_file_media(s: &mut AppState, target: FileTarget, tx: &mut Tx) {
    let item = MediaItem::from_file_target(&target);
    if item.kind.is_none() {
        super::file_viewer::open(s, target, tx);
        return;
    }
    open_lightbox(s, item);
}

pub fn open_lightbox(s: &mut AppState, item: MediaItem) {
    let cached_pages = item
        .local_file_path()
        .and_then(|p| s.shell.attachments.media_info.get(p))
        .and_then(|info| info.page_count);
    let need_info = item.kind == Some(MediaKind::Pdf)
        && cached_pages.is_none()
        && item.local_file_path().is_some()
        && s.client.endpoint().is_some();
    let local_path_for_info = item.local_file_path().map(str::to_owned);
    s.shell.attachments.lightbox = Some(LightboxState {
        item: item.clone(),
        pdf_page: 1,
        pdf_total_pages: cached_pages,
        zoom: ImageZoomState::default(),
    });
    s.shell.attachments.focus_lightbox = true;
    if item.kind == Some(MediaKind::Video) {
        ensure_player_active(s, &item, true);
    } else if item.kind == Some(MediaKind::Audio) {
        ensure_player_active(s, &item, false);
    }
    if need_info && let Some(path) = local_path_for_info {
        let reader = s.client.media_info_reader(&path);
        let done_tx = s.shell.attachments.done_tx.clone();
        let waker = s.waker_clone();
        thread::spawn(move || {
            if let Ok(info) = reader() {
                let _ = done_tx.send(WorkDone::MediaInfo { path, info });
                if let Some(wake) = waker {
                    wake();
                }
            }
        });
    }
}

pub fn close_lightbox(s: &mut AppState) {
    if let Some(lb) = s.shell.attachments.lightbox.take() {
        if let Some(pending) = &s.shell.attachments.pending_player
            && pending.key == lb.item.key
            && Some(pending.kind) == lb.item.kind
            && let Some(prev) = s.shell.attachments.pending_player.take()
        {
            prev.cancel();
            s.shell.attachments.media_rev += 1;
        }
        if let Some(active) = &mut s.shell.attachments.active_player
            && active.key == lb.item.key
            && Some(active.kind) == lb.item.kind
        {
            active.player.pause();
            active.snapshot = snapshot_player(&active.player);
            s.shell.attachments.media_rev += 1;
        }
    }
}

pub fn pick_files(s: &mut AppState, tx: &mut Tx) {
    pick_files_for(ComposerTarget::Chief, s, tx);
}

pub fn pick_files_for(target: ComposerTarget, s: &mut AppState, tx: &mut Tx) {
    let title = texts::ATTACH_FILES.get(s.lang()).to_owned();
    let options = FileDialogOptions {
        title,
        ..FileDialogOptions::default()
    };
    tx.open_files(
        options,
        move |s: &mut AppState, result: FileDialogFilesResult, tx: &mut Tx| match result {
            Ok(Some(paths)) => attach_paths_for(&target, s, &paths, tx),
            Ok(None) => {}
            Err(error) => s.notify_error(texts::failed(s.lang(), &error.to_string()), tx),
        },
    );
}

pub fn attach_paths(s: &mut AppState, paths: &[PathBuf], tx: &mut Tx) {
    attach_paths_for(&ComposerTarget::Chief, s, paths, tx);
}

pub fn attach_paths_for(target: &ComposerTarget, s: &mut AppState, paths: &[PathBuf], tx: &mut Tx) {
    for path in paths {
        if !path.is_file() {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or("attachment")
            .to_owned();
        let meta = match std::fs::metadata(path) {
            Ok(meta) => meta,
            Err(error) => {
                s.notify_error(texts::failed(s.lang(), &error.to_string()), tx);
                continue;
            }
        };
        if meta.len() == 0 {
            s.notify_error(texts::ATTACHMENT_EMPTY.get(s.lang()), tx);
            continue;
        }
        if meta.len() > MAX_UPLOAD_BYTES {
            s.notify_error(texts::ATTACHMENT_TOO_LARGE.get(s.lang()), tx);
            continue;
        }
        let mime = guess_mime(&name).to_owned();
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                s.notify_error(texts::failed(s.lang(), &error.to_string()), tx);
                continue;
            }
        };
        stage_bytes_for(target.clone(), s, name, mime, bytes);
    }
}

pub fn on_paste(s: &mut AppState, content: &ClipboardContent, tx: &mut Tx) {
    let _ = on_input_paste_for(&ComposerTarget::Chief, s, content, tx);
}

pub fn on_paste_for(
    target: &ComposerTarget,
    s: &mut AppState,
    content: &ClipboardContent,
    tx: &mut Tx,
) {
    let _ = on_input_paste_for(target, s, content, tx);
}

pub fn on_input_paste(s: &mut AppState, content: &ClipboardContent, tx: &mut Tx) -> bool {
    on_input_paste_for(&ComposerTarget::Chief, s, content, tx)
}

pub fn on_input_paste_for(
    target: &ComposerTarget,
    s: &mut AppState,
    content: &ClipboardContent,
    tx: &mut Tx,
) -> bool {
    if !content.files().is_empty() {
        attach_paths_for(target, s, content.files(), tx);
        return true;
    }
    if let Some(image) = content.image() {
        let index = s.shell.attachments.next_id;
        stage_bytes_for(
            target.clone(),
            s,
            format!("clipboard-{index}.png"),
            "image/png".into(),
            image.png().to_vec(),
        );
        return true;
    }
    false
}

pub fn stage_bytes(s: &mut AppState, name: String, mime: String, bytes: Vec<u8>) {
    stage_bytes_for(ComposerTarget::Chief, s, name, mime, bytes);
}

pub fn stage_bytes_for(
    target: ComposerTarget,
    s: &mut AppState,
    name: String,
    mime: String,
    bytes: Vec<u8>,
) {
    let local_id = s.shell.attachments.next_id;
    s.shell.attachments.next_id += 1;
    let kind = TileKind::classify(&name, &mime);
    let preview = (kind == TileKind::Image).then(|| s.images.load(bytes.clone()));
    if s.client.endpoint().is_none() {
        let id = format!("local-{local_id}");
        let path = format!("/v1/chat/attachments/{id}");
        let attachment = Attachment {
            id,
            kind: AttachmentKind::of(&mime),
            name: name.clone(),
            mime,
            size: bytes.len() as u64,
            path: path.clone(),
        };
        s.shell.attachments.local_bytes.insert(path, bytes);
        s.shell
            .attachments
            .staged
            .entry(target)
            .or_default()
            .push(StagedAttachment {
                local_id,
                name,
                kind,
                preview,
                state: StageState::Ready(attachment),
            });
        return;
    }
    s.shell
        .attachments
        .staged
        .entry(target.clone())
        .or_default()
        .push(StagedAttachment {
            local_id,
            name: name.clone(),
            kind,
            preview,
            state: StageState::Uploading,
        });
    let uploader = s.client.uploader();
    let done_tx = s.shell.attachments.done_tx.clone();
    let waker = s.waker_clone();
    let keep_local = (kind == TileKind::Image).then(|| bytes.clone());
    thread::spawn(move || {
        let result = uploader(name, mime, bytes).map_err(|error| error.to_string());
        let _ = done_tx.send(WorkDone::Uploaded {
            target,
            local_id,
            result,
            local_bytes: keep_local,
        });
        if let Some(wake) = waker {
            wake();
        }
    });
}

pub fn remove_staged(s: &mut AppState, target: &ComposerTarget, local_id: u64) {
    if let Some(list) = s.shell.attachments.staged.get_mut(target) {
        list.retain(|item| item.local_id != local_id);
        if list.is_empty() {
            s.shell.attachments.staged.remove(target);
        }
    }
}

pub fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    let mut changed = false;
    if std::mem::take(&mut s.shell.attachments.focus_lightbox) {
        tx.focus_when_shown("attachment-lightbox", false);
    }
    while let Ok(done) = s.shell.attachments.done_rx.try_recv() {
        changed = true;
        match done {
            WorkDone::Uploaded {
                target,
                local_id,
                result,
                local_bytes,
            } => match result {
                Ok(attachment) => {
                    if let Some(bytes) = local_bytes {
                        s.shell
                            .attachments
                            .local_bytes
                            .insert(attachment.path.clone(), bytes);
                    }
                    if let Some(item) = s
                        .shell
                        .attachments
                        .staged
                        .get_mut(&target)
                        .and_then(|list| list.iter_mut().find(|item| item.local_id == local_id))
                    {
                        item.state = StageState::Ready(attachment);
                    }
                }
                Err(error) => {
                    remove_staged(s, &target, local_id);
                    s.notify_error(texts::failed(s.lang(), &error), tx);
                }
            },
            WorkDone::Opened { result } => match result {
                Ok(path) => {
                    if let Err(error) = tx.open_path(path) {
                        s.notify_error(texts::failed(s.lang(), &error.to_string()), tx);
                    }
                }
                Err(error) => s.notify_error(texts::failed(s.lang(), &error), tx),
            },
            WorkDone::MediaInfo { path, info } => {
                if let Some(lb) = &mut s.shell.attachments.lightbox
                    && lb.item.local_file_path() == Some(path.as_str())
                {
                    lb.pdf_total_pages = info.page_count;
                    if lb.item.size.is_none() && info.size > 0 {
                        lb.item.size = Some(info.size);
                    }
                }
                s.shell.attachments.media_info.insert(path, info);
                s.shell.attachments.media_rev += 1;
            }
            WorkDone::StreamOpened {
                request_id,
                key,
                kind,
                autoplay,
                cancel,
                result,
            } => {
                let matches_pending = s
                    .shell
                    .attachments
                    .pending_player
                    .as_ref()
                    .is_some_and(|p| p.request_id == request_id);
                if !matches_pending {
                    cancel.cancel();
                    continue;
                }
                let pending = s.shell.attachments.pending_player.take();
                let desired_autoplay = pending.as_ref().map_or(autoplay, |p| p.autoplay);
                let pending_seek = pending.and_then(|p| p.pending_seek);
                match result {
                    Ok(http_stream) => {
                        let stream = MediaStream::new(Arc::new(DesktopMediaByteStream(
                            Arc::clone(&http_stream),
                        )));
                        let player = if kind == MediaKind::Video {
                            Player::stream(stream)
                        } else {
                            Player::audio_stream(stream)
                        };
                        if let Some(waker) = s.waker_clone() {
                            player.set_waker(waker);
                        }
                        if kind == MediaKind::Video {
                            player.set_muted(s.shell.attachments.video_muted);
                        }
                        if desired_autoplay {
                            player.play();
                        }
                        let snapshot = snapshot_player(&player);
                        s.shell.attachments.failed_player = None;
                        s.shell.attachments.active_player = Some(ActivePlayer {
                            key,
                            kind,
                            player,
                            snapshot,
                            stream: Some(http_stream),
                            cancel: Some(cancel),
                            pending_seek,
                        });
                        s.shell.attachments.media_rev += 1;
                    }
                    Err(MediaStreamError::Cancelled) => {}
                    Err(err) => {
                        let msg = stream_error_message(s.lang(), &err);
                        s.shell.attachments.failed_player = Some((key, msg));
                        s.shell.attachments.media_rev += 1;
                    }
                }
            }
        }
    }
    let mut settled_any = false;
    {
        let mut images = s.shell.attachments.images.borrow_mut();
        for held in images.values_mut() {
            if !held.settled && (held.image.is_ready() || held.image.error().is_some()) {
                held.settled = true;
                settled_any = true;
            }
        }
    }
    if settled_any {
        s.shell.attachments.media_rev += 1;
        changed = true;
    }
    let mut stream_failure: Option<(String, String)> = None;
    let mut media_is_loading = s.shell.attachments.pending_player.is_some();
    let mut media_is_playing = false;
    let lang = s.lang();
    if let Some(active) = &mut s.shell.attachments.active_player {
        if let Some(frac) = active.pending_seek
            && let Some(duration) = active.player.duration()
            && duration.is_finite()
            && duration > 0.0
        {
            let target = (duration * frac.clamp(0.0, 1.0)).max(0.0);
            active.player.seek(target);
            active.pending_seek = None;
        }
        let state = active.player.state();
        let stream_err = active
            .stream
            .as_ref()
            .and_then(|st| st.last_error())
            .filter(|err| !matches!(err, MediaStreamError::Cancelled));
        if let Some(err) = stream_err {
            // Surface actionable HTTP / ETag / network stream errors even if the platform backend
            // converted a mid-stream `read_at` error into EOS (GStreamer) or an opaque NSError.
            stream_failure = Some((active.key.clone(), stream_error_message(lang, &err)));
        } else {
            let is_loading = matches!(state, PlayerState::Loading);
            let is_playing = active.player.is_playing();
            media_is_loading |= is_loading;
            media_is_playing = is_playing;
            let next = snapshot_player_from(&active.player, &state);
            if next != active.snapshot {
                active.snapshot = next;
                s.shell.attachments.media_rev += 1;
                changed = true;
            }
        }
    }
    if let Some((key, message)) = stream_failure {
        if let Some(prev) = s.shell.attachments.active_player.take() {
            prev.stop_and_cancel();
        }
        s.shell.attachments.failed_player = Some((key, message));
        s.shell.attachments.media_rev += 1;
        media_is_loading = s.shell.attachments.pending_player.is_some();
        media_is_playing = false;
        changed = true;
    }
    if media_is_loading {
        s.shell
            .attachments
            .spinner_step
            .set(s.shell.attachments.spinner_step.get().wrapping_add(1));
        s.shell.attachments.spinner_rev.bump();
        tx.wake_at_key(
            crate::app::WAKE_MEDIA,
            crate::app::next_aligned_tick(tx.clock(), crate::app::ANIM_TICK_SECS),
        );
    } else if media_is_playing {
        tx.wake_at_key(
            crate::app::WAKE_MEDIA,
            crate::app::next_aligned_tick(tx.clock(), PLAYER_POLL_SECS),
        );
    } else {
        tx.cancel_wake(crate::app::WAKE_MEDIA);
    }
    changed
}

pub fn release_undrawn(s: &AppState) {
    let mut images = s.shell.attachments.images.borrow_mut();
    let mut evicted = Vec::new();
    images.retain(|(path, px), held| {
        let keep = std::mem::take(&mut held.drawn);
        if !keep {
            evicted.push((path.clone(), *px));
        }
        keep
    });
    if !evicted.is_empty() {
        let mut buckets = s.shell.attachments.path_buckets.borrow_mut();
        for (path, px) in evicted {
            if let Some(list) = buckets.get_mut(&path) {
                list.retain(|&p| p != px);
                if list.is_empty() {
                    buckets.remove(&path);
                }
            }
        }
    }
}

pub fn composer_strip(s: &AppState, t: &Tokens) -> Option<El> {
    composer_strip_for(s, t, &ComposerTarget::Chief)
}

pub fn composer_strip_for(s: &AppState, t: &Tokens, target: &ComposerTarget) -> Option<El> {
    let items = s.shell.attachments.staged_for(target);
    if items.is_empty() {
        return None;
    }
    let mut strip = row()
        .key("composer-attachments")
        .w_full()
        .px(4.0)
        .flex_wrap()
        .gap(8.0);
    for item in items {
        strip = strip.child(composer_tile(s, t, target, item));
    }
    Some(strip)
}

fn composer_tile(s: &AppState, t: &Tokens, target: &ComposerTarget, item: &StagedAttachment) -> El {
    let b = t.board;
    let in_flight = matches!(item.state, StageState::Uploading);
    let local_id = item.local_id;
    let name = item.name.clone();
    let preview = match item.kind {
        TileKind::Image => item.preview.clone().or_else(|| match &item.state {
            StageState::Ready(attachment) => Some(load(s, &attachment.path, TILE)),
            StageState::Uploading => None,
        }),
        TileKind::Video => match &item.state {
            StageState::Ready(attachment) => {
                let thumb = load(s, &format!("{}/thumb", attachment.path), TILE);
                thumb.is_ready().then_some(thumb)
            }
            StageState::Uploading => None,
        },
        _ => None,
    };
    let has_visual = preview.as_ref().is_some_and(Image::is_ready);
    let glyph = tile_glyph(t, s.dark(), item, preview.as_ref(), in_flight);
    let mut tile = el()
        .key(format!("composer-tile-{local_id}"))
        .size(TILE, TILE)
        .radius(12.0)
        .fill(b.background_primary_default)
        .border(
            if in_flight { 2.0 } else { 1.0 },
            if in_flight {
                b.accent_400
            } else {
                b.border_button_default
            },
        )
        .help(name.clone())
        .child(glyph);
    if !in_flight {
        let target_rm = target.clone();
        let remove = ui::close_button(
            t,
            format!("composer-tile-remove-{local_id}"),
            texts::remove_attachment(t.lang, &name),
            CloseSize::Xs,
        )
        .size(18.0, 18.0)
        .radius(9.0)
        .fill(if has_visual {
            Color::WHITE.alpha(0.75)
        } else {
            b.background_tertiary_default.alpha(0.85)
        })
        .pin(None, Some(3.0), Some(3.0), None)
        .on_press(move |s: &mut AppState| remove_staged(s, &target_rm, local_id));
        tile = tile.child(remove);
    }
    tile
}

fn tile_glyph(
    t: &Tokens,
    dark: bool,
    item: &StagedAttachment,
    preview: Option<&Image>,
    in_flight: bool,
) -> El {
    let b = t.board;
    let opacity = if in_flight { 0.6 } else { 1.0 };
    if item.kind == TileKind::Image
        && let Some(image) = preview
        && image.is_ready()
    {
        return el()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .clip_rounded(11.0)
            .opacity(opacity)
            .pixels_fit(image.pixels(), SurfaceFit::Fill)
            .a11y_hidden();
    }
    if item.kind == TileKind::Video
        && let Some(image) = preview
        && image.is_ready()
    {
        return el()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .clip_rounded(11.0)
            .opacity(opacity)
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .pixels_fit(image.pixels(), SurfaceFit::Fill),
            )
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .fill(Color::BLACK.alpha(0.32))
                    .center()
                    .child(icon(&icons::PLAY_FILL, 16.0).color(Color::WHITE)),
            )
            .a11y_hidden();
    }
    let badge = match item.kind {
        TileKind::Document => Some(if dark {
            &PLUGIN_DOCUMENTS_DARK
        } else {
            &PLUGIN_DOCUMENTS
        }),
        TileKind::Spreadsheet => Some(&PLUGIN_SPREADSHEETS),
        TileKind::Presentation => Some(&PLUGIN_PRESENTATIONS),
        TileKind::Code => Some(&PLUGIN_CODEBLOCKS),
        TileKind::Video => Some(&PLUGIN_VIDEOS),
        TileKind::Audio | TileKind::Image | TileKind::File => None,
    };
    let top_icon = match badge {
        Some(svg) => icon(svg, 24.0).pin(Some(3.0), Some(4.0), None, None),
        None if item.kind == TileKind::Audio => icon(&icons::MUSIC, 20.0)
            .color(b.foreground_icon_secondary)
            .pin(Some(5.0), Some(6.0), None, None),
        None => icon(&icons::FILE, 20.0)
            .color(b.foreground_icon_secondary)
            .pin(Some(5.0), Some(6.0), None, None),
    };
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .opacity(opacity)
        .child(top_icon)
        .child(
            text(item.name.clone())
                .font(sans(9.0, 500.0, 14.0, 0.02))
                .color(b.text_secondary)
                .max_w(44.0)
                .truncate()
                .pin(Some(6.0), Some(36.0), None, None),
        )
        .a11y_hidden()
}

pub fn chat_media(s: &AppState, t: &Tokens, attachments: &[Attachment], align_end: bool) -> El {
    chat_media_max_w(s, t, attachments, 540.0, align_end)
}

pub fn chat_media_max_w(
    s: &AppState,
    t: &Tokens,
    attachments: &[Attachment],
    max_w: f32,
    align_end: bool,
) -> El {
    let items: Vec<MediaItem> = attachments.iter().map(MediaItem::from_attachment).collect();
    render_media_strip(s, t, &items, max_w.min(540.0), align_end)
}

pub fn chat_file_media(s: &AppState, t: &Tokens, files: &[InlineFileMedia], max_w: f32) -> El {
    let items: Vec<MediaItem> = files.iter().map(MediaItem::from_file_media).collect();
    render_media_strip(s, t, &items, max_w, false)
}

fn render_media_strip(
    s: &AppState,
    t: &Tokens,
    items: &[MediaItem],
    max_w: f32,
    align_end: bool,
) -> El {
    let mut wrap = row().max_w(max_w).flex_wrap().items_end().gap(8.0);
    if align_end {
        wrap = wrap.justify_end();
    }
    for item in items {
        wrap = wrap.child(render_media_item(s, t, item, max_w));
    }
    wrap
}

fn render_media_item(s: &AppState, t: &Tokens, item: &MediaItem, max_w: f32) -> El {
    match item.kind {
        Some(MediaKind::Image) => inline_image(s, t, item, max_w),
        Some(MediaKind::Video) => inline_video(s, t, item, max_w),
        Some(MediaKind::Audio) => inline_audio(s, t, item, max_w),
        Some(MediaKind::Pdf) => inline_pdf(s, t, item, max_w),
        None => file_chip(t, item),
    }
}

fn inline_image(s: &AppState, t: &Tokens, item: &MediaItem, max_w: f32) -> El {
    let max_img_w = MAX_CHAT_IMAGE_W.min(max_w.max(120.0));
    let fetch_path = item.preview_fetch_path(1);
    let image = load(s, &fetch_path, max_img_w.max(MAX_CHAT_IMAGE_H));
    if image.error().is_some() {
        return file_chip(t, item);
    }
    let (width, height) = match image.size() {
        Some([w, h]) if w > 0 && h > 0 => {
            let scale = (max_img_w / w as f32)
                .min(MAX_CHAT_IMAGE_H / h as f32)
                .min(1.0);
            ((w as f32 * scale).max(72.0), (h as f32 * scale).max(56.0))
        }
        _ => (max_img_w.min(240.0), 156.0),
    };
    let clicked = item.clone();
    let key = match &item.source {
        MediaSource::Attachment { id, .. } => format!("chat-img-{id}"),
        MediaSource::LocalFile { .. } => format!("chat-file-img-{}", item.key_slug()),
        MediaSource::RemoteUrl { .. } => format!("chat-remote-img-{}", item.key_slug()),
    };
    let frame = el()
        .key(key)
        .role("button")
        .label(item.name.clone())
        .help(item.name.clone())
        .size(width, height)
        .radius(12.0)
        .clip_rounded(12.0)
        .border(1.0, t.board.separator_border)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .on_press(move |s: &mut AppState| {
            open_lightbox(s, clicked.clone());
        });
    if !image.is_ready() {
        return frame.child(ui::skeleton(t).size(width, height));
    }
    frame.child(
        el().size(width, height)
            .pixels_fit(image.pixels(), SurfaceFit::Fit)
            .a11y_hidden(),
    )
}

fn video_labels(lang: mh_i18n::Lang) -> VideoPlayerLabels<'static> {
    VideoPlayerLabels {
        badge: texts::VIDEO_BADGE.get(lang),
        play: texts::PLAY_MEDIA.get(lang),
        pause: texts::PAUSE_MEDIA.get(lang),
        replay: texts::REPLAY_MEDIA.get(lang),
        seek: texts::SEEK_MEDIA.get(lang),
        mute: texts::MUTE_MEDIA.get(lang),
        unmute: texts::UNMUTE_MEDIA.get(lang),
        no_audio: texts::NO_AUDIO_TRACK.get(lang),
        expand: texts::EXPAND_MEDIA.get(lang),
        loading: texts::LOADING_VIDEO.get(lang),
        error_title: texts::VIDEO_LOAD_FAILED.get(lang),
        retry: texts::RETRY_MEDIA.get(lang),
        open_externally: texts::OPEN_EXTERNALLY.get(lang),
    }
}

fn video_actions(item: &MediaItem, allow_expand: bool) -> VideoPlayerActions<AppState> {
    let play_item = item.clone();
    let seek_item = item.clone();
    let seek_fast_item = item.clone();
    let mute_item = item.clone();
    let retry_item = item.clone();
    let open_item = item.clone();
    let on_expand = allow_expand.then(|| {
        let expand_item = item.clone();
        Rc::new(move |s: &mut AppState, _tx: &mut Tx| {
            open_lightbox(s, expand_item.clone());
        }) as Rc<dyn Fn(&mut AppState, &mut Tx)>
    });
    VideoPlayerActions {
        on_toggle_play: Rc::new(move |s: &mut AppState, _tx: &mut Tx| toggle_play(s, &play_item)),
        on_seek: Rc::new(move |s: &mut AppState, frac: f64, _tx: &mut Tx| {
            seek_media(s, &seek_item, frac);
        }),
        on_seek_fast: Rc::new(move |s: &mut AppState, frac: f64, _tx: &mut Tx| {
            seek_media_fast(s, &seek_fast_item, frac);
        }),
        on_toggle_mute: Rc::new(move |s: &mut AppState, _tx: &mut Tx| toggle_mute(s, &mute_item)),
        on_expand,
        on_retry: Rc::new(move |s: &mut AppState, _tx: &mut Tx| retry_play(s, &retry_item)),
        on_open_externally: Rc::new(move |s: &mut AppState, tx: &mut Tx| {
            open_media_externally(s, &open_item, tx);
        }),
    }
}

fn video_state_for<'a>(s: &'a AppState, item: &MediaItem) -> VideoPlayerState<'a> {
    if let Some(active) = s
        .shell
        .attachments
        .active_player
        .as_ref()
        .filter(|ap| ap.key == item.key && ap.kind == MediaKind::Video)
    {
        if let Some(err) = active
            .stream
            .as_ref()
            .and_then(|st| st.last_error())
            .filter(|err| !matches!(err, MediaStreamError::Cancelled))
        {
            return VideoPlayerState::Failed {
                message: stream_error_message(s.lang(), &err),
            };
        }
        let raw_state = active.player.state();
        match video_player::classify_player_phase(&raw_state, active.player.is_playing()) {
            Ok(phase) => VideoPlayerState::Active {
                player: &active.player,
                phase,
                elapsed: active.player.time(),
                duration: active.player.duration(),
                muted: active.player.muted(),
                has_sound: active.player.has_sound(),
                spinner_rev: &s.shell.attachments.spinner_rev,
                spinner_step: &s.shell.attachments.spinner_step,
            },
            Err(message) => VideoPlayerState::Failed { message },
        }
    } else if s
        .shell
        .attachments
        .pending_player
        .as_ref()
        .is_some_and(|pp| pp.key == item.key && pp.kind == MediaKind::Video)
    {
        VideoPlayerState::Loading {
            spinner_rev: &s.shell.attachments.spinner_rev,
            spinner_step: &s.shell.attachments.spinner_step,
        }
    } else if let Some((key, message)) = &s.shell.attachments.failed_player
        && *key == item.key
    {
        VideoPlayerState::Failed {
            message: message.clone(),
        }
    } else {
        VideoPlayerState::Idle
    }
}

fn inline_video(s: &AppState, t: &Tokens, item: &MediaItem, max_w: f32) -> El {
    let card_max_w = DEFAULT_INLINE_W.min(max_w.max(MIN_INLINE_W));
    let key = match &item.source {
        MediaSource::Attachment { id, .. } => format!("chat-video-{id}"),
        MediaSource::LocalFile { .. } | MediaSource::RemoteUrl { .. } => {
            format!("chat-file-video-{}", item.key_slug())
        }
    };
    let thumb_path = item.preview_fetch_path(1);
    let thumb = load(s, &thumb_path, card_max_w);
    let state = video_state_for(s, item);
    let natural = match &state {
        VideoPlayerState::Active { player, .. } => player.natural_size(),
        _ => None,
    }
    .or_else(|| {
        thumb
            .is_ready()
            .then(|| thumb.size())
            .flatten()
            .map(|[w, h]| (w, h))
    });
    let (w, h) = video_player::video_frame_size(
        natural,
        card_max_w,
        MAX_INLINE_H,
        MIN_INLINE_W.min(card_max_w),
        MIN_INLINE_H,
        (card_max_w, DEFAULT_INLINE_H),
    );
    VideoPlayer::new(
        key,
        item.name.clone(),
        w,
        h,
        state,
        video_labels(t.lang),
        video_actions(item, true),
    )
    .size_label(item.size.map(texts::format_size))
    .poster(thumb.is_ready().then_some(&thumb), SurfaceFit::Fill)
    .build(t)
}

fn inline_audio(s: &AppState, t: &Tokens, item: &MediaItem, max_w: f32) -> El {
    audio_player_surface(s, t, item, max_w, true)
}

fn audio_player_surface(
    s: &AppState,
    t: &Tokens,
    item: &MediaItem,
    max_w: f32,
    framed: bool,
) -> El {
    let b = t.board;
    let card_w = if framed {
        AUDIO_CARD_W.min(max_w.max(200.0))
    } else {
        max_w.max(200.0)
    };
    let key = match &item.source {
        MediaSource::Attachment { id, .. } => format!("chat-audio-{id}"),
        MediaSource::LocalFile { .. } | MediaSource::RemoteUrl { .. } => {
            format!("chat-file-audio-{}", item.key_slug())
        }
    };
    let active = s
        .shell
        .attachments
        .active_player
        .as_ref()
        .filter(|ap| ap.key == item.key && ap.kind == MediaKind::Audio);
    let pending = s
        .shell
        .attachments
        .pending_player
        .as_ref()
        .is_some_and(|pp| pp.key == item.key && pp.kind == MediaKind::Audio);
    let active_state = active.map(|ap| ap.player.state());
    let stream_failure = active
        .and_then(|ap| ap.stream.as_ref())
        .and_then(|st| st.last_error())
        .filter(|err| !matches!(err, MediaStreamError::Cancelled))
        .map(|err| stream_error_message(t.lang, &err));
    let failed_message = stream_failure
        .or_else(|| match active_state.as_ref() {
            Some(PlayerState::Failed(msg)) => Some(msg.clone()),
            _ => None,
        })
        .or_else(|| {
            s.shell
                .attachments
                .failed_player
                .as_ref()
                .filter(|(fkey, _)| *fkey == item.key)
                .map(|(_, msg)| msg.clone())
        });
    if let Some(detail) = failed_message {
        let retry_item = item.clone();
        let open_item = item.clone();
        let mut surface = col()
            .key(key)
            .w(card_w)
            .px(if framed { 12.0 } else { 4.0 })
            .py(if framed { 10.0 } else { 6.0 })
            .gap(8.0);
        if framed {
            surface = surface
                .radius(12.0)
                .fill(b.background_secondary_default)
                .border(1.0, b.separator_border);
        }
        return surface
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.0)
                    .child(
                        icon(&icons::ERROR, 16.0)
                            .color(b.foreground_icon_error)
                            .a11y_hidden(),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(texts::AUDIO_LOAD_FAILED.get(t.lang))
                                    .font(ui::caption_1_medium())
                                    .color(b.text_primary),
                            )
                            .children((!detail.trim().is_empty()).then(|| {
                                text(detail)
                                    .font(ui::caption_1_regular())
                                    .color(b.text_secondary)
                                    .wrap()
                            }))
                            .child(
                                text(item.name.clone())
                                    .font(mono(10.0, 400.0, 14.0, -0.01))
                                    .color(b.text_tertiary)
                                    .truncate(),
                            ),
                    ),
            )
            .child(
                row()
                    .key(format!("audio-error-actions-{}", item.key_slug()))
                    .center_y()
                    .gap(6.0)
                    .flex_wrap()
                    .child(
                        Button::new(
                            format!("audio-retry-{}", item.key_slug()),
                            texts::RETRY_MEDIA.get(t.lang),
                        )
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Xs)
                        .leading_icon(&icons::RELOAD)
                        .build(t)
                        .on_press(move |s: &mut AppState| retry_play(s, &retry_item)),
                    )
                    .child(
                        Button::new(
                            format!("audio-open-ext-{}", item.key_slug()),
                            texts::OPEN_EXTERNALLY.get(t.lang),
                        )
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Xs)
                        .leading_icon(&icons::EXTERNAL)
                        .build(t)
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            open_media_externally(s, &open_item, tx);
                        }),
                    ),
            );
    }
    let loading = pending || matches!(active_state, Some(PlayerState::Loading));
    let playing = !loading && active.is_some_and(|ap| ap.player.is_playing());
    let (elapsed, duration) = active
        .map(|ap| (ap.player.time(), ap.player.duration()))
        .unwrap_or((0.0, None));
    let fraction = duration
        .filter(|&d| d > 0.0)
        .map_or(0.0, |d| (elapsed / d).clamp(0.0, 1.0) as f32);
    let time_label = if loading {
        texts::LOADING_AUDIO.get(t.lang).to_owned()
    } else {
        match duration {
            Some(d) if d > 0.0 => format!("{} / {}", format_duration(elapsed), format_duration(d)),
            _ => item
                .size
                .map(texts::format_size)
                .unwrap_or_else(|| texts::AUDIO_BADGE.get(t.lang).to_owned()),
        }
    };

    let play_item = item.clone();
    let seek_item = item.clone();
    let open_item = item.clone();
    let play_glyph = if loading {
        video_player::board_spinner_live(
            b.text_white,
            15.0,
            &s.shell.attachments.spinner_rev,
            &s.shell.attachments.spinner_step,
        )
    } else {
        icon(
            if playing {
                &icons::PAUSE_FILL
            } else {
                &icons::PLAY_FILL
            },
            15.0,
        )
        .color(b.text_white)
        .a11y_hidden()
    };
    let play_btn = el()
        .key(format!("audio-toggle-{}", item.key_slug()))
        .role("button")
        .label(if loading {
            texts::LOADING_AUDIO.get(t.lang)
        } else if playing {
            texts::PAUSE_MEDIA.get(t.lang)
        } else {
            texts::PLAY_MEDIA.get(t.lang)
        })
        .size(34.0, 34.0)
        .radius(17.0)
        .fill(b.accent_500)
        .hover_fill(b.accent_400)
        .center()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, b.border_focus_ring)
        .child(play_glyph)
        .on_press(move |s: &mut AppState| toggle_play(s, &play_item));

    let progress = el()
        .key(format!("audio-seek-{}", item.key_slug()))
        .w_full()
        .h(14.0)
        .center_y()
        .cursor(Cursor::Pointer)
        .child(
            el().w_full()
                .h(4.0)
                .radius(2.0)
                .fill(b.background_tertiary_default)
                .child(el().w_frac(fraction).h(4.0).radius(2.0).fill(b.accent_500)),
        )
        .on_any_press(move |s: &mut AppState, button, p, _| {
            if button == PointerButton::Primary {
                let frac = (p.x / p.w.max(1.0)).clamp(0.0, 1.0) as f64;
                seek_media(s, &seek_item, frac);
            }
        });

    let open_btn = ui::icon_button(
        t,
        format!("audio-open-{}", item.key_slug()),
        texts::OPEN_ATTACHMENT.get(t.lang),
        &icons::EXTERNAL,
        14.0,
        28.0,
    )
    .on_press(move |s: &mut AppState, tx: &mut Tx| open_media_externally(s, &open_item, tx));

    let mut surface = row()
        .key(key)
        .w(card_w)
        .px(if framed { 10.0 } else { 2.0 })
        .py(if framed { 9.0 } else { 6.0 })
        .gap(10.0)
        .center_y();
    if framed {
        surface = surface
            .radius(12.0)
            .fill(b.background_primary_default)
            .border(1.0, b.separator_border);
    }
    surface
        .child(play_btn)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .justify_between()
                        .gap(6.0)
                        .child(
                            row()
                                .min_w(0.0)
                                .shrink()
                                .center_y()
                                .gap(5.0)
                                .child(
                                    icon(&icons::MUSIC, 13.0)
                                        .color(b.foreground_icon_secondary)
                                        .a11y_hidden(),
                                )
                                .child(
                                    text(item.name.clone())
                                        .font(ui::caption_1_medium())
                                        .color(b.text_primary)
                                        .truncate()
                                        .shrink(),
                                ),
                        )
                        .child(
                            text(time_label)
                                .font(mono(10.0, 400.0, 14.0, -0.02))
                                .color(b.text_tertiary),
                        ),
                )
                .child(progress),
        )
        .child(open_btn)
}

fn inline_pdf(s: &AppState, t: &Tokens, item: &MediaItem, max_w: f32) -> El {
    let b = t.board;
    let card_w = PDF_CARD_W.min(max_w.max(180.0));
    let key = match &item.source {
        MediaSource::Attachment { id, .. } => format!("chat-pdf-{id}"),
        MediaSource::LocalFile { .. } | MediaSource::RemoteUrl { .. } => {
            format!("chat-file-pdf-{}", item.key_slug())
        }
    };
    let preview_path = item.preview_fetch_path(1);
    let preview = load(s, &preview_path, card_w.max(PDF_PREVIEW_H));
    let info = item
        .local_file_path()
        .and_then(|p| s.shell.attachments.media_info.get(p));
    let pages = info.and_then(|i| i.page_count);
    let size = item.size.or_else(|| info.map(|i| i.size));
    let meta_parts: Vec<String> = [
        pages.map(|n| texts::pdf_pages_short(t.lang, n)),
        size.filter(|&sz| sz > 0).map(texts::format_size),
    ]
    .into_iter()
    .flatten()
    .collect();
    let meta = meta_parts.join(" · ");

    let clicked = item.clone();
    let preview_area = if preview.is_ready() && preview.error().is_none() {
        let preview_h = match preview.size() {
            Some([w, h]) if w > 0 && h > 0 => {
                (card_w * h as f32 / w as f32).clamp(120.0, 260.0).round()
            }
            _ => PDF_PREVIEW_H,
        };
        el().size(card_w, preview_h)
            .fill(Color::WHITE)
            .pixels_fit(preview.pixels(), SurfaceFit::Fit)
            .a11y_hidden()
    } else if preview.error().is_some() {
        col()
            .size(card_w, 108.0)
            .fill(b.background_secondary_default)
            .center()
            .gap(6.0)
            .child(icon(&icons::PDF, 26.0).color(t.red).a11y_hidden())
            .child(
                text(texts::EXPAND_MEDIA.get(t.lang))
                    .font(ui::caption_1_regular())
                    .color(b.text_tertiary)
                    .a11y_hidden(),
            )
    } else {
        ui::skeleton(t).size(card_w, PDF_PREVIEW_H)
    };

    col()
        .key(key)
        .role("button")
        .label(format!("{} · {}", texts::PDF_BADGE.get(t.lang), item.name))
        .help(texts::EXPAND_MEDIA.get(t.lang))
        .w(card_w)
        .radius(12.0)
        .clip_rounded(12.0)
        .fill(b.background_primary_default)
        .border(1.0, b.separator_border)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, b.border_focus_ring)
        .on_press(move |s: &mut AppState| {
            open_lightbox(s, clicked.clone());
        })
        .child(preview_area)
        .child(
            row()
                .w_full()
                .px(10.0)
                .py(8.0)
                .center_y()
                .justify_between()
                .gap(8.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], b.separator_border)
                .border_layout()
                .child(
                    row()
                        .min_w(0.0)
                        .shrink()
                        .center_y()
                        .gap(6.0)
                        .child(
                            text(texts::PDF_BADGE.get(t.lang))
                                .font(mono(9.5, 600.0, 12.0, 0.04))
                                .color(t.red)
                                .px(5.0)
                                .py(2.0)
                                .radius(4.0)
                                .fill(t.red.alpha(0.14)),
                        )
                        .child(
                            col()
                                .min_w(0.0)
                                .shrink()
                                .gap(1.0)
                                .child(
                                    text(item.name.clone())
                                        .font(ui::caption_1_medium())
                                        .color(b.text_primary)
                                        .truncate()
                                        .shrink(),
                                )
                                .children((!meta.is_empty()).then(|| {
                                    text(meta)
                                        .font(sans(10.5, 400.0, 14.0, 0.0))
                                        .color(b.text_tertiary)
                                        .truncate()
                                })),
                        ),
                )
                .child(
                    icon(&icons::EXPAND, 13.0)
                        .color(b.foreground_icon_secondary)
                        .a11y_hidden(),
                ),
        )
}

fn file_chip(t: &Tokens, item: &MediaItem) -> El {
    let b = t.board;
    let clicked = item.clone();
    let key = match &item.source {
        MediaSource::Attachment { id, .. } => format!("chat-file-{id}"),
        MediaSource::LocalFile { .. } => format!("chat-file-fallback-{}", item.key_slug()),
        MediaSource::RemoteUrl { .. } => format!("chat-remote-fallback-{}", item.key_slug()),
    };
    let label = match item.size {
        Some(size) if size > 0 => format!("{} ({})", item.name, texts::format_size(size)),
        _ => item.name.clone(),
    };
    let glyph = match TileKind::classify(&item.name, &item.mime) {
        TileKind::Audio => &icons::MUSIC,
        TileKind::Code => &icons::CODE_SLASH,
        TileKind::Document if item.name.to_ascii_lowercase().ends_with(".pdf") => &icons::PDF,
        _ => &icons::NAV_RULES,
    };
    row()
        .key(key)
        .role("button")
        .label(label)
        .help(texts::OPEN_ATTACHMENT.get(t.lang))
        .h(32.0)
        .max_w(320.0)
        .px(9.0)
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .fill(b.background_primary_default)
        .hover_fill(b.background_primary_hover)
        .border(1.0, b.separator_border)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, b.border_focus_ring)
        .child(icon(glyph, 14.0).color(b.text_secondary).a11y_hidden())
        .child(
            text(item.name.clone())
                .font(ui::caption_1_medium())
                .color(b.text_primary)
                .truncate()
                .shrink()
                .a11y_hidden(),
        )
        .children(item.size.filter(|&sz| sz > 0).map(|size| {
            text(texts::format_size(size))
                .font(ui::caption_1_regular())
                .color(b.text_tertiary)
                .a11y_hidden()
        }))
        .on_press(move |s: &mut AppState, tx: &mut Tx| open_media_or_viewer(s, &clicked, tx))
}

pub fn lightbox(s: &AppState, cx: &mut Cx<AppState>, t: &Tokens) -> Option<El> {
    const VIEWPORT_MARGIN: f32 = 32.0;
    const MODAL_PAD: f32 = 16.0;
    const MODAL_GAP: f32 = 12.0;
    const HEADER_H: f32 = 32.0;
    const MAX_MEDIA_W: f32 = 1120.0;
    const MAX_MEDIA_H: f32 = 760.0;
    const MIN_MODAL_W: f32 = 360.0;

    let lb = s.shell.attachments.lightbox.as_ref()?;
    let item = &lb.item;
    let b = t.board;
    let (win_w, win_h) = cx.window_size();
    let max_modal_w = (win_w - VIEWPORT_MARGIN * 2.0).max(280.0);
    let max_modal_h = (win_h - VIEWPORT_MARGIN * 2.0).max(220.0);
    let chrome_w = MODAL_PAD * 2.0 + 2.0;
    let footer_h = if item.kind == Some(MediaKind::Pdf) {
        44.0
    } else {
        0.0
    };
    let chrome_h = MODAL_PAD * 2.0 + HEADER_H + MODAL_GAP + footer_h + 2.0;
    let max_body_w = (max_modal_w - chrome_w).clamp(180.0, MAX_MEDIA_W);
    let max_body_h = (max_modal_h - chrome_h).clamp(140.0, MAX_MEDIA_H);

    let (body, content_w) = match item.kind {
        Some(MediaKind::Video) => {
            let state = video_state_for(s, item);
            let thumb = hold(s, &item.preview_fetch_path(1), WHOLE);
            let natural = match &state {
                VideoPlayerState::Active { player, .. } => player.natural_size(),
                _ => None,
            }
            .or_else(|| {
                thumb
                    .is_ready()
                    .then(|| thumb.size())
                    .flatten()
                    .map(|[w, h]| (w, h))
            });
            let max_stage_h = (max_body_h - CONTROLS_BAR_H).max(160.0);
            let (vw, vh) = video_player::video_frame_size(
                natural,
                max_body_w,
                max_stage_h,
                240.0,
                160.0,
                (max_body_w.min(820.0), max_stage_h.min(460.0)),
            );
            let surface = VideoPlayer::new(
                "lightbox-preview",
                item.name.clone(),
                vw,
                vh,
                state,
                video_labels(t.lang),
                video_actions(item, false),
            )
            .size_label(item.size.map(texts::format_size))
            .poster(thumb.is_ready().then_some(&thumb), SurfaceFit::Fit)
            .border(false)
            .footer(false)
            .build(t);
            (surface, vw)
        }
        Some(MediaKind::Audio) => {
            let card_w = max_body_w.min(480.0);
            (
                el().key("lightbox-preview")
                    .w(card_w)
                    .child(audio_player_surface(s, t, item, card_w, false)),
                card_w,
            )
        }
        Some(MediaKind::Pdf) => {
            let page_path = item.preview_fetch_path(lb.pdf_page);
            let image = hold(s, &page_path, WHOLE);
            let (img_w, img_h) = match image.size() {
                Some([w, h]) if w > 0 && h > 0 => {
                    let (w, h) = (w as f32, h as f32);
                    let scale = (max_body_w / w).min(max_body_h / h).min(1.0);
                    (
                        (w * scale).round().max(180.0),
                        (h * scale).round().max(180.0),
                    )
                }
                _ => (max_body_w.min(640.0), max_body_h.min(540.0)),
            };
            let preview = if image.error().is_some() {
                col()
                    .key("lightbox-preview")
                    .size(img_w, img_h.min(260.0))
                    .radius(12.0)
                    .fill(b.background_secondary_default)
                    .center()
                    .gap(8.0)
                    .child(icon(&icons::PDF, 32.0).color(t.red).a11y_hidden())
                    .child(
                        text(texts::MEDIA_UNAVAILABLE.get(t.lang))
                            .font(ui::body_2_regular())
                            .color(b.text_secondary),
                    )
            } else if !image.is_ready() {
                ui::skeleton(t)
                    .key("lightbox-preview")
                    .size(img_w, img_h)
                    .radius(12.0)
            } else {
                el().key("lightbox-preview")
                    .size(img_w, img_h)
                    .radius(12.0)
                    .clip_rounded(12.0)
                    .fill(Color::WHITE)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit)
                    .a11y_hidden()
            };
            (preview, img_w)
        }
        _ => {
            let image = hold(s, &item.preview_fetch_path(1), WHOLE);
            let (img_w, img_h, nat_w) = match image.size() {
                Some([w, h]) if w > 0 && h > 0 => {
                    let (w, h) = (w as f32, h as f32);
                    let scale = (max_body_w / w).min(max_body_h / h).min(1.0);
                    (
                        (w * scale).round().max(1.0),
                        (h * scale).round().max(1.0),
                        w,
                    )
                }
                _ => (max_body_w.min(640.0), max_body_h.min(420.0), 1.0),
            };
            let preview = if image.error().is_some() {
                col()
                    .key("lightbox-preview")
                    .size(img_w, img_h.min(260.0))
                    .radius(12.0)
                    .fill(b.background_secondary_default)
                    .center()
                    .gap(8.0)
                    .child(
                        icon(&icons::FILE, 28.0)
                            .color(b.foreground_icon_tertiary)
                            .a11y_hidden(),
                    )
                    .child(
                        text(texts::MEDIA_UNAVAILABLE.get(t.lang))
                            .font(ui::body_2_regular())
                            .color(b.text_secondary),
                    )
            } else if !image.is_ready() {
                ui::skeleton(t)
                    .key("lightbox-preview")
                    .size(img_w, img_h)
                    .radius(12.0)
            } else {
                let bounds = ZoomBounds {
                    width: img_w,
                    height: img_h,
                    viewport_width: img_w,
                    viewport_height: img_h,
                    max_scale: MAX_LIGHTBOX_ZOOM,
                    fit_bias: [0.0, 0.0],
                };
                lb.zoom.bounds.set(bounds);
                lb.zoom
                    .fit_ratio
                    .set((img_w / nat_w.max(1.0)).clamp(0.01, 1.0));
                let clamped = zoom_math::clamp_view(lb.zoom.view, &bounds);
                lb.zoom.pan_live.set([clamped.x, clamped.y]);
                let scale = clamped.scale;
                let zoomed = scale > 1.0 + ZOOM_EPS;
                let dragging = lb.zoom.drag_origin.is_some();
                let draw_w = (img_w * scale).round().max(1.0);
                let draw_h = (img_h * scale).round().max(1.0);
                let base_x = (img_w - draw_w) * 0.5;
                let base_y = (img_h - draw_h) * 0.5;
                let cursor = if dragging {
                    Cursor::Grabbing
                } else if zoomed {
                    Cursor::Grab
                } else {
                    Cursor::ZoomIn
                };
                el().key("lightbox-preview")
                    .size(img_w, img_h)
                    .radius(12.0)
                    .clip_rounded(12.0)
                    .cursor(cursor)
                    .on_wheel(|s: &mut AppState, e: WheelEvent, tx: &mut Tx| {
                        handle_lightbox_wheel(s, e, tx)
                    })
                    .on_magnify(|s: &mut AppState, e: MagnifyEvent, tx: &mut Tx| {
                        handle_lightbox_magnify(s, e, tx)
                    })
                    .on_drag(|s: &mut AppState, d: &mut Drag, tx: &mut Tx| {
                        handle_lightbox_drag(s, d, tx);
                    })
                    .child(
                        el().key("lightbox-preview-image")
                            .absolute(base_x, base_y)
                            .size(draw_w, draw_h)
                            .live_offset(&lb.zoom.pan_live)
                            .instant_changes()
                            .pixels_fit(image.pixels(), SurfaceFit::Fit)
                            .a11y_hidden(),
                    )
            };
            (preview, img_w)
        }
    };

    let image_ready = lb.is_zoomable() && lb.zoom.bounds.get().viewport_width > 0.0;
    let zoom_scale = lb.zoom.view.scale.clamp(1.0, MAX_LIGHTBOX_ZOOM);
    let is_zoomed = zoom_scale > 1.0 + ZOOM_EPS;
    let can_zoom_in = zoom_scale < MAX_LIGHTBOX_ZOOM - ZOOM_EPS;
    let min_modal_w = if image_ready {
        480.0_f32.min(max_modal_w)
    } else {
        MIN_MODAL_W.min(max_modal_w)
    };
    let modal_w = (content_w + chrome_w).max(min_modal_w).min(max_modal_w);
    let opened = item.clone();
    let copy_path_val = item.local_file_path().map(str::to_owned);
    let copy_url_val = item.remote_url().map(str::to_owned);
    let zoom_controls = image_ready.then(|| {
        let zoom_label = if is_zoomed {
            format!("{}%", (zoom_scale * 100.0).round() as u32)
        } else {
            texts::FIT_ZOOM.get(t.lang).to_owned()
        };
        row()
            .key("lightbox-zoom-controls")
            .center_y()
            .gap(4.0)
            .child(
                Button::icon_only(
                    "lightbox-zoom-out",
                    texts::ZOOM_OUT.get(t.lang),
                    &icons::MINUS,
                )
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Small)
                .disabled(!is_zoomed)
                .build(t)
                .on_press(|s: &mut AppState, tx: &mut Tx| zoom_step(s, -1, tx)),
            )
            .child(
                Button::new("lightbox-zoom-reset", zoom_label)
                    .kind(ButtonKind::Secondary)
                    .size(ButtonSize::Small)
                    .disabled(!is_zoomed)
                    .build(t)
                    .label(texts::ZOOM_RESET.get(t.lang))
                    .on_press(|s: &mut AppState, tx: &mut Tx| zoom_reset(s, tx)),
            )
            .child(
                Button::icon_only("lightbox-zoom-in", texts::ZOOM_IN.get(t.lang), &icons::PLUS)
                    .kind(ButtonKind::Secondary)
                    .size(ButtonSize::Small)
                    .disabled(!can_zoom_in)
                    .build(t)
                    .on_press(|s: &mut AppState, tx: &mut Tx| zoom_step(s, 1, tx)),
            )
    });
    let header = row()
        .w_full()
        .h(HEADER_H)
        .center_y()
        .justify_between()
        .gap(12.0)
        .child(
            row()
                .min_w(0.0)
                .shrink()
                .center_y()
                .gap(8.0)
                .children((item.kind == Some(MediaKind::Pdf)).then(|| {
                    text(texts::PDF_BADGE.get(t.lang))
                        .font(mono(10.0, 600.0, 14.0, 0.04))
                        .color(t.red)
                        .px(6.0)
                        .py(2.0)
                        .radius(4.0)
                        .fill(t.red.alpha(0.14))
                }))
                .child(
                    text(item.name.clone())
                        .font(ui::body_medium())
                        .color(b.text_primary)
                        .truncate()
                        .shrink(),
                )
                .children(item.size.filter(|&sz| sz > 0).map(|size| {
                    text(texts::format_size(size))
                        .font(ui::caption_1_regular())
                        .color(b.text_tertiary)
                })),
        )
        .child(
            row()
                .center_y()
                .gap(8.0)
                .children(zoom_controls)
                .children(copy_path_val.map(|p| {
                    Button::new("lightbox-copy-path", texts::COPY_PATH.get(t.lang))
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Small)
                        .leading_icon(&icons::COPY)
                        .build(t)
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            tx.copy_then(p.clone(), |s: &mut AppState, result, tx| {
                                if let Err(rune::CopyError::Failed(error)) = result {
                                    s.notify_error(texts::failed(s.lang(), &error), tx);
                                }
                            });
                            s.notify(texts::PATH_COPIED.get(s.lang()), tx);
                        })
                }))
                .children(copy_url_val.map(|u| {
                    Button::new("lightbox-copy-url", texts::COPY.get(t.lang))
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Small)
                        .leading_icon(&icons::COPY)
                        .build(t)
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            tx.copy_then(u.clone(), |s: &mut AppState, result, tx| {
                                if let Err(rune::CopyError::Failed(error)) = result {
                                    s.notify_error(texts::failed(s.lang(), &error), tx);
                                }
                            });
                            s.notify(texts::COPIED.get(s.lang()), tx);
                        })
                }))
                .child(
                    Button::new("lightbox-open", texts::OPEN_ATTACHMENT.get(t.lang))
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Small)
                        .leading_icon(&icons::EXTERNAL)
                        .build(t)
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            open_media_externally(s, &opened, tx);
                        }),
                )
                .child(
                    ui::close_button(t, "lightbox-close", texts::CLOSE.get(t.lang), CloseSize::Sm)
                        .on_press(close_lightbox),
                ),
        );

    let pdf_footer = (item.kind == Some(MediaKind::Pdf)).then(|| {
        let can_prev = lb.pdf_page > 1;
        let can_next = lb.pdf_total_pages.is_none_or(|total| lb.pdf_page < total);
        row()
            .key("lightbox-pdf-nav")
            .w_full()
            .h(32.0)
            .center_y()
            .justify_center()
            .gap(12.0)
            .child(
                Button::new("lightbox-pdf-prev", texts::PREVIOUS_PAGE.get(t.lang))
                    .kind(ButtonKind::Secondary)
                    .size(ButtonSize::Xs)
                    .leading_icon(&icons::BACK)
                    .disabled(!can_prev)
                    .build(t)
                    .on_press(|s: &mut AppState| step_pdf_page(s, -1)),
            )
            .child(
                text(texts::pdf_page_label(
                    t.lang,
                    lb.pdf_page,
                    lb.pdf_total_pages,
                ))
                .font(ui::caption_1_medium())
                .color(b.text_secondary),
            )
            .child(
                Button::new("lightbox-pdf-next", texts::NEXT_PAGE.get(t.lang))
                    .kind(ButtonKind::Secondary)
                    .size(ButtonSize::Xs)
                    .trailing_icon(&icons::CHEVRON_RIGHT)
                    .disabled(!can_next)
                    .build(t)
                    .on_press(|s: &mut AppState| step_pdf_page(s, 1)),
            )
    });

    let modal = ui::shadowed(col(), &b.shadow_xs)
        .key("attachment-lightbox")
        .role("dialog")
        .label(item.name.clone())
        .w(modal_w)
        .max_w(max_modal_w)
        .max_h(max_modal_h)
        .padding(MODAL_PAD)
        .gap(MODAL_GAP)
        .radius(16.0)
        .fill(b.background_primary_default)
        .border(1.0, b.separator_border)
        .modal(true, close_lightbox)
        .on_escape(|s: &mut AppState, _| close_lightbox(s))
        .focusable(true)
        .on_key(|s: &mut AppState, event: &KeyEvent, tx: &mut Tx| handle_lightbox_key(s, event, tx))
        .child(header)
        .child(el().w_full().center().child(body))
        .children(pdf_footer);
    Some(
        el().key("lightbox-layer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .paint_order(1)
            .on_wheel(|_: &mut AppState, _, _| true)
            .child(ui::modal_backdrop("lightbox-scrim").on_press(close_lightbox))
            .child(modal),
    )
}

pub fn handle_zoom_shortcut(
    s: &mut AppState,
    action: crate::zoom::ZoomAction,
    tx: &mut Tx,
) -> bool {
    let Some(lb) = &s.shell.attachments.lightbox else {
        return false;
    };
    if !lb.is_zoomable() {
        return false;
    }
    match action {
        crate::zoom::ZoomAction::In => zoom_step(s, 1, tx),
        crate::zoom::ZoomAction::Out => zoom_step(s, -1, tx),
        crate::zoom::ZoomAction::Reset => zoom_reset(s, tx),
    }
    true
}

fn handle_lightbox_key(s: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    match &event.key {
        Key::Escape => {
            close_lightbox(s);
            return true;
        }
        Key::Left
            if s.shell
                .attachments
                .lightbox
                .as_ref()
                .is_some_and(|l| l.item.kind == Some(MediaKind::Pdf)) =>
        {
            step_pdf_page(s, -1);
            return true;
        }
        Key::Right
            if s.shell
                .attachments
                .lightbox
                .as_ref()
                .is_some_and(|l| l.item.kind == Some(MediaKind::Pdf)) =>
        {
            step_pdf_page(s, 1);
            return true;
        }
        _ => {}
    }
    let zoomable = s
        .shell
        .attachments
        .lightbox
        .as_ref()
        .is_some_and(LightboxState::is_zoomable);
    if !zoomable || event.mods.ctrl || event.mods.cmd || event.mods.alt {
        return false;
    }
    if matches!(
        tx.physical_key(),
        Some(PhysicalKeyCode::NumpadAdd | PhysicalKeyCode::NumpadEqual)
    ) || matches!(&event.key, Key::Text(t) if t == "+" || t == "=")
    {
        zoom_step(s, 1, tx);
        return true;
    }
    if matches!(tx.physical_key(), Some(PhysicalKeyCode::NumpadSubtract))
        || matches!(&event.key, Key::Text(t) if t == "-" || t == "_")
    {
        zoom_step(s, -1, tx);
        return true;
    }
    if matches!(tx.physical_key(), Some(PhysicalKeyCode::Numpad0))
        || matches!(&event.key, Key::Text(t) if t == "0")
    {
        zoom_reset(s, tx);
        return true;
    }
    false
}

fn zoom_step(s: &mut AppState, steps: i32, tx: &mut Tx) {
    let Some(lb) = &mut s.shell.attachments.lightbox else {
        return;
    };
    if !lb.is_zoomable() {
        return;
    }
    let bounds = lb.zoom.bounds.get();
    if bounds.viewport_width <= 0.0 || bounds.viewport_height <= 0.0 {
        return;
    }
    let target = lb.zoom.view.scale * STEP.powi(steps);
    let next = if target <= 1.0 + ZOOM_EPS {
        FIT_VIEW
    } else {
        zoom_math::zoom_at(lb.zoom.view, target, [0.0, 0.0], &bounds)
    };
    lb.zoom.view = next;
    lb.zoom.sync_pan_live();
    tx.instant();
}

fn zoom_reset(s: &mut AppState, tx: &mut Tx) {
    let Some(lb) = &mut s.shell.attachments.lightbox else {
        return;
    };
    lb.zoom.reset();
    tx.instant();
}

fn zoom_around_local(s: &mut AppState, factor: f32, local: [f32; 2], tx: &mut Tx) {
    let Some(lb) = &mut s.shell.attachments.lightbox else {
        return;
    };
    if !lb.is_zoomable() || !factor.is_finite() || factor <= 0.0 {
        return;
    }
    let bounds = lb.zoom.bounds.get();
    if bounds.viewport_width <= 0.0 || bounds.viewport_height <= 0.0 {
        return;
    }
    let anchor = [
        local[0] - bounds.viewport_width * 0.5,
        local[1] - bounds.viewport_height * 0.5,
    ];
    let target = lb.zoom.view.scale * factor;
    lb.zoom.view = if target <= 1.0 + ZOOM_EPS {
        FIT_VIEW
    } else {
        zoom_math::zoom_at(lb.zoom.view, target, anchor, &bounds)
    };
    lb.zoom.sync_pan_live();
    tx.instant();
}

fn toggle_zoom_at(s: &mut AppState, local: [f32; 2], tx: &mut Tx) {
    let Some(lb) = &mut s.shell.attachments.lightbox else {
        return;
    };
    if !lb.is_zoomable() {
        return;
    }
    let bounds = lb.zoom.bounds.get();
    if bounds.viewport_width <= 0.0 || bounds.viewport_height <= 0.0 {
        return;
    }
    if lb.zoom.is_zoomed() {
        lb.zoom.reset();
    } else {
        let anchor = [
            local[0] - bounds.viewport_width * 0.5,
            local[1] - bounds.viewport_height * 0.5,
        ];
        let target = zoom_math::detail_scale(lb.zoom.fit_ratio.get()).clamp(2.0, 2.5);
        lb.zoom.view = zoom_math::zoom_at(lb.zoom.view, target, anchor, &bounds);
        lb.zoom.sync_pan_live();
    }
    tx.instant();
}

fn handle_lightbox_wheel(s: &mut AppState, e: WheelEvent, tx: &mut Tx) -> bool {
    let Some(lb) = &mut s.shell.attachments.lightbox else {
        return false;
    };
    if !lb.is_zoomable() {
        return true;
    }
    if e.mods.ctrl || e.mods.cmd {
        let factor = zoom_math::wheel_zoom_factor(-e.dy);
        zoom_around_local(s, factor, [e.x, e.y], tx);
        return true;
    }
    if e.precise && lb.zoom.is_zoomed() && (e.dx != 0.0 || e.dy != 0.0) {
        let bounds = lb.zoom.bounds.get();
        lb.zoom.view = zoom_math::pan_by(lb.zoom.view, [e.dx, e.dy], &bounds);
        lb.zoom.sync_pan_live();
        tx.instant();
        tx.live_only();
        return true;
    }
    if e.dy != 0.0 {
        let factor = zoom_math::wheel_zoom_factor(-e.dy);
        zoom_around_local(s, factor, [e.x, e.y], tx);
    }
    true
}

fn handle_lightbox_magnify(s: &mut AppState, e: MagnifyEvent, tx: &mut Tx) -> bool {
    let Some(lb) = &s.shell.attachments.lightbox else {
        return false;
    };
    if !lb.is_zoomable() {
        return true;
    }
    let factor = if e.wheel {
        zoom_math::wheel_zoom_factor(-e.delta * 200.0)
    } else {
        (1.0 + e.delta).max(0.01)
    };
    zoom_around_local(s, factor, [e.x, e.y], tx);
    true
}

fn handle_lightbox_drag(s: &mut AppState, d: &mut Drag, tx: &mut Tx) {
    let Some(lb) = &mut s.shell.attachments.lightbox else {
        return;
    };
    if !lb.is_zoomable() {
        return;
    }
    match d.phase {
        Phase::Down => {
            if lb.zoom.is_zoomed() {
                lb.zoom.drag_origin = Some([lb.zoom.view.x, lb.zoom.view.y]);
            } else {
                lb.zoom.drag_origin = None;
            }
        }
        Phase::Move => {
            if let Some(origin) = lb.zoom.drag_origin {
                let bounds = lb.zoom.bounds.get();
                let next = ZoomView {
                    scale: lb.zoom.view.scale,
                    x: origin[0] + d.dx,
                    y: origin[1] + d.dy,
                };
                lb.zoom.view = zoom_math::clamp_view(next, &bounds);
                lb.zoom.sync_pan_live();
                tx.instant();
                tx.live_only();
            }
        }
        Phase::Up => {
            let origin = lb.zoom.drag_origin.take();
            if d.cancelled() {
                if let Some(origin) = origin {
                    let bounds = lb.zoom.bounds.get();
                    lb.zoom.view = zoom_math::clamp_view(
                        ZoomView {
                            scale: lb.zoom.view.scale,
                            x: origin[0],
                            y: origin[1],
                        },
                        &bounds,
                    );
                    lb.zoom.sync_pan_live();
                    tx.instant();
                }
            } else if d.clicks == 2 {
                let pos = [d.x, d.y];
                toggle_zoom_at(s, pos, tx);
            }
        }
    }
}

fn step_pdf_page(s: &mut AppState, delta: isize) {
    let Some(lb) = &mut s.shell.attachments.lightbox else {
        return;
    };
    let next = (lb.pdf_page as isize + delta).max(1) as usize;
    lb.pdf_page = match lb.pdf_total_pages {
        Some(total) => next.min(total.max(1)),
        None => next,
    };
    lb.zoom.reset();
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PlaybackSource {
    LocalFile(PathBuf),
    DaemonHttp { url: String, auth: String },
    RemoteHttp { url: String },
    InMemoryBytes,
}

fn looks_like_still_image(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || (bytes.len() >= 3 && bytes[0] == 0xff && bytes[1] == 0xd8 && bytes[2] == 0xff)
        || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
}

fn in_memory_media_bytes<'a>(s: &'a AppState, item: &MediaItem) -> Option<&'a Vec<u8>> {
    let exact = s
        .shell
        .attachments
        .local_bytes
        .get(&item.media_fetch_path());
    if let Some(bytes) = exact
        && !looks_like_still_image(bytes)
    {
        return Some(bytes);
    }
    if let Some(path) = item.local_file_path()
        && let Some(bytes) = s.shell.attachments.local_bytes.get(path)
        && !looks_like_still_image(bytes)
    {
        return Some(bytes);
    }
    None
}

fn offline_error_text(lang: mh_i18n::Lang, kind: Option<MediaKind>) -> String {
    match kind {
        Some(MediaKind::Audio) => texts::AUDIO_OFFLINE_ERROR.get(lang).to_owned(),
        _ => texts::VIDEO_OFFLINE_ERROR.get(lang).to_owned(),
    }
}

fn unavailable_error_text(lang: mh_i18n::Lang, kind: Option<MediaKind>) -> String {
    match kind {
        Some(MediaKind::Audio) => texts::AUDIO_UNAVAILABLE_ERROR.get(lang).to_owned(),
        _ => texts::VIDEO_UNAVAILABLE_ERROR.get(lang).to_owned(),
    }
}

fn fs_read_error_text(lang: mh_i18n::Lang, err: &FsReadError) -> Option<String> {
    match err {
        FsReadError::NotFound => Some(texts::MEDIA_NOT_FOUND_ERROR.get(lang).to_owned()),
        FsReadError::OutsideAllowed => {
            Some(texts::MEDIA_OUTSIDE_ALLOWED_ERROR.get(lang).to_owned())
        }
        FsReadError::PermissionDenied => Some(texts::MEDIA_PERMISSION_ERROR.get(lang).to_owned()),
        FsReadError::InvalidPath => Some(texts::MEDIA_INVALID_PATH_ERROR.get(lang).to_owned()),
        FsReadError::UnsupportedMedia => Some(texts::MEDIA_UNSUPPORTED.get(lang).to_owned()),
        FsReadError::TooLarge => Some(texts::MEDIA_TOO_LARGE.get(lang).to_owned()),
        FsReadError::NoDaemon
        | FsReadError::IsDirectory
        | FsReadError::NotAFile
        | FsReadError::Unreadable(_) => None,
    }
}

fn stream_error_message(lang: mh_i18n::Lang, err: &MediaStreamError) -> String {
    match err {
        MediaStreamError::Unauthorized => texts::MEDIA_AUTH_ERROR.get(lang).to_owned(),
        MediaStreamError::Forbidden(inner) => inner
            .as_ref()
            .and_then(|e| fs_read_error_text(lang, e))
            .unwrap_or_else(|| texts::MEDIA_PERMISSION_ERROR.get(lang).to_owned()),
        MediaStreamError::NotFound(inner) => inner
            .as_ref()
            .and_then(|e| fs_read_error_text(lang, e))
            .unwrap_or_else(|| texts::MEDIA_NOT_FOUND_ERROR.get(lang).to_owned()),
        MediaStreamError::PayloadTooLarge(inner) => inner
            .as_ref()
            .and_then(|e| fs_read_error_text(lang, e))
            .unwrap_or_else(|| texts::MEDIA_TOO_LARGE.get(lang).to_owned()),
        MediaStreamError::UnsupportedMedia(inner) => inner
            .as_ref()
            .and_then(|e| fs_read_error_text(lang, e))
            .unwrap_or_else(|| texts::MEDIA_UNSUPPORTED.get(lang).to_owned()),
        MediaStreamError::RangeNotSatisfiable => texts::MEDIA_RANGE_ERROR.get(lang).to_owned(),
        MediaStreamError::BadRequest(inner) => inner
            .as_ref()
            .and_then(|e| fs_read_error_text(lang, e))
            .unwrap_or_else(|| texts::MEDIA_INVALID_PATH_ERROR.get(lang).to_owned()),
        MediaStreamError::ContentChanged => texts::MEDIA_CHANGED_ERROR.get(lang).to_owned(),
        MediaStreamError::EmptyMedia => texts::MEDIA_EMPTY_ERROR.get(lang).to_owned(),
        MediaStreamError::ServerError(_) | MediaStreamError::HttpStatus(_) => {
            texts::MEDIA_SERVER_ERROR.get(lang).to_owned()
        }
        MediaStreamError::Network(_) | MediaStreamError::InvalidResponse(_) => {
            texts::MEDIA_STREAM_NETWORK_ERROR.get(lang).to_owned()
        }
        MediaStreamError::Cancelled => String::new(),
    }
}

pub(crate) fn resolve_playback_source(
    s: &AppState,
    item: &MediaItem,
) -> Result<PlaybackSource, String> {
    let lang = s.lang();
    match &item.source {
        MediaSource::LocalFile { path } => {
            // Prefer direct native file playback when offline or talking to a loopback daemon
            // so AVFoundation/GStreamer read the file directly without HTTP range/extension quirks.
            if s.client.endpoint().is_none_or(Endpoint::is_loopback)
                && let Some(local) = canonical_offline_allowed(s, path)
            {
                return Ok(PlaybackSource::LocalFile(local));
            }
            if let Some((url, auth)) = s.client.media_request(&fs_media_stream_path(path)) {
                return Ok(PlaybackSource::DaemonHttp { url, auth });
            }
            if in_memory_media_bytes(s, item).is_some() {
                return Ok(PlaybackSource::InMemoryBytes);
            }
            Err(unavailable_error_text(lang, item.kind))
        }
        MediaSource::Attachment { path, .. } => {
            if let Some((url, auth)) = s.client.media_request(path) {
                return Ok(PlaybackSource::DaemonHttp { url, auth });
            }
            if in_memory_media_bytes(s, item).is_some() {
                return Ok(PlaybackSource::InMemoryBytes);
            }
            Err(offline_error_text(lang, item.kind))
        }
        MediaSource::RemoteUrl { url } => {
            // Never attach daemon Bearer credentials to third-party URLs.
            let valid = crate::ui::file_link::parse_remote_image_url(url).is_some();
            if !valid {
                Err(texts::MEDIA_UNSUPPORTED.get(lang).to_owned())
            } else if s.client.endpoint().is_some() {
                Ok(PlaybackSource::RemoteHttp { url: url.clone() })
            } else {
                Err(offline_error_text(lang, item.kind))
            }
        }
    }
}

fn build_sync_player(
    s: &AppState,
    item: &MediaItem,
    kind: MediaKind,
    source: PlaybackSource,
) -> Result<Player, String> {
    let is_video = kind == MediaKind::Video;
    let player = match source {
        PlaybackSource::LocalFile(path) => {
            if is_video {
                Player::file(path)
            } else {
                Player::audio(RuneMediaSource::File(path))
            }
        }
        PlaybackSource::DaemonHttp { .. } => unreachable!(),
        PlaybackSource::RemoteHttp { url } => {
            if is_video {
                Player::url(url)
            } else {
                Player::audio(url)
            }
        }
        PlaybackSource::InMemoryBytes => {
            let bytes = in_memory_media_bytes(s, item)
                .ok_or_else(|| unavailable_error_text(s.lang(), Some(kind)))?;
            let ext = item.safe_extension().unwrap_or_default();
            let stream =
                MediaStream::from_bytes(Arc::from(bytes.as_slice()), item.mime.clone(), ext);
            if is_video {
                Player::stream(stream)
            } else {
                Player::audio_stream(stream)
            }
        }
    };
    if let Some(waker) = s.waker_clone() {
        player.set_waker(waker);
    }
    if is_video {
        player.set_muted(s.shell.attachments.video_muted);
    }
    Ok(player)
}

fn cancel_all_players(s: &mut AppState) {
    if let Some(prev) = s.shell.attachments.pending_player.take() {
        prev.cancel();
    }
    if let Some(prev) = s.shell.attachments.active_player.take() {
        prev.stop_and_cancel();
    }
}

fn start_daemon_stream_probe(
    s: &mut AppState,
    item: &MediaItem,
    kind: MediaKind,
    url: String,
    auth: String,
    autoplay: bool,
    pending_seek: Option<f64>,
) {
    let request_id = s.shell.attachments.next_player_req_id;
    s.shell.attachments.next_player_req_id += 1;
    let cancel = StreamCancel::new();
    let key = item.key.clone();
    let mime_hint = item.mime.clone();
    let ext_hint = item.safe_extension().unwrap_or_default();
    s.shell.attachments.pending_player = Some(PendingPlayer {
        request_id,
        key: key.clone(),
        kind,
        autoplay,
        pending_seek,
        cancel: cancel.clone(),
    });
    s.shell.attachments.failed_player = None;
    s.shell.attachments.media_rev += 1;

    let done_tx = s.shell.attachments.done_tx.clone();
    let waker = s.waker_clone();
    thread::spawn(move || {
        let result = HttpMediaStream::open(url, auth, mime_hint, ext_hint, cancel.clone());
        let _ = done_tx.send(WorkDone::StreamOpened {
            request_id,
            key,
            kind,
            autoplay,
            cancel,
            result,
        });
        if let Some(wake) = waker {
            wake();
        }
    });
}

fn ensure_player_active(s: &mut AppState, item: &MediaItem, autoplay: bool) {
    ensure_player_active_with_seek(s, item, autoplay, None);
}

fn ensure_player_active_with_seek(
    s: &mut AppState,
    item: &MediaItem,
    autoplay: bool,
    pending_seek: Option<f64>,
) {
    let Some(kind @ (MediaKind::Video | MediaKind::Audio)) = item.kind else {
        return;
    };
    if let Some(pending) = &mut s.shell.attachments.pending_player
        && pending.key == item.key
        && pending.kind == kind
    {
        if autoplay {
            pending.autoplay = true;
        }
        if pending_seek.is_some() {
            pending.pending_seek = pending_seek;
        }
        s.shell.attachments.failed_player = None;
        return;
    }
    if let Some(active) = &mut s.shell.attachments.active_player
        && active.key == item.key
        && active.kind == kind
    {
        let stream_failed = active
            .stream
            .as_ref()
            .and_then(|st| st.last_error())
            .is_some_and(|err| !matches!(err, MediaStreamError::Cancelled));
        if stream_failed || matches!(active.player.state(), PlayerState::Failed(_)) {
            if let Some(prev) = s.shell.attachments.active_player.take() {
                prev.stop_and_cancel();
            }
        } else {
            if autoplay {
                active.player.play();
            }
            if pending_seek.is_some() {
                active.pending_seek = pending_seek;
            }
            active.snapshot = snapshot_player(&active.player);
            s.shell.attachments.failed_player = None;
            s.shell.attachments.media_rev += 1;
            return;
        }
    }
    cancel_all_players(s);
    s.shell.attachments.failed_player = None;
    let source = match resolve_playback_source(s, item) {
        Ok(source) => source,
        Err(message) => {
            s.shell.attachments.failed_player = Some((item.key.clone(), message));
            s.shell.attachments.media_rev += 1;
            return;
        }
    };
    if let PlaybackSource::DaemonHttp { url, auth } = source {
        start_daemon_stream_probe(s, item, kind, url, auth, autoplay, pending_seek);
        return;
    }
    match build_sync_player(s, item, kind, source) {
        Ok(player) => {
            if autoplay {
                player.play();
            }
            let snapshot = snapshot_player(&player);
            s.shell.attachments.active_player = Some(ActivePlayer {
                key: item.key.clone(),
                kind,
                player,
                snapshot,
                stream: None,
                cancel: None,
                pending_seek,
            });
            s.shell.attachments.media_rev += 1;
        }
        Err(message) => {
            s.shell.attachments.failed_player = Some((item.key.clone(), message));
            s.shell.attachments.media_rev += 1;
        }
    }
}

fn retry_play(s: &mut AppState, item: &MediaItem) {
    cancel_all_players(s);
    s.shell.attachments.failed_player = None;
    ensure_player_active(s, item, true);
}

fn toggle_play(s: &mut AppState, item: &MediaItem) {
    let Some(kind @ (MediaKind::Video | MediaKind::Audio)) = item.kind else {
        return;
    };
    if let Some(pending) = &s.shell.attachments.pending_player
        && pending.key == item.key
        && pending.kind == kind
    {
        if let Some(prev) = s.shell.attachments.pending_player.take() {
            prev.cancel();
        }
        s.shell.attachments.media_rev += 1;
        return;
    }
    if let Some(active) = &mut s.shell.attachments.active_player
        && active.key == item.key
        && active.kind == kind
    {
        let stream_failed = active
            .stream
            .as_ref()
            .and_then(|st| st.last_error())
            .is_some_and(|err| !matches!(err, MediaStreamError::Cancelled));
        if stream_failed || matches!(active.player.state(), PlayerState::Failed(_)) {
            retry_play(s, item);
            return;
        }
        if active.player.is_playing() {
            active.player.pause();
        } else {
            active.player.play();
        }
        active.snapshot = snapshot_player(&active.player);
        s.shell.attachments.media_rev += 1;
        return;
    }
    ensure_player_active(s, item, true);
}

fn toggle_mute(s: &mut AppState, item: &MediaItem) {
    if let Some(active) = &mut s.shell.attachments.active_player
        && active.key == item.key
        && Some(active.kind) == item.kind
    {
        let muted = !active.player.muted();
        active.player.set_muted(muted);
        if active.kind == MediaKind::Video {
            s.shell.attachments.video_muted = muted;
        }
        active.snapshot = snapshot_player(&active.player);
        s.shell.attachments.media_rev += 1;
    }
}

fn seek_media(s: &mut AppState, item: &MediaItem, fraction: f64) {
    seek_media_inner(s, item, fraction, false);
}

fn seek_media_fast(s: &mut AppState, item: &MediaItem, fraction: f64) {
    seek_media_inner(s, item, fraction, true);
}

fn seek_media_inner(s: &mut AppState, item: &MediaItem, fraction: f64, fast: bool) {
    let clamped = fraction.clamp(0.0, 1.0);
    ensure_player_active_with_seek(s, item, false, Some(clamped));
    if let Some(active) = &mut s.shell.attachments.active_player
        && active.key == item.key
        && Some(active.kind) == item.kind
        && let Some(duration) = active.player.duration()
        && duration.is_finite()
        && duration > 0.0
    {
        let target = (duration * clamped).max(0.0);
        if fast {
            active.player.seek_fast(target);
        } else {
            active.player.seek(target);
        }
        active.pending_seek = None;
        active.snapshot = snapshot_player(&active.player);
        s.shell.attachments.media_rev += 1;
    }
}

fn canonical_offline_allowed(s: &AppState, raw: &str) -> Option<PathBuf> {
    let canon = std::fs::canonicalize(raw).ok()?;
    if !canon.is_file() {
        return None;
    }
    let mut roots = Vec::new();
    if let Some(home) = std::env::home_dir()
        && let Ok(c) = std::fs::canonicalize(home)
    {
        roots.push(c);
    }
    for project in &s.client.state().settings.projects {
        if let Ok(c) = std::fs::canonicalize(&project.path) {
            roots.push(c);
        }
    }
    if let Ok(c) = std::fs::canonicalize(std::env::temp_dir().join("mango-harness-attachments")) {
        roots.push(c);
    }
    roots
        .iter()
        .any(|root| canon.starts_with(root))
        .then_some(canon)
}

fn open_media_or_viewer(s: &mut AppState, item: &MediaItem, tx: &mut Tx) {
    if let MediaSource::LocalFile { path } = &item.source
        && item.kind.is_none()
    {
        super::file_viewer::open(
            s,
            FileTarget {
                path: path.clone(),
                line_start: None,
                line_end: None,
            },
            tx,
        );
        return;
    }
    open_media_externally(s, item, tx);
}

fn open_media_externally(s: &mut AppState, item: &MediaItem, tx: &mut Tx) {
    if let MediaSource::RemoteUrl { url } = &item.source {
        let opened = tx.open_url_then(url, |s: &mut AppState, result, tx| {
            if result.is_err() {
                s.notify_error(crate::settings::NO_BROWSER.get(s.lang()), tx);
            }
        });
        if opened.is_err() {
            s.notify_error(crate::settings::NO_BROWSER.get(s.lang()), tx);
        }
        return;
    }
    if s.client.endpoint().is_none_or(Endpoint::is_loopback)
        && let MediaSource::LocalFile { path } = &item.source
        && let Some(local) = canonical_offline_allowed(s, path)
    {
        if let Err(error) = tx.open_path(local) {
            s.notify_error(texts::failed(s.lang(), &error.to_string()), tx);
        }
        return;
    }
    let dest = cache_path(item);
    if matches!(item.source, MediaSource::Attachment { .. }) && dest.is_file() {
        if let Err(error) = tx.open_path(dest) {
            s.notify_error(texts::failed(s.lang(), &error.to_string()), tx);
        }
        return;
    }
    let fetch_path = item.media_fetch_path();
    let skip_still = matches!(item.kind, Some(MediaKind::Video | MediaKind::Audio));
    if let Some(bytes) = s
        .shell
        .attachments
        .local_bytes
        .get(&fetch_path)
        .filter(|b| !skip_still || !looks_like_still_image(b))
        .or_else(|| {
            item.local_file_path()
                .and_then(|p| s.shell.attachments.local_bytes.get(p))
                .filter(|b| !skip_still || !looks_like_still_image(b))
        })
    {
        if let Err(error) = write_cached(&dest, bytes) {
            s.notify_error(texts::failed(s.lang(), &error.to_string()), tx);
        } else if let Err(error) = tx.open_path(dest) {
            s.notify_error(texts::failed(s.lang(), &error.to_string()), tx);
        }
        return;
    }
    let max_bytes = if item.kind == Some(MediaKind::Video) {
        MAX_VIDEO_FETCH_BYTES
    } else {
        MAX_UPLOAD_BYTES as usize
    };
    let fetcher = s.client.fetcher(&fetch_path);
    let done_tx = s.shell.attachments.done_tx.clone();
    let waker = s.waker_clone();
    thread::spawn(move || {
        let result = fetcher(max_bytes)
            .and_then(|bytes| {
                write_cached(&dest, &bytes)?;
                Ok(dest)
            })
            .map_err(|error| error.to_string());
        let _ = done_tx.send(WorkDone::Opened { result });
        if let Some(wake) = waker {
            wake();
        }
    });
}

fn cache_path(item: &MediaItem) -> PathBuf {
    let file_name = match &item.source {
        MediaSource::Attachment { id, .. } => {
            let safe_id: String = id
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
                .collect();
            if safe_id.is_empty() {
                "attachment".to_owned()
            } else {
                safe_id
            }
        }
        MediaSource::LocalFile { .. } | MediaSource::RemoteUrl { .. } => {
            match item.safe_extension() {
                Some(ext) => format!("media-{}.{ext}", item.key_slug()),
                None => format!("media-{}", item.key_slug()),
            }
        }
    };
    std::env::temp_dir()
        .join("mango-harness-attachments")
        .join(file_name)
}

fn write_cached(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let nonce = TMP_NONCE.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".tmp.{}.{nonce}", std::process::id()));
    let result = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut file| {
            use std::io::Write;
            file.write_all(bytes)
        })
        .and_then(|()| std::fs::rename(&tmp, dest));
    if let Err(err) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

fn format_duration(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let mins = total / 60;
    let secs = total % 60;
    format!("{mins}:{secs:02}")
}

fn image_id(path: &str) -> ImageId {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    let mut id = ImageId::default();
    id[..8].copy_from_slice(&hasher.finish().to_le_bytes());
    id
}

fn load(s: &AppState, path: &str, longest_side: f32) -> Image {
    let pixels = (longest_side * DENSITY)
        .max(SMALLEST_PX)
        .log2()
        .ceil()
        .exp2();
    hold(s, path, pixels as u32)
}

fn hold(s: &AppState, path: &str, pixels: u32) -> Image {
    let mut images = s.shell.attachments.images.borrow_mut();
    let key = (path.to_string(), pixels);
    let inserted = !images.contains_key(&key);
    let held = images.entry(key).or_insert_with(|| Held {
        image: open_image(s, path, pixels),
        drawn: true,
        settled: false,
    });
    if inserted {
        let mut buckets = s.shell.attachments.path_buckets.borrow_mut();
        let list = buckets.entry(path.to_string()).or_default();
        if !list.contains(&pixels) {
            list.push(pixels);
        }
    }
    held.drawn = true;
    held.settled = held.image.is_ready() || held.image.error().is_some();
    held.image.clone()
}

fn demo_bytes_for<'a>(s: &'a AppState, path: &str) -> Option<&'a Vec<u8>> {
    if let Some(bytes) = s.shell.attachments.local_bytes.get(path) {
        return Some(bytes);
    }
    // Support staging demo bytes by raw local file path as well as encoded daemon query path.
    let query = path
        .strip_prefix("/v1/fs/media?")
        .or_else(|| path.strip_prefix("/v1/fs/preview?"))
        .or_else(|| {
            let rest = path.strip_prefix("/v1/fs/media/")?;
            let (name, q) = rest.split_once('?')?;
            (!name.is_empty() && !name.contains('/') && name != "info").then_some(q)
        });
    if let Some(query) = query {
        for pair in query.split('&') {
            if let Some(raw) = pair.strip_prefix("path=")
                && let Ok(decoded) = url::form_urlencoded::parse(format!("p={raw}").as_bytes())
                    .next()
                    .map(|(_, v)| v.into_owned())
                    .ok_or(())
                && let Some(bytes) = s.shell.attachments.local_bytes.get(&decoded)
            {
                return Some(bytes);
            }
        }
    }
    None
}

fn open_image(s: &AppState, path: &str, pixels: u32) -> Image {
    if let Some(bytes) = demo_bytes_for(s, path) {
        let image = s.images.load(bytes.clone());
        image.wait().ok();
        return image;
    }
    if path
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
        || path
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
    {
        let online = s.client.endpoint().is_some();
        let url = path.to_owned();
        let fetch = move |max_bytes| {
            if !online {
                return Err(ImageError("offline".to_owned()));
            }
            mh_client::fetch_remote_url(&url, max_bytes)
                .map(Into::into)
                .map_err(|error| ImageError(error.to_string()))
        };
        return if pixels == WHOLE {
            s.images.fetch_keyed(image_id(path), fetch)
        } else {
            s.images
                .fetch_keyed_scaled(image_id(path), pixels as f32, 1.0, fetch)
        };
    }
    let download = s.client.fetcher(path);
    let fetch = move |max_bytes| {
        download(max_bytes)
            .map(Into::into)
            .map_err(|error| ImageError(error.to_string()))
    };
    if pixels == WHOLE {
        s.images.fetch_keyed(image_id(path), fetch)
    } else {
        s.images
            .fetch_keyed_scaled(image_id(path), pixels as f32, 1.0, fetch)
    }
}

fn extension_of(name: &str) -> String {
    match name.rfind('.') {
        Some(dot) => name[dot..].to_ascii_lowercase(),
        None => String::new(),
    }
}

fn guess_mime(name: &str) -> &'static str {
    match extension_of(name).as_str() {
        ".png" => "image/png",
        ".jpg" | ".jpeg" => "image/jpeg",
        ".webp" => "image/webp",
        ".gif" => "image/gif",
        ".svg" => "image/svg+xml",
        ".heic" => "image/heic",
        ".heif" => "image/heif",
        ".avif" => "image/avif",
        ".mp4" => "video/mp4",
        ".mov" => "video/quicktime",
        ".webm" => "video/webm",
        ".m4v" => "video/x-m4v",
        ".mkv" => "video/x-matroska",
        ".avi" => "video/x-msvideo",
        ".pdf" => "application/pdf",
        ".txt" => "text/plain",
        ".md" | ".mdx" => "text/markdown",
        ".csv" => "text/csv",
        ".json" => "application/json",
        ".xml" => "application/xml",
        ".html" => "text/html",
        ".css" => "text/css",
        ".js" | ".mjs" | ".cjs" => "text/javascript",
        ".ts" | ".tsx" => "text/typescript",
        ".rs" | ".py" | ".go" | ".sh" | ".sql" | ".yaml" | ".yml" | ".toml" => "text/plain",
        ".mp3" => "audio/mpeg",
        ".wav" => "audio/wav",
        ".m4a" => "audio/mp4",
        ".ogg" => "audio/ogg",
        ".flac" => "audio/flac",
        ".aac" => "audio/aac",
        ".zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use mh_client::{Client, Config, Endpoint};
    use mh_protocol::envelope::ClientKind;

    fn online_app(url: &str) -> AppState {
        let mut s = AppState::demo();
        let config = Config::new(
            Endpoint {
                url: url.into(),
                token: "test-token".into(),
            },
            ClientKind::Desktop,
        );
        s.client = Client::connect(config, Arc::new(|| {}));
        s
    }

    #[test]
    fn resolves_local_file_directly_for_offline_and_loopback_daemons() {
        let dir = tempfile::tempdir().unwrap();
        let clip = dir.path().join("walkthrough.mp4");
        std::fs::write(&clip, b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom").unwrap();
        let clip_str = clip.to_string_lossy().to_string();
        let canon = std::fs::canonicalize(&clip).unwrap();

        let item = MediaItem::from_file_target(&FileTarget {
            path: clip_str.clone(),
            line_start: None,
            line_end: None,
        });

        // Offline: plays directly when inside an allowed project folder.
        let mut offline = AppState::demo();
        offline.edit_offline(|w| {
            w.settings.projects.push(mh_protocol::settings::Project {
                id: "tmp".into(),
                name: "tmp".into(),
                path: dir.path().to_string_lossy().into(),
                ..Default::default()
            });
        });
        assert_eq!(
            resolve_playback_source(&offline, &item),
            Ok(PlaybackSource::LocalFile(canon.clone()))
        );

        // Loopback daemon: still prefers direct local file playback when accessible locally.
        let local_daemon = online_app("http://127.0.0.1:4870");
        struct TempCleanup(PathBuf);
        impl Drop for TempCleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let temp_dir = std::env::temp_dir().join("mango-harness-attachments");
        std::fs::create_dir_all(&temp_dir).unwrap();
        let temp_clip = temp_dir.join(format!("test-loopback-{}.mp4", std::process::id()));
        let _cleanup = TempCleanup(temp_clip.clone());
        std::fs::write(
            &temp_clip,
            b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom",
        )
        .unwrap();
        let temp_canon = std::fs::canonicalize(&temp_clip).unwrap();
        let temp_item = MediaItem::from_file_target(&FileTarget {
            path: temp_clip.to_string_lossy().into(),
            line_start: None,
            line_end: None,
        });
        assert_eq!(
            resolve_playback_source(&local_daemon, &temp_item),
            Ok(PlaybackSource::LocalFile(temp_canon))
        );

        // Remote daemon: streams over HTTP using extension-bearing URL + Bearer auth.
        let remote_daemon = online_app("http://100.64.0.7:4870");
        let resolved = resolve_playback_source(&remote_daemon, &item).unwrap();
        match resolved {
            PlaybackSource::DaemonHttp { url, auth } => {
                assert!(
                    url.starts_with("http://100.64.0.7:4870/v1/fs/media/walkthrough.mp4?path="),
                    "expected extension-bearing stream URL, got {url}"
                );
                assert_eq!(auth, "Bearer test-token");
            }
            other => panic!("expected DaemonHttp, got {other:?}"),
        }
    }

    #[test]
    fn remote_urls_never_receive_daemon_auth_and_png_posters_are_not_played_as_video() {
        let remote_daemon = online_app("http://100.64.0.7:4870");
        let remote_item = MediaItem {
            key: "remote:https://cdn.example.com/demo.mp4".into(),
            name: "demo.mp4".into(),
            mime: "video/mp4".into(),
            size: None,
            kind: Some(MediaKind::Video),
            source: MediaSource::RemoteUrl {
                url: "https://cdn.example.com/demo.mp4".into(),
            },
        };
        assert_eq!(
            resolve_playback_source(&remote_daemon, &remote_item),
            Ok(PlaybackSource::RemoteHttp {
                url: "https://cdn.example.com/demo.mp4".into(),
            })
        );

        let mut offline = AppState::demo();
        let path = "/home/demo/recordings/demo.mp4";
        offline
            .shell
            .attachments
            .stage_demo(path, b"\x89PNG\r\n\x1a\nfake-poster".to_vec());
        let poster_only = MediaItem::from_file_target(&FileTarget {
            path: path.into(),
            line_start: None,
            line_end: None,
        });
        assert!(resolve_playback_source(&offline, &poster_only).is_err());

        // Real MP4 header bytes staged in memory are accepted.
        offline.shell.attachments.stage_demo(
            path,
            b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom".to_vec(),
        );
        assert_eq!(
            resolve_playback_source(&offline, &poster_only),
            Ok(PlaybackSource::InMemoryBytes)
        );
    }

    #[test]
    fn media_row_hash_updates_on_video_failure_and_active_player_changes() {
        let mut s = AppState::demo();
        let att = Attachment {
            id: "clip1.mp4".into(),
            kind: AttachmentKind::Video,
            name: "clip1.mp4".into(),
            mime: "video/mp4".into(),
            size: 1024,
            path: "/v1/chat/attachments/clip1.mp4".into(),
        };
        let other = Attachment {
            id: "other.mp4".into(),
            kind: AttachmentKind::Video,
            name: "other.mp4".into(),
            mime: "video/mp4".into(),
            size: 2048,
            path: "/v1/chat/attachments/other.mp4".into(),
        };
        let item = MediaItem::from_attachment(&att);

        let idle_hash = media_row_hash(&s, std::slice::from_ref(&att), "", false);
        let other_idle = media_row_hash(&s, std::slice::from_ref(&other), "", false);

        // Clicking play offline records a visible error and invalidates ONLY that item's row hash.
        toggle_play(&mut s, &item);
        let failed_hash = media_row_hash(&s, std::slice::from_ref(&att), "", false);
        let other_after_fail = media_row_hash(&s, std::slice::from_ref(&other), "", false);
        assert_ne!(idle_hash, failed_hash);
        assert_eq!(other_idle, other_after_fail);
        assert!(matches!(
            video_state_for(&s, &item),
            VideoPlayerState::Failed { .. }
        ));
    }

    #[test]
    fn real_mp4_inline_playback_decodes_frames_and_updates_controls() {
        use std::process::Command;

        let dir = tempfile::tempdir().unwrap();
        let clip_path = dir.path().join("real-walkthrough.mp4");
        let generated = Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=640x360:rate=24:duration=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-movflags",
                "+faststart",
            ])
            .arg(&clip_path)
            .status();
        let Ok(status) = generated else {
            return;
        };
        if !status.success() {
            return;
        }

        let clip_url = format!("file://{}", clip_path.display());
        let text_body = format!("Clip: [real-walkthrough.mp4]({clip_url})");
        let mut s = AppState::demo();
        s.edit_offline(|state| {
            state
                .settings
                .projects
                .push(mh_protocol::settings::Project {
                    id: "real-video-proj".into(),
                    name: "RealVideo".into(),
                    path: dir.path().to_string_lossy().into(),
                    ..Default::default()
                });
            let sol = state
                .agents
                .agents
                .iter_mut()
                .find(|a| a.id == "bot-sol")
                .expect("bot-sol");
            sol.messages.push(mh_protocol::agents::AgentMessage {
                id: "m-real-mp4".into(),
                sender: mh_protocol::agents::AgentMessageSender::Agent,
                text: text_body.clone(),
                at: 300,
                attachments: Vec::new(),
                error: None,
                reply_to: None,
                scheduled_run: None,

                agent_completion: None,
            });
        });
        s.nav.bots_v2 = true;
        s.panel.bots.tab = crate::panel::bots::PanelTab::Bots;
        s.panel.bots.open_bot("bot-sol".into());

        let item = MediaItem::from_file_target(&FileTarget {
            path: clip_path.to_string_lossy().into(),
            line_start: None,
            line_end: None,
        });
        let slug = item.key_slug();
        let base_key = format!("chat-file-video-{slug}");
        let idle_hash = media_row_hash(&s, &[], &text_body, false);

        toggle_play(&mut s, &item);
        assert!(
            s.shell.attachments.active_player.is_some(),
            "expected native player to activate for real MP4, failed_player={:?}",
            s.shell.attachments.failed_player
        );

        let mut rt = rune::Runtime::new(
            s,
            crate::app::view,
            (1440.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        // Drive headless frames so Rune's media backend probes & decodes the real MP4.
        rt.frame(0.0);
        rt.frame(0.5);

        let playing_hash = {
            let st = &rt.state;
            let active = st
                .shell
                .attachments
                .active_player
                .as_ref()
                .expect("active player stays mounted");
            assert!(
                !matches!(active.player.state(), rune::PlayerState::Failed(_)),
                "real MP4 playback failed unexpectedly: {:?}",
                active.player.state()
            );
            assert!(active.player.is_playing());
            if let Some(sz) = active.player.natural_size() {
                assert_eq!(sz, (640, 360));
            }
            if let Some(dur) = active.player.duration() {
                assert!(dur >= 1.5, "expected duration >= 1.5s, got {dur}");
            }
            media_row_hash(st, &[], &text_body, false)
        };
        assert_ne!(idle_hash, playing_hash);

        // Verify the active VideoPlayer controls bar renders cleanly inside the bot chat
        // with play/pause, scrub slider, mute, and expand all live and within bounds.
        let rect_of = |rt: &rune::Runtime<AppState>, suffix: &str| {
            let k = format!("{base_key}{suffix}");
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(&k))
                .unwrap_or_else(|| panic!("expected active element {k}"))
                .rect
        };
        let _stage = rect_of(&rt, "-stage");
        let controls = rect_of(&rt, "-controls");
        let play = rect_of(&rt, "-play-toggle");
        let scrub = rect_of(&rt, "-scrub");
        let mute = rect_of(&rt, "-mute");
        let expand = rect_of(&rt, "-expand");
        assert!(play[0] + play[2] <= scrub[0] + 1.0);
        assert!(scrub[0] + scrub[2] <= mute[0] + 1.0);
        assert!(mute[0] + mute[2] <= expand[0] + 1.0);
        assert!(
            expand[0] + expand[2] <= controls[0] + controls[2] + 1.0,
            "controls bar overflowed: expand={expand:?} controls={controls:?}"
        );

        // Mute, seek, and pause all update player state and invalidate the row hash.
        rt.update(|s, _| toggle_mute(s, &item));
        rt.frame(0.1);
        let muted_hash = {
            let st = &rt.state;
            assert!(
                st.shell
                    .attachments
                    .active_player
                    .as_ref()
                    .unwrap()
                    .player
                    .muted()
            );
            media_row_hash(st, &[], &text_body, false)
        };
        assert_ne!(playing_hash, muted_hash);

        rt.update(|s, _| {
            seek_media(s, &item, 0.5);
            toggle_play(s, &item);
        });
        rt.frame(0.1);
        let paused_hash = {
            let st = &rt.state;
            assert!(
                !st.shell
                    .attachments
                    .active_player
                    .as_ref()
                    .unwrap()
                    .player
                    .is_playing()
            );
            media_row_hash(st, &[], &text_body, false)
        };
        assert_ne!(muted_hash, paused_hash);
    }

    #[test]
    fn write_cached_writes_atomically_overwrites_and_cleans_up_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("cache");
        let dest = nested.join("preview.mp4");

        write_cached(&dest, b"first-payload").unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"first-payload");
        let entries: Vec<_> = std::fs::read_dir(&nested)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["preview.mp4"]);

        write_cached(&dest, b"second-longer-payload").unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"second-longer-payload");
        let entries: Vec<_> = std::fs::read_dir(&nested)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["preview.mp4"]);

        // Renaming a file over a directory fails and must remove the temporary sibling file.
        let blocked = nested.join("dir-target");
        std::fs::create_dir(&blocked).unwrap();
        assert!(write_cached(&blocked, b"will-fail").is_err());
        let mut entries: Vec<_> = std::fs::read_dir(&nested)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        entries.sort();
        assert_eq!(entries, vec!["dir-target", "preview.mp4"]);
    }

    #[test]
    fn demo_bytes_for_matches_extension_bearing_media_stream_urls() {
        let mut s = AppState::demo();
        let raw_path = "/home/demo/recordings/preview-rooftop-iphone.mp4";
        let bytes = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom".to_vec();
        s.shell.attachments.stage_demo(raw_path, bytes.clone());

        let stream_path = fs_media_stream_path(raw_path);
        assert!(stream_path.starts_with("/v1/fs/media/preview-rooftop-iphone.mp4?path="));
        assert_eq!(demo_bytes_for(&s, &stream_path), Some(&bytes));
        assert_eq!(
            demo_bytes_for(
                &s,
                "/v1/fs/media/preview-rooftop-iphone.mp4?path=%2Fhome%2Fdemo%2Frecordings%2Fpreview-rooftop-iphone.mp4",
            ),
            Some(&bytes)
        );
        assert_eq!(
            demo_bytes_for(
                &s,
                "/v1/fs/media/info?path=%2Fhome%2Fdemo%2Frecordings%2Fpreview-rooftop-iphone.mp4",
            ),
            None
        );
    }

    #[test]
    fn video_muted_persists_across_retry_play() {
        let mut s = AppState::demo();
        let raw_path = "/home/demo/recordings/mute-persist.mp4";
        s.shell.attachments.stage_demo(
            raw_path,
            b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom".to_vec(),
        );
        let item = MediaItem::from_file_target(&FileTarget {
            path: raw_path.into(),
            line_start: None,
            line_end: None,
        });

        assert!(!s.shell.attachments.video_muted);
        toggle_play(&mut s, &item);
        assert!(
            !s.shell
                .attachments
                .active_player
                .as_ref()
                .unwrap()
                .player
                .muted()
        );

        toggle_mute(&mut s, &item);
        assert!(s.shell.attachments.video_muted);
        assert!(
            s.shell
                .attachments
                .active_player
                .as_ref()
                .unwrap()
                .player
                .muted()
        );

        retry_play(&mut s, &item);
        assert!(s.shell.attachments.video_muted);
        assert!(
            s.shell
                .attachments
                .active_player
                .as_ref()
                .unwrap()
                .player
                .muted()
        );

        toggle_mute(&mut s, &item);
        assert!(!s.shell.attachments.video_muted);
        retry_play(&mut s, &item);
        assert!(
            !s.shell
                .attachments
                .active_player
                .as_ref()
                .unwrap()
                .player
                .muted()
        );
    }

    #[test]
    fn close_lightbox_pauses_active_player_and_bumps_media_rev() {
        let mut s = AppState::demo();
        let raw_path = "/home/demo/recordings/lightbox-pause.mp4";
        s.shell.attachments.stage_demo(
            raw_path,
            b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom".to_vec(),
        );
        let item = MediaItem::from_file_target(&FileTarget {
            path: raw_path.into(),
            line_start: None,
            line_end: None,
        });

        open_lightbox(&mut s, item);
        assert!(s.shell.attachments.lightbox.is_some());
        assert!(
            s.shell
                .attachments
                .active_player
                .as_ref()
                .unwrap()
                .player
                .is_playing()
        );
        let rev_before = s.shell.attachments.media_rev;

        close_lightbox(&mut s);
        assert!(s.shell.attachments.lightbox.is_none());
        let active = s.shell.attachments.active_player.as_ref().unwrap();
        assert!(!active.player.is_playing());
        assert!(!active.snapshot.is_playing);
        assert!(s.shell.attachments.media_rev > rev_before);
    }

    fn parse_byte_range(spec: &str, len: usize) -> Option<(usize, usize)> {
        if len == 0 {
            return None;
        }
        let (a, b) = spec.split_once('-')?;
        if a.is_empty() {
            let suffix: usize = b.parse().ok()?;
            if suffix == 0 {
                return None;
            }
            let start = len.saturating_sub(suffix);
            Some((start, len - 1))
        } else {
            let start: usize = a.parse().ok()?;
            if start >= len {
                return None;
            }
            let end = if b.is_empty() {
                len - 1
            } else {
                b.parse::<usize>().ok()?.min(len - 1)
            };
            (start <= end).then_some((start, end))
        }
    }

    struct MockMediaServer {
        base_url: String,
        authorized: Arc<AtomicU64>,
        unauthorized: Arc<AtomicU64>,
        matched_path: Arc<AtomicU64>,
        shutdown: Arc<std::sync::atomic::AtomicBool>,
        addr: std::net::SocketAddr,
        handle: Option<thread::JoinHandle<()>>,
    }

    impl MockMediaServer {
        fn start(
            body: Vec<u8>,
            expected_auth: &'static str,
            expected_path_prefix: &'static str,
        ) -> Self {
            use std::io::{BufRead, BufReader, Write};
            use std::sync::atomic::AtomicBool;

            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let base_url = format!("http://{addr}");
            let body = Arc::new(body);
            let authorized = Arc::new(AtomicU64::new(0));
            let unauthorized = Arc::new(AtomicU64::new(0));
            let matched_path = Arc::new(AtomicU64::new(0));
            let shutdown = Arc::new(AtomicBool::new(false));

            let auth_count = Arc::clone(&authorized);
            let unauth_count = Arc::clone(&unauthorized);
            let path_count = Arc::clone(&matched_path);
            let stop = Arc::clone(&shutdown);
            let handle = thread::spawn(move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = stream else { break };
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let body = Arc::clone(&body);
                    let auth_count = Arc::clone(&auth_count);
                    let unauth_count = Arc::clone(&unauth_count);
                    let path_count = Arc::clone(&path_count);
                    thread::spawn(move || {
                        let Ok(cloned) = stream.try_clone() else {
                            return;
                        };
                        let mut reader = BufReader::new(cloned);
                        let mut stream = stream;
                        loop {
                            let mut req_line = String::new();
                            if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
                                return;
                            }
                            let mut parts = req_line.split_whitespace();
                            let Some(method) = parts.next() else {
                                return;
                            };
                            let Some(target) = parts.next() else {
                                return;
                            };
                            let mut has_auth = false;
                            let mut range = None;
                            let mut close_conn = false;
                            loop {
                                let mut header = String::new();
                                if reader.read_line(&mut header).unwrap_or(0) == 0 {
                                    return;
                                }
                                let trimmed = header.trim_end();
                                if trimmed.is_empty() {
                                    break;
                                }
                                let (name, value) =
                                    trimmed.split_once(':').unwrap_or((trimmed, ""));
                                match name.trim().to_ascii_lowercase().as_str() {
                                    "authorization" => {
                                        has_auth = value.trim() == expected_auth;
                                    }
                                    "range" => {
                                        range =
                                            value.trim().strip_prefix("bytes=").map(str::to_owned);
                                    }
                                    "connection" => {
                                        close_conn = value.trim().eq_ignore_ascii_case("close");
                                    }
                                    _ => {}
                                }
                            }
                            if target.starts_with("/v1/ws") {
                                let _ = stream.write_all(
                                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                                );
                                return;
                            }
                            if !has_auth {
                                unauth_count.fetch_add(1, Ordering::SeqCst);
                                let _ = stream.write_all(
                                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n",
                                );
                                if close_conn {
                                    return;
                                }
                                continue;
                            }
                            auth_count.fetch_add(1, Ordering::SeqCst);
                            if target.starts_with(expected_path_prefix) {
                                path_count.fetch_add(1, Ordering::SeqCst);
                            }
                            let len = body.len();
                            let is_head = method.eq_ignore_ascii_case("HEAD");
                            if let Some(spec) = range {
                                let Some((start, end)) = parse_byte_range(&spec, len) else {
                                    let head = format!(
                                        "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{len}\r\nContent-Length: 0\r\n\r\n"
                                    );
                                    if stream.write_all(head.as_bytes()).is_err() || close_conn {
                                        return;
                                    }
                                    continue;
                                };
                                let chunk = &body[start..=end];
                                let head = format!(
                                    "HTTP/1.1 206 Partial Content\r\nContent-Type: video/mp4\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {start}-{end}/{len}\r\nContent-Length: {}\r\n\r\n",
                                    chunk.len()
                                );
                                if stream.write_all(head.as_bytes()).is_err() {
                                    return;
                                }
                                if !is_head && stream.write_all(chunk).is_err() {
                                    return;
                                }
                            } else {
                                let head = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nAccept-Ranges: bytes\r\nContent-Length: {len}\r\n\r\n"
                                );
                                if stream.write_all(head.as_bytes()).is_err() {
                                    return;
                                }
                                if !is_head && stream.write_all(&body).is_err() {
                                    return;
                                }
                            }
                            if close_conn {
                                return;
                            }
                        }
                    });
                }
            });

            Self {
                base_url,
                authorized,
                unauthorized,
                matched_path,
                shutdown,
                addr,
                handle: Some(handle),
            }
        }
    }

    impl Drop for MockMediaServer {
        fn drop(&mut self) {
            self.shutdown.store(true, Ordering::SeqCst);
            let _ = std::net::TcpStream::connect(self.addr);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn mount_rooftop_message(s: &mut AppState, clip_url: &str, msg_id: &str) {
        let text_body = format!("Clip: [preview-rooftop-iphone.mp4]({clip_url})");
        s.edit_offline(|state| {
            let sol = state
                .agents
                .agents
                .iter_mut()
                .find(|a| a.id == "bot-sol")
                .expect("bot-sol");
            sol.messages.push(mh_protocol::agents::AgentMessage {
                id: msg_id.into(),
                sender: mh_protocol::agents::AgentMessageSender::Agent,
                text: text_body,
                at: 400,
                attachments: Vec::new(),
                error: None,
                reply_to: None,
                scheduled_run: None,
                agent_completion: None,
            });
        });
        s.nav.bots_v2 = true;
        s.panel.bots.tab = crate::panel::bots::PanelTab::Bots;
        s.panel.bots.open_bot("bot-sol".into());
    }

    fn assert_rooftop_playback(mut s: AppState, item: &MediaItem, label: &str) {
        toggle_play(&mut s, item);
        assert!(
            s.shell.attachments.active_player.is_some()
                || s.shell.attachments.pending_player.is_some(),
            "{label}: expected native player or async stream probe to activate, failed_player={:?}",
            s.shell.attachments.failed_player
        );

        let mut rt = rune::Runtime::new(
            s,
            crate::app::view,
            (1440.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.update(|s, tx| {
            poll(s, tx);
        });
        rt.frame(0.0);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while std::time::Instant::now() < deadline {
            rt.update(|s, tx| {
                poll(s, tx);
            });
            rt.frame(0.05);
            if let Some((key, err)) = &rt.state.shell.attachments.failed_player {
                panic!("{label}: playback failed for {key}: {err}");
            }
            let ready = rt
                .state
                .shell
                .attachments
                .active_player
                .as_ref()
                .is_some_and(|active| {
                    matches!(active.player.state(), rune::PlayerState::Failed(_))
                        || (active.player.natural_size().is_some()
                            && active.player.duration().is_some()
                            && active.player.surface().latest().is_some())
                });
            if ready {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }

        {
            let active = rt
                .state
                .shell
                .attachments
                .active_player
                .as_ref()
                .expect("active player stays mounted");
            assert!(
                !matches!(active.player.state(), rune::PlayerState::Failed(_)),
                "{label}: playback failed unexpectedly: {:?}",
                active.player.state()
            );
            assert!(active.player.is_playing(), "{label}: expected playing");
            assert_eq!(
                active.player.natural_size(),
                Some((1280, 588)),
                "{label}: unexpected natural_size"
            );
            let dur = active.player.duration().expect("duration");
            assert!(
                (1.5..=2.5).contains(&dur),
                "{label}: expected duration ~2s, got {dur}"
            );
            assert_eq!(
                active.player.has_sound(),
                Some(false),
                "{label}: expected no-audio clip to report has_sound() == Some(false)"
            );
            assert!(
                active.player.surface().latest().is_some(),
                "{label}: expected decoded video frame on surface"
            );
        }

        rt.update(|s, tx| {
            seek_media_fast(s, item, 0.5);
            seek_media(s, item, 0.25);
            poll(s, tx);
        });
        rt.frame(0.1);
        let active = rt
            .state
            .shell
            .attachments
            .active_player
            .as_ref()
            .expect("active player stays mounted after seek");
        assert!(
            !matches!(active.player.state(), rune::PlayerState::Failed(_)),
            "{label}: playback failed after seek: {:?}",
            active.player.state()
        );
    }

    #[test]
    fn real_rooftop_1280x588_60fps_no_audio_plays_locally_and_over_auth_http() {
        use std::process::Command;

        let dir = tempfile::tempdir().unwrap();
        let clip_path = dir.path().join("preview-rooftop-iphone.mp4");
        let generated = Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=1280x588:rate=60:duration=2",
                "-an",
                "-c:v",
                "libx264",
                "-profile:v",
                "high",
                "-level:v",
                "3.2",
                "-pix_fmt",
                "yuv420p",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "iec61966-2-1",
                "-colorspace",
                "bt709",
                "-x264-params",
                "colorprim=bt709:transfer=iec61966-2-1:colormatrix=bt709",
                "-movflags",
                "+faststart",
            ])
            .arg(&clip_path)
            .status();
        let Ok(status) = generated else {
            return;
        };
        if !status.success() {
            return;
        }

        // 1. Direct local file playback.
        let mut local_app = AppState::demo();
        local_app.edit_offline(|state| {
            state
                .settings
                .projects
                .push(mh_protocol::settings::Project {
                    id: "rooftop-video-proj".into(),
                    name: "RooftopVideo".into(),
                    path: dir.path().to_string_lossy().into(),
                    ..Default::default()
                });
        });
        let local_item = MediaItem::from_file_target(&FileTarget {
            path: clip_path.to_string_lossy().into(),
            line_start: None,
            line_end: None,
        });
        let local_url = format!("file://{}", clip_path.display());
        mount_rooftop_message(&mut local_app, &local_url, "m-rooftop-local");
        assert_rooftop_playback(local_app, &local_item, "local");

        // 2. Authenticated HTTP/1.1 Range playback via `/v1/fs/media/preview-rooftop-iphone.mp4?path=...`.
        let mp4_bytes = std::fs::read(&clip_path).unwrap();
        let server = MockMediaServer::start(
            mp4_bytes,
            "Bearer test-token",
            "/v1/fs/media/preview-rooftop-iphone.mp4?path=",
        );
        let mut http_app = online_app(&server.base_url);
        let remote_virtual_path = "/remote/recordings/preview-rooftop-iphone.mp4";
        let http_item = MediaItem::from_file_target(&FileTarget {
            path: remote_virtual_path.into(),
            line_start: None,
            line_end: None,
        });
        match resolve_playback_source(&http_app, &http_item).unwrap() {
            PlaybackSource::DaemonHttp { url, auth } => {
                assert!(
                    url.starts_with(&format!(
                        "{}/v1/fs/media/preview-rooftop-iphone.mp4?path=",
                        server.base_url
                    )),
                    "unexpected stream url: {url}"
                );
                assert_eq!(auth, "Bearer test-token");
            }
            other => panic!("expected DaemonHttp, got {other:?}"),
        }
        http_app.shell.attachments.lightbox = Some(LightboxState {
            item: http_item.clone(),
            pdf_page: 1,
            pdf_total_pages: None,
            zoom: ImageZoomState::default(),
        });
        assert_rooftop_playback(http_app, &http_item, "auth-http");

        assert!(
            server.authorized.load(Ordering::SeqCst) > 0,
            "expected at least one authorized HTTP request"
        );
        assert_eq!(
            server.unauthorized.load(Ordering::SeqCst),
            0,
            "expected zero unauthorized HTTP requests"
        );
        assert!(
            server.matched_path.load(Ordering::SeqCst) > 0,
            "expected extension-bearing /v1/fs/media/preview-rooftop-iphone.mp4?path= request"
        );
    }

    #[test]
    fn real_audio_less_mp4_moov_at_tail_streams_over_authenticated_byte_stream() {
        use std::process::Command;

        let dir = tempfile::tempdir().unwrap();
        let clip_path = dir.path().join("preview-bells-01-iphone.mp4");
        // Matches real DEADLINE RUN iPhone clips (1280x588, 30fps, H.264 High@L3.1, no audio),
        // intentionally WITHOUT `+faststart` so `moov` sits at EOF and forces tail Range seeks.
        let generated = Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=1280x588:rate=30:duration=2",
                "-an",
                "-c:v",
                "libx264",
                "-profile:v",
                "high",
                "-level:v",
                "3.1",
                "-pix_fmt",
                "yuv420p",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "iec61966-2-1",
                "-colorspace",
                "bt709",
                "-x264-params",
                "colorprim=bt709:transfer=iec61966-2-1:colormatrix=bt709:threads=1",
                "-flags",
                "+bitexact",
                "-fflags",
                "+bitexact",
            ])
            .arg(&clip_path)
            .status();
        let Ok(status) = generated else {
            return;
        };
        if !status.success() {
            return;
        }

        let mp4_bytes = std::fs::read(&clip_path).unwrap();
        let server = MockMediaServer::start(
            mp4_bytes,
            "Bearer test-token",
            "/v1/fs/media/preview-bells-01-iphone.mp4?path=",
        );
        let mut http_app = online_app(&server.base_url);
        let remote_path = "/remote/vapp/preview-bells-01-iphone.mp4";
        let item = MediaItem::from_file_target(&FileTarget {
            path: remote_path.into(),
            line_start: None,
            line_end: None,
        });
        http_app.shell.attachments.lightbox = Some(LightboxState {
            item: item.clone(),
            pdf_page: 1,
            pdf_total_pages: None,
            zoom: ImageZoomState::default(),
        });
        assert_rooftop_playback(http_app, &item, "moov-at-tail-auth-stream");
        assert!(server.authorized.load(Ordering::SeqCst) > 0);
        assert_eq!(server.unauthorized.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn authenticated_stream_surfaces_http_errors_and_cancels_stale_probe_on_switch() {
        // 1. 401 Unauthorized from daemon surfaces localized MEDIA_AUTH_ERROR.
        let server_401 = MockMediaServer::start(
            b"\x00\x00\x00\x18ftypmp42".to_vec(),
            "Bearer different-token",
            "/v1/fs/media/",
        );
        let mut s = online_app(&server_401.base_url);
        let item_a = MediaItem::from_file_target(&FileTarget {
            path: "/remote/vapp/clip-a.mp4".into(),
            line_start: None,
            line_end: None,
        });
        toggle_play(&mut s, &item_a);
        assert!(s.shell.attachments.pending_player.is_some());
        assert!(matches!(
            video_state_for(&s, &item_a),
            VideoPlayerState::Loading { .. }
        ));

        let mut rt = rune::Runtime::new(
            s,
            crate::app::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while std::time::Instant::now() < deadline {
            rt.update(|s, tx| {
                poll(s, tx);
            });
            if rt.state.shell.attachments.failed_player.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(
            rt.state.shell.attachments.failed_player.as_ref(),
            Some(&(
                item_a.key.clone(),
                texts::MEDIA_AUTH_ERROR.get(mh_i18n::Lang::En).to_owned(),
            ))
        );

        // 2. Switching from Video A to Video B while Video A is probing cancels A cleanly.
        let mut s2 = online_app(&server_401.base_url);
        let item_b = MediaItem::from_file_target(&FileTarget {
            path: "/remote/vapp/clip-b.mp4".into(),
            line_start: None,
            line_end: None,
        });
        toggle_play(&mut s2, &item_a);
        let cancel_a = s2
            .shell
            .attachments
            .pending_player
            .as_ref()
            .unwrap()
            .cancel
            .clone();
        toggle_play(&mut s2, &item_b);
        assert!(
            cancel_a.is_cancelled(),
            "switching video must cancel previous pending stream probe"
        );
        assert_eq!(
            s2.shell
                .attachments
                .pending_player
                .as_ref()
                .map(|p| p.key.as_str()),
            Some(item_b.key.as_str())
        );

        // 3. Localized EN/ES error mapping covers 401/403/404/416/5xx/ContentChanged.
        assert_eq!(
            stream_error_message(mh_i18n::Lang::Es, &MediaStreamError::Unauthorized),
            texts::MEDIA_AUTH_ERROR.get(mh_i18n::Lang::Es)
        );
        assert_eq!(
            stream_error_message(mh_i18n::Lang::En, &MediaStreamError::ContentChanged),
            texts::MEDIA_CHANGED_ERROR.get(mh_i18n::Lang::En)
        );
        assert_eq!(
            stream_error_message(mh_i18n::Lang::Es, &MediaStreamError::RangeNotSatisfiable),
            texts::MEDIA_RANGE_ERROR.get(mh_i18n::Lang::Es)
        );
        assert_eq!(
            stream_error_message(mh_i18n::Lang::En, &MediaStreamError::ServerError(503)),
            texts::MEDIA_SERVER_ERROR.get(mh_i18n::Lang::En)
        );
    }

    #[test]
    fn audio_surface_renders_loading_and_failed_states() {
        let mut s = AppState::demo();
        let item = MediaItem::from_file_target(&FileTarget {
            path: "/remote/audio/note.m4a".into(),
            line_start: None,
            line_end: None,
        });
        let slug = item.key_slug();
        s.edit_offline(|state| {
            let sol = state
                .agents
                .agents
                .iter_mut()
                .find(|a| a.id == "bot-sol")
                .expect("bot-sol");
            sol.messages.push(mh_protocol::agents::AgentMessage {
                id: "m-audio-err".into(),
                sender: mh_protocol::agents::AgentMessageSender::Agent,
                text: "Voice: [note.m4a](file:///remote/audio/note.m4a)".into(),
                at: 401,
                attachments: Vec::new(),
                error: None,
                reply_to: None,
                scheduled_run: None,
                agent_completion: None,
            });
        });
        s.nav.bots_v2 = true;
        s.panel.bots.tab = crate::panel::bots::PanelTab::Bots;
        s.panel.bots.open_bot("bot-sol".into());
        s.shell
            .attachments
            .stage_demo_video_error(&item.key, texts::MEDIA_AUTH_ERROR.get(mh_i18n::Lang::En));

        let mut rt = rune::Runtime::new(
            s,
            crate::app::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let retry_key = format!("audio-retry-{slug}");
        let open_key = format!("audio-open-ext-{slug}");
        let keys: Vec<String> = rt.elements().into_iter().filter_map(|e| e.key).collect();
        assert!(keys.contains(&retry_key), "missing {retry_key}");
        assert!(keys.contains(&open_key), "missing {open_key}");
    }

    #[test]
    #[ignore = "streams real DEADLINE RUN MP4 clips read-only from MH_REAL_CLIPS_DIR"]
    fn real_deadline_run_clips_stream_and_decode_over_auth_http() {
        let dir = std::env::var("MH_REAL_CLIPS_DIR").unwrap_or_else(|_| {
            "/home/fernando/Documents/game-studio/deadline-run-media/vapp".to_owned()
        });
        let clips = [
            (
                "preview-bells-01-iphone.mp4",
                "/v1/fs/media/preview-bells-01-iphone.mp4?path=",
                65.0..=75.0,
            ),
            (
                "preview-atrium-01-iphone.mp4",
                "/v1/fs/media/preview-atrium-01-iphone.mp4?path=",
                64.0..=74.0,
            ),
        ];

        for (file_name, expected_prefix, expected_dur) in clips {
            let clip_path = Path::new(&dir).join(file_name);
            let mp4_bytes = std::fs::read(&clip_path)
                .unwrap_or_else(|err| panic!("failed to read {}: {err}", clip_path.display()));
            let server = MockMediaServer::start(mp4_bytes, "Bearer test-token", expected_prefix);
            let mut http_app = online_app(&server.base_url);
            let remote_path = format!("/remote/vapp/{file_name}");
            let item = MediaItem::from_file_target(&FileTarget {
                path: remote_path.clone(),
                line_start: None,
                line_end: None,
            });
            match resolve_playback_source(&http_app, &item).unwrap() {
                PlaybackSource::DaemonHttp { url, auth } => {
                    assert!(url.starts_with(&format!("{}{}", server.base_url, expected_prefix)));
                    assert_eq!(auth, "Bearer test-token");
                }
                other => panic!("{file_name}: expected DaemonHttp, got {other:?}"),
            }
            http_app.shell.attachments.lightbox = Some(LightboxState {
                item: item.clone(),
                pdf_page: 1,
                pdf_total_pages: None,
                zoom: ImageZoomState::default(),
            });

            toggle_play(&mut http_app, &item);
            assert!(
                http_app.shell.attachments.pending_player.is_some(),
                "{file_name}: expected non-blocking async stream probe"
            );

            let mut rt = rune::Runtime::new(
                http_app,
                crate::app::view,
                (1440.0, 900.0),
                rune::Env::new(true, 1.0),
            );
            let deadline = std::time::Instant::now() + Duration::from_secs(15);
            while std::time::Instant::now() < deadline {
                rt.update(|s, tx| {
                    poll(s, tx);
                });
                rt.frame(0.05);
                if let Some((key, err)) = &rt.state.shell.attachments.failed_player {
                    panic!("{file_name}: playback failed for {key}: {err}");
                }
                let ready = rt
                    .state
                    .shell
                    .attachments
                    .active_player
                    .as_ref()
                    .is_some_and(|active| {
                        matches!(active.player.state(), rune::PlayerState::Failed(_))
                            || (active.player.natural_size().is_some()
                                && active.player.duration().is_some()
                                && active.player.surface().latest().is_some())
                    });
                if ready {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }

            {
                let active = rt
                    .state
                    .shell
                    .attachments
                    .active_player
                    .as_ref()
                    .unwrap_or_else(|| panic!("{file_name}: active player never mounted"));
                assert!(
                    !matches!(active.player.state(), rune::PlayerState::Failed(_)),
                    "{file_name}: playback failed: {:?}",
                    active.player.state()
                );
                assert!(active.player.is_playing(), "{file_name}: expected playing");
                assert_eq!(active.player.natural_size(), Some((1280, 588)));
                let dur = active.player.duration().expect("duration");
                assert!(
                    expected_dur.contains(&dur),
                    "{file_name}: unexpected duration {dur}"
                );
                assert_eq!(active.player.has_sound(), Some(false));
                assert!(
                    active.player.surface().latest().is_some(),
                    "{file_name}: expected decoded video frame on surface"
                );
            }

            rt.update(|s, tx| {
                seek_media_fast(s, &item, 0.5);
                seek_media(s, &item, 0.25);
                poll(s, tx);
            });
            rt.frame(0.1);
            let active = rt
                .state
                .shell
                .attachments
                .active_player
                .as_ref()
                .expect("active player stays mounted after seek");
            assert!(!matches!(
                active.player.state(),
                rune::PlayerState::Failed(_)
            ));
            assert!(server.authorized.load(Ordering::SeqCst) > 0);
            assert_eq!(server.unauthorized.load(Ordering::SeqCst), 0);
            assert!(server.matched_path.load(Ordering::SeqCst) > 0);
        }
    }
}
