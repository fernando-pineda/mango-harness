#![cfg(test)]

mod literals;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use literals::Literal;
use mh_connectors::policy::{Rule, named_for_slack, rule};

const NOT_SOURCES: [&str; 4] = ["target", ".build", "tests", "Tests"];

const PROTOCOL_ALLOWED: [(&str, &[&str]); 4] = [
    (
        "command that starts a provider",
        &["agy acp", "claude-agent-acp", "codex-acp", "opencode acp"],
    ),
    (
        "name a provider's CLI reports about itself, checked and never shown",
        &[
            "@agentclientprotocol/claude-agent-acp",
            "Antigravity ACP Server",
        ],
    ),
    ("word the runtime removes from provider errors", &["acp"]),
    ("name of a prototype screen", &["acp-usage-popover"]),
];

const DESKTOP: &str = "apps/desktop/src";
const TEXTS: &str = "texts.rs";
const TEXT_ALLOWED: [(&str, &[&str]); 5] = [
    (
        "English in both languages, see docs/i18n.md",
        &[
            "All",
            "Active",
            "Done",
            "Failed",
            "Gate",
            "Journeys",
            "Mango Harness",
            "Planning",
            "Running",
            "Settings",
            "{}/{} checks ok",
            "PR #{}",
            "PR #{} · {files}",
        ],
    ),
    ("name of a key", &["Esc"]),
    (
        "learning category that the state still keeps in Spanish",
        &["Lección"],
    ),
    (
        "typed by the owner in a demo scene",
        &[
            "Falta política explícita de DELETE solo para admin y validar que service_role siga leyendo audit_exports.",
        ],
    ),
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
fn the_fixtures_enable_nothing_the_gateway_blocks() {
    let mut blocked = 0;
    for server in mh_fixtures::demo().connectors.servers {
        let slack = server.endpoint.contains("slack.com")
            || server.tools.iter().any(|t| named_for_slack(&t.name));
        for tool in server.tools {
            if rule(&tool.name, slack) == Rule::Blocked {
                blocked += 1;
                assert!(!tool.enabled, "{} is enabled in mh-fixtures", tool.name);
            }
        }
    }
    assert!(blocked > 0, "the fixtures show no blocked tool");
}
