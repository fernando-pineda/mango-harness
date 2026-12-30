#[cfg(test)]
use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use mh_protocol::WorkspaceState;
use mh_protocol::agents::{Agent, AgentAvatar};
use mh_protocol::settings::Avatar;
use rune::{El, col, el, row, text};

use crate::app::AppState;
use crate::avatar;
use crate::theme::Tokens;
use crate::ui::{self, sans};

const SEGMENT_CACHE_LIMIT: usize = 1024;

#[derive(Clone, Debug)]
pub enum MentionAvatar {
    Chief(Avatar),
    Agent(AgentAvatar),
}

#[derive(Clone, Debug)]
pub struct MentionTarget {
    pub name: String,
    pub lower: String,
    pub avatar: MentionAvatar,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Segment {
    Text(String),
    Mention { matched: String, target_idx: usize },
}

#[derive(Clone)]
pub struct Targets {
    version: u64,
    pub items: Rc<[MentionTarget]>,
}

struct TargetsEntry {
    fast_key: Option<(u64, u64, u64)>,
    version: u64,
    items: Rc<[MentionTarget]>,
}

struct SegmentEntry {
    version: u64,
    segments: Rc<[Segment]>,
}

impl Targets {
    pub fn version(&self) -> u64 {
        self.version
    }
}

#[derive(Default)]
pub struct MentionCache {
    targets: RefCell<Option<TargetsEntry>>,
    segments: RefCell<HashMap<String, SegmentEntry>>,
    #[cfg(test)]
    target_builds: Cell<u64>,
    #[cfg(test)]
    split_builds: Cell<u64>,
}

impl MentionCache {
    pub fn targets_for(&self, s: &AppState) -> Targets {
        let revs = s.client.revs();
        let fast_key = (s.client_epoch(), revs.roster, revs.settings);
        if let Some(entry) = self.targets.borrow().as_ref()
            && entry.fast_key == Some(fast_key)
        {
            return Targets {
                version: entry.version,
                items: entry.items.clone(),
            };
        }
        let state = s.client.state();
        let version = targets_version(state);
        if let Some(entry) = self.targets.borrow_mut().as_mut()
            && entry.version == version
        {
            entry.fast_key = Some(fast_key);
            return Targets {
                version,
                items: entry.items.clone(),
            };
        }
        let items: Rc<[MentionTarget]> = targets(state).into();
        #[cfg(test)]
        self.target_builds.set(self.target_builds.get() + 1);
        *self.targets.borrow_mut() = Some(TargetsEntry {
            fast_key: Some(fast_key),
            version,
            items: items.clone(),
        });
        Targets { version, items }
    }

    pub fn targets(&self, state: &WorkspaceState) -> Targets {
        let version = targets_version(state);
        if let Some(entry) = self.targets.borrow().as_ref()
            && entry.version == version
        {
            return Targets {
                version,
                items: entry.items.clone(),
            };
        }
        let items: Rc<[MentionTarget]> = targets(state).into();
        #[cfg(test)]
        self.target_builds.set(self.target_builds.get() + 1);
        *self.targets.borrow_mut() = Some(TargetsEntry {
            fast_key: None,
            version,
            items: items.clone(),
        });
        Targets { version, items }
    }

    pub fn segments(&self, targets: &Targets, text: &str) -> Rc<[Segment]> {
        let cached = self
            .segments
            .borrow()
            .get(text)
            .filter(|entry| entry.version == targets.version)
            .map(|entry| entry.segments.clone());
        if let Some(segments) = cached {
            return segments;
        }
        let segments: Rc<[Segment]> = split_mentions(text, &targets.items).into();
        #[cfg(test)]
        self.split_builds.set(self.split_builds.get() + 1);
        let mut cache = self.segments.borrow_mut();
        if cache.len() >= SEGMENT_CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(
            text.to_owned(),
            SegmentEntry {
                version: targets.version,
                segments: segments.clone(),
            },
        );
        segments
    }

    #[cfg(test)]
    pub(crate) fn target_builds(&self) -> u64 {
        self.target_builds.get()
    }

    #[cfg(test)]
    pub(crate) fn split_builds(&self) -> u64 {
        self.split_builds.get()
    }
}

fn hash_avatar(avatar: &Avatar, hasher: &mut DefaultHasher) {
    avatar.expression.hash(hasher);
    avatar.shape.hash(hasher);
    avatar.color.hash(hasher);
}

fn targets_version(state: &WorkspaceState) -> u64 {
    let mut hasher = DefaultHasher::new();
    let chief = &state.settings.chief;
    chief.name.hash(&mut hasher);
    hash_avatar(&chief.avatar, &mut hasher);
    state.agents.agents.len().hash(&mut hasher);
    for agent in &state.agents.agents {
        agent.id.hash(&mut hasher);
        agent.name.hash(&mut hasher);
        agent.avatar.shape.hash(&mut hasher);
        agent.avatar.color.hash(&mut hasher);
        agent.avatar.expression.hash(&mut hasher);
    }
    hasher.finish()
}

fn deployed_avatar(agent: &Agent, state: &WorkspaceState) -> MentionAvatar {
    match avatar::deployed_avatar(agent, &state.settings) {
        Some(fold) => MentionAvatar::Chief(fold),
        None => MentionAvatar::Agent(agent.avatar.clone()),
    }
}

pub fn targets(state: &WorkspaceState) -> Vec<MentionTarget> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    let mut push = |name: String, avatar: MentionAvatar| {
        let trimmed = name.trim();
        if trimmed.len() < 2 {
            return;
        }
        let lower = trimmed.to_lowercase();
        if seen.contains(&lower) {
            return;
        }
        seen.push(lower.clone());
        out.push(MentionTarget {
            name: trimmed.to_owned(),
            lower,
            avatar,
        });
    };

    let chief = &state.settings.chief;
    if !chief.name.trim().is_empty() {
        push(
            chief.name.clone(),
            MentionAvatar::Chief(chief.avatar.clone()),
        );
    }
    push(
        super::texts::CHIEF_DEFAULT_NAME
            .get(mh_i18n::Lang::En)
            .into(),
        MentionAvatar::Chief(chief.avatar.clone()),
    );

    for agent in &state.agents.agents {
        push(agent.name.clone(), deployed_avatar(agent, state));
    }

    out.sort_by_key(|a| std::cmp::Reverse(a.lower.len()));
    out
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn match_ci(input: &str, lower: &str) -> Option<usize> {
    let mut wanted = lower.chars().peekable();
    for (offset, ch) in input.char_indices() {
        for folded in ch.to_lowercase() {
            if wanted.next() != Some(folded) {
                return None;
            }
        }
        if wanted.peek().is_none() {
            return Some(offset + ch.len_utf8());
        }
    }
    None
}

fn find_target(input: &str, after: usize, targets: &[MentionTarget]) -> Option<(usize, usize)> {
    let rest = &input[after..];
    for (idx, target) in targets.iter().enumerate() {
        let Some(len) = match_ci(rest, &target.lower) else {
            continue;
        };
        let end = after + len;
        let next_is_word = input[end..].chars().next().is_some_and(is_word_char);
        if !next_is_word {
            return Some((idx, end));
        }
    }
    None
}

pub fn split_mentions(input: &str, targets: &[MentionTarget]) -> Vec<Segment> {
    if targets.is_empty() || input.is_empty() {
        return vec![Segment::Text(input.to_owned())];
    }
    let mut out = Vec::new();
    let mut text_start = 0usize;
    let mut at = 0usize;
    let mut in_code = false;
    let mut prev_is_word = false;
    while at < input.len() {
        let Some(ch) = input[at..].chars().next() else {
            break;
        };
        if ch == '`' {
            in_code = !in_code;
            at += 1;
            prev_is_word = false;
            continue;
        }
        if !in_code && ch == '@' && !prev_is_word {
            let after = at + 1;
            if let Some((target_idx, end)) = find_target(input, after, targets) {
                if at > text_start {
                    out.push(Segment::Text(input[text_start..at].to_owned()));
                }
                out.push(Segment::Mention {
                    matched: input[at..end].to_owned(),
                    target_idx,
                });
                prev_is_word = input[..end].chars().next_back().is_some_and(is_word_char);
                at = end;
                text_start = end;
                continue;
            }
        }
        prev_is_word = is_word_char(ch);
        at += ch.len_utf8();
    }
    if text_start < input.len() {
        out.push(Segment::Text(input[text_start..].to_owned()));
    }
    out
}

fn has_mention(segments: &[Segment]) -> bool {
    segments
        .iter()
        .any(|segment| matches!(segment, Segment::Mention { .. }))
}

pub fn has_mentions(input: &str, targets: &[MentionTarget]) -> bool {
    has_mention(&split_mentions(input, targets))
}

fn mini_avatar(target: &MentionTarget) -> El {
    match &target.avatar {
        MentionAvatar::Chief(av) => avatar::chief(av, 16.0),
        MentionAvatar::Agent(av) => avatar::agent(av, 16.0),
    }
}

fn render_inline_line(
    s: &AppState,
    t: &Tokens,
    line: &str,
    targets: &Targets,
    font_size: f32,
    line_height: f32,
) -> El {
    let segs = s.mentions.segments(targets, line);
    let mut wrap_row = row().flex_wrap().center_y().gap(0.0);
    for seg in segs.iter() {
        match seg {
            Segment::Text(chunk) => {
                for piece in chunk.split_inclusive(' ') {
                    if piece.is_empty() {
                        continue;
                    }
                    wrap_row = wrap_row.child(
                        text(piece.to_owned())
                            .font(sans(font_size, 400.0, line_height, 0.001))
                            .color(t.text)
                            .selectable(true),
                    );
                }
            }
            Segment::Mention {
                matched,
                target_idx,
            } => {
                let target = &targets.items[*target_idx];
                wrap_row = wrap_row.child(
                    row()
                        .center_y()
                        .gap(4.0)
                        .px(4.0)
                        .py(1.0)
                        .mx(1.0)
                        .radius(6.0)
                        .fill(t.board.background_tertiary_default)
                        .child(mini_avatar(target))
                        .child(
                            text(matched.clone())
                                .font(sans(font_size, 500.0, line_height, -0.002))
                                .color(t.text)
                                .selectable(true),
                        ),
                );
            }
        }
    }
    wrap_row
}

pub fn render_owner_text(s: &AppState, t: &Tokens, body: &str) -> El {
    let targets = s.mentions.targets(s.client.state());
    let body_segments = s.mentions.segments(&targets, body);
    if !has_mention(&body_segments) {
        return text(body.to_owned())
            .font(sans(13.5, 400.0, 21.06, 0.001))
            .color(t.text)
            .wrap()
            .wrap_anywhere()
            .shrink()
            .selectable(true);
    }
    let mut lines = col().gap(2.0).shrink().min_w(0.0);
    for line in body.lines() {
        lines = lines.child(render_inline_line(s, t, line, &targets, 13.5, 21.06));
    }
    lines
}

fn fence_marker(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start();
    let ch = trimmed.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|c| *c == ch).count();
    (count >= 3).then_some((ch, count))
}

fn closes_fence(line: &str, open: (char, usize)) -> bool {
    let trimmed = line.trim();
    trimmed.chars().count() >= open.1 && trimmed.chars().all(|c| c == open.0)
}

fn is_ordered_item(line: &str) -> bool {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 9 {
        return false;
    }
    let rest = &line[digits..];
    let Some(after) = rest.strip_prefix(['.', ')']) else {
        return false;
    };
    after.chars().next().is_some_and(char::is_whitespace)
}

fn is_rule_line(line: &str) -> bool {
    let trimmed = line.trim();
    let Some(first) = trimmed.chars().next() else {
        return false;
    };
    if !matches!(first, '-' | '*' | '_') {
        return false;
    }
    let mut marks = 0;
    for c in trimmed.chars() {
        if c == first {
            marks += 1;
        } else if c != ' ' && c != '\t' {
            return false;
        }
    }
    marks >= 3
}

fn is_table_line(lines: &[&str], index: usize) -> bool {
    let line = lines[index].trim_start();
    if line.starts_with('|') {
        return true;
    }
    if !line.contains('|') {
        return false;
    }
    let delim = |line: &str| {
        let trimmed = line.trim();
        !trimmed.is_empty()
            && trimmed.contains('|')
            && trimmed
                .chars()
                .all(|c| matches!(c, '|' | ':' | '-' | ' ' | '\t'))
    };
    delim(line)
        && (lines.get(index + 1).is_some_and(|next| next.contains('|'))
            || index
                .checked_sub(1)
                .is_some_and(|prev| lines[prev].contains('|')))
        || lines.get(index + 1).is_some_and(|next| delim(next))
        || index.checked_sub(1).is_some_and(|prev| delim(lines[prev]))
}

fn is_rich_inline(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    line.contains('`')
        || line.contains("~~")
        || line.contains('[')
        || line.contains("](")
        || line.contains("<http")
        || line.contains("https://")
        || line.contains("http://")
        || line.contains("file://")
        || line.contains('*')
        || line.contains('_')
}

pub fn render_prose(s: &AppState, t: &Tokens, body: &str, writing: bool, max_w: f32) -> El {
    use crate::ui::file_link::{ProsePart, contains_inline_media_candidate, extract_prose_parts};

    if !contains_inline_media_candidate(body.as_bytes()) {
        return render_prose_chunk(s, t, body, writing, max_w);
    }

    // While streaming, only extract inline media from completed lines so partial
    // `file://` paths never trigger premature fetches.
    let (completed, trailing) = if writing {
        match body.rfind('\n') {
            Some(at) => (&body[..=at], Some(&body[at + 1..])),
            None => return render_prose_chunk(s, t, body, true, max_w),
        }
    } else {
        (body, None)
    };

    let parts = extract_prose_parts(completed);
    let has_media = parts.iter().any(|p| matches!(p, ProsePart::Media(_)));
    if !has_media {
        return render_prose_chunk(s, t, body, writing, max_w);
    }

    let mut stack = col().w_full().max_w(max_w).gap(8.0);
    let last_idx = parts.len().saturating_sub(1);
    for (idx, part) in parts.iter().enumerate() {
        match part {
            ProsePart::Markdown(chunk) => {
                let is_tail = trailing.is_none() && idx == last_idx;
                stack = stack.child(render_prose_chunk(s, t, chunk, writing && is_tail, max_w));
            }
            ProsePart::Media(items) if !items.is_empty() => {
                stack = stack.child(super::attachments::chat_file_media(s, t, items, max_w));
            }
            ProsePart::Media(_) => {}
        }
    }
    if let Some(tail) = trailing
        && !tail.is_empty()
    {
        stack = stack.child(render_prose_chunk(s, t, tail, true, max_w));
    }
    el().w_full().max_w(max_w).child(stack)
}

fn render_prose_chunk(s: &AppState, t: &Tokens, body: &str, writing: bool, max_w: f32) -> El {
    let targets = s.mentions.targets(s.client.state());
    let body_segments = s.mentions.segments(&targets, body);
    if !has_mention(&body_segments) {
        return ui::markdown(t, body, writing).max_w(max_w);
    }
    let mut blocks = col().w_full().max_w(max_w).gap(8.0);
    let mut fence: Option<(char, usize)> = None;
    let mut md_buf = String::new();
    let mut in_list = false;
    let flush_md = |blocks: El, buf: &mut String, streaming: bool| -> El {
        if buf.trim().is_empty() {
            buf.clear();
            return blocks;
        }
        let chunk = std::mem::take(buf);
        blocks.child(ui::markdown(t, &chunk, streaming).max_w(max_w))
    };

    let lines: Vec<&str> = body.lines().collect();
    let last_line = lines.len().saturating_sub(1);
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if let Some(open) = fence {
            md_buf.push_str(line);
            md_buf.push('\n');
            if closes_fence(line, open) {
                fence = None;
            }
            continue;
        }
        if let Some(open) = fence_marker(line) {
            fence = Some(open);
            in_list = false;
            md_buf.push_str(line);
            md_buf.push('\n');
            continue;
        }
        let item = trimmed.starts_with("- ")
            || trimmed.starts_with("* ")
            || trimmed.starts_with("+ ")
            || is_ordered_item(trimmed);
        let indented_item = in_list && (line.starts_with("  ") || line.starts_with('\t'));
        let is_structured = trimmed.starts_with('#')
            || trimmed.starts_with('>')
            || item
            || indented_item
            || is_rule_line(trimmed)
            || is_table_line(&lines, index);
        if is_structured {
            if item {
                in_list = true;
            } else if !indented_item && !trimmed.is_empty() && !is_table_line(&lines, index) {
                in_list = false;
            }
        }
        let rich = is_rich_inline(line);
        let line_segments = s.mentions.segments(&targets, line);
        if !is_structured
            && has_mention(&line_segments)
            && !rich
            && !(writing && index == last_line)
        {
            blocks = flush_md(blocks, &mut md_buf, false);
            let clean = line.replace("**", "");
            blocks = blocks.child(render_inline_line(s, t, &clean, &targets, 14.0, 22.0));
        } else {
            md_buf.push_str(line);
            md_buf.push('\n');
        }
    }
    blocks = flush_md(blocks, &mut md_buf, writing);
    el().w_full().max_w(max_w).child(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> WorkspaceState {
        mh_fixtures::demo()
    }

    #[test]
    fn markdown_blocks_with_mentions_stay_structured() {
        assert_eq!(fence_marker("```rust"), Some(('`', 3)));
        assert_eq!(fence_marker("~~~"), Some(('~', 3)));
        assert!(closes_fence("```", ('`', 3)));
        assert!(is_ordered_item("12. listo"));
        assert!(!is_ordered_item("1234567890. no"));
        assert!(is_rule_line("---"));
        let table = ["| a | b |", "|---|---|", "| 1 | 2 |"];
        assert!(is_table_line(&table, 0));
        let outerless = ["a | b", "--- | ---", "1 | 2"];
        assert!(is_table_line(&outerless, 0));
        assert!(is_table_line(&outerless, 1));
        assert!(is_table_line(&outerless, 2));
        assert!(is_rich_inline("mira [el PR](https://a.mx)"));
        assert!(!is_rich_inline("hola Chief"));
    }

    fn mentions(input: &str, targets: &[MentionTarget]) -> Vec<String> {
        split_mentions(input, targets)
            .into_iter()
            .filter_map(|segment| match segment {
                Segment::Mention {
                    matched,
                    target_idx,
                } => Some(format!("{}:{}", matched, targets[target_idx].name)),
                Segment::Text(_) => None,
            })
            .collect()
    }

    #[test]
    fn mentions_require_an_explicit_at_sign() {
        let state = state();
        let list = targets(&state);
        assert!(mentions("tito", &list).is_empty());
        assert!(mentions("Tito", &list).is_empty());
        assert_eq!(
            mentions("Levanta un @tito para #mango-harness", &list),
            ["@tito:Tito"]
        );
        assert_eq!(mentions("@Tito", &list), ["@Tito:Tito"]);
        assert_eq!(mentions("@milo", &list), ["@milo:Milo"]);
        assert_eq!(mentions("@Chief", &list), ["@Chief:Chief"]);
        assert!(mentions("Chief", &list).is_empty());
        // Legacy saved agent profiles in settings.agents are no longer mention targets.
        assert!(mentions("@Reviewer", &list).is_empty());
    }

    #[test]
    fn mentions_skip_code_spans_and_keep_word_boundaries() {
        let state = state();
        let list = targets(&state);
        assert!(mentions("usa `@tito` en el ejemplo", &list).is_empty());
        assert_eq!(mentions("`codigo` y @Tito.", &list), ["@Tito:Tito"]);
        assert!(mentions("@titos", &list).is_empty());
        assert!(mentions("mail@tito.com", &list).is_empty());
    }

    #[test]
    fn targets_and_segments_are_cached_between_renders() {
        let state = AppState::with(state());
        let t = state.tokens();
        let prose = "Levanta un @tito para #mango-harness";
        let owner = "tito sin arroba y @tito";
        let _ = render_prose(&state, &t, prose, false, 632.0);
        let _ = render_owner_text(&state, &t, owner);
        assert_eq!(state.mentions.target_builds(), 1);
        let splits = state.mentions.split_builds();
        assert!(splits >= 2);
        let first = state.mentions.targets(state.client.state());
        for _ in 0..8 {
            let _ = render_prose(&state, &t, prose, false, 632.0);
            let _ = render_owner_text(&state, &t, owner);
            let again = state.mentions.targets(state.client.state());
            assert!(Rc::ptr_eq(&first.items, &again.items));
        }
        assert_eq!(state.mentions.target_builds(), 1);
        assert_eq!(state.mentions.split_builds(), splits);
    }

    #[test]
    fn cached_mentions_follow_relevant_agents_not_prs_or_diffs() {
        let mut app = AppState::with(state());
        let t = app.tokens();
        let text = "Levanta un @tito para #mango-harness";
        let _ = render_prose(&app, &t, text, false, 632.0);
        let first = app.mentions.targets(app.client.state());
        let target_builds = app.mentions.target_builds();
        let split_builds = app.mentions.split_builds();

        app.edit_offline(|state| {
            let deployed = &mut state.agents.agents[1];
            deployed.task.push_str(" with more details");
            deployed.output.push_str(" +1");
            deployed.answer.push_str(" more");
            deployed.inspector = None;
        });
        let _ = render_prose(&app, &t, text, false, 632.0);
        let same = app.mentions.targets(app.client.state());
        assert!(Rc::ptr_eq(&first.items, &same.items));
        assert_eq!(app.mentions.target_builds(), target_builds);
        assert_eq!(app.mentions.split_builds(), split_builds);

        app.edit_offline(|state| {
            state.agents.agents[0].avatar.shape = "star".into();
        });
        let _ = render_prose(&app, &t, text, false, 632.0);
        let rebuilt = app.mentions.targets(app.client.state());
        assert!(!Rc::ptr_eq(&first.items, &rebuilt.items));
        assert_eq!(app.mentions.target_builds(), target_builds + 1);
        assert_eq!(app.mentions.split_builds(), split_builds + 1);

        app.edit_offline(|state| {
            state.agents.agents[1].avatar.expression = Some("focused".into());
        });
        let _ = render_prose(&app, &t, text, false, 632.0);
        let expr_rebuilt = app.mentions.targets(app.client.state());
        assert!(!Rc::ptr_eq(&rebuilt.items, &expr_rebuilt.items));
        assert_eq!(app.mentions.target_builds(), target_builds + 2);
    }
}
