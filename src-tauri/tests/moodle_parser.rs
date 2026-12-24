use rust_app_lib::error::AppError;
use rust_app_lib::moodle::models::AssignmentState;
use rust_app_lib::moodle::parser::{
    parse_activity_dates, parse_announcements_html, parse_assignment_html, parse_calendar_json,
    parse_course_state_json, parse_courses_json, parse_grade_overview_html, parse_news_forum_url,
};

#[test]
fn parses_eight_courses() {
    let json = include_str!("fixtures/moodle/courses.json");
    let courses = parse_courses_json(json).unwrap();
    assert_eq!(courses.len(), 8);
    assert!(
        courses
            .iter()
            .any(|c| c.fullname.contains("Minería de Datos"))
    );
}

#[test]
fn parses_course_calendar() {
    let json = include_str!("fixtures/moodle/calendar.json");
    let events = parse_calendar_json(json).unwrap();
    assert!(!events.is_empty());
    assert!(events.iter().any(|e| e.modulename == "assign"));
    assert!(events.iter().all(|e| e.timesort > 0));
    assert!(events.iter().any(|e| e.course_id > 0));
}

#[test]
fn the_course_state_lists_every_section_with_its_own_activities() {
    let json = include_str!("fixtures/moodle/course_state_821065.json");
    let sections = parse_course_state_json(json).unwrap();

    let names: Vec<_> = sections.iter().map(|s| (s.id, s.name.as_str())).collect();
    assert_eq!(names[0], (0, "General"));
    assert_eq!(names[1], (1, "Inicio"));
    assert_eq!(names[3], (3, "Unidad 2"));
    assert_eq!(names.len(), 5);

    // The section page also rendered the general section, which used to land here.
    let listed: Vec<_> = sections[3]
        .activities
        .iter()
        .filter(|activity| activity.modtype != "label")
        .map(|activity| (activity.cmid, activity.name.as_str()))
        .collect();
    assert_eq!(sections[0].activities.len(), 1);
    assert_eq!(listed.len(), 5);
    assert_eq!(listed[0], (22_232_195, "Ejercicio 2.4"));
    assert_eq!(
        sections[3].activities[1].url,
        "https://aulasvirtuales.santotomas.cl/mod/assign/view.php?id=22232195"
    );
}

#[test]
fn a_stealth_module_is_not_listed() {
    let json = include_str!("fixtures/moodle/course_state_821065.json");
    let sections = parse_course_state_json(json).unwrap();

    assert!(json.contains("19644248"));
    assert!(
        sections
            .iter()
            .flat_map(|section| &section.activities)
            .all(|activity| activity.cmid != 19_644_248)
    );
}

#[test]
fn the_course_state_decodes_escaped_names() {
    let state = serde_json::json!({
        "section": [{ "number": 2, "title": "I+D &amp; redes", "cmlist": ["7"] }],
        "cm": [{ "id": "7", "name": " Taller  &lt;1&gt; ", "module": "assign", "stealth": false }],
    });
    let raw = serde_json::json!([{ "error": false, "data": state.to_string() }]).to_string();
    let sections = parse_course_state_json(&raw).unwrap();

    assert_eq!(sections[0].name, "I+D & redes");
    assert_eq!(sections[0].activities[0].name, "Taller <1>");
    assert_eq!(sections[0].activities[0].url, "");
}

#[test]
fn a_course_state_without_its_lists_is_an_error() {
    for raw in [
        r#"[{"error":false,"data":"{}"}]"#,
        r#"[{"error":false,"data":null}]"#,
    ] {
        assert!(matches!(
            parse_course_state_json(raw),
            Err(AppError::Parse(_))
        ));
    }
    for code in ["invalidsesskey", "servicerequireslogin"] {
        let expired = format!(r#"[{{"error":true,"exception":{{"errorcode":"{code}"}}}}]"#);
        assert!(
            matches!(
                parse_course_state_json(&expired),
                Err(AppError::Unauthorized)
            ),
            "{code}"
        );
    }
}

#[test]
fn parses_assignment_state_without_submission() {
    let html = include_str!("fixtures/moodle/assign_821065_module-22053263.html");
    let assignment = parse_assignment_html(html).unwrap();
    assert!(!assignment.submitted);
    assert!(!assignment.graded);
    assert!(assignment.status_raw.contains("envíos"));
}

#[test]
fn a_draft_is_not_a_submission() {
    let html = include_str!("fixtures/moodle/assign_status_draft.html");
    let assignment = parse_assignment_html(html).unwrap();

    assert_eq!(assignment.state, AssignmentState::Draft);
    assert!(!assignment.submitted);
    assert_eq!(assignment.status_raw, "Borrador (no enviado)");
}

#[test]
fn a_graded_assignment_without_submission_keeps_the_grade() {
    let html = include_str!("fixtures/moodle/assign_status_graded.html");
    let assignment = parse_assignment_html(html).unwrap();

    assert!(!assignment.submitted);
    assert!(assignment.graded);
    assert_eq!(assignment.grade, Some(6.5));
}

#[test]
fn a_reopened_assignment_is_pending_work() {
    let html = include_str!("fixtures/moodle/assign_status_reopened.html");
    let assignment = parse_assignment_html(html).unwrap();

    assert_eq!(assignment.state, AssignmentState::Reopened);
    assert!(!assignment.submitted);
}

#[test]
fn accepts_the_old_entregado_wording() {
    let html = r#"<div class="submissionstatustable"><table><tbody>
<tr><th>Estado de la entrega</th><td>Entregado</td></tr>
</tbody></table></div>"#;
    let assignment = parse_assignment_html(html).unwrap();

    assert_eq!(assignment.state, AssignmentState::Submitted);
    assert!(assignment.submitted);
}

#[test]
fn parses_open_due_and_cutoff_dates() {
    let html = include_str!("fixtures/moodle/assign_dates.html");
    let dates = parse_activity_dates(html);
    assert!(dates.open_at.is_some());
    assert!(dates.due_at.is_some());
    assert_eq!(dates.cutoff_at, None);
}

#[test]
fn parses_forum_announcements() {
    let html = r#"<div class="forumpost"><h3>Cambio de sala</h3><div class="posting">La clase se mueve a la 505.</div></div>"#;
    let items = parse_announcements_html(html).unwrap();
    assert_eq!(items[0].title, "Cambio de sala");
    assert_eq!(items[0].body, "La clase se mueve a la 505.");
}

#[test]
fn parses_the_real_forum_discussion_list() {
    let html = include_str!("fixtures/moodle/forum_view_19644248.html");
    let items = parse_announcements_html(html).unwrap();

    assert_eq!(items.len(), 2, "items were {items:?}");
    assert!(
        items
            .iter()
            .any(|item| item.title.contains("Definición de grupos")),
        "items were {items:?}"
    );
    assert!(
        items.iter().all(|item| item
            .url
            .as_deref()
            .is_some_and(|url| url.contains("discuss.php?d="))),
        "items were {items:?}"
    );
    assert!(
        items
            .iter()
            .all(|item| item.id.is_some() && item.published_at.is_some()),
        "items were {items:?}"
    );
}

#[test]
fn finds_the_news_forum_even_when_it_is_a_button_inside_a_label() {
    // The real course has no `li.activity.modtype_forum`: the teacher put the
    // forum as a button in a label, so the module scan alone finds nothing.
    let html = include_str!("fixtures/moodle/course_821065_s3.html");

    assert_eq!(
        parse_news_forum_url(html).as_deref(),
        Some("https://aulasvirtuales.santotomas.cl/mod/forum/view.php?id=19644248")
    );
}

#[test]
fn a_course_without_a_forum_has_no_url() {
    let html = r#"<li class="activity modtype_assign"><a class="aalink" href="/mod/assign/view.php?id=1">Tarea</a></li>"#;

    assert_eq!(parse_news_forum_url(html), None);
}

#[test]
fn the_grade_overview_lists_every_course_and_skips_the_padding() {
    let html = include_str!("fixtures/moodle/grade_overview.html");
    let totals = parse_grade_overview_html(html).unwrap();

    assert_eq!(totals.len(), 8);
    let published: Vec<f64> = totals.iter().filter_map(|row| row.total).collect();
    assert_eq!(published, [85.5, 100.0, 6.2]);
    assert_eq!(totals[0].total, None, "a dash is not a grade");
    assert_eq!(
        totals[1].course,
        "Semestre Pregrado 2026 - 2 Inglés Intermedio II (IDI-00004-A0K)"
    );
}

#[test]
fn a_page_without_the_grade_overview_is_a_parse_error() {
    assert!(matches!(
        parse_grade_overview_html("<html><body></body></html>"),
        Err(AppError::Parse(_))
    ));
}

#[test]
fn the_grade_overview_names_match_the_course_list() {
    let courses = parse_courses_json(include_str!("fixtures/moodle/courses.json")).unwrap();
    let totals =
        parse_grade_overview_html(include_str!("fixtures/moodle/grade_overview.html")).unwrap();

    for row in totals {
        assert_eq!(
            courses.iter().filter(|c| c.fullname == row.course).count(),
            1,
            "{} must match one course",
            row.course
        );
    }
}

#[test]
fn login_page_is_expired_session() {
    let json =
        r#"[{"error":true,"exception":{"errorcode":"requirelogin","message":"Sesión vencida"}}]"#;
    assert!(matches!(
        parse_courses_json(json),
        Err(AppError::Unauthorized)
    ));
}
