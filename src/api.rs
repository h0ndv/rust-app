use std::future::Future;
use std::rc::Rc;

use contracts::{
    ArchiveEntryDto, CourseDetailDto, CourseGroupDto, DashboardDto, DeleteResultDto, GradesDto,
    NewsItemDto, NewsKind, PickResultDto, RecoveryNoticeDto, ResourceDto, ResourceFilter,
    ScheduleEventDto, SearchResultsDto, SessionState, SettingsDto, Source, SourceStatusDto,
    StartResultDto, SubmissionDraftDto, SubmitOutcome, SyncRunDto, SyncStatus, TaskDetailDto,
    TaskDto, TaskFilter, UploadResultDto,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::error::UiError;
use crate::transport::Transport;

#[derive(Clone)]
pub struct Api {
    transport: Rc<dyn Transport>,
}

impl Api {
    pub fn new(transport: Rc<dyn Transport>) -> Self {
        Self { transport }
    }

    fn call<T>(&self, command: &str, args: Value) -> impl Future<Output = Result<T, UiError>>
    where
        T: DeserializeOwned,
    {
        let transport = Rc::clone(&self.transport);
        let command = command.to_string();

        async move {
            let value = transport.invoke(&command, args).await?;
            serde_json::from_value(value)
                .map_err(|error| UiError::internal(format!("invalid {command} response: {error}")))
        }
    }

    pub fn connect(
        &self,
        source: Option<Source>,
    ) -> impl Future<Output = Result<SessionState, UiError>> {
        self.call("connect", json!({ "source": source }))
    }

    pub fn session_state(&self) -> impl Future<Output = Result<SessionState, UiError>> {
        self.call("session_state", json!({}))
    }

    pub fn refresh_session(&self) -> impl Future<Output = Result<SessionState, UiError>> {
        self.call("refresh_session", json!({}))
    }

    pub fn start_sync(&self) -> impl Future<Output = Result<SyncStatus, UiError>> {
        self.call("start_sync", json!({}))
    }

    pub fn cancel_sync(&self) -> impl Future<Output = Result<(), UiError>> {
        self.call("cancel_sync", json!({}))
    }

    pub fn sync_status(&self) -> impl Future<Output = Result<SyncStatus, UiError>> {
        self.call("sync_status", json!({}))
    }

    pub fn get_dashboard(&self) -> impl Future<Output = Result<DashboardDto, UiError>> {
        self.call("get_dashboard", json!({}))
    }

    pub fn has_local_data(&self) -> impl Future<Output = Result<bool, UiError>> {
        self.call("has_local_data", json!({}))
    }

    pub fn list_courses(&self) -> impl Future<Output = Result<Vec<CourseGroupDto>, UiError>> {
        self.call("list_courses", json!({}))
    }

    pub fn get_course(
        &self,
        group_id: &str,
    ) -> impl Future<Output = Result<CourseDetailDto, UiError>> {
        self.call("get_course", json!({ "groupId": group_id }))
    }

    pub fn list_tasks(
        &self,
        filter: TaskFilter,
    ) -> impl Future<Output = Result<Vec<TaskDto>, UiError>> {
        self.call("list_tasks", json!({ "filter": filter }))
    }

    pub fn get_task_detail(
        &self,
        activity_id: &str,
    ) -> impl Future<Output = Result<TaskDetailDto, UiError>> {
        self.call("get_task_detail", json!({ "activityId": activity_id }))
    }

    /// Opens the editor. A coded refusal (`closed`, `not_open`, `in_flight`,
    /// `session_expired`) is a value: only transport failures are `Err`.
    pub fn begin_submission(
        &self,
        activity_id: &str,
    ) -> impl Future<Output = Result<StartResultDto, UiError>> {
        self.call("begin_submission", json!({ "activityId": activity_id }))
    }

    /// The local draft of an open editor: it never reaches Moodle.
    pub fn save_submission_draft(
        &self,
        activity_id: &str,
        draft: &SubmissionDraftDto,
    ) -> impl Future<Output = Result<(), UiError>> {
        self.call(
            "save_submission_draft",
            json!({ "activityId": activity_id, "draft": draft }),
        )
    }

    pub fn upload_submission_file(
        &self,
        session_id: &str,
        path: &str,
    ) -> impl Future<Output = Result<UploadResultDto, UiError>> {
        self.call(
            "upload_submission_file",
            json!({ "sessionId": session_id, "path": path }),
        )
    }

    pub fn delete_submission_file(
        &self,
        session_id: &str,
        name: &str,
    ) -> impl Future<Output = Result<DeleteResultDto, UiError>> {
        self.call(
            "delete_submission_file",
            json!({ "sessionId": session_id, "name": name }),
        )
    }

    pub fn pick_submission_files(
        &self,
        session_id: &str,
    ) -> impl Future<Output = Result<PickResultDto, UiError>> {
        self.call("pick_submission_files", json!({ "sessionId": session_id }))
    }

    /// The submit consumes the session, so a landed result must never be
    /// retried because a follow-up read failed.
    pub fn submit_assignment(
        &self,
        session_id: &str,
        online_text: &str,
        statement_accepted: bool,
    ) -> impl Future<Output = Result<SubmitOutcome, UiError>> {
        self.call(
            "submit_assignment",
            json!({
                "sessionId": session_id,
                "onlineText": online_text,
                "statementAccepted": statement_accepted,
            }),
        )
    }

    pub fn cancel_submission(&self, session_id: &str) -> impl Future<Output = Result<(), UiError>> {
        self.call("cancel_submission", json!({ "sessionId": session_id }))
    }

    /// Comments have no expected-code channel: every failure is an `AppError`
    /// and is reported as a toast, never as a failed submission.
    pub fn add_submission_comment(
        &self,
        activity_id: &str,
        content: &str,
    ) -> impl Future<Output = Result<(), UiError>> {
        self.call(
            "add_submission_comment",
            json!({ "activityId": activity_id, "content": content }),
        )
    }

    pub fn list_resources(
        &self,
        filter: ResourceFilter,
    ) -> impl Future<Output = Result<Vec<ResourceDto>, UiError>> {
        self.call("list_resources", json!({ "filter": filter }))
    }

    pub fn list_grades(
        &self,
        term: Option<&str>,
    ) -> impl Future<Output = Result<GradesDto, UiError>> {
        self.call("list_grades", json!({ "term": term }))
    }

    pub fn get_schedule(&self) -> impl Future<Output = Result<Vec<ScheduleEventDto>, UiError>> {
        self.call("get_schedule", json!({}))
    }

    pub fn list_news(&self) -> impl Future<Output = Result<Vec<NewsItemDto>, UiError>> {
        self.call("list_news", json!({}))
    }

    pub fn acknowledge(
        &self,
        kind: NewsKind,
        id: &str,
    ) -> impl Future<Output = Result<(), UiError>> {
        self.call("acknowledge", json!({ "kind": kind, "id": id }))
    }

    /// Marks every unread item as read, or only those of one kind.
    pub fn acknowledge_all(
        &self,
        kind: Option<NewsKind>,
    ) -> impl Future<Output = Result<u64, UiError>> {
        self.call("acknowledge_all", json!({ "kind": kind }))
    }

    /// `remember` keeps the query among the recent searches.
    pub fn search(
        &self,
        query: &str,
        remember: bool,
    ) -> impl Future<Output = Result<SearchResultsDto, UiError>> {
        self.call("search", json!({ "query": query, "remember": remember }))
    }

    pub fn recent_searches(&self) -> impl Future<Output = Result<Vec<String>, UiError>> {
        self.call("recent_searches", json!({}))
    }

    pub fn get_settings(&self) -> impl Future<Output = Result<SettingsDto, UiError>> {
        self.call("get_settings", json!({}))
    }

    pub fn list_sync_runs(&self) -> impl Future<Output = Result<Vec<SyncRunDto>, UiError>> {
        self.call("list_sync_runs", json!({ "limit": 5 }))
    }

    pub fn list_source_status(
        &self,
    ) -> impl Future<Output = Result<Vec<SourceStatusDto>, UiError>> {
        self.call("list_source_status", json!({}))
    }

    pub fn list_archive(&self) -> impl Future<Output = Result<Vec<ArchiveEntryDto>, UiError>> {
        self.call("list_archive", json!({}))
    }

    pub fn recovery_notice(
        &self,
    ) -> impl Future<Output = Result<Option<RecoveryNoticeDto>, UiError>> {
        self.call("recovery_notice", json!({}))
    }

    pub fn save_settings(
        &self,
        settings: SettingsDto,
    ) -> impl Future<Output = Result<(), UiError>> {
        self.call("save_settings", json!({ "settings": settings }))
    }

    pub fn set_language(&self, language: &str) -> impl Future<Output = Result<(), UiError>> {
        self.call("set_language", json!({ "language": language }))
    }

    pub fn open_in_app(&self, url: &str) -> impl Future<Output = Result<(), UiError>> {
        self.call("open_in_app", json!({ "url": url }))
    }

    pub fn download_file(&self, file_id: &str) -> impl Future<Output = Result<(), UiError>> {
        self.call("download_file", json!({ "fileId": file_id }))
    }

    pub fn open_downloaded(&self, file_id: &str) -> impl Future<Output = Result<(), UiError>> {
        self.call("open_downloaded", json!({ "fileId": file_id }))
    }

    pub fn open_downloads_folder(&self) -> impl Future<Output = Result<(), UiError>> {
        self.call("open_downloads_folder", json!({}))
    }

    /// `None` when the dialog is dismissed. The choice is not saved here.
    pub fn pick_downloads_folder(&self) -> impl Future<Output = Result<Option<String>, UiError>> {
        self.call("pick_downloads_folder", json!({}))
    }

    pub fn clear_data(&self) -> impl Future<Output = Result<u64, UiError>> {
        self.call("clear_data", json!({}))
    }

    pub fn reset_onboarding(&self) -> impl Future<Output = Result<u64, UiError>> {
        self.call("reset_onboarding", json!({}))
    }

    pub fn export_data(&self) -> impl Future<Output = Result<String, UiError>> {
        self.call("export_data", json!({}))
    }

    pub fn export_calendar(&self) -> impl Future<Output = Result<String, UiError>> {
        self.call("export_calendar", json!({}))
    }

    pub fn clear_downloads(&self) -> impl Future<Output = Result<u64, UiError>> {
        self.call("clear_downloads", json!({}))
    }

    pub fn set_theme(&self, theme: &str) -> impl Future<Output = Result<(), UiError>> {
        self.call("set_theme", json!({ "theme": theme }))
    }

    pub fn set_window_theme(&self, theme: &str) -> impl Future<Output = Result<(), UiError>> {
        self.call("set_window_theme", json!({ "theme": theme }))
    }

    pub fn notification_permission(&self) -> impl Future<Output = Result<bool, UiError>> {
        self.call("notification_permission", json!({}))
    }

    pub fn request_notification_permission(&self) -> impl Future<Output = Result<bool, UiError>> {
        self.call("request_notification_permission", json!({}))
    }

    pub fn send_notification(
        &self,
        title: &str,
        body: &str,
    ) -> impl Future<Output = Result<(), UiError>> {
        self.call("send_notification", json!({ "title": title, "body": body }))
    }
}

pub fn use_api() -> Api {
    crate::state::use_app().api
}
