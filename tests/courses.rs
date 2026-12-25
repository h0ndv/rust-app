#![cfg(not(target_arch = "wasm32"))]

mod common;

use contracts::{CourseGroupDto, CourseSectionDto};
use dioxus::prelude::*;
use rust_app_ui::features::courses::{CoursesView, course_line, course_route};
use rust_app_ui::i18n::Language;
use rust_app_ui::router::Route;

fn section(
    id: &str,
    section: Option<&str>,
    teacher: Option<&str>,
    fullname: &str,
    pending_tasks: i64,
    next_due_at: Option<i64>,
) -> CourseSectionDto {
    CourseSectionDto {
        id: id.into(),
        fullname: fullname.into(),
        section: section.map(str::to_string),
        teacher: teacher.map(str::to_string),
        pending_tasks,
        next_due_at,
        source: "moodle".into(),
        ..Default::default()
    }
}

fn group() -> CourseGroupDto {
    CourseGroupDto {
        id: "g1".into(),
        code: "IGR-001".into(),
        name: "Mineria de Datos".into(),
        sections: vec![
            section(
                "s1",
                Some("1"),
                Some("Ana Perez"),
                "Mineria de Datos - 1",
                3,
                Some(1_795_521_600),
            ),
            section("s2", None, None, "Mineria Virtual", 0, None),
        ],
    }
}

fn render(groups: Vec<CourseGroupDto>) -> String {
    dioxus_ssr::render_element(rsx! {
        CoursesView { groups }
    })
}

#[test]
fn course_route_targets_the_detail_screen_without_focus() {
    assert_eq!(
        course_route("g1"),
        Route::CourseDetail {
            group_id: "g1".into(),
            focus: None,
        }
    );
}

#[test]
fn an_empty_grid_shows_the_empty_note() {
    let html = common::with_locale(Language::En, || render(Vec::new()));

    assert!(html.contains("No courses synced yet."), "html was {html}");
    assert!(!html.contains("IGR-001"), "html was {html}");
}

#[test]
fn a_row_shows_the_name_the_code_the_sections_and_the_teacher() {
    let html = common::with_locale(Language::En, || render(vec![group()]));

    assert!(html.contains("Mineria de Datos"), "html was {html}");
    assert!(html.contains("IGR-001 · 1 · Ana Perez"), "html was {html}");
}

#[test]
fn sections_of_one_course_share_a_row_without_repeating() {
    let mut group = group();
    group.sections[1].section = Some("A0C".into());
    group.sections[1].teacher = Some("Ana Perez".into());

    assert_eq!(course_line(&group), "IGR-001 · 1, A0C · Ana Perez");
}

#[test]
fn a_row_adds_the_work_of_its_sections_and_shows_the_next_date() {
    let mut group = group();
    group.sections[1].pending_tasks = 2;
    group.sections[1].next_due_at = Some(1_795_608_000);
    let html = common::with_locale(Language::En, || render(vec![group]));

    assert!(html.contains("5 to hand in"), "html was {html}");
    assert!(html.contains("Next Nov 24, 12:00"), "html was {html}");
}

#[test]
fn a_course_with_nothing_left_shows_no_count() {
    let mut group = group();
    group.sections.remove(0);
    let html = common::with_locale(Language::En, || render(vec![group]));

    assert!(!html.contains("to hand in"), "html was {html}");
    assert!(!html.contains("Next"), "html was {html}");
}

#[test]
fn a_missing_teacher_is_not_replaced_by_another_name() {
    let html = common::with_locale(Language::En, || {
        render(vec![CourseGroupDto {
            sections: vec![section("s1", Some("2"), None, "Mineria Virtual", 0, None)],
            ..group()
        }])
    });

    assert!(html.contains("IGR-001 · 2<"), "html was {html}");
    assert!(!html.contains("Mineria Virtual"), "html was {html}");
}

#[test]
fn the_empty_note_follows_the_locale() {
    let html = common::with_locale(Language::Es, || render(Vec::new()));

    assert!(
        html.contains("Todavía no hay ramos sincronizados."),
        "html was {html}"
    );
}
