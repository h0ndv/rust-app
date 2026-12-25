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
fn only_the_classes_of_today_are_listed() {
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
                vec![event("c2", "Fisica", "08:30", "09:50", None)],
                Vec::new(),
            ),
        ],
        ..Default::default()
    };

    let html = common::with_locale(Language::En, || render(dashboard));

    assert!(html.contains(">Today<"), "html was {html}");
    assert!(html.contains("Thursday · Nov 26"), "html was {html}");
    assert!(html.contains("Calculo"), "html was {html}");
    assert!(html.contains("08:30 – 09:50"), "html was {html}");
    assert!(html.contains("B-12"), "html was {html}");
    assert!(!html.contains("Fisica"), "html was {html}");
}

#[test]
fn a_day_without_classes_says_so() {
    let dashboard = DashboardDto {
        agenda: vec![
            agenda_day("2026-11-26", 4, Vec::new(), Vec::new()),
            agenda_day(
                "2026-11-27",
                5,
                vec![event("c2", "Fisica", "08:30", "09:50", None)],
                Vec::new(),
            ),
        ],
        ..Default::default()
    };

    let html = common::with_locale(Language::En, || render(dashboard));

    assert!(html.contains("No classes"), "html was {html}");
}

#[test]
fn the_blocks_of_one_class_are_one_row() {
    let dashboard = DashboardDto {
        agenda: vec![agenda_day(
            "2026-11-26",
            4,
            vec![
                event("a", "Calculo", "18:40", "19:20", Some("B-12")),
                event("b", "Calculo", "19:20", "20:00", Some("B-12")),
                event("c", "Fisica", "20:10", "21:30", Some("B-12")),
            ],
            Vec::new(),
        )],
        ..Default::default()
    };

    let html = common::with_locale(Language::En, || render(dashboard));

    assert!(html.contains("18:40 – 20:00"), "html was {html}");
    assert!(html.contains("20:10 – 21:30"), "html was {html}");
    assert_eq!(html.matches(">Calculo<").count(), 1, "html was {html}");
}

#[test]
fn an_empty_agenda_hides_the_section() {
    let dashboard = DashboardDto {
        agenda: vec![agenda_day("2026-11-26", 4, Vec::new(), Vec::new())],
        ..Default::default()
    };

    let html = common::with_locale(Language::En, || render(dashboard));

    assert!(!html.contains(">Today<"), "html was {html}");
    assert!(html.contains("No data yet"), "html was {html}");
}

#[test]
fn an_empty_dashboard_shows_the_empty_note() {
    let html = common::with_locale(Language::En, || render(DashboardDto::default()));

    assert!(
        html.contains("No data yet. Sync to bring your courses and tasks."),
        "html was {html}"
    );
    for heading in ["To hand in", "Overdue", "Today", "New resources"] {
        assert!(!html.contains(heading), "{heading} in {html}");
    }
}

#[test]
fn work_to_hand_in_comes_before_everything_else() {
    let dashboard = DashboardDto {
        to_submit: vec![task("a", "Essay 2", Some(1_795_521_600))],
        overdue: vec![task("b", "Lab 1", Some(1_795_521_600))],
        new_resources: vec![resource("d", "Week 3 slides")],
        agenda: vec![agenda_day(
            "2026-11-26",
            4,
            vec![event("c", "Calculo", "08:30", "09:50", None)],
            Vec::new(),
        )],
        ..Default::default()
    };

    let html = common::with_locale(Language::En, || render(dashboard));

    let positions = [
        "To hand in",
        "Essay 2",
        "Today",
        "Overdue",
        "Lab 1",
        "New resources",
    ]
    .map(|needle| {
        html.find(needle)
            .unwrap_or_else(|| panic!("{needle} missing in {html}"))
    });
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "order was {positions:?} in {html}"
    );
}

#[test]
fn nothing_to_hand_in_is_said_and_empty_sections_stay_hidden() {
    let dashboard = DashboardDto {
        new_resources: vec![resource("d", "Week 3 slides")],
        ..Default::default()
    };

    let html = common::with_locale(Language::En, || render(dashboard));

    assert!(html.contains("Nothing coming due."), "html was {html}");
    assert!(html.contains("New resources"), "html was {html}");
    assert!(!html.contains("Overdue"), "html was {html}");
    assert!(!html.contains(">Today<"), "html was {html}");
}

#[test]
fn an_undated_task_is_still_work_to_hand_in() {
    let dashboard = DashboardDto {
        to_submit: vec![task("a", "Ficha", None)],
        ..Default::default()
    };

    let html = common::with_locale(Language::En, || render(dashboard));

    assert!(html.contains("Data Mining"), "html was {html}");
    assert!(html.contains("No date"), "html was {html}");
}

#[test]
fn a_long_list_to_hand_in_says_how_many_are_left() {
    let dashboard = DashboardDto {
        to_submit: (0..10)
            .map(|index| task(&format!("t{index}"), &format!("Work {index}"), None))
            .collect(),
        ..Default::default()
    };

    let html = common::with_locale(Language::En, || render(dashboard));

    assert!(html.contains("Work 7"), "html was {html}");
    assert!(!html.contains("Work 8"), "html was {html}");
    assert!(html.contains("2 more in Tasks"), "html was {html}");
}

#[test]
fn many_overdue_tasks_fold_by_course() {
    let mut overdue: Vec<TaskDto> = (0..5)
        .map(|index| task(&format!("m{index}"), &format!("Lab {index}"), None))
        .collect();
    let few = DashboardDto {
        overdue: overdue.clone(),
        ..Default::default()
    };
    overdue.push(TaskDto {
        course_name: "Gestión de Proyectos y Equipos de Trabajo".into(),
        ..task("g1", "Informe", None)
    });
    let many = DashboardDto {
        overdue,
        ..Default::default()
    };

    common::with_locale(Language::En, || {
        assert!(!render(few).contains("<details"));

        let html = render(many);
        assert_eq!(html.matches("<details").count(), 2, "html was {html}");
        assert!(html.contains("5 overdue"), "html was {html}");
        assert!(html.contains("1 overdue"), "html was {html}");
        assert!(html.contains(">Gestión de Proyectos<"), "html was {html}");
        assert!(html.contains("Informe"), "html was {html}");
    });
}

#[test]
fn task_rows_show_the_title_course_and_date() {
    let due_at = 1_795_521_600;
    let dashboard = DashboardDto {
        overdue: vec![task("a", "Lab 1", Some(due_at))],
        to_submit: vec![task("b", "Essay 2", Some(due_at))],
        ..Default::default()
    };

    let html = common::with_locale(Language::En, || render(dashboard));

    assert!(html.contains("Lab 1"), "html was {html}");
    assert!(html.contains("Essay 2"), "html was {html}");
    assert_eq!(html.matches("Nov 24, 12:00").count(), 2, "html was {html}");
}

#[test]
fn class_rows_show_time_and_room_only_when_present() {
    let dashboard = DashboardDto {
        agenda: vec![agenda_day(
            "2026-11-26",
            4,
            vec![
                event("a", "Calculo", "08:30", "09:50", Some("B-12")),
                event("b", "Fisica", "10:00", "11:20", None),
            ],
            Vec::new(),
        )],
        ..Default::default()
    };

    let html = common::with_locale(Language::En, || render(dashboard));

    assert!(html.contains("Calculo"), "html was {html}");
    assert!(html.contains("Fisica"), "html was {html}");
    assert!(html.contains("08:30 – 09:50"), "html was {html}");
    assert!(html.contains("10:00 – 11:20"), "html was {html}");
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
