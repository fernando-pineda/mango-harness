use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use mh_client::{FsReadError, FsReadFile};
use rune::{Color, Cx, El, GrowthSpec, Span, Tx, col, el, icon, row, text};

use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::file_link::FileTarget;
use crate::ui::syntax::{self, Language};
use crate::ui::{
    self, Button, ButtonKind, ButtonSize, ChipColor, CloseSize, body_2_regular, body_medium,
    caption_1_medium, caption_1_regular, icons, mono,
};

pub const MODAL_KEY: &str = "file-viewer-modal";
pub const SCROLL_KEY: &str = "file-viewer-scroll";
const LINE_H: f32 = 20.0;
const LOCAL_MAX_READ_BYTES: usize = 512 * 1024;
const BINARY_SAMPLE_BYTES: usize = 8192;

pub struct PreparedFile {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub shown_bytes: u64,
    pub truncated: bool,
    pub binary: bool,
    pub language: Language,
    pub lines: Vec<String>,
    tokens: Vec<Vec<syntax::Token>>,
    spans_dark: RefCell<Vec<Option<Rc<[Span]>>>>,
    spans_light: RefCell<Vec<Option<Rc<[Span]>>>>,
}

impl PreparedFile {
    fn from_read(file: FsReadFile) -> Self {
        let language = Language::from_path(&file.path);
        let lines: Vec<String> = if file.binary || file.content.is_empty() {
            Vec::new()
        } else {
            file.content.lines().map(str::to_owned).collect()
        };
        let count = lines.len();
        let tokens = syntax::tokenize_lines(language, &lines);
        Self {
            path: file.path,
            name: file.name,
            size: file.size,
            shown_bytes: file.shown_bytes,
            truncated: file.truncated,
            binary: file.binary,
            language,
            lines,
            tokens,
            spans_dark: RefCell::new(vec![None; count]),
            spans_light: RefCell::new(vec![None; count]),
        }
    }

    fn line_spans(&self, index: usize, dark: bool) -> Option<Rc<[Span]>> {
        let toks = self.tokens.get(index)?;
        if toks.is_empty() {
            return None;
        }
        let cell = if dark {
            &self.spans_dark
        } else {
            &self.spans_light
        };
        if let Some(Some(cached)) = cell.borrow().get(index) {
            return Some(cached.clone());
        }
        let built: Rc<[Span]> = syntax::tokens_to_spans(toks, dark).into();
        if let Some(slot) = cell.borrow_mut().get_mut(index) {
            *slot = Some(built.clone());
        }
        Some(built)
    }
}

pub enum FileStatus {
    Idle,
    Loading,
    Loaded(PreparedFile),
    Failed(FsReadError),
}

pub struct FileViewerState {
    pub open: bool,
    request_id: u64,
    doc_version: u64,
    pub target: Option<FileTarget>,
    pub status: FileStatus,
    pending_scroll: Option<usize>,
    demo_files: HashMap<String, Result<FsReadFile, FsReadError>>,
    done_tx: Sender<(u64, Result<FsReadFile, FsReadError>)>,
    done_rx: Receiver<(u64, Result<FsReadFile, FsReadError>)>,
}

impl Default for FileViewerState {
    fn default() -> Self {
        let (done_tx, done_rx) = channel();
        Self {
            open: false,
            request_id: 0,
            doc_version: 0,
            target: None,
            status: FileStatus::Idle,
            pending_scroll: None,
            demo_files: HashMap::new(),
            done_tx,
            done_rx,
        }
    }
}

impl FileViewerState {
    pub fn stage_demo(&mut self, file: FsReadFile) {
        self.demo_files.insert(file.path.clone(), Ok(file));
    }

    pub fn stage_demo_error(&mut self, path: impl Into<String>, error: FsReadError) {
        self.demo_files.insert(path.into(), Err(error));
    }

    pub fn open_demo(&mut self, target: FileTarget, result: Result<FsReadFile, FsReadError>) {
        self.open = true;
        self.request_id += 1;
        self.target = Some(target);
        self.apply_result(result);
    }

    fn apply_result(&mut self, result: Result<FsReadFile, FsReadError>) {
        self.doc_version += 1;
        match result {
            Ok(file) => {
                let prepared = PreparedFile::from_read(file);
                self.pending_scroll = self
                    .target
                    .as_ref()
                    .and_then(|target| scroll_target_line(target, prepared.lines.len()));
                self.status = FileStatus::Loaded(prepared);
            }
            Err(error) => {
                self.pending_scroll = None;
                self.status = FileStatus::Failed(error);
            }
        }
    }
}

fn scroll_target_line(target: &FileTarget, line_count: usize) -> Option<usize> {
    let start = target.line_start?;
    if line_count == 0 {
        return None;
    }
    let clamped_start = start.clamp(1, line_count);
    let clamped_end = target
        .line_end
        .map(|e| e.clamp(clamped_start, line_count))
        .unwrap_or(clamped_start);
    let center = if clamped_end.saturating_sub(clamped_start) <= 28 {
        clamped_start + (clamped_end - clamped_start) / 2
    } else {
        clamped_start
    };
    Some(center)
}

fn line_key(line_no: usize) -> String {
    format!("fv-l-{line_no}")
}

fn flush_scroll(s: &mut AppState, tx: &mut Tx) {
    if !matches!(s.shell.file_viewer.status, FileStatus::Loaded(_)) {
        return;
    }
    if let Some(line_no) = s.shell.file_viewer.pending_scroll.take() {
        tx.scroll_center_in_instant(SCROLL_KEY, line_key(line_no));
    }
}

pub fn close(s: &mut AppState) {
    s.shell.file_viewer.open = false;
    s.shell.file_viewer.pending_scroll = None;
    s.shell.file_viewer.request_id += 1;
}

pub fn open(s: &mut AppState, target: FileTarget, tx: &mut Tx) {
    s.shell.file_viewer.open = true;
    s.shell.file_viewer.request_id += 1;
    let req_id = s.shell.file_viewer.request_id;
    let path = target.path.clone();
    s.shell.file_viewer.target = Some(target);

    if s.client.endpoint().is_none() {
        let result = if let Some(staged) = s.shell.file_viewer.demo_files.get(&path) {
            staged.clone()
        } else {
            let roots = local_allowed_roots(s);
            read_local_file(&path, &roots)
        };
        s.shell.file_viewer.apply_result(result);
        flush_scroll(s, tx);
        return;
    }

    s.shell.file_viewer.status = FileStatus::Loading;
    s.shell.file_viewer.pending_scroll = None;
    let reader = s.client.file_reader(&path);
    let done_tx = s.shell.file_viewer.done_tx.clone();
    let waker = s.waker_clone();
    thread::spawn(move || {
        let result = reader();
        let _ = done_tx.send((req_id, result));
        if let Some(wake) = waker {
            wake();
        }
    });
}

pub fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Ok((req_id, result)) = s.shell.file_viewer.done_rx.try_recv() {
        if s.shell.file_viewer.open && req_id == s.shell.file_viewer.request_id {
            s.shell.file_viewer.apply_result(result);
            flush_scroll(s, tx);
            changed = true;
        }
    }
    changed
}

fn local_allowed_roots(s: &AppState) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let home = std::env::home_dir();
    if let Some(h) = &home
        && let Ok(canon) = std::fs::canonicalize(h)
    {
        roots.push(canon);
    }
    for project in &s.client.state().settings.projects {
        let trimmed = project.path.trim();
        let candidate = if trimmed == "~" {
            home.clone()
        } else if let Some(rest) = trimmed.strip_prefix("~/") {
            home.as_ref().map(|h| h.join(rest))
        } else {
            let p = PathBuf::from(trimmed);
            p.is_absolute().then_some(p)
        };
        if let Some(path) = candidate
            && let Ok(canon) = std::fs::canonicalize(&path)
            && !roots.contains(&canon)
        {
            roots.push(canon);
        }
    }
    roots
}

fn looks_binary(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(BINARY_SAMPLE_BYTES)];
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

fn read_local_file(raw_path: &str, allowed_roots: &[PathBuf]) -> Result<FsReadFile, FsReadError> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(FsReadError::InvalidPath);
    }
    let requested = Path::new(trimmed);
    if !requested.is_absolute() {
        return Err(FsReadError::InvalidPath);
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
    let path = canonical.display().to_string();
    let file = std::fs::File::open(&canonical).map_err(|error| match error.kind() {
        ErrorKind::NotFound => FsReadError::NotFound,
        ErrorKind::PermissionDenied => FsReadError::PermissionDenied,
        _ => FsReadError::Unreadable(error.to_string()),
    })?;
    let mut buffer = Vec::new();
    file.take(LOCAL_MAX_READ_BYTES as u64 + 1)
        .read_to_end(&mut buffer)
        .map_err(|error| FsReadError::Unreadable(error.to_string()))?;
    let truncated = buffer.len() > LOCAL_MAX_READ_BYTES;
    let slice = if truncated {
        &buffer[..LOCAL_MAX_READ_BYTES]
    } else {
        &buffer[..]
    };
    if looks_binary(slice) {
        return Ok(FsReadFile {
            path,
            name,
            size,
            shown_bytes: 0,
            total_lines: 0,
            truncated: false,
            binary: true,
            content: String::new(),
        });
    }
    let content = match std::str::from_utf8(slice) {
        Ok(text) => text.to_owned(),
        Err(err) if truncated && err.error_len().is_none() => {
            std::str::from_utf8(&slice[..err.valid_up_to()])
                .map(str::to_owned)
                .unwrap_or_default()
        }
        Err(_) => {
            return Ok(FsReadFile {
                path,
                name,
                size,
                shown_bytes: 0,
                total_lines: 0,
                truncated: false,
                binary: true,
                content: String::new(),
            });
        }
    };
    let shown_bytes = content.len() as u64;
    let total_lines = if content.is_empty() {
        0
    } else {
        content.lines().count()
    };
    Ok(FsReadFile {
        path,
        name,
        size,
        shown_bytes,
        total_lines,
        truncated,
        binary: false,
        content,
    })
}

fn error_message(t: &Tokens, error: &FsReadError) -> String {
    match error {
        FsReadError::NoDaemon => texts::NO_DAEMON.get(t.lang).to_owned(),
        FsReadError::NotFound => texts::FILE_NOT_FOUND.get(t.lang).to_owned(),
        FsReadError::OutsideAllowed => texts::FILE_OUTSIDE_ALLOWED.get(t.lang).to_owned(),
        FsReadError::PermissionDenied => texts::FILE_PERMISSION_DENIED.get(t.lang).to_owned(),
        FsReadError::IsDirectory | FsReadError::NotAFile => {
            texts::FILE_IS_DIRECTORY.get(t.lang).to_owned()
        }
        FsReadError::InvalidPath => texts::FILE_INVALID_PATH.get(t.lang).to_owned(),
        FsReadError::UnsupportedMedia => texts::MEDIA_UNSUPPORTED.get(t.lang).to_owned(),
        FsReadError::TooLarge => texts::MEDIA_TOO_LARGE.get(t.lang).to_owned(),
        FsReadError::Unreadable(detail) => texts::file_unreadable(t.lang, detail),
    }
}

fn copy_path(s: &mut AppState, path: String, tx: &mut Tx) {
    tx.copy_then(path, |s: &mut AppState, result, tx| {
        if let Err(rune::CopyError::Failed(error)) = result {
            s.notify_error(texts::failed(s.lang(), &error), tx);
        }
    });
    s.notify(texts::PATH_COPIED.get(s.lang()), tx);
}

fn gutter_width(line_count: usize, scale: f32) -> f32 {
    let digits = line_count.max(1).to_string().len() as f32;
    (digits * 8.0 * scale + 26.0).max(46.0)
}

fn path_breadcrumbs(t: &Tokens, full_path: &str, tooltip: String) -> El {
    let b = t.board;
    let parts: Vec<&str> = full_path.split('/').filter(|p| !p.is_empty()).collect();
    let max_shown = 6usize;
    let (prefix_ellipsis, visible) = if parts.len() > max_shown {
        (true, &parts[parts.len() - max_shown..])
    } else {
        (false, parts.as_slice())
    };
    let mut trail = row().w_full().min_w(0.0).center_y().gap(4.0).help(tooltip);
    if prefix_ellipsis {
        trail = trail
            .child(
                text("…")
                    .font(mono(11.5, 400.0, 16.0, 0.0))
                    .color(b.text_tertiary),
            )
            .child(
                icon(&icons::CHEVRON_RIGHT_SMALL, 10.0)
                    .color(b.text_tertiary)
                    .a11y_hidden(),
            );
    }
    let last_idx = visible.len().saturating_sub(1);
    for (idx, part) in visible.iter().enumerate() {
        if idx > 0 {
            trail = trail.child(
                icon(&icons::CHEVRON_RIGHT_SMALL, 10.0)
                    .color(b.text_tertiary)
                    .a11y_hidden(),
            );
        }
        let is_last = idx == last_idx;
        trail = trail.child(
            text((*part).to_owned())
                .font(mono(11.5, if is_last { 500.0 } else { 400.0 }, 16.0, 0.0))
                .color(if is_last { b.text_primary } else { t.text_3 })
                .truncate()
                .shrink(),
        );
    }
    trail
}

pub fn view(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> Option<El> {
    let fv = &s.shell.file_viewer;
    if !fv.open {
        return None;
    }
    let target = fv.target.as_ref()?;
    let b = t.board;
    let dark = s.dark();
    let (win_w, win_h) = cx.window_size();
    let modal_w = (win_w * 0.84).clamp(640.0, 1120.0);
    let modal_h = (win_h * 0.84).clamp(440.0, 760.0);

    let (file_name, full_path, language) = match &fv.status {
        FileStatus::Loaded(file) => (file.name.clone(), file.path.clone(), file.language),
        _ => (
            target.file_name().to_owned(),
            target.path.clone(),
            Language::from_path(&target.path),
        ),
    };
    let line_badge = target.line_badge();
    let path_for_copy = full_path.clone();
    let tooltip = target.tooltip();

    let copy_btn = Button::new("fv-copy-path", texts::COPY_PATH.get(t.lang))
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Xs)
        .leading_icon(&icons::COPY)
        .build(t)
        .on_press(move |s: &mut AppState, tx: &mut Tx| copy_path(s, path_for_copy.clone(), tx));

    let close_btn = ui::close_button(t, "fv-close", texts::CLOSE.get(t.lang), CloseSize::Sm)
        .on_press(|s: &mut AppState| close(s));

    let header = col()
        .w_full()
        .px(20.0)
        .pt(14.0)
        .pb(12.0)
        .gap(6.0)
        .fill(b.background_secondary_default)
        .border_sides([0.0, 0.0, 1.0, 0.0], b.separator_border)
        .border_layout()
        .child(
            row()
                .w_full()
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
                            icon(&icons::FILE, 16.0)
                                .color(b.foreground_icon_secondary)
                                .a11y_hidden(),
                        )
                        .child(
                            text(file_name.clone())
                                .font(body_medium())
                                .color(b.text_primary)
                                .truncate()
                                .shrink(),
                        )
                        .children(
                            language
                                .label()
                                .map(|label| ui::chip(t, label, ChipColor::Neutral)),
                        )
                        .children(
                            line_badge
                                .as_ref()
                                .map(|badge| ui::chip(t, badge.clone(), ChipColor::Blue)),
                        ),
                )
                .child(row().center_y().gap(8.0).child(copy_btn).child(close_btn)),
        )
        .child(path_breadcrumbs(t, &full_path, tooltip));

    let truncated_banner = match &fv.status {
        FileStatus::Loaded(file) if file.truncated => Some(
            row()
                .key("fv-truncated-banner")
                .w_full()
                .px(20.0)
                .py(7.0)
                .center_y()
                .gap(8.0)
                .fill(b.status_yellow_background)
                .border_sides([0.0, 0.0, 1.0, 0.0], b.separator_border)
                .border_layout()
                .child(
                    text(texts::file_truncated(t.lang, file.shown_bytes, file.size))
                        .font(caption_1_medium())
                        .color(b.status_yellow_text),
                ),
        ),
        _ => None,
    };

    let body = match &fv.status {
        FileStatus::Idle | FileStatus::Loading => loading_body(t),
        FileStatus::Failed(error) => error_body(t, &error_message(t, error), &full_path),
        FileStatus::Loaded(file) if file.binary => binary_body(t, &file.name, file.size),
        FileStatus::Loaded(file) if file.lines.is_empty() => empty_body(t),
        FileStatus::Loaded(file) => code_body(t, dark, fv.doc_version, file, target),
    };

    let footer = footer_bar(t, fv, language);

    let dialog = ui::modal(t, MODAL_KEY, texts::FILE_VIEWER.get(t.lang))
        .size(modal_w, modal_h)
        .modal_tx(true, |s: &mut AppState, _| close(s))
        .on_escape(|s: &mut AppState, _| close(s))
        .child(
            col()
                .w_full()
                .h_full()
                .clip_rounded(ui::MODAL_RADIUS)
                .border(1.0, b.separator_border)
                .child(header)
                .children(truncated_banner)
                .child(body)
                .child(footer),
        );

    Some(
        el().key("file-viewer-layer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .paint_order(1)
            .child(ui::modal_backdrop("file-viewer-scrim").on_press(|s: &mut AppState| close(s)))
            .child(dialog),
    )
}

fn loading_body(t: &Tokens) -> El {
    let b = t.board;
    col()
        .key("fv-loading")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .fill(t.drawer_code)
        .padding(24.0)
        .gap(10.0)
        .child(
            text(texts::LOADING_FILE.get(t.lang))
                .role("status")
                .font(body_2_regular())
                .color(b.text_secondary),
        )
        .child(ui::skeleton(t).size(320.0, 14.0).radius(4.0))
        .child(ui::skeleton(t).size(480.0, 14.0).radius(4.0))
        .child(ui::skeleton(t).size(410.0, 14.0).radius(4.0))
        .child(ui::skeleton(t).size(260.0, 14.0).radius(4.0))
}

fn binary_body(t: &Tokens, name: &str, size: u64) -> El {
    let b = t.board;
    col()
        .key("fv-binary")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .fill(t.drawer_code)
        .center()
        .padding(32.0)
        .gap(8.0)
        .child(
            icon(&icons::FILE, 28.0)
                .color(b.foreground_icon_tertiary)
                .a11y_hidden(),
        )
        .child(
            text(texts::BINARY_FILE_TITLE.get(t.lang))
                .font(body_medium())
                .color(b.text_primary),
        )
        .child(
            text(texts::BINARY_FILE_BODY.get(t.lang))
                .font(body_2_regular())
                .color(b.text_secondary),
        )
        .child(
            text(format!("{name} · {}", texts::format_size(size)))
                .font(mono(11.5, 400.0, 16.0, 0.0))
                .color(b.text_tertiary),
        )
}

fn empty_body(t: &Tokens) -> El {
    col()
        .key("fv-empty")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .fill(t.drawer_code)
        .center()
        .padding(32.0)
        .child(
            text(texts::EMPTY_FILE.get(t.lang))
                .font(body_2_regular())
                .color(t.board.text_secondary),
        )
}

fn error_body(t: &Tokens, message: &str, path: &str) -> El {
    let b = t.board;
    col()
        .key("fv-error")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .fill(t.drawer_code)
        .center()
        .padding(32.0)
        .gap(8.0)
        .child(icon(&icons::ERROR, 26.0).color(t.red).a11y_hidden())
        .child(
            text(message.to_owned())
                .role("alert")
                .font(body_medium())
                .color(b.text_primary)
                .wrap(),
        )
        .child(
            text(path.to_owned())
                .font(mono(11.5, 400.0, 16.0, 0.0))
                .color(b.text_tertiary)
                .wrap()
                .wrap_anywhere(),
        )
}

fn code_body(
    t: &Tokens,
    dark: bool,
    doc_version: u64,
    file: &PreparedFile,
    target: &FileTarget,
) -> El {
    let count = file.lines.len();
    let zoom_pct = t.font_zoom_pct;
    let zoom_scale = crate::zoom::scale_for_pct(zoom_pct);
    let line_h = if zoom_pct == crate::zoom::DEFAULT_PCT {
        LINE_H
    } else {
        (LINE_H * zoom_scale).ceil()
    };
    let gw = gutter_width(count, zoom_scale);
    let hl_bg = t.blue.alpha(if dark { 0.16 } else { 0.12 });
    let accent = t.blue;
    let gutter_ink = t.board.text_tertiary;
    let gutter_sep = t.line_soft;
    let code_ink = t.text;
    let version = (
        doc_version,
        dark,
        zoom_pct,
        target.line_start,
        target.line_end,
    );

    let list = col()
        .key("fv-lines")
        .w_full()
        .py(10.0)
        .growth(GrowthSpec::default())
        .virtual_rows_version(version)
        .virtual_row_heights(move |_: &AppState, _| Some(line_h))
        .virtual_rows_key_with(
            count,
            line_h,
            |_, index, emit| {
                let mut buf = [0u8; 24];
                let line_no = index + 1;
                let key = format_line_key(line_no, &mut buf);
                emit(key);
            },
            move |s: &AppState, index| {
                ui::with_font_scale(s.font_scale(), || {
                    let FileStatus::Loaded(loaded) = &s.shell.file_viewer.status else {
                        return el().h(line_h);
                    };
                    let Some(line_text) = loaded.lines.get(index) else {
                        return el().h(line_h);
                    };
                    let line_no = index + 1;
                    let highlighted = s
                        .shell
                        .file_viewer
                        .target
                        .as_ref()
                        .is_some_and(|tgt| tgt.contains_line(line_no));
                    let spans = loaded.line_spans(index, dark);
                    let num_el = row()
                        .w(gw)
                        .h_full()
                        .pl(8.0)
                        .pr(12.0)
                        .center_y()
                        .justify_end()
                        .border_sides([0.0, 1.0, 0.0, 0.0], gutter_sep)
                        .border_layout()
                        .child(
                            text(line_no.to_string())
                                .font(mono(
                                    11.5,
                                    if highlighted { 600.0 } else { 400.0 },
                                    LINE_H,
                                    0.0,
                                ))
                                .color(if highlighted { accent } else { gutter_ink })
                                .a11y_hidden(),
                        );
                    let mut code_el = text(if line_text.is_empty() {
                        " ".to_owned()
                    } else {
                        line_text.clone()
                    })
                    .font(mono(12.5, 400.0, LINE_H, 0.0))
                    .color(code_ink)
                    .selectable(true);
                    if let Some(spans) = spans
                        && !spans.is_empty()
                    {
                        code_el = code_el.spans_shared(spans);
                    }
                    let mut line_row = row()
                        .w_full()
                        .h(line_h)
                        .center_y()
                        .fill(if highlighted {
                            hl_bg
                        } else {
                            Color::TRANSPARENT
                        })
                        .child(
                            el().w(3.0)
                                .h_full()
                                .fill(if highlighted {
                                    accent
                                } else {
                                    Color::TRANSPARENT
                                })
                                .a11y_hidden(),
                        )
                        .child(num_el)
                        .child(row().pl(14.0).pr(24.0).h_full().center_y().child(code_el));
                    if highlighted {
                        line_row = line_row.a11y_selected(true);
                    }
                    line_row
                })
            },
        );

    col()
        .key(SCROLL_KEY)
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .fill(t.drawer_code)
        .scroll_xy()
        .on_mount(flush_scroll)
        .child(list)
}

fn format_line_key(line_no: usize, buf: &mut [u8; 24]) -> &str {
    use std::io::Write as _;
    let mut cursor = std::io::Cursor::new(&mut buf[..]);
    let _ = write!(cursor, "fv-l-{line_no}");
    let len = cursor.position() as usize;
    std::str::from_utf8(&buf[..len]).unwrap_or("fv-l-0")
}

fn footer_bar(t: &Tokens, fv: &FileViewerState, language: Language) -> El {
    let b = t.board;
    let lang_text = language
        .label()
        .unwrap_or_else(|| texts::FILE_PLAIN_TEXT.get(t.lang));
    let left = row()
        .center_y()
        .gap(10.0)
        .child(
            text(texts::FILE_READ_ONLY.get(t.lang))
                .font(caption_1_regular())
                .color(b.text_tertiary),
        )
        .child(
            text(lang_text)
                .font(caption_1_medium())
                .color(b.text_secondary),
        );
    let right = match &fv.status {
        FileStatus::Loaded(file) => row()
            .center_y()
            .gap(12.0)
            .children((!file.binary).then(|| {
                text(texts::file_lines_count(t.lang, file.lines.len()))
                    .font(caption_1_regular())
                    .color(b.text_tertiary)
            }))
            .child(
                text(texts::format_size(file.size))
                    .font(caption_1_regular())
                    .color(b.text_tertiary),
            )
            .children((!file.binary).then(|| {
                text(texts::FILE_ENCODING.get(t.lang))
                    .font(caption_1_regular())
                    .color(b.text_tertiary)
            })),
        _ => row(),
    };
    row()
        .w_full()
        .h(28.0)
        .px(20.0)
        .center_y()
        .justify_between()
        .fill(b.background_secondary_default)
        .border_sides([1.0, 0.0, 0.0, 0.0], b.separator_border)
        .border_layout()
        .child(left)
        .child(right)
}

#[cfg(test)]
mod tests {
    use rune::{Env, Key, KeyEvent, Mods};

    use super::*;

    fn sample_file() -> FsReadFile {
        let mut content = String::new();
        for i in 1..=80 {
            content.push_str(&format!(
                "pub fn step_{i}(value: usize) -> usize {{ value + {i} }}\n"
            ));
        }
        let len = content.len() as u64;
        FsReadFile {
            path: "/home/fernando/project/src/session.rs".into(),
            name: "session.rs".into(),
            size: len,
            shown_bytes: len,
            total_lines: 80,
            truncated: false,
            binary: false,
            content,
        }
    }

    #[test]
    fn clicking_file_link_opens_viewer_highlights_range_and_esc_closes() {
        let mut state = AppState::demo();
        state.nav.bots_v2 = false;
        state.shell.file_viewer.stage_demo(sample_file());
        state.edit_offline(|w| {
            let msg = w.chat.messages.iter_mut().find(|m| m.id == "m6").unwrap();
            msg.text =
                "Revisa [session.rs](file:///home/fernando/project/src/session.rs#L54-L58) ahora."
                    .into();
        });
        let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);

        rt.click_by_role("link", "session.rs");
        rt.frame(0.0);
        rt.settle_all();

        assert!(rt.take_url_requests().is_empty());
        assert!(rt.state.shell.file_viewer.open);
        assert!(rt.find(MODAL_KEY).is_some());
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("L54-L58"))
        );

        rt.click("fv-copy-path");
        rt.frame(0.0);
        assert_eq!(
            rt.take_copy_request().as_deref(),
            Some("/home/fernando/project/src/session.rs")
        );

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(0.0);
        assert!(!rt.state.shell.file_viewer.open);
    }

    #[test]
    fn viewer_renders_binary_truncated_and_error_states() {
        let mut state = AppState::demo();
        state.shell.file_viewer.open_demo(
            FileTarget {
                path: "/home/fernando/logo.png".into(),
                line_start: None,
                line_end: None,
            },
            Ok(FsReadFile {
                path: "/home/fernando/logo.png".into(),
                name: "logo.png".into(),
                size: 4096,
                shown_bytes: 0,
                total_lines: 0,
                truncated: false,
                binary: true,
                content: String::new(),
            }),
        );
        let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("fv-binary").is_some());

        rt.update(|s, _| {
            s.shell.file_viewer.open_demo(
                FileTarget {
                    path: "/etc/hosts".into(),
                    line_start: None,
                    line_end: None,
                },
                Err(FsReadError::OutsideAllowed),
            );
        });
        rt.frame(0.0);
        assert!(rt.find("fv-error").is_some());

        rt.update(|s, _| {
            s.shell.file_viewer.open_demo(
                FileTarget {
                    path: "/home/fernando/huge.log".into(),
                    line_start: Some(1),
                    line_end: None,
                },
                Ok(FsReadFile {
                    path: "/home/fernando/huge.log".into(),
                    name: "huge.log".into(),
                    size: 4_000_000,
                    shown_bytes: 524_288,
                    total_lines: 1,
                    truncated: true,
                    binary: false,
                    content: "first line\n".into(),
                }),
            );
        });
        rt.frame(0.0);
        assert!(rt.find("fv-truncated-banner").is_some());
    }
}
