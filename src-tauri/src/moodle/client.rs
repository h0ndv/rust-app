use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::Mutex;

use futures::stream::{self, StreamExt, TryStreamExt};

use crate::auth::{SessionManager, Source};
use crate::error::AppError;
use crate::http::HttpClient;
use crate::moodle::assign::{
    CommentTarget, DraftFile, FormTarget, MoodleComment, SubmissionClient, SubmissionForm,
    UploadOutcome, UploadTarget, parse_comments_json, parse_draft_files, parse_upload_outcome,
    upload_repository_fields, upload_repository_id, upload_text_fields,
};
use crate::moodle::models::{
    MoodleAnnouncement, MoodleAssignment, MoodleCourse, MoodleCourseContent, MoodleEvent,
    MoodleGradeTotal, MoodleSection,
};
use crate::moodle::parser;

pub const BASE_URL: &str = "https://aulasvirtuales.santotomas.cl";

/// A student attachment over this size is almost never a handout, and the
/// download is aborted while it streams instead of after it lands.
const MAX_DOWNLOAD_BYTES: u64 = 100 * 1024 * 1024;

/// A file upload streams a whole PDF; the 30-second page timeout is too
/// tight, but it must still end instead of hanging the run.
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(300);

const DRAFT_FILES_URL: &str = "/repository/draftfiles_ajax.php";
const REPOSITORY_UPLOAD_URL: &str = "/repository/repository_ajax.php?action=upload";
const REPOSITORY_LIST_URL: &str = "/repository/repository_ajax.php?action=list";
const COMMENT_URL: &str = "/comment/comment_ajax.php";

/// Moodle client. The sync reads through it; the only writes are the
/// assignment submission methods, reached through `SubmissionClient` and never
/// from the sync.
pub struct MoodleClient {
    http: HttpClient,
    session: Arc<SessionManager>,
    sesskey: Mutex<Option<String>>,
}

impl MoodleClient {
    pub fn new(http: HttpClient, session: Arc<SessionManager>) -> Self {
        Self {
            http,
            session,
            sesskey: Mutex::new(None),
        }
    }

    async fn cookies(&self) -> Result<String, AppError> {
        self.session.cookie_header(Source::Moodle).await
    }

    async fn get_url(&self, url: &str) -> Result<reqwest::Response, AppError> {
        let cookies = self.cookies().await?;
        let response = self.http.get(url, &cookies).await?;
        if is_login_page(response.url().path()) {
            return Err(AppError::Unauthorized);
        }
        Ok(response)
    }

    async fn get_text(&self, url: &str) -> Result<String, AppError> {
        let response = self.get_url(url).await?;

        // A `resource` redirects to the file: reading a PDF as text hangs the
        // run without adding anything.
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_lowercase();
        if !content_type.is_empty() && !content_type.contains("html") {
            return Ok(String::new());
        }

        let text = crate::http::read_text(response).await?;
        crate::capture::maybe_save(url, &text);
        Ok(text)
    }

    async fn get_path(&self, path: &str) -> Result<String, AppError> {
        self.get_text(&format!("{BASE_URL}{path}")).await
    }

    /// The `sesskey` rarely changes and every AJAX call needs it: it is kept
    /// in memory to avoid requesting the courses page on every query.
    async fn sesskey(&self) -> Result<String, AppError> {
        if let Some(key) = self.sesskey.lock().await.clone() {
            return Ok(key);
        }

        let html = self.get_path("/my/courses.php").await?;
        let regex = regex::Regex::new(r#""sesskey":"([^"]+)""#).expect("valid regex");
        let key = regex
            .captures(&html)
            .and_then(|caps| caps.get(1))
            .map(|m| m.as_str().to_string())
            .ok_or(AppError::Unauthorized)?;

        *self.sesskey.lock().await = Some(key.clone());
        Ok(key)
    }

    async fn ajax(&self, method: &str, args: Value) -> Result<String, AppError> {
        let key = self.sesskey().await?;
        let url = format!("{BASE_URL}/lib/ajax/service.php?sesskey={key}&info={method}");
        let body = json!([{ "index": 0, "methodname": method, "args": args }]);
        let cookies = self.cookies().await?;

        let response = self.http.post_json(&url, &cookies, &body).await?;
        if is_login_page(response.url().path()) {
            return Err(AppError::Unauthorized);
        }
        let text = response
            .text()
            .await
            .map_err(|e| AppError::Network(e.to_string()))?;

        if text.trim_start().starts_with('<') {
            return Err(AppError::Unauthorized);
        }
        Ok(text)
    }

    pub async fn fetch_courses(&self) -> Result<Vec<MoodleCourse>, AppError> {
        let body = self
            .ajax(
                "core_course_get_enrolled_courses_by_timeline_classification",
                json!({
                    "offset": 0,
                    "limit": 0,
                    "classification": "all",
                    "sort": "fullname",
                    "customfieldname": "",
                    "customfieldvalue": ""
                }),
            )
            .await?;
        parser::parse_courses_json(&body)
    }

    pub async fn fetch_calendar(&self) -> Result<Vec<MoodleEvent>, AppError> {
        let now = chrono::Utc::now().timestamp();
        let body = self
            .ajax(
                "core_calendar_get_action_events_by_timesort",
                json!({
                    "limitnum": 50,
                    "timesortfrom": now - 180 * 24 * 60 * 60,
                    "timesortto": now + 180 * 24 * 60 * 60,
                    "limittononsuspendedevents": true
                }),
            )
            .await?;
        parser::parse_calendar_json(&body)
    }

    pub async fn fetch_sections(&self, course_id: i64) -> Result<Vec<MoodleSection>, AppError> {
        let first_page = self
            .get_path(&format!("/course/view.php?id={course_id}"))
            .await?;
        self.parse_sections(course_id, &first_page).await
    }

    pub async fn fetch_course_content(
        &self,
        course_id: i64,
    ) -> Result<MoodleCourseContent, AppError> {
        let first_page = self
            .get_path(&format!("/course/view.php?id={course_id}"))
            .await?;
        let sections = self.parse_sections(course_id, &first_page).await?;
        let announcements = self.parse_announcements(&first_page).await;

        Ok(MoodleCourseContent {
            sections,
            announcements,
        })
    }

    async fn parse_sections(
        &self,
        course_id: i64,
        first_page: &str,
    ) -> Result<Vec<MoodleSection>, AppError> {
        // Matches the HTTP client's in-flight limit so the pages do not
        // queue behind a wider burst.
        const CONCURRENCY: usize = 4;

        let numbers = parser::parse_section_numbers(first_page);

        let mut sections: Vec<(usize, MoodleSection)> =
            stream::iter(numbers.iter().copied().enumerate())
                .map(|(index, number)| async move {
                    let html = if number == 0 {
                        first_page.to_string()
                    } else {
                        self.get_path(&format!("/course/view.php?id={course_id}&section={number}"))
                            .await?
                    };
                    let section = parser::parse_course_html(&html, number)?;
                    Ok::<_, AppError>((index, section))
                })
                .buffer_unordered(CONCURRENCY)
                .try_collect()
                .await?;

        sections.sort_by_key(|(index, _)| *index);
        Ok(sections.into_iter().map(|(_, section)| section).collect())
    }

    async fn parse_announcements(
        &self,
        first_page: &str,
    ) -> Result<Vec<MoodleAnnouncement>, AppError> {
        let Some(forum_url) = parser::parse_news_forum_url(first_page) else {
            return Ok(Vec::new());
        };

        let page = self.get_text(&forum_url).await?;
        parser::parse_announcements_html(&page)
    }

    pub async fn fetch_assignment(&self, cmid: i64) -> Result<MoodleAssignment, AppError> {
        let html = self
            .get_path(&format!("/mod/assign/view.php?id={cmid}"))
            .await?;
        parser::parse_assignment_html(&html)
    }

    pub async fn fetch_page(&self, url: &str) -> Result<String, AppError> {
        self.get_text(url).await
    }

    pub async fn download_file(&self, url: &str, dest: &Path) -> Result<PathBuf, AppError> {
        self.download_file_with_progress(url, dest, Arc::new(|_, _| {}))
            .await
    }

    pub async fn download_file_with_progress(
        &self,
        url: &str,
        dest: &Path,
        on_progress: Arc<dyn Fn(u64, Option<u64>) + Send + Sync>,
    ) -> Result<PathBuf, AppError> {
        let response = self.get_url(url).await?;
        let total = response.content_length();

        crate::http::chunked_copy(
            crate::http::response_chunks(response),
            dest,
            total,
            Some(MAX_DOWNLOAD_BYTES),
            on_progress.as_ref(),
        )
        .await?;

        Ok(dest.to_path_buf())
    }

    pub async fn fetch_announcements(
        &self,
        course_id: i64,
    ) -> Result<Vec<MoodleAnnouncement>, AppError> {
        let html = self
            .get_path(&format!("/course/view.php?id={course_id}"))
            .await?;
        self.parse_announcements(&html).await
    }

    /// The per-user report may not exist in this installation: with no
    /// total it returns `None` and the sync continues.
    pub async fn fetch_grade_total(
        &self,
        course_id: i64,
    ) -> Result<Option<MoodleGradeTotal>, AppError> {
        let html = match self
            .get_path(&format!("/grade/report/user/index.php?id={course_id}"))
            .await
        {
            Ok(html) => html,
            Err(AppError::NotFound) => return Ok(None),
            Err(error) => return Err(error),
        };

        match parser::parse_grade_total_html(&html) {
            Ok(total) => Ok(Some(total)),
            Err(AppError::Parse(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    // The write side. These stay private: commands reach them through the
    // `SubmissionClient` trait, which keeps the network out of their tests.

    async fn fetch_view(&self, cmid: i64) -> Result<String, AppError> {
        self.get_path(&format!("/mod/assign/view.php?id={cmid}"))
            .await
    }

    async fn fetch_edit_form(&self, cmid: i64) -> Result<String, AppError> {
        self.get_path(&format!(
            "/mod/assign/view.php?id={cmid}&action=editsubmission"
        ))
        .await
    }

    async fn fetch_confirm(&self, cmid: i64) -> Result<String, AppError> {
        self.get_path(&format!("/mod/assign/view.php?id={cmid}&action=submit"))
            .await
    }

    async fn fetch_upload_repository(&self, form: &SubmissionForm) -> Result<String, AppError> {
        let fields = upload_repository_fields(form);
        let cookies = self.cookies().await?;
        let response = self
            .http
            .post_form_ajax(
                &format!("{BASE_URL}{REPOSITORY_LIST_URL}"),
                &cookies,
                &fields,
            )
            .await?;
        ensure_session(&response)?;
        let text = crate::http::read_text(response).await?;
        upload_repository_id(&text)
    }

    async fn upload_draft_file(
        &self,
        target: &UploadTarget,
        path: &Path,
    ) -> Result<UploadOutcome, AppError> {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| AppError::Internal("the file has no usable name".into()))?
            .to_string();

        let mut form = reqwest::multipart::Form::new();
        for (key, value) in upload_text_fields(target, &name) {
            form = form.text(key, value);
        }

        // Streams from disk: the bytes never enter a log or a buffer.
        let part = reqwest::multipart::Part::file(path)
            .await
            .map_err(|error| AppError::Internal(format!("could not open the file: {error}")))?
            .file_name(name);

        let form = form.part("repo_upload_file", part);
        let cookies = self.cookies().await?;
        let response = self
            .http
            .post_multipart(
                &format!("{BASE_URL}{REPOSITORY_UPLOAD_URL}"),
                &cookies,
                form,
                UPLOAD_TIMEOUT,
            )
            .await?;
        ensure_session(&response)?;

        let text = crate::http::read_text(response).await?;
        // A Moodle exception page is HTML, not JSON: it must never be read as
        // a successful upload or as a duplicate name.
        if text.trim_start().starts_with('<') {
            return Err(AppError::Parse(
                "the upload answered with an HTML page".into(),
            ));
        }
        parse_upload_outcome(&text)
    }

    /// Draft files are addressed at the root of the filemanager area: the
    /// `filepath` is always `/`, so a file inside a subfolder is not deleted.
    /// The assignment UI does not create subfolders.
    async fn delete_draft_file(&self, target: &UploadTarget, name: &str) -> Result<(), AppError> {
        let fields = vec![
            ("sesskey".to_string(), target.sesskey.clone()),
            ("action".to_string(), "delete".to_string()),
            ("itemid".to_string(), target.itemid.clone()),
            ("filepath".to_string(), "/".to_string()),
            ("filename".to_string(), name.to_string()),
        ];
        let cookies = self.cookies().await?;
        let response = self
            .http
            .post_form_ajax(&format!("{BASE_URL}{DRAFT_FILES_URL}"), &cookies, &fields)
            .await?;
        ensure_session(&response)?;

        let text = crate::http::read_text(response).await?;
        let value: Value = serde_json::from_str(text.trim()).map_err(|error| {
            AppError::Parse(format!("invalid draft file delete response: {error}"))
        })?;
        // Moodle answers `{"filepath": "/"}` on success and `false` when it
        // refused; anything that is not an object must fail the removal.
        if value.is_object() {
            Ok(())
        } else {
            Err(AppError::Parse("the draft file was not deleted".into()))
        }
    }

    async fn list_draft_files(&self, target: &UploadTarget) -> Result<Vec<DraftFile>, AppError> {
        let fields = vec![
            ("sesskey".to_string(), target.sesskey.clone()),
            ("action".to_string(), "list".to_string()),
            ("itemid".to_string(), target.itemid.clone()),
        ];
        let cookies = self.cookies().await?;
        let response = self
            .http
            .post_form_ajax(&format!("{BASE_URL}{DRAFT_FILES_URL}"), &cookies, &fields)
            .await?;
        ensure_session(&response)?;

        let text = crate::http::read_text(response).await?;
        parse_draft_files(&text)
    }

    async fn save_submission(
        &self,
        target: &FormTarget,
        fields: &[(String, String)],
    ) -> Result<String, AppError> {
        self.post_form_target(target, fields).await
    }

    async fn submit_for_grading(
        &self,
        target: &FormTarget,
        fields: &[(String, String)],
    ) -> Result<String, AppError> {
        self.post_form_target(target, fields).await
    }

    async fn post_form_target(
        &self,
        target: &FormTarget,
        fields: &[(String, String)],
    ) -> Result<String, AppError> {
        let action = resolve_action(&target.action)?;
        let body = with_sesskey(target, fields);
        let cookies = self.cookies().await?;
        let response = self.http.post_form(&action, &cookies, &body).await?;
        ensure_session(&response)?;
        // The saved page carries the outcome in its markup; the caller parses
        // it. A 200 is not a success by itself.
        crate::http::read_text(response).await
    }

    async fn get_comments(&self, target: &CommentTarget) -> Result<Vec<MoodleComment>, AppError> {
        let fields = self.comment_fields(target, "get").await?;
        let cookies = self.cookies().await?;
        let response = self
            .http
            .post_form_ajax(&format!("{BASE_URL}{COMMENT_URL}"), &cookies, &fields)
            .await?;
        ensure_session(&response)?;

        let text = crate::http::read_text(response).await?;
        check_comment_response(&text)?;
        parse_comments_json(&text)
    }

    async fn add_comment(&self, target: &CommentTarget, content: &str) -> Result<(), AppError> {
        let mut fields = self.comment_fields(target, "add").await?;
        fields.push(("content".to_string(), content.to_string()));
        fields.push(("format".to_string(), "1".to_string()));

        let cookies = self.cookies().await?;
        let response = self
            .http
            .post_form_ajax(&format!("{BASE_URL}{COMMENT_URL}"), &cookies, &fields)
            .await?;
        ensure_session(&response)?;

        let text = crate::http::read_text(response).await?;
        check_comment_response(&text)
    }

    async fn comment_fields(
        &self,
        target: &CommentTarget,
        action: &str,
    ) -> Result<Vec<(String, String)>, AppError> {
        Ok(vec![
            ("sesskey".to_string(), self.sesskey().await?),
            ("action".to_string(), action.to_string()),
            ("client_id".to_string(), target.client_id.clone()),
            ("itemid".to_string(), target.itemid.clone()),
            ("area".to_string(), target.area.clone()),
            ("courseid".to_string(), target.course_id.to_string()),
            ("contextid".to_string(), target.context_id.to_string()),
            ("component".to_string(), target.component.clone()),
        ])
    }
}

fn is_login_page(path: &str) -> bool {
    path.contains("/login/index.php")
}

/// A redirect to the login page is an expired session, not an error page:
/// reading it as a form or a successful write would hide the expiry.
fn ensure_session(response: &reqwest::Response) -> Result<(), AppError> {
    if is_login_page(response.url().path()) {
        Err(AppError::Unauthorized)
    } else {
        Ok(())
    }
}

/// Every write carries the form's sesskey even when the caller forwards the
/// parsed hidden fields verbatim. Moodle rejects a missing key, so it is
/// appended only when the page did not provide one.
fn with_sesskey(target: &FormTarget, fields: &[(String, String)]) -> Vec<(String, String)> {
    let mut body = fields.to_vec();
    if !body.iter().any(|(key, _)| key == "sesskey") {
        body.push(("sesskey".to_string(), target.sesskey.clone()));
    }
    body
}

/// The action is page markup, so it must never send the cookies and the
/// sesskey to another host. An empty action is a broken form; a relative one
/// is resolved against the Moodle base URL.
fn resolve_action(action: &str) -> Result<String, AppError> {
    let action = action.trim();
    if action.is_empty() {
        return Err(AppError::Parse("the submission form has no action".into()));
    }

    let base = url::Url::parse(BASE_URL).expect("valid base URL");
    let resolved = base
        .join(action)
        .map_err(|_| AppError::Parse("the submission form has an invalid action".into()))?;
    let same_origin = resolved.scheme() == base.scheme()
        && resolved.host_str() == base.host_str()
        && resolved.port_or_known_default() == base.port_or_known_default();
    if !same_origin {
        return Err(AppError::Parse(
            "the submission form points outside Moodle".into(),
        ));
    }

    Ok(resolved.to_string())
}

/// `comment_ajax.php` answers JSON. An HTML body is a Moodle exception or the
/// login page, and an `error` member is a refusal: neither may be mistaken
/// for a written comment.
fn check_comment_response(text: &str) -> Result<(), AppError> {
    let value: Value = serde_json::from_str(text.trim())
        .map_err(|_| AppError::Parse("unexpected comment response".into()))?;
    if !value.is_object() {
        return Err(AppError::Parse("unexpected comment response".into()));
    }

    match value.get("error").and_then(Value::as_str) {
        Some("require_login") => Err(AppError::Unauthorized),
        Some(error) => Err(AppError::Parse(format!(
            "the comment request was rejected: {error}"
        ))),
        None => Ok(()),
    }
}

#[async_trait::async_trait]
impl SubmissionClient for MoodleClient {
    async fn fetch_view(&self, cmid: i64) -> Result<String, AppError> {
        MoodleClient::fetch_view(self, cmid).await
    }

    async fn fetch_edit_form(&self, cmid: i64) -> Result<String, AppError> {
        MoodleClient::fetch_edit_form(self, cmid).await
    }

    async fn fetch_confirm(&self, cmid: i64) -> Result<String, AppError> {
        MoodleClient::fetch_confirm(self, cmid).await
    }

    async fn fetch_upload_repository(&self, form: &SubmissionForm) -> Result<String, AppError> {
        MoodleClient::fetch_upload_repository(self, form).await
    }

    async fn upload_draft_file(
        &self,
        target: &UploadTarget,
        path: &Path,
    ) -> Result<UploadOutcome, AppError> {
        MoodleClient::upload_draft_file(self, target, path).await
    }

    async fn delete_draft_file(&self, target: &UploadTarget, name: &str) -> Result<(), AppError> {
        MoodleClient::delete_draft_file(self, target, name).await
    }

    async fn list_draft_files(&self, target: &UploadTarget) -> Result<Vec<DraftFile>, AppError> {
        MoodleClient::list_draft_files(self, target).await
    }

    async fn save_submission(
        &self,
        target: &FormTarget,
        fields: &[(String, String)],
    ) -> Result<String, AppError> {
        MoodleClient::save_submission(self, target, fields).await
    }

    async fn submit_for_grading(
        &self,
        target: &FormTarget,
        fields: &[(String, String)],
    ) -> Result<String, AppError> {
        MoodleClient::submit_for_grading(self, target, fields).await
    }

    async fn get_comments(&self, target: &CommentTarget) -> Result<Vec<MoodleComment>, AppError> {
        MoodleClient::get_comments(self, target).await
    }

    async fn add_comment(&self, target: &CommentTarget, content: &str) -> Result<(), AppError> {
        MoodleClient::add_comment(self, target, content).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relative_form_action_resolves_against_moodle() {
        assert_eq!(
            resolve_action("/mod/assign/view.php").unwrap(),
            "https://aulasvirtuales.santotomas.cl/mod/assign/view.php"
        );
    }

    #[test]
    fn the_captured_absolute_action_is_kept() {
        let action = "https://aulasvirtuales.santotomas.cl/mod/assign/view.php";
        assert_eq!(resolve_action(action).unwrap(), action);
    }

    #[test]
    fn an_empty_or_foreign_form_action_is_rejected() {
        for action in [
            "",
            "   ",
            "https://evil.test/mod/assign/view.php",
            "//evil.test/mod/assign/view.php",
        ] {
            let error = resolve_action(action).unwrap_err();
            assert!(
                matches!(error, AppError::Parse(_)),
                "accepted the action {action:?}"
            );
        }
    }

    #[test]
    fn a_comment_response_must_be_a_json_object() {
        assert!(check_comment_response(r#"{"id":7,"content":"Hola"}"#).is_ok());
        for payload in ["", "[]", "true", "<html></html>"] {
            let error = check_comment_response(payload).unwrap_err();
            assert!(
                matches!(error, AppError::Parse(_)),
                "accepted the comment response {payload:?}"
            );
        }
        assert!(matches!(
            check_comment_response(r#"{"error":"require_login"}"#),
            Err(AppError::Unauthorized)
        ));
    }
}
