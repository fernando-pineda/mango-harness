use mh_protocol::WorkspaceState;
use mh_protocol::agents::Agent;
use mh_protocol::settings::Avatar;
use rune::{El, col, el, row, text};

use crate::app::AppState;
use crate::avatar;
use crate::theme::Tokens;
use crate::ui::{self, sans};

#[derive(Clone, Debug)]
pub enum MentionAvatar {
    Chief(Avatar),
    Agent(Box<Agent>),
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

    for profile in &state.settings.agents {
        push(
            profile.name.clone(),
            MentionAvatar::Chief(profile.avatar.clone()),
        );
    }
    for agent in &state.agents.agents {
        push(
            agent.name.clone(),
            MentionAvatar::Agent(Box::new(agent.clone())),
        );
    }

    out.sort_by_key(|a| std::cmp::Reverse(a.lower.len()));
    out
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

pub fn split_mentions(input: &str, targets: &[MentionTarget]) -> Vec<Segment> {
    if targets.is_empty() || input.is_empty() {
        return vec![Segment::Text(input.to_owned())];
    }
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut out = Vec::new();
    let mut text_start = 0usize;
    let mut i = 0usize;
    let mut in_code = false;

    while i < chars.len() {
        let (byte_pos, ch) = chars[i];
        if ch == '`' {
            in_code = !in_code;
            i += 1;
            continue;
        }
        if !in_code {
            let prev_is_word = i > 0 && is_word_char(chars[i - 1].1);
            if !prev_is_word {
                let rest = &input[byte_pos..];
                let rest_lower = rest.to_lowercase();
                let found = targets.iter().enumerate().find_map(|(idx, target)| {
                    if !rest_lower.starts_with(&target.lower) {
                        return None;
                    }
                    let matched_chars = target.name.chars().count();
                    let end_char = i + matched_chars;
                    let end_byte = if end_char < chars.len() {
                        chars[end_char].0
                    } else {
                        input.len()
                    };
                    let next_is_word = end_char < chars.len() && is_word_char(chars[end_char].1);
                    if next_is_word {
                        return None;
                    }
                    Some((idx, end_char, end_byte))
                });
                if let Some((target_idx, end_char, end_byte)) = found {
                    if byte_pos > text_start {
                        out.push(Segment::Text(input[text_start..byte_pos].to_owned()));
                    }
                    out.push(Segment::Mention {
                        matched: input[byte_pos..end_byte].to_owned(),
                        target_idx,
                    });
                    i = end_char;
                    text_start = end_byte;
                    continue;
                }
            }
        }
        i += 1;
    }

    if text_start < input.len() {
        out.push(Segment::Text(input[text_start..].to_owned()));
    }
    out
}

pub fn has_mentions(input: &str, targets: &[MentionTarget]) -> bool {
    split_mentions(input, targets)
        .iter()
        .any(|s| matches!(s, Segment::Mention { .. }))
}

fn mini_avatar(s: &AppState, target: &MentionTarget) -> El {
    match &target.avatar {
        MentionAvatar::Chief(av) => avatar::chief(av, 16.0),
        MentionAvatar::Agent(agent) => avatar::deployed(agent, &s.client.state().settings, 16.0),
    }
}

fn render_inline_line(
    s: &AppState,
    t: &Tokens,
    line: &str,
    targets: &[MentionTarget],
    font_size: f32,
    line_height: f32,
) -> El {
    let segs = split_mentions(line, targets);
    let mut wrap_row = row().flex_wrap().center_y().gap(0.0);
    for seg in segs {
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
                let target = &targets[target_idx];
                wrap_row = wrap_row.child(
                    row()
                        .center_y()
                        .gap(4.0)
                        .px(4.0)
                        .py(1.0)
                        .mx(1.0)
                        .radius(6.0)
                        .fill(t.board.background_tertiary_default)
                        .child(mini_avatar(s, target))
                        .child(
                            text(matched)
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
    let all = targets(s.client.state());
    if !has_mentions(body, &all) {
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
        lines = lines.child(render_inline_line(s, t, line, &all, 13.5, 21.06));
    }
    lines
}

pub fn render_prose(s: &AppState, t: &Tokens, body: &str, writing: bool, max_w: f32) -> El {
    let all = targets(s.client.state());
    if !has_mentions(body, &all) {
        return ui::markdown(t, body, writing).max_w(max_w);
    }
    let mut blocks = col().w_full().max_w(max_w).gap(8.0);
    let mut in_fence = false;
    let mut md_buf = String::new();
    let flush_md = |blocks: El, buf: &mut String| -> El {
        if buf.trim().is_empty() {
            buf.clear();
            return blocks;
        }
        let chunk = std::mem::take(buf);
        blocks.child(ui::markdown(t, &chunk, writing).max_w(max_w))
    };

    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            md_buf.push_str(line);
            md_buf.push('\n');
            continue;
        }
        let is_structured = in_fence
            || trimmed.starts_with('#')
            || trimmed.starts_with('|')
            || trimmed.starts_with('>')
            || trimmed.starts_with("- ")
            || trimmed.starts_with("* ");
        if !is_structured && has_mentions(line, &all) {
            blocks = flush_md(blocks, &mut md_buf);
            let clean = line.replace("**", "");
            blocks = blocks.child(render_inline_line(s, t, &clean, &all, 14.0, 22.0));
        } else {
            md_buf.push_str(line);
            md_buf.push('\n');
        }
    }
    blocks = flush_md(blocks, &mut md_buf);
    el().w_full().max_w(max_w).child(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mentions_match_whole_words_and_skip_code_spans() {
        let mut state = WorkspaceState::default();
        state.settings.chief.name = "Chief".into();
        state
            .settings
            .agents
            .push(mh_protocol::settings::AgentProfile {
                id: "vera".into(),
                name: "Vera".into(),
                ..Default::default()
            });
        let list = targets(&state);
        let segs = split_mentions(
            "y que el Chief ofrezca crear a Vera en `Chief` y several",
            &list,
        );
        let mentions: Vec<&str> = segs
            .iter()
            .filter_map(|s| match s {
                Segment::Mention { matched, .. } => Some(matched.as_str()),
                Segment::Text(_) => None,
            })
            .collect();
        assert_eq!(mentions, vec!["Chief", "Vera"]);
    }
}
