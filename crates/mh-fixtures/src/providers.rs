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
    models: &[&str],
    efforts: &[&str],
    windows: Vec<UsageWindow>,
) -> Provider {
    let primary = windows.first().cloned();
    Provider {
        id: id.into(),
        label: label.into(),
        available: true,
        models: models.iter().map(|m| (*m).into()).collect(),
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
                &["claude-haiku-4.5", "claude-sonnet-4.6", "claude-opus-4.6"],
                &["low", "medium", "high", "max"],
                vec![
                    window("5-hour", 68, "5 h", 200 * MINUTE_MS),
                    window("Weekly", 34, "7 d", 4 * DAY_MS),
                ],
            ),
            provider(
                "google",
                "Google",
                &["gemini-3-flash", "gemini-3-flash-lite"],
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
                &["gpt-5-mini", "gpt-5"],
                &["low", "medium", "high", "xhigh"],
                vec![
                    window("5-hour", 81, "5 h", 245 * MINUTE_MS),
                    window("Weekly", 49, "7 d", 3 * DAY_MS),
                ],
            ),
            provider(
                "fireworks",
                "Fireworks",
                &["deepseek-v4-flash", "llama-v3p1-8b"],
                &["low", "medium", "high"],
                vec![window("Monthly", 27, "month", 10 * DAY_MS)],
            ),
        ],
    }
}
