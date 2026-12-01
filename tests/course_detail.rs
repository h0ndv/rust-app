#![cfg(not(target_arch = "wasm32"))]

mod common;

use std::str::FromStr;

use contracts::{
    ActivityRow, CourseDetailDto, CourseGroupDto, CourseSectionDto, FileRow, GradeComponentDto,
    GradeRow, GradeTotalDto, ScheduleRow, TopicDto,
};
use dioxus::prelude::*;
use rust_app_ui::features::course_detail::{
    CourseDetailView, component_tree, group_tasks, preview_file, previewable,
};
use rust_app_ui::i18n::Language;
use rust_app_ui::router::Route;

const DUE_AT: i64 = 1_795_521_600;

fn section(id: &str, section: Option<&str>, teacher: Option<&str>) -> CourseSectionDto {
    CourseSectionDto {
        id: id.into(),
        fullname: "Mineria de Datos".into(),
        section: section.map(str::to_string),
        teacher: teacher.map(str::to_string),
        source: "moodle".into(),
        ..Default::default()
    }
}

fn detail() -> CourseDetailDto {
    CourseDetailDto {
        group: CourseGroupDto {
            id: "g1".into(),
            code: "IGR-001".into(),
            name: "Mineria de Datos".into(),
            sections: vec![
                section("s1", Some("1"), Some("Ana Perez")),
                section("s2", None, None),
            ],
        },
        topics: Vec::new(),
        tasks: vec![
            ActivityRow {
                id: "a1".into(),
                name: "Laboratorio 1".into(),
                status: Some("pendiente".into()),
                due_at: Some(DUE_AT),
                ..Default::default()
            },
            ActivityRow {
                id: "a2".into(),
                name: "Lectura".into(),
                status: None,
                due_at: None,
                acknowledged_at: Some("2026-03-01T12:00:00Z".into()),
                ..Default::default()
            },
        ],
        resources: vec![FileRow {
            id: "f1".into(),
            name: "Guia.pdf".into(),
            url: "https://example.test/guia.pdf".into(),
            ..Default::default()
        }],
        grades: vec![GradeRow {
            id: "gr1".into(),
            name: "Control 1".into(),
            grade: Some(6.5),
            max_grade: Some(7.0),
            source: "banner".into(),
        }],
        components: Vec::new(),
        totals: Vec::new(),
        schedule: vec![
            ScheduleRow {
                id: "h1".into(),
                title: "Catedra".into(),
                start_time: Some("08:30".into()),
                end_time: Some("09:50".into()),
                room: Some("B-12".into()),
                ..Default::default()
            },
            ScheduleRow {
                id: "h2".into(),
                title: String::new(),
                start_time: Some("10:00".into()),
                end_time: Some("11:20".into()),
                room: None,
                ..Default::default()
            },
        ],
    }
}

fn empty_detail() -> CourseDetailDto {
    CourseDetailDto {
        group: CourseGroupDto {
            id: "g1".into(),
            code: "IGR-001".into(),
            name: "Mineria de Datos".into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[component]
fn DetailHarness(detail: CourseDetailDto, #[props(default)] focus: Option<String>) -> Element {
    rsx! {
        CourseDetailView { detail, focus, on_open: |_| {}, on_detail: |_| {} }
    }
}

fn render(detail: CourseDetailDto, focus: Option<&str>) -> String {
    let focus = focus.map(str::to_string);

    dioxus_ssr::render_element(rsx! {
        DetailHarness { detail, focus }
    })
}

#[test]
fn sections_show_their_label_and_teacher_or_the_fallbacks() {
    let html = common::with_locale(Language::En, || render(detail(), None));

    assert!(html.contains("Sections"), "html was {html}");
    assert!(html.contains("1 · Ana Perez"), "html was {html}");
    assert!(html.contains("No section · No teacher"), "html was {html}");
}

#[test]
fn tasks_show_the_name_new_badge_status_and_date() {
    let html = common::with_locale(Language::En, || render(detail(), None));

    assert!(html.contains("Tasks"), "html was {html}");
    assert!(html.contains("Laboratorio 1"), "html was {html}");
    assert!(html.contains("New"), "html was {html}");
    assert!(html.contains("Pending"), "html was {html}");
    assert!(html.contains("Nov 24, 12:00 PM"), "html was {html}");
    assert!(html.contains("Lectura"), "html was {html}");
}

#[test]
fn only_assignments_offer_the_detail_button() {
    let mut detail = detail();
    detail.tasks = vec![
        ActivityRow {
            id: "assign:1".into(),
            name: "Tarea".into(),
            modtype: "assign".into(),
            ..Default::default()
        },
        ActivityRow {
            id: "quiz:2".into(),
            name: "Cuestionario".into(),
            modtype: "quiz".into(),
            ..Default::default()
        },
        ActivityRow {
            id: "forum:3".into(),
            name: "Foro".into(),
            modtype: "forum".into(),
            ..Default::default()
        },
    ];

    let html = common::with_locale(Language::En, || render(detail, None));

    assert_eq!(
        html.matches(">View detail</button>").count(),
        1,
        "html was {html}"
    );
    assert!(
        html.contains("aria-label=\"View detail: Tarea\""),
        "html was {html}"
    );
}

#[test]
fn an_unknown_status_falls_back_to_no_data() {
    let html = common::with_locale(Language::En, || render(detail(), None));

    // The status and the missing due date both localize to the same note.
    assert_eq!(html.matches("No date").count(), 2, "html was {html}");
}

#[test]
fn resources_have_an_open_action() {
    let html = common::with_locale(Language::En, || render(detail(), None));

    assert!(html.contains("Resources"), "html was {html}");
    assert!(html.contains("Guia.pdf"), "html was {html}");
    assert_eq!(html.matches(">Open<").count(), 1, "html was {html}");
}

#[test]
fn grades_show_the_source_and_the_formatted_value() {
    let html = common::with_locale(Language::En, || render(detail(), None));

    assert!(html.contains("Grades"), "html was {html}");
    assert!(html.contains("Control 1"), "html was {html}");
    assert!(html.contains("banner"), "html was {html}");
    assert!(html.contains("uppercase"), "html was {html}");
    assert!(html.contains("6.5"), "html was {html}");
}

#[test]
fn schedule_rows_fall_back_on_the_title_and_the_room() {
    let html = common::with_locale(Language::En, || render(detail(), None));

    assert!(html.contains("Schedule"), "html was {html}");
    assert!(
        html.contains("Catedra · 08:30 - 09:50 · B-12"),
        "html was {html}"
    );
    assert!(
        html.contains("Class · 10:00 - 11:20 · No room"),
        "html was {html}"
    );
}

#[test]
fn empty_lists_use_their_notes() {
    let html = common::with_locale(Language::En, || render(empty_detail(), None));

    for note in [
        "No tasks recorded.",
        "No resources downloaded.",
        "No grades published.",
        "No schedule blocks.",
    ] {
        assert!(html.contains(note), "{note} missing in {html}");
    }
}

#[test]
fn a_focused_task_and_resource_are_marked_current() {
    let task = common::with_locale(Language::En, || render(detail(), Some("a1")));
    assert!(task.contains("id=\"focus-a1\""), "html was {task}");
    assert!(task.contains("aria-current=\"true\""), "html was {task}");
    assert_eq!(
        task.matches("aria-current=\"true\"").count(),
        1,
        "html was {task}"
    );
    assert!(task.contains("bg-primary/5"), "html was {task}");

    let resource = common::with_locale(Language::En, || render(detail(), Some("f1")));
    assert!(resource.contains("id=\"focus-f1\""), "html was {resource}");
    assert_eq!(
        resource.matches("aria-current=\"true\"").count(),
        1,
        "html was {resource}"
    );
}

#[test]
fn the_fallbacks_and_the_grade_follow_the_locale() {
    let html = common::with_locale(Language::Es, || render(detail(), None));

    assert!(html.contains("Secciones"), "html was {html}");
    assert!(
        html.contains("Sin sección · Sin profesor"),
        "html was {html}"
    );
    assert!(html.contains("Notas"), "html was {html}");
    assert!(html.contains("6,5"), "html was {html}");
    assert!(!html.contains("6.5"), "html was {html}");
}

#[test]
fn course_detail_route_round_trips_with_and_without_focus() {
    for focus in [None, Some("a1".to_string())] {
        let route = Route::CourseDetail {
            group_id: "g1".into(),
            focus,
        };
        let text = route.to_string();
        let parsed = Route::from_str(&text).expect("a valid route");

        assert_eq!(parsed, route, "route was {text}");
    }
}

fn topic(id: &str, name: &str) -> TopicDto {
    TopicDto {
        id: id.into(),
        name: name.into(),
    }
}

fn task_in(section: Option<&str>, id: &str, name: &str) -> ActivityRow {
    ActivityRow {
        id: id.into(),
        name: name.into(),
        section_id: section.map(str::to_string),
        ..Default::default()
    }
}

#[test]
fn groups_tasks_by_topic_and_keeps_the_orphan_last() {
    let topics = vec![
        topic("t1", "Unidad 1"),
        topic("t2", "Unidad 2"),
        topic("t3", "Unidad 3"),
    ];
    let tasks = vec![
        task_in(Some("t2"), "a", "Dos"),
        task_in(Some("t1"), "b", "Uno"),
        task_in(None, "c", "Suelta"),
        task_in(Some("missing"), "d", "Perdida"),
        task_in(Some("t2"), "e", "Dos bis"),
    ];

    let groups = group_tasks(&topics, tasks);

    let shape: Vec<(Option<&str>, Vec<&str>)> = groups
        .iter()
        .map(|g| {
            (
                g.id.as_deref(),
                g.tasks.iter().map(|t| t.name.as_str()).collect(),
            )
        })
        .collect();
    assert_eq!(
        shape,
        vec![
            (Some("t1"), vec!["Uno"]),
            (Some("t2"), vec!["Dos", "Dos bis"]),
            (None, vec!["Suelta", "Perdida"]),
        ]
    );
}

#[test]
fn tasks_render_under_their_topic_heading() {
    let mut detail = detail();
    detail.topics = vec![topic("t1", "Unidad 1")];
    detail.tasks[0].section_id = Some("t1".into());
    let html = common::with_locale(Language::En, || render(detail, None));

    assert!(
        html.contains("aria-labelledby=\"topic-t1\""),
        "html was {html}"
    );
    assert!(html.contains("Unidad 1"), "html was {html}");
    assert!(html.contains("Other tasks"), "html was {html}");
}

#[test]
fn only_pdf_and_images_offer_a_preview() {
    assert!(previewable(Some("application/pdf")));
    assert!(previewable(Some("image/png")));
    assert!(previewable(Some("image/jpeg")));
    assert!(!previewable(Some("application/zip")));
    assert!(!previewable(Some("text/html")));
    assert!(!previewable(None));
}

fn pdf(local_path: Option<&str>) -> FileRow {
    FileRow {
        id: "f1".into(),
        name: "Guia.pdf".into(),
        url: "https://example.test/guia.pdf".into(),
        mimetype: Some("application/pdf".into()),
        local_path: local_path.map(str::to_string),
        ..Default::default()
    }
}

#[tokio::test]
async fn a_downloaded_file_previews_from_disk() {
    let fake = common::FakeTransport::ok(serde_json::Value::Null);
    let api = rust_app_ui::api::Api::new(std::rc::Rc::new(fake.clone()));
    let toasts = common::FakeToasts::default();

    assert!(preview_file(&api, &toasts, &pdf(Some("C:/x/guia.pdf"))).await);

    assert_eq!(fake.last_command(), "open_downloaded");
    assert_eq!(fake.last_args(), serde_json::json!({ "fileId": "f1" }));
    assert!(toasts.items().is_empty());
}

#[tokio::test]
async fn a_remote_file_previews_in_the_app_viewer() {
    let fake = common::FakeTransport::ok(serde_json::Value::Null);
    let api = rust_app_ui::api::Api::new(std::rc::Rc::new(fake.clone()));
    let toasts = common::FakeToasts::default();

    assert!(preview_file(&api, &toasts, &pdf(None)).await);

    assert_eq!(fake.last_command(), "open_in_app");
}

#[tokio::test]
async fn a_local_copy_deleted_by_hand_warns_and_falls_back_to_the_url() {
    let fake =
        common::FakeTransport::err(serde_json::json!({ "kind": "not_found", "message": "gone" }));
    let api = rust_app_ui::api::Api::new(std::rc::Rc::new(fake.clone()));
    let toasts = common::FakeToasts::default();

    assert!(!preview_file(&api, &toasts, &pdf(Some("C:/x/guia.pdf"))).await);

    let commands: Vec<String> = fake
        .calls()
        .into_iter()
        .map(|(command, _)| command)
        .collect();
    assert_eq!(commands, ["open_downloaded", "open_in_app"]);
    assert_eq!(
        toasts.items()[0].title,
        rust_app_ui::i18n::t("errors.not_found")
    );
}

#[test]
fn a_pdf_row_offers_a_preview_and_a_zip_does_not() {
    let mut detail = detail();
    detail.resources = vec![
        pdf(None),
        FileRow {
            id: "f2".into(),
            name: "Datos.zip".into(),
            url: "https://example.test/datos.zip".into(),
            mimetype: Some("application/zip".into()),
            ..Default::default()
        },
    ];
    let html = common::with_locale(Language::En, || render(detail, None));

    assert_eq!(html.matches(">Preview<").count(), 1, "html was {html}");
    assert!(
        html.contains("aria-label=\"Preview Guia.pdf\""),
        "html was {html}"
    );
}

#[test]
fn each_task_shows_its_type_badge() {
    let mut detail = detail();
    detail.tasks = vec![
        ActivityRow {
            id: "q1".into(),
            name: "Control".into(),
            modtype: "quiz".into(),
            ..Default::default()
        },
        ActivityRow {
            id: "a1".into(),
            name: "Informe".into(),
            modtype: "assign".into(),
            ..Default::default()
        },
        ActivityRow {
            id: "w1".into(),
            name: "Taller".into(),
            modtype: "workshop".into(),
            ..Default::default()
        },
    ];

    let english = common::with_locale(Language::En, || render(detail.clone(), None));
    for badge in [">Quiz<", ">Assignment<", ">Activity<"] {
        assert!(english.contains(badge), "missing {badge}: {english}");
    }

    let spanish = common::with_locale(Language::Es, || render(detail, None));
    for badge in [">Cuestionario<", ">Tarea<"] {
        assert!(spanish.contains(badge), "missing {badge}: {spanish}");
    }
}

fn component(id: &str, parent: Option<&str>, title: &str) -> GradeComponentDto {
    GradeComponentDto {
        id: id.into(),
        parent_id: parent.map(str::to_string),
        crn: "10001".into(),
        title: title.into(),
        ..Default::default()
    }
}

#[test]
fn components_nest_under_their_parent_in_banner_order() {
    let rows = vec![
        component("p1", None, "Nota de Presentación"),
        component("c1", Some("p1"), "Evaluación 1"),
        component("c2", Some("p1"), "Evaluación 2"),
        component("p2", None, "Nota de Examen"),
    ];

    let tree = component_tree(&rows);

    assert_eq!(
        tree.iter()
            .map(|(parent, _)| parent.title.as_str())
            .collect::<Vec<_>>(),
        ["Nota de Presentación", "Nota de Examen"]
    );
    assert_eq!(
        tree[0]
            .1
            .iter()
            .map(|child| child.title.as_str())
            .collect::<Vec<_>>(),
        ["Evaluación 1", "Evaluación 2"]
    );
    assert!(tree[1].1.is_empty());
}

#[test]
fn an_orphan_child_is_shown_at_the_root() {
    let rows = vec![
        component("p1", None, "Asistencia"),
        component("c9", Some("gone"), "Suelta"),
    ];

    let tree = component_tree(&rows);

    assert_eq!(tree.len(), 2);
    assert_eq!(tree[1].0.title, "Suelta");
}

fn graded_detail() -> CourseDetailDto {
    let mut parent = component("p1", None, "Nota de Presentación");
    parent.weight = Some(70.0);
    parent.stage = Some("F".into());
    let mut child = component("c1", Some("p1"), "MTT WRITTEN");
    child.weight = Some(20.0);
    child.score = Some(1.24);
    child.max_score = Some(20.0);
    child.grade = Some(6.2);
    child.grade_text = Some("6,2".into());
    child.percentage = Some(6.2);
    let mut zero = component("c2", Some("p1"), "ETT WRITTEN");
    zero.score = Some(0.0);
    zero.max_score = Some(20.0);
    zero.grade = Some(1.0);
    zero.grade_text = Some("1,0".into());
    let pending = component("c3", Some("p1"), "VCW");
    let mut attendance = component("p0", None, "Asistencia");
    attendance.grade_text = Some("AP".into());
    attendance.must_pass = Some(true);

    let mut detail = detail();
    detail.components = vec![attendance, parent, child, zero, pending];
    detail
}

#[test]
fn the_table_shows_banner_values_as_sent() {
    let html = common::with_locale(Language::Es, || render(graded_detail(), None));

    for text in [
        "Nota de Presentación",
        "MTT WRITTEN",
        "70%",
        "1,24 / 20",
        "6,2",
        "AP",
        "Final",
        "Debe aprobar",
    ] {
        assert!(html.contains(text), "missing {text}: {html}");
    }
    assert!(html.contains("<th scope=\"col\""), "html was {html}");
}

#[test]
fn a_zero_score_shows_zero_and_an_ungraded_row_shows_a_dash() {
    let html = common::with_locale(Language::En, || render(graded_detail(), None));

    assert!(html.contains("0 / 20"), "html was {html}");
    assert!(html.contains("—"), "html was {html}");
}

#[test]
fn no_components_shows_the_empty_state() {
    let html = common::with_locale(Language::En, || render(detail(), None));
    assert!(
        html.contains("Banner has not published grade components"),
        "html was {html}"
    );
}

fn total(source: &str, value: f64) -> GradeTotalDto {
    GradeTotalDto {
        course: "Mineria de Datos".into(),
        total: Some(value),
        max_total: Some(7.0),
        source: source.into(),
    }
}

#[test]
fn the_detail_shows_banner_and_moodle_totals_apart() {
    let mut detail = detail();
    detail.totals = vec![total("banner", 6.5), total("moodle", 5.5)];

    let html = common::with_locale(Language::En, || render(detail, None));

    assert!(html.contains("Official grade"), "html was {html}");
    assert!(html.contains("Moodle total"), "html was {html}");
    assert!(html.contains("6.5 / 7.0"), "html was {html}");
    assert!(html.contains("5.5 / 7.0"), "html was {html}");
    assert!(!html.contains("6.0"), "a total was averaged: {html}");
}

#[test]
fn no_totals_renders_no_summary() {
    let html = common::with_locale(Language::En, || render(detail(), None));

    assert!(!html.contains("Official grade"), "html was {html}");
    assert!(!html.contains("Moodle total"), "html was {html}");
}
