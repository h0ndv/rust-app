use chrono::{DateTime, NaiveDate, Utc};
use contracts::{ScheduleEventDto, TaskDto};
use rust_app_lib::calendar::{calendar_ics, write_calendar};

fn class(id: &str, day: i64, start: &str, end: &str) -> ScheduleEventDto {
    ScheduleEventDto {
        id: id.into(),
        course: Some("Test Course".into()),
        title: "Test Course".into(),
        day: Some(day),
        start: Some(start.into()),
        end: Some(end.into()),
        room: Some("Room 101".into()),
        building: Some("North Campus".into()),
        ..Default::default()
    }
}

fn task(id: &str, title: &str, due: Option<i64>, submitted: bool) -> TaskDto {
    TaskDto {
        id: id.into(),
        course_name: "Test Course".into(),
        title: title.into(),
        due_at: due,
        submitted,
        ..Default::default()
    }
}

fn monday() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, 23).expect("a date")
}

fn stamp() -> DateTime<Utc> {
    DateTime::from_timestamp(1_795_500_000, 0).expect("a timestamp")
}

fn lines(ics: &str) -> Vec<&str> {
    ics.split("\r\n").collect()
}

#[test]
fn the_calendar_has_the_required_envelope() {
    let ics = calendar_ics(&[], &[], monday(), stamp());

    assert!(ics.starts_with("BEGIN:VCALENDAR\r\n"));
    assert!(ics.contains("VERSION:2.0\r\n"));
    assert!(ics.contains("PRODID:-//rust-app//Calendar//EN\r\n"));
    assert!(ics.ends_with("END:VCALENDAR\r\n"));
    assert!(!ics.replace("\r\n", "").contains('\n'), "bare LF found");
}

#[test]
fn a_class_with_dates_stops_on_its_last_day() {
    let mut dated = class("s1", 4, "08:30", "09:50");
    dated.ends_on = Some("2026-12-31".into());
    let ics = calendar_ics(&[], &[dated], monday(), stamp());

    assert!(
        ics.contains("RRULE:FREQ=WEEKLY;BYDAY=TH;UNTIL=20261231T235900\r\n"),
        "ics was {ics}"
    );
}

#[test]
fn a_finished_class_is_not_exported_and_a_future_one_waits_for_its_first_week() {
    let mut finished = class("old", 4, "08:30", "09:50");
    finished.ends_on = Some("2026-11-25".into());
    let mut future = class("next", 4, "08:30", "09:50");
    future.starts_on = Some("2027-03-08".into());
    let ics = calendar_ics(&[], &[finished, future], monday(), stamp());

    assert!(!ics.contains("UID:schedule-old"), "ics was {ics}");
    assert!(ics.contains("DTSTART:20270311T083000\r\n"), "ics was {ics}");
}

#[test]
fn a_class_becomes_a_weekly_floating_event() {
    let ics = calendar_ics(&[], &[class("s1", 4, "08:30", "09:50")], monday(), stamp());

    assert!(ics.contains("BEGIN:VEVENT\r\n"), "ics was {ics}");
    assert!(
        ics.contains("UID:schedule-s1@rust-app\r\n"),
        "ics was {ics}"
    );
    // Monday 2026-11-23: the next Thursday is the 26th.
    assert!(ics.contains("DTSTART:20261126T083000\r\n"), "ics was {ics}");
    assert!(ics.contains("DTEND:20261126T095000\r\n"), "ics was {ics}");
    assert!(
        ics.contains("RRULE:FREQ=WEEKLY;BYDAY=TH;COUNT=18\r\n"),
        "ics was {ics}"
    );
    assert!(
        ics.contains("LOCATION:Room 101\\, North Campus\r\n"),
        "ics was {ics}"
    );
    assert!(!ics.contains("DTSTART:20261126T083000Z"), "floating time");
}

#[test]
fn a_due_task_becomes_a_utc_event_and_is_escaped() {
    // 2026-11-24T12:00:00Z
    let due = 1_795_521_600;
    let ics = calendar_ics(
        &[task("t1", "Workshop, part 1; guide", Some(due), false)],
        &[],
        monday(),
        stamp(),
    );

    assert!(ics.contains("UID:task-t1@rust-app\r\n"), "ics was {ics}");
    assert!(
        ics.contains("DTSTART:20261124T120000Z\r\n"),
        "ics was {ics}"
    );
    assert!(
        ics.contains("SUMMARY:Workshop\\, part 1\\; guide\r\n"),
        "ics was {ics}"
    );
    assert!(ics.contains("DTSTAMP:20261124"), "ics was {ics}");
}

#[test]
fn finished_and_undated_tasks_stay_out() {
    let due = 1_795_521_600;
    let ics = calendar_ics(
        &[
            task("done", "Submitted", Some(due), true),
            task("undated", "Undated", None, false),
        ],
        &[],
        monday(),
        stamp(),
    );

    assert!(!ics.contains("task-done"), "ics was {ics}");
    assert!(!ics.contains("task-undated"), "ics was {ics}");
}

#[test]
fn long_lines_are_folded_to_75_octets() {
    let title = format!("Workshop {}", "very long ".repeat(20));
    let ics = calendar_ics(
        &[task("t1", &title, Some(1_795_521_600), false)],
        &[],
        monday(),
        stamp(),
    );

    for line in lines(&ics) {
        assert!(line.len() <= 75, "line with {} octets: {line}", line.len());
    }
    assert!(
        ics.contains("\r\n "),
        "a folded line continues with a space"
    );
}

#[tokio::test]
async fn writing_the_calendar_uses_a_timestamped_ics() {
    let dir = std::env::temp_dir().join(format!("rust-app-ics-{}", uuid::Uuid::new_v4()));
    let ics = calendar_ics(&[], &[], monday(), stamp());

    let path = write_calendar(&dir, &ics).await.unwrap();

    assert!(path.extension().is_some_and(|ext| ext == "ics"));
    assert!(
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("rust-app-calendar-")),
        "path was {}",
        path.display()
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), ics);

    std::fs::remove_dir_all(&dir).ok();
}
