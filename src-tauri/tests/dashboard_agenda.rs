use chrono::{Duration, Local, NaiveDate, TimeZone};
use contracts::{ScheduleEventDto, TaskDto};
use rust_app_lib::commands::data::{build_agenda, tasks_to_submit};

fn task(id: &str, due: Option<i64>) -> TaskDto {
    TaskDto {
        id: id.into(),
        title: format!("task {id}"),
        due_at: due,
        ..Default::default()
    }
}

fn class(id: &str, day: i64, start: &str) -> ScheduleEventDto {
    ScheduleEventDto {
        id: id.into(),
        title: format!("class {id}"),
        day: Some(day),
        start: Some(start.into()),
        end: Some(format!("{start} + 1")),
        ..Default::default()
    }
}

fn local_noon(date: NaiveDate) -> i64 {
    Local
        .from_local_datetime(&date.and_hms_opt(12, 0, 0).expect("a valid time"))
        .single()
        .expect("an unambiguous local noon")
        .timestamp()
}

#[test]
fn the_agenda_covers_today_and_the_next_six_days() {
    let today = NaiveDate::from_ymd_opt(2026, 11, 26).expect("a date");
    let tasks = vec![
        task("today", Some(local_noon(today))),
        task("tomorrow", Some(local_noon(today + Duration::days(1)))),
    ];
    let schedule = vec![class("thursday", 4, "08:30"), class("friday", 5, "10:00")];

    let agenda = build_agenda(&tasks, &schedule, today);

    assert_eq!(agenda.len(), 7);
    assert_eq!(agenda[0].date, "2026-11-26");
    assert_eq!(agenda[0].weekday, 4);
    assert_eq!(agenda[0].tasks[0].id, "today");
    assert_eq!(agenda[0].classes[0].id, "thursday");
    assert_eq!(agenda[1].date, "2026-11-27");
    assert_eq!(agenda[1].weekday, 5);
    assert_eq!(agenda[1].tasks[0].id, "tomorrow");
    assert_eq!(agenda[1].classes[0].id, "friday");
    assert!(agenda[6].classes.is_empty());
}

#[test]
fn the_agenda_skips_submitted_late_and_far_tasks() {
    let today = NaiveDate::from_ymd_opt(2026, 11, 26).expect("a date");
    let mut submitted = task("submitted", Some(local_noon(today)));
    submitted.submitted = true;

    let tasks = vec![
        submitted,
        task("late", Some(local_noon(today - Duration::days(1)))),
        task("far", Some(local_noon(today + Duration::days(7)))),
        task("noDue", None),
    ];

    let agenda = build_agenda(&tasks, &[], today);

    assert!(
        agenda.iter().all(|day| day.tasks.is_empty()),
        "nothing belongs in the window"
    );
}

#[test]
fn classes_keep_the_start_time_order() {
    let today = NaiveDate::from_ymd_opt(2026, 11, 26).expect("a date");
    let schedule = vec![
        class("late", 4, "18:00"),
        class("early", 4, "08:30"),
        class("noon", 4, "12:00"),
    ];

    let agenda = build_agenda(&[], &schedule, today);

    let starts: Vec<&str> = agenda[0]
        .classes
        .iter()
        .filter_map(|class| class.start.as_deref())
        .collect();
    assert_eq!(starts, vec!["08:30", "12:00", "18:00"]);
}

#[test]
fn a_class_leaves_the_agenda_after_its_last_day() {
    let today = NaiveDate::from_ymd_opt(2026, 12, 31).expect("a date");
    let mut last = class("last", 4, "08:30");
    last.ends_on = Some("2026-12-31".into());
    let mut over = class("over", 5, "08:30");
    over.ends_on = Some("2026-12-31".into());
    let mut upcoming = class("upcoming", 6, "08:30");
    upcoming.starts_on = Some("2027-03-08".into());

    let agenda = build_agenda(&[], &[last, over, upcoming], today);

    let shown: Vec<&str> = agenda
        .iter()
        .flat_map(|day| day.classes.iter().map(|class| class.id.as_str()))
        .collect();
    assert_eq!(shown, vec!["last"]);
}

#[test]
fn work_to_hand_in_keeps_the_undated_and_far_tasks() {
    let with_status = |id: &str, status: &str, due: Option<i64>| TaskDto {
        status: Some(status.into()),
        ..task(id, due)
    };
    let mut sent = with_status("sent", "pending", Some(150));
    sent.submitted = true;
    let tasks = vec![
        with_status("undated", "pending", None),
        with_status("far", "pending", Some(900)),
        with_status("just-passed", "pending", Some(90)),
        with_status("quiz", "no_data", Some(150)),
        with_status("far-quiz", "no_data", Some(900)),
        with_status("undated-quiz", "no_data", None),
        with_status("late", "overdue", Some(50)),
        with_status("graded", "graded", Some(150)),
        with_status("notice", "informational", Some(150)),
        sent,
    ];

    let left: Vec<String> = tasks_to_submit(&tasks, 100, 200)
        .into_iter()
        .map(|task| task.id)
        .collect();

    assert_eq!(left, ["just-passed", "quiz", "far", "undated"]);
}
