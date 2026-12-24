#![cfg(not(target_arch = "wasm32"))]

mod common;

use contracts::{AgendaDayDto, DashboardDto, ResourceDto, ScheduleEventDto, TaskDto};
use dioxus::prelude::*;
use rust_app_ui::features::home::{HomeSections, class_route, resource_route, task_route};
use rust_app_ui::i18n::Language;
use rust_app_ui::router::Route;

fn task(id: &str, title: &str, due_at: Option<i64>) -> TaskDto {
    TaskDto {
        id: id.into(),
        course_id: "course-1".into(),
        course_name: "Data Mining".into(),
        title: title.into(),
        due_at,
        ..Default::default()
    }
}

fn event(id: &str, title: &str, start: &str, end: &str, room: Option<&str>) -> ScheduleEventDto {
    ScheduleEventDto {
        id: id.into(),
        title: title.into(),
        start: Some(start.into()),
        end: Some(end.into()),
        room: room.map(str::to_string),
        ..Default::default()
    }
}

fn resource(id: &str, title: &str) -> ResourceDto {
    ResourceDto {
        id: id.into(),
        title: title.into(),
        kind: "file".into(),
        url: "https://example.test/file.pdf".into(),
        ..Default::default()
    }
}

fn render(dashboard: DashboardDto) -> String {
    dioxus_ssr::render_element(rsx! {
        HomeSections { dashboard }
    })
}

fn agenda_day(
    date: &str,
    weekday: i64,
    classes: Vec<ScheduleEventDto>,
    tasks: Vec<TaskDto>,
) -> AgendaDayDto {
    AgendaDayDto {
        date: date.into(),
        weekday,
        classes,
        tasks,
    }
}

#[test]
fn the_agenda_labels_today_and_tomorrow() {
    let dashboard = DashboardDto {
        agenda: vec![
            agenda_day(
                "2026-11-26",
                4,
                vec![event("c1", "Calculo", "08:30", "09:50", Some("B-12"))],
                vec![task("t1", "Lab 1", Some(1_795_521_600))],
            ),
            agenda_day(
                "2026-11-27",
                5,
                Vec::new(),
                vec![task("t2", "Essay 2", Some(1_795_521_600))],
            ),
            agenda_day("2026-11-28", 6, Vec::new(), Vec::new()),
        ],
        ..Default::default()
    };

    let html = common::with_locale(Language::En, || render(dashboard));

    assert!(html.contains("Week ahead"), "html was {html}");
    assert!(html.contains("Today · Nov 26"), "html was {html}");
    assert!(html.contains("Tomorrow · Nov 27"), "html was {html}");
    assert!(html.contains("Calculo"), "html was {html}");
    assert!(html.contains("08:30 - 09:50"), "html was {html}");
    assert!(html.contains("B-12"), "html was {html}");
    assert!(html.contains("Lab 1"), "html was {html}");
    assert!(html.contains("Essay 2"), "html was {html}");
    assert!(
        !html.contains("Nov 28"),
        "a day without items stays hidden: {html}"
    );
}

#[test]
fn an_empty_agenda_hides_the_section() {
    let dashboard = DashboardDto {
        agenda: vec![agenda_day("2026-11-26", 4, Vec::new(), Vec::new())],
        ..Default::default()
    };

    let html = common::with_locale(Language::En, || render(dashboard));

    assert!(!html.contains("Week ahead"), "html was {html}");
    assert!(html.contains("No data yet"), "html was {html}");
}

#[test]
fn an_empty_dashboard_shows_the_empty_note() {
    let html = common::with_locale(Language::En, || render(DashboardDto::default()));

    assert!(
        html.contains("No data yet. Sync to bring your courses and tasks."),
        "html was {html}"
    );
    for heading in ["Overdue", "Next 7 days", "Next classes", "New resources"] {
        assert!(!html.contains(heading), "{heading} in {html}");
    }
}

#[test]
fn sections_appear_only_when_they_have_rows() {
    common::with_locale(Language::En, || {
        let headings = ["Overdue", "Next 7 days", "Next classes", "New resources"];
        let cases = [
            (
                DashboardDto {
                    overdue: vec![task("a", "Lab 1", Some(1_795_521_600))],
                    ..Default::default()
                },
                0,
            ),
            (
                DashboardDto {
                    due_soon: vec![task("b", "Essay 2", Some(1_795_521_600))],
                    ..Default::default()
                },
                1,
            ),
            (
                DashboardDto {
                    next_classes: vec![event("c", "Calculo", "08:30", "09:50", None)],
                    ..Default::default()
                },
                2,
            ),
            (
                DashboardDto {
                    new_resources: vec![resource("d", "Week 3 slides")],
                    ..Default::default()
                },
                3,
            ),
        ];

        for (dashboard, shown) in cases {
            let html = render(dashboard);
            for (index, heading) in headings.iter().enumerate() {
                assert_eq!(
                    html.contains(heading),
                    index == shown,
                    "{heading} in {html}"
                );
            }
        }
    });
}

#[test]
fn task_rows_show_the_title_course_and_date() {
    let due_at = 1_795_521_600;
    let dashboard = DashboardDto {
        overdue: vec![task("a", "Lab 1", Some(due_at))],
        due_soon: vec![task("b", "Essay 2", Some(due_at))],
        ..Default::default()
    };

    let html = common::with_locale(Language::En, || render(dashboard));

    assert!(html.contains("Lab 1"), "html was {html}");
    assert!(html.contains("Essay 2"), "html was {html}");
    assert!(
        html.contains("Data Mining · Nov 24, 12:00"),
        "html was {html}"
    );
    assert_eq!(
        html.matches("Data Mining · Nov 24, 12:00").count(),
        2,
        "html was {html}"
    );
}

#[test]
fn class_rows_show_time_and_room_only_when_present() {
    let dashboard = DashboardDto {
        next_classes: vec![
            event("a", "Calculo", "08:30", "09:50", Some("B-12")),
            event("b", "Fisica", "10:00", "11:20", None),
        ],
        ..Default::default()
    };

    let html = common::with_locale(Language::En, || render(dashboard));

    assert!(html.contains("Calculo"), "html was {html}");
    assert!(html.contains("Fisica"), "html was {html}");
    assert!(html.contains("08:30 - 09:50"), "html was {html}");
    assert!(html.contains("10:00 - 11:20"), "html was {html}");
    assert!(html.contains("B-12"), "html was {html}");
    assert_eq!(html.matches("B-12").count(), 1, "html was {html}");
    assert!(!html.contains("None"), "html was {html}");
}

#[test]
fn resource_rows_show_the_title() {
    let dashboard = DashboardDto {
        new_resources: vec![
            resource("a", "Week 3 slides"),
            resource("b", "Reading guide"),
        ],
        ..Default::default()
    };

    let html = common::with_locale(Language::En, || render(dashboard));

    assert!(html.contains("Week 3 slides"), "html was {html}");
    assert!(html.contains("Reading guide"), "html was {html}");
    assert!(html.contains("New resources"), "html was {html}");
}

#[test]
fn the_empty_note_follows_the_locale() {
    let html = common::with_locale(Language::Es, || render(DashboardDto::default()));

    assert!(
        html.contains("Todavía no hay datos. Sincroniza para traer los ramos y las tareas."),
        "html was {html}"
    );
}

#[test]
fn every_row_has_a_destination() {
    let course = |focus: Option<&str>| {
        Some(Route::CourseDetail {
            group_id: "g1".into(),
            focus: focus.map(str::to_string),
        })
    };
    let mut quiz = task("quiz:7", "Control", None);
    quiz.group_id = Some("g1".into());
    let mut class = event("c1", "Calculo", "08:30", "09:50", None);
    class.group_id = Some("g1".into());
    let mut file = resource("f1", "Guia");
    file.group_id = Some("g1".into());

    assert_eq!(
        task_route(&task("assign:7", "Lab", None)),
        Some(Route::TaskDetail {
            id: "assign:7".into()
        })
    );
    assert_eq!(task_route(&quiz), course(Some("quiz:7")));
    assert_eq!(class_route(&class), course(None));
    assert_eq!(resource_route(&file), course(Some("f1")));
    assert_eq!(resource_route(&resource("f2", "Suelto")), None);
}
