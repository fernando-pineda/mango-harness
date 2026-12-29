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
const PROJECT_LEARNING_BYTES: usize = 16 * 1024;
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

pub(crate) fn agent_system_with_group(
    rules: &mh_protocol::settings::Rules,
    project: Option<&Project>,
    learning: &mh_protocol::learning::State,
    profile_instructions: &str,
    group_name: Option<&str>,
    group_rules: Option<&str>,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if rules.override_local_setup {
        parts.push(OVERRIDE_LOCAL_SETUP_GUIDANCE.to_owned());
    }
    if !rules.text.trim().is_empty() {
        parts.push(format!("# Workspace rules\n\n{}", rules.text.trim()));
    }
    if !profile_instructions.trim().is_empty() {
        parts.push(profile_instructions.trim().to_owned());
    }
    if let Some(proj) = project {
        push_project_context(&mut parts, proj, learning);
    }
    match (
        group_name.map(str::trim).filter(|s| !s.is_empty()),
        group_rules.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        (Some(name), Some(group_rules)) => parts.push(format!("# Group: {name}\n\n{group_rules}")),
        (Some(name), None) => parts.push(format!("# Group: {name}")),
        (None, Some(group_rules)) => parts.push(format!("# Group rules\n\n{group_rules}")),
        (None, None) => {}
    }
    if let Some(proj) = project {
        parts.push(format!(
            "To save reusable project learnings so parallel agents share them at project level, run `mh memories add '#{}' \"<fact>\"` or `mh wiki add '#{}' \"<entry>\"`.",
            proj.id, proj.id
        ));
    }
    parts.push(AGENT_PLAN_GUIDANCE.to_owned());
    parts.join("\n\n")
}

fn push_project_context(
    parts: &mut Vec<String>,
    project: &Project,
    learning: &mh_protocol::learning::State,
) {
    if !project.instructions.trim().is_empty() {
        parts.push(format!(
            "# Project #{}\n\n{}",
            project.id,
            project.instructions.trim()
        ));
    }
    if let Some((body, omitted)) = bounded_project_entries(
        learning,
        mh_protocol::learning::Store::Memorias,
        &project.id,
        PROJECT_LEARNING_BYTES,
    ) {
        if omitted > 0 {
            parts.push(format!(
                "# Project #{} memory\n\n(... {omitted} earlier entries omitted; run `mh memories '#{}'` to read all)\n{body}",
                project.id, project.id
            ));
        } else {
            parts.push(format!("# Project #{} memory\n\n{body}", project.id));
        }
    }
    if let Some((body, omitted)) = bounded_project_entries(
        learning,
        mh_protocol::learning::Store::Wiki,
        &project.id,
        PROJECT_LEARNING_BYTES,
    ) {
        if omitted > 0 {
            parts.push(format!(
                "# Project #{} wiki\n\n(... {omitted} earlier entries omitted; run `mh wiki '#{}'` to read all)\n{body}",
                project.id, project.id
            ));
        } else {
            parts.push(format!("# Project #{} wiki\n\n{body}", project.id));
        }
    }
}

fn bounded_project_entries(
    learning: &mh_protocol::learning::State,
    store: mh_protocol::learning::Store,
    project_id: &str,
    max_bytes: usize,
) -> Option<(String, usize)> {
    const PREFIX: &str = "- ";
    const ELLIPSIS: &str = "...";
    let mut kept = Vec::new();
    let mut used: usize = 0;
    let mut omitted = 0;
    let mut capped = false;
    for entry in learning.entries.iter().rev() {
        if entry.store != store || !entry.folder.eq_ignore_ascii_case(project_id) {
            continue;
        }
        let text = entry.text.trim();
        if text.is_empty() {
            continue;
        }
        if capped {
            omitted += 1;
            continue;
        }
        let line_len = PREFIX.len().saturating_add(text.len());
        let sep = usize::from(!kept.is_empty());
        if !kept.is_empty() && used.saturating_add(sep).saturating_add(line_len) > max_bytes {
            capped = true;
            omitted += 1;
            continue;
        }
        let line = if line_len > max_bytes {
            let max_text = max_bytes.saturating_sub(PREFIX.len() + ELLIPSIS.len());
            let mut end = max_text.min(text.len());
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            format!("{PREFIX}{}{ELLIPSIS}", &text[..end])
        } else {
            format!("{PREFIX}{text}")
        };
        used = used.saturating_add(sep).saturating_add(line.len());
        kept.push(line);
    }
    if kept.is_empty() {
        return None;
    }
    kept.reverse();
    Some((kept.join("\n"), omitted))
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
        push_project_context(&mut parts, proj, learning);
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
    let mut used: usize = 0;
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
    let mut used: usize = 0;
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
        let mut end = max.saturating_sub(3);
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

    fn learning_entry(
        id: &str,
        store: mh_protocol::learning::Store,
        folder: &str,
        text: &str,
    ) -> mh_protocol::learning::Entry {
        mh_protocol::learning::Entry {
            id: id.into(),
            store,
            folder: folder.into(),
            category: mh_protocol::learning::Category::Lesson,
            text: text.into(),
            agent: None,
            at: 0,
            status: mh_protocol::learning::EntryStatus::Saved,
        }
    }

    #[test]
    fn the_chief_gets_only_its_instructions_the_rules_and_the_enabled_skill() {
        let mut settings = rules(true, 80);
        settings.chief.name = "Chief".to_owned();
        settings.chief.instructions = " Sé breve. ".to_owned();
        settings.rules.text = "Slack: solo borradores.".to_owned();
        settings.rules.override_local_setup = true;
        let without_skill = chief_system(&settings).unwrap();
        assert_eq!(without_skill, "Sé breve.\n\nSlack: solo borradores.");
        assert!(!without_skill.contains(OVERRIDE_LOCAL_SETUP_GUIDANCE));
        settings.rules.skill_enabled = true;
        let with_skill = chief_system(&settings).unwrap();
        assert_eq!(
            with_skill,
            format!("Sé breve.\n\nSlack: solo borradores.\n\n{}", SKILL.trim())
        );
        assert!(!with_skill.contains(OVERRIDE_LOCAL_SETUP_GUIDANCE));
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
                expression: None,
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
        let workspace_rules = Rules::default();
        let learning = mh_protocol::learning::State::default();
        let sys = agent_system_with_group(
            &workspace_rules,
            Some(&project),
            &learning,
            "Be thorough.",
            None,
            None,
        );
        assert!(sys.contains("Be thorough."));
        assert!(sys.contains("# Project #shield\n\nUsa RLS."));
        assert!(sys.contains(AGENT_PLAN_GUIDANCE));
    }

    #[test]
    fn deployed_agents_respect_override_local_setup_toggle() {
        let project = Project {
            id: "shield".into(),
            name: "Shield".into(),
            path: "~/code/shield".into(),
            instructions: "Usa RLS.".into(),
        };
        let learning = mh_protocol::learning::State::default();
        let mut workspace_rules = Rules {
            override_local_setup: true,
            ..Rules::default()
        };
        let on = agent_system_with_group(
            &workspace_rules,
            Some(&project),
            &learning,
            "Be thorough.",
            None,
            None,
        );
        assert!(on.contains(OVERRIDE_LOCAL_SETUP_GUIDANCE));

        workspace_rules.override_local_setup = false;
        let off = agent_system_with_group(
            &workspace_rules,
            Some(&project),
            &learning,
            "Be thorough.",
            None,
            None,
        );
        assert!(!off.contains(OVERRIDE_LOCAL_SETUP_GUIDANCE));
        assert!(off.contains("# Project #shield\n\nUsa RLS."));
        assert!(off.contains(AGENT_PLAN_GUIDANCE));
    }

    #[test]
    fn deployed_agents_get_workspace_rules_and_scoped_project_learning() {
        let project = Project {
            id: "shield".into(),
            name: "Shield".into(),
            path: "~/code/shield".into(),
            instructions: "Always run migrations cleanly.".into(),
        };
        let workspace_rules = Rules {
            text: "Slack: drafts only.".into(),
            override_local_setup: true,
            ..Rules::default()
        };
        let learning = mh_protocol::learning::State {
            entries: vec![
                learning_entry(
                    "m1",
                    mh_protocol::learning::Store::Memorias,
                    "shield",
                    "Keep RLS enabled on every table.",
                ),
                learning_entry(
                    "m2",
                    mh_protocol::learning::Store::Memorias,
                    "SHIELD",
                    "Never drop production columns directly.",
                ),
                learning_entry(
                    "m3",
                    mh_protocol::learning::Store::Memorias,
                    "other",
                    "Secret other-project memory.",
                ),
                learning_entry(
                    "m-blank",
                    mh_protocol::learning::Store::Memorias,
                    "shield",
                    "   ",
                ),
                learning_entry(
                    "w1",
                    mh_protocol::learning::Store::Wiki,
                    "shield",
                    "Auth tokens expire after 15 minutes.",
                ),
                learning_entry(
                    "w2",
                    mh_protocol::learning::Store::Wiki,
                    "other",
                    "Other project wiki entry.",
                ),
            ],
            ..mh_protocol::learning::State::default()
        };
        let sys = agent_system_with_group(
            &workspace_rules,
            Some(&project),
            &learning,
            "Be thorough.",
            Some("Core"),
            Some("Coordinate before editing shared schemas."),
        );
        assert!(sys.contains(OVERRIDE_LOCAL_SETUP_GUIDANCE));
        assert!(sys.contains("# Workspace rules\n\nSlack: drafts only."));
        assert!(sys.contains("Be thorough."));
        assert!(sys.contains("# Project #shield\n\nAlways run migrations cleanly."));
        assert!(sys.contains(
            "# Project #shield memory\n\n- Keep RLS enabled on every table.\n- Never drop production columns directly."
        ));
        assert!(sys.contains("# Project #shield wiki\n\n- Auth tokens expire after 15 minutes."));
        assert!(sys.contains("# Group: Core\n\nCoordinate before editing shared schemas."));
        assert!(sys.contains("mh memories add '#shield'"));
        assert!(sys.contains("mh wiki add '#shield'"));
        assert!(sys.contains(AGENT_PLAN_GUIDANCE));
        assert!(!sys.contains("Secret other-project memory."));
        assert!(!sys.contains("Other project wiki entry."));

        let no_project = agent_system_with_group(
            &workspace_rules,
            None,
            &learning,
            "Generalist.",
            None,
            Some("Group only rule."),
        );
        assert!(no_project.contains(OVERRIDE_LOCAL_SETUP_GUIDANCE));
        assert!(no_project.contains("# Workspace rules\n\nSlack: drafts only."));
        assert!(no_project.contains("# Group rules\n\nGroup only rule."));
        assert!(!no_project.contains("# Project #"));
        assert!(!no_project.contains("mh memories add"));
        assert!(!no_project.contains("Keep RLS enabled"));
    }

    #[test]
    fn project_learning_is_bounded_and_keeps_latest_entries_for_agents_and_bots() {
        let project = Project {
            id: "shield".into(),
            name: "Shield".into(),
            path: "~/code/shield".into(),
            instructions: String::new(),
        };
        let entries: Vec<_> = (0..120)
            .map(|i| {
                learning_entry(
                    &format!("w-{i}"),
                    mh_protocol::learning::Store::Wiki,
                    "shield",
                    &format!("wiki-entry-{i:03} {}", "a".repeat(300)),
                )
            })
            .collect();
        let learning = mh_protocol::learning::State {
            entries,
            ..mh_protocol::learning::State::default()
        };
        let workspace_rules = Rules::default();
        let agent_sys =
            agent_system_with_group(&workspace_rules, Some(&project), &learning, "", None, None);
        assert!(agent_sys.contains("wiki-entry-119 "));
        assert!(!agent_sys.contains("wiki-entry-000 "));
        assert!(agent_sys.contains("earlier entries omitted; run `mh wiki '#shield'` to read all"));
        assert!(agent_sys.len() < PROJECT_LEARNING_BYTES + 2048);

        let bot = mh_protocol::agents::Agent {
            id: "bot-sol".into(),
            name: "Sol".into(),
            folder: "shield".into(),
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
        let cfg = mh_protocol::agents::BotConfig::default();
        let bot_sys = bot_system(&bot, &cfg, "", Some(&project), &learning, None, None);
        assert!(bot_sys.contains("wiki-entry-119 "));
        assert!(!bot_sys.contains("wiki-entry-000 "));
        assert!(bot_sys.contains("earlier entries omitted; run `mh wiki '#shield'` to read all"));
        assert!(bot_sys.len() < PROJECT_LEARNING_BYTES + 2048);

        let huge_after_small_state = mh_protocol::learning::State {
            entries: vec![
                learning_entry(
                    "m-tiny-old",
                    mh_protocol::learning::Store::Memorias,
                    "shield",
                    "old-tiny",
                ),
                learning_entry(
                    "m-huge-mid",
                    mh_protocol::learning::Store::Memorias,
                    "shield",
                    &"ñ".repeat(PROJECT_LEARNING_BYTES),
                ),
                learning_entry(
                    "m-tiny-new",
                    mh_protocol::learning::Store::Memorias,
                    "shield",
                    "new-tiny",
                ),
            ],
            ..mh_protocol::learning::State::default()
        };
        let huge_after_small = agent_system_with_group(
            &workspace_rules,
            Some(&project),
            &huge_after_small_state,
            "",
            None,
            None,
        );
        assert!(huge_after_small.contains("# Project #shield memory"));
        assert!(huge_after_small.contains("- new-tiny"));
        assert!(!huge_after_small.contains("old-tiny"));
        assert!(
            huge_after_small.contains(
                "(... 2 earlier entries omitted; run `mh memories '#shield'` to read all)"
            )
        );

        let huge_utf8 = mh_protocol::learning::State {
            entries: vec![learning_entry(
                "m-big",
                mh_protocol::learning::Store::Memorias,
                "shield",
                &"ñ".repeat(PROJECT_LEARNING_BYTES),
            )],
            ..mh_protocol::learning::State::default()
        };
        let huge_sys =
            agent_system_with_group(&workspace_rules, Some(&project), &huge_utf8, "", None, None);
        assert!(huge_sys.contains("# Project #shield memory"));
        assert!(huge_sys.contains("..."));
        assert!(huge_sys.len() < PROJECT_LEARNING_BYTES + 2048);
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
