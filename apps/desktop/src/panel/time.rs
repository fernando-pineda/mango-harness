use mh_protocol::UnixMs;
use mh_protocol::agents::Agent;
use rune::Cx;

use crate::app::AppState;

const SECOND_MS: i64 = 1000;

pub type Units = [&'static str; 3];
pub const LONG: Units = [" min", " h", " d"];
pub const SHORT: Units = ["m", "h", "d"];

pub fn ticking_now<'a>(
    s: &AppState,
    cx: &Cx<AppState>,
    agents: impl IntoIterator<Item = &'a Agent>,
) -> UnixMs {
    if s.frozen_now.is_none() && agents.into_iter().any(|a| a.finished_at.is_none()) {
        cx.wake_at_unix((cx.unix_ms().div_euclid(SECOND_MS) + 1) * SECOND_MS);
    }
    s.now_ms(cx)
}

pub fn elapsed(agent: &Agent, now: UnixMs) -> String {
    let secs = (agent.finished_at.unwrap_or(now) - agent.started_at).max(0) / SECOND_MS;
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m {:02}s", secs / 60, secs % 60),
        _ => format!("{}h {:02}m", secs / 3600, secs % 3600 / 60),
    }
}

pub fn ago(at: UnixMs, now: UnixMs, [minute, hour, day]: Units) -> String {
    let minutes = (now - at).max(0) / 60_000;
    match minutes {
        0 => "ahora".into(),
        1..60 => format!("hace {minutes}{minute}"),
        60..1440 => format!("hace {}{hour}", minutes / 60),
        _ => format!("hace {}{day}", minutes / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str) -> Agent {
        mh_fixtures::demo()
            .agents
            .agents
            .into_iter()
            .find(|a| a.id == id)
            .unwrap()
    }

    #[test]
    fn elapsed_follows_the_clock_until_the_agent_finishes() {
        let now = mh_fixtures::NOW_MS;
        assert_eq!(elapsed(&agent("milo"), now), "3m 18s");
        assert_eq!(elapsed(&agent("sora"), now), "2m 04s");
        assert_eq!(elapsed(&agent("milo"), now + 3_600_000), "1h 03m");
        assert_eq!(elapsed(&agent("tito"), now), "41s");
        assert_eq!(elapsed(&agent("tito"), now + 3_600_000), "41s");
    }

    #[test]
    fn ago_picks_the_largest_whole_unit() {
        let now = mh_fixtures::NOW_MS;
        let minutes = |m: i64| now - m * 60_000;
        assert_eq!(ago(now, now, LONG), "ahora");
        assert_eq!(ago(minutes(1), now, SHORT), "hace 1m");
        assert_eq!(ago(minutes(38), now, LONG), "hace 38 min");
        assert_eq!(ago(minutes(120), now, LONG), "hace 2 h");
        assert_eq!(ago(minutes(4320), now, LONG), "hace 3 d");
    }
}
