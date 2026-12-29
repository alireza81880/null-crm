//! Persian formatting helpers shared by UI components.

use chrono::{DateTime, Utc};
use null_crm_shared::jalali::{
    gregorian_to_jalali, to_persian_digits, JALALI_MONTHS, WEEKDAY_NAMES,
};

/// Convert ASCII digits to Persian digits (۰-۹).
pub fn fa(input: &str) -> String {
    to_persian_digits(input)
}

/// Format an integer with Persian thousands separators, e.g. `۲٬۵۰۰٬۰۰۰`.
pub fn fa_number(n: i64) -> String {
    let negative = n < 0;
    let digits: String = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('٬');
        }
        out.push(ch);
    }
    let persian = to_persian_digits(&out);
    if negative {
        format!("−{persian}")
    } else {
        persian
    }
}

/// Format a Toman amount, e.g. `۲٬۵۰۰٬۰۰۰ تومان`.
pub fn fa_toman(n: i64) -> String {
    format!("{} تومان", fa_number(n))
}

/// Format a [0,1] ratio as a percent, e.g. 0.6 → `۶۰٪`.
pub fn fa_percent(ratio: f64) -> String {
    let pct = (ratio * 100.0).round() as i64;
    format!("{}٪", to_persian_digits(&pct.to_string()))
}

/// Format a number with Persian digits and thousands separators (f64).
pub fn fa_number_f64(n: f64) -> String {
    if n.fract().abs() < f64::EPSILON {
        fa_number(n as i64)
    } else {
        to_persian_digits(&format!("{n:.1}"))
    }
}

/// Parse an RFC3339 timestamp into UTC.
pub fn parse_utc(input: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(input)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

/// Local Tehran `HH:MM` from an RFC3339 UTC timestamp.
pub fn time_hhmm(iso: &str) -> String {
    match parse_utc(iso) {
        Some(dt) => {
            let local = dt.with_timezone(&null_crm_server_tz());
            local.format("%H:%M").to_string()
        }
        None => "--:--".to_string(),
    }
}

/// chrono-tz is not a UI dependency; Asia/Tehran is UTC+03:30 since 2022 (no DST).
pub fn null_crm_server_tz() -> chrono::FixedOffset {
    chrono::FixedOffset::east_opt(3 * 3600 + 30 * 60).expect("valid offset")
}

/// Current instant in Tehran.
pub fn tehran_now() -> DateTime<chrono::FixedOffset> {
    Utc::now().with_timezone(&null_crm_server_tz())
}

/// Today's date in Tehran.
pub fn tehran_today() -> chrono::NaiveDate {
    tehran_now().date_naive()
}

/// Jalali date string of an RFC3339 timestamp: `۱۲ دی ۱۴۰۵`.
pub fn jalali_pretty(iso: &str) -> String {
    match parse_utc(iso) {
        Some(dt) => {
            let local = dt.with_timezone(&null_crm_server_tz());
            let (jy, jm, jd) = gregorian_to_jalali(local.date_naive());
            let month = JALALI_MONTHS
                .get(usize::from(jm.saturating_sub(1)))
                .copied()
                .unwrap_or("");
            format!(
                "{} {} {}",
                to_persian_digits(&jd.to_string()),
                month,
                to_persian_digits(&jy.to_string())
            )
        }
        None => String::new(),
    }
}

/// Relative Persian time ("هم‌اکنون", "۳ دقیقه پیش", "۲ ساعت پیش", "دیروز", or a Jalali date).
pub fn relative_time(iso: &str) -> String {
    let Some(dt) = parse_utc(iso) else {
        return String::new();
    };
    let now = Utc::now();
    let diff = now.signed_duration_since(dt);
    let secs = diff.num_seconds();
    if secs < 0 {
        return jalali_pretty(iso);
    }
    if secs < 45 {
        "هم‌اکنون".to_string()
    } else if secs < 3600 {
        format!("{} دقیقه پیش", fa(&(secs / 60).max(1).to_string()))
    } else if secs < 86400 {
        format!("{} ساعت پیش", fa(&(secs / 3600).to_string()))
    } else if secs < 172800 {
        "دیروز".to_string()
    } else {
        jalali_pretty(iso)
    }
}

/// Persian weekday + Jalali date for `NaiveDate` (e.g. `شنبه ۱۲ دی ۱۴۰۵`).
pub fn jalali_full_date(date: chrono::NaiveDate) -> String {
    let (jy, jm, jd) = gregorian_to_jalali(date);
    let month = JALALI_MONTHS
        .get(usize::from(jm.saturating_sub(1)))
        .copied()
        .unwrap_or("");
    let weekday = WEEKDAY_NAMES
        .get(usize::from(null_crm_shared::jalali::weekday_index(date)))
        .copied()
        .unwrap_or("");
    format!(
        "{weekday} {} {month} {}",
        to_persian_digits(&jd.to_string()),
        to_persian_digits(&jy.to_string())
    )
}

/// Short Jalali date from `NaiveDate`, e.g. `۱۲ دی`.
pub fn jalali_short(date: chrono::NaiveDate) -> String {
    let (_, jm, jd) = gregorian_to_jalali(date);
    let month = JALALI_MONTHS
        .get(usize::from(jm.saturating_sub(1)))
        .copied()
        .unwrap_or("");
    format!("{} {month}", to_persian_digits(&jd.to_string()))
}

pub fn initials(name: &str) -> String {
    let parts: Vec<&str> = name.split_whitespace().filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [] => "؟".to_string(),
        [one] => one.chars().take(1).collect(),
        [first, second, ..] => {
            let a = first.chars().next().unwrap_or(' ');
            let b = second.chars().next().unwrap_or(' ');
            format!("{a}{b}")
        }
    }
}

/// Percent-encode a query-string component (UTF-8 safe, no external crate).
pub fn urlencode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for byte in input.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// Truncate text to at most `max` characters (adding an ellipsis).
pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

// ---------------------------------------------------------------------------
// Domain labels
// ---------------------------------------------------------------------------

pub fn stage_label(stage: &str) -> &'static str {
    match stage {
        "new" => "جدید",
        "contacted" => "در تماس",
        "qualified" => "واجد شرایط",
        "won" => "موفق",
        "lost" => "ناموفق",
        _ => "نامشخص",
    }
}

pub fn source_label(source: &str) -> &'static str {
    match source {
        "voice_call" | "voice_agent" => "دستیار صوتی",
        "manual" => "ثبت دستی",
        "staff" => "پذیرش",
        "import" => "ورود داده",
        _ => "نامشخص",
    }
}

pub fn appointment_status_label(status: &str) -> &'static str {
    match status {
        "pending_identity" => "در انتظار تکمیل اطلاعات",
        "confirmed" => "تأییدشده",
        "completed" => "انجام‌شده",
        "cancelled" => "لغوشده",
        "no_show" => "عدم حضور",
        _ => "نامشخص",
    }
}

pub fn call_outcome_label(outcome: &str) -> &'static str {
    match outcome {
        "booked" => "نوبت ثبت شد",
        "lead_created" => "سرنخ جدید",
        "transferred" => "انتقال به اپراتور",
        "faq" => "پاسخ سؤال",
        "missed" => "بی‌پاسخ",
        "other" => "سایر",
        _ => "نامشخص",
    }
}

pub fn role_label(role: &str) -> &'static str {
    match role {
        "owner" => "مالک",
        "manager" => "مدیر",
        "staff" => "کارمند",
        "viewer" => "بازدیدکننده",
        _ => "نامشخص",
    }
}

pub fn event_label(event: &str) -> &'static str {
    match event {
        "call.created" => "تماس جدید",
        "lead.created" => "سرنخ جدید",
        "lead.stage_changed" => "تغییر مرحله سرنخ",
        "appointment.created" => "نوبت جدید",
        "appointment.confirmed" => "تأیید نوبت",
        "appointment.cancelled" => "لغو نوبت",
        _ => "رویداد",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(fa_number(0), "۰");
        assert_eq!(fa_number(2500000), "۲٬۵۰۰٬۰۰۰");
        assert_eq!(fa_number(-1500), "−۱٬۵۰۰");
        assert_eq!(fa_percent(0.6), "۶۰٪");
        assert_eq!(fa_toman(1200000), "۱٬۲۰۰٬۰۰۰ تومان");
    }

    #[test]
    fn time_and_dates() {
        // 2027-01-02T06:30:00Z = 10:00 Tehran = 12 Dey 1405
        assert_eq!(time_hhmm("2027-01-02T06:30:00Z"), "10:00");
        assert_eq!(jalali_pretty("2027-01-02T06:30:00Z"), "۱۲ دی ۱۴۰۵");
        assert_eq!(
            jalali_full_date(chrono::NaiveDate::from_ymd_opt(2027, 1, 2).unwrap()),
            "شنبه ۱۲ دی ۱۴۰۵"
        );
        assert_eq!(initials("دکتر سارا رضایی"), "دس");
        assert_eq!(truncate("سلام دنیا", 5), "سلام…");
    }

    #[test]
    fn relative() {
        let now = Utc::now();
        assert_eq!(relative_time(&now.to_rfc3339()), "هم‌اکنون");
        assert_eq!(
            relative_time(&(now - chrono::Duration::minutes(5)).to_rfc3339()),
            "۵ دقیقه پیش"
        );
    }
}
