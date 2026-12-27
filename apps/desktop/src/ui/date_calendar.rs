use std::collections::HashSet;
use std::rc::Rc;

use mh_i18n::Lang::{self, En, Es};
use mh_protocol::agents::TaskSchedule;
use rune::{Color, Cursor, El, col, el, icon, row, text};

use super::button::COLOR;
use super::{body_medium, icons, shadowed};
use crate::app::AppState;
use crate::theme::Tokens;

type NavCallback = Rc<dyn Fn(&mut AppState)>;
type DayCallback = Rc<dyn Fn(&mut AppState, u8)>;

/// Native Rune port of BoardUI's `DateCalendar` (`components/base/date-picker/date-calendar.tsx`
/// and `shared.tsx`): month panel, 16px round-capped month chevrons, 32px/36px day cells with
/// BoardUI `date_range_edge_background` selected pills, `date_range_background` clamped/range
/// tint, and a 4px accent dot under today.
pub struct DateCalendar {
    key: String,
    day_key_prefix: String,
    year: i32,
    month: u32,
    selected_days: HashSet<u8>,
    clamped_days: HashSet<u8>,
    unavailable_days: HashSet<u8>,
    today: Option<(i32, u32, u32)>,
    show_today: bool,
    full_width: bool,
    compact: bool,
    bare: bool,
    show_prev: bool,
    show_next: bool,
    on_prev: Option<NavCallback>,
    on_next: Option<NavCallback>,
    on_day: Option<DayCallback>,
}

impl DateCalendar {
    pub fn new(key: impl Into<String>, year: i32, month: u32) -> Self {
        let key = key.into();
        let day_key_prefix = format!("{key}-day");
        Self {
            key,
            day_key_prefix,
            year,
            month: month.clamp(1, 12),
            selected_days: HashSet::new(),
            clamped_days: HashSet::new(),
            unavailable_days: HashSet::new(),
            today: None,
            show_today: true,
            full_width: false,
            compact: false,
            bare: false,
            show_prev: true,
            show_next: true,
            on_prev: None,
            on_next: None,
            on_day: None,
        }
    }

    pub fn day_key_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.day_key_prefix = prefix.into();
        self
    }

    pub fn selected_days(mut self, days: HashSet<u8>) -> Self {
        self.selected_days = days;
        self
    }

    pub fn clamped_days(mut self, days: HashSet<u8>) -> Self {
        self.clamped_days = days;
        self
    }

    pub fn unavailable_days(mut self, days: HashSet<u8>) -> Self {
        self.unavailable_days = days;
        self
    }

    pub fn today(mut self, today: Option<(i32, u32, u32)>) -> Self {
        self.today = today;
        self
    }

    pub fn show_today(mut self, show: bool) -> Self {
        self.show_today = show;
        self
    }

    pub fn full_width(mut self, full: bool) -> Self {
        self.full_width = full;
        self
    }

    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    pub fn bare(mut self, bare: bool) -> Self {
        self.bare = bare;
        self
    }

    pub fn show_nav(mut self, prev: bool, next: bool) -> Self {
        self.show_prev = prev;
        self.show_next = next;
        self
    }

    pub fn on_prev(mut self, f: impl Fn(&mut AppState) + 'static) -> Self {
        self.on_prev = Some(Rc::new(f));
        self
    }

    pub fn on_next(mut self, f: impl Fn(&mut AppState) + 'static) -> Self {
        self.on_next = Some(Rc::new(f));
        self
    }

    pub fn on_day(mut self, f: impl Fn(&mut AppState, u8) + 'static) -> Self {
        self.on_day = Some(Rc::new(f));
        self
    }

    pub fn build(self, t: &Tokens) -> El {
        let b = t.board;
        let lang = t.lang;
        let full = self.full_width;
        let cell_size = if full && !self.compact { 36.0 } else { 32.0 };
        let col_gap = if full { 0.0 } else { 12.0 };
        let row_gap = if self.compact {
            4.0
        } else if full {
            8.0
        } else {
            12.0
        };
        let header_gap = if self.compact { 10.0 } else { 16.0 };
        let card_pad = if self.compact { 12.0 } else { 15.0 };

        let prev_label = match lang {
            En => "Previous month",
            Es => "Mes anterior",
        };
        let next_label = match lang {
            En => "Next month",
            Es => "Mes siguiente",
        };

        let prev_btn = if self.show_prev {
            let mut btn = el()
                .key(format!("{}-prev", self.key))
                .role("button")
                .label(prev_label)
                .size(24.0, 24.0)
                .center()
                .radius(6.0)
                .cursor(Cursor::Pointer)
                .hover_fill(b.background_secondary_hover)
                .hover_motion(COLOR, COLOR)
                .focusable(true)
                .focus_ring(2.0, 0.0, b.border_focus_ring)
                .child(
                    icon(&icons::CHEVRON_LEFT_16, 16.0)
                        .color(b.text_secondary)
                        .a11y_hidden(),
                );
            if let Some(cb) = self.on_prev {
                btn = btn.on_press(move |s: &mut AppState| cb(s));
            }
            btn
        } else {
            el().size(24.0, 24.0).a11y_hidden()
        };

        let next_btn = if self.show_next {
            let mut btn = el()
                .key(format!("{}-next", self.key))
                .role("button")
                .label(next_label)
                .size(24.0, 24.0)
                .center()
                .radius(6.0)
                .cursor(Cursor::Pointer)
                .hover_fill(b.background_secondary_hover)
                .hover_motion(COLOR, COLOR)
                .focusable(true)
                .focus_ring(2.0, 0.0, b.border_focus_ring)
                .child(
                    icon(&icons::CHEVRON_RIGHT_16, 16.0)
                        .color(b.text_secondary)
                        .a11y_hidden(),
                );
            if let Some(cb) = self.on_next {
                btn = btn.on_press(move |s: &mut AppState| cb(s));
            }
            btn
        } else {
            el().size(24.0, 24.0).a11y_hidden()
        };

        let title = format!("{} {}", month_name(lang, self.month), self.year);
        let header = row()
            .w_full()
            .center_y()
            .justify_between()
            .child(prev_btn)
            .child(
                el().grow(1.0)
                    .min_w(0.0)
                    .center()
                    .child(text(title).font(body_medium()).color(b.text_primary)),
            )
            .child(next_btn);

        let weekdays = weekday_headers(lang);
        let weekday_row = row()
            .w_full()
            .gap(col_gap)
            .children(weekdays.into_iter().map(|wd| {
                let cell = el()
                    .h(24.0)
                    .center()
                    .child(text(wd).font(body_medium()).color(b.text_secondary));
                if full {
                    cell.grow(1.0).min_w(0.0)
                } else {
                    cell.w(cell_size)
                }
            }));

        let days_total = TaskSchedule::days_in_month(self.year, self.month);
        let leading = leading_blanks(lang, self.year, self.month);
        let total_slots = leading + days_total;
        let weeks = total_slots.div_ceil(7);

        let mut grid_rows = col().w_full().gap(row_gap).child(weekday_row);
        for week in 0..weeks {
            let mut r = row()
                .key(format!("{}-week-{week}", self.key))
                .w_full()
                .gap(col_gap);
            for col_idx in 0..7 {
                let slot = week * 7 + col_idx;
                if slot < leading || slot >= total_slots {
                    let blank = el().h(cell_size).a11y_hidden();
                    r = r.child(if full {
                        blank.grow(1.0).min_w(0.0)
                    } else {
                        blank.w(cell_size)
                    });
                    continue;
                }
                let day = (slot - leading + 1) as u8;
                let selected = self.selected_days.contains(&day);
                let clamped = !selected && self.clamped_days.contains(&day);
                let unavailable = self.unavailable_days.contains(&day);
                let is_today = self.show_today
                    && self.today.is_some_and(|(ty, tm, td)| {
                        ty == self.year && tm == self.month && td == u32::from(day)
                    });

                let mut cell_box = el()
                    .key(format!("{}-{day}", self.day_key_prefix))
                    .role("checkbox")
                    .checked(selected)
                    .label(day.to_string())
                    .size(cell_size, cell_size)
                    .center()
                    .radius(8.0)
                    .focusable(!unavailable)
                    .focus_ring(2.0, 0.0, b.border_focus_ring)
                    .fill(if selected {
                        b.date_range_edge_background
                    } else if clamped {
                        b.date_range_background
                    } else {
                        Color::TRANSPARENT
                    });

                if !selected && !unavailable {
                    cell_box = cell_box
                        .hover_fill(b.background_secondary_hover)
                        .hover_motion(COLOR, COLOR);
                }
                if !unavailable {
                    cell_box = cell_box.cursor(Cursor::Pointer);
                    if let Some(cb) = self.on_day.clone() {
                        cell_box = cell_box.on_press(move |s: &mut AppState| cb(s, day));
                    }
                }

                let day_text = text(day.to_string())
                    .font(body_medium())
                    .color(if unavailable {
                        b.text_tertiary
                    } else {
                        b.text_primary
                    })
                    .a11y_hidden();
                cell_box = cell_box.child(day_text);
                if unavailable {
                    cell_box = cell_box.child(
                        el().pin(Some(7.0), Some(0.0), Some(7.0), Some(0.0))
                            .center_y()
                            .a11y_hidden()
                            .child(el().w_full().h(1.0).fill(b.text_tertiary)),
                    );
                }

                if is_today {
                    cell_box = cell_box.child(
                        el().pin(Some(0.0), None, Some(0.0), Some(3.0))
                            .center()
                            .a11y_hidden()
                            .child(el().size(4.0, 4.0).radius(2.0).fill(if selected {
                                b.text_primary
                            } else {
                                b.accent_500
                            })),
                    );
                }

                if full {
                    r = r.child(
                        el().grow(1.0)
                            .min_w(0.0)
                            .h(cell_size)
                            .center()
                            .child(cell_box),
                    );
                } else {
                    r = r.child(cell_box);
                }
            }
            grid_rows = grid_rows.child(r);
        }

        let inner = col()
            .w_full()
            .gap(header_gap)
            .child(header)
            .child(grid_rows);
        if self.bare {
            let host = el().key(self.key).child(inner);
            if full { host.w_full() } else { host.w(296.0) }
        } else {
            let card = shadowed(el(), &b.shadow_xs)
                .key(self.key)
                .radius(16.0)
                .padding(card_pad)
                .fill(b.background_primary_default)
                .child(inner);
            if full { card.w_full() } else { card.w(326.0) }
        }
    }
}

pub fn shift_month(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let total = year * 12 + (month.clamp(1, 12) as i32 - 1) + delta;
    let next_year = total.div_euclid(12);
    let next_month = (total.rem_euclid(12) + 1) as u32;
    (next_year, next_month)
}

fn leading_blanks(lang: Lang, year: i32, month: u32) -> u32 {
    // Anchor at noon UTC on the 1st of (year, month) to read its weekday (0=Mon..6=Sun).
    let y = i64::from(year) - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days_since_epoch = era * 146_097 + doe as i64 - 719_468;
    let mon_based = (days_since_epoch + 3).rem_euclid(7) as u32;
    match lang {
        // Sunday-first for English (matches BoardUI en-US CalendarGrid)
        En => (mon_based + 1) % 7,
        // Monday-first for Spanish
        Es => mon_based,
    }
}

fn weekday_headers(lang: Lang) -> [&'static str; 7] {
    match lang {
        En => ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"],
        Es => ["Lu", "Ma", "Mi", "Ju", "Vi", "Sá", "Do"],
    }
}

fn month_name(lang: Lang, month: u32) -> &'static str {
    const EN: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const ES: [&str; 12] = [
        "Enero",
        "Febrero",
        "Marzo",
        "Abril",
        "Mayo",
        "Junio",
        "Julio",
        "Agosto",
        "Septiembre",
        "Octubre",
        "Noviembre",
        "Diciembre",
    ];
    let idx = month.saturating_sub(1).min(11) as usize;
    match lang {
        En => EN[idx],
        Es => ES[idx],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_month_wraps_across_year_boundaries() {
        assert_eq!(shift_month(2026, 12, 1), (2027, 1));
        assert_eq!(shift_month(2026, 1, -1), (2025, 12));
        assert_eq!(shift_month(2026, 2, 1), (2026, 3));
    }

    #[test]
    fn leading_blanks_match_known_months() {
        // 2026-12-01 is Tuesday (Mon-based = 1, Sun-based = 2)
        assert_eq!(leading_blanks(En, 2026, 12), 2);
        assert_eq!(leading_blanks(Es, 2026, 12), 1);
        // 2026-02-01 is Sunday (Mon-based = 6, Sun-based = 0)
        assert_eq!(leading_blanks(En, 2026, 2), 0);
        assert_eq!(leading_blanks(Es, 2026, 2), 6);
    }
}
