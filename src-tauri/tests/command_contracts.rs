use rust_app_lib::commands::dto::{
    DashboardDto, GradesDto, NewsKind, ResourceFilter, SubmissionFormDto, SubmissionState,
    SubmitState, TaskDetailDto, TaskDto, TaskFilter,
};

#[test]
fn dashboard_serializes_expected_fields() {
    let dto = DashboardDto::empty();
    let json = serde_json::to_value(&dto).unwrap();

    assert!(json.get("overdue").is_some());
    assert!(json.get("due_soon").is_some());
    assert!(json.get("new_resources").is_some());
    assert!(json.get("next_classes").is_some());
}

#[test]
fn filters_arrive_lowercase() {
    let task: TaskFilter = serde_json::from_str("\"overdue\"").unwrap();
    assert_eq!(task, TaskFilter::Overdue);

    let no_data: TaskFilter = serde_json::from_str("\"no_data\"").unwrap();
    assert_eq!(no_data, TaskFilter::NoData);

    let resource: ResourceFilter = serde_json::from_str("\"new\"").unwrap();
    assert_eq!(resource, ResourceFilter::New);
}

#[test]
fn news_kinds_are_typed() {
    let kind: NewsKind = serde_json::from_str("\"activity\"").unwrap();
    assert_eq!(kind, NewsKind::Activity);
    assert_eq!(kind.as_str(), "activity");

    assert!(serde_json::from_str::<NewsKind>("\"bogus\"").is_err());
}

#[test]
fn grades_separate_banner_from_moodle() {
    let dto = GradesDto::default();
    let json = serde_json::to_value(&dto).unwrap();

    assert!(json.get("banner").is_some());
    assert!(json.get("moodle_totals").is_some());
    assert!(json.get("terms").is_some());
    assert!(json.get("gpa").is_some());
}

#[test]
fn settings_have_default_values() {
    let dto = rust_app_lib::commands::dto::SettingsDto::default();
    assert_eq!(dto.sync_interval_minutes, 30);
    assert_eq!(dto.archive_retention_days, 90);
    assert_eq!(dto.theme, "system");
    assert!(dto.notifications);
    assert_eq!(dto.language, "en");
}

#[test]
fn task_detail_wire_shape_is_stable() {
    let detail = TaskDetailDto::default();
    let json = serde_json::to_value(&detail).unwrap();

    for key in [
        "id",
        "title",
        "course",
        "status",
        "submitted",
        "graded",
        "grade",
        "open_at",
        "due_at",
        "cutoff_at",
        "description_html",
        "attachments",
        "submission",
        "grading",
        "form",
        "warnings",
    ] {
        assert!(json.get(key).is_some(), "missing {key}");
    }
    assert_eq!(json["submission"]["state"], "new");
    assert_eq!(json["submission"]["files"], serde_json::json!([]));
}

#[test]
fn submission_and_submit_states_are_snake_case() {
    assert_eq!(
        serde_json::to_value(SubmissionState::Draft).unwrap(),
        "draft"
    );
    assert_eq!(
        serde_json::to_value(SubmissionState::NotOpen).unwrap(),
        "not_open"
    );
    assert_eq!(serde_json::to_value(SubmitState::Failed).unwrap(), "failed");
    assert_eq!(
        serde_json::to_value(SubmitState::DraftNotConfirmed).unwrap(),
        "draft_not_confirmed"
    );
}

#[test]
fn task_dto_tolerates_old_payloads_without_course_context() {
    let task: TaskDto = serde_json::from_value(serde_json::json!({
        "id": "assign:1",
        "course_id": "c1",
        "course_name": "Mineria de Datos",
        "title": "Actividad 1",
        "due_at": null,
        "status": null,
        "submitted": false,
        "grade": null,
        "url": null,
        "is_new": false
    }))
    .unwrap();

    assert_eq!(task.course_section, None);
    assert_eq!(task.course_shortname, None);
}

#[test]
fn submission_form_defaults_have_no_session() {
    let form = SubmissionFormDto::default();
    assert!(form.session_id.is_empty());
    assert!(!form.has_files);
    assert!(!form.has_online_text);
    assert_eq!(form.max_files, None);
}
