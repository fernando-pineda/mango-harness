use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use mh_protocol::chat::{Attachment, AttachmentKind};
use rune::{
    ClipboardContent, Color, Cursor, Cx, El, FileDialogFilesResult, FileDialogOptions, Icon, Image,
    ImageError, ImageId, Key, KeyEvent, SurfaceFit, Tx, col, el, icon, row, text,
};

use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{self, Button, ButtonKind, ButtonSize, CloseSize, icons, sans};

const MAX_UPLOAD_BYTES: u64 = 256 << 20;
const DENSITY: f32 = 2.0;
const SMALLEST_PX: f32 = 256.0;
const WHOLE: u32 = 0;
const TILE: f32 = 56.0;
const MAX_CHAT_IMAGE_W: f32 = 320.0;
const MAX_CHAT_IMAGE_H: f32 = 288.0;
const VIDEO_CARD_W: f32 = 248.0;
const VIDEO_CARD_H: f32 = 148.0;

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
}

pub struct AttachmentsState {
    next_id: u64,
    staged: HashMap<ComposerTarget, Vec<StagedAttachment>>,
    pub lightbox: Option<Attachment>,
    local_bytes: HashMap<String, Vec<u8>>,
    images: RefCell<HashMap<(String, u32), Held>>,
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

    #[cfg(test)]
    pub fn stage_demo_bytes(&mut self, path: &str, bytes: Vec<u8>) {
        self.stage_demo(path, bytes);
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
        }
    }
    let images_settled = s
        .shell
        .attachments
        .images
        .borrow()
        .values()
        .any(|held| !held.settled && held.image.is_ready());
    changed || images_settled
}

pub fn release_undrawn(s: &AppState) {
    s.shell
        .attachments
        .images
        .borrow_mut()
        .retain(|_, held| std::mem::take(&mut held.drawn));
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
        TileKind::Image | TileKind::File => None,
    };
    let top_icon = match badge {
        Some(svg) => icon(svg, 24.0).pin(Some(3.0), Some(4.0), None, None),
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
    let mut wrap = row().max_w(540.0).flex_wrap().items_end().gap(8.0);
    if align_end {
        wrap = wrap.justify_end();
    }
    for attachment in attachments {
        wrap = wrap.child(match attachment.kind {
            AttachmentKind::Image => chat_image(s, t, attachment),
            AttachmentKind::Video => chat_video(s, t, attachment),
            AttachmentKind::File => file_chip(t, attachment),
        });
    }
    wrap
}

fn chat_image(s: &AppState, t: &Tokens, attachment: &Attachment) -> El {
    let image = load(s, &attachment.path, MAX_CHAT_IMAGE_W.max(MAX_CHAT_IMAGE_H));
    if image.error().is_some() {
        return file_chip(t, attachment);
    }
    let (width, height) = match image.size() {
        Some([w, h]) if w > 0 && h > 0 => {
            let scale = (MAX_CHAT_IMAGE_W / w as f32)
                .min(MAX_CHAT_IMAGE_H / h as f32)
                .min(1.0);
            ((w as f32 * scale).max(72.0), (h as f32 * scale).max(56.0))
        }
        _ => (220.0, 150.0),
    };
    let clicked = attachment.clone();
    let frame = el()
        .key(format!("chat-img-{}", attachment.id))
        .role("button")
        .label(attachment.name.clone())
        .help(attachment.name.clone())
        .size(width, height)
        .radius(12.0)
        .clip_rounded(12.0)
        .border(1.0, t.board.separator_border)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, t.board.border_focus_ring)
        .on_press(move |s: &mut AppState| {
            s.shell.attachments.lightbox = Some(clicked.clone());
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

fn chat_video(s: &AppState, t: &Tokens, attachment: &Attachment) -> El {
    let b = t.board;
    let thumb_path = format!("{}/thumb", attachment.path);
    let thumb = load(s, &thumb_path, VIDEO_CARD_W);
    let clicked = attachment.clone();
    let meta = format!(
        "{} · {}",
        attachment.name,
        texts::format_size(attachment.size)
    );
    let mut card = el()
        .key(format!("chat-video-{}", attachment.id))
        .role("button")
        .label(meta.clone())
        .help(texts::OPEN_ATTACHMENT.get(t.lang))
        .size(VIDEO_CARD_W, VIDEO_CARD_H)
        .radius(12.0)
        .clip_rounded(12.0)
        .fill(b.background_tertiary_default)
        .border(1.0, b.separator_border)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, b.border_focus_ring)
        .on_press(move |s: &mut AppState, tx: &mut Tx| open_attachment(s, &clicked, tx));
    if thumb.is_ready() {
        card = card.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .pixels_fit(thumb.pixels(), SurfaceFit::Fill)
                .a11y_hidden(),
        );
    }
    card.child(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(Color::BLACK.alpha(0.28))
            .center()
            .child(
                el().size(40.0, 40.0)
                    .radius(20.0)
                    .fill(Color::BLACK.alpha(0.62))
                    .center()
                    .child(icon(&icons::PLAY_FILL, 18.0).color(Color::WHITE)),
            )
            .a11y_hidden(),
    )
    .child(
        row()
            .pin(Some(8.0), None, Some(8.0), Some(8.0))
            .px(8.0)
            .py(4.0)
            .radius(8.0)
            .fill(Color::BLACK.alpha(0.58))
            .center_y()
            .gap(6.0)
            .child(
                text(attachment.name.clone())
                    .font(sans(11.0, 500.0, 15.0, 0.0))
                    .color(Color::WHITE)
                    .truncate()
                    .shrink(),
            )
            .child(
                text(texts::format_size(attachment.size))
                    .font(sans(10.5, 400.0, 14.0, 0.0))
                    .color(Color::WHITE.alpha(0.8)),
            )
            .a11y_hidden(),
    )
}

fn file_chip(t: &Tokens, attachment: &Attachment) -> El {
    let b = t.board;
    let clicked = attachment.clone();
    let label = if attachment.size > 0 {
        format!(
            "{} ({})",
            attachment.name,
            texts::format_size(attachment.size)
        )
    } else {
        attachment.name.clone()
    };
    row()
        .key(format!("chat-file-{}", attachment.id))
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
        .child(
            icon(&icons::NAV_RULES, 14.0)
                .color(b.text_secondary)
                .a11y_hidden(),
        )
        .child(
            text(attachment.name.clone())
                .font(ui::caption_1_medium())
                .color(b.text_primary)
                .truncate()
                .shrink()
                .a11y_hidden(),
        )
        .children((attachment.size > 0).then(|| {
            text(texts::format_size(attachment.size))
                .font(ui::caption_1_regular())
                .color(b.text_tertiary)
                .a11y_hidden()
        }))
        .on_press(move |s: &mut AppState, tx: &mut Tx| open_attachment(s, &clicked, tx))
}

pub fn lightbox(s: &AppState, cx: &mut Cx<AppState>, t: &Tokens) -> Option<El> {
    const VIEWPORT_MARGIN: f32 = 32.0;
    const MODAL_PAD: f32 = 16.0;
    const MODAL_GAP: f32 = 12.0;
    const HEADER_H: f32 = 32.0;
    const MAX_IMAGE_W: f32 = 1120.0;
    const MAX_IMAGE_H: f32 = 760.0;
    const MIN_MODAL_W: f32 = 320.0;

    let attachment = s.shell.attachments.lightbox.as_ref()?;
    let b = t.board;
    let image = hold(s, &attachment.path, WHOLE);
    let (win_w, win_h) = cx.window_size();
    let max_modal_w = (win_w - VIEWPORT_MARGIN * 2.0).max(240.0);
    let max_modal_h = (win_h - VIEWPORT_MARGIN * 2.0).max(200.0);
    let chrome_w = MODAL_PAD * 2.0 + 2.0;
    let chrome_h = MODAL_PAD * 2.0 + HEADER_H + MODAL_GAP + 2.0;
    let max_img_w = (max_modal_w - chrome_w).clamp(160.0, MAX_IMAGE_W);
    let max_img_h = (max_modal_h - chrome_h).clamp(120.0, MAX_IMAGE_H);
    let (img_w, img_h) = match image.size() {
        Some([w, h]) if w > 0 && h > 0 => {
            let (w, h) = (w as f32, h as f32);
            let scale = (max_img_w / w).min(max_img_h / h).min(1.0);
            ((w * scale).round().max(1.0), (h * scale).round().max(1.0))
        }
        _ => (max_img_w.min(640.0), max_img_h.min(420.0)),
    };
    let modal_w = (img_w + chrome_w)
        .max(MIN_MODAL_W.min(max_modal_w))
        .min(max_modal_w);
    let opened = attachment.clone();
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
                .child(
                    text(attachment.name.clone())
                        .font(ui::body_medium())
                        .color(b.text_primary)
                        .truncate()
                        .shrink(),
                )
                .child(
                    text(texts::format_size(attachment.size))
                        .font(ui::caption_1_regular())
                        .color(b.text_tertiary),
                ),
        )
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(
                    Button::new("lightbox-open", texts::OPEN_ATTACHMENT.get(t.lang))
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Small)
                        .leading_icon(&icons::EXTERNAL)
                        .build(t)
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            open_attachment(s, &opened, tx);
                        }),
                )
                .child(
                    ui::close_button(t, "lightbox-close", texts::CLOSE.get(t.lang), CloseSize::Sm)
                        .on_press(|s: &mut AppState| s.shell.attachments.lightbox = None),
                ),
        );
    let preview = if !image.is_ready() {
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
    let modal = ui::shadowed(col(), &b.shadow_xs)
        .key("attachment-lightbox")
        .role("dialog")
        .label(attachment.name.clone())
        .w(modal_w)
        .max_w(max_modal_w)
        .max_h(max_modal_h)
        .padding(MODAL_PAD)
        .gap(MODAL_GAP)
        .radius(16.0)
        .fill(b.background_primary_default)
        .border(1.0, b.separator_border)
        .modal(true, |s: &mut AppState| {
            s.shell.attachments.lightbox = None;
        })
        .on_escape(|s: &mut AppState, _| s.shell.attachments.lightbox = None)
        .focusable(true)
        .on_key(|s: &mut AppState, event: &KeyEvent, _| {
            if event.key == Key::Escape {
                s.shell.attachments.lightbox = None;
                return true;
            }
            false
        })
        .child(header)
        .child(el().w_full().center().child(preview));
    Some(
        el().key("lightbox-layer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .paint_order(1)
            .child(
                ui::modal_backdrop("lightbox-scrim")
                    .on_press(|s: &mut AppState| s.shell.attachments.lightbox = None),
            )
            .child(modal),
    )
}

fn open_attachment(s: &mut AppState, attachment: &Attachment, tx: &mut Tx) {
    let dest = cache_path(attachment);
    if dest.is_file() {
        if let Err(error) = tx.open_path(dest) {
            s.notify_error(texts::failed(s.lang(), &error.to_string()), tx);
        }
        return;
    }
    if let Some(bytes) = s.shell.attachments.local_bytes.get(&attachment.path) {
        if let Err(error) = write_cached(&dest, bytes) {
            s.notify_error(texts::failed(s.lang(), &error.to_string()), tx);
        } else if let Err(error) = tx.open_path(dest) {
            s.notify_error(texts::failed(s.lang(), &error.to_string()), tx);
        }
        return;
    }
    let fetcher = s.client.fetcher(&attachment.path);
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

fn cache_path(attachment: &Attachment) -> PathBuf {
    let safe_id: String = attachment
        .id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    let file_name = if safe_id.is_empty() {
        "attachment".to_owned()
    } else {
        safe_id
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
    let held = images
        .entry((path.to_string(), pixels))
        .or_insert_with(|| Held {
            image: open_image(s, path, pixels),
            drawn: true,
            settled: false,
        });
    held.drawn = true;
    held.settled = held.image.is_ready();
    held.image.clone()
}

fn open_image(s: &AppState, path: &str, pixels: u32) -> Image {
    if let Some(bytes) = s.shell.attachments.local_bytes.get(path) {
        let image = s.images.load(bytes.clone());
        image.wait().ok();
        return image;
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
        ".zip" => "application/zip",
        _ => "application/octet-stream",
    }
}
