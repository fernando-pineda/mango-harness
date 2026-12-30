use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;

use rune::{Color, El, Tx, col, text};
use rune_kit_core::Markdown;
use rune_kit_core::markdown::{
    Block, Dialect, InputEdit, InputTransform, MarkdownStyle, TableShrink,
    parse_cached_with_transform,
};
use rune_markdown::{Event, LinkType, Options, Parser, Tag};

use super::file_link::{
    escape_markdown_label, find_bare_file_urls, parse_file_url, parse_local_media_path,
    parse_remote_image_url, remote_image_label,
};
use super::{mono, sans};
use crate::app::AppState;
use crate::settings::NO_BROWSER;
use crate::theme::Tokens;

const LINE_H: f32 = 22.275;
const BLOCK_GAP: f32 = 12.0;
const WEB: [&str; 3] = ["https://", "http://", "mailto:"];
const CLOSING: [char; 9] = [':', '.', ',', ';', '!', '?', ')', '…', '»'];
const SAME_SIZE_MARKS: [&str; 4] = [".", "¡", "…", "𐄀"];
const PARSE_OPTS: Options = Options::ENABLE_STRIKETHROUGH
    .union(Options::ENABLE_TABLES)
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::TABLES_INTERRUPT_PARAGRAPH);
pub(super) const PADDING: [char; 4] = ['\u{200b}', '\u{202f}', '\u{2066}', '\u{2069}'];
pub(super) const DIALECT: Dialect = Dialect::new().hard_breaks(true).html_as_text(true);

pub fn markdown(t: &Tokens, source: &str, writing: bool) -> El {
    let label_color = t.muted;
    let label_font = mono(10.5, 500.0, 14.0, 0.02);
    let label_key = (
        label_color.r.to_bits(),
        label_color.g.to_bits(),
        label_color.b.to_bits(),
        label_color.a.to_bits(),
        t.font_zoom_pct,
    );
    Markdown::new(source)
        .dialect(DIALECT)
        .input_transform(only_listed_marks(writing))
        .streaming(writing)
        .streaming_motion(false)
        .stable_block_paths(true)
        .wrap_anywhere(true)
        .selectable(true)
        .link_menu(false)
        .tasks_read_only()
        .code_frame(move |card, frame| match frame.language {
            Some(lang) if !lang.trim().is_empty() => col()
                .gap(4.0)
                .child(
                    text(lang.trim().to_owned())
                        .font(label_font)
                        .color(label_color)
                        .a11y_hidden(),
                )
                .child(card),
            _ => card,
        })
        .code_frame_key(label_key)
        .link_help(|url| parse_file_url(url).map(|target| target.tooltip()))
        .link_help_key(0u8)
        .on_link_tx(open)
        .render(&style(t))
        .min_h(super::scale_pt(LINE_H))
}

fn open(s: &mut AppState, url: &str, tx: &mut Tx) {
    if let Some(target) = parse_file_url(url) {
        if target.is_media() {
            crate::shell::attachments::open_file_media(s, target, tx);
        } else {
            crate::shell::file_viewer::open(s, target, tx);
        }
        return;
    }
    let url = if !url.contains("://") && !url.starts_with("mailto:") {
        format!("mailto:{url}")
    } else {
        url.to_owned()
    };
    let opened = tx.open_url_then(&url, |s: &mut AppState, result, tx| {
        if result.is_err() {
            s.notify_error(NO_BROWSER.get(s.lang()), tx);
        }
    });
    if opened.is_err() {
        s.notify_error(NO_BROWSER.get(s.lang()), tx);
    }
}

fn style(t: &Tokens) -> MarkdownStyle {
    let dark = t.board.text_primary.premul_srgb(1.0)[0] > 0.5;
    let heading = sans(13.5, 600.0, LINE_H, 0.001);
    let style = MarkdownStyle::neutral(dark)
        .text(t.text)
        .muted(t.text_3)
        .heading_color(t.text)
        .link(t.blue)
        .body_font(sans(13.5, 400.0, LINE_H, 0.001))
        .strong_weight(600.0)
        .selection(t.board.accent_500.alpha(0.28))
        .paragraph_margin(0.0, BLOCK_GAP)
        .list(22.0, 4.0)
        .list_margin(4.0, BLOCK_GAP)
        .inline_code_bg(t.chip)
        .inline_code_font(0.9, 400.0)
        .shortcut_keycaps(false)
        .code_block(t.canvas.alpha(0.0), Color::TRANSPARENT)
        .code_block_padding(0.0, 0.0)
        .code_block_radius(0.0)
        .code_block_font(mono(12.0, 400.0, 19.0, 0.0))
        .code_margin(BLOCK_GAP, BLOCK_GAP)
        .diff(t.diff_add_bg, t.diff_del_bg)
        .diff_text(t.text, t.text)
        .diff_hunk(t.muted)
        .quote(t.line_strong, 2.0, 12.0, t.text_2)
        .quote_margin(BLOCK_GAP, BLOCK_GAP)
        .rule(t.line)
        .rule_margin(16.0, 16.0)
        .task_checkbox(
            14.0,
            4.0,
            2.0,
            None,
            t.board.accent_500,
            t.board.text_white,
            Color::TRANSPARENT,
            t.board.border_checkbox_default,
        )
        .table_outline(None)
        .table_rules(t.line_soft)
        .table_header_rule(t.line_strong)
        .table_header_fill(Color::TRANSPARENT)
        .table_header_text(t.text_2)
        .table_header_weight(600.0)
        .table_font(sans(12.5, 400.0, 19.0, 0.001))
        .table_cell_padding(10.0, 6.0)
        .table_flush_left(true)
        .table_full_width(true)
        .table_shrink(TableShrink::WidestFirst)
        .table_min_column(72.0)
        .table_column_align(true)
        .table_margin(BLOCK_GAP, BLOCK_GAP);
    (1..=3).fold(style, |style, level| {
        style
            .heading_font(level, heading)
            .heading_margin(level, BLOCK_GAP, 4.0)
    })
}

const PLAIN_CACHE_LIMIT: usize = 512;

thread_local! {
    static PLAIN_CACHE: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

pub fn plain(source: &str) -> String {
    if source.is_empty() {
        return String::new();
    }
    if let Some(hit) = PLAIN_CACHE.with(|cache| cache.borrow().get(source).cloned()) {
        return hit;
    }
    let blocks = parse_cached_with_transform(source, DIALECT, &only_listed_marks(false));
    let out = lines(&blocks).join("\n");
    PLAIN_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if map.len() >= PLAIN_CACHE_LIMIT {
            map.clear();
        }
        map.insert(source.to_owned(), out.clone());
    });
    out
}

fn lines(blocks: &[Block]) -> Vec<String> {
    blocks
        .iter()
        .flat_map(|block| match block {
            Block::Para(inline) | Block::Heading(_, inline) => {
                vec![inline.text.replace(PADDING, "")]
            }
            Block::Code(code) | Block::Diff(code) | Block::Mermaid(code) => {
                vec![code.trim_end().to_string()]
            }
            Block::Quote(inner) => lines(inner),
            Block::Table(table) => std::iter::once(&table.head)
                .chain(&table.rows)
                .map(|row| {
                    row.iter()
                        .map(|cell| cell.text.replace(PADDING, ""))
                        .collect::<Vec<_>>()
                        .join("\t")
                })
                .collect(),
            Block::List { start, items } => items
                .iter()
                .zip(0..)
                .flat_map(|(item, index)| {
                    let marker =
                        start.map_or("•".to_string(), |start| format!("{}.", start + index));
                    let mut lines = lines(item);
                    match lines.first_mut() {
                        Some(first) => first.insert_str(0, &format!("{marker} ")),
                        None => lines.push(marker),
                    }
                    lines
                })
                .collect(),
            Block::Rule | Block::Image { .. } => Vec::new(),
        })
        .collect()
}

pub(super) fn only_listed_marks(writing: bool) -> InputTransform {
    InputTransform::new(move |source| edits(source, writing)).key(writing)
}

fn edits(source: &str, writing: bool) -> Vec<InputEdit> {
    let text = with_bold_closed(source);
    let parser = Parser::new_ext(&text, PARSE_OPTS);
    let definitions = parser.reference_definitions().iter();
    let mut edits: Vec<InputEdit> = definitions
        .flat_map(|(_, definition)| as_written(source, definition.span.clone()))
        .collect();
    let mut lists: Vec<usize> = Vec::new();
    let mut numbers: Vec<Numbers> = Vec::new();
    let mut done = 0;
    let is_web = |url: &str| WEB.iter().any(|w| url.starts_with(w));
    for (event, range) in parser.into_offset_iter() {
        if range.start < done {
            continue;
        }
        match event {
            Event::Start(Tag::CodeBlock(_)) => {
                done = range.end;
            }
            Event::Start(Tag::Heading { .. }) => {
                let underline = source[range.clone()].trim_end().rfind('\n');
                let underline = underline.map_or(range.end, |at| range.start + at);
                edits.extend(as_written(source, underline..range.end));
            }
            Event::Start(Tag::List(_)) => {
                lists.retain(|end| *end > range.start);
                lists.push(range.end);
                numbers.resize_with(numbers.len().max(lists.len()), Numbers::default);
            }
            Event::Start(Tag::Item) => {
                lists.retain(|end| *end > range.start);
                edits.extend(numbers[lists.len() - 1].keep(source, range.start));
            }
            Event::Start(Tag::Emphasis)
                if is_stray(source, range.start) || is_glob(source, range.start) =>
            {
                edits.extend([range.start, range.end - 1].map(escape));
            }
            Event::Start(Tag::Strong)
                if is_stray(source, range.start) || source[range.clone()].starts_with('_') =>
            {
                let marks = [range.start, range.start + 1, range.end - 2, range.end - 1];
                edits.extend(marks.map(escape));
            }
            Event::Start(Tag::Strong) if source[range.end..].starts_with(char::is_alphanumeric) => {
                edits.push(InputEdit::insert(range.end, "&#8203;"));
            }
            Event::Start(Tag::Strikethrough)
                if range.len() <= 4
                    || !source[range.clone()].starts_with("~~")
                    || !source[range.clone()].ends_with("~~") =>
            {
                edits.extend([range.start, range.end - 1].map(escape));
            }
            Event::Start(Tag::Link {
                link_type: LinkType::Inline,
                dest_url,
                ..
            }) if is_web(dest_url.as_ref()) => {}
            Event::Start(Tag::Link {
                link_type: LinkType::Inline,
                dest_url,
                ..
            }) if parse_file_url(dest_url.as_ref()).is_some() => {
                if let Some(target) = parse_file_url(dest_url.as_ref())
                    && let Some(label_range) = inline_link_label_range(source, &range)
                {
                    let label = source[label_range.clone()].trim();
                    if label.is_empty()
                        || label
                            .get(..7)
                            .is_some_and(|head| head.eq_ignore_ascii_case("file://"))
                    {
                        edits.push(InputEdit::new(
                            label_range,
                            escape_markdown_label(&target.display_label()),
                        ));
                        done = range.end;
                    }
                }
            }
            Event::Start(Tag::Link {
                link_type: LinkType::Autolink,
                dest_url,
                ..
            }) if is_web(dest_url.as_ref()) => done = range.end,
            Event::Start(Tag::Link {
                link_type: LinkType::Autolink,
                dest_url,
                ..
            }) if parse_file_url(dest_url.as_ref()).is_some() => {
                if let Some(target) = parse_file_url(dest_url.as_ref()) {
                    edits.push(InputEdit::new(
                        range.clone(),
                        format!(
                            "[{}]({})",
                            escape_markdown_label(&target.display_label()),
                            target.canonical_url()
                        ),
                    ));
                    done = range.end;
                }
            }
            Event::Start(Tag::Link {
                link_type: LinkType::Email,
                ..
            }) => done = range.end,
            Event::Start(Tag::Image {
                link_type: LinkType::Inline,
                dest_url,
                ..
            }) if parse_file_url(dest_url.as_ref()).is_some()
                || parse_local_media_path(dest_url.as_ref()).is_some() =>
            {
                if let Some(target) = parse_file_url(dest_url.as_ref())
                    .or_else(|| parse_local_media_path(dest_url.as_ref()))
                {
                    let alt = inline_image_alt(source, &range);
                    let label = alt
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| {
                            !s.is_empty()
                                && !s
                                    .get(..7)
                                    .is_some_and(|head| head.eq_ignore_ascii_case("file://"))
                        })
                        .map(str::to_owned)
                        .unwrap_or_else(|| target.display_label());
                    edits.push(InputEdit::new(
                        range.clone(),
                        format!(
                            "[{}]({})",
                            escape_markdown_label(&label),
                            target.canonical_url()
                        ),
                    ));
                    done = range.end;
                }
            }
            Event::Start(Tag::Image {
                link_type: LinkType::Inline,
                dest_url,
                ..
            }) if parse_remote_image_url(dest_url.as_ref()).is_some() => {
                if let Some(url) = parse_remote_image_url(dest_url.as_ref()) {
                    let alt = inline_image_alt(source, &range);
                    let label = alt
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| {
                            !s.is_empty()
                                && !s.to_ascii_lowercase().starts_with("http://")
                                && !s.to_ascii_lowercase().starts_with("https://")
                        })
                        .map(str::to_owned)
                        .unwrap_or_else(|| remote_image_label(&url).to_owned());
                    edits.push(InputEdit::new(
                        range.clone(),
                        format!("[{}]({})", escape_markdown_label(&label), url),
                    ));
                    done = range.end;
                }
            }
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => {
                done = range.end;
                edits.extend(as_written(source, range));
            }
            Event::HardBreak if source[range.start..].starts_with('\\') => {
                edits.push(escape(range.start));
            }
            Event::Text(_) => {
                let is_escaped = is_escaped(source, range.start);
                if is_escaped {
                    edits.extend(keep_backslash(source, range.start));
                }
                let mut text = range.start + usize::from(is_escaped)..range.end;
                let code = source[text.clone()].find('`');
                if let Some(at) = code.filter(|_| writing && !source[text.start..].contains("\n\n"))
                {
                    text.end = text.start + at;
                    done = source.len();
                }
                let bare_files = find_bare_file_urls(&source[text.clone()]);
                if bare_files.is_empty() {
                    edits.extend(loose_marks(source, text, writing).map(escape));
                } else {
                    let mut cursor = text.start;
                    for (rel, target) in bare_files {
                        let abs_start = text.start + rel.start;
                        let abs_end = text.start + rel.end;
                        let before = &source[..abs_start];
                        let pending_link = writing
                            && (before.ends_with("](")
                                || before.ends_with("](<")
                                || before.ends_with('<'));
                        if pending_link {
                            continue;
                        }
                        if cursor < abs_start {
                            edits.extend(
                                loose_marks(source, cursor..abs_start, writing).map(escape),
                            );
                        }
                        edits.push(InputEdit::new(
                            abs_start..abs_end,
                            format!(
                                "[{}]({})",
                                escape_markdown_label(&target.display_label()),
                                target.canonical_url()
                            ),
                        ));
                        cursor = abs_end;
                    }
                    if cursor < text.end {
                        edits.extend(loose_marks(source, cursor..text.end, writing).map(escape));
                    }
                }
            }
            _ => {}
        }
    }
    edits.sort_by_key(|edit| edit.range.start);
    edits.dedup();
    let line = line_start(source, source.len());
    let last = source[line..].trim();
    let stripped = block_line(last);
    let is_fence = !stripped.is_empty() && stripped.chars().all(|c| matches!(c, '`' | '~'));
    let next = numbers.first().and_then(|numbers| numbers.next);
    if writing && (is_fence || line >= done && may_become_a_block(last, next)) {
        edits.retain(|edit| edit.range.end < line);
        edits.push(InputEdit::delete(line..source.len()));
    }
    edits
}

fn inline_image_alt(source: &str, range: &Range<usize>) -> Option<String> {
    let slice = source.get(range.clone())?;
    if !slice.starts_with('!') {
        return None;
    }
    let inner = range.start + 1..range.end;
    let label_range = inline_link_label_range(source, &inner)?;
    Some(source[label_range].to_owned())
}

fn inline_link_label_range(source: &str, range: &Range<usize>) -> Option<Range<usize>> {
    let slice = source.get(range.clone())?;
    if !slice.starts_with('[') {
        return None;
    }
    let bytes = slice.as_bytes();
    let mut i = 1usize;
    let mut depth = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'[' => {
                depth += 1;
                i += 1;
            }
            b']' => {
                if depth == 0 {
                    return (bytes.get(i + 1) == Some(&b'('))
                        .then_some(range.start + 1..range.start + i);
                }
                depth -= 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

fn with_bold_closed(source: &str) -> Cow<'_, str> {
    if !source.contains("**") {
        return Cow::Borrowed(source);
    }
    let mut text = source.to_string();
    for (at, _) in source.match_indices("**") {
        let after = source[at + 2..].chars().next();
        let after = after.filter(|c| c.is_alphanumeric());
        if let Some(letter) = after.filter(|_| source[..at].ends_with(CLOSING)) {
            let end = at + 2 + letter.len_utf8();
            text.replace_range(at + 2..end, SAME_SIZE_MARKS[letter.len_utf8() - 1]);
        }
    }
    Cow::Owned(text)
}

#[derive(Default)]
struct Numbers {
    next: Option<u64>,
    is_other: bool,
}

impl Numbers {
    fn keep(&mut self, source: &str, item: usize) -> Option<InputEdit> {
        let digits = source[item..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        let mark = item + digits;
        let number: u64 = source[item..mark].parse().ok()?;
        self.is_other ^= self.next.is_some_and(|next| next != number);
        self.next = Some(number + 1);
        let splits = if self.is_other { ")" } else { "." };
        Some(InputEdit::new(mark..mark + 1, splits))
    }
}

fn escape(at: usize) -> InputEdit {
    InputEdit::insert(at, "\\")
}

fn line_start(source: &str, at: usize) -> usize {
    source[..at].rfind('\n').map_or(0, |at| at + 1)
}

fn as_written(source: &str, range: Range<usize>) -> impl Iterator<Item = InputEdit> {
    let marks = source[range.clone()].char_indices();
    let marks = marks.filter(|(_, c)| c.is_ascii_punctuation() && !matches!(c, ']' | ')'));
    marks.map(move |(at, _)| escape(range.start + at))
}

fn is_escaped(source: &str, at: usize) -> bool {
    source[..at]
        .bytes()
        .rev()
        .take_while(|b| *b == b'\\')
        .count()
        % 2
        == 1
}

fn keep_backslash(source: &str, at: usize) -> Vec<InputEdit> {
    match source[at..].chars().next() {
        Some(']') => vec![InputEdit::delete(at - 1..at)],
        Some('\\' | '*' | '_' | '`' | '[' | '|' | '~') => Vec::new(),
        Some(c) if c.is_ascii_punctuation() => vec![escape(at - 1), escape(at)],
        _ => Vec::new(),
    }
}

fn is_stray(source: &str, mark: usize) -> bool {
    let run = ['*', '_'];
    let before = source[..mark].trim_end_matches(run).chars().next_back();
    let after = source[mark..].trim_start_matches(run).chars().next();
    before.is_some_and(|c| c.is_alphanumeric() || c == '/') || before == after
}

fn is_glob(source: &str, mark: usize) -> bool {
    source[mark + 1..].starts_with(['.', ',', ';', ':', '/', ')'])
}

fn loose_marks(source: &str, range: Range<usize>, writing: bool) -> impl Iterator<Item = usize> {
    let marks = source[range.clone()].char_indices();
    let marks = marks.map(move |(at, c)| (range.start + at, c));
    marks
        .filter(move |&(at, c)| match c {
            '&' | '$' => true,
            '`' => !writing,
            '*' | '_' => !writing || is_stray(source, at),
            '[' if writing => source[..at].ends_with('!'),
            '[' => true,
            '.' => source[line_start(source, at)..at]
                .trim_start_matches(|c: char| c.is_whitespace() || c == '>')
                .trim()
                .parse::<u64>()
                .is_ok(),
            _ => false,
        })
        .map(|(at, _)| at)
}

fn block_line(mut line: &str) -> &str {
    loop {
        let trimmed = line.trim_start();
        match trimmed.strip_prefix('>') {
            Some(rest) => line = rest,
            None => return trimmed,
        }
    }
}

fn is_bare_task(line: &str) -> bool {
    let Some(rest) = line.strip_prefix(['-', '*', '+']) else {
        return false;
    };
    let rest = rest.trim_start();
    let Some(rest) = rest.strip_prefix('[') else {
        return false;
    };
    let mut chars = rest.chars();
    match chars.next() {
        None => true,
        Some(']') => true,
        Some(' ' | 'x' | 'X' | '~') => match chars.next() {
            None => true,
            Some(']') => chars.next().is_none(),
            _ => false,
        },
        _ => false,
    }
}

fn may_become_a_block(line: &str, next: Option<u64>) -> bool {
    let raw = line.trim();
    let line = block_line(line);
    if line.is_empty() {
        return !raw.is_empty();
    }
    let number = line.trim_end_matches(['.', ')']).parse::<u64>().ok();
    let is_next = number.is_some_and(|number| number == 1 || next == Some(number));
    let is_marked = number.is_some() && line.ends_with(['.', ')']);
    let is_mark = !line.is_empty() && line.chars().all(|c| "-+*_=#>|".contains(c));
    is_mark || is_marked || is_next || is_bare_task(line)
}
