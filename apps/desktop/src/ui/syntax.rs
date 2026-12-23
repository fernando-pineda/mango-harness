use std::path::Path;

use rune::{Color, Span};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Rust,
    TypeScript,
    JavaScript,
    Python,
    Json,
    Toml,
    Sql,
    Yaml,
    Markdown,
    Shell,
    Swift,
    Go,
    C,
    Css,
    Html,
    Plain,
}

impl Language {
    pub fn from_path(path: &str) -> Self {
        let p = Path::new(path);
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(
            name.as_str(),
            "makefile" | "dockerfile" | ".bashrc" | ".zshrc" | ".profile"
        ) {
            return Self::Shell;
        }
        if name == "cargo.lock" {
            return Self::Toml;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "rs" => Self::Rust,
            "ts" | "tsx" | "mts" | "cts" => Self::TypeScript,
            "js" | "jsx" | "mjs" | "cjs" => Self::JavaScript,
            "py" | "pyi" | "pyw" => Self::Python,
            "json" | "jsonc" | "jsonl" => Self::Json,
            "toml" => Self::Toml,
            "sql" => Self::Sql,
            "yaml" | "yml" => Self::Yaml,
            "md" | "mdx" | "markdown" => Self::Markdown,
            "sh" | "bash" | "zsh" | "fish" | "env" => Self::Shell,
            "swift" => Self::Swift,
            "go" => Self::Go,
            "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hxx" => Self::C,
            "css" | "scss" | "less" => Self::Css,
            "html" | "htm" | "xml" | "svg" => Self::Html,
            _ => Self::Plain,
        }
    }

    pub fn label(self) -> Option<&'static str> {
        match self {
            Self::Rust => Some("Rust"),
            Self::TypeScript => Some("TypeScript"),
            Self::JavaScript => Some("JavaScript"),
            Self::Python => Some("Python"),
            Self::Json => Some("JSON"),
            Self::Toml => Some("TOML"),
            Self::Sql => Some("SQL"),
            Self::Yaml => Some("YAML"),
            Self::Markdown => Some("Markdown"),
            Self::Shell => Some("Shell"),
            Self::Swift => Some("Swift"),
            Self::Go => Some("Go"),
            Self::C => Some("C/C++"),
            Self::Css => Some("CSS"),
            Self::Html => Some("HTML"),
            Self::Plain => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Keyword,
    Type,
    Function,
    String,
    Number,
    Comment,
    Property,
    Punctuation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub start: u32,
    pub end: u32,
    pub kind: TokenKind,
}

#[derive(Clone, Copy, Debug)]
struct Palette {
    keyword: Color,
    ty: Color,
    function: Color,
    string: Color,
    number: Color,
    comment: Color,
    property: Color,
    punctuation: Color,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            keyword: Color::srgb(0xc586c0),
            ty: Color::srgb(0x4ec9b0),
            function: Color::srgb(0xdcdcaa),
            string: Color::srgb(0xce9178),
            number: Color::srgb(0xb5cea8),
            comment: Color::srgb(0x6a9955),
            property: Color::srgb(0x9cdcfe),
            punctuation: Color::srgb(0x888888),
        }
    } else {
        Palette {
            keyword: Color::srgb(0xaf00db),
            ty: Color::srgb(0x267f99),
            function: Color::srgb(0x795e26),
            string: Color::srgb(0xa31515),
            number: Color::srgb(0x098658),
            comment: Color::srgb(0x008000),
            property: Color::srgb(0x0451a5),
            punctuation: Color::srgb(0x6e7781),
        }
    }
}

pub fn tokens_to_spans(tokens: &[Token], dark: bool) -> Vec<Span> {
    let p = palette(dark);
    tokens
        .iter()
        .map(|tok| {
            let color = match tok.kind {
                TokenKind::Keyword => p.keyword,
                TokenKind::Type => p.ty,
                TokenKind::Function => p.function,
                TokenKind::String => p.string,
                TokenKind::Number => p.number,
                TokenKind::Comment => p.comment,
                TokenKind::Property => p.property,
                TokenKind::Punctuation => p.punctuation,
            };
            let span = Span::new(tok.start as usize, tok.end as usize).color(color);
            if tok.kind == TokenKind::Comment {
                span.italic()
            } else {
                span
            }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum LineState {
    #[default]
    Normal,
    BlockComment(u8),
    PyTriple(u8),
    MdFence,
}

pub fn tokenize_lines(lang: Language, lines: &[String]) -> Vec<Vec<Token>> {
    let mut state = LineState::Normal;
    lines
        .iter()
        .map(|line| tokenize_line(lang, line, &mut state))
        .collect()
}

fn push(out: &mut Vec<Token>, start: usize, end: usize, kind: TokenKind) {
    if start < end
        && let (Ok(s), Ok(e)) = (u32::try_from(start), u32::try_from(end))
    {
        out.push(Token {
            start: s,
            end: e,
            kind,
        });
    }
}

fn tokenize_line(lang: Language, line: &str, state: &mut LineState) -> Vec<Token> {
    match lang {
        Language::Plain => Vec::new(),
        Language::Markdown => tokenize_markdown(line, state),
        Language::Json => tokenize_json(line),
        Language::Toml => tokenize_toml(line),
        Language::Yaml => tokenize_yaml(line),
        Language::Python => tokenize_python(line, state),
        Language::Shell => tokenize_shell(line),
        Language::Sql => tokenize_sql(line, state),
        Language::Html => tokenize_html(line, state),
        Language::Css => tokenize_css(line, state),
        Language::Rust
        | Language::TypeScript
        | Language::JavaScript
        | Language::Swift
        | Language::Go
        | Language::C => tokenize_c_like(lang, line, state),
    }
}

fn tokenize_markdown(line: &str, state: &mut LineState) -> Vec<Token> {
    let mut out = Vec::new();
    let trimmed = line.trim_start();
    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        *state = match *state {
            LineState::MdFence => LineState::Normal,
            _ => LineState::MdFence,
        };
        push(&mut out, 0, line.len(), TokenKind::Comment);
        return out;
    }
    if *state == LineState::MdFence {
        push(&mut out, 0, line.len(), TokenKind::String);
        return out;
    }
    if trimmed.starts_with('#') {
        push(&mut out, 0, line.len(), TokenKind::Keyword);
        return out;
    }
    if trimmed.starts_with('>') {
        push(&mut out, 0, line.len(), TokenKind::Comment);
        return out;
    }
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != b'`' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            push(&mut out, start, i, TokenKind::String);
        } else if bytes[i] == b'[' {
            let start = i;
            if let Some(close) = line[i..].find(']') {
                let end = i + close + 1;
                push(&mut out, start, end, TokenKind::Property);
                i = end;
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out
}

fn tokenize_json(line: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            push(&mut out, i, bytes.len(), TokenKind::Comment);
            break;
        }
        if bytes[i] == b'"' {
            let start = i;
            i = scan_quoted(bytes, i, b'"');
            let mut look = i;
            while look < bytes.len() && bytes[look].is_ascii_whitespace() {
                look += 1;
            }
            let kind = if bytes.get(look) == Some(&b':') {
                TokenKind::Property
            } else {
                TokenKind::String
            };
            push(&mut out, start, i, kind);
        } else if bytes[i].is_ascii_digit()
            || (bytes[i] == b'-' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            let start = i;
            i = scan_number(bytes, i);
            push(&mut out, start, i, TokenKind::Number);
        } else if bytes[i].is_ascii_alphabetic() {
            let start = i;
            i = scan_ident(bytes, i);
            let word = &line[start..i];
            if matches!(word, "true" | "false" | "null") {
                push(&mut out, start, i, TokenKind::Keyword);
            }
        } else if matches!(bytes[i], b'{' | b'}' | b'[' | b']' | b':' | b',') {
            push(&mut out, i, i + 1, TokenKind::Punctuation);
            i += 1;
        } else {
            i += 1;
        }
    }
    out
}

fn tokenize_toml(line: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let trimmed = line.trim_start();
    let lead = line.len() - trimmed.len();
    if trimmed.starts_with('#') {
        push(&mut out, lead, line.len(), TokenKind::Comment);
        return out;
    }
    if trimmed.starts_with('[')
        && let Some(close) = trimmed.rfind(']')
    {
        push(&mut out, lead, lead + close + 1, TokenKind::Type);
        return out;
    }
    let mut i = lead;
    let mut seen_eq = false;
    while i < bytes.len() {
        match bytes[i] {
            b'#' => {
                push(&mut out, i, bytes.len(), TokenKind::Comment);
                break;
            }
            b'"' | b'\'' => {
                let start = i;
                let quote = bytes[i];
                i = scan_quoted(bytes, i, quote);
                push(&mut out, start, i, TokenKind::String);
            }
            b'=' => {
                seen_eq = true;
                push(&mut out, i, i + 1, TokenKind::Punctuation);
                i += 1;
            }
            b if !seen_eq && (b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')) => {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-' | b'.'))
                {
                    i += 1;
                }
                push(&mut out, start, i, TokenKind::Property);
            }
            b if seen_eq && b.is_ascii_digit() => {
                let start = i;
                i = scan_number(bytes, i);
                push(&mut out, start, i, TokenKind::Number);
            }
            b if seen_eq && b.is_ascii_alphabetic() => {
                let start = i;
                i = scan_ident(bytes, i);
                let word = &line[start..i];
                if matches!(word, "true" | "false") {
                    push(&mut out, start, i, TokenKind::Keyword);
                }
            }
            _ => i += 1,
        }
    }
    out
}

fn tokenize_yaml(line: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let trimmed = line.trim_start();
    let lead = line.len() - trimmed.len();
    if trimmed.starts_with('#') {
        push(&mut out, lead, line.len(), TokenKind::Comment);
        return out;
    }
    let bytes = line.as_bytes();
    let mut i = lead;
    if trimmed.starts_with("- ") {
        push(&mut out, i, i + 1, TokenKind::Punctuation);
        i += 2;
    }
    if let Some(colon) = line[i..].find(':') {
        let key_end = i + colon;
        let next = bytes.get(key_end + 1);
        if (next.is_none() || next.is_some_and(u8::is_ascii_whitespace))
            && !line[i..key_end].contains('"')
            && !line[i..key_end].contains('\'')
        {
            push(&mut out, i, key_end, TokenKind::Property);
            push(&mut out, key_end, key_end + 1, TokenKind::Punctuation);
            i = key_end + 1;
        }
    }
    while i < bytes.len() {
        match bytes[i] {
            b'#' if i == 0 || bytes[i - 1].is_ascii_whitespace() => {
                push(&mut out, i, bytes.len(), TokenKind::Comment);
                break;
            }
            b'"' | b'\'' => {
                let start = i;
                let q = bytes[i];
                i = scan_quoted(bytes, i, q);
                push(&mut out, start, i, TokenKind::String);
            }
            b if b.is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) => {
                let start = i;
                i = scan_number(bytes, i);
                push(&mut out, start, i, TokenKind::Number);
            }
            b if b.is_ascii_alphabetic() => {
                let start = i;
                i = scan_ident(bytes, i);
                let word = &line[start..i];
                if matches!(word, "true" | "false" | "null" | "yes" | "no") {
                    push(&mut out, start, i, TokenKind::Keyword);
                }
            }
            _ => i += 1,
        }
    }
    out
}

fn tokenize_python(line: &str, state: &mut LineState) -> Vec<Token> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    if let LineState::PyTriple(q) = *state {
        let needle = [q, q, q];
        if let Some(pos) = find_bytes(bytes, &needle) {
            push(&mut out, 0, pos + 3, TokenKind::String);
            i = pos + 3;
            *state = LineState::Normal;
        } else {
            push(&mut out, 0, bytes.len(), TokenKind::String);
            return out;
        }
    }
    while i < bytes.len() {
        match bytes[i] {
            b'#' => {
                push(&mut out, i, bytes.len(), TokenKind::Comment);
                break;
            }
            b'@' => {
                let start = i;
                i += 1;
                while i < bytes.len() && (is_ident_cont(bytes[i]) || bytes[i] == b'.') {
                    i += 1;
                }
                push(&mut out, start, i, TokenKind::Property);
            }
            b'"' | b'\'' => {
                let q = bytes[i];
                let start = i;
                if bytes.get(i + 1) == Some(&q) && bytes.get(i + 2) == Some(&q) {
                    let needle = [q, q, q];
                    if let Some(pos) = find_bytes(&bytes[i + 3..], &needle) {
                        i = i + 3 + pos + 3;
                        push(&mut out, start, i, TokenKind::String);
                    } else {
                        push(&mut out, start, bytes.len(), TokenKind::String);
                        *state = LineState::PyTriple(q);
                        break;
                    }
                } else {
                    i = scan_quoted(bytes, i, q);
                    push(&mut out, start, i, TokenKind::String);
                }
            }
            b if b.is_ascii_digit() => {
                let start = i;
                i = scan_number(bytes, i);
                push(&mut out, start, i, TokenKind::Number);
            }
            b if is_ident_start(b) => {
                let start = i;
                i = scan_ident(bytes, i);
                let word = &line[start..i];
                if is_python_keyword(word) {
                    push(&mut out, start, i, TokenKind::Keyword);
                } else if is_pascal_type(word) {
                    push(&mut out, start, i, TokenKind::Type);
                } else if next_non_ws(bytes, i) == Some(b'(') {
                    push(&mut out, start, i, TokenKind::Function);
                }
            }
            _ => i += 1,
        }
    }
    out
}

fn tokenize_shell(line: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'#' if i == 0 || bytes[i - 1].is_ascii_whitespace() => {
                push(&mut out, i, bytes.len(), TokenKind::Comment);
                break;
            }
            b'"' | b'\'' => {
                let start = i;
                let q = bytes[i];
                i = scan_quoted(bytes, i, q);
                push(&mut out, start, i, TokenKind::String);
            }
            b'$' => {
                let start = i;
                i += 1;
                if bytes.get(i) == Some(&b'{') {
                    while i < bytes.len() && bytes[i] != b'}' {
                        i += 1;
                    }
                    if i < bytes.len() {
                        i += 1;
                    }
                } else {
                    while i < bytes.len() && is_ident_cont(bytes[i]) {
                        i += 1;
                    }
                }
                push(&mut out, start, i, TokenKind::Property);
            }
            b if b.is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) => {
                let start = i;
                i = scan_number(bytes, i);
                push(&mut out, start, i, TokenKind::Number);
            }
            b if is_ident_start(b) => {
                let start = i;
                i = scan_ident(bytes, i);
                let word = &line[start..i];
                if is_shell_keyword(word) {
                    push(&mut out, start, i, TokenKind::Keyword);
                }
            }
            _ => i += 1,
        }
    }
    out
}

fn tokenize_sql(line: &str, state: &mut LineState) -> Vec<Token> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = consume_block_comment(bytes, state, &mut out, false);
    while i < bytes.len() {
        if bytes[i] == b'-' && bytes.get(i + 1) == Some(&b'-') {
            push(&mut out, i, bytes.len(), TokenKind::Comment);
            break;
        }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = enter_block_comment(bytes, i, state, &mut out, false);
            continue;
        }
        if bytes[i] == b'\'' || bytes[i] == b'"' {
            let start = i;
            let q = bytes[i];
            i = scan_quoted(bytes, i, q);
            push(&mut out, start, i, TokenKind::String);
        } else if bytes[i].is_ascii_digit() {
            let start = i;
            i = scan_number(bytes, i);
            push(&mut out, start, i, TokenKind::Number);
        } else if is_ident_start(bytes[i]) {
            let start = i;
            i = scan_ident(bytes, i);
            let word = &line[start..i];
            if is_sql_keyword(word) {
                push(&mut out, start, i, TokenKind::Keyword);
            } else if next_non_ws(bytes, i) == Some(b'(') {
                push(&mut out, start, i, TokenKind::Function);
            }
        } else {
            i += 1;
        }
    }
    out
}

fn tokenize_html(line: &str, state: &mut LineState) -> Vec<Token> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    if matches!(*state, LineState::BlockComment(_)) {
        if let Some(pos) = find_bytes(bytes, b"-->") {
            push(&mut out, 0, pos + 3, TokenKind::Comment);
            i = pos + 3;
            *state = LineState::Normal;
        } else {
            push(&mut out, 0, bytes.len(), TokenKind::Comment);
            return out;
        }
    }
    while i < bytes.len() {
        if bytes[i..].starts_with(b"<!--") {
            if let Some(pos) = find_bytes(&bytes[i + 4..], b"-->") {
                push(&mut out, i, i + 4 + pos + 3, TokenKind::Comment);
                i = i + 4 + pos + 3;
            } else {
                push(&mut out, i, bytes.len(), TokenKind::Comment);
                *state = LineState::BlockComment(1);
                break;
            }
        } else if bytes[i] == b'<' {
            let start = i;
            i += 1;
            if bytes.get(i) == Some(&b'/') {
                i += 1;
            }
            let name_start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'-' | b':'))
            {
                i += 1;
            }
            if i > name_start {
                push(&mut out, start, i, TokenKind::Keyword);
            }
        } else if bytes[i] == b'"' || bytes[i] == b'\'' {
            let start = i;
            let q = bytes[i];
            i = scan_quoted(bytes, i, q);
            push(&mut out, start, i, TokenKind::String);
        } else {
            i += 1;
        }
    }
    out
}

fn tokenize_css(line: &str, state: &mut LineState) -> Vec<Token> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = consume_block_comment(bytes, state, &mut out, false);
    while i < bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = enter_block_comment(bytes, i, state, &mut out, false);
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let start = i;
            let q = bytes[i];
            i = scan_quoted(bytes, i, q);
            push(&mut out, start, i, TokenKind::String);
        } else if bytes[i] == b'@' {
            let start = i;
            i = scan_ident(bytes, i + 1);
            push(&mut out, start, i, TokenKind::Keyword);
        } else if bytes[i].is_ascii_digit() {
            let start = i;
            i = scan_number(bytes, i);
            while i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'%') {
                i += 1;
            }
            push(&mut out, start, i, TokenKind::Number);
        } else if bytes[i].is_ascii_alphabetic() || bytes[i] == b'-' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
                i += 1;
            }
            if next_non_ws(bytes, i) == Some(b':') {
                push(&mut out, start, i, TokenKind::Property);
            }
        } else {
            i += 1;
        }
    }
    out
}

fn tokenize_c_like(lang: Language, line: &str, state: &mut LineState) -> Vec<Token> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let nested = matches!(lang, Language::Rust | Language::Swift);
    let mut i = consume_block_comment(bytes, state, &mut out, nested);
    while i < bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            push(&mut out, i, bytes.len(), TokenKind::Comment);
            break;
        }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = enter_block_comment(bytes, i, state, &mut out, nested);
            continue;
        }
        if lang == Language::Rust
            && bytes[i] == b'#'
            && matches!(bytes.get(i + 1), Some(b'[' | b'!'))
        {
            let start = i;
            if let Some(end) = line[i..].find(']') {
                i += end + 1;
                push(&mut out, start, i, TokenKind::Property);
                continue;
            }
        }
        if matches!(lang, Language::Swift | Language::TypeScript) && bytes[i] == b'@' {
            let start = i;
            i = scan_ident(bytes, i + 1);
            push(&mut out, start, i, TokenKind::Property);
            continue;
        }
        if bytes[i] == b'"'
            || (bytes[i] == b'`'
                && matches!(
                    lang,
                    Language::TypeScript | Language::JavaScript | Language::Go
                ))
        {
            let start = i;
            let q = bytes[i];
            i = scan_quoted(bytes, i, q);
            push(&mut out, start, i, TokenKind::String);
            continue;
        }
        if bytes[i] == b'\'' {
            if lang == Language::Rust {
                if let Some(end) = scan_rust_char(bytes, i) {
                    push(&mut out, i, end, TokenKind::String);
                    i = end;
                    continue;
                }
                if bytes.get(i + 1).is_some_and(|&b| is_ident_start(b)) {
                    let start = i;
                    i = scan_ident(bytes, i + 1);
                    push(&mut out, start, i, TokenKind::Type);
                    continue;
                }
            } else if matches!(
                lang,
                Language::TypeScript | Language::JavaScript | Language::C
            ) {
                let start = i;
                i = scan_quoted(bytes, i, b'\'');
                push(&mut out, start, i, TokenKind::String);
                continue;
            }
        }
        if bytes[i].is_ascii_digit() {
            let start = i;
            i = scan_number(bytes, i);
            push(&mut out, start, i, TokenKind::Number);
            continue;
        }
        if is_ident_start(bytes[i]) {
            let start = i;
            i = scan_ident(bytes, i);
            let word = &line[start..i];
            if lang == Language::Rust && bytes.get(i) == Some(&b'!') {
                i += 1;
                push(&mut out, start, i, TokenKind::Function);
            } else if is_c_like_keyword(lang, word) {
                push(&mut out, start, i, TokenKind::Keyword);
            } else if is_c_like_type(lang, word) || is_pascal_type(word) {
                push(&mut out, start, i, TokenKind::Type);
            } else if next_non_ws(bytes, i) == Some(b'(') {
                push(&mut out, start, i, TokenKind::Function);
            }
            continue;
        }
        i += 1;
    }
    out
}

fn consume_block_comment(
    bytes: &[u8],
    state: &mut LineState,
    out: &mut Vec<Token>,
    nested: bool,
) -> usize {
    let LineState::BlockComment(mut depth) = *state else {
        return 0;
    };
    let mut i = 0;
    while i + 1 < bytes.len() {
        if nested && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            depth = depth.saturating_add(1);
            i += 2;
        } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
            depth -= 1;
            i += 2;
            if depth == 0 {
                push(out, 0, i, TokenKind::Comment);
                *state = LineState::Normal;
                return i;
            }
        } else {
            i += 1;
        }
    }
    push(out, 0, bytes.len(), TokenKind::Comment);
    *state = LineState::BlockComment(depth);
    bytes.len()
}

fn enter_block_comment(
    bytes: &[u8],
    start: usize,
    state: &mut LineState,
    out: &mut Vec<Token>,
    nested: bool,
) -> usize {
    let mut depth = 1u8;
    let mut i = start + 2;
    while i + 1 < bytes.len() {
        if nested && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            depth = depth.saturating_add(1);
            i += 2;
        } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
            depth -= 1;
            i += 2;
            if depth == 0 {
                push(out, start, i, TokenKind::Comment);
                return i;
            }
        } else {
            i += 1;
        }
    }
    push(out, start, bytes.len(), TokenKind::Comment);
    *state = LineState::BlockComment(depth);
    bytes.len()
}

fn scan_quoted(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i = (i + 2).min(bytes.len());
            continue;
        }
        if bytes[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

fn scan_rust_char(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start + 1) == Some(&b'\\') {
        let mut i = start + 2;
        while i < bytes.len() && i <= start + 12 {
            if bytes[i] == b'\'' {
                return Some(i + 1);
            }
            i += 1;
        }
        None
    } else if let Some(b) = bytes.get(start + 1)
        && *b != b'\''
        && bytes.get(start + 2) == Some(&b'\'')
    {
        Some(start + 3)
    } else {
        None
    }
}

fn scan_number(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    if bytes[i] == b'-' {
        i += 1;
    }
    if bytes[i] == b'0'
        && matches!(
            bytes.get(i + 1),
            Some(b'x' | b'X' | b'b' | b'B' | b'o' | b'O')
        )
    {
        i += 2;
    }
    while i < bytes.len() && (bytes[i].is_ascii_hexdigit() || matches!(bytes[i], b'_' | b'.')) {
        i += 1;
    }
    i
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn scan_ident(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    while i < bytes.len() && is_ident_cont(bytes[i]) {
        i += 1;
    }
    i
}

fn next_non_ws(bytes: &[u8], mut i: usize) -> Option<u8> {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    bytes.get(i).copied()
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn is_pascal_type(word: &str) -> bool {
    let bytes = word.as_bytes();
    bytes.len() >= 2
        && bytes[0].is_ascii_uppercase()
        && bytes.iter().any(|b| b.is_ascii_lowercase())
}

fn is_c_like_keyword(lang: Language, word: &str) -> bool {
    match lang {
        Language::Rust => matches!(
            word,
            "as" | "async"
                | "await"
                | "break"
                | "const"
                | "continue"
                | "crate"
                | "dyn"
                | "else"
                | "enum"
                | "extern"
                | "false"
                | "fn"
                | "for"
                | "if"
                | "impl"
                | "in"
                | "let"
                | "loop"
                | "match"
                | "mod"
                | "move"
                | "mut"
                | "pub"
                | "ref"
                | "return"
                | "self"
                | "Self"
                | "static"
                | "struct"
                | "super"
                | "trait"
                | "true"
                | "type"
                | "unsafe"
                | "use"
                | "where"
                | "while"
        ),
        Language::TypeScript | Language::JavaScript => matches!(
            word,
            "as" | "async"
                | "await"
                | "break"
                | "case"
                | "catch"
                | "class"
                | "const"
                | "continue"
                | "default"
                | "delete"
                | "do"
                | "else"
                | "enum"
                | "export"
                | "extends"
                | "false"
                | "finally"
                | "for"
                | "from"
                | "function"
                | "if"
                | "implements"
                | "import"
                | "in"
                | "instanceof"
                | "interface"
                | "let"
                | "new"
                | "null"
                | "of"
                | "private"
                | "protected"
                | "public"
                | "readonly"
                | "return"
                | "static"
                | "super"
                | "switch"
                | "this"
                | "throw"
                | "true"
                | "try"
                | "type"
                | "typeof"
                | "undefined"
                | "var"
                | "void"
                | "while"
                | "yield"
        ),
        Language::Swift => matches!(
            word,
            "actor"
                | "as"
                | "async"
                | "await"
                | "break"
                | "case"
                | "catch"
                | "class"
                | "continue"
                | "default"
                | "defer"
                | "do"
                | "else"
                | "enum"
                | "extension"
                | "false"
                | "fileprivate"
                | "for"
                | "func"
                | "guard"
                | "if"
                | "import"
                | "in"
                | "init"
                | "internal"
                | "is"
                | "let"
                | "nil"
                | "open"
                | "private"
                | "protocol"
                | "public"
                | "return"
                | "self"
                | "Self"
                | "some"
                | "static"
                | "struct"
                | "switch"
                | "throw"
                | "throws"
                | "true"
                | "try"
                | "typealias"
                | "var"
                | "where"
                | "while"
        ),
        Language::Go => matches!(
            word,
            "break"
                | "case"
                | "chan"
                | "const"
                | "continue"
                | "default"
                | "defer"
                | "else"
                | "fallthrough"
                | "false"
                | "for"
                | "func"
                | "go"
                | "goto"
                | "if"
                | "import"
                | "interface"
                | "map"
                | "nil"
                | "package"
                | "range"
                | "return"
                | "select"
                | "struct"
                | "switch"
                | "true"
                | "type"
                | "var"
        ),
        Language::C => matches!(
            word,
            "auto"
                | "break"
                | "case"
                | "class"
                | "const"
                | "constexpr"
                | "continue"
                | "default"
                | "do"
                | "else"
                | "enum"
                | "extern"
                | "false"
                | "for"
                | "if"
                | "inline"
                | "namespace"
                | "nullptr"
                | "return"
                | "sizeof"
                | "static"
                | "struct"
                | "switch"
                | "template"
                | "true"
                | "typedef"
                | "typename"
                | "union"
                | "using"
                | "void"
                | "while"
        ),
        _ => false,
    }
}

fn is_c_like_type(lang: Language, word: &str) -> bool {
    match lang {
        Language::Rust => matches!(
            word,
            "bool"
                | "char"
                | "f32"
                | "f64"
                | "i8"
                | "i16"
                | "i32"
                | "i64"
                | "i128"
                | "isize"
                | "str"
                | "u8"
                | "u16"
                | "u32"
                | "u64"
                | "u128"
                | "usize"
        ),
        Language::TypeScript => matches!(
            word,
            "any" | "bigint" | "boolean" | "never" | "number" | "object" | "string" | "unknown"
        ),
        Language::Go => matches!(
            word,
            "any"
                | "bool"
                | "byte"
                | "error"
                | "float32"
                | "float64"
                | "int"
                | "int32"
                | "int64"
                | "rune"
                | "string"
                | "uint"
                | "uint32"
                | "uint64"
        ),
        Language::C => matches!(
            word,
            "bool" | "char" | "double" | "float" | "int" | "long" | "short" | "size_t" | "unsigned"
        ),
        _ => false,
    }
}

fn is_python_keyword(word: &str) -> bool {
    matches!(
        word,
        "and"
            | "as"
            | "assert"
            | "async"
            | "await"
            | "break"
            | "class"
            | "continue"
            | "def"
            | "del"
            | "elif"
            | "else"
            | "except"
            | "False"
            | "finally"
            | "for"
            | "from"
            | "global"
            | "if"
            | "import"
            | "in"
            | "is"
            | "lambda"
            | "match"
            | "None"
            | "nonlocal"
            | "not"
            | "or"
            | "pass"
            | "raise"
            | "return"
            | "True"
            | "try"
            | "while"
            | "with"
            | "yield"
    )
}

fn is_shell_keyword(word: &str) -> bool {
    matches!(
        word,
        "case"
            | "do"
            | "done"
            | "elif"
            | "else"
            | "esac"
            | "export"
            | "fi"
            | "for"
            | "function"
            | "if"
            | "in"
            | "local"
            | "readonly"
            | "return"
            | "set"
            | "then"
            | "until"
            | "while"
    )
}

fn is_sql_keyword(word: &str) -> bool {
    let upper = word.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "ALL"
            | "ALTER"
            | "AND"
            | "AS"
            | "ASC"
            | "BEGIN"
            | "BETWEEN"
            | "BY"
            | "CASE"
            | "COMMIT"
            | "CREATE"
            | "DELETE"
            | "DESC"
            | "DISTINCT"
            | "DROP"
            | "ELSE"
            | "END"
            | "EXISTS"
            | "FALSE"
            | "FROM"
            | "FULL"
            | "GROUP"
            | "HAVING"
            | "IN"
            | "INDEX"
            | "INNER"
            | "INSERT"
            | "INTO"
            | "IS"
            | "JOIN"
            | "KEY"
            | "LEFT"
            | "LIKE"
            | "LIMIT"
            | "NOT"
            | "NULL"
            | "OFFSET"
            | "ON"
            | "OR"
            | "ORDER"
            | "OUTER"
            | "PRIMARY"
            | "RETURNING"
            | "RIGHT"
            | "ROLLBACK"
            | "SELECT"
            | "SET"
            | "TABLE"
            | "THEN"
            | "TRUE"
            | "UNION"
            | "UPDATE"
            | "VALUES"
            | "VIEW"
            | "WHEN"
            | "WHERE"
            | "WITH"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_expected_languages_from_path() {
        assert_eq!(Language::from_path("/a/tree.rs"), Language::Rust);
        assert_eq!(Language::from_path("/a/App.tsx"), Language::TypeScript);
        assert_eq!(Language::from_path("/a/main.py"), Language::Python);
        assert_eq!(Language::from_path("/a/config.json"), Language::Json);
        assert_eq!(Language::from_path("/a/Cargo.toml"), Language::Toml);
        assert_eq!(Language::from_path("/a/schema.sql"), Language::Sql);
        assert_eq!(Language::from_path("/a/deploy.yml"), Language::Yaml);
        assert_eq!(Language::from_path("/a/README.md"), Language::Markdown);
        assert_eq!(Language::from_path("/a/check.sh"), Language::Shell);
        assert_eq!(Language::from_path("/a/View.swift"), Language::Swift);
        assert_eq!(Language::from_path("/a/notes.txt"), Language::Plain);
    }

    #[test]
    fn highlights_rust_keywords_strings_comments_and_block_comments() {
        let lines = vec![
            "/* block".to_owned(),
            "   still comment */ pub fn run(x: usize) -> String {".to_owned(),
            "    let s = \"hello\"; // end".to_owned(),
        ];
        let tokenized = tokenize_lines(Language::Rust, &lines);
        assert_eq!(tokenized[0].len(), 1);
        assert_eq!(tokenized[0][0].kind, TokenKind::Comment);
        assert!(
            tokenized[1]
                .iter()
                .any(|t| &lines[1][t.start as usize..t.end as usize] == "pub"
                    && t.kind == TokenKind::Keyword)
        );
        assert!(
            tokenized[1]
                .iter()
                .any(|t| &lines[1][t.start as usize..t.end as usize] == "run"
                    && t.kind == TokenKind::Function)
        );
        assert!(
            tokenized[1]
                .iter()
                .any(|t| &lines[1][t.start as usize..t.end as usize] == "String"
                    && t.kind == TokenKind::Type)
        );
        assert!(
            tokenized[2].iter().any(
                |t| &lines[2][t.start as usize..t.end as usize] == "\"hello\""
                    && t.kind == TokenKind::String
            )
        );
        assert!(
            tokenized[2]
                .iter()
                .any(|t| &lines[2][t.start as usize..t.end as usize] == "// end"
                    && t.kind == TokenKind::Comment)
        );
    }

    #[test]
    fn highlights_json_properties_and_values() {
        let lines = vec!["  \"name\": \"mango\", \"count\": 42, \"ok\": true".to_owned()];
        let tokenized = tokenize_lines(Language::Json, &lines);
        assert!(
            tokenized[0].iter().any(
                |t| &lines[0][t.start as usize..t.end as usize] == "\"name\""
                    && t.kind == TokenKind::Property
            )
        );
        assert!(
            tokenized[0].iter().any(
                |t| &lines[0][t.start as usize..t.end as usize] == "\"mango\""
                    && t.kind == TokenKind::String
            )
        );
        assert!(
            tokenized[0]
                .iter()
                .any(|t| &lines[0][t.start as usize..t.end as usize] == "42"
                    && t.kind == TokenKind::Number)
        );
        assert!(
            tokenized[0]
                .iter()
                .any(|t| &lines[0][t.start as usize..t.end as usize] == "true"
                    && t.kind == TokenKind::Keyword)
        );
    }
}
