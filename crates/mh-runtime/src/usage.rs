use std::process::Stdio;
use std::time::Duration;

use chrono::DateTime;
use mh_protocol::UnixMs;
use mh_protocol::providers::{Usage, UsageWindow};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

const LIMIT: Duration = Duration::from_secs(45);
const CLAUDE_LIMIT: Duration = Duration::from_secs(20);
const CLAUDE_USAGE_REQ: &str = r#"{"type":"control_request","request_id":"mango-usage","request":{"subtype":"get_usage","skip_behaviors":true}}"#;

type Env<'a> = &'a [(String, String)];

fn percent(value: f64) -> u8 {
    value.round().clamp(0.0, 100.0) as u8
}

fn time(text: &Value) -> Option<UnixMs> {
    if let Some(secs) = text.as_f64() {
        if secs.is_finite() && secs > 0.0 {
            return Some((secs * 1000.0).round() as UnixMs);
        }
        return None;
    }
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

fn friendly_window(hours: u32, meter_id: Option<&str>) -> String {
    if let Some(id) = meter_id {
        let lower = id.to_ascii_lowercase();
        if lower == "five_hour" || lower == "session" {
            return "5-hour".to_owned();
        }
        if lower == "seven_day" || lower == "weekly" || lower == "weekly_all" {
            return "Weekly".to_owned();
        }
        if let Some(rest) = lower.strip_prefix("seven_day_") {
            let scoped = title_case(rest);
            return format!("Weekly · {scoped}");
        }
    }
    match hours {
        5 => "5-hour".to_owned(),
        168 => "Weekly".to_owned(),
        h if h >= 24 && h % 24 == 0 => format!("{}-day", h / 24),
        h => format!("{h}-hour"),
    }
}

fn title_case(raw: &str) -> String {
    raw.split(['_', '-', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn millis(value: &Value) -> Option<UnixMs> {
    if let Some(ms) = value.as_i64() {
        return (ms > 0).then_some(ms);
    }
    if let Some(ms) = value.as_f64() {
        if ms.is_finite() && ms > 0.0 {
            return Some(ms.round() as UnixMs);
        }
        return None;
    }
    DateTime::parse_from_rfc3339(value.as_str()?)
        .ok()
        .map(|at| at.timestamp_millis())
}

fn zcode_window_info(key: &str, raw_label: &str) -> (u32, String, String) {
    let lower_key = key.to_ascii_lowercase();
    let lower_label = raw_label.trim().to_ascii_lowercase();
    if lower_key.contains("5h") || lower_label == "5h" || lower_label == "5-hour" {
        (5, "5-hour".to_owned(), "5 h".to_owned())
    } else if lower_key.contains("7d")
        || lower_key.contains("week")
        || lower_label == "week"
        || lower_label == "weekly"
    {
        (168, "Weekly".to_owned(), "7 d".to_owned())
    } else if lower_key.contains("month")
        || lower_key.contains("30d")
        || lower_label == "month"
        || lower_label == "monthly"
    {
        (720, "Monthly".to_owned(), "30 d".to_owned())
    } else {
        let label = if raw_label.trim().is_empty() {
            title_case(key)
        } else {
            raw_label.trim().to_owned()
        };
        (u32::MAX, label.clone(), label)
    }
}

pub(crate) fn from_zcode(stats: &Value) -> Option<Usage> {
    let mut entries: Vec<(u32, UsageWindow)> = Vec::new();
    let glm = &stats["glm"];
    if glm["kind"].as_str() == Some("success")
        && let Some(items) = glm["items"].as_array()
    {
        for item in items {
            let Some(used) = item["usedPercent"].as_f64() else {
                continue;
            };
            let key = item["key"].as_str().unwrap_or("");
            let raw_label = item["label"].as_str().unwrap_or("");
            let (rank, label, win) = zcode_window_info(key, raw_label);
            entries.push((
                rank,
                UsageWindow {
                    label,
                    used_pct: percent(used),
                    window: win,
                    resets_at: millis(&item["nextResetTime"]),
                },
            ));
        }
    }
    if entries.is_empty() {
        let zcode = &stats["zcode"];
        if zcode["kind"].as_str() == Some("success")
            && let Some(windows) = zcode["windows"].as_array()
        {
            for win in windows {
                let Some(used) = win["usagePercent"].as_f64() else {
                    continue;
                };
                let label = win["label"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Start Plan")
                    .to_owned();
                entries.push((
                    u32::MAX,
                    UsageWindow {
                        label,
                        used_pct: percent(used),
                        window: "Start Plan".to_owned(),
                        resets_at: millis(&win["resetsAt"]),
                    },
                ));
            }
        }
    }
    if entries.is_empty() {
        return None;
    }
    entries.sort_by_key(|(rank, _)| *rank);
    let windows: Vec<UsageWindow> = entries.into_iter().map(|(_, w)| w).collect();
    let first = &windows[0];
    Some(Usage {
        used_pct: first.used_pct,
        window: first.window.clone(),
        resets_at: first.resets_at,
        windows,
    })
}

pub(crate) fn from_quota(status: &Value) -> Option<Usage> {
    let plan = status["pools"]
        .as_array()?
        .iter()
        .find(|pool| pool["meters"].as_array().is_some_and(|m| !m.is_empty()))?;
    let mut entries: Vec<(u32, UsageWindow)> = plan["meters"]
        .as_array()?
        .iter()
        .filter_map(|meter| {
            let used = meter["usedPercent"].as_f64()?;
            let hrs = hours(meter["window"].as_str()?)?;
            let win = UsageWindow {
                label: friendly_window(hrs, meter["meterId"].as_str()),
                used_pct: percent(used),
                window: window_label(hrs),
                resets_at: time(&meter["resetsAt"]),
            };
            Some((hrs, win))
        })
        .collect();
    if entries.is_empty() {
        return None;
    }
    entries.sort_by_key(|(hrs, _)| *hrs);
    let windows: Vec<UsageWindow> = entries.into_iter().map(|(_, w)| w).collect();
    let first = &windows[0];
    Some(Usage {
        used_pct: first.used_pct,
        window: first.window.clone(),
        resets_at: first.resets_at,
        windows,
    })
}

pub(crate) fn from_claude_cli(reply: &Value) -> Option<Usage> {
    let response = &reply["response"];
    if response["subtype"].as_str() != Some("success") {
        return None;
    }
    let rate_limits = &response["response"]["rate_limits"];
    let mut windows = Vec::new();
    if let Some(limits) = rate_limits["limits"].as_array() {
        for limit in limits {
            let Some(pct) = limit["percent"].as_f64() else {
                continue;
            };
            let kind = limit["kind"].as_str().unwrap_or("limit");
            let scope = limit["scope"]["model"]["display_name"]
                .as_str()
                .or_else(|| limit["scope"]["surface"].as_str());
            let (label, win) = match kind {
                "session" => ("5-hour".to_owned(), "5 h".to_owned()),
                "weekly_all" => ("Weekly".to_owned(), "7 d".to_owned()),
                "weekly_scoped" => {
                    let name = scope.map(str::to_owned).unwrap_or_else(|| "Model".into());
                    (format!("Weekly · {name}"), "7 d".to_owned())
                }
                other => {
                    let name = scope
                        .map(str::to_owned)
                        .unwrap_or_else(|| title_case(other));
                    let win = if other.contains("week") {
                        "7 d".to_owned()
                    } else {
                        "5 h".to_owned()
                    };
                    (name, win)
                }
            };
            windows.push(UsageWindow {
                label,
                used_pct: percent(pct),
                window: win,
                resets_at: time(&limit["resets_at"]),
            });
        }
    }
    if windows.is_empty() {
        if let Some(util) = rate_limits["five_hour"]["utilization"].as_f64() {
            windows.push(UsageWindow {
                label: "5-hour".to_owned(),
                used_pct: percent(util),
                window: "5 h".to_owned(),
                resets_at: time(&rate_limits["five_hour"]["resets_at"]),
            });
        }
        if let Some(util) = rate_limits["seven_day"]["utilization"].as_f64() {
            windows.push(UsageWindow {
                label: "Weekly".to_owned(),
                used_pct: percent(util),
                window: "7 d".to_owned(),
                resets_at: time(&rate_limits["seven_day"]["resets_at"]),
            });
        }
    } else if !windows.iter().any(|w| w.window == "5 h")
        && let Some(util) = rate_limits["five_hour"]["utilization"].as_f64()
    {
        windows.insert(
            0,
            UsageWindow {
                label: "5-hour".to_owned(),
                used_pct: percent(util),
                window: "5 h".to_owned(),
                resets_at: time(&rate_limits["five_hour"]["resets_at"]),
            },
        );
    }
    let first = windows.first()?;
    Some(Usage {
        used_pct: first.used_pct,
        window: first.window.clone(),
        resets_at: first.resets_at,
        windows,
    })
}

fn agy_group_label(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains("gemini") {
        "Gemini".to_owned()
    } else if lower.contains("claude") || lower.contains("gpt") {
        "Claude & GPT".to_owned()
    } else {
        name.trim().to_owned()
    }
}

fn from_antigravity(reply: &Value) -> Option<Usage> {
    let groups = reply["command"]["data"]["groups"].as_array()?;
    let mut windows = Vec::new();
    let mut primary: Option<UsageWindow> = None;

    // Order Gemini groups before external/3P model groups.
    let mut ordered: Vec<&Value> = groups.iter().collect();
    ordered.sort_by_key(|group| {
        let name = group["name"].as_str().unwrap_or("");
        if name.to_ascii_lowercase().contains("gemini") {
            0
        } else {
            1
        }
    });

    for group in ordered {
        let group_name = agy_group_label(group["name"].as_str().unwrap_or(""));
        let Some(buckets) = group["buckets"].as_array() else {
            continue;
        };
        for (bucket_key, short_win, long_win) in
            [("5h", "5 h", "5-hour"), ("weekly", "7 d", "Weekly")]
        {
            let Some(bucket) = buckets
                .iter()
                .find(|candidate| candidate["window"].as_str() == Some(bucket_key))
            else {
                continue;
            };
            let Some(remaining) = bucket["remaining_fraction"].as_f64() else {
                continue;
            };
            let label = if group_name.is_empty() {
                long_win.to_owned()
            } else {
                format!("{group_name} · {long_win}")
            };
            let entry = UsageWindow {
                label,
                used_pct: percent((1.0 - remaining) * 100.0),
                window: short_win.to_owned(),
                resets_at: time(&bucket["reset_time"]),
            };
            if primary.is_none() && group_name == "Gemini" && bucket_key == "5h" {
                primary = Some(entry.clone());
            }
            windows.push(entry);
        }
    }
    let first = primary.or_else(|| windows.first().cloned())?;
    Some(Usage {
        used_pct: first.used_pct,
        window: first.window,
        resets_at: first.resets_at,
        windows,
    })
}

pub(crate) async fn claude(env: Env<'_>) -> Result<Option<Usage>, String> {
    let mut child = Command::new("claude")
        .args([
            "-p",
            "--safe-mode",
            "--no-session-persistence",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
        ])
        .env_clear()
        .envs(env.iter().cloned())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| format!("claude: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let mut line = String::from(CLAUDE_USAGE_REQ);
        line.push('\n');
        let _ = stdin.write_all(line.as_bytes()).await;
        let _ = stdin.flush().await;
    }
    let Some(stdout) = child.stdout.take() else {
        return Ok(None);
    };
    let mut lines = BufReader::new(stdout).lines();
    let found = tokio::time::timeout(CLAUDE_LIMIT, async {
        while let Ok(Some(line)) = lines.next_line().await {
            if line.contains("\"control_response\"") {
                return serde_json::from_str::<Value>(&line)
                    .map_err(|error| format!("claude: {error}"));
            }
        }
        Err("claude did not answer".to_owned())
    })
    .await
    .map_err(|_| "claude usage timed out".to_owned())??;
    let _ = child.kill().await;
    Ok(from_claude_cli(&found))
}

pub(crate) async fn antigravity(program: &str, env: Env<'_>) -> Result<Option<Usage>, String> {
    let output = Command::new(program)
        .args(["-p", "/usage", "--output-format", "json"])
        .env_clear()
        .envs(env.iter().cloned())
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    if let Ok(reply) = finish(program, output).await
        && let Some(usage) = from_antigravity(&reply)
    {
        return Ok(Some(usage));
    }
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
    fn all_plan_windows_are_kept_with_shortest_as_primary() {
        let status = json!({ "pools": [
            { "poolId": "plan", "meters": [
                { "meterId": "seven_day", "usedPercent": 50.4, "window": "P7D" },
                { "meterId": "five_hour", "usedPercent": 67.6, "window": "PT5H",
                  "resetsAt": "2026-12-22T00:00:00.000Z" },
            ]},
            { "poolId": "extra_usage", "meters": [] },
        ]});
        let usage = from_quota(&status).unwrap();
        assert_eq!(usage.used_pct, 68);
        assert_eq!(usage.window, "5 h");
        assert_eq!(usage.resets_at, Some(1_797_897_600_000));
        assert_eq!(usage.windows.len(), 2);
        assert_eq!(usage.windows[0].label, "5-hour");
        assert_eq!(usage.windows[1].label, "Weekly");
        assert_eq!(usage.windows[1].used_pct, 50);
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
    fn claude_cli_usage_parses_five_hour_and_weekly_limits() {
        let reply = json!({
            "type": "control_response",
            "response": {
                "subtype": "success",
                "response": {
                    "rate_limits": {
                        "five_hour": { "utilization": 22.4, "resets_at": "2026-12-22T18:00:00Z" },
                        "seven_day": { "utilization": 41.2, "resets_at": "2026-12-29T17:00:00Z" },
                        "limits": [
                            { "kind": "weekly_all", "percent": 41.2, "resets_at": "2026-12-29T17:00:00Z" }
                        ]
                    }
                }
            }
        });
        let usage = from_claude_cli(&reply).unwrap();
        assert_eq!(usage.used_pct, 22);
        assert_eq!(usage.window, "5 h");
        assert_eq!(usage.windows.len(), 2);
        assert_eq!(usage.windows[0].label, "5-hour");
        assert_eq!(usage.windows[1].label, "Weekly");
        assert_eq!(usage.windows[1].used_pct, 41);
    }

    #[test]
    fn google_keeps_gemini_and_external_model_windows() {
        let reply = json!({ "command": { "data": { "groups": [
            { "name": "Claude and GPT models", "buckets": [
                { "window": "5h", "remaining_fraction": 0.8 },
                { "window": "weekly", "remaining_fraction": 0.9 },
            ]},
            { "name": "Gemini Models", "buckets": [
                { "window": "weekly", "remaining_fraction": 0.64 },
                { "window": "5h", "remaining_fraction": 0.93, "reset_time": "2026-12-22T00:00:04Z" },
            ]},
        ]}}});
        let usage = from_antigravity(&reply).unwrap();
        assert_eq!(usage.used_pct, 7);
        assert_eq!(usage.window, "5 h");
        assert_eq!(usage.resets_at, Some(1_797_897_604_000));
        assert_eq!(usage.windows.len(), 4);
        assert_eq!(usage.windows[0].label, "Gemini · 5-hour");
        assert_eq!(usage.windows[1].label, "Gemini · Weekly");
        assert_eq!(usage.windows[1].used_pct, 36);
        assert_eq!(usage.windows[2].label, "Claude & GPT · 5-hour");
        assert_eq!(usage.windows[2].used_pct, 20);
        assert_eq!(usage.windows[3].label, "Claude & GPT · Weekly");
        assert_eq!(usage.windows[3].used_pct, 10);
    }

    #[test]
    fn zcode_usage_parses_glm_windows_and_falls_back_to_start_plan() {
        let glm = json!({
            "glm": {
                "kind": "success",
                "level": "pro",
                "items": [
                    { "key": "token_7d", "label": "Week", "usedPercent": 22.4, "nextResetTime": 1_798_500_000_000i64 },
                    { "key": "token_5h", "label": "5h", "usedPercent": 35.6, "nextResetTime": 1_797_897_600_000i64 },
                ]
            },
            "zcode": { "kind": "unavailable" }
        });
        let usage = from_zcode(&glm).unwrap();
        assert_eq!(usage.used_pct, 36);
        assert_eq!(usage.window, "5 h");
        assert_eq!(usage.resets_at, Some(1_797_897_600_000));
        assert_eq!(usage.windows.len(), 2);
        assert_eq!(usage.windows[0].label, "5-hour");
        assert_eq!(usage.windows[1].label, "Weekly");
        assert_eq!(usage.windows[1].used_pct, 22);

        let start_plan = json!({
            "glm": { "kind": "unavailable" },
            "zcode": {
                "kind": "success",
                "planName": "ZCODE GLOBAL BUILD",
                "windows": [
                    { "key": "ent-1", "label": "ZCODE GLOBAL BUILD · GLM-5.3-Flash", "usagePercent": 48.2, "resetsAt": 1_799_000_000_000i64 }
                ]
            }
        });
        let usage = from_zcode(&start_plan).unwrap();
        assert_eq!(usage.used_pct, 48);
        assert_eq!(usage.windows[0].label, "ZCODE GLOBAL BUILD · GLM-5.3-Flash");
        assert_eq!(usage.resets_at, Some(1_799_000_000_000));

        assert_eq!(
            from_zcode(
                &json!({ "glm": { "kind": "unavailable" }, "zcode": { "kind": "unavailable" } })
            ),
            None
        );
    }
}
