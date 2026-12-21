use mh_protocol::providers::{Provider, State, Usage};

use crate::NOW_MS;

const MINUTE_MS: i64 = 60_000;

fn provider(id: &str, label: &str, models: &[&str], used_pct: u8, resets_in_min: i64) -> Provider {
    Provider {
        id: id.into(),
        label: label.into(),
        available: true,
        models: models.iter().map(|m| (*m).into()).collect(),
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
            provider("anthropic", "Anthropic", &["claude-haiku-4.5"], 68, 200),
            provider(
                "google",
                "Google",
                &["gemini-3-flash", "gemini-3-flash-lite"],
                42,
                130,
            ),
            provider("openai", "OpenAI", &["gpt-5-mini"], 81, 245),
            provider(
                "fireworks",
                "Fireworks",
                &["deepseek-v4-flash", "llama-v3p1-8b"],
                27,
                340,
            ),
        ],
    }
}
