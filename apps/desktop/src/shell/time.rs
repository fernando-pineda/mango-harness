use mh_i18n::Lang;
use mh_protocol::UnixMs;
use rune::LocalTime;

use super::texts;

const DAY_MS: i64 = 86_400_000;

pub fn day(at: UnixMs, local: LocalTime) -> i64 {
    (at + i64::from(local.offset) * 1000).div_euclid(DAY_MS)
}

pub fn date_marker(lang: Lang, local: LocalTime, days_ago: i64) -> String {
    let date = texts::date(lang, days_ago, local.day, local.month);
    format!("{date} · {}:{:02}", local.hour, local.minute)
}

pub fn elapsed(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE_MS: i64 = 60_000;
    const NOON: i64 = 1_798_372_800_000;

    #[test]
    fn date_markers_follow_the_local_day() {
        let marker = |at: i64, offset: i32| {
            let local = LocalTime::at_offset(at, offset);
            let today = day(NOON, LocalTime::at_offset(NOON, offset));
            date_marker(Lang::Es, local, today - day(at, local))
        };
        assert_eq!(marker(NOON - 78 * MINUTE_MS, 0), "Hoy · 10:42");
        assert_eq!(marker(NOON - DAY_MS, 0), "Ayer · 12:00");
        assert_eq!(marker(NOON - 27 * DAY_MS, 0), "30 nov · 12:00");
        assert_eq!(marker(NOON - 7 * 60 * MINUTE_MS, -6 * 3600), "Ayer · 23:00");
    }

    #[test]
    fn elapsed_time_shows_minutes_and_seconds() {
        assert_eq!(elapsed(64), "1:04");
    }
}
