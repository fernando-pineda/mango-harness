use std::collections::HashSet;

use mh_protocol::agents::{AGENT_SHAPES, AgentAvatar, FOLD_PALETTE, FOLD_SHAPES};

const NAMES: &[&str] = &[
    "Tito", "Brisa", "Nori", "Milo", "Sora", "Paco", "Kira", "Beto", "Luma", "Nico", "Duna",
    "Rolo", "Vera", "Pipo", "Lola", "Chema", "Mika", "Tavo", "Nube", "Coco", "Yuki", "Memo",
    "Lupe", "Rita", "Gael", "Maya", "Quique", "Olga", "Toño", "Perla", "Dani", "Kiko", "Alma",
    "Pepe", "Noa", "Rulo", "Iris", "Chuy", "Lila", "Moni", "Teo", "Abril", "Fito", "Selva", "Gus",
    "Miel", "Lalo", "Zoe", "Nacho", "Ciro", "Frida", "Bruno", "Menta", "Hugo", "Paz", "Tomi",
    "Uma", "Rocco", "Cielo", "Leo",
];
const COLORS: &[&str] = &[
    "azul", "menta", "lavanda", "rosa", "coral", "durazno", "celeste", "lima", "salvia",
];

const TASK_EXPRESSIONS: [&str; 8] = [
    "focused", "curious", "thinking", "happy", "calm", "excited", "wink", "neutral",
];

const TASK_NAME_MAX_CHARS: usize = 28;
const EXPLICIT_NAME_MAX_CHARS: usize = 40;
const FALLBACK_TASK_NAME: &str = "Task Agent";

const STOPWORDS: &[&str] = &[
    // English
    "a", "an", "and", "are", "as", "at", "be", "by", "can", "could", "do", "does", "for", "from",
    "give", "has", "have", "in", "into", "is", "it", "its", "just", "make", "of", "on", "onto",
    "or", "our", "out", "please", "should", "some", "that", "the", "their", "them", "there",
    "these", "this", "those", "to", "up", "us", "was", "we", "were", "when", "where", "which",
    "while", "will", "with", "would", "you", "your", // Spanish
    "al", "como", "con", "cuando", "de", "del", "desde", "el", "en", "entre", "es", "esa", "ese",
    "eso", "esta", "este", "esto", "hacia", "hay", "la", "las", "le", "les", "lo", "los", "o",
    "para", "por", "que", "se", "si", "sin", "sobre", "son", "su", "sus", "un", "una", "unas",
    "unos", "y",
];

const LEADING_FILLERS: &[&str] = &[
    "when ",
    "please ",
    "can you ",
    "could you ",
    "i need to ",
    "we need to ",
    "need to ",
    "make sure to ",
    "ensure that ",
    "por favor ",
    "necesito ",
    "hay que ",
    "cuando ",
];

const DIRECTIVES: &[&str] = &[
    "!say",
    "!run",
    "!wait",
    "!plan",
    "!subagent",
    "!until",
    "!busy",
    "!idle",
    "!crash",
    "!leave",
    "!child",
    "!grown",
    "!tasks",
    "!result",
    "!answer",
];

const CONVENTIONAL_PREFIXES: &[&str] = &[
    "feat", "fix", "chore", "docs", "refactor", "test", "perf", "ci", "build", "style", "revert",
];

pub(crate) fn pick(live: &HashSet<String>, taken: &HashSet<String>, roll: u32) -> String {
    let free: Vec<_> = NAMES
        .iter()
        .filter(|name| !live.contains(**name) && !taken.contains(&name.to_lowercase()))
        .collect();
    if let Some(name) = free.get(roll as usize % free.len().max(1)) {
        return (**name).to_owned();
    }
    let base = NAMES[roll as usize % NAMES.len()];
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|name| !live.contains(name))
        .unwrap_or_else(|| base.to_owned())
}

pub(crate) fn avatar(name: &str, taken: &HashSet<String>, roll: u32) -> AgentAvatar {
    let roll = roll as usize;
    let own = name.to_lowercase();
    let mut choices = AGENT_SHAPES.to_vec();
    if choices.contains(&own.as_str()) {
        choices.retain(|shape| *shape == own);
    } else if choices.iter().any(|shape| !taken.contains(*shape)) {
        choices.retain(|shape| !taken.contains(*shape));
    }
    AgentAvatar {
        shape: choices[roll % choices.len()].to_owned(),
        color: COLORS[roll % COLORS.len()].to_owned(),
        expression: None,
    }
}

pub(crate) fn sanitize_explicit_name(raw: &str) -> Option<String> {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    Some(truncate_chars(&collapsed, EXPLICIT_NAME_MAX_CHARS))
}

pub(crate) fn unique_name(base: &str, live: &HashSet<String>) -> String {
    let trimmed = base.trim();
    let base = if trimmed.is_empty() {
        FALLBACK_TASK_NAME
    } else {
        trimmed
    };
    let taken = |candidate: &str| live.iter().any(|name| name.eq_ignore_ascii_case(candidate));
    if !taken(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| base.to_owned())
}

pub(crate) fn task_name(task: &str) -> String {
    let first_line = task
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let cleaned = strip_task_prefixes(first_line);

    let mut raw_tokens: Vec<(String, bool)> = Vec::new();
    let mut non_tag_count = 0usize;
    for part in cleaned.split_whitespace() {
        let ends_clause = part.ends_with(',')
            || part.ends_with(';')
            || part.ends_with(':')
            || part.ends_with('.');
        let is_tag = part.starts_with('#') && part.len() > 1;
        if part.starts_with("http://") || part.starts_with("https://") {
            continue;
        }
        if part == "—" || part == "–" || part == "-" || part == "|" {
            if let Some(last) = raw_tokens.last_mut() {
                last.1 = true;
            }
            continue;
        }
        let token = trim_token(part);
        if token.is_empty() || !token.chars().any(char::is_alphanumeric) {
            continue;
        }
        if !is_tag {
            non_tag_count += 1;
        }
        raw_tokens.push((
            if is_tag {
                format!("#{token}")
            } else {
                token.to_owned()
            },
            ends_clause,
        ));
    }

    let candidate_tokens: Vec<(String, bool)> = raw_tokens
        .into_iter()
        .filter_map(|(tok, ends_clause)| {
            if let Some(stripped) = tok.strip_prefix('#') {
                if non_tag_count > 0 {
                    return None;
                }
                return Some((stripped.to_owned(), ends_clause));
            }
            Some((tok, ends_clause))
        })
        .collect();

    if candidate_tokens.is_empty() {
        return FALLBACK_TASK_NAME.to_owned();
    }

    let mut meaningful: Vec<(String, bool)> = Vec::new();
    for (tok, ends_clause) in &candidate_tokens {
        let lower = tok.to_lowercase();
        if !STOPWORDS.contains(&lower.as_str()) {
            meaningful.push((tok.clone(), *ends_clause));
        } else if *ends_clause && let Some(last) = meaningful.last_mut() {
            last.1 = true;
        }
    }

    let source = if meaningful.is_empty() {
        &candidate_tokens
    } else {
        &meaningful
    };

    let mut chosen: Vec<String> = Vec::new();
    let mut current_len = 0usize;
    for (tok, ends_clause) in source {
        let word = format_title_word(tok);
        let word_chars = word.chars().count();
        let added = word_chars + usize::from(!chosen.is_empty());
        if !chosen.is_empty() && (chosen.len() >= 4 || current_len + added > TASK_NAME_MAX_CHARS) {
            break;
        }
        if chosen.len() >= 3 && current_len >= 18 {
            break;
        }
        if chosen.is_empty() && word_chars > TASK_NAME_MAX_CHARS {
            chosen.push(truncate_chars(&word, TASK_NAME_MAX_CHARS));
            break;
        }
        current_len += added;
        chosen.push(word);
        if *ends_clause && chosen.len() >= 2 {
            break;
        }
    }

    if chosen.is_empty() {
        FALLBACK_TASK_NAME.to_owned()
    } else {
        chosen.join(" ")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TaskCategory {
    Security,
    BugFix,
    UiDesign,
    DataStorage,
    ResearchDocs,
    TestInfra,
    General,
}

fn classify_task(normalized: &str) -> TaskCategory {
    let words: Vec<&str> = normalized
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has_exact = |needles: &[&str]| words.iter().any(|w| needles.contains(w));
    let has_prefix = |prefixes: &[&str]| {
        words
            .iter()
            .any(|w| prefixes.iter().any(|p| w.starts_with(p)))
    };

    if has_exact(&[
        "auth", "rls", "oauth", "token", "secret", "secrets", "jwt", "rbac", "acl", "cve",
    ]) || has_prefix(&[
        "secur", "segurid", "permiss", "permis", "audit", "encrypt", "polic", "polític",
    ]) {
        return TaskCategory::Security;
    }
    if has_exact(&[
        "fix", "bug", "bugs", "crash", "error", "errors", "fail", "failed", "broken", "debug",
        "hotfix", "panic", "deadlock", "flake", "flaky", "roto", "falla",
    ]) || has_prefix(&["arregl", "correg", "regress"])
    {
        return TaskCategory::BugFix;
    }
    if has_exact(&[
        "ui", "ux", "css", "avatar", "avatars", "icon", "icons", "font", "fonts", "sidebar",
        "modal", "modals", "theme", "dark", "light", "pill", "header", "footer", "video", "player",
        "button", "botón", "boton", "boardui", "swiftui", "mockup", "screen", "screens",
    ]) || has_prefix(&[
        "design",
        "diseñ",
        "visual",
        "layout",
        "typograph",
        "animat",
        "screenshot",
    ]) {
        return TaskCategory::UiDesign;
    }
    if has_exact(&[
        "sql", "db", "sqlite", "postgres", "supabase", "schema", "sync", "storage", "cache",
        "query", "queries", "index", "table", "tables", "tabla", "tablas",
    ]) || has_prefix(&["databas", "migrat", "migrac"])
    {
        return TaskCategory::DataStorage;
    }
    if has_exact(&[
        "doc", "docs", "wiki", "review", "plan", "check", "report", "summary", "readme",
    ]) || has_prefix(&[
        "research",
        "investigat",
        "explor",
        "revis",
        "analyz",
        "analiz",
        "inspect",
        "explain",
    ]) {
        return TaskCategory::ResearchDocs;
    }
    if has_exact(&[
        "test",
        "tests",
        "qa",
        "ci",
        "cd",
        "build",
        "release",
        "deploy",
        "infra",
        "perf",
        "latency",
        "memory",
        "cpu",
        "bundle",
        "dmg",
        "testflight",
        "sandbox",
        "docker",
    ]) || has_prefix(&["benchmark", "optimiz", "profil"])
    {
        return TaskCategory::TestInfra;
    }
    TaskCategory::General
}

#[cfg(test)]
pub(crate) fn task_avatar(task: &str) -> AgentAvatar {
    task_avatar_for_dispatch(task, &HashSet::new(), &HashSet::new())
}

pub(crate) fn task_avatar_for_dispatch(
    task: &str,
    panel_shapes: &HashSet<String>,
    active_shapes: &HashSet<String>,
) -> AgentAvatar {
    let first_line = task
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or(task);
    let cleaned = strip_task_prefixes(first_line);
    let normalized = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let hash_seed = if normalized.is_empty() {
        task.trim().to_lowercase()
    } else {
        normalized.clone()
    };

    let h_shape = fnv1a_32_salted(&hash_seed, 0x9e37_79b9) as usize;
    let h_color = fnv1a_32_salted(&hash_seed, 0x85eb_ca6b) as usize;
    let h_expr = fnv1a_32_salted(&hash_seed, 0xc2b2_ae35) as usize;

    let category = classify_task(&normalized);
    let (pref_shapes, pref_colors, pref_exprs): (&[&str], &[&str], &[&str]) = match category {
        TaskCategory::Security => (
            &["shield", "diamond", "pocket"],
            &["#a3e0df", "#8fb3f5", "#b494f0"],
            &["focused", "skeptical", "calm"],
        ),
        TaskCategory::BugFix => (
            &["star", "pocket", "diamond"],
            &["#f29191", "#f8c48d", "#f094d0"],
            &["focused", "thinking", "curious"],
        ),
        TaskCategory::UiDesign => (
            &["flower", "petal", "heart"],
            &["#f094d0", "#b494f0", "#f8c48d"],
            &["happy", "excited", "wink"],
        ),
        TaskCategory::DataStorage => (
            &["diamond", "pocket", "shield"],
            &["#91dcf2", "#8fb3f5", "#a3e0df"],
            &["thinking", "focused", "calm"],
        ),
        TaskCategory::ResearchDocs => (
            &["cloud", "petal", "slender"],
            &["#8fb3f5", "#91dcf2", "#b494f0"],
            &["curious", "thinking", "calm"],
        ),
        TaskCategory::TestInfra => (
            &["pocket", "shield", "star"],
            &["#a2e2bc", "#d4ed95", "#a3e0df"],
            &["focused", "calm", "happy"],
        ),
        TaskCategory::General => (&FOLD_SHAPES, &FOLD_PALETTE, &TASK_EXPRESSIONS),
    };

    let mut ordered_shapes: Vec<&str> = Vec::with_capacity(FOLD_SHAPES.len());
    for i in 0..pref_shapes.len() {
        let candidate = pref_shapes[(h_shape + i) % pref_shapes.len()];
        if !ordered_shapes.contains(&candidate) {
            ordered_shapes.push(candidate);
        }
    }
    for i in 0..FOLD_SHAPES.len() {
        let candidate = FOLD_SHAPES[(h_shape + i) % FOLD_SHAPES.len()];
        if !ordered_shapes.contains(&candidate) {
            ordered_shapes.push(candidate);
        }
    }

    let chosen_shape = ordered_shapes
        .iter()
        .copied()
        .find(|shape| !panel_shapes.contains(*shape))
        .or_else(|| {
            ordered_shapes
                .iter()
                .copied()
                .find(|shape| !active_shapes.contains(*shape))
        })
        .unwrap_or(ordered_shapes[0]);
    let overflowed_category = !pref_shapes.contains(&chosen_shape);

    let color = if overflowed_category {
        FOLD_PALETTE[h_color % FOLD_PALETTE.len()]
    } else {
        pref_colors[h_color % pref_colors.len()]
    };
    let expression = pref_exprs[h_expr % pref_exprs.len()];

    AgentAvatar {
        shape: chosen_shape.to_owned(),
        color: color.to_owned(),
        expression: Some(expression.to_owned()),
    }
}

pub(crate) fn merge_avatar_override(
    base: AgentAvatar,
    override_avatar: &AgentAvatar,
) -> AgentAvatar {
    let raw_shape = override_avatar.shape.trim();
    let (shape, is_legacy) = if let Some(canonical) = AgentAvatar::canonical_fold_shape(raw_shape) {
        (canonical.to_owned(), false)
    } else if AGENT_SHAPES.contains(&raw_shape.to_ascii_lowercase().as_str()) {
        (raw_shape.to_ascii_lowercase(), true)
    } else {
        let base_is_legacy = AGENT_SHAPES.contains(&base.shape.as_str());
        (base.shape, base_is_legacy)
    };

    let color = AgentAvatar::normalize_color(&override_avatar.color).unwrap_or(base.color);
    let expression = if is_legacy {
        None
    } else {
        override_avatar
            .expression
            .as_deref()
            .and_then(AgentAvatar::normalize_expression)
            .map(str::to_owned)
            .or(base.expression)
            .or_else(|| Some("neutral".to_owned()))
    };

    AgentAvatar {
        shape,
        color,
        expression,
    }
}

fn truncate_chars(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => text[..end].trim_end().to_owned(),
        None => text.to_owned(),
    }
}

fn strip_task_prefixes(input: &str) -> &str {
    let mut s = input.trim();
    loop {
        let before = s;
        // Strip leading markdown heading / list / quote / checkbox markers without eating #folder tags.
        s = s.trim_start_matches(['-', '*', '>', '•', ' ', '\t', '"', '\'']);
        if s.starts_with('#') {
            let hashes = s.bytes().take_while(|&b| b == b'#').count();
            let rest = &s[hashes..];
            if rest.is_empty() || rest.starts_with(char::is_whitespace) {
                s = rest.trim_start();
            }
        }
        if let Some(rest) = s
            .strip_prefix("[ ]")
            .or_else(|| s.strip_prefix("[x]"))
            .or_else(|| s.strip_prefix("[X]"))
        {
            s = rest.trim_start();
        }
        // Strip bracketed tags like [BUG] or [Task 12]
        if let Some(rest) = s.strip_prefix('[')
            && let Some(close) = rest.find(']')
            && close <= 24
        {
            let after = rest[close + 1..].trim_start();
            if !after.is_empty() {
                s = after;
            }
        }
        // Strip numbered list prefix like "1. " or "12) "
        if let Some(rest) = strip_numbered_prefix(s) {
            s = rest;
        }
        // Strip structured prefixes like "Task 1/11:", "Task 12:", "Tarea 3:", "Step 2:", "PR #42:"
        if let Some(rest) = strip_labeled_prefix(s) {
            s = rest;
        }
        // Strip conventional commit prefixes like "fix(auth):" or "feat:"
        if let Some(rest) = strip_conventional_prefix(s) {
            s = rest;
        }
        // Strip test harness directives like "!say " or "!run "
        let lower = s.to_ascii_lowercase();
        for directive in DIRECTIVES {
            if let Some(rest) = lower.strip_prefix(directive)
                && (rest.is_empty() || rest.starts_with(char::is_whitespace))
            {
                s = s[directive.len()..].trim_start();
                break;
            }
        }
        // Strip conversational leading fillers like "When ", "Please ", "Por favor "
        let lower = s.to_ascii_lowercase();
        for filler in LEADING_FILLERS {
            if lower.starts_with(filler) {
                let candidate = s[filler.len()..].trim_start();
                if !candidate.is_empty() {
                    s = candidate;
                    break;
                }
            }
        }
        if s == before {
            break;
        }
    }
    s
}

fn strip_numbered_prefix(s: &str) -> Option<&str> {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 4 {
        return None;
    }
    let rest = &s[digits..];
    let after = rest
        .strip_prefix(". ")
        .or_else(|| rest.strip_prefix(") "))
        .or_else(|| rest.strip_prefix(": "))?;
    let trimmed = after.trim_start();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn strip_labeled_prefix(s: &str) -> Option<&str> {
    let lower = s.to_ascii_lowercase();
    for label in ["task", "tarea", "step", "paso", "issue", "pr", "ticket"] {
        let Some(rest) = lower.strip_prefix(label) else {
            continue;
        };
        if !rest.starts_with([' ', '#', ':']) {
            continue;
        }
        let colon = s.find(':')?;
        if colon > 28 {
            return None;
        }
        let after = s[colon + 1..].trim_start();
        if !after.is_empty() {
            return Some(after);
        }
    }
    None
}

fn strip_conventional_prefix(s: &str) -> Option<&str> {
    let colon = s.find(':')?;
    if colon == 0 || colon > 28 {
        return None;
    }
    let head = s[..colon].trim();
    let lower = head.to_ascii_lowercase();
    let kind = lower.split('(').next().unwrap_or("").trim_end_matches('!');
    if !CONVENTIONAL_PREFIXES.contains(&kind) {
        return None;
    }
    let after = s[colon + 1..].trim_start();
    (!after.is_empty()).then_some(after)
}

fn trim_token(raw: &str) -> &str {
    raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
        .trim_matches(['-', '_'])
}

fn format_title_word(word: &str) -> String {
    if word.contains('-') {
        return word
            .split('-')
            .filter(|part| !part.is_empty())
            .map(format_single_segment)
            .collect::<Vec<_>>()
            .join("-");
    }
    format_single_segment(word)
}

fn format_single_segment(seg: &str) -> String {
    if seg.is_empty() {
        return String::new();
    }
    let alpha_count = seg.chars().filter(|c| c.is_alphabetic()).count();
    let upper_count = seg.chars().filter(|c| c.is_uppercase()).count();
    // Preserve acronyms (RLS, UI, API, QA, PR) and mixed-case brand/tech tokens (iOS, SwiftUI, BoardUI).
    if alpha_count > 0 && upper_count == alpha_count && seg.chars().count() <= 5 {
        return seg.to_owned();
    }
    if upper_count > 0 && seg.chars().skip(1).any(char::is_uppercase) {
        return seg.to_owned();
    }
    let mut chars = seg.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(seg.len());
    for ch in first.to_uppercase() {
        out.push(ch);
    }
    for ch in chars {
        for low in ch.to_lowercase() {
            out.push(low);
        }
    }
    out
}

fn fnv1a_32_salted(text: &str, salt: u32) -> u32 {
    let mut hash = 0x811c_9dc5_u32 ^ salt;
    for byte in text.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

const WORKTREE_BRANCH_PREFIX: &str = "work";
const WORKTREE_BRANCH_SLUG_MAX: usize = 40;

fn fold_slug_char(ch: char) -> char {
    match ch {
        'á' => 'a',
        'é' => 'e',
        'í' => 'i',
        'ó' => 'o',
        'ú' | 'ü' => 'u',
        'ñ' => 'n',
        ch if ch.is_ascii_alphanumeric() => ch,
        _ => '-',
    }
}

pub(crate) fn slug(text: &str, max: usize) -> String {
    let mut slug = String::new();
    for ch in text.chars().flat_map(char::to_lowercase) {
        let ch = fold_slug_char(ch);
        if ch != '-' || !(slug.is_empty() || slug.ends_with('-')) {
            slug.push(ch);
        }
        if slug.len() >= max {
            break;
        }
    }
    slug.trim_end_matches('-').to_owned()
}

pub(crate) fn worktree_branch(task: &str, agent_id: &str) -> String {
    let title = task
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or(task);
    let body = sanitize_branch_slug(title, WORKTREE_BRANCH_SLUG_MAX);
    let suffix = sanitize_branch_suffix(agent_id, &body);
    if body.is_empty() {
        format!("{WORKTREE_BRANCH_PREFIX}/{suffix}")
    } else {
        format!("{WORKTREE_BRANCH_PREFIX}/{body}-{suffix}")
    }
}

fn sanitize_branch_slug(text: &str, max: usize) -> String {
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut kept_len = 0usize;

    let flush = |tokens: &mut Vec<String>, current: &mut String, kept_len: &mut usize| {
        if current.is_empty() {
            return;
        }
        let token = std::mem::take(current);
        if token.contains("mh") || token.contains("mangoharness") {
            return;
        }
        if tokens.last().is_some_and(|prev| prev.ends_with("mango")) && token.starts_with("harness")
        {
            if let Some(removed) = tokens.pop() {
                *kept_len = kept_len.saturating_sub(removed.len() + 1);
            }
            return;
        }
        *kept_len += token.len() + usize::from(!tokens.is_empty());
        tokens.push(token);
    };

    for ch in text.chars().flat_map(char::to_lowercase) {
        let ch = fold_slug_char(ch);
        if ch == '-' {
            flush(&mut tokens, &mut current, &mut kept_len);
            if kept_len >= max && tokens.last().is_none_or(|last| !last.ends_with("mango")) {
                break;
            }
        } else if current.len() < max.saturating_add(32) {
            current.push(ch);
        }
    }
    flush(&mut tokens, &mut current, &mut kept_len);

    let mut out = tokens.join("-");
    if out.len() > max {
        out.truncate(max);
        while out.ends_with('-') {
            out.pop();
        }
    }
    out
}

fn sanitize_branch_suffix(agent_id: &str, body: &str) -> String {
    let raw = agent_id.rsplit('-').next().unwrap_or(agent_id);
    let candidate = slug(raw, 24);
    let forbidden = candidate.is_empty()
        || candidate.contains("mh")
        || candidate.contains("mango-harness")
        || candidate.contains("mangoharness")
        || (body.ends_with("mango") && candidate.starts_with("harness"));
    if forbidden {
        format!("{:08x}", fnv1a_32(agent_id))
    } else {
        candidate
    }
}

fn fnv1a_32(text: &str) -> u32 {
    let mut hash = 0x811c_9dc5_u32;
    for byte in text.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_name_is_never_reused() {
        let mut live = HashSet::new();
        for roll in 0..(NAMES.len() as u32 * 2 + 5) {
            let name = pick(&live, &HashSet::new(), roll.wrapping_mul(2_654_435_761));
            assert!(live.insert(name.clone()), "{name} was live");
        }
    }

    #[test]
    fn a_name_is_free_again_once_its_agent_is_gone() {
        let live: HashSet<_> = NAMES[1..].iter().map(|name| (*name).to_owned()).collect();
        assert_eq!(pick(&live, &HashSet::new(), 41), NAMES[0]);
    }

    #[test]
    fn a_name_waits_while_another_agent_has_its_avatar() {
        let live: HashSet<_> = NAMES[2..].iter().map(|name| (*name).to_owned()).collect();
        let taken = HashSet::from(["tito".to_owned()]);
        for roll in 0..20 {
            assert_eq!(pick(&live, &taken, roll), "Brisa");
        }
    }

    #[test]
    fn a_name_with_its_own_avatar_uses_it_even_if_another_agent_has_it() {
        let taken = HashSet::from(["brisa".to_owned()]);
        for roll in 0..20 {
            assert_eq!(avatar("Brisa", &taken, roll).shape, "brisa");
        }
    }

    #[test]
    fn another_name_gets_a_free_avatar_while_there_is_one() {
        let mut taken = HashSet::new();
        for roll in 0..AGENT_SHAPES.len() as u32 {
            let shape = avatar("Pipo", &taken, roll.wrapping_mul(2_654_435_761)).shape;
            assert!(AGENT_SHAPES.contains(&shape.as_str()), "{shape}");
            assert!(taken.insert(shape), "a free avatar was left");
        }
        let shared = avatar("Pipo", &taken, 7).shape;
        assert!(AGENT_SHAPES.contains(&shared.as_str()), "{shared}");
    }

    #[test]
    fn slugs_are_safe_for_branches_and_folders() {
        assert_eq!(
            slug("Toño: arregla el botón!!", 40),
            "tono-arregla-el-boton"
        );
        assert_eq!(slug("  ../../etc  ", 40), "etc");
        assert_eq!(slug("abc def", 4), "abc");
    }

    #[test]
    fn worktree_branches_use_neutral_prefix_and_strip_forbidden_terms() {
        assert_eq!(
            worktree_branch("!run pwd > where.txt\n!say Listo.", "nori-1a2b3c"),
            "work/run-pwd-where-txt-1a2b3c"
        );
        assert_eq!(
            worktree_branch(
                "Fix mh-runtime and mango-harness worktree prefix",
                "mango-harness-1a2a5b390c6e229"
            ),
            "work/fix-runtime-and-worktree-prefix-1a2a5b390c6e229"
        );
        assert_eq!(
            worktree_branch(
                "Update MH/cli + MangoHarnessd + mango mh harness",
                "tito-ab12"
            ),
            "work/update-cli-ab12"
        );
        assert_eq!(
            worktree_branch("mh mango-harness", "mango-harness-9f01"),
            "work/9f01"
        );
        assert_eq!(worktree_branch("!!! ---", "nori-00ff"), "work/00ff");
        assert_eq!(
            worktree_branch("Corregir prefijo de branches automáticas", "nori-deadbeef"),
            "work/corregir-prefijo-de-branches-automaticas-deadbeef"
        );

        let mh_id = worktree_branch("Fix bug", "mh");
        assert!(mh_id.starts_with("work/fix-bug-"), "{mh_id}");
        assert!(!mh_id.contains("mh"), "{mh_id}");
        assert!(!mh_id.contains("mango-harness"), "{mh_id}");

        let joined_id = worktree_branch("mango", "mango-harness");
        assert!(joined_id.starts_with("work/mango-"), "{joined_id}");
        assert!(!joined_id.contains("mango-harness"), "{joined_id}");
        assert!(!joined_id.contains("mh"), "{joined_id}");

        let underscore_id = worktree_branch("Fix bug", "nori-mango_harness");
        assert!(
            underscore_id.starts_with("work/fix-bug-"),
            "{underscore_id}"
        );
        assert!(!underscore_id.contains("mango-harness"), "{underscore_id}");
        assert!(!underscore_id.contains("mh"), "{underscore_id}");

        let boundary = format!("{} mango-harness", "a".repeat(35));
        let boundary_branch = worktree_branch(&boundary, "nori-1234");
        assert!(
            !boundary_branch.contains("mango-harness"),
            "{boundary_branch}"
        );
        assert!(!boundary_branch.contains("mh"), "{boundary_branch}");
        assert!(boundary_branch.starts_with("work/"), "{boundary_branch}");
    }

    #[test]
    fn task_name_derives_concise_clean_short_names() {
        assert_eq!(
            task_name("Task 1/11: Remove the left sidebar bottom footer"),
            "Remove Left Sidebar"
        );
        assert_eq!(
            task_name("Task 12: When deploying an agent, give it a task-specific avatar"),
            "Deploying Agent"
        );
        assert_eq!(
            task_name("fix(auth): Refresh expired OAuth token on retry"),
            "Refresh Expired OAuth"
        );
        assert_eq!(
            task_name("#shield arregla las políticas RLS de auditoría"),
            "Arregla Políticas RLS"
        );
        assert_eq!(
            task_name("Investigate MED-909 latency spike in checkout"),
            "Investigate MED-909 Latency"
        );
        assert_eq!(task_name("!say Listo."), "Listo");
        assert_eq!(task_name("!wait"), FALLBACK_TASK_NAME);
        assert_eq!(task_name("   !!! ---   "), FALLBACK_TASK_NAME);

        let long = task_name("Supercalifragilisticexpialidociousimplementation");
        assert!(long.chars().count() <= TASK_NAME_MAX_CHARS, "{long}");

        let live = HashSet::from(["Remove Left Sidebar".to_owned()]);
        assert_eq!(
            unique_name("remove left sidebar", &live),
            "remove left sidebar 2"
        );
    }

    #[test]
    fn task_avatar_is_deterministic_categorized_and_avoids_collisions() {
        let a = task_avatar("Fix RLS policies for audit log");
        let b = task_avatar("Task 4/11: Fix RLS policies for audit log");
        assert_eq!(a, b);
        assert!(FOLD_SHAPES.contains(&a.shape.as_str()), "{a:?}");
        assert!(a.color.starts_with('#') && a.color.len() == 7, "{a:?}");
        assert!(a.expression.is_some(), "{a:?}");
        assert!(["shield", "diamond", "pocket"].contains(&a.shape.as_str()));

        let ui = task_avatar("Polish dark mode sidebar avatar layout");
        assert!(["flower", "petal", "heart"].contains(&ui.shape.as_str()));

        let bug = task_avatar("Fix crash in checkout payment flow");
        assert!(["star", "pocket", "diamond"].contains(&bug.shape.as_str()));

        let mut taken = HashSet::new();
        for i in 0..FOLD_SHAPES.len() {
            let av = task_avatar_for_dispatch(&format!("Fix bug number {i}"), &taken, &taken);
            assert!(FOLD_SHAPES.contains(&av.shape.as_str()));
            assert!(taken.insert(av.shape), "collision before exhausting shapes");
        }
        // When all 9 panel shapes are occupied, active working shapes are still avoided first.
        let active_only: HashSet<String> =
            FOLD_SHAPES[..8].iter().map(|s| (*s).to_owned()).collect();
        let fallback = task_avatar_for_dispatch("Fix checkout error", &taken, &active_only);
        assert_eq!(fallback.shape, FOLD_SHAPES[8]);

        let merged = merge_avatar_override(
            a.clone(),
            &AgentAvatar {
                shape: "flower".into(),
                color: String::new(),
                expression: None,
            },
        );
        assert_eq!(merged.shape, "flower");
        assert_eq!(merged.color, a.color);
        assert_eq!(merged.expression, a.expression);
    }
}
