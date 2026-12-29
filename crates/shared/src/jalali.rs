//! Jalali (Solar Hijri) <-> Gregorian conversion backed by ICU4X.
//!
//! Calendar conventions in Null CRM:
//! - Storage / API timestamps are UTC (RFC 3339).
//! - `jalali_date` is `YYYY-MM-DD` (e.g. `1405-10-12`) and is only a convenience input/output.
//! - Business week starts on Saturday: weekday index 0 = شنبه … 6 = جمعه.

use chrono::{Datelike, NaiveDate, Weekday};
use icu_calendar::cal::{Gregorian, Persian};
use icu_calendar::{Date, Iso};

pub const JALALI_MONTHS: [&str; 12] = [
    "فروردین",
    "اردیبهشت",
    "خرداد",
    "تیر",
    "مرداد",
    "شهریور",
    "مهر",
    "آبان",
    "آذر",
    "دی",
    "بهمن",
    "اسفند",
];

pub const WEEKDAY_NAMES: [&str; 7] = [
    "شنبه",
    "یکشنبه",
    "دوشنبه",
    "سه‌شنبه",
    "چهارشنبه",
    "پنجشنبه",
    "جمعه",
];

/// Convert a Jalali date (year, month 1..=12, day 1..=31) to a Gregorian `NaiveDate`.
pub fn jalali_to_gregorian(jy: i32, jm: u8, jd: u8) -> Option<NaiveDate> {
    if !(1..=12).contains(&jm) || !(1..=31).contains(&jd) {
        return None;
    }
    let date: Date<Persian> = Date::try_new_persian(jy, jm, jd).ok()?;
    let iso: Date<Iso> = date.to_calendar(Iso);
    let greg: Date<Gregorian> = iso.to_calendar(Gregorian);
    NaiveDate::from_ymd_opt(
        greg.year().extended_year(),
        u32::from(greg.month().number()),
        u32::from(greg.day_of_month().0),
    )
}

/// Convert a Gregorian date to Jalali `(year, month, day)`.
pub fn gregorian_to_jalali(date: NaiveDate) -> (i32, u8, u8) {
    let greg: Date<Gregorian> =
        Date::try_new_gregorian(date.year(), date.month() as u8, date.day() as u8)
            .expect("valid gregorian date");
    let iso: Date<Iso> = greg.to_calendar(Iso);
    let persian: Date<Persian> = iso.to_calendar(Persian);
    (
        persian.year().extended_year(),
        persian.month().number(),
        persian.day_of_month().0,
    )
}

/// Parse `YYYY-MM-DD` as a Jalali date and convert to Gregorian.
pub fn parse_jalali(s: &str) -> Option<NaiveDate> {
    let mut parts = s.split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: u8 = parts.next()?.parse().ok()?;
    let d: u8 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    jalali_to_gregorian(y, m, d)
}

/// Format as canonical `YYYY-MM-DD` Jalali (Latin digits).
pub fn format_jalali_iso(date: NaiveDate) -> String {
    let (y, m, d) = gregorian_to_jalali(date);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Format as human Jalali with Persian digits, e.g. `۱۲ دی ۱۴۰۵`.
pub fn format_jalali_persian(date: NaiveDate) -> String {
    let (y, m, d) = gregorian_to_jalali(date);
    let month = JALALI_MONTHS
        .get(usize::from(m.saturating_sub(1)))
        .copied()
        .unwrap_or("");
    format!(
        "{} {} {}",
        to_persian_digits(&d.to_string()),
        month,
        to_persian_digits(&y.to_string())
    )
}

/// Weekday index with Saturday = 0 … Friday = 6 (matches `business_hours.weekday`).
pub fn weekday_index(date: NaiveDate) -> u8 {
    match date.weekday() {
        Weekday::Sat => 0,
        Weekday::Sun => 1,
        Weekday::Mon => 2,
        Weekday::Tue => 3,
        Weekday::Wed => 4,
        Weekday::Thu => 5,
        Weekday::Fri => 6,
    }
}

pub fn weekday_name(index: u8) -> &'static str {
    WEEKDAY_NAMES.get(usize::from(index)).copied().unwrap_or("")
}

/// Convert ASCII digits in a string to Persian digits (۰-۹).
pub fn to_persian_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '0'..='9' => char::from_u32('۰' as u32 + (c as u32 - '0' as u32)).unwrap_or(c),
            other => other,
        })
        .collect()
}

/// Convert Persian/Arabic digits to ASCII digits.
pub fn to_ascii_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '۰'..='۹' => char::from_u32('0' as u32 + (c as u32 - '۰' as u32)).unwrap_or(c),
            '٠'..='٩' => char::from_u32('0' as u32 + (c as u32 - '٠' as u32)).unwrap_or(c),
            other => other,
        })
        .collect()
}

/// Number of days in a Jalali month (31 for months 1-6, 30 for 7-11, 29/30 for 12).
pub fn jalali_month_length(jy: i32, jm: u8) -> u8 {
    if jm <= 6 {
        31
    } else if jm <= 11 {
        30
    } else {
        // Detect leap year by checking whether Esfand 30 is a valid day.
        if jalali_to_gregorian(jy, 12, 30).is_some() {
            30
        } else {
            29
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_known_dates() {
        assert_eq!(
            jalali_to_gregorian(1405, 10, 12),
            NaiveDate::from_ymd_opt(2027, 1, 2)
        );
        assert_eq!(
            jalali_to_gregorian(1404, 1, 1),
            NaiveDate::from_ymd_opt(2025, 3, 21)
        );
        assert_eq!(
            jalali_to_gregorian(1403, 12, 30),
            NaiveDate::from_ymd_opt(2025, 3, 20)
        );
        assert_eq!(
            jalali_to_gregorian(1402, 12, 29),
            NaiveDate::from_ymd_opt(2024, 3, 19)
        );
        // 1403 is a leap year (Esfand had 30 days)
        assert!(jalali_to_gregorian(1403, 12, 30).is_some());
        assert!(jalali_to_gregorian(1404, 12, 30).is_none());
    }

    #[test]
    fn round_trips() {
        for day in 0..800 {
            let d = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap() + chrono::Duration::days(day);
            let (jy, jm, jd) = gregorian_to_jalali(d);
            assert_eq!(jalali_to_gregorian(jy, jm, jd), Some(d), "roundtrip {d}");
        }
    }

    #[test]
    fn formats_persian() {
        let d = NaiveDate::from_ymd_opt(2027, 1, 2).unwrap(); // 12 Dey 1405
        assert_eq!(format_jalali_iso(d), "1405-10-12");
        assert_eq!(format_jalali_persian(d), "۱۲ دی ۱۴۰۵");
        assert_eq!(weekday_index(d), 0); // 2027-01-02 is a Saturday (شنبه)
    }

    #[test]
    fn weekdays() {
        // 2026-12-26 is Saturday
        let sat = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        assert_eq!(weekday_index(sat), 0);
        assert_eq!(weekday_index(sat + chrono::Duration::days(6)), 6); // Friday
    }

    #[test]
    fn digits() {
        assert_eq!(to_persian_digits("1405-10-12"), "۱۴۰۵-۱۰-۱۲");
        assert_eq!(to_ascii_digits("۱۴۰۵-۱۰-۱۲"), "1405-10-12");
    }
}
