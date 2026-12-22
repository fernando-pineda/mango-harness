#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    En,
    Es,
}

impl Lang {
    pub const ALL: [Self; 2] = [Self::En, Self::Es];

    pub fn from_code(code: &str) -> Self {
        let known = Self::ALL.into_iter().find(|lang| lang.code() == code);
        known.unwrap_or_default()
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Es => "es",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Es => "Español",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Text {
    en: &'static str,
    es: &'static str,
}

impl Text {
    pub const fn new(en: &'static str, es: &'static str) -> Self {
        Self { en, es }
    }

    pub const fn get(self, lang: Lang) -> &'static str {
        match lang {
            Lang::En => self.en,
            Lang::Es => self.es,
        }
    }
}

const MINUTE_MS: i64 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Units {
    Short,
    Long,
}

pub fn ago(lang: Lang, units: Units, at_ms: i64, now_ms: i64) -> String {
    let [minute, hour, day] = match units {
        Units::Short => ["m", "h", "d"],
        Units::Long => [" min", " h", " d"],
    };
    let minutes = (now_ms - at_ms).max(0) / MINUTE_MS;
    let amount = match minutes {
        0 => return Text::new("just now", "ahora").get(lang).into(),
        1..60 => format!("{minutes}{minute}"),
        60..1440 => format!("{}{hour}", minutes / 60),
        _ => format!("{}{day}", minutes / 1440),
    };
    match lang {
        Lang::En => format!("{amount} ago"),
        Lang::Es => format!("hace {amount}"),
    }
}

pub fn time_until(lang: Lang, at_ms: i64, now_ms: i64) -> String {
    let minutes = (at_ms - now_ms).max(0) / MINUTE_MS;
    let (days, hours, rest) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
    let gap = Text::new("", " ").get(lang);
    if days > 0 {
        format!("{days}{gap}d {hours}{gap}h")
    } else if hours > 0 {
        format!("{hours}{gap}h {rest:02}{gap}m")
    } else {
        format!("{rest}{gap}m")
    }
}

pub fn used(lang: Lang, percent: u8) -> String {
    match lang {
        Lang::En => format!("{percent}% used"),
        Lang::Es => format!("{percent}% usado"),
    }
}

pub fn window(lang: Lang, id: &str) -> String {
    match (id, lang) {
        ("month", _) => Text::new("Monthly window", "Ventana mensual")
            .get(lang)
            .into(),
        (length, Lang::En) => format!("{length} window"),
        (length, Lang::Es) => format!("Ventana {length}"),
    }
}

pub fn reset_note(lang: Lang, at_ms: i64, now_ms: i64) -> Option<String> {
    if at_ms - now_ms < MINUTE_MS {
        return None;
    }
    let left = time_until(lang, at_ms, now_ms);
    Some(match lang {
        Lang::En => format!("resets in {left}"),
        Lang::Es => format!("reinicia en {left}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR_MS: i64 = 60 * MINUTE_MS;

    #[test]
    fn an_unknown_code_is_english() {
        assert_eq!(Lang::ALL.map(Lang::code), ["en", "es"]);
        for lang in Lang::ALL {
            assert_eq!(Lang::from_code(lang.code()), lang);
        }
        for code in ["", "fr", "ES", "es-MX"] {
            assert_eq!(Lang::from_code(code), Lang::En, "{code}");
        }
    }

    #[test]
    fn ages_use_the_largest_whole_unit() {
        let short = |ms| Lang::ALL.map(|lang| ago(lang, Units::Short, 0, ms));
        assert_eq!(short(MINUTE_MS - 1), ["just now", "ahora"]);
        assert_eq!(short(3 * MINUTE_MS), ["3m ago", "hace 3m"]);
        assert_eq!(short(HOUR_MS), ["1h ago", "hace 1h"]);
        assert_eq!(short(47 * HOUR_MS), ["1d ago", "hace 1d"]);
        assert_eq!(short(-HOUR_MS), ["just now", "ahora"]);

        let long = |ms| Lang::ALL.map(|lang| ago(lang, Units::Long, 0, ms));
        assert_eq!(long(38 * MINUTE_MS), ["38 min ago", "hace 38 min"]);
        assert_eq!(long(2 * HOUR_MS), ["2 h ago", "hace 2 h"]);
        assert_eq!(long(72 * HOUR_MS), ["3 d ago", "hace 3 d"]);
    }

    #[test]
    fn time_left_shows_two_units() {
        let both = |ms| Lang::ALL.map(|lang| time_until(lang, ms, 0));
        assert_eq!(both(20 * MINUTE_MS), ["20m", "20 m"]);
        assert_eq!(both(245 * MINUTE_MS), ["4h 05m", "4 h 05 m"]);
        assert_eq!(both(29 * HOUR_MS), ["1d 5h", "1 d 5 h"]);
        assert_eq!(both(-HOUR_MS), ["0m", "0 m"]);
    }

    #[test]
    fn usage_reads_in_both_languages() {
        let both = |left| Lang::ALL.map(|lang| reset_note(lang, left, 0));
        assert_eq!(
            Lang::ALL.map(|lang| used(lang, 42)),
            ["42% used", "42% usado"]
        );
        let left = ["resets in 2h 00m", "reinicia en 2 h 00 m"];
        assert_eq!(both(2 * HOUR_MS), left.map(|note| Some(note.into())));
        let last_minute = ["resets in 1m", "reinicia en 1 m"];
        assert_eq!(both(MINUTE_MS), last_minute.map(|note| Some(note.into())));
        for passed in [MINUTE_MS - 1, 0, -HOUR_MS] {
            assert_eq!(both(passed), [None, None], "{passed}");
        }
    }

    #[test]
    fn the_monthly_window_has_a_name_and_the_others_a_length() {
        let both = |id| Lang::ALL.map(|lang| window(lang, id));
        assert_eq!(both("month"), ["Monthly window", "Ventana mensual"]);
        assert_eq!(both("5 h"), ["5 h window", "Ventana 5 h"]);
    }
}
