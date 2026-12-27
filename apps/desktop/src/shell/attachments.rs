use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use mh_client::{FsMediaInfo, fs_media_path, fs_preview_path};
use mh_protocol::chat::{Attachment, AttachmentKind};
use rune::{
    ClipboardContent, Color, Cursor, Cx, El, FileDialogFilesResult, FileDialogOptions, Icon, Image,
    ImageError, ImageId, Key, KeyEvent, MediaSource as RuneMediaSource, MediaStream, Player,
    PointerButton, SurfaceFit, Tx, col, el, icon, row, text,
};

use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::file_link::{
    FileTarget, InlineFileMedia, InlineMediaSource, MediaKind, contains_inline_media_candidate,
    extract_file_media,
};
use crate::ui::{self, Button, ButtonKind, ButtonSize, CloseSize, icons, mono, sans};

const MAX_UPLOAD_BYTES: u64 = 256 << 20;
const DENSITY: f32 = 2.0;
const SMALLEST_PX: f32 = 256.0;
const WHOLE: u32 = 0;
const TILE: f32 = 56.0;
const MAX_CHAT_IMAGE_W: f32 = 360.0;
const MAX_CHAT_IMAGE_H: f32 = 300.0;
const VIDEO_CARD_W: f32 = 320.0;
const VIDEO_CARD_H: f32 = 188.0;
const AUDIO_CARD_W: f32 = 320.0;
const PDF_CARD_W: f32 = 248.0;
const PDF_PREVIEW_H: f32 = 176.0;
const PLAYER_POLL_DURATION: Duration = Duration::from_millis(250);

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightboxState {
    pub item: MediaItem,
    pub pdf_page: usize,
    pub pdf_total_pages: Option<usize>,
}

struct ActivePlayer {
    key: String,
    kind: MediaKind,
    player: Player,
    tick_bucket: u64,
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
}

pub struct AttachmentsState {
    next_id: u64,
    staged: HashMap<ComposerTarget, Vec<StagedAttachment>>,
    pub lightbox: Option<LightboxState>,
    local_bytes: HashMap<String, Vec<u8>>,
    images: RefCell<HashMap<(String, u32), Held>>,
    path_buckets: RefCell<HashMap<String, Vec<u32>>>,
    media_info: HashMap<String, FsMediaInfo>,
    active_player: Option<ActivePlayer>,
    media_rev: u64,
    done_tx: Sender<WorkDone>,
    done_rx: Receiver<WorkDone>,
}

impl Default for AttachmentsState {
    fn default() -> Self {
        let (done_tx, done_rx) = channel();
        Self {
            next_id: 1,
            staged: HashMap::new(),
            lightbox: None,
            local_bytes: HashMap::new(),
            images: RefCell::new(HashMap::new()),
            path_buckets: RefCell::new(HashMap::new()),
            media_info: HashMap::new(),
            active_player: None,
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

    pub fn open_lightbox_demo(&mut self, item: MediaItem, pdf_total_pages: Option<usize>) {
        self.lightbox = Some(LightboxState {
            item,
            pdf_page: 1,
            pdf_total_pages,
        });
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
    let active = s.shell.attachments.active_player.as_ref();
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
        {
            true.hash(h);
            ap.player.is_playing().hash(h);
            ap.player.muted().hash(h);
            ap.tick_bucket.hash(h);
            ap.player.duration().map(|d| d.to_bits()).hash(h);
            ap.player.natural_size().hash(h);
        } else {
            false.hash(h);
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
    });
    if item.kind == Some(MediaKind::Video) || item.kind == Some(MediaKind::Audio) {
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
    if let Some(lb) = s.shell.attachments.lightbox.take()
        && let Some(active) = &s.shell.attachments.active_player
        && active.key == lb.item.key
    {
        active.player.pause();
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
    if let Some(active) = &mut s.shell.attachments.active_player
        && active.player.is_playing()
    {
        let bucket = (active.player.time().max(0.0) * 4.0) as u64;
        if bucket != active.tick_bucket {
            active.tick_bucket = bucket;
            s.shell.attachments.media_rev += 1;
            changed = true;
        }
        tx.wake_after(PLAYER_POLL_DURATION);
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
    let items: Vec<MediaItem> = attachments.iter().map(MediaItem::from_attachment).collect();
    render_media_strip(s, t, &items, 540.0, align_end)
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

fn inline_video(s: &AppState, t: &Tokens, item: &MediaItem, max_w: f32) -> El {
    let b = t.board;
    let card_w = VIDEO_CARD_W.min(max_w.max(180.0));
    let key = match &item.source {
        MediaSource::Attachment { id, .. } => format!("chat-video-{id}"),
        MediaSource::LocalFile { .. } | MediaSource::RemoteUrl { .. } => {
            format!("chat-file-video-{}", item.key_slug())
        }
    };
    let active_player = s
        .shell
        .attachments
        .active_player
        .as_ref()
        .filter(|ap| ap.key == item.key && ap.kind == MediaKind::Video);

    if let Some(active) = active_player {
        let video_h = match active.player.natural_size() {
            Some((nw, nh)) if nw > 0 && nh > 0 => {
                (card_w * nh as f32 / nw as f32).clamp(120.0, 240.0).round()
            }
            _ => VIDEO_CARD_H,
        };
        let expand_item = item.clone();
        return col()
            .key(key)
            .w(card_w)
            .radius(12.0)
            .clip_rounded(12.0)
            .fill(Color::BLACK)
            .border(1.0, b.separator_border)
            .child(
                el().size(card_w, video_h)
                    .fill(Color::BLACK)
                    .video(&active.player, SurfaceFit::Fit)
                    .a11y_hidden(),
            )
            .child(player_controls_bar(
                t,
                &active.player,
                item,
                Some(expand_item),
                true,
            ));
    }

    let thumb_path = item.preview_fetch_path(1);
    let thumb = load(s, &thumb_path, card_w);
    let play_item = item.clone();
    let expand_item = item.clone();
    let meta = match item.size {
        Some(size) => format!("{} · {}", item.name, texts::format_size(size)),
        None => item.name.clone(),
    };
    let mut poster = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .role("button")
        .label(meta)
        .help(texts::PLAY_MEDIA.get(t.lang))
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, b.border_focus_ring)
        .on_press(move |s: &mut AppState| toggle_play(s, &play_item));
    if thumb.is_ready() {
        poster = poster.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .pixels_fit(thumb.pixels(), SurfaceFit::Fill)
                .a11y_hidden(),
        );
    }
    poster = poster.child(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(Color::BLACK.alpha(0.28))
            .center()
            .child(
                el().size(42.0, 42.0)
                    .radius(21.0)
                    .fill(Color::BLACK.alpha(0.64))
                    .center()
                    .child(icon(&icons::PLAY_FILL, 18.0).color(Color::WHITE)),
            )
            .a11y_hidden(),
    );
    el().key(key)
        .size(card_w, VIDEO_CARD_H)
        .radius(12.0)
        .clip_rounded(12.0)
        .fill(b.background_tertiary_default)
        .border(1.0, b.separator_border)
        .child(poster)
        .child(
            row()
                .pin(Some(8.0), None, Some(8.0), Some(8.0))
                .px(8.0)
                .py(5.0)
                .radius(8.0)
                .fill(Color::BLACK.alpha(0.62))
                .center_y()
                .justify_between()
                .gap(6.0)
                .child(
                    row()
                        .min_w(0.0)
                        .shrink()
                        .center_y()
                        .gap(6.0)
                        .child(
                            text(texts::VIDEO_BADGE.get(t.lang))
                                .font(mono(9.5, 600.0, 12.0, 0.04))
                                .color(Color::WHITE.alpha(0.9))
                                .px(4.0)
                                .py(1.0)
                                .radius(4.0)
                                .fill(Color::WHITE.alpha(0.16)),
                        )
                        .child(
                            text(item.name.clone())
                                .font(sans(11.0, 500.0, 15.0, 0.0))
                                .color(Color::WHITE)
                                .truncate()
                                .shrink(),
                        ),
                )
                .child(
                    row()
                        .center_y()
                        .gap(6.0)
                        .children(item.size.map(|size| {
                            text(texts::format_size(size))
                                .font(sans(10.5, 400.0, 14.0, 0.0))
                                .color(Color::WHITE.alpha(0.8))
                        }))
                        .child(
                            el().role("button")
                                .label(texts::EXPAND_MEDIA.get(t.lang))
                                .help(texts::EXPAND_MEDIA.get(t.lang))
                                .size(22.0, 22.0)
                                .radius(6.0)
                                .center()
                                .hover_fill(Color::WHITE.alpha(0.16))
                                .cursor(Cursor::Pointer)
                                .focusable(true)
                                .focus_ring(2.0, 0.0, b.border_focus_ring)
                                .child(icon(&icons::EXPAND, 12.0).color(Color::WHITE).a11y_hidden())
                                .on_press(move |s: &mut AppState| {
                                    open_lightbox(s, expand_item.clone());
                                }),
                        ),
                ),
        )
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
    let playing = active.is_some_and(|ap| ap.player.is_playing());
    let (elapsed, duration) = active
        .map(|ap| (ap.player.time(), ap.player.duration()))
        .unwrap_or((0.0, None));
    let fraction = duration
        .filter(|&d| d > 0.0)
        .map_or(0.0, |d| (elapsed / d).clamp(0.0, 1.0) as f32);
    let time_label = match duration {
        Some(d) if d > 0.0 => format!("{} / {}", format_duration(elapsed), format_duration(d)),
        _ => item
            .size
            .map(texts::format_size)
            .unwrap_or_else(|| texts::AUDIO_BADGE.get(t.lang).to_owned()),
    };

    let play_item = item.clone();
    let seek_item = item.clone();
    let open_item = item.clone();
    let play_btn = el()
        .key(format!("audio-toggle-{}", item.key_slug()))
        .role("button")
        .label(if playing {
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
        .child(
            icon(
                if playing {
                    &icons::PAUSE_FILL
                } else {
                    &icons::PLAY_FILL
                },
                15.0,
            )
            .color(b.text_white)
            .a11y_hidden(),
        )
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

fn player_controls_bar(
    t: &Tokens,
    player: &Player,
    item: &MediaItem,
    expand_item: Option<MediaItem>,
    dark_surface: bool,
) -> El {
    let b = t.board;
    let playing = player.is_playing();
    let muted = player.muted();
    let elapsed = player.time().max(0.0);
    let duration = player.duration();
    let fraction = duration
        .filter(|&d| d > 0.0)
        .map_or(0.0, |d| (elapsed / d).clamp(0.0, 1.0) as f32);
    let time_text = match duration {
        Some(d) if d > 0.0 => format!("{} / {}", format_duration(elapsed), format_duration(d)),
        _ => format_duration(elapsed),
    };
    let fg = if dark_surface {
        Color::WHITE
    } else {
        b.text_primary
    };
    let fg_muted = if dark_surface {
        Color::WHITE.alpha(0.75)
    } else {
        b.text_tertiary
    };
    let track_bg = if dark_surface {
        Color::WHITE.alpha(0.24)
    } else {
        b.background_tertiary_default
    };

    let toggle_item = item.clone();
    let mute_item = item.clone();
    let seek_item = item.clone();

    let bar = row()
        .w_full()
        .px(10.0)
        .py(7.0)
        .center_y()
        .gap(8.0)
        .fill(if dark_surface {
            Color::BLACK.alpha(0.78)
        } else {
            b.background_secondary_default
        })
        .child(
            el().role("button")
                .label(if playing {
                    texts::PAUSE_MEDIA.get(t.lang)
                } else {
                    texts::PLAY_MEDIA.get(t.lang)
                })
                .size(26.0, 26.0)
                .radius(6.0)
                .center()
                .cursor(Cursor::Pointer)
                .hover_fill(fg.alpha(0.14))
                .child(
                    icon(
                        if playing {
                            &icons::PAUSE_FILL
                        } else {
                            &icons::PLAY_FILL
                        },
                        14.0,
                    )
                    .color(fg)
                    .a11y_hidden(),
                )
                .on_press(move |s: &mut AppState| toggle_play(s, &toggle_item)),
        )
        .child(
            el().grow(1.0)
                .min_w(48.0)
                .h(16.0)
                .center_y()
                .cursor(Cursor::Pointer)
                .child(
                    el().w_full()
                        .h(4.0)
                        .radius(2.0)
                        .fill(track_bg)
                        .child(el().w_frac(fraction).h(4.0).radius(2.0).fill(b.accent_500)),
                )
                .on_any_press(move |s: &mut AppState, button, p, _| {
                    if button == PointerButton::Primary {
                        let frac = (p.x / p.w.max(1.0)).clamp(0.0, 1.0) as f64;
                        seek_media(s, &seek_item, frac);
                    }
                }),
        )
        .child(
            text(time_text)
                .font(mono(10.0, 400.0, 14.0, -0.02))
                .color(fg_muted),
        )
        .child(
            el().role("button")
                .label(if muted {
                    texts::UNMUTE_MEDIA.get(t.lang)
                } else {
                    texts::MUTE_MEDIA.get(t.lang)
                })
                .size(24.0, 24.0)
                .radius(6.0)
                .center()
                .cursor(Cursor::Pointer)
                .hover_fill(fg.alpha(0.14))
                .child(
                    icon(
                        if muted {
                            &icons::VOLUME_MUTE
                        } else {
                            &icons::VOLUME_UP
                        },
                        14.0,
                    )
                    .color(fg)
                    .a11y_hidden(),
                )
                .on_press(move |s: &mut AppState| toggle_mute(s, &mute_item)),
        );
    match expand_item {
        Some(target) => bar.child(
            el().role("button")
                .label(texts::EXPAND_MEDIA.get(t.lang))
                .size(24.0, 24.0)
                .radius(6.0)
                .center()
                .cursor(Cursor::Pointer)
                .hover_fill(fg.alpha(0.14))
                .child(icon(&icons::EXPAND, 13.0).color(fg).a11y_hidden())
                .on_press(move |s: &mut AppState| open_lightbox(s, target.clone())),
        ),
        None => bar,
    }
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
            let active = s
                .shell
                .attachments
                .active_player
                .as_ref()
                .filter(|ap| ap.key == item.key && ap.kind == MediaKind::Video);
            let (vw, vh) = match active.and_then(|ap| ap.player.natural_size()) {
                Some((w, h)) if w > 0 && h > 0 => {
                    let (w, h) = (w as f32, h as f32);
                    let scale = (max_body_w / w).min((max_body_h - 44.0) / h).min(1.0);
                    (
                        (w * scale).round().max(240.0),
                        (h * scale).round().max(160.0),
                    )
                }
                _ => (max_body_w.min(820.0), (max_body_h - 44.0).min(460.0)),
            };
            let surface = if let Some(ap) = active {
                col()
                    .key("lightbox-preview")
                    .w(vw)
                    .radius(12.0)
                    .clip_rounded(12.0)
                    .fill(Color::BLACK)
                    .child(
                        el().size(vw, vh)
                            .fill(Color::BLACK)
                            .video(&ap.player, SurfaceFit::Fit)
                            .a11y_hidden(),
                    )
                    .child(player_controls_bar(t, &ap.player, item, None, true))
            } else {
                let thumb = hold(s, &item.preview_fetch_path(1), WHOLE);
                let play_item = item.clone();
                let mut box_el = el()
                    .key("lightbox-preview")
                    .size(vw, vh)
                    .radius(12.0)
                    .clip_rounded(12.0)
                    .fill(Color::BLACK)
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut AppState| toggle_play(s, &play_item));
                if thumb.is_ready() {
                    box_el = box_el.child(
                        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .pixels_fit(thumb.pixels(), SurfaceFit::Fit)
                            .a11y_hidden(),
                    );
                }
                box_el.child(
                    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .center()
                        .child(
                            el().size(56.0, 56.0)
                                .radius(28.0)
                                .fill(Color::BLACK.alpha(0.65))
                                .center()
                                .child(icon(&icons::PLAY_FILL, 24.0).color(Color::WHITE)),
                        ),
                )
            };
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
            let (img_w, img_h) = match image.size() {
                Some([w, h]) if w > 0 && h > 0 => {
                    let (w, h) = (w as f32, h as f32);
                    let scale = (max_body_w / w).min(max_body_h / h).min(1.0);
                    ((w * scale).round().max(1.0), (h * scale).round().max(1.0))
                }
                _ => (max_body_w.min(640.0), max_body_h.min(420.0)),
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
                el().key("lightbox-preview")
                    .size(img_w, img_h)
                    .radius(12.0)
                    .clip_rounded(12.0)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit)
                    .a11y_hidden()
            };
            (preview, img_w)
        }
    };

    let modal_w = (content_w + chrome_w)
        .max(MIN_MODAL_W.min(max_modal_w))
        .min(max_modal_w);
    let opened = item.clone();
    let copy_path_val = item.local_file_path().map(str::to_owned);
    let copy_url_val = item.remote_url().map(str::to_owned);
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
        .on_key(|s: &mut AppState, event: &KeyEvent, _| match event.key {
            Key::Escape => {
                close_lightbox(s);
                true
            }
            Key::Left
                if s.shell
                    .attachments
                    .lightbox
                    .as_ref()
                    .is_some_and(|l| l.item.kind == Some(MediaKind::Pdf)) =>
            {
                step_pdf_page(s, -1);
                true
            }
            Key::Right
                if s.shell
                    .attachments
                    .lightbox
                    .as_ref()
                    .is_some_and(|l| l.item.kind == Some(MediaKind::Pdf)) =>
            {
                step_pdf_page(s, 1);
                true
            }
            _ => false,
        })
        .child(header)
        .child(el().w_full().center().child(body))
        .children(pdf_footer);
    Some(
        el().key("lightbox-layer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .paint_order(1)
            .child(ui::modal_backdrop("lightbox-scrim").on_press(close_lightbox))
            .child(modal),
    )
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
}

fn build_player(s: &AppState, item: &MediaItem, kind: MediaKind) -> Option<Player> {
    let is_video = kind == MediaKind::Video;
    let player = if let Some((url, auth)) = s.client.media_request(&item.media_fetch_path()) {
        let req = Player::request(url).header("authorization", auth);
        if is_video { req.video() } else { req.audio() }
    } else if let Some(bytes) = s
        .shell
        .attachments
        .local_bytes
        .get(&item.media_fetch_path())
        .or_else(|| {
            item.local_file_path()
                .and_then(|p| s.shell.attachments.local_bytes.get(p))
        })
    {
        let ext = item.safe_extension().unwrap_or_default();
        let stream = MediaStream::from_bytes(Arc::from(bytes.as_slice()), item.mime.clone(), ext);
        if is_video {
            Player::stream(stream)
        } else {
            Player::audio_stream(stream)
        }
    } else {
        let path = item.local_file_path()?;
        let p = canonical_offline_allowed(s, path)?;
        if is_video {
            Player::file(p)
        } else {
            Player::audio(RuneMediaSource::File(p))
        }
    };
    if let Some(waker) = s.waker_clone() {
        player.set_waker(waker);
    }
    if is_video {
        player.set_muted(false);
    }
    Some(player)
}

fn ensure_player_active(s: &mut AppState, item: &MediaItem, autoplay: bool) {
    let Some(kind @ (MediaKind::Video | MediaKind::Audio)) = item.kind else {
        return;
    };
    if let Some(active) = &s.shell.attachments.active_player
        && active.key == item.key
    {
        if autoplay {
            active.player.play();
        }
        return;
    }
    if let Some(prev) = s.shell.attachments.active_player.take() {
        prev.player.pause();
    }
    if let Some(player) = build_player(s, item, kind) {
        if autoplay {
            player.play();
        }
        s.shell.attachments.active_player = Some(ActivePlayer {
            key: item.key.clone(),
            kind,
            player,
            tick_bucket: 0,
        });
        s.shell.attachments.media_rev += 1;
    }
}

fn toggle_play(s: &mut AppState, item: &MediaItem) {
    if let Some(active) = &s.shell.attachments.active_player
        && active.key == item.key
    {
        if active.player.is_playing() {
            active.player.pause();
        } else {
            active.player.play();
        }
        s.shell.attachments.media_rev += 1;
        return;
    }
    ensure_player_active(s, item, true);
}

fn toggle_mute(s: &mut AppState, item: &MediaItem) {
    if let Some(active) = &s.shell.attachments.active_player
        && active.key == item.key
    {
        active.player.set_muted(!active.player.muted());
        s.shell.attachments.media_rev += 1;
    }
}

fn seek_media(s: &mut AppState, item: &MediaItem, fraction: f64) {
    ensure_player_active(s, item, false);
    if let Some(active) = &mut s.shell.attachments.active_player
        && active.key == item.key
        && let Some(duration) = active.player.duration()
        && duration > 0.0
    {
        let target = (duration * fraction).max(0.0);
        active.player.seek(target);
        active.tick_bucket = (target * 4.0) as u64;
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
    if s.client.endpoint().is_none()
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
    if let Some(bytes) = s
        .shell
        .attachments
        .local_bytes
        .get(&fetch_path)
        .or_else(|| {
            item.local_file_path()
                .and_then(|p| s.shell.attachments.local_bytes.get(p))
        })
    {
        if let Err(error) = write_cached(&dest, bytes) {
            s.notify_error(texts::failed(s.lang(), &error.to_string()), tx);
        } else if let Err(error) = tx.open_path(dest) {
            s.notify_error(texts::failed(s.lang(), &error.to_string()), tx);
        }
        return;
    }
    let fetcher = s.client.fetcher(&fetch_path);
    let done_tx = s.shell.attachments.done_tx.clone();
    let waker = s.waker_clone();
    thread::spawn(move || {
        let result = fetcher(MAX_UPLOAD_BYTES as usize)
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
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(dest, bytes)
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
    if let Some(query) = path
        .strip_prefix("/v1/fs/media?")
        .or_else(|| path.strip_prefix("/v1/fs/preview?"))
    {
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
