pub use contracts::{
    AgendaDayDto, AssignmentFileDto, DashboardDto, DeleteResultDto, GradeRowDto, GradeTotalDto,
    GradesDto, GradingDto, NewsItemDto, NewsKind, PickResultDto, PickedFileDto, RecoveryNoticeDto,
    ResourceDto, ResourceFilter, ScheduleEventDto, SearchHitDto, SearchResultsDto, SettingsDto,
    StartResultDto, SubmissionCommentDto, SubmissionDraftDto, SubmissionDto, SubmissionFileDto,
    SubmissionFormDto, SubmissionState, SubmitOutcome, SubmitState, TaskCourseDto, TaskDetailDto,
    TaskDto, TaskFilter, UploadResultDto,
};

pub type RecoveryDto = RecoveryNoticeDto;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_coded_result_keeps_its_payload_optional() {
        let json = serde_json::to_value(StartResultDto {
            code: Some("closed".into()),
            message: Some("the assignment is closed".into()),
            form: None,
            draft: None,
        })
        .unwrap();

        assert_eq!(json["code"], "closed");
        assert!(json["form"].is_null());
    }

    #[test]
    fn a_successful_result_has_no_code() {
        let json = serde_json::to_value(DeleteResultDto::default()).unwrap();

        assert!(json["code"].is_null());
        assert!(json["message"].is_null());
        assert_eq!(json["files"], serde_json::json!([]));
    }

    #[test]
    fn a_pick_result_reports_skipped_entries() {
        let json = serde_json::to_value(PickResultDto {
            files: Vec::new(),
            skipped: 2,
            ..Default::default()
        })
        .unwrap();

        assert_eq!(json["skipped"], 2);
        assert_eq!(json["files"], serde_json::json!([]));
    }
}
