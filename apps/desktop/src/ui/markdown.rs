use std::ops::Range;

use rune::{Color, El, Tx};
use rune_kit_core::Markdown;
use rune_kit_core::markdown::{
    Block, Dialect, InputEdit, InputTransform, MarkdownStyle, parse_cached_with_transform,
};
use rune_markdown::{CodeBlockKind, Event, LinkType, Options, Parser, Tag};

use super::{mono, sans};
use crate::app::AppState;
use crate::settings::NO_BROWSER;
use crate::theme::Tokens;

const LINE_H: f32 = 22.275;
const BLOCK_GAP: f32 = 12.0;
const WEB: [&str; 3] = ["https://", "http://", "mailto:"];
const CLOSING: [char; 9] = [':', '.', ',', ';', '!', '?', ')', '…', '»'];
const SAME_SIZE_MARKS: [&str; 4] = [".", "¡", "…", "𐄀"];
const TASKS: [&str; 4] = ["[ ]", "[x]", "[X]", "[~]"];
pub(super) const PADDING: [char; 4] = ['\u{200b}', '\u{202f}', '\u{2066}', '\u{2069}'];
pub(super) const DIALECT: Dialect = Dialect::new().hard_breaks(true).html_as_text(true);

pub fn markdown(t: &Tokens, source: &str, writing: bool) -> El {
    Markdown::new(source)
        .dialect(DIALECT)
        .input_transform(only_listed_marks(writing))
        .streaming(writing)
        .streaming_motion(false)
        .stable_block_paths(true)
        .wrap_anywhere(true)
        .selectable(true)
        .link_menu(false)
        .on_link_tx(open)
        .render(&style(t))
        .min_h(LINE_H)
}

fn open(s: &mut AppState, url: &str, tx: &mut Tx) {
    let opened = tx.open_url_then(url, |s: &mut AppState, result, tx| {
        if result.is_err() {
            s.notify_error(NO_BROWSER.get(s.lang()), tx);
        }
    });
    if opened.is_err() {
        s.notify_error(NO_BROWSER.get(s.lang()), tx);
    }
}

fn style(t: &Tokens) -> MarkdownStyle {
    let heading = sans(13.5, 600.0, LINE_H, 0.001);
    let style = MarkdownStyle::neutral(true)
        .text(t.text)
        .muted(t.text)
        .link(t.blue)
        .body_font(sans(13.5, 400.0, LINE_H, 0.001))
        .strong_weight(600.0)
        .selection(t.board.accent_500.alpha(0.28))
        .paragraph_margin(0.0, BLOCK_GAP)
        .list(22.0, 4.0)
        .inline_code_bg(t.chip)
        .inline_code_font(0.9, 400.0)
        .shortcut_keycaps(false)
        .code_block(Color::TRANSPARENT, Color::TRANSPARENT)
        .code_block_padding(0.0, 0.0)
        .code_block_font(mono(12.0, 400.0, 19.0, 0.0))
        .code_margin(BLOCK_GAP, BLOCK_GAP);
    (1..=3).fold(style, |style, level| {
        style
            .heading_font(level, heading)
            .heading_margin(level, BLOCK_GAP, 4.0)
    })
}

pub fn plain(source: &str) -> String {
    let blocks = parse_cached_with_transform(source, DIALECT, &only_listed_marks(false));
    lines(&blocks).join("\n")
}

fn lines(blocks: &[Block]) -> Vec<String> {
    blocks
        .iter()
        .flat_map(|block| match block {
            Block::Para(inline) | Block::Heading(_, inline) => {
                vec![inline.text.replace(PADDING, "")]
            }
            Block::Code(code) => vec![code.trim_end().to_string()],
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
            _ => Vec::new(),
        })
        .collect()
}

pub(super) fn only_listed_marks(writing: bool) -> InputTransform {
    InputTransform::new(move |source| edits(source, writing)).key(writing)
}

fn edits(source: &str, writing: bool) -> Vec<InputEdit> {
    let text = with_bold_closed(source);
    let parser = Parser::new_ext(&text, Options::empty());
    let definitions = parser.reference_definitions().iter();
    let mut edits: Vec<InputEdit> = definitions
        .flat_map(|(_, definition)| as_written(source, definition.span.clone()))
        .collect();
    let mut lists: Vec<usize> = Vec::new();
    let mut numbers: Vec<Numbers> = Vec::new();
    let (mut done, mut literal) = (0, 0);
    for (event, range) in parser.into_offset_iter() {
        if range.start < done {
            continue;
        }
        match event {
            Event::Start(Tag::BlockQuote(_)) => {
                literal = literal.max(range.end);
                edits.extend(apart(source, *lists.last().unwrap_or(&0), range.start));
                edits.extend(quote_marks(source, range).map(escape));
            }
            Event::Rule => {
                literal = range.end;
                edits.extend(apart(source, *lists.last().unwrap_or(&0), range.start));
                edits.extend(as_written(source, range));
            }
            Event::Start(Tag::CodeBlock(_)) if range.start < literal => {
                done = range.end;
                edits.extend(as_written(source, range));
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                done = range.end;
                if let CodeBlockKind::Fenced(_) = kind {
                    edits.push(InputEdit::delete(language(source, range.start)));
                }
            }
            Event::Start(Tag::Heading { .. }) => {
                let underline = source[range.clone()].trim_end().rfind('\n');
                let underline = underline.map_or(range.end, |at| range.start + at);
                edits.extend(as_written(source, underline..range.end));
            }
            Event::Start(Tag::List(_)) if range.start >= literal => {
                edits.extend(apart(source, literal, range.start));
                lists.retain(|end| *end > range.start);
                lists.push(range.end);
                numbers.resize_with(numbers.len().max(lists.len()), Numbers::default);
            }
            Event::Start(Tag::Item) if range.start >= literal => {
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
            Event::Start(Tag::Link {
                link_type: LinkType::Inline,
                dest_url,
                ..
            }) if WEB.iter().any(|w| dest_url.starts_with(w)) => {}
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
                edits.extend(loose_marks(source, text, writing).map(escape));
            }
            _ => {}
        }
    }
    edits.sort_by_key(|edit| edit.range.start);
    edits.dedup();
    let line = line_start(source, source.len());
    let last = source[line..].trim();
    let is_fence = !last.is_empty() && last.chars().all(|c| matches!(c, '`' | '~'));
    let next = numbers.first().and_then(|numbers| numbers.next);
    if writing && (is_fence || line >= done && may_become_a_block(last, next)) {
        edits.retain(|edit| edit.range.end < line);
        edits.push(InputEdit::delete(line..source.len()));
    }
    edits
}

fn with_bold_closed(source: &str) -> String {
    let mut text = source.to_string();
    for (at, _) in source.match_indices("**") {
        let after = source[at + 2..].chars().next();
        let after = after.filter(|c| c.is_alphanumeric());
        if let Some(letter) = after.filter(|_| source[..at].ends_with(CLOSING)) {
            let end = at + 2 + letter.len_utf8();
            text.replace_range(at + 2..end, SAME_SIZE_MARKS[letter.len_utf8() - 1]);
        }
    }
    text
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

fn apart(source: &str, before: usize, block: usize) -> Option<InputEdit> {
    let gap = source.get(before..block)?;
    let edit = InputEdit::insert(line_start(source, block), "\n");
    (before > 0 && gap.trim().is_empty()).then_some(edit)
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

fn quote_marks(source: &str, range: Range<usize>) -> impl Iterator<Item = usize> {
    let lines = source[range.start..].split_inclusive('\n');
    let lines = lines.scan(range.start, |at, line| {
        Some((std::mem::replace(at, *at + line.len()), line))
    });
    let marks = lines.map(|(at, line)| (at, at + line.len() - line.trim_start().len()));
    marks
        .take_while(move |(at, mark)| *at < range.end || source[*mark..].starts_with('>'))
        .filter(|(_, mark)| source[*mark..].starts_with('>'))
        .map(|(_, mark)| mark)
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
        Some('\\' | '*' | '_' | '`' | '[') => Vec::new(),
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
            '|' | '~' | '&' | '$' => true,
            '`' => !writing,
            '*' | '_' => !writing || is_stray(source, at),
            '[' if writing => {
                source[..at].ends_with('!') || TASKS.iter().any(|t| source[at..].starts_with(t))
            }
            '[' => true,
            '.' => source[line_start(source, at)..at]
                .trim()
                .parse::<u64>()
                .is_ok(),
            _ => false,
        })
        .map(|(at, _)| at)
}

fn may_become_a_block(line: &str, next: Option<u64>) -> bool {
    let number = line.trim_end_matches(['.', ')']).parse::<u64>().ok();
    let is_next = number.is_some_and(|number| number == 1 || next == Some(number));
    let is_marked = number.is_some() && line.ends_with(['.', ')']);
    let is_mark = !line.is_empty() && line.chars().all(|c| "-+*_=#>|".contains(c));
    is_mark || is_marked || is_next
}

fn language(source: &str, fence: usize) -> Range<usize> {
    let line = source[fence..].lines().next().unwrap_or_default();
    let marks = line.len() - line.trim_start_matches(['`', '~']).len();
    fence + marks..fence + line.len()
}
