use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Image,
    Video,
    Audio,
    Pdf,
}

impl MediaKind {
    pub fn from_extension(name_or_path: &str) -> Option<Self> {
        let base = name_or_path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(name_or_path);
        let (_, ext) = base.rsplit_once('.')?;
        match ext.to_ascii_lowercase().as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "avif" | "heic" | "heif" => {
                Some(Self::Image)
            }
            "mp4" | "webm" | "mov" | "m4v" | "mkv" | "avi" => Some(Self::Video),
            "mp3" | "m4a" | "wav" | "ogg" | "flac" | "aac" => Some(Self::Audio),
            "pdf" => Some(Self::Pdf),
            _ => None,
        }
    }

    pub fn classify(name_or_path: &str, mime: &str) -> Option<Self> {
        let essence = mime
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if essence.starts_with("image/") && essence != "image/tiff" {
            return Some(Self::Image);
        }
        if essence.starts_with("video/") {
            return Some(Self::Video);
        }
        if essence.starts_with("audio/") {
            return Some(Self::Audio);
        }
        if essence == "application/pdf" {
            return Some(Self::Pdf);
        }
        Self::from_extension(name_or_path)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileTarget {
    pub path: String,
    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
}

impl FileTarget {
    pub fn file_name(&self) -> &str {
        self.path
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or(&self.path)
    }

    pub fn media_kind(&self) -> Option<MediaKind> {
        MediaKind::from_extension(&self.path)
    }

    pub fn is_media(&self) -> bool {
        self.media_kind().is_some()
    }

    pub fn line_badge(&self) -> Option<String> {
        match (self.line_start, self.line_end) {
            (Some(start), Some(end)) if end > start => Some(format!("L{start}-L{end}")),
            (Some(start), _) => Some(format!("L{start}")),
            (None, _) => None,
        }
    }

    pub fn display_label(&self) -> String {
        let name = self.file_name();
        match (self.line_start, self.line_end) {
            (Some(start), Some(end)) if end > start => format!("{name}:{start}-{end}"),
            (Some(start), _) => format!("{name}:{start}"),
            (None, _) => name.to_owned(),
        }
    }

    pub fn tooltip(&self) -> String {
        match self.line_badge() {
            Some(badge) => format!("{}#{badge}", self.path),
            None => self.path.clone(),
        }
    }

    pub fn canonical_url(&self) -> String {
        let mut out = String::from("file://");
        for byte in self.path.bytes() {
            let safe = byte.is_ascii_alphanumeric()
                || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~' | b':' | b'@');
            if safe {
                out.push(byte as char);
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
        if let Some(badge) = self.line_badge() {
            out.push('#');
            out.push_str(&badge);
        }
        out
    }

    pub fn contains_line(&self, line: usize) -> bool {
        match (self.line_start, self.line_end) {
            (Some(start), Some(end)) => line >= start && line <= end,
            (Some(start), None) => line == start,
            (None, _) => false,
        }
    }
}

fn strip_scheme(url: &str) -> Option<&str> {
    let prefix = url.get(..7)?;
    if !prefix.eq_ignore_ascii_case("file://") {
        return None;
    }
    let rest = &url[7..];
    if let Some(host) = rest.get(..10)
        && host.eq_ignore_ascii_case("localhost/")
    {
        return Some(&rest[9..]);
    }
    Some(rest)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

fn parse_line_number(raw: &str) -> Option<usize> {
    let digits = raw
        .strip_prefix('L')
        .or_else(|| raw.strip_prefix('l'))
        .unwrap_or(raw);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<usize>().ok().filter(|&n| n > 0)
}

fn parse_line_range(fragment: &str) -> (Option<usize>, Option<usize>) {
    let trimmed = fragment.trim();
    if trimmed.is_empty() {
        return (None, None);
    }
    let (first, second) = match trimmed.split_once('-') {
        Some((a, b)) => (a, Some(b)),
        None => (trimmed, None),
    };
    let Some(start) = parse_line_number(first) else {
        return (None, None);
    };
    let Some(end_raw) = second else {
        return (Some(start), None);
    };
    let Some(end) = parse_line_number(end_raw) else {
        return (Some(start), None);
    };
    if end < start {
        (Some(end), Some(start))
    } else if end == start {
        (Some(start), None)
    } else {
        (Some(start), Some(end))
    }
}

pub fn parse_file_url(url: &str) -> Option<FileTarget> {
    let rest = strip_scheme(url.trim())?;
    let (before_frag, fragment) = match rest.split_once('#') {
        Some((path, frag)) => (path, Some(frag)),
        None => (rest, None),
    };
    let path_raw = before_frag
        .split_once('?')
        .map_or(before_frag, |(path, _)| path);
    if !path_raw.starts_with('/') {
        return None;
    }
    let decoded = percent_decode(path_raw)?;
    if decoded.is_empty() || !decoded.starts_with('/') || decoded.contains('\0') {
        return None;
    }
    let (line_start, line_end) = fragment.map(parse_line_range).unwrap_or((None, None));
    Some(FileTarget {
        path: decoded,
        line_start,
        line_end,
    })
}

pub fn escape_markdown_label(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    for ch in label.chars() {
        if matches!(ch, '\\' | '[' | ']' | '*' | '_' | '`' | '~') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

pub fn contains_file_scheme(bytes: &[u8]) -> bool {
    bytes
        .windows(7)
        .any(|w| w[0].eq_ignore_ascii_case(&b'f') && w.eq_ignore_ascii_case(b"file://"))
}

pub fn contains_inline_media_candidate(bytes: &[u8]) -> bool {
    contains_file_scheme(bytes) || bytes.windows(2).any(|w| w == b"![")
}

pub fn parse_remote_image_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return None;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    parsed.host_str().filter(|h| !h.is_empty())?;
    Some(parsed.as_str().to_owned())
}

pub fn parse_local_media_path(raw: &str) -> Option<FileTarget> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('/') || trimmed.starts_with("//") || trimmed.contains('\0') {
        return None;
    }
    let decoded = percent_decode(trimmed)?;
    if !decoded.starts_with('/') || decoded.starts_with("//") || decoded.contains('\0') {
        return None;
    }
    MediaKind::from_extension(&decoded)?;
    Some(FileTarget {
        path: decoded,
        line_start: None,
        line_end: None,
    })
}

pub fn remote_image_label(url: &str) -> &str {
    let without_frag = url.split_once('#').map_or(url, |(a, _)| a);
    let without_query = without_frag
        .split_once('?')
        .map_or(without_frag, |(a, _)| a);
    if let Some(after_scheme) = without_query.split_once("://").map(|(_, rest)| rest) {
        if let Some((_, path)) = after_scheme.split_once('/')
            && let Some(seg) = path
                .trim_end_matches('/')
                .rsplit('/')
                .find(|s| !s.is_empty())
        {
            return seg;
        }
        let host = after_scheme.split('/').next().unwrap_or("");
        if !host.is_empty() {
            return host;
        }
    }
    "image"
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InlineMediaSource {
    Local(FileTarget),
    Remote(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineFileMedia {
    pub source: InlineMediaSource,
    pub alt: Option<String>,
    pub kind: Option<MediaKind>,
}

impl InlineFileMedia {
    pub fn local(target: FileTarget, alt: Option<String>, kind: Option<MediaKind>) -> Self {
        Self {
            source: InlineMediaSource::Local(target),
            alt,
            kind,
        }
    }

    pub fn remote(url: String, alt: Option<String>) -> Self {
        Self {
            source: InlineMediaSource::Remote(url),
            alt,
            kind: Some(MediaKind::Image),
        }
    }

    pub fn local_target(&self) -> Option<&FileTarget> {
        match &self.source {
            InlineMediaSource::Local(target) => Some(target),
            InlineMediaSource::Remote(_) => None,
        }
    }

    pub fn remote_url(&self) -> Option<&str> {
        match &self.source {
            InlineMediaSource::Remote(url) => Some(url.as_str()),
            InlineMediaSource::Local(_) => None,
        }
    }

    pub fn dedupe_key(&self) -> &str {
        match &self.source {
            InlineMediaSource::Local(target) => target.path.as_str(),
            InlineMediaSource::Remote(url) => url.as_str(),
        }
    }

    pub fn display_name(&self) -> &str {
        self.alt
            .as_deref()
            .map(str::trim)
            .filter(|alt| {
                if alt.is_empty() {
                    return false;
                }
                let lower = alt.to_ascii_lowercase();
                !lower.starts_with("file://")
                    && !lower.starts_with("https://")
                    && !lower.starts_with("http://")
            })
            .unwrap_or_else(|| match &self.source {
                InlineMediaSource::Local(target) => target.file_name(),
                InlineMediaSource::Remote(url) => remote_image_label(url),
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProsePart {
    Markdown(String),
    Media(Vec<InlineFileMedia>),
}

const PROSE_PARTS_CACHE_LIMIT: usize = 512;

thread_local! {
    static PROSE_PARTS_CACHE: RefCell<HashMap<String, Rc<[ProsePart]>>> =
        RefCell::new(HashMap::new());
}

pub fn extract_prose_parts(source: &str) -> Rc<[ProsePart]> {
    if source.is_empty() || !contains_inline_media_candidate(source.as_bytes()) {
        return Rc::from([ProsePart::Markdown(source.to_owned())]);
    }
    if let Some(hit) = PROSE_PARTS_CACHE.with(|cache| cache.borrow().get(source).cloned()) {
        return hit;
    }
    let parts: Rc<[ProsePart]> = split_prose_parts(source).into();
    PROSE_PARTS_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if map.len() >= PROSE_PARTS_CACHE_LIMIT {
            map.clear();
        }
        map.insert(source.to_owned(), parts.clone());
    });
    parts
}

pub fn extract_file_media(source: &str) -> Vec<InlineFileMedia> {
    if source.is_empty() || !contains_inline_media_candidate(source.as_bytes()) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for part in extract_prose_parts(source).iter() {
        if let ProsePart::Media(items) = part {
            out.extend(items.iter().cloned());
        }
    }
    out
}

fn strip_up_to_3_spaces(line: &str) -> Option<&str> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i] == b' ' {
        i += 1;
        if i > 3 {
            return None;
        }
    }
    if bytes.get(i) == Some(&b'\t') {
        return None;
    }
    Some(&line[i..])
}

fn fence_open(line: &str) -> Option<(char, usize)> {
    let trimmed = strip_up_to_3_spaces(line)?;
    let ch = trimmed.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|c| *c == ch).count();
    (count >= 3).then_some((ch, count))
}

fn fence_close(line: &str, open: (char, usize)) -> bool {
    let Some(trimmed) = strip_up_to_3_spaces(line).map(str::trim_end) else {
        return false;
    };
    trimmed.chars().count() >= open.1 && trimmed.chars().all(|c| c == open.0)
}

struct ParsedMdRef {
    end: usize,
    alt: String,
    source: InlineMediaSource,
    kind: Option<MediaKind>,
}

fn parse_md_ref(line: &str, start: usize) -> Option<ParsedMdRef> {
    let bytes = line.as_bytes();
    let is_image = bytes.get(start) == Some(&b'!');
    let bracket = if is_image { start + 1 } else { start };
    if bytes.get(bracket) != Some(&b'[') {
        return None;
    }
    let mut i = bracket + 1;
    let mut depth = 0usize;
    let label_end = loop {
        if i >= bytes.len() {
            return None;
        }
        match bytes[i] {
            b'\\' => i += 2,
            b'[' => {
                depth += 1;
                i += 1;
            }
            b']' => {
                if depth == 0 {
                    break i;
                }
                depth -= 1;
                i += 1;
            }
            _ => i += 1,
        }
    };
    if bytes.get(label_end + 1) != Some(&b'(') {
        return None;
    }
    let mut url_start = label_end + 2;
    while url_start < bytes.len() && bytes[url_start].is_ascii_whitespace() {
        url_start += 1;
    }
    let angle = bytes.get(url_start) == Some(&b'<');
    if angle {
        url_start += 1;
    }
    let mut j = url_start;
    let mut parens = 0usize;
    let url_end = loop {
        if j >= bytes.len() {
            return None;
        }
        let b = bytes[j];
        if angle {
            if b == b'>' {
                break j;
            }
            if b == b'\n' {
                return None;
            }
            j += 1;
        } else if b == b'(' {
            parens += 1;
            j += 1;
        } else if b == b')' {
            if parens == 0 {
                break j;
            }
            parens -= 1;
            j += 1;
        } else if b.is_ascii_whitespace() {
            break j;
        } else {
            j += 1;
        }
    };
    let raw_url = &line[url_start..url_end];
    let (source, kind) = if let Some(target) = parse_file_url(raw_url) {
        let kind = target.media_kind();
        (InlineMediaSource::Local(target), kind)
    } else if is_image && let Some(remote) = parse_remote_image_url(raw_url) {
        (InlineMediaSource::Remote(remote), Some(MediaKind::Image))
    } else if is_image && let Some(target) = parse_local_media_path(raw_url) {
        let kind = target.media_kind();
        (InlineMediaSource::Local(target), kind)
    } else {
        return None;
    };

    let mut close = if angle { url_end + 1 } else { url_end };
    while close < bytes.len() && bytes[close] != b')' {
        if bytes[close] == b'\\' {
            close += 2;
            continue;
        }
        close += 1;
    }
    if bytes.get(close) != Some(&b')') {
        return None;
    }
    let alt = line[bracket + 1..label_end].trim().to_owned();
    Some(ParsedMdRef {
        end: close + 1,
        alt,
        source,
        kind,
    })
}

fn scan_line_media(line: &str, seen: &mut HashSet<String>) -> (String, Vec<InlineFileMedia>, bool) {
    let bytes = line.as_bytes();
    if !contains_inline_media_candidate(bytes) {
        return (line.to_owned(), Vec::new(), false);
    }
    let mut rewritten = String::with_capacity(line.len());
    let mut media = Vec::new();
    let mut has_non_image_content = false;
    let mut i = 0usize;
    let mut in_code = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'`' {
            let ticks = bytes[i..].iter().take_while(|&&b| b == b'`').count();
            if in_code == 0 {
                in_code = ticks;
            } else if in_code == ticks {
                in_code = 0;
            }
            rewritten.push_str(&line[i..i + ticks]);
            has_non_image_content = true;
            i += ticks;
            continue;
        }
        if in_code > 0 {
            let ch = line[i..].chars().next().unwrap();
            rewritten.push(ch);
            has_non_image_content = true;
            i += ch.len_utf8();
            continue;
        }
        if bytes[i] == b'!'
            && bytes.get(i + 1) == Some(&b'[')
            && let Some(parsed) = parse_md_ref(line, i)
        {
            let alt = (!parsed.alt.is_empty()).then_some(parsed.alt.clone());
            let item = InlineFileMedia {
                source: parsed.source,
                alt,
                kind: parsed.kind,
            };
            let label = item.display_name().to_owned();
            let link_url = match &item.source {
                InlineMediaSource::Local(target) => target.canonical_url(),
                InlineMediaSource::Remote(url) => url.clone(),
            };
            if seen.insert(item.dedupe_key().to_owned()) {
                media.push(item);
            }
            if link_url.contains('(') || link_url.contains(')') {
                rewritten.push_str(&format!(
                    "[{}](<{}>)",
                    escape_markdown_label(&label),
                    link_url
                ));
            } else {
                rewritten.push_str(&format!(
                    "[{}]({})",
                    escape_markdown_label(&label),
                    link_url
                ));
            }
            i = parsed.end;
            continue;
        }
        if bytes[i] == b'['
            && let Some(parsed) = parse_md_ref(line, i)
        {
            if let Some(kind) = parsed.kind
                && let InlineMediaSource::Local(target) = parsed.source
                && seen.insert(target.path.clone())
            {
                let alt = (!parsed.alt.is_empty()).then_some(parsed.alt.clone());
                media.push(InlineFileMedia::local(target, alt, Some(kind)));
            }
            rewritten.push_str(&line[i..parsed.end]);
            has_non_image_content = true;
            i = parsed.end;
            continue;
        }
        if bytes[i] == b'<'
            && let Some(rel_end) = line[i + 1..].find('>')
        {
            let inner = &line[i + 1..i + 1 + rel_end];
            if !inner.chars().any(char::is_whitespace)
                && let Some(target) = parse_file_url(inner)
            {
                if let Some(kind) = target.media_kind()
                    && seen.insert(target.path.clone())
                {
                    media.push(InlineFileMedia::local(target, None, Some(kind)));
                }
                rewritten.push_str(&line[i..i + 2 + rel_end]);
                has_non_image_content = true;
                i += 2 + rel_end;
                continue;
            }
        }
        if i + 8 <= bytes.len() && bytes[i..i + 7].eq_ignore_ascii_case(b"file://") {
            let prev = line[..i].chars().next_back();
            if !prev.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                let mut end = i + 7;
                let mut parens = 0usize;
                while end < bytes.len() {
                    let Some(ch) = line[end..].chars().next() else {
                        break;
                    };
                    if ch.is_whitespace()
                        || matches!(ch, '<' | '>' | '"' | '\'' | '`' | '[' | ']' | '{' | '}')
                    {
                        break;
                    }
                    if ch == '(' {
                        parens += 1;
                    } else if ch == ')' {
                        if parens == 0 {
                            break;
                        }
                        parens -= 1;
                    }
                    end += ch.len_utf8();
                }
                while end > i + 7 {
                    let Some(last) = line[i..end].chars().next_back() else {
                        break;
                    };
                    if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '…' | '»') {
                        end -= last.len_utf8();
                    } else {
                        break;
                    }
                }
                if let Some(target) = parse_file_url(&line[i..end]) {
                    if let Some(kind) = target.media_kind()
                        && seen.insert(target.path.clone())
                    {
                        media.push(InlineFileMedia::local(target, None, Some(kind)));
                    }
                    rewritten.push_str(&line[i..end]);
                    has_non_image_content = true;
                    i = end;
                    continue;
                }
            }
        }
        let ch = line[i..].chars().next().unwrap();
        if !ch.is_whitespace() {
            has_non_image_content = true;
        }
        rewritten.push(ch);
        i += ch.len_utf8();
    }

    let standalone_images = !has_non_image_content && !media.is_empty();
    (rewritten, media, standalone_images)
}

fn split_prose_parts(source: &str) -> Vec<ProsePart> {
    let mut parts: Vec<ProsePart> = Vec::new();
    let mut md_buf = String::new();
    let mut pending_media: Vec<InlineFileMedia> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut fence: Option<(char, usize)> = None;

    let flush_md = |parts: &mut Vec<ProsePart>, buf: &mut String| {
        let trimmed = buf.trim_matches('\n');
        if !trimmed.is_empty() {
            parts.push(ProsePart::Markdown(trimmed.to_owned()));
        }
        buf.clear();
    };
    let flush_media = |parts: &mut Vec<ProsePart>, media: &mut Vec<InlineFileMedia>| {
        if media.is_empty() {
            return;
        }
        if let Some(ProsePart::Media(prev)) = parts.last_mut() {
            prev.append(media);
        } else {
            parts.push(ProsePart::Media(std::mem::take(media)));
        }
    };

    for line in source.split('\n') {
        if let Some(open) = fence {
            if !md_buf.is_empty() {
                md_buf.push('\n');
            }
            md_buf.push_str(line);
            if fence_close(line, open) {
                fence = None;
            }
            continue;
        }
        if let Some(open) = fence_open(line) {
            fence = Some(open);
            if !md_buf.is_empty() {
                md_buf.push('\n');
            }
            md_buf.push_str(line);
            continue;
        }
        if line.trim().is_empty() {
            if !pending_media.is_empty() {
                flush_md(&mut parts, &mut md_buf);
                flush_media(&mut parts, &mut pending_media);
            } else if !md_buf.is_empty() {
                md_buf.push('\n');
            }
            continue;
        }
        let (rewritten, mut line_media, standalone_images) = scan_line_media(line, &mut seen_paths);
        if standalone_images {
            flush_md(&mut parts, &mut md_buf);
            pending_media.append(&mut line_media);
            flush_media(&mut parts, &mut pending_media);
        } else {
            if !md_buf.is_empty() {
                md_buf.push('\n');
            }
            md_buf.push_str(&rewritten);
            pending_media.append(&mut line_media);
        }
    }

    flush_md(&mut parts, &mut md_buf);
    flush_media(&mut parts, &mut pending_media);
    if parts.is_empty() {
        parts.push(ProsePart::Markdown(String::new()));
    }
    parts
}

pub fn find_bare_file_urls(input: &str) -> Vec<(Range<usize>, FileTarget)> {
    let bytes = input.as_bytes();
    if bytes.len() < 8 || !contains_file_scheme(bytes) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut at = 0usize;
    while at + 8 <= bytes.len() {
        let is_scheme = bytes[at..at + 7].eq_ignore_ascii_case(b"file://");
        if !is_scheme {
            at += 1;
            continue;
        }
        let prev = input[..at].chars().next_back();
        if prev.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            at += 7;
            continue;
        }
        let mut end = at + 7;
        let mut parens = 0usize;
        while end < bytes.len() {
            let Some(ch) = input[end..].chars().next() else {
                break;
            };
            if ch.is_whitespace()
                || matches!(ch, '<' | '>' | '"' | '\'' | '`' | '[' | ']' | '{' | '}')
            {
                break;
            }
            if ch == '(' {
                parens += 1;
            } else if ch == ')' {
                if parens == 0 {
                    break;
                }
                parens -= 1;
            }
            end += ch.len_utf8();
        }
        while end > at + 7 {
            let Some(last) = input[at..end].chars().next_back() else {
                break;
            };
            if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '…' | '»') {
                end -= last.len_utf8();
            } else {
                break;
            }
        }
        if let Some(target) = parse_file_url(&input[at..end]) {
            out.push((at..end, target));
            at = end;
        } else {
            at += 7;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_file_urls_and_line_ranges() {
        let plain = parse_file_url("file:///home/fernando/project/tree.rs").unwrap();
        assert_eq!(plain.path, "/home/fernando/project/tree.rs");
        assert_eq!(plain.line_start, None);
        assert_eq!(plain.line_end, None);
        assert_eq!(plain.file_name(), "tree.rs");
        assert_eq!(plain.line_badge(), None);
        assert_eq!(plain.display_label(), "tree.rs");
        assert_eq!(plain.tooltip(), "/home/fernando/project/tree.rs");

        let single = parse_file_url("file:///home/fernando/session.rs#L547").unwrap();
        assert_eq!(single.line_start, Some(547));
        assert_eq!(single.line_end, None);
        assert_eq!(single.line_badge().as_deref(), Some("L547"));
        assert_eq!(single.display_label(), "session.rs:547");
        assert_eq!(single.tooltip(), "/home/fernando/session.rs#L547");
        assert!(single.contains_line(547));
        assert!(!single.contains_line(548));

        let range = parse_file_url("file:///home/fernando/session.rs#L547-L553").unwrap();
        assert_eq!(range.line_start, Some(547));
        assert_eq!(range.line_end, Some(553));
        assert_eq!(range.line_badge().as_deref(), Some("L547-L553"));
        assert_eq!(range.display_label(), "session.rs:547-553");
        assert_eq!(range.tooltip(), "/home/fernando/session.rs#L547-L553");
        assert!(range.contains_line(550));
        assert!(!range.contains_line(554));

        let numeric = parse_file_url("file:///home/fernando/a.rs#L12-20").unwrap();
        assert_eq!((numeric.line_start, numeric.line_end), (Some(12), Some(20)));

        let reversed = parse_file_url("file:///home/fernando/a.rs#L20-L12").unwrap();
        assert_eq!(
            (reversed.line_start, reversed.line_end),
            (Some(12), Some(20))
        );

        let same = parse_file_url("file:///home/fernando/a.rs#L12-L12").unwrap();
        assert_eq!((same.line_start, same.line_end), (Some(12), None));
    }

    #[test]
    fn decodes_percent_encoded_and_localhost_paths() {
        let encoded =
            parse_file_url("file:///home/fernando/My%20Files/dise%C3%B1o%20final.rs#L4").unwrap();
        assert_eq!(encoded.path, "/home/fernando/My Files/diseño final.rs");
        assert_eq!(encoded.file_name(), "diseño final.rs");
        assert_eq!(encoded.line_start, Some(4));

        let localhost = parse_file_url("file://localhost/Users/fer/main.swift#L9").unwrap();
        assert_eq!(localhost.path, "/Users/fer/main.swift");
        assert_eq!(localhost.line_start, Some(9));

        let spaces = parse_file_url("file:///home/fer/my file.rs#L2").unwrap();
        assert_eq!(spaces.path, "/home/fer/my file.rs");
        assert_eq!(spaces.canonical_url(), "file:///home/fer/my%20file.rs#L2");
    }

    #[test]
    fn rejects_invalid_or_relative_file_urls() {
        for bad in [
            "",
            "https://example.com/a.rs",
            "file://",
            "file://relative/path.rs",
            "file://example.com/path.rs",
            "file:///bad%00path.rs",
        ] {
            assert_eq!(parse_file_url(bad), None, "{bad}");
        }
    }

    #[test]
    fn finds_bare_file_urls_with_punctuation_and_parens() {
        let text = "Revisa (file:///home/fer/a.rs#L10-L15) y file:///home/fer/b.rs.";
        let found = find_bare_file_urls(text);
        assert_eq!(found.len(), 2);
        assert_eq!(&text[found[0].0.clone()], "file:///home/fer/a.rs#L10-L15");
        assert_eq!(found[0].1.display_label(), "a.rs:10-15");
        assert_eq!(&text[found[1].0.clone()], "file:///home/fer/b.rs");
        assert_eq!(found[1].1.display_label(), "b.rs");
    }

    #[test]
    fn classifies_supported_media_extensions_and_mimes() {
        for (name, expected) in [
            ("contact-sheet.png", Some(MediaKind::Image)),
            ("photo.JPG", Some(MediaKind::Image)),
            ("anim.gif", Some(MediaKind::Image)),
            ("logo.svg", Some(MediaKind::Image)),
            ("hero.webp", Some(MediaKind::Image)),
            ("demo.mp4", Some(MediaKind::Video)),
            ("clip.webm", Some(MediaKind::Video)),
            ("note.mp3", Some(MediaKind::Audio)),
            ("voice.m4a", Some(MediaKind::Audio)),
            ("sound.wav", Some(MediaKind::Audio)),
            ("spec.pdf", Some(MediaKind::Pdf)),
            ("main.rs", None),
            ("archive.zip", None),
        ] {
            assert_eq!(MediaKind::from_extension(name), expected, "{name}");
        }
        assert_eq!(
            MediaKind::classify("blob", "audio/mpeg"),
            Some(MediaKind::Audio)
        );
        assert_eq!(
            MediaKind::classify("blob", "application/pdf"),
            Some(MediaKind::Pdf)
        );
    }

    #[test]
    fn extracts_inline_file_and_remote_web_media_without_touching_code_or_links() {
        let md = "Aquí va la hoja:\n![](file:///home/fernando/mockups/sheet.png)\nMira [demo.mp4](file:///home/fernando/demo.mp4) y `![](file:///home/fernando/ignored.png)` y `![web](https://ignored.example/x.png)`.\n\n### Colony Flow · [App Store](https://apps.apple.com/us/app/id1)\n![Colony 1](https://cdn.example.com/1.png/600x900bb.jpg)\n![Colony 2](https://cdn.example.com/2.png/600x900bb.jpg)\n![rel](relative.png)";
        let parts = extract_prose_parts(md);
        assert_eq!(parts.len(), 7);
        assert_eq!(parts[0], ProsePart::Markdown("Aquí va la hoja:".into()));
        let ProsePart::Media(first_media) = &parts[1] else {
            panic!("expected media: {:?}", parts[1]);
        };
        assert_eq!(first_media.len(), 1);
        assert_eq!(
            first_media[0].local_target().map(|t| t.path.as_str()),
            Some("/home/fernando/mockups/sheet.png")
        );
        assert_eq!(first_media[0].kind, Some(MediaKind::Image));
        let ProsePart::Media(second_media) = &parts[3] else {
            panic!("expected media: {:?}", parts[3]);
        };
        assert_eq!(second_media.len(), 1);
        assert_eq!(
            second_media[0].local_target().map(|t| t.path.as_str()),
            Some("/home/fernando/demo.mp4")
        );
        assert_eq!(second_media[0].kind, Some(MediaKind::Video));
        assert_eq!(
            parts[4],
            ProsePart::Markdown(
                "### Colony Flow · [App Store](https://apps.apple.com/us/app/id1)".into()
            )
        );
        let ProsePart::Media(web_media) = &parts[5] else {
            panic!("expected remote media: {:?}", parts[5]);
        };
        assert_eq!(web_media.len(), 2);
        assert_eq!(
            web_media[0].remote_url(),
            Some("https://cdn.example.com/1.png/600x900bb.jpg")
        );
        assert_eq!(web_media[0].display_name(), "Colony 1");
        assert_eq!(web_media[0].kind, Some(MediaKind::Image));
        assert_eq!(
            web_media[1].remote_url(),
            Some("https://cdn.example.com/2.png/600x900bb.jpg")
        );
        assert_eq!(web_media[1].display_name(), "Colony 2");
        assert_eq!(parts[6], ProsePart::Markdown("![rel](relative.png)".into()));

        assert_eq!(
            parse_remote_image_url("HTTPS://Example.COM/img.png").as_deref(),
            Some("https://example.com/img.png")
        );
        assert_eq!(
            parse_remote_image_url("https://user:pass@example.com/a.png"),
            None
        );
        assert_eq!(parse_local_media_path("/%2Fevil.com/x.png"), None);
    }
}
