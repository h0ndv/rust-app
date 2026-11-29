use rust_app_lib::banner::parser::{
    merge_components, parse_components_response, parse_courses_response, parse_decimal,
    parse_gpa_response, parse_options_response,
};
use rust_app_lib::error::AppError;

#[test]
fn parses_term_grades() {
    let json = include_str!("fixtures/banner/courses.json");
    let grades = parse_courses_response(json).unwrap();

    assert_eq!(grades.len(), 8);
    assert!(grades.iter().all(|g| !g.crn.is_empty()));
    assert!(
        grades
            .iter()
            .any(|g| g.crn == "30061" && g.section == "00G")
    );
    assert!(
        grades
            .iter()
            .any(|g| g.subject == "IGR" && g.number == "00167"),
        "Minería de Datos appears in lecture and lab"
    );
    // Today no grade is published: all fields arrive null.
    assert!(grades.iter().all(|g| g.final_grade.is_none()));
}

#[test]
fn reads_published_and_pending_grade() {
    let json = r#"{"success":true,"data":[
        {"subjectCode":"IGR","courseNumber":"00167","courseReferenceNumber":"30061",
         "section":"00G","courseTitle":"Minería De Datos","finalGrade":"6,5",
         "midtermGrade":null,"historyFinalGrade":null,"calculatedFinalGrade":null,
         "termCode":"202620","termDescription":"Semestre Pregrado 2026 - 2","levelCode":"02"},
        {"subjectCode":"IGR","courseNumber":"00167","courseReferenceNumber":"30060",
         "section":"A0C","courseTitle":"Minería De Datos","finalGrade":null,
         "midtermGrade":"5,8","historyFinalGrade":null,"calculatedFinalGrade":null,
         "termCode":"202620","termDescription":"Semestre Pregrado 2026 - 2","levelCode":"02"}
    ]}"#;

    let grades = parse_courses_response(json).unwrap();
    assert_eq!(grades[0].final_grade.as_deref(), Some("6,5"));
    assert!(grades.iter().any(|g| g.final_grade.is_none()));
    assert_eq!(grades[1].midterm_grade.as_deref(), Some("5,8"));
}

#[test]
fn sso_html_is_unauthorized() {
    let html = "<!DOCTYPE html><html><head><title>Redirecting</title><meta name=\"PageID\" content=\"BssoInterrupt\"></head></html>";
    assert!(matches!(
        parse_courses_response(html),
        Err(AppError::Unauthorized)
    ));
}

#[test]
fn response_without_data_is_parse_error() {
    assert!(matches!(
        parse_courses_response(r#"{"success":false,"message":"sesión"}"#),
        Err(AppError::Parse(_))
    ));
}

#[test]
fn parses_periods() {
    let json = include_str!("fixtures/banner/terms.json");
    let terms = parse_options_response(json).unwrap();

    assert!(terms.len() >= 6);
    assert_eq!(terms[0].code, "-1");
    assert!(terms.iter().any(|t| t.code == "202620"));
    assert!(terms.iter().all(|t| !t.description.is_empty()));
}

#[test]
fn parses_levels_and_study_paths() {
    let levels = parse_options_response(include_str!("fixtures/banner/level.json")).unwrap();
    assert_eq!(levels[0].code, "02");
    assert_eq!(levels[0].description, "Profesional");

    let paths = parse_options_response(include_str!("fixtures/banner/study_path.json")).unwrap();
    assert!(paths.iter().any(|p| p.code == "-2"));
}

#[test]
fn parses_term_gpa() {
    let json = include_str!("fixtures/banner/gpa.json");
    let gpa = parse_gpa_response(json).unwrap();

    // With no published grades, the GPA arrives null but the object exists.
    assert!(gpa.selected_term.is_none());
    assert!(gpa.cumulative.is_none());
}

#[test]
fn reads_numeric_gpa() {
    let json = r#"{"selectedTerm":{"gpa":5.42},"cumulative":{"gpa":5.11}}"#;
    let gpa = parse_gpa_response(json).unwrap();
    assert_eq!(gpa.selected_term, Some(5.42));
    assert_eq!(gpa.cumulative, Some(5.11));
}

#[test]
fn decimals_accept_comma_dot_percent_and_zero() {
    assert_eq!(parse_decimal("6,33"), Some(6.33));
    assert_eq!(parse_decimal("6.5"), Some(6.5));
    assert_eq!(parse_decimal("30%"), Some(30.0));
    assert_eq!(parse_decimal("0"), Some(0.0));
    for empty in ["", "-", "—", "  ", "AP", "NaN"] {
        assert_eq!(parse_decimal(empty), None, "text was {empty:?}");
    }
}

#[test]
fn reads_the_top_level_components() {
    let rows =
        parse_components_response(include_str!("fixtures/banner/components.json"), None).unwrap();

    assert_eq!(
        rows.iter().map(|row| row.code.as_str()).collect::<Vec<_>>(),
        ["ATTRGRD", "CPR", "NEX"]
    );
    assert_eq!(
        rows.iter().map(|row| row.position).collect::<Vec<_>>(),
        [0, 1, 2]
    );

    let attendance = &rows[0];
    assert_eq!(attendance.id, "100");
    assert_eq!(attendance.parent_id, None);
    assert_eq!(attendance.grade, None);
    assert_eq!(attendance.grade_text.as_deref(), Some("AP"));
    assert_eq!(attendance.percentage, Some(90.5));
    assert_eq!(attendance.must_pass, Some(true));
    assert_eq!(attendance.stage.as_deref(), Some("F"));
    assert_eq!(attendance.weight, Some(0.0));

    let presentation = &rows[1];
    assert_eq!(presentation.title, "Nota de Presentación");
    assert!(presentation.has_children);
    assert_eq!(presentation.weight, Some(70.0));
    assert_eq!(presentation.score, Some(5.8));
    assert_eq!(presentation.max_score, Some(100.0));
    assert_eq!(presentation.grade, Some(5.8));
    assert_eq!(presentation.grade_text.as_deref(), Some("5,8"));
}

#[test]
fn children_point_at_their_parent_and_keep_a_zero_score() {
    let rows = parse_components_response(
        include_str!("fixtures/banner/sub_components.json"),
        Some("101"),
    )
    .unwrap();

    assert_eq!(rows.len(), 6);
    assert!(
        rows.iter()
            .all(|row| row.parent_id.as_deref() == Some("101"))
    );
    assert!(rows.iter().all(|row| row.id.starts_with("101:")));
    assert!(rows.iter().all(|row| !row.has_children));

    let written = rows.iter().find(|row| row.title == "ETT WRITTEN").unwrap();
    assert_eq!(written.score, Some(0.0));
    assert_eq!(written.max_score, Some(20.0));
    assert_eq!(written.grade, Some(1.0));
    assert_eq!(written.percentage, Some(0.0));
    assert_eq!(written.stage, None);
}

#[test]
fn an_ungraded_component_keeps_its_weight_and_has_no_grade() {
    let rows = parse_components_response(
        include_str!("fixtures/banner/components_ungraded.json"),
        None,
    )
    .unwrap();
    let exam = rows.iter().find(|row| row.code == "NEX").unwrap();

    assert_eq!(exam.weight, Some(30.0));
    assert_eq!(exam.score, None);
    assert_eq!(exam.grade, None);
    assert_eq!(exam.grade_text, None);
    assert_eq!(exam.percentage, None);

    let vcw = parse_components_response(
        include_str!("fixtures/banner/sub_components.json"),
        Some("101"),
    )
    .unwrap()
    .into_iter()
    .find(|row| row.title == "VCW")
    .unwrap();
    assert_eq!(vcw.grade, None);
    assert_eq!(vcw.score, None);
}

#[test]
fn the_sso_page_is_not_a_component_list() {
    assert!(matches!(
        parse_components_response("<!DOCTYPE html><html></html>", None),
        Err(AppError::Unauthorized)
    ));
    assert!(matches!(
        parse_components_response(r#"{"success": false}"#, None),
        Err(AppError::Parse(_))
    ));
}

#[test]
fn course_rows_say_whether_they_have_components() {
    let rows = parse_courses_response(include_str!("fixtures/banner/courses.json")).unwrap();
    assert!(rows.iter().all(|row| row.has_component));

    let without = parse_courses_response(
        r#"{"success": true, "data": [{"courseReferenceNumber": "1", "hasComponent": "N"}]}"#,
    )
    .unwrap();
    assert!(!without[0].has_component);
}

#[test]
fn children_follow_their_parent_and_positions_run_in_that_order() {
    let parents =
        parse_components_response(include_str!("fixtures/banner/components.json"), None).unwrap();
    let children = parse_components_response(
        include_str!("fixtures/banner/sub_components.json"),
        Some("101"),
    )
    .unwrap();

    let rows = merge_components(parents, vec![("101".to_string(), children)]);

    let codes: Vec<&str> = rows.iter().map(|row| row.code.as_str()).collect();
    assert_eq!(
        codes,
        ["ATTRGRD", "CPR", "1", "2", "3", "4", "5", "6", "NEX"]
    );
    assert_eq!(
        rows.iter().map(|row| row.position).collect::<Vec<_>>(),
        (0..9).collect::<Vec<i64>>()
    );
}

#[test]
fn children_of_an_unknown_parent_are_kept_at_the_end() {
    let parents =
        parse_components_response(include_str!("fixtures/banner/components.json"), None).unwrap();
    let children = parse_components_response(
        include_str!("fixtures/banner/sub_components.json"),
        Some("999"),
    )
    .unwrap();

    let rows = merge_components(parents, vec![("999".to_string(), children)]);

    assert_eq!(rows.len(), 9);
    assert_eq!(rows.last().unwrap().parent_id.as_deref(), Some("999"));
}
