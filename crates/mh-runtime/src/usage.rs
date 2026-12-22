use std::process::Stdio;
use std::time::Duration;

use chrono::{DateTime, Datelike, TimeZone, Utc};
use mh_protocol::UnixMs;
use mh_protocol::providers::Usage;
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

const LIMIT: Duration = Duration::from_secs(45);
const FIREWORKS_API: &str = "https://api.fireworks.ai/v1";
const FIREWORKS_KEY: &str = "FIREWORKS_API_KEY";
const FIREWORKS_QUOTA: &str = "monthly-spend-usd";

type Env<'a> = &'a [(String, String)];

fn percent(value: f64) -> u8 {
    value.round().clamp(0.0, 100.0) as u8
}

fn time(text: &Value) -> Option<UnixMs> {
    DateTime::parse_from_rfc3339(text.as_str()?)
        .ok()
        .map(|at| at.timestamp_millis())
}

fn hours(window: &str) -> Option<u32> {
    let (number, unit) = if let Some(rest) = window.strip_prefix("PT") {
        (rest.strip_suffix('H')?, 1)
    } else {
        (window.strip_prefix('P')?.strip_suffix('D')?, 24)
    };
    Some(number.parse::<u32>().ok()? * unit)
}

fn window_label(hours: u32) -> String {
    match hours {
        hours if hours >= 24 && hours % 24 == 0 => format!("{} d", hours / 24),
        hours => format!("{hours} h"),
    }
}

pub(crate) fn from_quota(status: &Value) -> Option<Usage> {
    let plan = status["pools"]
        .as_array()?
        .iter()
        .find(|pool| pool["meters"].as_array().is_some_and(|m| !m.is_empty()))?;
    plan["meters"]
        .as_array()?
        .iter()
        .filter_map(|meter| {
            let used = meter["usedPercent"].as_f64()?;
            Some((hours(meter["window"].as_str()?)?, used, meter))
        })
        .min_by_key(|(hours, _, _)| *hours)
        .map(|(hours, used, meter)| Usage {
            used_pct: percent(used),
            window: window_label(hours),
            resets_at: time(&meter["resetsAt"]),
        })
}

fn from_antigravity(reply: &Value) -> Option<Usage> {
    let groups = reply["command"]["data"]["groups"].as_array()?;
    let gemini = groups.iter().find(|group| {
        group["name"]
            .as_str()
            .is_some_and(|name| name.contains("Gemini"))
    })?;
    let bucket = gemini["buckets"]
        .as_array()?
        .iter()
        .find(|bucket| bucket["window"] == "5h")?;
    Some(Usage {
        used_pct: percent((1.0 - bucket["remaining_fraction"].as_f64()?) * 100.0),
        window: window_label(5),
        resets_at: time(&bucket["reset_time"]),
    })
}

fn from_fireworks(quotas: &Value, now: DateTime<Utc>) -> Option<Usage> {
    let quota = quotas["quotas"].as_array()?.iter().find(|quota| {
        quota["name"]
            .as_str()
            .is_some_and(|name| name.rsplit('/').next() == Some(FIREWORKS_QUOTA))
    })?;
    let value = &quota["value"];
    let limit = value
        .as_f64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
        .filter(|limit| *limit > 0.0)?;
    let (year, month) = match now.month() {
        12 => (now.year() + 1, 1),
        month => (now.year(), month + 1),
    };
    Some(Usage {
        used_pct: percent(quota["usage"].as_f64()? / limit * 100.0),
        window: "month".to_owned(),
        resets_at: Utc
            .with_ymd_and_hms(year, month, 1, 0, 0, 0)
            .single()
            .map(|at| at.timestamp_millis()),
    })
}

pub(crate) async fn antigravity(program: &str, env: Env<'_>) -> Result<Option<Usage>, String> {
    let output = Command::new(program)
        .args(["usage", "--json"])
        .env_clear()
        .envs(env.iter().cloned())
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let reply = finish(program, output).await?;
    Ok(from_antigravity(&reply))
}

pub(crate) async fn fireworks(env: Env<'_>) -> Result<Option<Usage>, String> {
    let Some((_, key)) = env.iter().find(|(name, _)| name == FIREWORKS_KEY) else {
        return Ok(None);
    };
    let accounts = fetch(&format!("{FIREWORKS_API}/accounts"), key, env).await?;
    let Some(account) = accounts["accounts"][0]["name"].as_str() else {
        return Err("the key has no accounts".to_owned());
    };
    let quotas = fetch(
        &format!("{FIREWORKS_API}/{account}/quotas?pageSize=200"),
        key,
        env,
    )
    .await?;
    Ok(from_fireworks(&quotas, Utc::now()))
}

async fn fetch(url: &str, key: &str, env: Env<'_>) -> Result<Value, String> {
    let mut child = Command::new("curl")
        .args(["--silent", "--show-error", "--fail", "--max-time", "20"])
        .args(["--config", "-", url])
        .env_clear()
        .envs(env.iter().cloned())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| error.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let header = format!("header = \"Authorization: Bearer {key}\"\n");
        stdin
            .write_all(header.as_bytes())
            .await
            .map_err(|error| error.to_string())?;
    }
    finish("curl", child.wait_with_output()).await
}

async fn finish(
    program: &str,
    output: impl Future<Output = std::io::Result<std::process::Output>>,
) -> Result<Value, String> {
    let output = tokio::time::timeout(LIMIT, output)
        .await
        .map_err(|_| format!("{program} did not answer"))?
        .map_err(|error| format!("{program}: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    serde_json::from_slice(&output.stdout).map_err(|error| format!("{program}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_shortest_plan_window_is_shown() {
        let status = json!({ "pools": [
            { "poolId": "plan", "meters": [
                { "meterId": "seven_day", "usedPercent": 50.4, "window": "P7D" },
                { "meterId": "five_hour", "usedPercent": 67.6, "window": "PT5H",
                  "resetsAt": "2026-12-22T00:00:00.000Z" },
            ]},
            { "poolId": "extra_usage", "meters": [] },
        ]});
        assert_eq!(
            from_quota(&status),
            Some(Usage {
                used_pct: 68,
                window: "5 h".to_owned(),
                resets_at: Some(1_797_897_600_000),
            })
        );
    }

    #[test]
    fn a_plan_with_only_a_weekly_window_says_so_and_no_data_is_no_usage() {
        let weekly = json!({ "pools": [{ "meters": [{ "usedPercent": 50.4, "window": "P7D" }] }] });
        let usage = from_quota(&weekly).unwrap();
        assert_eq!((usage.used_pct, usage.window.as_str()), (50, "7 d"));
        for empty in [
            json!({ "pools": [] }),
            json!({ "pools": [{ "meters": [{ "window": "PT5H" }] }] }),
            Value::Null,
        ] {
            assert_eq!(from_quota(&empty), None, "{empty}");
        }
    }

    #[test]
    fn the_google_five_hour_bucket_becomes_used_percent() {
        let reply = json!({ "command": { "data": { "groups": [
            { "name": "Claude and GPT models", "buckets": [{ "window": "5h", "remaining_fraction": 1 }] },
            { "name": "Gemini Models", "buckets": [
                { "window": "weekly", "remaining_fraction": 0.64 },
                { "window": "5h", "remaining_fraction": 0.93, "reset_time": "2026-12-22T00:00:04Z" },
            ]},
        ]}}});
        assert_eq!(
            from_antigravity(&reply),
            Some(Usage {
                used_pct: 7,
                window: "5 h".to_owned(),
                resets_at: Some(1_797_897_604_000),
            })
        );
    }

    #[test]
    fn fireworks_usage_is_the_monthly_spend_against_its_limit() {
        let now = Utc.with_ymd_and_hms(2026, 12, 21, 15, 0, 0).unwrap();
        let quotas = |limit: &str| {
            json!({ "quotas": [
                { "name": "accounts/a/quotas/h100-us-iowa-1", "value": "8", "usage": 1 },
                { "name": "accounts/a/quotas/monthly-spend-usd", "value": limit, "usage": 13.5 },
            ]})
        };
        assert_eq!(
            from_fireworks(&quotas("50"), now),
            Some(Usage {
                used_pct: 27,
                window: "month".to_owned(),
                resets_at: Some(1_798_761_600_000),
            })
        );
        assert_eq!(from_fireworks(&quotas("0"), now), None);
    }
}
