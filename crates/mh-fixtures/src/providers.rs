use std::collections::BTreeMap;

use mh_protocol::providers::{Provider, State, Usage, UsageWindow};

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

fn provider(
    id: &str,
    label: &str,
    models: &[(&str, &str)],
    efforts: &[&str],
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
        usage: primary.map(|first| Usage {
            used_pct: first.used_pct,
            window: first.window,
            resets_at: first.resets_at,
            windows,
        }),
    }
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
                vec![],
            ),
        ],
    }
}
