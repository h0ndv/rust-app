//! ICS export of the weekly schedule and the pending due dates. The file is
//! plain RFC 5545 text: floats for classes (the local time is what matters) and
//! UTC instants for tasks (they come from the sources with an epoch).

use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use contracts::{ScheduleEventDto, TaskDto};

use crate::error::AppError;

const BYDAY: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
/// A semester is about 18 weeks; a block without an end date stops there
/// instead of repeating forever.
const WEEKS: u32 = 18;
const FOLD: usize = 75;

pub fn calendar_ics(
    tasks: &[TaskDto],
    schedule: &[ScheduleEventDto],
    today: NaiveDate,
    stamp: DateTime<Utc>,
) -> String {
    let mut lines: Vec<String> = vec![
        "BEGIN:VCALENDAR".into(),
        "VERSION:2.0".into(),
        "PRODID:-//rust-app//Calendar//EN".into(),
        "CALSCALE:GREGORIAN".into(),
        "METHOD:PUBLISH".into(),
        "X-WR-CALNAME:rust-app".into(),
    ];
    let stamp = stamp.format("%Y%m%dT%H%M%SZ").to_string();

    for event in schedule {
        let Some(day) = event.day.filter(|day| (1..=7).contains(day)) else {
            continue;
        };
        let Some((start, end)) = event
            .start
            .as_deref()
            .and_then(parse_time)
            .zip(event.end.as_deref().and_then(parse_time))
        else {
            continue;
        };
        let first_day =
            parse_day(event.starts_on.as_deref()).map_or(today, |first| first.max(today));
        let Some(date) = next_weekday(first_day, day) else {
            continue;
        };
        let last_day = parse_day(event.ends_on.as_deref());
        if last_day.is_some_and(|last| last < date) {
            continue;
        }
        let limit = match last_day {
            // Local like DTSTART: RFC 5545 asks both to have the same form.
            Some(last) => format!("UNTIL={}", floating(last, (23, 59))),
            None => format!("COUNT={WEEKS}"),
        };

        let location = [event.room.clone(), event.building.clone()]
            .into_iter()
            .flatten()
            .filter(|part| !part.trim().is_empty())
            .collect::<Vec<_>>()
            .join(", ");

        lines.push("BEGIN:VEVENT".into());
        lines.push(format!("UID:schedule-{}@rust-app", event.id));
        lines.push(format!("DTSTAMP:{stamp}"));
        lines.push(format!("DTSTART:{}", floating(date, start)));
        lines.push(format!("DTEND:{}", floating(date, end)));
        lines.push(format!(
            "RRULE:FREQ=WEEKLY;BYDAY={};{limit}",
            BYDAY[(day - 1) as usize]
        ));
        lines.push(format!("SUMMARY:{}", escape(&event.title)));
        if !location.is_empty() {
            lines.push(format!("LOCATION:{}", escape(&location)));
        }
        if let Some(course) = event.course.as_deref().filter(|course| !course.is_empty()) {
            lines.push(format!("DESCRIPTION:{}", escape(course)));
        }
        lines.push("END:VEVENT".into());
    }

    for task in tasks.iter().filter(|task| !task.submitted) {
        let Some(due) = task
            .due_at
            .and_then(|due| DateTime::<Utc>::from_timestamp(due, 0))
        else {
            continue;
        };

        lines.push("BEGIN:VEVENT".into());
        lines.push(format!("UID:task-{}@rust-app", task.id));
        lines.push(format!("DTSTAMP:{stamp}"));
        lines.push(format!("DTSTART:{}", due.format("%Y%m%dT%H%M%SZ")));
        lines.push(format!("SUMMARY:{}", escape(&task.title)));
        if !task.course_name.is_empty() {
            lines.push(format!("DESCRIPTION:{}", escape(&task.course_name)));
        }
        lines.push("END:VEVENT".into());
    }

    lines.push("END:VCALENDAR".into());

    let folded: Vec<String> = lines.iter().map(|line| fold(line)).collect();
    format!("{}\r\n", folded.join("\r\n"))
}

pub async fn write_calendar(dir: &Path, ics: &str) -> Result<PathBuf, AppError> {
    tokio::fs::create_dir_all(dir).await.map_err(|error| {
        AppError::Internal(format!("could not create the calendar folder: {error}"))
    })?;

    let path = dir.join(format!(
        "rust-app-calendar-{}.ics",
        Utc::now().format("%Y%m%d-%H%M%S-%3f")
    ));
    tokio::fs::write(&path, ics)
        .await
        .map_err(|error| AppError::Internal(format!("could not write the calendar: {error}")))?;

    Ok(path)
}

/// RFC 5545 text escaping: backslash, semicolon, comma and newlines.
fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace('\r', "")
        .replace('\n', "\\n")
}

/// Folds a content line at 75 octets; continuation lines start with a space.
fn fold(line: &str) -> String {
    if line.len() <= FOLD {
        return line.to_string();
    }

    let mut chunks: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut bytes = 0usize;
    let mut limit = FOLD;

    for character in line.chars() {
        let len = character.len_utf8();
        if bytes + len > limit && !current.is_empty() {
            chunks.push(std::mem::take(&mut current));
            bytes = 0;
            // The leading space of a continuation line counts towards 75.
            limit = FOLD - 1;
        }

        current.push(character);
        bytes += len;
    }

    if !current.is_empty() {
        chunks.push(current);
    }

    chunks.join("\r\n ")
}

fn parse_time(value: &str) -> Option<(u32, u32)> {
    let (hours, minutes) = value.trim().split_once(':')?;
    Some((hours.parse().ok()?, minutes.parse().ok()?))
}

fn parse_day(value: Option<&str>) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value?, "%Y-%m-%d").ok()
}

fn next_weekday(today: NaiveDate, day: i64) -> Option<NaiveDate> {
    let weekday = i64::from(today.weekday().number_from_monday());
    let ahead = (day - weekday).rem_euclid(7);
    today.checked_add_signed(Duration::days(ahead))
}

fn floating(date: NaiveDate, (hours, minutes): (u32, u32)) -> String {
    date.and_hms_opt(hours, minutes, 0)
        .map(|when| when.format("%Y%m%dT%H%M%S").to_string())
        .unwrap_or_default()
}
