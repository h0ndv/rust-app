#![cfg(not(target_arch = "wasm32"))]

mod common;

use contracts::{GradeComponentDto, GradeRowDto, GradeTotalDto, GradesDto};
use dioxus::prelude::*;
use rust_app_ui::features::grades::GradesView;
use rust_app_ui::i18n::Language;

fn fixture() -> GradesDto {
    GradesDto {
        term: "202620".into(),
        terms: vec!["202620".into()],
        banner: vec![GradeRowDto {
            course: "Minería de Datos".into(),
            name: "Minería De Datos".into(),
            grade: Some(6.5),
            max_grade: Some(7.0),
            source: "banner".into(),
            ..Default::default()
        }],
        moodle_totals: vec![GradeTotalDto {
            course: "Minería de Datos".into(),
            total: Some(5.5),
            max_total: Some(7.0),
            source: "moodle".into(),
        }],
        gpa: None,
    }
}

fn empty() -> GradesDto {
    GradesDto {
        term: "202620".into(),
        terms: vec!["202620".into()],
        ..Default::default()
    }
}

#[component]
fn GradesHarness(grades: GradesDto) -> Element {
    rsx! {
        GradesView { grades }
    }
}

fn render(grades: GradesDto) -> String {
    dioxus_ssr::render_element(rsx! {
        GradesHarness { grades }
    })
}

#[test]
fn shows_banner_grades_and_moodle_total_separately() {
    let html = common::with_locale(Language::En, || render(fixture()));

    assert!(html.contains("Official grade"), "html was {html}");
    assert!(html.contains("Moodle total"), "html was {html}");
    assert!(html.contains("6.5"), "html was {html}");
    assert!(html.contains("5.5"), "html was {html}");
    assert!(html.contains("Final grade"), "html was {html}");
    assert_eq!(
        html.matches(">Minería de Datos<").count(),
        2,
        "once in the Banner card and once in the Moodle list: {html}"
    );
}

#[test]
fn each_course_is_a_named_card_with_a_named_table() {
    let html = common::with_locale(Language::En, || render(with_components()));

    assert!(
        html.contains("aria-label=\"Minería de Datos\""),
        "html was {html}"
    );
    assert!(
        html.contains("<table class=\"w-full\" aria-label=\"Grade components\""),
        "html was {html}"
    );
    assert_eq!(html.matches("scope=\"col\"").count(), 3, "html was {html}");
}

#[test]
fn says_when_a_total_is_missing() {
    let html = common::with_locale(Language::En, || render(empty())).to_lowercase();

    assert_eq!(html.matches("not published").count(), 2, "html was {html}");
}

#[test]
fn a_moodle_total_without_a_maximum_reads_as_points() {
    let mut grades = fixture();
    grades.moodle_totals[0].total = Some(464.0);
    grades.moodle_totals[0].max_total = None;
    let html = common::with_locale(Language::En, || render(grades));

    assert!(html.contains("464 points"), "html was {html}");
}

#[test]
fn unpublished_final_grades_are_said_once() {
    let pending = "Final grade not published";
    let mut grades = fixture();
    grades.banner[0].grade = None;
    let mut second = grades.banner[0].clone();
    second.name = "Pentesting".into();
    grades.banner.push(second);

    let html = common::with_locale(Language::En, || render(grades.clone()));
    assert!(
        html.contains("Final grades not published yet"),
        "html was {html}"
    );
    assert!(!html.contains(pending), "html was {html}");

    grades.banner[1].grade = Some(6.0);
    let html = common::with_locale(Language::En, || render(grades));
    assert_eq!(html.matches(pending).count(), 1, "html was {html}");
}

#[test]
fn shows_the_term_gpa_only_when_present() {
    let without = common::with_locale(Language::En, || render(fixture()));
    assert!(!without.contains("Term GPA"), "html was {without}");

    let mut grades = fixture();
    grades.gpa = Some(6.2);
    let html = common::with_locale(Language::En, || render(grades));
    assert!(html.contains("Term GPA: 6.2"), "html was {html}");
}

#[test]
fn grades_follow_the_locale_number_format() {
    let html = common::with_locale(Language::Es, || render(fixture()));

    assert!(html.contains("Nota oficial"), "html was {html}");
    assert!(html.contains("Total Moodle"), "html was {html}");
    assert!(html.contains("6,5"), "html was {html}");
    assert!(html.contains("5,5"), "html was {html}");
    assert!(!html.contains("6.5"), "html was {html}");
}

#[test]
fn the_empty_note_follows_the_locale() {
    let html = common::with_locale(Language::Es, || render(empty())).to_lowercase();

    assert_eq!(html.matches("sin publicar").count(), 2, "html was {html}");
}

fn component(
    title: &str,
    weight: f64,
    grade: Option<f64>,
    text: Option<&str>,
) -> GradeComponentDto {
    GradeComponentDto {
        id: title.into(),
        crn: "30097".into(),
        title: title.into(),
        weight: Some(weight),
        grade,
        grade_text: text.map(str::to_string),
        ..Default::default()
    }
}

fn with_components() -> GradesDto {
    let mut grades = fixture();
    grades.banner[0].grade = None;
    grades.banner[0].group_id = Some("group:igr-00167".into());
    grades.banner[0].section = Some("IGR-00167-00G".into());
    grades.banner[0].components = vec![
        component("Asistencia", 0.0, None, Some("AP")),
        component("Nota de Presentación", 70.0, Some(6.6), Some("6,6")),
        component("Nota de Examen", 30.0, None, None),
    ];
    grades
}

#[test]
fn the_components_are_a_table_with_weight_and_grade_columns() {
    let html = common::with_locale(Language::Es, || render(with_components()));

    for header in [">Componente<", ">Peso<", ">Calificación<"] {
        assert!(html.contains(header), "missing {header}: {html}");
    }
    assert_eq!(html.matches("scope=\"row\"").count(), 3, "html was {html}");
}

#[test]
fn a_failing_grade_is_highlighted_and_a_passing_one_is_not() {
    let mut grades = with_components();
    grades.banner[0].components[2].grade = Some(3.1);
    grades.banner[0].components[2].grade_text = Some("3,1".into());
    let html = common::with_locale(Language::Es, || render(grades));

    assert_eq!(
        html.matches("text-error-foreground").count(),
        1,
        "html was {html}"
    );
}

#[test]
fn each_course_summarizes_its_banner_components() {
    let html = common::with_locale(Language::Es, || render(with_components()));

    for text in [
        "Nota de Presentación",
        "70%",
        "6,6",
        "Nota de Examen",
        "30%",
        "AP",
        "IGR-00167-00G",
    ] {
        assert!(html.contains(text), "missing {text}: {html}");
    }
    assert!(
        html.contains("Notas finales sin publicar"),
        "the official grade is still pending: {html}"
    );
}

#[test]
fn a_course_without_components_shows_no_summary() {
    let html = common::with_locale(Language::En, || render(fixture()));

    assert!(!html.contains("Presentación"), "html was {html}");
    assert!(!html.contains("%"), "html was {html}");
}

#[test]
fn a_course_without_components_says_so() {
    let html = common::with_locale(Language::En, || render(fixture()));

    assert!(
        html.contains("Banner has not published grade components for this course."),
        "html was {html}"
    );
}

#[test]
fn graded_children_show_under_their_parent() {
    let mut grades = with_components();
    let mut first = component("Nota 1", 30.0, Some(1.0), Some("1,0"));
    first.parent_id = Some("Nota de Presentación".into());
    let mut second = component("Nota 2", 30.0, Some(4.2), Some("4,2"));
    second.parent_id = Some("Nota de Presentación".into());
    grades.banner[0].components.insert(2, first);
    grades.banner[0].components.insert(3, second);
    let html = common::with_locale(Language::Es, || render(grades));

    let parent = html.find("Nota de Presentación").unwrap();
    let child = html.find("Nota 1").expect("the child is listed");
    let exam = html.find("Nota de Examen").unwrap();
    assert!(
        parent < child && child < exam,
        "children sit under their parent: {html}"
    );
    assert!(html.contains("4,2"), "html was {html}");
    assert_eq!(
        html.matches("text-error-foreground").count(),
        1,
        "1,0 is failing: {html}"
    );
    assert_eq!(
        html.matches("pl-5").count(),
        2,
        "the two children are indented: {html}"
    );
}
