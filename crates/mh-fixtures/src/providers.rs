use std::collections::BTreeMap;

use mh_protocol::providers::{Provider, ProviderCommand, State, Usage, UsageWindow};

use crate::NOW_MS;

const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 24 * 60 * MINUTE_MS;

fn window(label: &str, used_pct: u8, win: &str, resets_in_ms: i64) -> UsageWindow {
    UsageWindow {
        label: label.into(),
        used_pct,
        window: win.into(),
        resets_at: Some(NOW_MS + resets_in_ms),
    }
}

fn cmd(name: &str, description: &str, input_hint: Option<&str>) -> ProviderCommand {
    ProviderCommand {
        name: name.into(),
        description: description.into(),
        input_hint: input_hint.map(str::to_owned),
    }
}

fn model_efforts_map(entries: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
    entries
        .iter()
        .map(|(model, levels)| {
            (
                (*model).into(),
                levels.iter().map(|level| (*level).into()).collect(),
            )
        })
        .collect()
}

fn provider(
    id: &str,
    label: &str,
    models: &[(&str, &str)],
    efforts: &[&str],
    model_efforts: &[(&str, &[&str])],
    commands: Vec<ProviderCommand>,
    windows: Vec<UsageWindow>,
) -> Provider {
    let primary = windows.first().cloned();
    let model_names: BTreeMap<String, String> = models
        .iter()
        .filter(|(id, name)| !name.is_empty() && name != id)
        .map(|(id, name)| ((*id).into(), (*name).into()))
        .collect();
    Provider {
        id: id.into(),
        label: label.into(),
        available: true,
        models: models.iter().map(|(m, _)| (*m).into()).collect(),
        model_names,
        efforts: efforts.iter().map(|e| (*e).into()).collect(),
        model_efforts: model_efforts_map(model_efforts),
        commands,
        usage: primary.map(|first| Usage {
            used_pct: first.used_pct,
            window: first.window,
            resets_at: first.resets_at,
            windows,
        }),
        unavailable_reason: None,
    }
}

pub fn opencode_composite_model_efforts() -> BTreeMap<String, Vec<String>> {
    model_efforts_map(&[
        (
            "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0",
            &["low", "medium", "high", "max"],
        ),
        (
            "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-extended-thinking-v1:0",
            &["low", "medium", "high", "max"],
        ),
        (
            "amazon-bedrock/us.anthropic.claude-fable-5-opus-20250601-v1:0",
            &["low", "medium", "high", "max"],
        ),
        (
            "amazon-bedrock/us.anthropic.claude-fable-5-haiku-20250615-v1:0",
            &["low", "medium", "high"],
        ),
        ("fireworks-ai/deepseek-v4-flash", &["low", "medium", "high"]),
        ("opencode/big-pickle", &[]),
    ])
}

pub fn opencode_per_model_effort_models() -> Vec<(String, String)> {
    [
        ("opencode/hy4-flash-free", "OpenCode / HY4 Flash Free"),
        (
            "opencode/deepseek-v4.1-flash-free",
            "OpenCode / DeepSeek V4.1 Flash Free",
        ),
        ("opencode/crux-alpha-free", "OpenCode / Crux Alpha Free"),
        (
            "opencode/muse-ember-1.1-free",
            "OpenCode / Muse Ember 1.1 Free",
        ),
        (
            "opencode/nemotron-3.5-super-vl-free",
            "OpenCode / Nemotron 3.5 Super VL Free",
        ),
        ("opencode/big-pickle", "OpenCode / Big Pickle"),
    ]
    .into_iter()
    .map(|(id, name)| (id.into(), name.into()))
    .collect()
}

pub fn opencode_per_model_effort_map() -> BTreeMap<String, Vec<String>> {
    model_efforts_map(&[
        ("opencode/hy4-flash-free", &["none", "high"]),
        ("opencode/deepseek-v4.1-flash-free", &["low", "high", "max"]),
        (
            "opencode/crux-alpha-free",
            &["none", "low", "medium", "high", "xhigh", "max"],
        ),
        (
            "opencode/muse-ember-1.1-free",
            &["minimal", "low", "medium", "high", "xhigh", "max"],
        ),
        (
            "opencode/nemotron-3.5-super-vl-free",
            &["none", "minimal", "low", "medium", "high", "xhigh"],
        ),
        ("opencode/big-pickle", &[]),
    ])
}

pub fn opencode_composite_models() -> Vec<(String, String)> {
    [
        (
            "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0",
            "Amazon Bedrock / Claude Fable 5 Sonnet (20250514)",
        ),
        (
            "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-extended-thinking-v1:0",
            "Amazon Bedrock / Claude Fable 5 Sonnet Extended Thinking (1M Context)",
        ),
        (
            "amazon-bedrock/us.anthropic.claude-fable-5-opus-20250601-v1:0",
            "Amazon Bedrock / Claude Fable 5 Opus (20250601)",
        ),
        (
            "amazon-bedrock/us.anthropic.claude-fable-5-haiku-20250615-v1:0",
            "Amazon Bedrock / Claude Fable 5 Haiku Fast (20250615)",
        ),
        (
            "fireworks-ai/deepseek-v4-flash",
            "Fireworks AI / DeepSeek V4 Flash",
        ),
        ("opencode/big-pickle", "OpenCode / Big Pickle"),
    ]
    .into_iter()
    .map(|(id, name)| (id.into(), name.into()))
    .collect()
}

pub fn demo() -> State {
    State {
        providers: vec![
            provider(
                "anthropic",
                "Anthropic",
                &[
                    ("claude-haiku-4.5", "Claude Haiku 4.5"),
                    ("claude-sonnet-4.6", "Claude Sonnet 4.6"),
                    ("claude-opus-4.6", "Claude Opus 4.6"),
                ],
                &["low", "medium", "high", "max"],
                &[
                    ("claude-haiku-4.5", &["low", "medium", "high"]),
                    ("claude-sonnet-4.6", &["low", "medium", "high", "max"]),
                    ("claude-opus-4.6", &["low", "medium", "high", "max"]),
                ],
                vec![
                    cmd(
                        "compact",
                        "Free up context by summarizing the conversation",
                        Some("[notes]"),
                    ),
                    cmd("goal", "Keep working until the condition is met", None),
                    cmd("usage", "Show session usage and limits", None),
                    cmd("context", "Show current context usage", None),
                    cmd("code-review", "Review the current diff", Some("[target]")),
                    cmd(
                        "verify",
                        "Verify a change by exercising it end-to-end",
                        None,
                    ),
                    cmd("simplify", "Review changed code for cleanups", None),
                    cmd("debug", "Diagnose issues in this session", Some("[issue]")),
                ],
                vec![
                    window("5-hour", 68, "5 h", 200 * MINUTE_MS),
                    window("Weekly", 34, "7 d", 4 * DAY_MS),
                ],
            ),
            provider(
                "google",
                "Google",
                &[
                    ("gemini-3-flash", "Gemini 3 Flash"),
                    ("gemini-3-flash-lite", "Gemini 3 Flash Lite"),
                ],
                &["low", "medium", "high"],
                &[
                    ("gemini-3-flash", &["low", "medium", "high"]),
                    ("gemini-3-flash-lite", &["low", "medium", "high"]),
                ],
                vec![
                    cmd("goal", "Run until the goal is finished", None),
                    cmd("compact", "Compact the conversation now", None),
                    cmd("plan", "Plan carefully before executing", None),
                    cmd("browser", "Run a browser task", None),
                    cmd("usage", "Show session token usage and quota", None),
                ],
                vec![
                    window("Gemini · 5-hour", 42, "5 h", 130 * MINUTE_MS),
                    window("Gemini · Weekly", 18, "7 d", 5 * DAY_MS),
                    window("Claude & GPT · 5-hour", 12, "5 h", 130 * MINUTE_MS),
                    window("Claude & GPT · Weekly", 6, "7 d", 5 * DAY_MS),
                ],
            ),
            provider(
                "openai",
                "OpenAI",
                &[("gpt-5-mini", "GPT-5 Mini"), ("gpt-5", "GPT-5")],
                &["low", "medium", "high", "xhigh"],
                &[
                    ("gpt-5-mini", &["low", "medium", "high"]),
                    ("gpt-5", &["low", "medium", "high", "xhigh"]),
                ],
                vec![
                    cmd("compact", "Compact the conversation", None),
                    cmd("review", "Review pending changes", None),
                ],
                vec![
                    window("5-hour", 81, "5 h", 245 * MINUTE_MS),
                    window("Weekly", 49, "7 d", 3 * DAY_MS),
                ],
            ),
            provider(
                "opencode",
                "OpenCode",
                &[
                    (
                        "fireworks-ai/deepseek-v4-flash",
                        "Fireworks AI / DeepSeek V4 Flash",
                    ),
                    ("opencode/big-pickle", "OpenCode / Big Pickle"),
                ],
                &["low", "medium", "high"],
                &[
                    ("fireworks-ai/deepseek-v4-flash", &["low", "medium", "high"]),
                    ("opencode/big-pickle", &[]),
                ],
                vec![
                    cmd("init", "Guided AGENTS.md setup", None),
                    cmd("review", "Review changes", Some("[commit|branch|pr]")),
                    cmd("goal", "Keep working until an objective is met", None),
                    cmd("compact", "Compact the session", None),
                ],
                vec![],
            ),
            provider(
                "zcode",
                "ZCode",
                &[
                    ("builtin:zai-coding-plan\\GLM-5.3", "GLM-5.3"),
                    ("builtin:zai-coding-plan\\GLM-5-Turbo", "GLM-5-Turbo"),
                ],
                &["low", "high", "max"],
                &[
                    ("builtin:zai-coding-plan\\GLM-5.3", &["low", "high", "max"]),
                    ("builtin:zai-coding-plan\\GLM-5-Turbo", &["low", "high"]),
                ],
                vec![
                    cmd("compact", "Compress conversation context", None),
                    cmd("init", "Create or update workspace AGENTS.md", None),
                    cmd("quota", "Show remaining usage quota", None),
                ],
                vec![
                    window("5-hour", 35, "5 h", 180 * MINUTE_MS),
                    window("Weekly", 22, "7 d", 4 * DAY_MS),
                ],
            ),
        ],
        registry: vec![
            mh_protocol::providers::RegistryEntry {
                id: "claude".into(),
                name: "Claude Agent".into(),
                version: "0.120.1".into(),
                description: "Anthropic's Claude coding assistant".into(),
                command: "acpx run claude".into(),
                installed: true,
                update_available: None,
            },
            mh_protocol::providers::RegistryEntry {
                id: "codex".into(),
                name: "Codex".into(),
                version: "2.17.4".into(),
                description: "OpenAI's coding assistant".into(),
                command: "acpx run codex".into(),
                installed: true,
                update_available: Some("2.18.0".into()),
            },
            mh_protocol::providers::RegistryEntry {
                id: "gemini".into(),
                name: "Gemini CLI".into(),
                version: "0.74.1".into(),
                description: "Google's official CLI for Gemini".into(),
                command: "acpx run gemini".into(),
                installed: true,
                update_available: None,
            },
            mh_protocol::providers::RegistryEntry {
                id: "antigravity".into(),
                name: "Google Antigravity".into(),
                version: "1.6.2".into(),
                description: "Google's AI coding agent".into(),
                command: "acpx run antigravity".into(),
                installed: true,
                update_available: None,
            },
            mh_protocol::providers::RegistryEntry {
                id: "cursor".into(),
                name: "Cursor".into(),
                version: "2026.12.23".into(),
                description: "Cursor's coding agent".into(),
                command: "acpx run cursor".into(),
                installed: false,
                update_available: None,
            },
            mh_protocol::providers::RegistryEntry {
                id: "amp".into(),
                name: "Amp".into(),
                version: "0.14.0".into(),
                description: "Amp coding agent".into(),
                command: "acpx run amp".into(),
                installed: false,
                update_available: None,
            },
        ],
        registry_version: Some("1.0.0".into()),
        registry_synced_at: Some(NOW_MS - 300_000),
    }
}
