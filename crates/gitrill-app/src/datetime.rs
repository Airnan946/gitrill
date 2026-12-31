//! Presentation only. Git commits carry a wall time and UTC offset, while
//! refs, blame and update checks provide only Unix seconds.
use cpui::{Date, Ui, t};
use gitrill_model::Commit;
use gitrill_state::{
    Preferences,
    preferences::DateFormat::{self, *},
};
use std::fmt::Write;

const FORMATS: [(DateFormat, &str); 11] = [
    (YmdSlash, "yyyy/MM/dd"),
    (YmdDot, "yyyy.MM.dd"),
    (YmdDash, "yyyy-MM-dd"),
    (MdySlash, "MM/dd/yyyy"),
    (MdyDot, "MM.dd.yyyy"),
    (MdyDash, "MM-dd-yyyy"),
    (DmySlash, "dd/MM/yyyy"),
    (DmyDot, "dd.MM.yyyy"),
    (DmyDash, "dd-MM-yyyy"),
    (MonthDayYear, "MMM d yyyy"),
    (DayMonthYear, "d MMM yyyy"),
];

#[derive(Clone, Copy)]
pub(crate) struct Dates {
    format: DateFormat,
    clock_24h: bool,
}

impl Dates {
    pub fn new(prefs: &Preferences) -> Self {
        Self {
            format: prefs.date_format,
            clock_24h: prefs.clock_24h,
        }
    }

    pub fn date(self, date: Date) -> String {
        let (y, m, d) = (date.year(), date.month(), date.day());
        match self.format {
            YmdSlash => format!("{y:04}/{m:02}/{d:02}"),
            YmdDot => format!("{y:04}.{m:02}.{d:02}"),
            YmdDash => format!("{y:04}-{m:02}-{d:02}"),
            MdySlash => format!("{m:02}/{d:02}/{y:04}"),
            MdyDot => format!("{m:02}.{d:02}.{y:04}"),
            MdyDash => format!("{m:02}-{d:02}-{y:04}"),
            DmySlash => format!("{d:02}/{m:02}/{y:04}"),
            DmyDot => format!("{d:02}.{m:02}.{y:04}"),
            DmyDash => format!("{d:02}-{m:02}-{y:04}"),
            MonthDayYear | DayMonthYear => {
                let names = t!("date-months").to_string();
                let month = names.split_whitespace().nth(m as usize - 1).unwrap_or("");
                if self.format == MonthDayYear {
                    format!("{month} {d} {y:04}")
                } else {
                    format!("{d} {month} {y:04}")
                }
            }
        }
    }

    pub fn options(self, today: Date) -> [(DateFormat, String); 11] {
        FORMATS.map(|(format, pattern)| {
            let sample = Self { format, ..self }.date(today);
            (format, format!("{sample}     {pattern}"))
        })
    }

    // Only convert the selected date syntax. Leave relative Git expressions,
    // explicit ISO timestamps and time zone suffixes intact.
    pub fn git_filter(self, input: &str) -> Option<String> {
        let value = input.trim();
        let (date, suffix) = match self.format {
            MonthDayYear | DayMonthYear => {
                let (first, rest) = value.split_once(' ')?;
                let (second, rest) = rest.split_once(' ')?;
                let (year, suffix) = split_suffix(rest);
                let (name, day) = if self.format == MonthDayYear {
                    (first, second)
                } else {
                    (second, first)
                };
                let month = t!("date-months")
                    .to_string()
                    .split_whitespace()
                    .position(|m| m.eq_ignore_ascii_case(name))?
                    + 1;
                if year.len() != 4 {
                    return None;
                }
                (
                    Date::new(year.parse().ok()?, month as u8, day.parse().ok()?)?,
                    suffix,
                )
            }
            _ => {
                let (date, suffix) = split_suffix(value);
                let separator = match self.format {
                    YmdSlash | MdySlash | DmySlash => '/',
                    YmdDot | MdyDot | DmyDot => '.',
                    _ => '-',
                };
                let (a, rest) = date.split_once(separator)?;
                let (b, c) = rest.split_once(separator)?;
                let (y, m, d) = match self.format {
                    MdySlash | MdyDot | MdyDash => (c, a, b),
                    DmySlash | DmyDot | DmyDash => (c, b, a),
                    _ => (a, b, c),
                };
                if y.len() != 4 {
                    return None;
                }
                (
                    Date::new(y.parse().ok()?, m.parse().ok()?, d.parse().ok()?)?,
                    suffix,
                )
            }
        };
        Some(format!("{date}{suffix}"))
    }

    pub fn filter_draft(
        self,
        filter: &crate::workspace::FilterRef,
    ) -> crate::workspace::HistoryFilter {
        let mut draft = crate::workspace::HistoryFilter::from_ref(filter);
        for value in [&mut draft.since, &mut draft.until] {
            let (day, suffix) = split_suffix(value);
            if let Some(day) = iso_date(day) {
                *value = format!("{}{suffix}", self.date(day));
            }
        }
        draft
    }

    fn stamp(self, day: Date, h: u8, m: u8, s: u8, full: bool) -> String {
        let mut out = self.date(day);
        let hour = if self.clock_24h { h } else { (h + 11) % 12 + 1 };
        let _ = write!(out, " {hour:02}:{m:02}");
        if full {
            let _ = write!(out, ":{s:02}");
        }
        if !self.clock_24h {
            out.push_str(if h < 12 { " AM" } else { " PM" });
        }
        out
    }

    pub fn commit(self, commit: &Commit, full: bool) -> String {
        let raw = &commit.commit_date;
        if raw.is_empty() {
            return self.local(commit.committer_time, full);
        }
        let Some((day, clock)) = raw.split_once(' ') else {
            return raw.clone();
        };
        let (clock, zone) = clock.split_once(' ').unwrap_or((clock, ""));
        let mut time = clock.split(':').map(str::parse::<u8>);
        let (Some(date), Some(Ok(h)), Some(Ok(m)), Some(Ok(s))) =
            (iso_date(day), time.next(), time.next(), time.next())
        else {
            return raw.clone();
        };
        if h > 23 || m > 59 || s > 60 {
            return raw.clone();
        }
        let mut out = self.stamp(date, h, m, s, full);
        if full && !zone.is_empty() {
            out.push(' ');
            out.push_str(zone);
        }
        out
    }

    pub fn local(self, seconds: i64, full: bool) -> String {
        if seconds == 0 {
            return String::new();
        }
        let Some(tm) = local_time(seconds) else {
            return String::new();
        };
        let Some(day) = Date::new(
            tm.tm_year.saturating_add(1900),
            (tm.tm_mon + 1) as u8,
            tm.tm_mday as u8,
        ) else {
            return String::new();
        };
        self.stamp(
            day,
            tm.tm_hour as u8,
            tm.tm_min as u8,
            tm.tm_sec as u8,
            full,
        )
    }

    pub fn width(self) -> f32 {
        let date = if matches!(self.format, MonthDayYear | DayMonthYear) {
            130.
        } else {
            116.
        };
        date + if self.clock_24h { 0. } else { 26. }
    }

    pub fn commit_cell(self, ui: &mut Ui<'_>, commit: &Commit) {
        ui.text(self.commit(commit, false))
            .muted()
            .text_sm()
            .tabular_nums(true)
            .truncate()
            .w(self.width())
            .tooltip(self.commit(commit, true));
    }

    pub fn tooltip(self, ui: &mut Ui<'_>, response: &cpui::Response, label: &str, seconds: i64) {
        if response.hovered() || response.focused() {
            let time = self.local(seconds, true);
            if !time.is_empty() {
                ui.tooltip(response, format_args!("{label}\n{time}"));
            }
        }
    }
}

fn split_suffix(value: &str) -> (&str, &str) {
    value.split_at(value.find(' ').unwrap_or(value.len()))
}

fn iso_date(value: &str) -> Option<Date> {
    let (y, md) = value.split_once('-')?;
    let (m, d) = md.split_once('-')?;
    if y.len() != 4 {
        return None;
    }
    Date::new(y.parse().ok()?, m.parse().ok()?, d.parse().ok()?)
}

#[allow(unsafe_code)]
fn local_time(seconds: i64) -> Option<libc::tm> {
    let timestamp = libc::time_t::try_from(i128::from(seconds)).ok()?;
    let mut value = std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: Both reentrant APIs write into our own tm and report failure
    // before the output is read. Neither pointer escapes this call.
    unsafe {
        #[cfg(unix)]
        let success = !libc::localtime_r(&timestamp, value.as_mut_ptr()).is_null();
        #[cfg(windows)]
        let success = libc::localtime_s(value.as_mut_ptr(), &timestamp) == 0;
        success.then(|| value.assume_init())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_patterns_render_and_round_trip_filter_dates() {
        crate::translations::install_for_tests();
        let date = Date::new(2024, 2, 29).unwrap();
        let samples = [
            "2024/02/29",
            "2024.02.29",
            "2024-02-29",
            "02/29/2024",
            "02.29.2024",
            "02-29-2024",
            "29/02/2024",
            "29.02.2024",
            "29-02-2024",
            "Feb 29 2024",
            "29 Feb 2024",
        ];
        for ((format, _), expected) in FORMATS.into_iter().zip(samples) {
            let dates = Dates {
                format,
                clock_24h: true,
            };
            assert_eq!(dates.date(date), expected);
            assert_eq!(dates.git_filter(expected).as_deref(), Some("2024-02-29"));
            let filter = crate::workspace::FilterRef {
                since: Some("2024-02-29 10:30 +0800".into()),
                until: Some("yesterday".into()),
                ..Default::default()
            };
            let draft = dates.filter_draft(&filter);
            assert_eq!(draft.since, format!("{expected} 10:30 +0800"));
            assert_eq!(dates.git_filter(&draft.since), filter.since);
            assert_eq!(draft.until, "yesterday");
            assert_eq!(dates.git_filter("2 weeks ago"), None);
        }
    }

    #[test]
    fn filter_respects_ambiguous_day_and_month_and_leaves_git_expressions_alone() {
        let dates = Dates {
            format: DmySlash,
            clock_24h: false,
        };
        assert_eq!(
            dates.git_filter("04/03/2026").as_deref(),
            Some("2026-03-04")
        );
        assert_eq!(dates.git_filter("31/02/2026"), None);
        assert_eq!(dates.git_filter("2026-04-03T06:00:00Z"), None);
        let us = Dates {
            format: MdySlash,
            ..dates
        };
        assert_eq!(us.git_filter("04/03/2026").as_deref(), Some("2026-04-03"));
    }

    #[test]
    fn clock_keeps_git_wall_time_and_offset_at_midnight_and_noon() {
        let dates = Dates {
            format: YmdSlash,
            clock_24h: false,
        };
        for (time, expected) in [
            ("00:00", "12:00 AM"),
            ("11:59", "11:59 AM"),
            ("12:00", "12:00 PM"),
            ("23:17", "11:17 PM"),
        ] {
            let commit = Commit {
                commit_date: format!("2024-02-29 {time}:05 -0330"),
                ..Default::default()
            };
            assert_eq!(
                dates.commit(&commit, false),
                format!("2024/02/29 {expected}")
            );
            let full = Dates {
                clock_24h: true,
                ..dates
            }
            .commit(&commit, true);
            assert_eq!(full, format!("2024/02/29 {time}:05 -0330"));
        }
        assert_eq!(dates.commit(&Commit::default(), false), "");
        let fallback = Commit {
            committer_time: 1_700_000_000,
            ..Default::default()
        };
        assert!(!dates.commit(&fallback, true).is_empty());
        assert_eq!(
            dates.commit(&fallback, true),
            dates.local(fallback.committer_time, true)
        );
    }
}
