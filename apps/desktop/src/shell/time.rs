use mh_protocol::UnixMs;
use rune::LocalTime;

const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 86_400_000;
const MONTHS: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
];

pub fn day(at: UnixMs, local: LocalTime) -> i64 {
    (at + i64::from(local.offset) * 1000).div_euclid(DAY_MS)
}

pub fn date_marker(local: LocalTime, days_ago: i64) -> String {
    let date = match days_ago {
        0 => "Hoy".to_string(),
        1 => "Ayer".to_string(),
        _ => format!("{} {}", local.day, MONTHS[local.month as usize - 1]),
    };
    format!("{date} · {}:{:02}", local.hour, local.minute)
}

pub fn ago(at: UnixMs, now: UnixMs) -> String {
    let minutes = (now - at).max(0) / MINUTE_MS;
    match minutes {
        0 => "ahora".into(),
        1..60 => format!("hace {minutes}m"),
        60..1440 => format!("hace {}h", minutes / 60),
        _ => format!("hace {}d", minutes / 1440),
    }
}

pub fn resets_in(at: UnixMs, now: UnixMs) -> String {
    let minutes = (at - now).max(0) / MINUTE_MS;
    let (days, hours, rest) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
    if days > 0 {
        format!("{days} d {hours} h")
    } else if hours > 0 {
        format!("{hours} h {rest:02} m")
    } else {
        format!("{rest} m")
    }
}

pub fn elapsed(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOON: i64 = 1_798_372_800_000;

    #[test]
    fn date_markers_follow_the_local_day() {
        let marker = |at: i64, offset: i32| {
            let local = LocalTime::at_offset(at, offset);
            let today = day(NOON, LocalTime::at_offset(NOON, offset));
            date_marker(local, today - day(at, local))
        };
        assert_eq!(marker(NOON - 78 * MINUTE_MS, 0), "Hoy · 10:42");
        assert_eq!(marker(NOON - DAY_MS, 0), "Ayer · 12:00");
        assert_eq!(marker(NOON - 27 * DAY_MS, 0), "30 nov · 12:00");
        assert_eq!(marker(NOON - 7 * 60 * MINUTE_MS, -6 * 3600), "Ayer · 23:00");
    }

    #[test]
    fn ages_and_resets_read_like_the_design() {
        assert_eq!(ago(NOON - 3 * MINUTE_MS, NOON), "hace 3m");
        assert_eq!(ago(NOON - 125 * MINUTE_MS, NOON), "hace 2h");
        assert_eq!(resets_in(NOON + 200 * MINUTE_MS, NOON), "3 h 20 m");
        assert_eq!(resets_in(NOON + 245 * MINUTE_MS, NOON), "4 h 05 m");
        assert_eq!(resets_in(NOON - MINUTE_MS, NOON), "0 m");
        assert_eq!(elapsed(64), "1:04");
    }
}
