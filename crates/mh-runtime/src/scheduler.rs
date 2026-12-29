use chrono::FixedOffset;
use mh_protocol::UnixMs;
use mh_protocol::agents::{Agent, TaskSchedule};

pub fn resolve_offset(timezone: &str) -> FixedOffset {
    let secs = TaskSchedule::resolve_timezone_offset_secs(timezone);
    FixedOffset::east_opt(secs).unwrap_or_else(|| FixedOffset::west_opt(6 * 3600).unwrap())
}

pub fn compute_next_run_at(schedule: &TaskSchedule, after_ms: UnixMs) -> Option<UnixMs> {
    schedule.next_run_at(after_ms)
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
    use chrono::{Datelike, TimeZone, Utc};
    use mh_protocol::agents::{AgentAvatar, BotConfig, SchedulePreset, Status};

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
            tool_count: 0,
            thinking_count: 0,
            activity_rev: 0,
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

    fn monthly(days: Vec<u8>, hour: u8, minute: u8, timezone: &str) -> TaskSchedule {
        TaskSchedule {
            preset: SchedulePreset::Monthly,
            days,
            hour,
            minute,
            interval_hours: None,
            window_start_hour: None,
            window_end_hour: None,
            timezone: timezone.into(),
        }
    }

    fn local_ms(tz: &str, y: i32, m: u32, d: u32, h: u32, min: u32, sec: u32) -> UnixMs {
        resolve_offset(tz)
            .with_ymd_and_hms(y, m, d, h, min, sec)
            .unwrap()
            .timestamp_millis()
    }

    #[test]
    fn monthly_multi_day_runs_each_configured_day_in_order() {
        // Unsorted + duplicate input [30, 15, 30] in CDMX at 09:00.
        let sched = monthly(vec![30, 15, 30], 9, 0, "America/Mexico_City");

        // Before 15th in Jan 2026 -> Jan 15 09:00 CDMX.
        let t0 = local_ms("America/Mexico_City", 2026, 1, 10, 8, 0, 0);
        let r1 = compute_next_run_at(&sched, t0).unwrap();
        assert_eq!(r1, local_ms("America/Mexico_City", 2026, 1, 15, 9, 0, 0));

        // Exactly at Jan 15 09:00 -> advances to Jan 30 09:00 CDMX.
        let r2 = compute_next_run_at(&sched, r1).unwrap();
        assert_eq!(r2, local_ms("America/Mexico_City", 2026, 1, 30, 9, 0, 0));

        // Exactly at Jan 30 09:00 -> advances to Feb 15 09:00 CDMX.
        let r3 = compute_next_run_at(&sched, r2).unwrap();
        assert_eq!(r3, local_ms("America/Mexico_City", 2026, 2, 15, 9, 0, 0));

        // Exactly at Feb 15 09:00 (non-leap 2026) -> day 30 clamps to Feb 28 09:00 CDMX.
        let r4 = compute_next_run_at(&sched, r3).unwrap();
        assert_eq!(r4, local_ms("America/Mexico_City", 2026, 2, 28, 9, 0, 0));

        // Exactly at Feb 28 09:00 -> advances to Mar 15 09:00 CDMX (does not lose day 30).
        let r5 = compute_next_run_at(&sched, r4).unwrap();
        assert_eq!(r5, local_ms("America/Mexico_City", 2026, 3, 15, 9, 0, 0));

        // Exactly at Mar 15 09:00 -> Mar 30 09:00 CDMX!
        let r6 = compute_next_run_at(&sched, r5).unwrap();
        assert_eq!(r6, local_ms("America/Mexico_City", 2026, 3, 30, 9, 0, 0));
    }

    #[test]
    fn monthly_end_of_month_february_non_leap_and_leap_deduplicates_without_losing_days() {
        // Configured days 29, 30, 31 should fire ONCE on Feb 28 (non-leap) or Feb 29 (leap),
        // then resume 29, 30, 31 in March without losing any configured day.
        let sched = monthly(vec![29, 30, 31], 10, 30, "UTC");

        // Non-leap year: Feb 2026 has 28 days.
        let feb_start_2026 = local_ms("UTC", 2026, 2, 1, 0, 0, 0);
        let feb_2026 = compute_next_run_at(&sched, feb_start_2026).unwrap();
        assert_eq!(feb_2026, local_ms("UTC", 2026, 2, 28, 10, 30, 0));

        // After firing on Feb 28, next run is Mar 29 (no duplicate on Feb 28).
        let mar_29 = compute_next_run_at(&sched, feb_2026).unwrap();
        assert_eq!(mar_29, local_ms("UTC", 2026, 3, 29, 10, 30, 0));
        let mar_30 = compute_next_run_at(&sched, mar_29).unwrap();
        assert_eq!(mar_30, local_ms("UTC", 2026, 3, 30, 10, 30, 0));
        let mar_31 = compute_next_run_at(&sched, mar_30).unwrap();
        assert_eq!(mar_31, local_ms("UTC", 2026, 3, 31, 10, 30, 0));

        // Leap year: Feb 2028 has 29 days.
        let feb_start_2028 = local_ms("UTC", 2028, 2, 1, 0, 0, 0);
        let feb_2028 = compute_next_run_at(&sched, feb_start_2028).unwrap();
        assert_eq!(feb_2028, local_ms("UTC", 2028, 2, 29, 10, 30, 0));

        // After firing on Feb 29 2028, advances directly to Mar 29 2028 (no duplicate).
        let mar_2028 = compute_next_run_at(&sched, feb_2028).unwrap();
        assert_eq!(mar_2028, local_ms("UTC", 2028, 3, 29, 10, 30, 0));
    }

    #[test]
    fn monthly_day_31_tracks_30_and_31_day_months_and_year_rollover() {
        let sched = monthly(vec![31], 9, 0, "Europe/Madrid");
        let mut cursor = local_ms("Europe/Madrid", 2026, 1, 1, 0, 0, 0);
        let expected_dates = [
            (2026, 1, 31),
            (2026, 2, 28),
            (2026, 3, 31),
            (2026, 4, 30),
            (2026, 5, 31),
            (2026, 6, 30),
            (2026, 7, 31),
            (2026, 8, 31),
            (2026, 9, 30),
            (2026, 10, 31),
            (2026, 11, 30),
            (2026, 12, 31),
            (2027, 1, 31),
        ];
        for (y, m, d) in expected_dates {
            let next = compute_next_run_at(&sched, cursor).unwrap();
            assert_eq!(
                next,
                local_ms("Europe/Madrid", y, m, d, 9, 0, 0),
                "expected {y}-{m:02}-{d:02}"
            );
            cursor = next;
        }
    }

    #[test]
    fn monthly_year_rollover_respects_timezone_across_utc_midnight() {
        // Dec 31 2026 23:30 CDMX is Jan 1 2027 05:30 UTC.
        let sched = monthly(vec![15, 31], 23, 30, "America/Mexico_City");
        let before = local_ms("America/Mexico_City", 2026, 12, 31, 23, 0, 0);
        let dec_31 = compute_next_run_at(&sched, before).unwrap();
        assert_eq!(
            dec_31,
            local_ms("America/Mexico_City", 2026, 12, 31, 23, 30, 0)
        );

        let jan_15 = compute_next_run_at(&sched, dec_31).unwrap();
        assert_eq!(
            jan_15,
            local_ms("America/Mexico_City", 2027, 1, 15, 23, 30, 0)
        );
    }

    #[test]
    fn monthly_empty_days_defaults_to_current_day_clamped_to_month_length() {
        let sched = monthly(vec![], 9, 0, "UTC");
        // Jan 31 at 10:00 -> next month is Feb 28 09:00.
        let jan_31_late = local_ms("UTC", 2026, 1, 31, 10, 0, 0);
        let next = compute_next_run_at(&sched, jan_31_late).unwrap();
        assert_eq!(next, local_ms("UTC", 2026, 2, 28, 9, 0, 0));
    }

    #[test]
    fn daily_and_weekly_presets_remain_unchanged() {
        let daily = TaskSchedule {
            preset: SchedulePreset::Daily,
            days: vec![0, 1, 2, 3, 4, 5, 6],
            hour: 8,
            minute: 15,
            interval_hours: None,
            window_start_hour: None,
            window_end_hour: None,
            timezone: "UTC".into(),
        };
        let t = local_ms("UTC", 2026, 6, 10, 9, 0, 0);
        assert_eq!(
            compute_next_run_at(&daily, t).unwrap(),
            local_ms("UTC", 2026, 6, 11, 8, 15, 0)
        );

        let weekly = TaskSchedule {
            preset: SchedulePreset::Weekly,
            days: vec![2], // Wednesday
            hour: 14,
            minute: 0,
            interval_hours: None,
            window_start_hour: None,
            window_end_hour: None,
            timezone: "UTC".into(),
        };
        // 2026-06-10 is Wednesday; after 14:00 -> next Wednesday 2026-06-17.
        let wed_late = local_ms("UTC", 2026, 6, 10, 15, 0, 0);
        assert_eq!(
            compute_next_run_at(&weekly, wed_late).unwrap(),
            local_ms("UTC", 2026, 6, 17, 14, 0, 0)
        );
    }

    #[test]
    fn civil_calendar_matches_chrono_across_leap_and_century_dates() {
        for (y, m, d) in [
            (2000, 2, 29),
            (2024, 2, 29),
            (2026, 2, 28),
            (2026, 12, 31),
            (2027, 1, 1),
            (2028, 2, 29),
            (2100, 2, 28),
            (2100, 3, 1),
        ] {
            let dt = Utc.with_ymd_and_hms(y, m, d, 13, 45, 0).unwrap();
            let (py, pm, pd, ph, pmin, pw) =
                TaskSchedule::local_parts(dt.timestamp_millis(), "UTC");
            assert_eq!((py, pm, pd, ph, pmin), (y, m, d, 13, 45));
            assert_eq!(pw, dt.weekday().num_days_from_monday() as u8);
        }
        assert_eq!(TaskSchedule::days_in_month(2000, 2), 29);
        assert_eq!(TaskSchedule::days_in_month(2100, 2), 28);
        assert_eq!(TaskSchedule::days_in_month(2028, 2), 29);
        assert_eq!(TaskSchedule::days_in_month(2026, 2), 28);
    }

    #[test]
    fn monthly_handles_one_ms_before_positive_tz_rollover_century_and_overflow() {
        // 1ms before scheduled time still returns that exact scheduled time
        let sched = monthly(vec![15, 30], 9, 0, "UTC");
        let target = local_ms("UTC", 2026, 4, 15, 9, 0, 0);
        assert_eq!(compute_next_run_at(&sched, target - 1), Some(target));

        // Positive UTC offset (Asia/Tokyo, UTC+9): Jan 1 2027 00:30 JST is Dec 31 2026 15:30 UTC
        let tokyo = monthly(vec![1, 31], 0, 30, "Asia/Tokyo");
        let dec31_tokyo = local_ms("Asia/Tokyo", 2026, 12, 31, 0, 30, 0);
        assert_eq!(
            compute_next_run_at(&tokyo, dec31_tokyo),
            Some(local_ms("Asia/Tokyo", 2027, 1, 1, 0, 30, 0))
        );

        // Century non-leap year 2100: day 30 in Feb 2100 clamps to Feb 28 2100
        let feb_2100 = local_ms("UTC", 2100, 2, 1, 0, 0, 0);
        assert_eq!(
            compute_next_run_at(&monthly(vec![30], 9, 0, "UTC"), feb_2100),
            Some(local_ms("UTC", 2100, 2, 28, 9, 0, 0))
        );

        // Extreme timestamps never panic: overflow returns None, i64::MIN in UTC advances cleanly
        assert_eq!(compute_next_run_at(&sched, i64::MAX), None);
        assert_eq!(compute_next_run_at(&tokyo, i64::MAX), None);
        assert_eq!(
            compute_next_run_at(&monthly(vec![15], 9, 0, "America/Mexico_City"), i64::MIN),
            None
        );
        assert!(compute_next_run_at(&sched, i64::MIN).is_some_and(|ts| ts > i64::MIN));

        // Malformed UTC offsets fall back cleanly to default CDMX (-6h)
        assert_eq!(TaskSchedule::resolve_timezone_offset_secs("+-5"), -6 * 3600);
        assert_eq!(
            TaskSchedule::resolve_timezone_offset_secs("+1:-30"),
            -6 * 3600
        );
        assert_eq!(
            TaskSchedule::resolve_timezone_offset_secs("+14:30"),
            -6 * 3600
        );
        assert_eq!(
            TaskSchedule::resolve_timezone_offset_secs("UTC+05:30"),
            5 * 3600 + 30 * 60
        );

        // Monthly ignores stale interval_hours instead of deadlocking
        let mut stale_interval = monthly(vec![15, 30], 9, 0, "UTC");
        stale_interval.interval_hours = Some(4);
        assert_eq!(
            compute_next_run_at(&stale_interval, local_ms("UTC", 2026, 4, 1, 0, 0, 0)),
            Some(local_ms("UTC", 2026, 4, 15, 9, 0, 0))
        );
    }
}
