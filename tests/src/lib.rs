#![cfg(test)]

mod literals;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use literals::Literal;
use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};

const NOT_SOURCES: [&str; 4] = ["target", ".build", "tests", "Tests"];

const PROTOCOL_ALLOWED: [(&str, &[&str]); 5] = [
    (
        "command that starts a provider",
        &[
            "agy acp",
            "claude-agent-acp",
            "codex-acp",
            "opencode acp",
            "zcode-acp",
            "zcode-acp server",
            "zcode-acp-server",
        ],
    ),
    (
        "name a provider's CLI reports about itself, checked and never shown",
        &[
            "@agentclientprotocol/claude-agent-acp",
            "@agentclientprotocol/codex-acp",
            "Antigravity ACP Server",
        ],
    ),
    (
        "config path of a provider's CLI, never shown",
        &["zcode-acp/config.json"],
    ),
    ("word the runtime removes from provider errors", &["acp"]),
    ("name of a prototype screen", &["acp-usage-popover"]),
];

const DESKTOP: &str = "apps/desktop/src";
const TEXTS: &str = "texts.rs";
const TEXT_ALLOWED: [(&str, &[&str]); 4] = [
    (
        "English in both languages, see docs/i18n.md",
        &[
            "Done",
            "Failed",
            "Gate",
            "Mango Harness",
            "Planning",
            "Running",
        ],
    ),
    ("name of a key", &["Esc"]),
    ("environment variable name", &["HOSTNAME"]),
    (
        "exchange of the login page with the browser",
        &["GET ", "200 OK", "404 Not Found"],
    ),
];

struct Found {
    file: PathBuf,
    line: usize,
    text: String,
}

fn literals_under(folder: &str) -> Vec<Found> {
    let mut found = Vec::new();
    collect(Path::new(folder), &mut found);
    found
}

fn collect(folder: &Path, found: &mut Vec<Found>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for entry in std::fs::read_dir(root.join(folder)).unwrap() {
        let entry = entry.unwrap();
        let file = folder.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            if !NOT_SOURCES.iter().any(|name| file.ends_with(name)) {
                collect(&file, found);
            }
            continue;
        }
        let read = || std::fs::read_to_string(entry.path()).unwrap();
        let literals = match file.extension().and_then(|e| e.to_str()) {
            Some("rs") if !file.ends_with("tests.rs") => literals::in_rust(&read()),
            Some("swift") => literals::in_swift(&read()),
            _ => continue,
        };
        found.extend(literals.into_iter().map(|Literal { line, text }| Found {
            file: file.clone(),
            line,
            text,
        }));
    }
}

fn refuse(found: &[&Found], allowed: &[(&str, &[&str])], rule: &str) {
    let allowed: BTreeSet<&str> = allowed
        .iter()
        .flat_map(|(_, texts)| *texts)
        .copied()
        .collect();
    let used: BTreeSet<&str> = found.iter().map(|x| x.text.as_str()).collect();
    let new: Vec<String> = found
        .iter()
        .filter(|x| !allowed.contains(x.text.as_str()))
        .map(|x| format!("{}:{}: {:?}", x.file.display(), x.line, x.text))
        .collect();
    assert!(new.is_empty(), "{rule}:\n{}", new.join("\n"));
    let unused: Vec<_> = allowed.difference(&used).collect();
    assert!(unused.is_empty(), "allowed but not used: {unused:?}");
}

#[test]
fn no_text_names_the_protocol_behind_the_providers() {
    let mut all = literals_under("apps");
    all.extend(literals_under("crates"));
    let named: Vec<&Found> = all.iter().filter(|x| names_the_protocol(&x.text)).collect();
    refuse(
        &named,
        &PROTOCOL_ALLOWED,
        "say Provider or Proveedor, or add the exact text to PROTOCOL_ALLOWED with its reason",
    );
}

fn names_the_protocol(text: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .any(|word| ["acp", "acps"].contains(&word.to_lowercase().as_str()))
}

#[test]
fn only_the_protocol_name_as_a_word_counts() {
    for text in [
        "Uso de ACP",
        "ACPs",
        "acp: sin respuesta",
        "uno\nACP",
        "(Acp)",
    ] {
        assert!(names_the_protocol(text), "{text}");
    }
    for text in ["Escápate", "macpaint", "PROVIDER_ACP_X", "Proveedores"] {
        assert!(!names_the_protocol(text), "{text}");
    }
}

#[test]
fn a_translated_area_keeps_its_texts_in_one_file() {
    let all = literals_under(DESKTOP);
    let translated: BTreeSet<&Path> = all
        .iter()
        .filter(|x| x.file.ends_with(TEXTS))
        .filter_map(|x| x.file.parent())
        .collect();
    assert!(!translated.is_empty());
    let loose: Vec<&Found> = all
        .iter()
        .filter(|x| !x.file.ends_with(TEXTS) && reads_as_text(&x.text))
        .filter(|x| x.file.ancestors().any(|folder| translated.contains(folder)))
        .collect();
    refuse(
        &loose,
        &TEXT_ALLOWED,
        "move the text to texts.rs in both languages (docs/i18n.md), or add it to TEXT_ALLOWED with its reason",
    );
}

fn reads_as_text(text: &str) -> bool {
    if text.trim_start().starts_with('<') || text.starts_with("HTTP/") {
        return false;
    }
    let mut plain = String::new();
    let mut depth = 0;
    for c in text.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    let words: Vec<&str> = plain
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| c.is_ascii_punctuation()))
        .collect();
    let letters = |word: &&str| !word.is_empty() && word.chars().all(char::is_alphabetic);
    let capitalized =
        |word: &&str| letters(word) && word.len() > 1 && word.starts_with(char::is_uppercase);
    plain.chars().any(|c| c.is_alphabetic() && !c.is_ascii())
        || words.iter().any(capitalized)
        || words
            .windows(2)
            .any(|pair| pair.iter().all(letters) && pair.concat().len() > 2)
}

#[test]
fn sentences_and_names_read_as_text_and_keys_do_not() {
    for text in [
        "Guardar",
        "OK",
        "sin cambios.",
        "a las {time}",
        "+ Add project",
        "{n} open files",
        "año",
        "68% usado hoy",
    ] {
        assert!(reads_as_text(text), "{text}");
    }
    for text in [
        "chief-save",
        "{} · {}",
        "<svg viewBox=\"0 0 8 8\">",
        "~/code/{id}",
        "{Name}",
    ] {
        assert!(!reads_as_text(text), "{text}");
    }
}

#[test]
fn no_fixture_tool_is_blocked() {
    for server in mh_fixtures::demo().connectors.servers {
        for tool in server.tools {
            assert!(
                !tool.blocked,
                "{} is marked blocked in mh-fixtures",
                tool.name
            );
        }
    }
}

fn rust_sources_under(folder: &str) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_rust_sources(Path::new(folder), &mut files);
    files.sort();
    files
}

fn collect_rust_sources(folder: &Path, files: &mut Vec<PathBuf>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for entry in std::fs::read_dir(root.join(folder)).unwrap() {
        let entry = entry.unwrap();
        let file = folder.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            if !NOT_SOURCES.iter().any(|name| file.ends_with(name)) {
                collect_rust_sources(&file, files);
            }
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.ends_with(".rs") && !name.ends_with("tests.rs") {
            files.push(file);
        }
    }
}

fn player_request_lines(source: &str) -> Vec<usize> {
    let mut lines = Vec::new();
    scan_player_request(source.parse().expect("valid Rust"), &mut lines);
    lines
}

fn scan_player_request(tokens: TokenStream, lines: &mut Vec<usize>) {
    let mut tokens = tokens.into_iter().peekable();
    let mut state = 0u8;
    let mut player_line = 0usize;
    while let Some(token) = tokens.next() {
        match token {
            TokenTree::Punct(mark) if mark.as_char() == '#' => {
                state = 0;
                let Some(TokenTree::Group(attribute)) = tokens.peek() else {
                    continue;
                };
                if attribute.delimiter() == Delimiter::Bracket
                    && attribute.stream().to_string().replace(' ', "") == "cfg(test)"
                {
                    tokens.find(|t| match t {
                        TokenTree::Punct(p) => p.as_char() == ';',
                        TokenTree::Group(g) => g.delimiter() == Delimiter::Brace,
                        _ => false,
                    });
                }
            }
            TokenTree::Group(group) => {
                state = 0;
                scan_player_request(group.stream(), lines);
            }
            TokenTree::Ident(ident) => {
                if state == 3 && ident == "request" {
                    lines.push(player_line);
                    state = 0;
                } else if ident == "Player" {
                    player_line = ident.span().start().line;
                    state = 1;
                } else {
                    state = 0;
                }
            }
            TokenTree::Punct(mark)
                if state == 1 && mark.as_char() == ':' && mark.spacing() == Spacing::Joint =>
            {
                state = 2;
            }
            TokenTree::Punct(mark) if state == 2 && mark.as_char() == ':' => {
                state = 3;
            }
            _ => state = 0,
        }
    }
}

#[test]
fn desktop_never_uses_player_request_headers() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut hits = Vec::new();
    for file in rust_sources_under(DESKTOP) {
        let source = std::fs::read_to_string(root.join(&file)).unwrap();
        for line in player_request_lines(&source) {
            hits.push(format!("{}:{line}", file.display()));
        }
    }
    assert!(
        hits.is_empty(),
        "Player::request uses private AVURLAssetHTTPHeaderFieldsKey on macOS; \
         use HttpMediaStream + MediaStream::new(...) (Player::stream / Player::audio_stream) instead:\n{}",
        hits.join("\n")
    );
}

#[test]
fn player_request_guard_catches_code_and_skips_tests_and_literals() {
    let source = r#"
        /// Player::request(url)
        fn bad(url: &str, auth: &str) {
            // Player::request(url)
            let _doc = "Player::request(url).header(\"Authorization\", auth)";
            let _a = Player::request(url).header("Authorization", auth);
            let _b = rune::Player::request(url);
            let _c = MyPlayer::request(url);
            let _d = Player::request_other(url);
            let _e = Player::stream(url);
        }
        #[cfg(test)]
        mod tests {
            fn allowed(url: &str) {
                let _ = Player::request(url);
            }
        }
        #[cfg(test)]
        mod more;
        #[cfg(test)]
        fn helper(url: &str) {
            let _ = Player::request(url).header("Authorization", "x");
        }
    "#;
    assert_eq!(player_request_lines(source), vec![6, 7]);
}
