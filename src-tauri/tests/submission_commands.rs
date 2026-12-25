//! The command layer is exercised through its pure DTO mapper and its wire
//! shapes: no test here builds a Tauri app or opens a socket.

use rust_app_lib::commands::dto::{SubmissionCommentDto, SubmissionFormDto, SubmissionState};
use rust_app_lib::commands::{
    DeleteResultDto, PickResultDto, StartResultDto, TaskContextRow, UploadResultDto, detail_dto,
    local_detail,
};
use rust_app_lib::moodle::assign::{parse_assignment_view, parse_submission_form};
use rust_app_lib::moodle::models::AssignmentState;
use rust_app_lib::submission::form_dto;

fn context() -> TaskContextRow {
    TaskContextRow {
        id: "assign:21932246".into(),
        cmid: Some(21932246),
        title: "Actividad".into(),
        modtype: "assign".into(),
        group_id: Some("g1".into()),
        group_name: Some("Mineria de Datos".into()),
        course_fullname: "Mineria de Datos (IGR-00167-00G)".into(),
        course_section: Some("00G".into()),
        course_shortname: Some("30061.202620".into()),
        course_teacher: Some("Docente".into()),
        ..Default::default()
    }
}

#[test]
fn a_graded_view_becomes_a_detail_with_grade_and_feedback() {
    let context = TaskContextRow {
        id: "assign:21932246".into(),
        cmid: Some(21932246),
        title: "Actividad".into(),
        modtype: "assign".into(),
        group_id: Some("g1".into()),
        group_name: Some("Mineria de Datos".into()),
        course_fullname: "Mineria de Datos (IGR-00167-00G)".into(),
        course_section: Some("00G".into()),
        course_shortname: Some("30061.202620".into()),
        course_teacher: Some("Docente".into()),
        url: Some("https://example.test/mod/assign/view.php?id=21932246".into()),
        ..Default::default()
    };
    let view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_21932246.html")).unwrap();

    let detail = detail_dto(&context, &view, None, Vec::new(), Vec::new());

    assert!(detail.graded);
    assert_eq!(detail.url, context.url);
    assert_eq!(detail.grade, Some(6.5));
    assert!(detail.grading.is_some());
    assert!(detail.form.is_none());
}

#[test]
fn a_detail_without_an_edit_form_is_read_only() {
    let view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_21932246.html")).unwrap();

    let detail = detail_dto(&context(), &view, None, Vec::new(), Vec::new());

    assert!(!view.can_edit, "the fixture offers no edit action");
    assert!(!detail.submission.can_edit);
}

#[test]
fn the_detail_sanitizes_feedback_and_puts_the_notice_first() {
    let mut view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_21932246.html")).unwrap();
    view.feedback_html = Some(
        r#"<p>Bien</p><script>alert(1)</script><a href="https://evil.test">enlace</a>"#.into(),
    );
    view.notice = Some("La entrega está cerrada".into());

    let detail = detail_dto(
        &context(),
        &view,
        None,
        Vec::new(),
        vec!["comentarios no disponibles".into()],
    );

    let feedback = detail
        .grading
        .expect("a graded view has a grading block")
        .feedback_html
        .expect("the feedback travels to the detail");
    assert!(!feedback.contains("script"), "kept a script: {feedback}");
    assert!(
        !feedback.contains("href"),
        "kept a link attribute: {feedback}"
    );
    assert!(feedback.contains("Bien"));
    assert_eq!(detail.warnings[0], "La entrega está cerrada");
    assert_eq!(detail.warnings[1], "comentarios no disponibles");
}

#[test]
fn a_submitted_view_carries_its_state_and_files() {
    let view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_21944364.html")).unwrap();

    let detail = detail_dto(&context(), &view, None, Vec::new(), Vec::new());

    assert_eq!(detail.submission.state, SubmissionState::Submitted);
    assert_eq!(detail.submission.files.len(), 1);
    assert_eq!(detail.submission.files[0].name, "entrega.pdf");
}

#[test]
fn a_preview_form_edits_but_has_no_session() {
    let view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_22131066.html")).unwrap();
    let edit = parse_submission_form(include_str!("fixtures/moodle/assign_edit_22131066.html"))
        .unwrap()
        .expect("the fixture carries an edit form");

    let form = form_dto(&edit, &view);
    assert!(form.session_id.is_empty());
    assert_eq!(form.expires_at, 0);
    assert_eq!(form.max_files, Some(10));

    let detail = detail_dto(&context(), &view, Some(&form), Vec::new(), Vec::new());
    assert!(detail.submission.can_edit);
    let preview = detail.form.expect("the detail carries the form");
    assert!(preview.session_id.is_empty());
    assert_eq!(preview.expires_at, 0);
    assert!(!detail.warnings.iter().any(|warning| warning.is_empty()));
}

#[test]
fn a_detail_sanitizes_comment_markup() {
    let view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_21932246.html")).unwrap();
    let comments = vec![SubmissionCommentDto {
        id: "7".into(),
        content: r#"<p>Hola</p><script>alert(1)</script><a href="https://evil.test">x</a>"#.into(),
        time: None,
    }];

    let detail = detail_dto(&context(), &view, None, comments, Vec::new());

    let content = &detail.submission.comments[0].content;
    assert!(!content.contains("script"), "kept a script: {content}");
    assert!(!content.contains("href"), "kept a link: {content}");
    assert!(content.contains("Hola"));
}

#[test]
fn an_unreadable_live_state_falls_back_to_the_local_row() {
    let mut view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_21932246.html")).unwrap();
    view.state = AssignmentState::Unknown;

    let mut context = context();
    context.submitted = Some(true);
    context.graded = Some(true);
    context.grade = Some(4.0);
    context.due_at = Some(99);

    let detail = detail_dto(&context, &view, None, Vec::new(), Vec::new());

    assert!(detail.submitted);
    assert!(detail.graded);
    assert_eq!(detail.grade, Some(4.0));
    assert_eq!(detail.due_at, Some(99));
    assert_eq!(detail.submission.state, SubmissionState::Unknown);
}

#[test]
fn a_live_ungraded_page_clears_an_old_grade() {
    let mut view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_21932246.html")).unwrap();
    view.graded = false;
    view.grade = None;
    view.grading_status = "Sin calificar".into();
    view.feedback_html = None;

    let mut context = context();
    context.graded = Some(true);
    context.grade = Some(6.5);

    let detail = detail_dto(&context, &view, None, Vec::new(), Vec::new());

    assert!(!detail.graded);
    assert_eq!(detail.grade, None);
    assert!(detail.grading.is_none());
}

#[test]
fn a_local_detail_is_the_offline_fallback() {
    let base = context();
    let local = TaskContextRow {
        description: "<p>Hola</p><script>x</script>".into(),
        submitted: Some(true),
        graded: Some(true),
        grade: Some(5.5),
        open_at: Some(10),
        due_at: Some(20),
        cutoff_at: Some(30),
        status: Some("graded".into()),
        ..base.clone()
    };

    let detail = local_detail(&local, vec!["live_unavailable".into()]);

    assert!(
        !detail.description_html.contains("script"),
        "kept a script: {}",
        detail.description_html
    );
    assert!(detail.description_html.contains("Hola"));
    assert_eq!(detail.submission.state, SubmissionState::Graded);
    assert!(
        !detail.submission.can_edit,
        "the offline detail has no editor"
    );
    assert!(!detail.submission.group_submission);
    assert!(detail.submission.files.is_empty());
    assert!(detail.submission.online_text.is_none());
    assert!(detail.submission.comments.is_empty());
    assert!(!detail.submission.comment_enabled);
    assert!(detail.form.is_none());
    assert!(detail.attachments.is_empty());
    assert!(detail.submitted);
    assert!(detail.graded);
    assert_eq!(detail.grade, Some(5.5));
    assert_eq!(detail.open_at, Some(10));
    assert_eq!(detail.due_at, Some(20));
    assert_eq!(detail.cutoff_at, Some(30));
    assert_eq!(detail.course.group_id, "g1");
    assert_eq!(
        detail
            .grading
            .expect("a graded local row has a grading block")
            .grade,
        Some(5.5)
    );
    assert_eq!(detail.warnings, vec!["live_unavailable".to_string()]);

    let submitted = local_detail(
        &TaskContextRow {
            submitted: Some(true),
            graded: Some(false),
            grade: None,
            ..base.clone()
        },
        Vec::new(),
    );
    assert_eq!(submitted.submission.state, SubmissionState::Submitted);
    assert!(submitted.grading.is_none());

    let pending = local_detail(&base, Vec::new());
    let described = local_detail(
        &TaskContextRow {
            description: "Uno\nDos".into(),
            ..base.clone()
        },
        Vec::new(),
    );
    assert_eq!(described.description_html, "<p>Uno</p><p>Dos</p>");
    assert_eq!(pending.submission.state, SubmissionState::Unknown);
    assert!(!pending.submitted);
    assert!(!pending.graded);
}

#[test]
fn a_detail_without_a_preview_form_keeps_the_edit_warning() {
    let mut view =
        parse_assignment_view(include_str!("fixtures/moodle/assign_view_22131066.html")).unwrap();
    // A form that could not be read leaves the page read-only, which is what
    // the command does through `edit_form_for`.
    view.can_edit = false;

    let detail = detail_dto(
        &context(),
        &view,
        None,
        Vec::new(),
        vec!["edit_form_unavailable".into()],
    );

    assert!(!detail.submission.can_edit);
    assert!(detail.form.is_none());
    assert_eq!(detail.warnings, vec!["edit_form_unavailable".to_string()]);
}

#[test]
fn a_refusal_arrives_as_a_code_and_a_none_payload() {
    let refusal = StartResultDto {
        code: Some("closed".into()),
        message: Some("the assignment is closed".into()),
        form: None,
        draft: None,
    };
    let json = serde_json::to_value(&refusal).unwrap();
    assert_eq!(json["code"], "closed");
    assert!(json.get("message").is_some());
    assert!(json["form"].is_null());

    let success = StartResultDto {
        form: Some(SubmissionFormDto::default()),
        ..Default::default()
    };
    let json = serde_json::to_value(&success).unwrap();
    assert!(json["code"].is_null());
    assert!(json["form"].is_object());

    let upload = UploadResultDto {
        code: Some("file_too_large".into()),
        ..Default::default()
    };
    let json = serde_json::to_value(&upload).unwrap();
    assert_eq!(json["code"], "file_too_large");
    assert!(json.get("message").is_some());
    assert!(json["file"].is_null());

    let delete = DeleteResultDto {
        code: Some("file_not_found".into()),
        ..Default::default()
    };
    let json = serde_json::to_value(&delete).unwrap();
    assert_eq!(json["code"], "file_not_found");
    assert_eq!(json["files"], serde_json::json!([]));

    let pick = PickResultDto {
        code: Some("session_expired".into()),
        files: Vec::new(),
        skipped: 0,
        ..Default::default()
    };
    let json = serde_json::to_value(&pick).unwrap();
    assert_eq!(json["code"], "session_expired");
    assert_eq!(json["files"], serde_json::json!([]));
    assert_eq!(json["skipped"], 0);

    let pick = PickResultDto {
        files: Vec::new(),
        skipped: 2,
        ..Default::default()
    };
    let json = serde_json::to_value(&pick).unwrap();
    assert_eq!(json["skipped"], 2);
}
