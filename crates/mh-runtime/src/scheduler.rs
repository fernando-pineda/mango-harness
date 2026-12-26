use chrono::{Datelike, Duration, FixedOffset, NaiveDate, TimeZone, Utc, Weekday};
use mh_protocol::UnixMs;
use mh_protocol::agents::{Agent, SchedulePreset, TaskSchedule};

pub fn resolve_offset(timezone: &str) -> FixedOffset {
    let tz = timezone.trim();
    let secs = match tz.to_ascii_lowercase().as_str() {
        "" | "cdmx" | "america/mexico_city" | "america/merida" | "cst" | "america/chicago" => {
            -6 * 3600
        }
        "utc" | "gmt" | "europe/london" => 0,
        "america/new_york" | "est" | "america/bogota" | "america/lima" => -5 * 3600,
        "america/los_angeles" | "pst" => -8 * 3600,
        "america/denver" | "mst" => -7 * 3600,
        "america/sao_paulo" | "america/argentina/buenos_aires" => -3 * 3600,
        "europe/madrid" | "europe/paris" | "europe/berlin" | "cet" => 3600,
        "asia/tokyo" => 9 * 3600,
        other => parse_utc_offset(other).unwrap_or(-6 * 3600),
    };
    FixedOffset::east_opt(secs).unwrap_or_else(|| FixedOffset::west_opt(6 * 3600).unwrap())
}

fn parse_utc_offset(raw: &str) -> Option<i32> {
    let stripped = raw
        .strip_prefix("utc")
        .or_else(|| raw.strip_prefix("gmt"))
        .unwrap_or(raw)
        .trim();
    if stripped.is_empty() {
        return Some(0);
    }
    let sign = if let Some(rest) = stripped.strip_prefix('+') {
        (1, rest)
    } else {
        let rest = stripped.strip_prefix('-')?;
        (-1, rest)
    };
    let (h, m) = match sign.1.split_once(':') {
        Some((hs, ms)) => (hs.parse::<i32>().ok()?, ms.parse::<i32>().ok()?),
        None => (sign.1.parse::<i32>().ok()?, 0),
    };
    if h > 14 || m >= 60 {
        return None;
    }
    Some(sign.0 * (h * 3600 + m * 60))
}

fn weekday_index(day: Weekday) -> u8 {
    match day {
        Weekday::Mon => 0,
        Weekday::Tue => 1,
        Weekday::Wed => 2,
        Weekday::Thu => 3,
        Weekday::Fri => 4,
        Weekday::Sat => 5,
        Weekday::Sun => 6,
    }
}

fn local_timestamp(offset: FixedOffset, date: NaiveDate, hour: u32, minute: u32) -> Option<UnixMs> {
    let naive = date.and_hms_opt(hour, minute, 0)?;
    offset
        .from_local_datetime(&naive)
        .single()
        .map(|dt| dt.timestamp_millis())
}

pub fn compute_next_run_at(schedule: &TaskSchedule, after_ms: UnixMs) -> Option<UnixMs> {
    let offset = resolve_offset(&schedule.timezone);
    let now_utc = Utc.timestamp_millis_opt(after_ms).single()?;
    let now_local = now_utc.with_timezone(&offset);
    let hour = u32::from(schedule.hour.min(23));
    let minute = u32::from(schedule.minute.min(59));

    if let Some(interval) = schedule.interval_hours.filter(|&h| h > 0) {
        let step = u32::from(interval.min(24));
        let start_h = u32::from(schedule.window_start_hour.unwrap_or(0).min(23));
        let end_h = u32::from(schedule.window_end_hour.unwrap_or(23).min(23));
        let allowed_days: Vec<u8> = if schedule.days.is_empty() {
            vec![0, 1, 2, 3, 4, 5, 6]
        } else {
            schedule.days.clone()
        };
        for day_offset in 0..=8 {
            let date = now_local.date_naive() + Duration::days(day_offset);
            if !allowed_days.contains(&weekday_index(date.weekday())) {
                continue;
            }
            let mut h = start_h;
            while h <= end_h {
                if let Some(ts) = local_timestamp(offset, date, h, minute)
                    && ts > after_ms
                {
                    return Some(ts);
                }
                match h.checked_add(step) {
                    Some(next_h) if next_h <= 23 => h = next_h,
                    _ => break,
                }
            }
        }
        return None;
    }

    match schedule.preset {
        SchedulePreset::Monthly => {
            let target_day = schedule
                .days
                .first()
                .copied()
                .map(|d| u32::from(d).clamp(1, 28))
                .unwrap_or_else(|| now_local.day().min(28));
            let mut year = now_local.year();
            let mut month = now_local.month();
            for _ in 0..14 {
                if let Some(date) = NaiveDate::from_ymd_opt(year, month, target_day)
                    && let Some(ts) = local_timestamp(offset, date, hour, minute)
                    && ts > after_ms
                {
                    return Some(ts);
                }
                if month == 12 {
                    year += 1;
                    month = 1;
                } else {
                    month += 1;
                }
            }
            None
        }
        SchedulePreset::Daily
        | SchedulePreset::Weekdays
        | SchedulePreset::Weekly
        | SchedulePreset::Custom => {
            let allowed_days: Vec<u8> = match schedule.preset {
                SchedulePreset::Daily => vec![0, 1, 2, 3, 4, 5, 6],
                SchedulePreset::Weekdays => vec![0, 1, 2, 3, 4],
                SchedulePreset::Weekly | SchedulePreset::Custom => {
                    if schedule.days.is_empty() {
                        vec![0]
                    } else {
                        schedule.days.clone()
                    }
                }
                SchedulePreset::Monthly => unreachable!(),
            };
            for day_offset in 0..=8 {
                let date = now_local.date_naive() + Duration::days(day_offset);
                if !allowed_days.contains(&weekday_index(date.weekday())) {
                    continue;
                }
                if let Some(ts) = local_timestamp(offset, date, hour, minute)
                    && ts > after_ms
                {
                    return Some(ts);
                }
            }
            None
        }
    }
}

pub fn is_no_reply(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.eq_ignore_ascii_case("[NO_REPLY]") || trimmed.eq_ignore_ascii_case("NO_REPLY")
}

pub fn parse_bot_mentions(text: &str, members: &[Agent]) -> Vec<Agent> {
    let mut mentioned = Vec::new();
    let mut in_code = false;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (byte_idx, ch) = chars[i];
        if ch == '`' {
            in_code = !in_code;
            i += 1;
            continue;
        }
        if !in_code && ch == '@' {
            let boundary_before =
                i == 0 || !chars[i - 1].1.is_alphanumeric() && !matches!(chars[i - 1].1, '_' | '-');
            if boundary_before {
                let rest = &text[byte_idx + 1..];
                let token_end = rest
                    .find(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '-'))
                    .unwrap_or(rest.len());
                let token = &rest[..token_end];
                if !token.is_empty()
                    && let Some(bot) = members.iter().find(|b| {
                        b.name.eq_ignore_ascii_case(token) || b.id.eq_ignore_ascii_case(token)
                    })
                    && !mentioned.iter().any(|seen: &Agent| seen.id == bot.id)
                {
                    mentioned.push(bot.clone());
                }
            }
        }
        i += 1;
    }
    mentioned
}

#[cfg(test)]
mod tests {
    use mh_protocol::agents::{AgentAvatar, BotConfig, Status};

    use super::*;

    fn sample_bot(id: &str, name: &str) -> Agent {
        Agent {
            id: id.into(),
            name: name.into(),
            folder: "sonata".into(),
            provider: "google".into(),
            model: None,
            effort: None,
            task: String::new(),
            status: Status::Done,
            started_at: 0,
            finished_at: None,
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: AgentAvatar {
                shape: "flower".into(),
                color: "#b494f0".into(),
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            archived: false,
            recovered: false,
            messages: Vec::new(),
            bot: Some(BotConfig::default()),
        }
    }

    #[test]
    fn weekdays_schedule_skips_weekend() {
        // 2026-12-25 is Friday. 10:00 CDMX = 16:00 UTC -> next weekday 9:00 CDMX is Monday 2026-12-28 15:00 UTC.
        let friday_10 = Utc.with_ymd_and_hms(2026, 12, 25, 16, 0, 0).unwrap();
        let sched = TaskSchedule {
            preset: SchedulePreset::Weekdays,
            days: vec![0, 1, 2, 3, 4],
            hour: 9,
            minute: 0,
            interval_hours: None,
            window_start_hour: None,
            window_end_hour: None,
            timezone: "America/Mexico_City".into(),
        };
        let next = compute_next_run_at(&sched, friday_10.timestamp_millis()).unwrap();
        let expected = Utc.with_ymd_and_hms(2026, 12, 28, 15, 0, 0).unwrap();
        assert_eq!(next, expected.timestamp_millis());
    }

    #[test]
    fn interval_schedule_respects_window() {
        // 2026-12-26 12:30 CDMX = 18:30 UTC; every 4h 8:00-20:00 -> next is 16:00 CDMX = 22:00 UTC.
        let now = Utc.with_ymd_and_hms(2026, 12, 26, 18, 30, 0).unwrap();
        let sched = TaskSchedule {
            preset: SchedulePreset::Custom,
            days: vec![],
            hour: 8,
            minute: 0,
            interval_hours: Some(4),
            window_start_hour: Some(8),
            window_end_hour: Some(20),
            timezone: "CDMX".into(),
        };
        let next = compute_next_run_at(&sched, now.timestamp_millis()).unwrap();
        let expected = Utc.with_ymd_and_hms(2026, 12, 26, 22, 0, 0).unwrap();
        assert_eq!(next, expected.timestamp_millis());
    }

    #[test]
    fn parses_bot_mentions_ignoring_code_spans_and_emails() {
        let members = vec![
            sample_bot("sol", "Sol"),
            sample_bot("vera", "Vera"),
            sample_bot("mateo", "Mateo"),
        ];
        let hits = parse_bot_mentions(
            "@Vera check CPA, ignore `@Sol` and email test@Mateo.com, and @mateo write hooks",
            &members,
        );
        let ids: Vec<&str> = hits.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["vera", "mateo"]);
    }

    #[test]
    fn detects_no_reply_sentinel() {
        assert!(is_no_reply("[NO_REPLY]"));
        assert!(is_no_reply("  [no_reply]\n"));
        assert!(!is_no_reply("Here is the update."));
    }
}
