use serde::{Deserialize, Serialize};

/// Wire mirror of `auth::Source`. The rich auth type keeps the URLs and the
/// readiness rules; this one is safe to send across the bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Moodle,
    Ellucian,
    Banner,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "source", rename_all = "lowercase")]
pub enum SessionState {
    Disconnected,
    Connecting(Source),
    Connected,
    Expired(Source),
    Partial,
}

impl SessionState {
    pub fn connecting(self, source: Source) -> Self {
        SessionState::Connecting(source)
    }

    /// A healthy source moves the session to `Connected`, unless there is already a
    /// failure: a partial source does not recover because another one answers.
    pub fn source_ok(self, _source: Source) -> Self {
        match self {
            SessionState::Partial => SessionState::Partial,
            _ => SessionState::Connected,
        }
    }

    pub fn source_failed(self, _source: Source) -> Self {
        SessionState::Partial
    }

    /// Final state of a full connection: `Connected` only if no
    /// source failed. The transitions do not work for this because
    /// `Connecting(next)` does not remember a previous failure.
    pub fn outcome(failed_sources: usize) -> Self {
        if failed_sources == 0 {
            SessionState::Connected
        } else {
            SessionState::Partial
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncStatusKind {
    Running,
    #[default]
    Ok,
    Partial,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SyncRun {
    pub id: String,
    pub status: SyncStatusKind,
    pub requests: u32,
    pub started_at: String,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SyncStatus {
    pub state: SyncStatusKind,
    pub source: Option<Source>,
    pub progress: u8,
    pub requests: u32,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskFilter {
    #[default]
    All,
    Overdue,
    Pending,
    Submitted,
    Graded,
    #[serde(rename = "no_data")]
    NoData,
    Unconfirmed,
    Informational,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResourceFilter {
    #[default]
    All,
    New,
    Downloaded,
}

/// Entity kind behind a Novedades item. Typed at the command boundary so an
/// unknown value can never reach the acknowledgement query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NewsKind {
    Announcement,
    File,
    Activity,
}

impl NewsKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NewsKind::Announcement => "announcement",
            NewsKind::File => "file",
            NewsKind::Activity => "activity",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TaskDto {
    pub id: String,
    pub course_id: String,
    pub course_name: String,
    pub title: String,
    pub due_at: Option<i64>,
    pub status: Option<String>,
    pub submitted: bool,
    pub grade: Option<f64>,
    pub url: Option<String>,
    pub is_new: bool,
    #[serde(default)]
    pub course_section: Option<String>,
    #[serde(default)]
    pub course_shortname: Option<String>,
    #[serde(default)]
    pub group_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TaskCourseDto {
    pub group_id: String,
    pub group_name: String,
    pub section: Option<String>,
    pub shortname: Option<String>,
    pub fullname: String,
    pub teacher: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AssignmentFileDto {
    pub name: String,
    pub url: String,
    pub mimetype: Option<String>,
    pub size: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SubmissionFileDto {
    pub name: String,
    pub size: Option<i64>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SubmissionCommentDto {
    pub id: String,
    pub content: String,
    pub time: Option<String>,
}

/// A local draft: it never reaches Moodle.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SubmissionDraftDto {
    pub online_text: String,
    /// Moodle's text when the draft was written; unknown without an edited text.
    pub base_text: Option<String>,
    pub comment: String,
    pub statement_accepted: bool,
}

impl SubmissionDraftDto {
    /// A text the student cleared is a change too, unlike an untouched one.
    pub fn text_changed(&self) -> bool {
        self.online_text != self.base_text.as_deref().unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        !self.text_changed() && self.comment.is_empty() && !self.statement_accepted
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubmissionState {
    #[default]
    New,
    Draft,
    Submitted,
    Reopened,
    Graded,
    Closed,
    NotOpen,
    Unknown,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SubmissionDto {
    pub state: SubmissionState,
    pub can_edit: bool,
    pub group_submission: bool,
    pub files: Vec<SubmissionFileDto>,
    pub online_text: Option<String>,
    pub comments: Vec<SubmissionCommentDto>,
    pub comment_enabled: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SubmissionFormDto {
    pub session_id: String,
    pub has_files: bool,
    pub has_online_text: bool,
    pub online_text: String,
    pub existing_files: Vec<SubmissionFileDto>,
    pub max_files: Option<i64>,
    pub max_bytes: Option<i64>,
    pub max_area_bytes: Option<i64>,
    pub accepted_types: Vec<String>,
    pub requires_statement: bool,
    pub statement_html: Option<String>,
    pub can_comment: bool,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GradingDto {
    pub grade: Option<f64>,
    pub status: String,
    pub graded_on: Option<String>,
    pub feedback_html: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TaskDetailDto {
    pub id: String,
    pub title: String,
    pub course: TaskCourseDto,
    pub status: Option<String>,
    pub submitted: bool,
    pub graded: bool,
    pub grade: Option<f64>,
    pub open_at: Option<i64>,
    pub due_at: Option<i64>,
    pub cutoff_at: Option<i64>,
    pub description_html: String,
    pub attachments: Vec<AssignmentFileDto>,
    pub submission: SubmissionDto,
    pub grading: Option<GradingDto>,
    pub form: Option<SubmissionFormDto>,
    pub warnings: Vec<String>,
    /// The assignment page on Moodle.
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PickedFileDto {
    pub path: String,
    pub name: String,
    pub size: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubmitState {
    #[default]
    Failed,
    Submitted,
    DraftNotConfirmed,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SubmitOutcome {
    pub state: SubmitState,
    pub code: Option<String>,
    pub message: Option<String>,
    pub detail: Option<TaskDetailDto>,
}

/// The answer to opening the editor. An expected refusal is a value, not an
/// error: the UI switches on `code` instead of parsing an English `message`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StartResultDto {
    /// The stable code of a refusal (`closed`, `not_open`, `not_editable`,
    /// `group_not_supported`, `in_flight`, `session_expired`); `None` when the
    /// form is present.
    pub code: Option<String>,
    pub message: Option<String>,
    pub form: Option<SubmissionFormDto>,
    /// What the editor left behind on this machine, if anything.
    pub draft: Option<SubmissionDraftDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UploadResultDto {
    pub code: Option<String>,
    pub message: Option<String>,
    pub file: Option<SubmissionFileDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DeleteResultDto {
    pub code: Option<String>,
    pub message: Option<String>,
    pub files: Vec<SubmissionFileDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PickResultDto {
    pub code: Option<String>,
    pub message: Option<String>,
    pub files: Vec<PickedFileDto>,
    /// Picked entries the backend could not use (a directory, an unreadable
    /// path). The UI reports them instead of pretending the selection was
    /// complete; the reason itself is not user-facing.
    #[serde(default)]
    pub skipped: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ResourceDto {
    pub id: String,
    pub course_id: Option<String>,
    pub course: Option<String>,
    pub title: String,
    pub kind: String,
    pub mimetype: Option<String>,
    pub size: Option<i64>,
    pub url: String,
    pub is_new: bool,
    pub downloaded: bool,
    #[serde(default)]
    pub group_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub file_id: String,
    pub received: u64,
    pub total: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScheduleEventDto {
    pub id: String,
    pub course: Option<String>,
    pub title: String,
    pub day: Option<i64>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub room: Option<String>,
    pub building: Option<String>,
    pub instructor: Option<String>,
    #[serde(default)]
    pub group_id: Option<String>,
    /// First and last local day of the weekly block, as `YYYY-MM-DD`.
    #[serde(default)]
    pub starts_on: Option<String>,
    #[serde(default)]
    pub ends_on: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NewsItemDto {
    pub id: String,
    pub course: Option<String>,
    pub title: String,
    pub body: String,
    pub published_at: Option<i64>,
    pub kind: String,
    pub group_id: Option<String>,
    /// The original on the source; only announcements carry it.
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DashboardDto {
    pub overdue: Vec<TaskDto>,
    pub due_soon: Vec<TaskDto>,
    pub next_classes: Vec<ScheduleEventDto>,
    pub new_resources: Vec<ResourceDto>,
    pub agenda: Vec<AgendaDayDto>,
    /// Work still to hand in, nearest due date first and undated last. It does
    /// not repeat what is in `overdue`.
    #[serde(default)]
    pub to_submit: Vec<TaskDto>,
}

/// One local day of the home agenda: the classes that fall on that weekday and
/// the tasks due that date. `date` is `YYYY-MM-DD` in the user's timezone and
/// `weekday` follows 1 = Monday through 7 = Sunday.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AgendaDayDto {
    pub date: String,
    pub weekday: i64,
    pub classes: Vec<ScheduleEventDto>,
    pub tasks: Vec<TaskDto>,
}

impl DashboardDto {
    pub fn empty() -> Self {
        Self::default()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GradeRowDto {
    pub course: String,
    pub name: String,
    pub grade: Option<f64>,
    pub max_grade: Option<f64>,
    pub source: String,
    #[serde(default)]
    pub group_id: Option<String>,
    /// Code and section, which tell apart a lecture from its lab (`IGR-00167-00G`).
    #[serde(default)]
    pub section: Option<String>,
    #[serde(default)]
    pub components: Vec<GradeComponentDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GradeTotalDto {
    pub course: String,
    pub total: Option<f64>,
    pub max_total: Option<f64>,
    pub source: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GradesDto {
    pub term: String,
    pub terms: Vec<String>,
    pub banner: Vec<GradeRowDto>,
    pub moodle_totals: Vec<GradeTotalDto>,
    pub gpa: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchHitDto {
    pub kind: String,
    pub id: String,
    pub title: String,
    pub body: String,
    pub group_id: Option<String>,
    pub course: Option<String>,
    /// The original on the source; only announcements carry it.
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchResultsDto {
    pub query: String,
    pub total: usize,
    pub items: Vec<SearchHitDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RecoveryNoticeDto {
    pub backup_path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SyncRunDto {
    pub id: String,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub status: String,
    pub requests: i64,
    #[serde(default)]
    pub errors: Vec<String>,
}

/// The stored result of the last health check of one source. `state` is
/// `ok` or `failed`; `last_error` carries the technical reason.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceStatusDto {
    pub source: Source,
    pub state: String,
    pub last_checked_at: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ArchiveEntryDto {
    pub id: String,
    /// `task` or `resource`.
    pub kind: String,
    pub name: String,
    pub course: String,
    pub archived_at: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsDto {
    pub sync_interval_minutes: u32,
    /// Days an archived task or resource is kept; zero keeps everything.
    #[serde(default = "default_archive_retention_days")]
    pub archive_retention_days: u32,
    pub downloads_dir: String,
    pub theme: String,
    pub notifications: bool,
    pub language: String,
}

pub const fn default_archive_retention_days() -> u32 {
    90
}

impl Default for SettingsDto {
    fn default() -> Self {
        Self {
            sync_interval_minutes: 30,
            archive_retention_days: default_archive_retention_days(),
            downloads_dir: String::new(),
            theme: "system".into(),
            notifications: true,
            language: "en".into(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CourseSectionDto {
    pub id: String,
    pub fullname: String,
    pub shortname: Option<String>,
    pub section: Option<String>,
    pub term: Option<String>,
    pub teacher: Option<String>,
    pub source: String,
    pub banner_crn: Option<String>,
    pub next_due_at: Option<i64>,
    pub pending_tasks: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CourseGroupDto {
    pub id: String,
    pub code: String,
    pub name: String,
    pub sections: Vec<CourseSectionDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ActivityRow {
    pub id: String,
    pub name: String,
    pub modtype: String,
    pub status: Option<String>,
    pub due_at: Option<i64>,
    pub url: Option<String>,
    pub acknowledged_at: Option<String>,
    pub section_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FileRow {
    pub id: String,
    pub name: String,
    pub url: String,
    pub mimetype: Option<String>,
    pub size: Option<i64>,
    pub local_path: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GradeRow {
    pub id: String,
    pub name: String,
    pub grade: Option<f64>,
    pub max_grade: Option<f64>,
    pub source: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScheduleRow {
    pub id: String,
    pub title: String,
    pub day_of_week: Option<i64>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub room: Option<String>,
    pub building: Option<String>,
    pub instructor: Option<String>,
}

/// One row of Banner's "Componentes" table, flat: a child points at its
/// parent through `parent_id`. Values are Banner's, never recomputed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GradeComponentDto {
    pub id: String,
    pub parent_id: Option<String>,
    pub crn: String,
    pub code: String,
    pub title: String,
    pub weight: Option<f64>,
    pub score: Option<f64>,
    pub max_score: Option<f64>,
    pub grade: Option<f64>,
    pub grade_text: Option<String>,
    pub percentage: Option<f64>,
    pub must_pass: Option<bool>,
    pub stage: Option<String>,
}

/// A Moodle course section ("Unidad 1"), in course order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TopicDto {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CourseDetailDto {
    pub group: CourseGroupDto,
    #[serde(default)]
    pub topics: Vec<TopicDto>,
    pub tasks: Vec<ActivityRow>,
    pub resources: Vec<FileRow>,
    pub grades: Vec<GradeRow>,
    #[serde(default)]
    pub totals: Vec<GradeTotalDto>,
    #[serde(default)]
    pub components: Vec<GradeComponentDto>,
    pub schedule: Vec<ScheduleRow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Network,
    Unauthorized,
    Forbidden,
    Parse,
    NotFound,
    RateLimited,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppErrorPayload {
    pub kind: ErrorKind,
    pub message: String,
}
