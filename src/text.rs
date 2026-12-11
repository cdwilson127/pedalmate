//! How the app writes lengths of time, dates and signed numbers, so every
//! screen says them the same way.
//!
//! - A planned length, a ride's time or a sum of time is written in words:
//!   "45 s", "5 min", "4 min 30 s", "1 h", "1 h 30 min" (`duration`,
//!   `total`).
//! - The live clock, countdowns, a moment in a ride and times to race
//!   (segments, ghosts) are clock style: "38:12", "1:02:31"
//!   (`workout::fmt_clock`).
//! - A date is short, "Wed 9 Dec", or long, "Wednesday 9 December 2026",
//!   the year on a short date only when it isn't this year. The day is
//!   never zero-padded.
//! - A negative number has a real minus sign (−), the width of a digit.

use chrono::{Datelike, NaiveDate, NaiveDateTime};

/// A planned length, to the second: "45 s", "5 min", "4 min 30 s", "1 h",
/// "1 h 30 min". From an hour up, to the nearest minute.
pub fn duration(secs: f32) -> String {
    let s = secs.max(0.0).round() as u32;
    if s < 60 {
        format!("{s} s")
    } else if s < 3600 {
        match s % 60 {
            0 => format!("{} min", s / 60),
            r => format!("{} min {r} s", s / 60),
        }
    } else {
        hours_minutes((s + 30) / 60)
    }
}

/// A sum of time, to the nearest minute: "45 s", "56 min", "1 h",
/// "2 h 35 min", "12 h 53 min".
pub fn total(secs: f32) -> String {
    let s = secs.max(0.0).round() as u32;
    if s < 60 {
        format!("{s} s")
    } else {
        hours_minutes((s + 30) / 60)
    }
}

fn hours_minutes(m: u32) -> String {
    match (m / 60, m % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Today, on this computer's clock.
pub fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

/// "Wed 9 Dec", or "Wed 9 Dec 2025" when it isn't this year.
pub fn short_date(date: NaiveDate) -> String {
    short_date_from(date, today())
}

/// `short_date` with this year taken from `today`.
pub fn short_date_from(date: NaiveDate, today: NaiveDate) -> String {
    if date.year() == today.year() {
        date.format("%a %-d %b").to_string()
    } else {
        date.format("%a %-d %b %Y").to_string()
    }
}

/// "Wednesday 9 December 2026".
pub fn long_date(date: NaiveDate) -> String {
    date.format("%A %-d %B %Y").to_string()
}

/// "Wed 9 Dec, 18:35" (the year only when it isn't this year).
pub fn short_date_time(t: NaiveDateTime) -> String {
    format!("{}, {}", short_date(t.date()), t.format("%H:%M"))
}

/// "Wednesday 9 December 2026, 18:35".
pub fn long_date_time(t: NaiveDateTime) -> String {
    format!("{}, {}", long_date(t.date()), t.format("%H:%M"))
}

/// "9 Dec": a day on a chart's axis, where the weekday would crowd it.
pub fn day_month(date: NaiveDate) -> String {
    date.format("%-d %b").to_string()
}

/// `v` to `decimals` places with a real minus sign: "−8", "45", "0".
pub fn number(v: f32, decimals: usize) -> String {
    minus(format!("{:.*}", decimals, tidy(v, decimals)))
}

/// `v` to `decimals` places, signed either way: "+3", "−8", "0".
pub fn signed(v: f32, decimals: usize) -> String {
    let v = tidy(v, decimals);
    if v == 0.0 {
        format!("{:.*}", decimals, 0.0)
    } else {
        minus(format!("{:+.*}", decimals, v))
    }
}

/// `v`, with anything that rounds to zero made exactly zero (no "-0").
fn tidy(v: f32, decimals: usize) -> f32 {
    let scale = 10f32.powi(decimals as i32);
    if (v * scale).round() == 0.0 {
        0.0
    } else {
        v
    }
}

fn minus(s: String) -> String {
    s.replacen('-', "\u{2212}", 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_in_words() {
        assert_eq!(duration(30.0), "30 s");
        assert_eq!(duration(60.0), "1 min");
        assert_eq!(duration(270.0), "4 min 30 s");
        assert_eq!(duration(2700.0), "45 min");
        assert_eq!(duration(3600.0), "1 h");
        assert_eq!(duration(5400.0), "1 h 30 min");
        assert_eq!(duration(3900.0), "1 h 5 min");
        assert_eq!(duration(-5.0), "0 s");
    }

    #[test]
    fn totals_to_the_minute() {
        assert_eq!(total(45.0), "45 s");
        assert_eq!(total(3372.0), "56 min");
        assert_eq!(total(3599.0), "1 h");
        assert_eq!(total(9300.0), "2 h 35 min");
        assert_eq!(total(46_380.0), "12 h 53 min");
    }

    #[test]
    fn dates_short_and_long() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        let today = d(2026, 12, 11);
        assert_eq!(short_date_from(d(2026, 12, 9), today), "Wed 9 Dec");
        assert_eq!(short_date_from(d(2025, 10, 22), today), "Wed 22 Oct 2025");
        assert_eq!(long_date(d(2026, 12, 9)), "Wednesday 9 December 2026");
        assert_eq!(day_month(d(2026, 9, 7)), "7 Sep");
        let t = d(2026, 12, 9).and_hms_opt(18, 35, 0).unwrap();
        assert_eq!(long_date_time(t), "Wednesday 9 December 2026, 18:35");
    }

    #[test]
    fn minus_signs() {
        assert_eq!(signed(-8.2, 0), "\u{2212}8");
        assert_eq!(signed(3.0, 0), "+3");
        assert_eq!(signed(-0.3, 0), "0");
        assert_eq!(signed(-2.46, 1), "\u{2212}2.5");
        assert_eq!(number(-14.2, 0), "\u{2212}14");
        assert_eq!(number(-0.04, 1), "0.0");
        assert_eq!(number(45.0, 0), "45");
    }
}
