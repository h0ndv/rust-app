#![cfg(not(target_arch = "wasm32"))]

mod common;

use contracts::TaskDto;
use dioxus::prelude::*;
use rust_app_ui::features::tasks::{TaskFilters, TaskTab, TasksView, filter_tasks};
use rust_app_ui::i18n::Language;

const DUE_AT: i64 = 1_795_521_600;

fn task(id: &str, status: &str) -> TaskDto {
    TaskDto {
        id: id.into(),
        course_id: "moodle:1".into(),
        course_name: "Minería de Datos".into(),
        title: id.into(),
        due_at: Some(DUE_AT),
        status: Some(status.into()),
        ..Default::default()
    }
}

#[component]
fn TasksHarness(tasks: Vec<TaskDto>) -> Element {
    rsx! {
        TasksView { tasks, on_open: |_| {}, on_detail: |_| {} }
    }
}

fn render(tasks: Vec<TaskDto>) -> String {
    dioxus_ssr::render_element(rsx! {
        TasksHarness { tasks }
    })
}

#[test]
fn groups_render_only_when_they_have_items() {
    let html = common::with_locale(Language::En, || {
        render(vec![task("a", "overdue"), task("b", "graded")])
    });

    assert!(html.contains("Overdue"), "html was {html}");
    assert!(html.contains("Graded"), "html was {html}");
    assert!(!html.contains("Submitted"), "html was {html}");
}

#[test]
fn groups_start_with_what_can_still_be_handed_in() {
    let html = common::with_locale(Language::En, || {
        render(vec![
            task("a", "graded"),
            task("b", "informational"),
            task("c", "pending"),
            task("d", "overdue"),
            task("e", "unconfirmed"),
            task("f", "submitted"),
            task("g", "no_data"),
        ])
    });

    let headings = [
        "Pending",
        "Overdue",
        "Submitted",
        "Graded",
        "No date",
        "To confirm",
        "Informational",
    ];
    let positions: Vec<usize> = headings
        .iter()
        .map(|heading| {
            html.find(heading)
                .unwrap_or_else(|| panic!("{heading} missing in {html}"))
        })
        .collect();

    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "order was {positions:?} in {html}"
    );
}

#[test]
fn rows_show_the_title_course_date_and_new_badge() {
    let mut fresh = task("Taller", "pending");
    fresh.is_new = true;
    let old = task("Lectura", "pending");

    let html = common::with_locale(Language::En, || render(vec![fresh, old]));

    assert!(html.contains("Taller"), "html was {html}");
    assert!(html.contains("Lectura"), "html was {html}");
    assert_eq!(
        html.matches("Minería de Datos").count(),
        2,
        "html was {html}"
    );
    assert!(html.contains("Nov 24, 12:00"), "html was {html}");
    assert_eq!(html.matches(">New<").count(), 1, "html was {html}");
}

#[test]
fn a_grade_shows_only_when_present() {
    let mut graded = task("Control 1", "graded");
    graded.grade = Some(6.5);
    let pending = task("Control 2", "pending");

    let html = common::with_locale(Language::En, || render(vec![graded, pending]));

    assert_eq!(html.matches(">6.5<").count(), 1, "html was {html}");
    assert!(!html.contains("Not published"), "html was {html}");
}

#[test]
fn the_open_action_needs_a_url() {
    let mut linked = task("Con enlace", "pending");
    linked.url = Some("https://example.test/task".into());
    let plain = task("Sin enlace", "pending");

    let html = common::with_locale(Language::En, || render(vec![linked, plain]));

    assert_eq!(html.matches(">Open<").count(), 1, "html was {html}");
}

#[test]
fn an_empty_list_shows_the_empty_note() {
    let html = common::with_locale(Language::En, || render(Vec::new()));

    assert!(
        html.contains("No tasks match this filter."),
        "html was {html}"
    );
}

#[test]
fn statuses_outside_the_main_groups_render() {
    let html = common::with_locale(Language::En, || {
        render(vec![task("Course guide", "informational")])
    });

    assert!(html.contains("Informational"), "html was {html}");
    assert!(html.contains("Course guide"), "html was {html}");
}

#[test]
fn the_copy_and_the_grade_follow_the_locale() {
    let mut graded = task("Control 1", "atrasada");
    graded.grade = Some(6.5);
    graded.is_new = true;
    graded.url = Some("https://example.test/task".into());

    let html = common::with_locale(Language::Es, || render(vec![graded]));

    assert!(html.contains("Atrasada"), "html was {html}");
    assert!(html.contains("Nuevo"), "html was {html}");
    assert!(html.contains("6,5"), "html was {html}");
    assert!(html.contains("Abrir"), "html was {html}");
    assert!(!html.contains("6.5"), "html was {html}");
}

#[test]
fn a_row_shows_the_section_and_opens_the_detail() {
    let mut sectioned = task("assign:9", "pendiente");
    sectioned.title = "Taller".into();
    sectioned.course_section = Some("00G".into());

    let html = common::with_locale(Language::Es, || render(vec![sectioned]));

    assert!(html.contains("00G"), "html was {html}");
    assert!(html.contains("Ver detalle"), "html was {html}");
    assert!(
        html.contains("aria-label=\"Ver detalle: Taller\""),
        "html was {html}"
    );
}

#[test]
fn a_row_shows_the_course_shortname() {
    let mut shortnamed = task("assign:9", "pendiente");
    shortnamed.course_section = Some("00G".into());
    shortnamed.course_shortname = Some("30061.202620".into());

    let html = common::with_locale(Language::Es, || render(vec![shortnamed]));

    assert!(html.contains("00G"), "html was {html}");
    assert!(html.contains("30061.202620"), "html was {html}");
    assert!(
        html.contains(">30061.202620</span>"),
        "the shortname is a badge, not the title: {html}"
    );
}

#[test]
fn only_assignment_tasks_offer_the_detail_button() {
    let assignable = task("assign:1", "pendiente");
    let quiz = task("quiz:2", "pendiente");

    let html = common::with_locale(Language::Es, || render(vec![assignable, quiz]));

    assert_eq!(
        html.matches(">Ver detalle</button>").count(),
        1,
        "html was {html}"
    );
    assert!(html.contains("assign:1"), "html was {html}");
}

#[component]
fn FiltersHarness(tasks: Option<Vec<TaskDto>>, active: TaskTab) -> Element {
    rsx! {
        TaskFilters { tasks, active, on_change: |_| {} }
    }
}

fn mixed() -> Vec<TaskDto> {
    vec![
        task("a", "pending"),
        task("b", "overdue"),
        task("c", "overdue"),
        task("d", "submitted"),
        task("e", "graded"),
        task("f", "no_data"),
        task("g", "something_else"),
    ]
}

#[test]
fn the_filters_count_their_tasks() {
    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! {
            FiltersHarness { tasks: Some(mixed()), active: TaskTab::ToSubmit }
        })
    });

    for label in ["To hand in (3)", "Submitted (1)", "Graded (1)", "All (6)"] {
        assert!(html.contains(label), "{label} missing in {html}");
    }
    assert_eq!(html.matches("<button").count(), 4, "html was {html}");
    assert_eq!(
        html.matches("aria-pressed=\"true\"").count(),
        1,
        "html was {html}"
    );
}

#[test]
fn the_filters_have_no_count_until_the_list_loads() {
    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! {
            FiltersHarness { tasks: None, active: TaskTab::All }
        })
    });

    assert!(html.contains("To hand in"), "html was {html}");
    assert!(!html.contains("(0)"), "html was {html}");
}

#[test]
fn each_filter_keeps_its_own_tasks() {
    let ids = |tab| -> Vec<String> {
        filter_tasks(&mixed(), tab)
            .into_iter()
            .map(|task| task.id)
            .collect()
    };

    assert_eq!(ids(TaskTab::ToSubmit), ["a", "b", "c"]);
    assert_eq!(ids(TaskTab::Submitted), ["d"]);
    assert_eq!(ids(TaskTab::Graded), ["e"]);
    assert_eq!(ids(TaskTab::All), ["a", "b", "c", "d", "e", "f"]);
}

#[test]
fn undated_tasks_go_after_the_dated_ones() {
    let mut undated = task("Sin plazo", "pending");
    undated.due_at = None;

    let html = common::with_locale(Language::En, || {
        render(vec![undated, task("Con plazo", "pending")])
    });

    assert!(
        html.find("Con plazo") < html.find("Sin plazo"),
        "html was {html}"
    );
}

#[test]
fn a_row_shortens_the_course_and_keeps_the_full_name_at_hand() {
    let mut long = task("Taller", "pending");
    long.course_name =
        "Semestre Pregrado 2026 - 2 Gestión de Proyectos y Equipos de Trabajo (IGR-00169-A0B)"
            .into();

    let html = common::with_locale(Language::En, || render(vec![long]));

    assert!(html.contains(">Gestión de Proyectos<"), "html was {html}");
    assert!(
        html.contains("title=\"Gestión de Proyectos y Equipos de Trabajo\""),
        "html was {html}"
    );
    assert!(!html.contains("Semestre"), "html was {html}");
}
