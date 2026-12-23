use std::ops::Range;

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

fn contains_file_scheme(bytes: &[u8]) -> bool {
    bytes
        .windows(7)
        .any(|w| w[0].eq_ignore_ascii_case(&b'f') && w.eq_ignore_ascii_case(b"file://"))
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
}
