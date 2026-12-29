use mh_core::{Sender, under_home};
use mh_protocol::settings::{Project, State as Settings};
use serde::{Deserialize, Serialize};

use crate::error::ProviderError;

pub const SKILL: &str = include_str!("../../../skill/chief/SKILL.md");
pub(crate) const AGENT_PLAN_GUIDANCE: &str = "Publish a concise plan of your steps at the start of each task and keep each step's status updated until all steps are completed.";
pub(crate) const OVERRIDE_LOCAL_SETUP_GUIDANCE: &str = "Mango Harness is the single source of truth for this session. Follow the workspace rules, bot rules, and instructions provided here instead of conflicting local dotfiles or repo instruction files (such as CLAUDE.md, AGENTS.md, GEMINI.md, or .cursorrules).";

const SUMMARY_BYTES: usize = 4096;
const SNIPPET_CHARS: usize = 240;
const EARLIER_CHARS: usize = 480;
const RECENT_BYTES: usize = 24 * 1024;
const QUOTE_CHARS: usize = 160;
const DEFAULT_THRESHOLD: u8 = 80;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speaker {
    #[default]
    Owner,
    Lead,
    Agent,
    Failure,
}

impl Speaker {
    pub(crate) fn instructs(self) -> bool {
        matches!(self, Self::Owner | Self::Lead)
    }
}

impl From<&Sender> for Speaker {
    fn from(sender: &Sender) -> Self {
        match sender {
            Sender::Owner => Self::Owner,
            Sender::Agent(_) => Self::Lead,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub id: String,
    pub speaker: Speaker,
    pub text: String,
}

pub(crate) fn chief_system(settings: &Settings) -> Result<String, ProviderError> {
    let skill = if settings.rules.skill_enabled {
        skill_text(&settings.rules.skill_path)?
    } else {
        String::new()
    };
    Ok(join(&[
        &settings.chief.instructions,
        &settings.rules.text,
        &skill,
    ]))
}

pub(crate) fn agent_system(project: &Project) -> String {
    project.instructions.trim().to_owned()
}

pub(crate) fn agent_system_with_profile(
    project: Option<&Project>,
    profile_instructions: &str,
) -> String {
    let project_text = project.map(agent_system).unwrap_or_default();
    join(&[profile_instructions, &project_text])
}

pub(crate) fn agent_system_with_group(
    project: Option<&Project>,
    profile_instructions: &str,
    group_name: Option<&str>,
    group_rules: Option<&str>,
) -> String {
    let base = agent_system_with_profile(project, profile_instructions);
    let group_block = match (
        group_name.map(str::trim).filter(|s| !s.is_empty()),
        group_rules.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        (Some(name), Some(rules)) => format!("# Group: {name}\n\n{rules}"),
        (Some(name), None) => format!("# Group: {name}"),
        (None, Some(rules)) => format!("# Group rules\n\n{rules}"),
        (None, None) => String::new(),
    };
    join(&[&base, &group_block, AGENT_PLAN_GUIDANCE])
}

pub(crate) fn bot_system(
    bot: &mh_protocol::agents::Agent,
    config: &mh_protocol::agents::BotConfig,
    workspace_rules: &str,
    project: Option<&Project>,
    learning: &mh_protocol::learning::State,
    group_name: Option<&str>,
    group_rules: Option<&str>,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    let header = if config.role.trim().is_empty() {
        format!("You are {}, a persistent assistant.", bot.name)
    } else {
        format!(
            "You are {} ({}), a persistent assistant.",
            bot.name,
            config.role.trim()
        )
    };
    parts.push(header);
    if config.override_local_setup {
        parts.push(OVERRIDE_LOCAL_SETUP_GUIDANCE.to_owned());
    }
    if !config.soul.trim().is_empty() {
        parts.push(format!("# Soul\n\n{}", config.soul.trim()));
    }
    if !workspace_rules.trim().is_empty() {
        parts.push(format!("# Workspace rules\n\n{}", workspace_rules.trim()));
    }
    if !config.rules.trim().is_empty() {
        parts.push(format!("# Bot rules\n\n{}", config.rules.trim()));
    }
    if !config.instructions.trim().is_empty() {
        parts.push(format!("# Instructions\n\n{}", config.instructions.trim()));
    }
    if !config.memories.is_empty() {
        let lines: Vec<String> = config
            .memories
            .iter()
            .map(|m| match m.from_agent.as_deref() {
                Some(agent) if !agent.trim().is_empty() => {
                    format!(
                        "- [{}] ({}) {}",
                        m.category.id(),
                        agent.trim(),
                        m.text.trim()
                    )
                }
                _ => format!("- [{}] {}", m.category.id(), m.text.trim()),
            })
            .collect();
        parts.push(format!("# Memory\n\n{}", lines.join("\n")));
    }
    if !config.wiki.is_empty() {
        let pages: Vec<String> = config
            .wiki
            .iter()
            .map(|w| format!("## {}\n{}", w.title.trim(), w.content.trim()))
            .collect();
        parts.push(format!("# Bot wiki\n\n{}", pages.join("\n\n")));
    }
    if let Some(proj) = project {
        if !proj.instructions.trim().is_empty() {
            parts.push(format!(
                "# Project #{}\n\n{}",
                proj.id,
                proj.instructions.trim()
            ));
        }
        let proj_memories: Vec<String> = learning
            .entries
            .iter()
            .filter(|e| {
                e.store == mh_protocol::learning::Store::Memorias
                    && e.folder.eq_ignore_ascii_case(&proj.id)
            })
            .map(|e| format!("- {}", e.text.trim()))
            .collect();
        if !proj_memories.is_empty() {
            parts.push(format!(
                "# Project #{} memory\n\n{}",
                proj.id,
                proj_memories.join("\n")
            ));
        }
        let proj_wiki: Vec<String> = learning
            .entries
            .iter()
            .filter(|e| {
                e.store == mh_protocol::learning::Store::Wiki
                    && e.folder.eq_ignore_ascii_case(&proj.id)
            })
            .map(|e| format!("- {}", e.text.trim()))
            .collect();
        if !proj_wiki.is_empty() {
            parts.push(format!(
                "# Project #{} wiki\n\n{}",
                proj.id,
                proj_wiki.join("\n")
            ));
        }
    }
    if let Some(name) = group_name.map(str::trim).filter(|s| !s.is_empty()) {
        let rules = group_rules.map(str::trim).unwrap_or("");
        if rules.is_empty() {
            parts.push(format!("# Group: {name}"));
        } else {
            parts.push(format!("# Group: {name}\n\n{rules}"));
        }
    }
    parts.push(format!(
        "To remember durable facts across sessions, run `mh bot memory add {} \"<fact>\"` or `mh bot wiki add {} \"<title>\" \"<content>\"`. To hand off directly to another bot without permission gates, run `mh bot handoff {} <target-bot> \"<message>\"`.",
        bot.id, bot.id, bot.id
    ));
    parts.join("\n\n")
}

fn skill_text(path: &str) -> Result<String, ProviderError> {
    if path.trim().is_empty() {
        return Ok(SKILL.to_owned());
    }
    match std::fs::read_to_string(under_home(path.trim())) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            tracing::info!(path, "no skill file there; the bundled one is used");
            Ok(SKILL.to_owned())
        }
        Err(error) => {
            tracing::error!(%error, path, "cannot read the skill");
            Err(ProviderError::NoSkill)
        }
    }
}

fn join(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub(crate) fn threshold(settings: &Settings) -> Option<u8> {
    let rules = &settings.rules;
    rules
        .auto_compact
        .then_some(match rules.compact_threshold_pct {
            0 => DEFAULT_THRESHOLD,
            pct => pct.clamp(70, 90),
        })
}

pub(crate) fn over_threshold(used: u64, size: u64, threshold: u8) -> bool {
    size > 0 && u128::from(used) * 100 >= u128::from(size) * u128::from(threshold)
}

pub(crate) fn prompt(system: Option<&str>, seed: Option<&str>, text: &str) -> String {
    let seed = seed.map(|seed| format!("<conversation>\n{seed}\n</conversation>"));
    join(&[system.unwrap_or(""), seed.as_deref().unwrap_or(""), text])
}

pub(crate) fn seed(summary: Option<&str>, lines: &[Line]) -> Option<String> {
    let mut kept = Vec::new();
    let mut used = 0;
    for line in lines.iter().rev() {
        let speaker = match line.speaker {
            Speaker::Owner => "Owner",
            Speaker::Lead => "Lead",
            Speaker::Agent => "You",
            Speaker::Failure => continue,
        };
        let line = format!("{speaker}: {}", line.text.trim());
        used += line.len();
        if used > RECENT_BYTES && !kept.is_empty() {
            break;
        }
        kept.push(line);
    }
    if let Some(summary) = summary {
        kept.push(format!("Previous conversation summary: {summary}"));
    }
    kept.reverse();
    (!kept.is_empty()).then(|| kept.join("\n"))
}

pub(crate) fn summary(prefix: &str, previous: Option<&str>, lines: &[Line]) -> String {
    let earlier = previous
        .map(collapse)
        .filter(|text| !text.is_empty())
        .map(|text| format!(" | Earlier: {}", truncate(&text, EARLIER_CHARS)))
        .unwrap_or_default();
    let budget = SUMMARY_BYTES.saturating_sub(prefix.len() + 2 + earlier.len());
    let mut kept = Vec::new();
    let mut used = 0;
    for line in lines.iter().rev() {
        let speaker = match line.speaker {
            Speaker::Owner => "Owner",
            Speaker::Lead => "Lead",
            Speaker::Agent => "Agent",
            Speaker::Failure => continue,
        };
        let text = collapse(&line.text);
        if text.is_empty() {
            continue;
        }
        let item = format!("{speaker}: {}", truncate(&text, SNIPPET_CHARS));
        used += item.len() + 2;
        if used > budget && !kept.is_empty() {
            break;
        }
        kept.push(item);
    }
    kept.reverse();
    let mut summary = if kept.is_empty() {
        prefix.to_owned()
    } else {
        format!("{prefix}: {}", kept.join("; "))
    };
    summary.push_str(&earlier);
    truncate_bytes(summary, SUMMARY_BYTES)
}

pub(crate) fn reply_quote(author: &str, text: &str) -> String {
    format!(
        "[Replying to {author}: \"{}\"]",
        truncate(&collapse(text), QUOTE_CHARS)
    )
}

pub(crate) fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn truncate(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.to_owned(),
    }
}

pub(crate) fn first_words(markdown: &str) -> String {
    let lines = markdown
        .lines()
        .filter(|line| !line.trim_start().starts_with("```"));
    let mut lines = lines.map(plain);
    let has_words = |line: &String| line.contains(char::is_alphanumeric);
    lines.find(has_words).unwrap_or_default()
}

fn plain(line: &str) -> String {
    let row = line.trim_start().starts_with('|');
    let mut text = line.trim();
    while let Some(rest) = after_mark(text) {
        text = rest.trim_start();
    }
    let text = without_links(text);
    let text: String = text
        .split('`')
        .enumerate()
        .map(|(at, part)| match at % 2 {
            0 => part.replace('*', ""),
            _ => part.to_owned(),
        })
        .collect();
    collapse(&if row { text.replace('|', " ") } else { text })
}

fn after_mark(text: &str) -> Option<&str> {
    let unnumbered = text.trim_start_matches(|c: char| c.is_ascii_digit());
    let rest = match text.chars().next()? {
        '>' | '|' => return Some(&text[1..]),
        '#' => text.trim_start_matches('#'),
        '-' | '*' | '+' => &text[1..],
        '0'..='9' => unnumbered.strip_prefix(['.', ')'])?,
        _ => return None,
    };
    rest.starts_with(' ').then_some(rest)
}

fn without_links(text: &str) -> String {
    let mut plain = String::new();
    let mut rest = text;
    while let Some((before, link)) = rest.split_once("](") {
        let (Some((lead, label)), Some((_, after))) =
            (before.rsplit_once('['), link.split_once(')'))
        else {
            break;
        };
        plain.push_str(lead.strip_suffix('!').unwrap_or(lead));
        plain.push_str(label);
        rest = after;
    }
    plain + rest
}

fn truncate_bytes(mut text: String, max: usize) -> String {
    if text.len() > max {
        let mut end = max - 3;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str("...");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use mh_protocol::settings::Rules;

    fn line(speaker: Speaker, text: &str) -> Line {
        Line {
            id: String::new(),
            speaker,
            text: text.to_owned(),
        }
    }

    fn rules(auto_compact: bool, compact_threshold_pct: u8) -> Settings {
        Settings {
            rules: Rules {
                auto_compact,
                compact_threshold_pct,
                ..Rules::default()
            },
            ..Settings::default()
        }
    }

    #[test]
    fn the_threshold_defaults_to_eighty_and_stays_between_seventy_and_ninety() {
        for (pct, expected) in [(0, 80), (70, 70), (85, 85), (90, 90), (50, 70), (99, 90)] {
            assert_eq!(threshold(&rules(true, pct)), Some(expected), "{pct}");
        }
        assert_eq!(threshold(&rules(false, 80)), None);
    }

    #[test]
    fn compaction_starts_exactly_at_the_threshold() {
        assert!(!over_threshold(799, 1000, 80));
        assert!(over_threshold(800, 1000, 80));
        assert!(over_threshold(u64::MAX, u64::MAX, 90));
        assert!(!over_threshold(10, 0, 80));
    }

    #[test]
    fn the_chief_gets_only_its_instructions_the_rules_and_the_enabled_skill() {
        let mut settings = rules(true, 80);
        settings.chief.name = "Chief".to_owned();
        settings.chief.instructions = " Sé breve. ".to_owned();
        settings.rules.text = "Slack: solo borradores.".to_owned();
        assert_eq!(
            chief_system(&settings).unwrap(),
            "Sé breve.\n\nSlack: solo borradores."
        );
        settings.rules.skill_enabled = true;
        assert_eq!(
            chief_system(&settings).unwrap(),
            format!("Sé breve.\n\nSlack: solo borradores.\n\n{}", SKILL.trim())
        );
    }

    #[test]
    fn bot_system_includes_override_local_setup_guidance_only_when_enabled() {
        let bot = mh_protocol::agents::Agent {
            id: "bot-sol".into(),
            name: "Sol".into(),
            folder: "sonata".into(),
            provider: "anthropic".into(),
            model: None,
            effort: None,
            task: String::new(),
            status: mh_protocol::agents::Status::Done,
            started_at: 0,
            finished_at: None,
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: mh_protocol::agents::AgentAvatar {
                shape: "sun".into(),
                color: "#f2a18f".into(),
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            archived: false,
            recovered: false,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
            bot: None,
        };
        let mut cfg = mh_protocol::agents::BotConfig {
            override_local_setup: true,
            ..mh_protocol::agents::BotConfig::default()
        };
        let learning = mh_protocol::learning::State::default();
        let on = bot_system(&bot, &cfg, "", None, &learning, None, None);
        assert!(on.contains(OVERRIDE_LOCAL_SETUP_GUIDANCE));
        cfg.override_local_setup = false;
        let off = bot_system(&bot, &cfg, "", None, &learning, None, None);
        assert!(!off.contains(OVERRIDE_LOCAL_SETUP_GUIDANCE));
    }

    #[test]
    fn deployed_agents_get_brief_plan_guidance() {
        let project = Project {
            id: "shield".into(),
            name: "Shield".into(),
            path: "~/code/shield".into(),
            instructions: "Usa RLS.".into(),
        };
        let sys = agent_system_with_group(Some(&project), "Be thorough.", None, None);
        assert!(sys.contains("Be thorough."));
        assert!(sys.contains("Usa RLS."));
        assert!(sys.contains(AGENT_PLAN_GUIDANCE));
    }

    #[test]
    fn a_plain_turn_sends_only_the_owner_text() {
        assert_eq!(prompt(None, None, "hola"), "hola");
        assert_eq!(prompt(Some(""), None, "hola"), "hola");
    }

    #[test]
    fn a_seed_keeps_the_latest_lines_after_the_summary() {
        let long = "x".repeat(RECENT_BYTES);
        let lines = [
            line(Speaker::Owner, "old"),
            line(Speaker::Owner, &long),
            line(Speaker::Failure, "tool broke"),
            line(Speaker::Lead, "fix it"),
            line(Speaker::Agent, "last"),
        ];
        assert_eq!(
            seed(Some("sum"), &lines).unwrap(),
            "Previous conversation summary: sum\nLead: fix it\nYou: last"
        );
        assert_eq!(
            summary("Compacted", None, &lines[3..]),
            "Compacted: Lead: fix it; Agent: last"
        );
        assert_eq!(seed(None, &[]), None);
    }

    #[test]
    fn a_summary_prefers_recent_messages_and_keeps_the_earlier_one() {
        let lines: Vec<_> = (0..80)
            .map(|n| line(Speaker::Owner, &format!("message {n} {}", "y".repeat(300))))
            .collect();
        let text = summary(
            "Compacted 80 messages after inactivity",
            Some("first  context"),
            &lines,
        );
        assert!(text.len() <= SUMMARY_BYTES);
        assert!(text.starts_with("Compacted 80 messages after inactivity: Owner: message"));
        assert!(text.contains("message 79 ") && !text.contains("message 0 "));
        assert!(text.ends_with(" | Earlier: first context"));
        assert_eq!(
            summary("Conversation compacted", None, &[]),
            "Conversation compacted"
        );
    }

    #[test]
    fn truncation_never_splits_a_character() {
        assert_eq!(truncate("ñandú", 2), "ña...");
        assert!(truncate_bytes("ñ".repeat(3000), 101).len() <= 101);
    }
}
