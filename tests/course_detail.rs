#![cfg(not(target_arch = "wasm32"))]

mod common;

use std::str::FromStr;

use contracts::{
    ActivityRow, CourseDetailDto, CourseGroupDto, CourseSectionDto, FileRow, GradeComponentDto,
    GradeRow, GradeTotalDto, ScheduleRow, TopicDto,
};
use dioxus::prelude::*;
use rust_app_ui::components::component_tree;
use rust_app_ui::features::course_detail::{
    CourseDetailView, CourseTab, focus_tab, group_topics, missing_files,
};
use rust_app_ui::features::resources::DownloadState;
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
                modtype: "quiz".into(),
                status: Some("pendiente".into()),
                due_at: Some(DUE_AT),
                ..Default::default()
            },
            ActivityRow {
                id: "a2".into(),
                name: "Lectura".into(),
                modtype: "quiz".into(),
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
fn DetailHarness(detail: CourseDetailDto, tab: CourseTab, focus: Option<String>) -> Element {
    rsx! {
        CourseDetailView {
            detail,
            tab,
            focus,
            on_tab: |_| {},
            on_open: |_| {},
            on_open_file: |_| {},
            on_download: |_| {},
        }
    }
}

fn render(detail: CourseDetailDto, tab: CourseTab) -> String {
    dioxus_ssr::render_element(rsx! {
        DetailHarness { detail, tab, focus: None }
    })
}

/// The tab the link opens, with its row marked.
fn render_focused(detail: CourseDetailDto, focus: &str) -> String {
    let tab = focus_tab(&detail, Some(focus));

    dioxus_ssr::render_element(rsx! {
        DetailHarness { detail, tab, focus: Some(focus.to_string()) }
    })
}

#[test]
fn the_header_shows_the_code_the_section_and_the_teacher() {
    let html = common::with_locale(Language::En, || render(detail(), CourseTab::Tasks));

    assert!(html.contains("IGR-001 · 1 · Ana Perez"), "html was {html}");
    assert!(
        html.contains("aria-label=\"You are in\""),
        "html was {html}"
    );
}

#[test]
fn the_tabs_count_what_they_hold() {
    let mut detail = detail();
    detail.tasks.push(ActivityRow {
        id: "p1".into(),
        name: "Bienvenida".into(),
        modtype: "page".into(),
        ..Default::default()
    });
    let html = common::with_locale(Language::En, || render(detail, CourseTab::Tasks));

    assert_eq!(html.matches("aria-pressed").count(), 5, "html was {html}");
    assert!(html.contains(">Contents<"), "html was {html}");
    assert!(
        !html.contains("Bienvenida"),
        "the material has its own tab: {html}"
    );
}

#[test]
fn tasks_show_the_name_new_badge_status_and_date() {
    let html = common::with_locale(Language::En, || render(detail(), CourseTab::Tasks));

    assert!(html.contains("Laboratorio 1"), "html was {html}");
    assert!(html.contains(">New<"), "html was {html}");
    assert!(html.contains(">Pending<"), "html was {html}");
    assert!(html.contains("Nov 24, 12:00"), "html was {html}");
    assert!(html.contains("Lectura"), "html was {html}");
}

#[test]
fn what_is_not_an_assignment_opens_on_moodle() {
    let row = |id: &str, modtype: &str| ActivityRow {
        id: id.into(),
        name: id.into(),
        modtype: modtype.into(),
        url: Some("https://example.test/mod".into()),
        ..Default::default()
    };
    let mut detail = detail();
    detail.tasks = vec![row("assign:1", "assign"), row("quiz:2", "quiz")];

    let html = common::with_locale(Language::En, || render(detail, CourseTab::Tasks));

    assert_eq!(
        html.matches("title=\"Open in Moodle\"").count(),
        1,
        "html was {html}"
    );
}

#[test]
fn an_unknown_status_falls_back_to_no_data() {
    let html = common::with_locale(Language::En, || render(detail(), CourseTab::Tasks));

    // The group of the status and the missing due date share the same note.
    assert_eq!(html.matches("No date").count(), 2, "html was {html}");
}

#[test]
fn a_file_offers_its_download_until_it_has_a_copy() {
    let mut detail = detail();
    detail.resources.push(FileRow {
        id: "f2".into(),
        name: "Datos.zip".into(),
        size: Some(1024),
        local_path: Some("C:/x/datos.zip".into()),
        ..Default::default()
    });
    let html = common::with_locale(Language::En, || render(detail, CourseTab::Resources));

    assert!(html.contains("Guia.pdf"), "html was {html}");
    assert!(html.contains("2 files · "), "html was {html}");
    assert_eq!(html.matches(">Download<").count(), 1, "html was {html}");
    assert_eq!(html.matches(">Open file<").count(), 1, "html was {html}");
    assert_eq!(html.matches(">Download all<").count(), 1, "html was {html}");
}

#[test]
fn download_all_skips_what_is_stored_or_on_its_way() {
    let file = |id: &str, local: Option<&str>| FileRow {
        id: id.into(),
        local_path: local.map(str::to_string),
        ..Default::default()
    };
    let files = [
        file("stored", Some("C:/x/a.pdf")),
        file("queued", None),
        file("failed", None),
        file("new", None),
    ];
    let states = [
        ("queued".to_string(), DownloadState::Queued),
        ("failed".to_string(), DownloadState::Failed),
    ];

    assert_eq!(missing_files(&files, &states), ["failed", "new"]);
}

#[test]
fn grades_show_the_source_and_the_formatted_value() {
    let html = common::with_locale(Language::En, || render(detail(), CourseTab::Grades));

    assert!(html.contains("Grades"), "html was {html}");
    assert!(html.contains("Control 1"), "html was {html}");
    assert!(html.contains("banner"), "html was {html}");
    assert!(html.contains("capitalize"), "html was {html}");
    assert!(html.contains("6.5"), "html was {html}");
}

#[test]
fn a_class_shows_its_day_its_hours_and_its_room() {
    let mut detail = detail();
    detail.schedule[0].day_of_week = Some(2);
    let html = common::with_locale(Language::En, || render(detail, CourseTab::Schedule));

    assert!(html.contains(">Tuesday<"), "html was {html}");
    assert!(html.contains("08:30 – 09:50"), "html was {html}");
    assert!(html.contains("B-12"), "html was {html}");
    assert!(html.contains(">Class<"), "html was {html}");
    assert!(html.contains("No room"), "html was {html}");
}

#[test]
fn empty_tabs_use_their_notes() {
    for (tab, note) in [
        (CourseTab::Tasks, "No tasks recorded."),
        (CourseTab::Contents, "No contents in the virtual classroom."),
        (CourseTab::Resources, "No resources."),
        (CourseTab::Grades, "No grades published."),
        (CourseTab::Schedule, "No schedule blocks."),
    ] {
        let html = common::with_locale(Language::En, || render(empty_detail(), tab));
        assert!(html.contains(note), "{note} missing in {html}");
    }
}

#[test]
fn a_link_opens_the_tab_that_holds_its_row() {
    let mut detail = detail();
    detail.tasks.push(ActivityRow {
        id: "p1".into(),
        modtype: "page".into(),
        ..Default::default()
    });

    assert_eq!(focus_tab(&detail, None), CourseTab::Tasks);
    assert_eq!(focus_tab(&detail, Some("a1")), CourseTab::Tasks);
    assert_eq!(focus_tab(&detail, Some("p1")), CourseTab::Contents);
    assert_eq!(focus_tab(&detail, Some("f1")), CourseTab::Resources);
    assert_eq!(focus_tab(&detail, Some("gone")), CourseTab::Tasks);
}

#[test]
fn a_focused_task_and_resource_are_marked_current() {
    let task = common::with_locale(Language::En, || render_focused(detail(), "a1"));
    assert!(task.contains("id=\"focus-a1\""), "html was {task}");
    assert!(task.contains("aria-current=\"true\""), "html was {task}");
    assert_eq!(
        task.matches("aria-current=\"true\"").count(),
        1,
        "html was {task}"
    );
    assert!(task.contains("bg-link/10"), "html was {task}");

    let resource = common::with_locale(Language::En, || render_focused(detail(), "f1"));
    assert!(resource.contains("id=\"focus-f1\""), "html was {resource}");
    assert_eq!(
        resource.matches("aria-current=\"true\"").count(),
        1,
        "html was {resource}"
    );
}

#[test]
fn the_tabs_and_the_grade_follow_the_locale() {
    let html = common::with_locale(Language::Es, || render(detail(), CourseTab::Grades));

    assert!(html.contains(">Contenidos<"), "html was {html}");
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
fn groups_contents_by_topic_and_keeps_the_orphan_last() {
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

    let groups = group_topics(&topics, tasks);

    let shape: Vec<(Option<&str>, Vec<&str>)> = groups
        .iter()
        .map(|g| {
            (
                g.id.as_deref(),
                g.items.iter().map(|t| t.name.as_str()).collect(),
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
fn contents_render_under_their_topic() {
    let mut detail = detail();
    detail.topics = vec![topic("t1", "Unidad 1")];
    detail.tasks = vec![
        task_in(Some("t1"), "p1", "Lectura"),
        task_in(None, "p2", "Foro"),
    ];
    let html = common::with_locale(Language::En, || render(detail, CourseTab::Contents));

    assert!(html.contains("Unidad 1"), "html was {html}");
    assert!(html.contains("Other contents"), "html was {html}");
}

#[test]
fn each_activity_says_what_it_is() {
    let row = |id: &str, modtype: &str| ActivityRow {
        id: id.into(),
        name: id.into(),
        modtype: modtype.into(),
        ..Default::default()
    };
    let mut detail = detail();
    detail.tasks = vec![row("q1", "quiz"), row("a1", "assign")];
    let tasks = common::with_locale(Language::Es, || render(detail.clone(), CourseTab::Tasks));
    for kind in [">Cuestionario<", ">Tarea<"] {
        assert!(tasks.contains(kind), "missing {kind}: {tasks}");
    }

    detail.tasks = vec![row("w1", "workshop"), row("u1", "url"), row("f1", "forum")];
    let contents = common::with_locale(Language::En, || render(detail, CourseTab::Contents));
    for kind in [">Activity<", ">Link<", ">Forum<"] {
        assert!(contents.contains(kind), "missing {kind}: {contents}");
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
    let html = common::with_locale(Language::Es, || render(graded_detail(), CourseTab::Grades));

    for text in [
        "Nota de Presentación",
        "MTT WRITTEN",
        "70%",
        "1,24 / 20",
        "6,2",
        "AP",
        "Debe aprobar",
    ] {
        assert!(html.contains(text), "missing {text}: {html}");
    }
    assert!(html.contains("<th scope=\"col\""), "html was {html}");
}

#[test]
fn a_zero_score_shows_zero_and_an_ungraded_row_shows_a_dash() {
    let html = common::with_locale(Language::En, || render(graded_detail(), CourseTab::Grades));

    assert!(html.contains("0 / 20"), "html was {html}");
    assert!(html.contains("—"), "html was {html}");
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

    let html = common::with_locale(Language::En, || render(detail, CourseTab::Grades));

    assert!(html.contains("Official grade"), "html was {html}");
    assert!(html.contains("Moodle total"), "html was {html}");
    assert!(html.contains("6.5 / 7.0"), "html was {html}");
    assert!(html.contains("5.5 / 7.0"), "html was {html}");
    assert!(!html.contains("6.0"), "a total was averaged: {html}");
}

#[test]
fn an_unpublished_grade_adds_no_row() {
    let mut detail = detail();
    detail.grades[0].grade = None;
    detail.totals = vec![GradeTotalDto {
        total: None,
        ..total("banner", 0.0)
    }];

    let html = common::with_locale(Language::En, || render(detail, CourseTab::Grades));

    assert!(!html.contains("Control 1"), "html was {html}");
    assert_eq!(html.matches("Not published").count(), 1, "html was {html}");
}

#[test]
fn no_totals_renders_no_summary() {
    let html = common::with_locale(Language::En, || render(detail(), CourseTab::Grades));

    assert!(!html.contains("Official grade"), "html was {html}");
    assert!(!html.contains("Moodle total"), "html was {html}");
}
