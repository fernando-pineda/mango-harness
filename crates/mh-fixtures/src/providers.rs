use mh_protocol::providers::{Provider, State, Usage};

use crate::NOW_MS;

const MINUTE_MS: i64 = 60_000;

fn provider(
    id: &str,
    label: &str,
    models: &[&str],
    efforts: &[&str],
    used_pct: u8,
    resets_in_min: i64,
) -> Provider {
    Provider {
        id: id.into(),
        label: label.into(),
        available: true,
        models: models.iter().map(|m| (*m).into()).collect(),
        efforts: efforts.iter().map(|e| (*e).into()).collect(),
        usage: Some(Usage {
            used_pct,
            window: "5 h".into(),
            resets_at: Some(NOW_MS + resets_in_min * MINUTE_MS),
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
                68,
                200,
            ),
            provider(
                "google",
                "Google",
                &["gemini-3-flash", "gemini-3-flash-lite"],
                &["low", "medium", "high"],
                42,
                130,
            ),
            provider(
                "openai",
                "OpenAI",
                &["gpt-5-mini", "gpt-5"],
                &["low", "medium", "high", "xhigh"],
                81,
                245,
            ),
            provider(
                "fireworks",
                "Fireworks",
                &["deepseek-v4-flash", "llama-v3p1-8b"],
                &["low", "medium", "high"],
                27,
                340,
            ),
        ],
    }
}
