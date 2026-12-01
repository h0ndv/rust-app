use rust_app_lib::moodle::assign::parse_assignment_view;
use rust_app_lib::moodle::models::AssignmentState;

#[test]
fn parses_a_new_assignment_with_files_and_comments() {
    let view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_22131066.html")).unwrap();

    assert_eq!(view.state, AssignmentState::New);
    assert!(view.can_edit);
    assert!(!view.group_submission);
    assert!(view.description_html.contains("Actividad 1.4"));
    assert!(
        view.attachments
            .iter()
            .any(|file| file.name.contains("Pauta"))
    );
    assert!(view.comment_target.is_some());
    let target = view.comment_target.as_ref().unwrap();
    assert_eq!(target.itemid, "1");
    assert_eq!(target.area, "submission_comments");
    assert_eq!(target.component, "assignsubmission_comments");
    assert!(view.open_at.is_some());
    assert_eq!(view.due_at, None);
}

#[test]
fn parses_a_submitted_but_editable_assignment() {
    let view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_21944364.html")).unwrap();

    assert_eq!(view.state, AssignmentState::Submitted);
    assert!(view.can_edit);
    assert!(!view.graded);
    assert_eq!(view.grade, None);
    assert_eq!(view.submitted_files.len(), 1);
    assert!(view.due_at.is_some());
}

#[test]
fn a_past_due_date_does_not_remove_the_edit_form() {
    let view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_20191231.html")).unwrap();

    assert!(view.can_edit);
    assert!(view.due_at.is_some());
}

#[test]
fn parses_a_read_only_submitted_assignment() {
    let view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_22129294.html")).unwrap();

    assert_eq!(view.state, AssignmentState::Submitted);
    assert!(!view.can_edit);
}

#[test]
fn parses_a_grade_without_a_submission() {
    let view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_21932246.html")).unwrap();

    assert_eq!(view.state, AssignmentState::New);
    assert!(view.graded);
    assert_eq!(view.grade, Some(6.5));
    let feedback = view.feedback_html.as_deref().unwrap_or("");
    assert!(feedback.contains("observaciones"));
    assert_eq!(feedback.matches("observaciones").count(), 1);
}

#[test]
fn parses_a_submitted_and_graded_assignment() {
    let view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_22042887.html")).unwrap();

    assert_eq!(view.state, AssignmentState::Submitted);
    assert!(view.graded);
    assert_eq!(view.grade, Some(5.0));
    assert!(!view.submitted_files.is_empty());
    let feedback = view.feedback_html.as_deref().unwrap_or("");
    assert_eq!(feedback.matches("observaciones").count(), 1);
}

#[test]
fn parses_the_group_row() {
    let view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_group.html")).unwrap();

    assert!(view.group_submission);
}

#[test]
fn a_closed_page_is_closed() {
    let view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_closed.html")).unwrap();

    assert_eq!(view.state, AssignmentState::Closed);
    assert!(!view.can_edit);
    assert!(view.notice.as_deref().unwrap_or("").contains("cerrada"));
}

#[test]
fn an_unrelated_alert_does_not_close_the_assignment() {
    let view = parse_assignment_view(include_str!(
        "fixtures/moodle/assign_view_unrelated_alert.html"
    ))
    .unwrap();

    assert_eq!(view.state, AssignmentState::New);
    assert_eq!(view.notice, None);
}

#[test]
fn parses_a_not_open_assignment() {
    let view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_not_open.html")).unwrap();

    assert_eq!(view.state, AssignmentState::NotOpen);
    assert!(view.notice.is_some());
    assert!(
        view.notice
            .as_deref()
            .unwrap_or("")
            .contains("no está abierta")
    );
    assert!(!view.can_edit);
}

#[test]
fn a_closed_notice_does_not_override_a_submitted_status() {
    let view = parse_assignment_view(
        r#"<html><body><div role="main">
        <div class="submissionstatustable"><table><tr>
        <th>Estado de la entrega</th><td>Enviado para calificar</td></tr></table></div>
        <div class="alert alert-info">No se aceptan más envíos.</div>
        </div></body></html>"#,
    )
    .unwrap();

    assert_eq!(
        view.state,
        AssignmentState::Submitted,
        "the status row outranks the notice"
    );
    assert!(view.notice.is_some(), "the notice still travels");
}

#[test]
fn an_unknown_status_is_unknown_not_an_error() {
    let view = parse_assignment_view(
        r#"<div class="submissionstatustable"><table><tr>
        <th>Estado de la entrega</th><td>Estado raro</td></tr></table></div>"#,
    )
    .unwrap();

    assert_eq!(view.state, AssignmentState::Unknown);
}
