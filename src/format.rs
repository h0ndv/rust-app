use chrono::{DateTime, FixedOffset, Locale, NaiveDate};

use contracts::GradeTotalDto;

use crate::i18n::{Language, t};

const WEEK: &str = "%A";

fn chrono_locale(locale: Language) -> Locale {
    match locale {
        Language::En => Locale::en_US,
        Language::Es => Locale::es_CL,
    }
}

/// English keeps the month first and Spanish the day first. Both use the
/// 24-hour clock, like the schedule and the sources.
fn date_pattern(locale: Language) -> &'static str {
    match locale {
        Language::En => "%b %d, %H:%M",
        Language::Es => "%d-%b, %H:%M",
    }
}

/// Formats an epoch second at a fixed offset east of UTC (Chile is `-180` in
/// summer). Missing or unrepresentable values fall back to the catalog copy.
pub fn format_date(epoch: Option<i64>, locale: Language, offset_minutes: i32) -> String {
    let Some(epoch) = epoch else {
        return t("common.noDate");
    };
    let Some(offset) = offset_minutes
        .checked_mul(60)
        .and_then(FixedOffset::east_opt)
    else {
        return t("common.noDate");
    };
    let Some(utc) = DateTime::from_timestamp(epoch, 0) else {
        return t("common.noDate");
    };

    utc.with_timezone(&offset)
        .format_localized(date_pattern(locale), chrono_locale(locale))
        .to_string()
}

#[cfg(target_arch = "wasm32")]
pub fn format_date_local(epoch: Option<i64>, locale: Language) -> String {
    // The offset belongs to the instant being formatted, not to today.
    let offset = epoch.map_or(0, |epoch| {
        let date = js_sys::Date::new(&js_sys::wasm_bindgen::JsValue::from_f64(
            epoch as f64 * 1000.0,
        ));
        -(date.get_timezone_offset() as i32)
    });
    format_date(epoch, locale, offset)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn format_date_local(epoch: Option<i64>, locale: Language) -> String {
    format_date(epoch, locale, 0)
}

/// An RFC 3339 timestamp as a local date. Text that does not parse is shown as
/// it came, so a stored value never disappears.
pub fn format_stamp(stamp: &str, locale: Language) -> String {
    let epoch = DateTime::parse_from_rfc3339(stamp)
        .map(|date| date.timestamp())
        .ok();

    match epoch {
        Some(epoch) => format_date_local(Some(epoch), locale),
        None => stamp.to_string(),
    }
}

pub fn format_grade(value: Option<f64>, locale: Language) -> String {
    let Some(value) = value else {
        return t("common.notPublished");
    };

    separate_decimals(format!("{:.1}", round_one_decimal(value)), locale)
}

/// Banner and Moodle stay apart: each total is shown as sent, never combined.
/// A Moodle total without its maximum is a sum of points, not a grade.
pub fn format_total(total: &GradeTotalDto, locale: Language) -> String {
    match (total.total, total.max_total) {
        (Some(value), Some(max)) => format!(
            "{} / {}",
            format_grade(Some(value), locale),
            format_grade(Some(max), locale)
        ),
        (Some(value), None) if total.source == "moodle" => {
            t("grades.points").replace("%{points}", &format_number(value, locale))
        }
        (value, _) => format_grade(value, locale),
    }
}

/// Banner's scores and weights: up to two decimals, trailing zeros dropped
/// (`1,24`, `20`, `87,5`).
pub fn format_number(value: f64, locale: Language) -> String {
    let fixed = format!("{value:.2}");
    let trimmed = fixed.trim_end_matches('0').trim_end_matches('.');
    let trimmed = if trimmed == "-0" { "0" } else { trimmed };
    separate_decimals(trimmed.to_string(), locale)
}

pub fn format_size(bytes: Option<i64>, locale: Language) -> String {
    let Some(bytes) = bytes.filter(|bytes| *bytes != 0) else {
        return String::new();
    };

    let (value, unit) = if bytes < 1024 {
        (bytes as f64, "B")
    } else if bytes < 1024 * 1024 {
        (bytes as f64 / 1024.0, "KB")
    } else {
        (bytes as f64 / (1024.0 * 1024.0), "MB")
    };

    format!(
        "{} {unit}",
        separate_decimals(trim_zeros(round_one_decimal(value)), locale)
    )
}

/// `YYYY-MM-DD` as the agenda stores it, in the same order as the rest of the
/// dates: month first in English, day first in Spanish.
pub fn format_agenda_date(date: &str, locale: Language) -> String {
    let Ok(date) = NaiveDate::parse_from_str(date, "%Y-%m-%d") else {
        return date.to_string();
    };

    let pattern = match locale {
        Language::En => "%b %d",
        Language::Es => "%d-%b",
    };

    date.format_localized(pattern, chrono_locale(locale))
        .to_string()
}

pub fn weekdays(locale: Language) -> [String; 7] {
    // 2024-01-01 was a Monday, so the array keeps the UI order.
    let monday = NaiveDate::from_ymd_opt(2024, 1, 1).expect("a valid reference date");

    std::array::from_fn(|index| {
        let day = monday + chrono::Duration::days(index as i64);
        day.format_localized(WEEK, chrono_locale(locale))
            .to_string()
    })
}

/// `Intl.NumberFormat` rounds half away from zero; Rust's formatter rounds
/// half to even, so grades such as 6.25 would otherwise become 6.2.
fn round_one_decimal(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn trim_zeros(value: f64) -> String {
    let text = format!("{value:.1}");
    match text.strip_suffix(".0") {
        Some(whole) => whole.to_string(),
        None => text,
    }
}

fn separate_decimals(value: String, locale: Language) -> String {
    match locale {
        Language::En => value,
        Language::Es => value.replace('.', ","),
    }
}
