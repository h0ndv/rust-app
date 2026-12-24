//! The submission service is exercised through a fake client built on the
//! assignment fixtures: no test here opens a socket.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use contracts::SubmitState;
use rust_app_lib::error::AppError;
use rust_app_lib::moodle::assign::{
    CommentTarget, DraftFile, FormTarget, MoodleComment, SubmissionClient, SubmissionForm,
    UploadOutcome, UploadTarget,
};
use rust_app_lib::submission::store::{SubmissionSession, SubmissionStore};
use rust_app_lib::submission::{SubmissionError, SubmissionService, sanitize_html, text_to_html};

const SUBMITTED_VIEW: &str = r#"<html><body><div role="main">
<div class="submissionstatustable"><table><tbody>
<tr><th>Estado de la entrega</th><td>Enviado para calificar</td></tr>
</tbody></table></div></div></body></html>"#;

const DRAFT_VIEW: &str = r#"<html><body><div role="main">
<div class="submissionstatustable"><table><tbody>
<tr><th>Estado de la entrega</th><td>Borrador (no enviado)</td></tr>
</tbody></table></div></div></body></html>"#;

/// A small filemanager area that only takes PDFs.
const PDF_ONLY_FORM: &str = r#"<html><body>
<form id="mform1" action="https://aulasvirtuales.santotomas.cl/mod/assign/view.php" method="post">
  <input name="lastmodified" type="hidden" value="1790807007">
  <input name="id" type="hidden" value="22131066">
  <input name="userid" type="hidden" value="1">
  <input name="action" type="hidden" value="savesubmission">
  <input name="sesskey" type="hidden" value="test-sesskey">
  <input value="111111" name="files_filemanager" type="hidden">
</form>
<script>
M.form_filemanager.init(Y, {"itemid":111111,"list":[],"filecount":0,"maxbytes":"10485760","maxfiles":"2","target":"id_files_filemanager","accepted_types":[".pdf"],"context":{"id":999},"areamaxbytes":-1,"repositories":{"5":{"id":"5","name":"Subir un archivo","type":"upload"}}});
</script>
</body></html>"#;

/// The same area with a ten-byte file limit.
const TINY_FORM: &str = r#"<html><body>
<form id="mform1" action="https://aulasvirtuales.santotomas.cl/mod/assign/view.php" method="post">
  <input name="id" type="hidden" value="22131066">
  <input name="action" type="hidden" value="savesubmission">
  <input name="sesskey" type="hidden" value="test-sesskey">
  <input value="111111" name="files_filemanager" type="hidden">
</form>
<script>
M.form_filemanager.init(Y, {"itemid":111111,"list":[],"filecount":0,"maxbytes":"10","maxfiles":"2","target":"id_files_filemanager","accepted_types":[".pdf"],"context":{"id":999},"areamaxbytes":-1,"repositories":{"5":{"id":"5","name":"Subir un archivo","type":"upload"}}});
</script>
</body></html>"#;

/// Online text plus a required statement and no `files_filemanager` hidden
/// input: the service must take the itemid from the filemanager config.
const TEXT_AND_STATEMENT_FORM: &str = r#"<html><body>
<form id="mform1" action="https://aulasvirtuales.santotomas.cl/mod/assign/view.php" method="post">
  <input name="lastmodified" type="hidden" value="1790807007">
  <input name="id" type="hidden" value="22131066">
  <input name="action" type="hidden" value="savesubmission">
  <input name="sesskey" type="hidden" value="test-sesskey">
  <textarea name="onlinetext_editor[text]">Borrador</textarea>
  <input name="onlinetext_editor[format]" type="hidden" value="1">
  <input name="onlinetext_editor[itemid]" type="hidden" value="222222">
  <input name="submissionstatement" type="checkbox" value="1" id="id_submissionstatement">
  <label for="id_submissionstatement">Confirmo que este trabajo es de elaboración propia.</label>
</form>
<script>
M.form_filemanager.init(Y, {"itemid":111111,"list":[],"filecount":0,"maxbytes":"10485760","maxfiles":"10","target":"id_files_filemanager","accepted_types":[],"context":{"id":999},"areamaxbytes":-1,"repositories":{"5":{"id":"5","name":"Subir un archivo","type":"upload"}}});
</script>
</body></html>"#;

/// Online text only: no filemanager at all, so `has_files` is false.
const ONLINE_TEXT_ONLY_FORM: &str = r#"<html><body>
<form id="mform1" action="https://aulasvirtuales.santotomas.cl/mod/assign/view.php" method="post">
  <input name="id" type="hidden" value="22131066">
  <input name="action" type="hidden" value="savesubmission">
  <input name="sesskey" type="hidden" value="test-sesskey">
  <textarea name="onlinetext_editor[text]"></textarea>
  <input name="onlinetext_editor[format]" type="hidden" value="1">
  <input name="onlinetext_editor[itemid]" type="hidden" value="222222">
</form>
</body></html>"#;

/// The area takes archives only.
const ARCHIVE_FORM: &str = r#"<html><body>
<form id="mform1" action="https://aulasvirtuales.santotomas.cl/mod/assign/view.php" method="post">
  <input name="id" type="hidden" value="22131066">
  <input name="action" type="hidden" value="savesubmission">
  <input name="sesskey" type="hidden" value="test-sesskey">
  <input value="111111" name="files_filemanager" type="hidden">
</form>
<script>
M.form_filemanager.init(Y, {"itemid":111111,"list":[],"filecount":0,"maxbytes":"10485760","maxfiles":"2","target":"id_files_filemanager","accepted_types":["archive"],"context":{"id":999},"areamaxbytes":-1,"repositories":{"5":{"id":"5","name":"Subir un archivo","type":"upload"}}});
</script>
</body></html>"#;

/// The area has a total-size limit and one existing file without a size.
const AREA_FORM: &str = r#"<html><body>
<form id="mform1" action="https://aulasvirtuales.santotomas.cl/mod/assign/view.php" method="post">
  <input name="id" type="hidden" value="22131066">
  <input name="action" type="hidden" value="savesubmission">
  <input name="sesskey" type="hidden" value="test-sesskey">
  <input value="111111" name="files_filemanager" type="hidden">
</form>
<script>
M.form_filemanager.init(Y, {"itemid":111111,"list":[{"filename":"entrega.pdf","filepath":"/","fullname":"entrega.pdf","size":"","type":"file","url":"https://aulasvirtuales.santotomas.cl/draftfile.php/1/user/draft/111111/entrega.pdf"}],"filecount":1,"maxbytes":"10485760","maxfiles":"10","target":"id_files_filemanager","accepted_types":[],"context":{"id":999},"areamaxbytes":"1000","repositories":{"5":{"id":"5","name":"Subir un archivo","type":"upload"}}});
</script>
</body></html>"#;

struct Inner {
    calls: Vec<String>,
    edits: std::collections::HashMap<i64, String>,
    edit_html: String,
    view_html: String,
    view_after: String,
    confirm_html: String,
    save_html: String,
    grade_html: String,
    draft_list: Vec<DraftFile>,
    upload: UploadOutcome,
    save_error: bool,
    /// The login is gone until this is cleared.
    logged_out: bool,
    save_fields: Vec<(String, String)>,
    comments: Vec<MoodleComment>,
    comment_saved: bool,
    confirm_errors: usize,
    delay: Option<Duration>,
    saved: bool,
}

struct FakeClient {
    inner: Mutex<Inner>,
}

impl FakeClient {
    fn new() -> Self {
        let client = Self::new_with_form(include_str!("fixtures/moodle/assign_edit_22131066.html"));
        {
            let mut inner = client.lock();
            inner.edits.insert(
                21_944_364,
                include_str!("fixtures/moodle/assign_edit_21944364.html").to_string(),
            );
            inner.edits.insert(
                20_191_231,
                include_str!("fixtures/moodle/assign_edit_20191231.html").to_string(),
            );
        }
        client
    }

    fn new_with_form(edit_html: &str) -> Self {
        Self {
            inner: Mutex::new(Inner {
                calls: Vec::new(),
                edits: std::collections::HashMap::new(),
                edit_html: edit_html.to_string(),
                view_html: include_str!("fixtures/moodle/assign_view_22131066.html").to_string(),
                view_after: SUBMITTED_VIEW.to_string(),
                confirm_html: include_str!("fixtures/moodle/assign_confirm.html").to_string(),
                // `savesubmission` keeps a draft while drafts are enabled; the
                // confirmation is what turns it into a submission.
                save_html: DRAFT_VIEW.to_string(),
                grade_html: SUBMITTED_VIEW.to_string(),
                draft_list: Vec::new(),
                upload: UploadOutcome {
                    file: Some("entrega.pdf".to_string()),
                    error: None,
                    renamed_from: None,
                },
                save_error: false,
                logged_out: false,
                save_fields: Vec::new(),
                comments: Vec::new(),
                comment_saved: true,
                confirm_errors: 0,
                delay: None,
                saved: false,
            }),
        }
    }

    /// The save keeps a draft and the confirmation page never shows a form.
    fn new_without_confirmation() -> Self {
        let client = Self::new();
        {
            let mut inner = client.lock();
            inner.save_html = DRAFT_VIEW.to_string();
            inner.view_after = DRAFT_VIEW.to_string();
            inner.confirm_html = "<html><body><p>Sin confirmación</p></body></html>".to_string();
        }
        client
    }

    /// The edit form lists a file that the draft area no longer holds.
    fn new_with_short_list() -> Self {
        let client = Self::new();
        {
            let mut inner = client.lock();
            inner.edits.insert(
                22_131_066,
                include_str!("fixtures/moodle/assign_edit_21944364.html").to_string(),
            );
            inner.draft_list.clear();
        }
        client
    }

    /// The save times out but the page already shows the submission.
    fn new_with_save_error() -> Self {
        let client = Self::new();
        {
            let mut inner = client.lock();
            inner.save_error = true;
            inner.view_after = SUBMITTED_VIEW.to_string();
        }
        client
    }

    /// The view says the activity is a group submission.
    fn new_with_group_view() -> Self {
        let client = Self::new();
        {
            let mut inner = client.lock();
            inner.view_html = include_str!("fixtures/moodle/assign_view_group.html").to_string();
        }
        client
    }

    /// The confirmation POST answers `grade_html`, and the page a re-read sees
    /// afterwards is `view_after`.
    fn new_with_confirmation_answer(grade_html: &str, view_after: &str) -> Self {
        let client = Self::new();
        {
            let mut inner = client.lock();
            inner.grade_html = grade_html.to_string();
            inner.view_after = view_after.to_string();
        }
        client
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn calls(&self) -> Vec<String> {
        self.lock().calls.clone()
    }

    fn record(&self, call: &str) {
        self.lock().calls.push(call.to_string());
    }
}

#[async_trait]
impl SubmissionClient for FakeClient {
    async fn fetch_view(&self, _cmid: i64) -> Result<String, AppError> {
        self.record("view");
        let inner = self.lock();
        Ok(if inner.saved {
            inner.view_after.clone()
        } else {
            inner.view_html.clone()
        })
    }

    async fn fetch_edit_form(&self, cmid: i64) -> Result<String, AppError> {
        self.record("edit");
        let inner = self.lock();
        Ok(inner
            .edits
            .get(&cmid)
            .cloned()
            .unwrap_or_else(|| inner.edit_html.clone()))
    }

    async fn fetch_confirm(&self, _cmid: i64) -> Result<String, AppError> {
        self.record("fetch_confirm");
        let mut inner = self.lock();
        if inner.confirm_errors > 0 {
            inner.confirm_errors -= 1;
            return Err(AppError::Network("timeout".into()));
        }
        Ok(inner.confirm_html.clone())
    }

    async fn fetch_upload_repository(&self, _form: &SubmissionForm) -> Result<String, AppError> {
        self.record("upload_repository");
        Ok("5".to_string())
    }

    async fn upload_draft_file(
        &self,
        _target: &UploadTarget,
        _path: &Path,
    ) -> Result<UploadOutcome, AppError> {
        self.record("upload");
        Ok(self.lock().upload.clone())
    }

    async fn delete_draft_file(&self, _target: &UploadTarget, _name: &str) -> Result<(), AppError> {
        self.record("delete");
        Ok(())
    }

    async fn list_draft_files(&self, _target: &UploadTarget) -> Result<Vec<DraftFile>, AppError> {
        self.record("list");
        let delay = self.lock().delay;
        if let Some(delay) = delay {
            tokio::time::sleep(delay).await;
        }
        let inner = self.lock();
        if inner.logged_out {
            return Err(AppError::Unauthorized);
        }
        Ok(inner.draft_list.clone())
    }

    async fn save_submission(
        &self,
        _target: &FormTarget,
        fields: &[(String, String)],
    ) -> Result<String, AppError> {
        let mut inner = self.lock();
        inner.calls.push("save".to_string());
        inner.save_fields = fields.to_vec();
        inner.saved = true;
        if inner.save_error {
            return Err(AppError::Network("timeout".into()));
        }
        Ok(inner.save_html.clone())
    }

    async fn submit_for_grading(
        &self,
        _target: &FormTarget,
        _fields: &[(String, String)],
    ) -> Result<String, AppError> {
        let mut inner = self.lock();
        inner.calls.push("confirm".to_string());
        Ok(inner.grade_html.clone())
    }

    async fn get_comments(&self, _target: &CommentTarget) -> Result<Vec<MoodleComment>, AppError> {
        self.record("comments");
        Ok(self.lock().comments.clone())
    }

    async fn add_comment(&self, _target: &CommentTarget, content: &str) -> Result<(), AppError> {
        let mut inner = self.lock();
        inner.calls.push("add_comment".to_string());
        if inner.comment_saved {
            inner.comments.push(MoodleComment {
                id: "99".to_string(),
                content: content.to_string(),
                time: None,
            });
        }
        Ok(())
    }
}

/// The tests of this binary run at the same time and reuse names, so each call
/// gets a path of its own.
fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "rust-app-submission-{}-{name}",
        uuid::Uuid::new_v4()
    ));
    std::fs::write(&path, bytes).unwrap();
    path
}

fn cleanup(paths: &[PathBuf]) {
    for path in paths {
        let _ = std::fs::remove_file(path);
    }
}

/// The stable code of a coded refusal; anything else is a test bug.
fn failure_code<T: std::fmt::Debug>(result: Result<T, SubmissionError>) -> &'static str {
    match result.expect_err("a coded failure") {
        SubmissionError::Failure(failure) => failure.code,
        SubmissionError::App(error) => panic!("expected a coded failure, got {error:?}"),
    }
}

fn coded(error: SubmissionError) -> &'static str {
    match error {
        SubmissionError::Failure(failure) => failure.code,
        SubmissionError::App(error) => panic!("expected a coded failure, got {error:?}"),
    }
}

fn field(fields: &[(String, String)], name: &str) -> Option<String> {
    fields
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
}

fn empty_form() -> SubmissionForm {
    SubmissionForm {
        action: "https://aulasvirtuales.santotomas.cl/mod/assign/view.php".to_string(),
        hidden: Vec::new(),
        sesskey: "test-sesskey".to_string(),
        cmid: 1,
        user_id: 1,
        itemid: "1".to_string(),
        repo_id: "5".to_string(),
        client_id: "test-client".to_string(),
        context_id: 1,
        max_files: None,
        max_bytes: None,
        max_area_bytes: None,
        accepted_types: Vec::new(),
        has_files: false,
        has_online_text: false,
        online_text: String::new(),
        online_text_format: 0,
        online_text_itemid: String::new(),
        requires_statement: false,
        statement_html: None,
        existing_files: Vec::new(),
    }
}

fn comment_target() -> CommentTarget {
    CommentTarget {
        itemid: "1".to_string(),
        area: "submission_comments".to_string(),
        course_id: 1,
        context_id: 1,
        component: "assignsubmission_comments".to_string(),
        client_id: "client1".to_string(),
    }
}

#[tokio::test]
async fn begin_keeps_the_form_limits_and_existing_files() {
    let client = Arc::new(FakeClient::new());
    let service = SubmissionService::new(client);
    let form = service.begin("assign:22131066", 22131066).await.unwrap();

    assert!(!form.session_id.is_empty());
    assert_eq!(form.max_files, Some(10));
    assert_eq!(form.max_bytes, Some(10_485_760));
    assert!(!form.has_online_text);
}

#[tokio::test]
async fn upload_rejects_more_than_maxfiles() {
    let client = Arc::new(FakeClient::new());
    let client_handle = Arc::clone(&client);
    let service = SubmissionService::new(client);
    let form = service.begin("assign:21944364", 21944364).await.unwrap();
    let path = temp_file("extra.txt", b"x");

    let error = service
        .upload_file(&form.session_id, &path)
        .await
        .unwrap_err();
    assert_eq!(error.code(), Some("max_files"));
    assert!(error.to_string().contains("max"));
    assert!(
        !client_handle.calls().iter().any(|call| call == "upload"),
        "the file must be rejected before the request"
    );
    cleanup(&[path]);
}

#[tokio::test]
async fn submit_saves_the_draft_and_confirms_it() {
    let client = Arc::new(FakeClient::new());
    let client_handle = Arc::clone(&client);
    let service = SubmissionService::new(client);
    let form = service.begin("assign:22131066", 22131066).await.unwrap();
    let run = service
        .submit(&form.session_id, "Respuesta", true)
        .await
        .unwrap();

    assert_eq!(run.state, SubmitState::Submitted);
    let calls = client_handle.calls();
    assert!(calls.iter().any(|call| call == "save"));
    assert!(calls.iter().any(|call| call == "confirm"));
}

#[tokio::test]
async fn a_failed_confirmation_is_reported_as_a_draft() {
    let client = Arc::new(FakeClient::new_without_confirmation());
    let service = SubmissionService::new(client);
    let form = service.begin("assign:22131066", 22131066).await.unwrap();
    let run = service
        .submit(&form.session_id, "Respuesta", true)
        .await
        .unwrap();

    assert_eq!(run.state, SubmitState::DraftNotConfirmed);
    assert_eq!(run.code.as_deref(), Some("confirm_failed"));
}

#[tokio::test]
async fn a_missing_draft_file_aborts_before_saving() {
    let client = Arc::new(FakeClient::new_with_short_list());
    let client_handle = Arc::clone(&client);
    let service = SubmissionService::new(client);
    let form = service.begin("assign:22131066", 22131066).await.unwrap();
    let run = service
        .submit(&form.session_id, "Respuesta", true)
        .await
        .unwrap();

    assert_eq!(run.state, SubmitState::Failed);
    assert_eq!(run.code.as_deref(), Some("file_missing"));
    assert!(
        !client_handle.calls().iter().any(|call| call == "save"),
        "a missing file must abort before the save"
    );
}

#[test]
fn sanitize_drops_scripts_and_keeps_tables() {
    let html =
        sanitize_html("<p>Hola</p><script>alert(1)</script><table><tr><td>Nota</td></tr></table>");

    assert!(!html.contains("script"));
    assert!(!html.contains("alert"));
    assert!(html.contains("<table>"));
    assert!(html.contains("Nota"));
}

#[test]
fn sanitize_drops_forms_embeds_and_every_attribute() {
    let html = sanitize_html(
        r#"<p class="lead" id="intro" style="color:red" onclick="steal()">Hola <a href="https://evil.test" onmouseover="x()">enlace</a></p><iframe src="https://evil.test"></iframe><form action="/x"><input name="a" value="b"></form><img src="x.png">"#,
    );

    for forbidden in [
        "class",
        "id=",
        "style",
        "onclick",
        "onmouseover",
        "href",
        "src",
        "iframe",
        "form",
        "input",
        "img",
    ] {
        assert!(!html.contains(forbidden), "kept {forbidden}: {html}");
    }
    assert!(html.contains("Hola"));
    assert!(html.contains("enlace"));
}

#[test]
fn text_to_html_escapes_and_keeps_paragraphs() {
    assert_eq!(
        text_to_html("Hola\nmundo\n\nOtra <b>"),
        "<p>Hola<br>mundo</p><p>Otra &lt;b&gt;</p>"
    );
    assert_eq!(text_to_html("  \n "), "");
    assert_eq!(text_to_html("a & b"), "<p>a &amp; b</p>");
}

#[test]
fn the_store_forgets_expired_sessions() {
    let store = SubmissionStore::new();
    let expired = SubmissionSession {
        activity_id: "assign:1".to_string(),
        cmid: 1,
        form: empty_form(),
        comment_target: None,
        files: Vec::new(),
        requires_statement: false,
        statement_html: None,
        group_submission: false,
        picked: std::collections::HashSet::new(),
        expires_at: Instant::now() - Duration::from_secs(1),
        submitting: false,
    };
    store.insert("expired".to_string(), expired);

    assert!(store.get("expired").is_none());
}

#[tokio::test]
async fn begin_replaces_the_session_of_the_same_activity() {
    let client = Arc::new(FakeClient::new());
    let service = SubmissionService::new(client);
    let first = service.begin("assign:22131066", 22131066).await.unwrap();
    let second = service.begin("assign:22131066", 22131066).await.unwrap();

    assert_ne!(first.session_id, second.session_id);
    assert_eq!(
        failure_code(service.dialog_extensions(&first.session_id).await),
        "session_expired"
    );
    assert!(service.dialog_extensions(&second.session_id).await.is_ok());
}

#[tokio::test]
async fn a_second_submit_while_one_is_in_flight_is_refused() {
    let client = Arc::new(FakeClient::new());
    client.lock().delay = Some(Duration::from_millis(40));
    let service = Arc::new(SubmissionService::new(client));
    let form = service.begin("assign:22131066", 22131066).await.unwrap();

    let (first, second) = tokio::join!(
        service.submit(&form.session_id, "A", true),
        service.submit(&form.session_id, "B", true),
    );
    let first = first.unwrap();
    let second = second.unwrap();

    assert!(matches!(
        first.state,
        SubmitState::Submitted | SubmitState::Failed
    ));
    assert!(matches!(
        second.state,
        SubmitState::Submitted | SubmitState::Failed
    ));
    let refused = if first.state == SubmitState::Failed {
        first
    } else {
        second
    };
    assert_eq!(refused.state, SubmitState::Failed);
    assert_eq!(refused.code.as_deref(), Some("in_flight"));
}

#[tokio::test]
async fn a_submit_without_a_login_can_be_repeated_after_reconnecting() {
    let client = Arc::new(FakeClient::new());
    client.lock().logged_out = true;
    let service = SubmissionService::new(client.clone());
    let form = service.begin("assign:22131066", 22131066).await.unwrap();
    let file = temp_file("entrega.pdf", b"%PDF-1.4");
    service.upload_file(&form.session_id, &file).await.unwrap();

    let refused = service.submit(&form.session_id, "Respuesta", true).await;
    assert!(matches!(refused, Err(AppError::Unauthorized)));
    assert!(!client.calls().contains(&"save".to_string()));

    // The same editor, with the file it had already uploaded.
    {
        let mut inner = client.lock();
        inner.logged_out = false;
        inner.draft_list = vec![DraftFile {
            name: "entrega.pdf".into(),
            size: Some(8),
            url: None,
        }];
    }
    let run = service
        .submit(&form.session_id, "Respuesta", true)
        .await
        .unwrap();
    assert_eq!(run.state, SubmitState::Submitted);
    cleanup(&[file]);
}

#[tokio::test]
async fn a_timed_out_save_reports_the_re_read_state() {
    let client = Arc::new(FakeClient::new_with_save_error());
    let client_handle = Arc::clone(&client);
    let service = SubmissionService::new(client);
    let form = service.begin("assign:22131066", 22131066).await.unwrap();

    let run = service
        .submit(&form.session_id, "Respuesta", true)
        .await
        .unwrap();

    assert_eq!(run.state, SubmitState::Submitted);
    assert!(run.view_html.is_some());
    let reads = client_handle
        .calls()
        .iter()
        .filter(|call| *call == "view")
        .count();
    assert!(reads >= 2, "the service must re-read before reporting");
}

#[tokio::test]
async fn an_uploaded_archive_is_verified_in_the_draft_list() {
    let client = Arc::new(FakeClient::new());
    {
        let mut inner = client.lock();
        inner.upload = UploadOutcome {
            file: Some("datos.zip".to_string()),
            error: None,
            renamed_from: None,
        };
        inner.draft_list = vec![DraftFile {
            name: "datos.zip".to_string(),
            size: Some(4),
            url: None,
        }];
    }
    let service = SubmissionService::new(client.clone());
    let form = service.begin("assign:22131066", 22131066).await.unwrap();
    let path = temp_file("datos.zip", b"PK\x03\x04");
    service.upload_file(&form.session_id, &path).await.unwrap();

    let run = service.submit(&form.session_id, "", true).await.unwrap();

    assert_eq!(run.state, SubmitState::Submitted);
    assert!(client.calls().iter().any(|call| call == "save"));
    cleanup(&[path]);
}

#[tokio::test]
async fn upload_uses_the_renamed_duplicate_and_delete_returns_the_rest() {
    let client = Arc::new(FakeClient::new_with_form(PDF_ONLY_FORM));
    client.lock().upload = UploadOutcome {
        file: Some("entrega (1).pdf".to_string()),
        error: None,
        renamed_from: Some("entrega.pdf".to_string()),
    };
    let service = SubmissionService::new(client.clone());
    let form = service.begin("assign:22131066", 22131066).await.unwrap();
    let path = temp_file("entrega.pdf", b"%PDF-1.4");

    let uploaded = service.upload_file(&form.session_id, &path).await.unwrap();
    assert_eq!(uploaded.name, "entrega (1).pdf");
    assert_eq!(uploaded.size, Some(8));

    let remaining = service
        .delete_file(&form.session_id, "entrega (1).pdf")
        .await
        .unwrap();
    assert!(remaining.is_empty());
    assert!(client.calls().iter().any(|call| call == "delete"));
    assert_eq!(
        failure_code(service.delete_file(&form.session_id, "otro.pdf").await),
        "file_not_found"
    );
    cleanup(&[path]);
}

#[tokio::test]
async fn upload_validation_rejects_type_and_size_before_the_request() {
    let client = Arc::new(FakeClient::new_with_form(PDF_ONLY_FORM));
    let service = SubmissionService::new(client.clone());
    let form = service.begin("assign:22131066", 22131066).await.unwrap();
    let text = temp_file("notas.txt", b"x");

    let error = service
        .upload_file(&form.session_id, &text)
        .await
        .unwrap_err();
    assert_eq!(error.code(), Some("file_type"));
    assert!(!client.calls().iter().any(|call| call == "upload"));

    let client = Arc::new(FakeClient::new_with_form(TINY_FORM));
    let service = SubmissionService::new(client.clone());
    let form = service.begin("assign:22131066", 22131066).await.unwrap();
    let big = temp_file("grande.pdf", b"%PDF-1.4 with more than ten bytes");

    let error = service
        .upload_file(&form.session_id, &big)
        .await
        .unwrap_err();
    assert_eq!(error.code(), Some("file_too_large"));
    assert!(!client.calls().iter().any(|call| call == "upload"));
    cleanup(&[text, big]);
}

#[tokio::test]
async fn dialog_extensions_expand_a_type_group() {
    let client = Arc::new(FakeClient::new_with_form(include_str!(
        "fixtures/moodle/assign_edit_20191231.html"
    )));
    let service = SubmissionService::new(client);
    let form = service.begin("assign:20191231", 20191231).await.unwrap();

    let extensions = service.dialog_extensions(&form.session_id).await.unwrap();
    assert!(extensions.iter().any(|extension| extension == "pdf"));
    assert!(extensions.iter().any(|extension| extension == "docx"));
    assert!(!extensions.iter().any(|extension| extension == "exe"));
    assert_eq!(form.accepted_types, vec!["document".to_string()]);
}

#[tokio::test]
async fn submit_sends_the_online_text_statement_and_hidden_fields() {
    let client = Arc::new(FakeClient::new_with_form(TEXT_AND_STATEMENT_FORM));
    let service = SubmissionService::new(client.clone());
    let form = service.begin("assign:22131066", 22131066).await.unwrap();
    assert!(form.requires_statement);
    assert!(form.has_online_text);

    let run = service
        .submit(&form.session_id, "Hola\n\nmundo", true)
        .await
        .unwrap();

    assert_eq!(run.state, SubmitState::Submitted);
    let fields = client.lock().save_fields.clone();
    assert_eq!(
        field(&fields, "onlinetext_editor[text]").as_deref(),
        Some("<p>Hola</p><p>mundo</p>")
    );
    assert_eq!(
        field(&fields, "onlinetext_editor[format]").as_deref(),
        Some("1")
    );
    assert_eq!(
        field(&fields, "onlinetext_editor[itemid]").as_deref(),
        Some("222222")
    );
    assert_eq!(field(&fields, "submissionstatement").as_deref(), Some("1"));
    assert_eq!(
        field(&fields, "files_filemanager").as_deref(),
        Some("111111")
    );
    assert_eq!(
        field(&fields, "submitbutton").as_deref(),
        Some("Guardar cambios")
    );
    assert_eq!(
        field(&fields, "lastmodified").as_deref(),
        Some("1790807007")
    );
}

#[tokio::test]
async fn submit_requires_the_statement() {
    let client = Arc::new(FakeClient::new_with_form(TEXT_AND_STATEMENT_FORM));
    let service = SubmissionService::new(client.clone());
    let form = service.begin("assign:22131066", 22131066).await.unwrap();

    let run = service.submit(&form.session_id, "", false).await.unwrap();

    assert_eq!(run.state, SubmitState::Failed);
    assert_eq!(run.code.as_deref(), Some("statement_required"));
    assert!(!client.calls().iter().any(|call| call == "save"));
}

#[tokio::test]
async fn begin_refuses_a_page_without_an_edit_form() {
    let client = Arc::new(FakeClient::new_with_form(include_str!(
        "fixtures/moodle/assign_edit_nopermission.html"
    )));
    let service = SubmissionService::new(client);

    assert_eq!(
        coded(
            service
                .begin("assign:22129294", 22129294)
                .await
                .unwrap_err()
        ),
        "not_editable"
    );
}

#[tokio::test]
async fn a_group_view_is_never_started() {
    let client = Arc::new(FakeClient::new_with_group_view());
    let client_handle = Arc::clone(&client);
    let service = SubmissionService::new(client);

    assert_eq!(
        coded(
            service
                .begin("assign:22131066", 22131066)
                .await
                .unwrap_err()
        ),
        "group_not_supported"
    );
    let calls = client_handle.calls();
    assert!(!calls.iter().any(|call| call == "save"));
    assert!(!calls.iter().any(|call| call == "upload"));
}

#[tokio::test]
async fn begin_is_refused_while_a_submit_is_in_flight() {
    let client = Arc::new(FakeClient::new());
    client.lock().delay = Some(Duration::from_millis(200));
    let service = Arc::new(SubmissionService::new(client));
    let form = service.begin("assign:22131066", 22131066).await.unwrap();

    let running = {
        let service = Arc::clone(&service);
        let session_id = form.session_id.clone();
        tokio::spawn(async move { service.submit(&session_id, "", true).await })
    };
    tokio::time::sleep(Duration::from_millis(60)).await;

    assert_eq!(
        coded(
            service
                .begin("assign:22131066", 22131066)
                .await
                .unwrap_err()
        ),
        "in_flight"
    );

    let run = running.await.unwrap().unwrap();
    assert_eq!(run.state, SubmitState::Submitted);
}

#[tokio::test]
async fn add_comment_re_reads_and_reports_a_comment_that_did_not_land() {
    let client = Arc::new(FakeClient::new());
    let service = SubmissionService::new(client.clone());

    service
        .add_comment(22131066, "Revisar el formato")
        .await
        .unwrap();
    let calls = client.calls();
    assert!(calls.iter().any(|call| call == "add_comment"));
    assert!(
        calls.iter().filter(|call| *call == "view").count() >= 2,
        "the add path must re-read the page"
    );
    assert!(
        calls.iter().filter(|call| *call == "comments").count() >= 2,
        "the add path must compare the list before and after"
    );

    let client = Arc::new(FakeClient::new());
    client.lock().comment_saved = false;
    let service = SubmissionService::new(client);
    assert!(service.add_comment(22131066, "Revisar").await.is_err());
}

#[tokio::test]
async fn a_failed_comment_add_is_not_masked_by_an_identical_old_comment() {
    let client = Arc::new(FakeClient::new());
    client.lock().comments = vec![MoodleComment {
        id: "41".to_string(),
        content: "Revisar el formato".to_string(),
        time: None,
    }];
    client.lock().comment_saved = false;
    let service = SubmissionService::new(client);

    assert!(
        service
            .add_comment(22131066, "Revisar el formato")
            .await
            .is_err(),
        "the same text already existed: only a new entry proves the add"
    );
}

#[tokio::test]
async fn get_comments_delegates_with_the_parsed_target() {
    let client = Arc::new(FakeClient::new());
    client.lock().comments = vec![MoodleComment {
        id: "7".to_string(),
        content: "Hola".to_string(),
        time: Some("1".to_string()),
    }];
    let service = SubmissionService::new(client.clone());

    let comments = service.get_comments(&comment_target()).await.unwrap();
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].id, "7");
}

#[tokio::test]
async fn the_existing_online_text_round_trips_without_literal_tags() {
    let client = Arc::new(FakeClient::new_with_form(include_str!(
        "fixtures/moodle/assign_edit_onlinetext.html"
    )));
    let service = SubmissionService::new(client.clone());
    let form = service.begin("assign:22131066", 22131066).await.unwrap();

    assert_eq!(form.online_text, "Hola mundo\n\nSegundo párrafo");

    let run = service
        .submit(&form.session_id, &form.online_text, true)
        .await
        .unwrap();

    assert_eq!(run.state, SubmitState::Submitted);
    let fields = client.lock().save_fields.clone();
    assert_eq!(
        field(&fields, "onlinetext_editor[text]").as_deref(),
        Some("<p>Hola mundo</p><p>Segundo párrafo</p>")
    );
    assert!(
        !field(&fields, "onlinetext_editor[text]")
            .unwrap_or_default()
            .contains("&lt;"),
        "the prefilled HTML must not be re-escaped"
    );
}

#[tokio::test]
async fn an_empty_online_text_clears_the_field() {
    for clearing in ["", "   \n  "] {
        let client = Arc::new(FakeClient::new_with_form(include_str!(
            "fixtures/moodle/assign_edit_onlinetext.html"
        )));
        let service = SubmissionService::new(client.clone());
        let form = service.begin("assign:22131066", 22131066).await.unwrap();

        let run = service
            .submit(&form.session_id, clearing, true)
            .await
            .unwrap();

        assert_eq!(run.state, SubmitState::Submitted);
        let fields = client.lock().save_fields.clone();
        assert_eq!(
            field(&fields, "onlinetext_editor[text]").as_deref(),
            Some(""),
            "an empty editor must clear the text"
        );
        assert_eq!(
            field(&fields, "onlinetext_editor[format]").as_deref(),
            Some("1")
        );
    }
}

#[tokio::test]
async fn an_assignment_without_a_file_area_refuses_the_upload() {
    let client = Arc::new(FakeClient::new_with_form(ONLINE_TEXT_ONLY_FORM));
    let service = SubmissionService::new(client.clone());
    let form = service.begin("assign:22131066", 22131066).await.unwrap();
    assert!(!form.has_files);

    let path = temp_file("entrega.pdf", b"%PDF-1.4");
    assert_eq!(
        failure_code(service.upload_file(&form.session_id, &path).await),
        "no_files"
    );
    assert!(!client.calls().iter().any(|call| call == "upload"));
    cleanup(&[path]);
}

#[tokio::test]
async fn an_archive_type_group_accepts_a_zip_and_rejects_a_pdf() {
    let client = Arc::new(FakeClient::new_with_form(ARCHIVE_FORM));
    client.lock().upload = UploadOutcome {
        file: Some("datos.zip".to_string()),
        error: None,
        renamed_from: None,
    };
    let service = SubmissionService::new(client.clone());
    let form = service.begin("assign:22131066", 22131066).await.unwrap();
    assert_eq!(form.accepted_types, vec!["archive".to_string()]);

    let zip = temp_file("datos.zip", b"PK\x03\x04");
    let uploaded = service.upload_file(&form.session_id, &zip).await.unwrap();
    assert_eq!(uploaded.name, "datos.zip");

    let pdf = temp_file("entrega.pdf", b"%PDF-1.4");
    assert_eq!(
        failure_code(service.upload_file(&form.session_id, &pdf).await),
        "file_type"
    );
    cleanup(&[zip, pdf]);
}

#[tokio::test]
async fn a_closed_assignment_reports_the_closed_code() {
    let client = Arc::new(FakeClient::new_with_form(include_str!(
        "fixtures/moodle/assign_edit_nopermission.html"
    )));
    client.lock().view_html = include_str!("fixtures/moodle/assign_view_closed.html").to_string();
    let service = SubmissionService::new(client);

    assert_eq!(
        coded(
            service
                .begin("assign:22042887", 22042887)
                .await
                .unwrap_err()
        ),
        "closed"
    );
}

#[tokio::test]
async fn an_unknown_file_size_is_refused_against_the_area_limit() {
    let client = Arc::new(FakeClient::new_with_form(AREA_FORM));
    let service = SubmissionService::new(client.clone());
    let form = service.begin("assign:22131066", 22131066).await.unwrap();
    assert_eq!(form.existing_files.len(), 1);
    assert_eq!(form.existing_files[0].size, None);

    let pdf = temp_file("nuevo.pdf", b"%PDF-1.4");
    assert_eq!(
        failure_code(service.upload_file(&form.session_id, &pdf).await),
        "area_unverified"
    );
    assert!(!client.calls().iter().any(|call| call == "upload"));
    cleanup(&[pdf]);
}

#[tokio::test]
async fn a_statement_that_only_the_confirmation_knew_keeps_the_draft() {
    let client = Arc::new(FakeClient::new());
    client.lock().confirm_errors = 1;
    let service = SubmissionService::new(client.clone());

    // The optional confirmation read fails while opening the editor: the edit
    // form alone is enough, so `begin` succeeds without the statement.
    let form = service.begin("assign:22131066", 22131066).await.unwrap();
    assert!(!form.requires_statement);

    let run = service.submit(&form.session_id, "", false).await.unwrap();

    assert_eq!(run.state, SubmitState::DraftNotConfirmed);
    assert!(
        run.message
            .as_deref()
            .unwrap_or_default()
            .contains("statement"),
        "the draft message must name the statement: {run:?}"
    );
    assert!(
        !client.calls().iter().any(|call| call == "confirm"),
        "the confirmation must not be posted without its statement"
    );
}

const ERROR_PAGE: &str = "<html><body><div class=\"errorbox\">Error</div></body></html>";

#[tokio::test]
async fn a_confirmation_that_landed_despite_an_error_page_is_submitted() {
    let client = Arc::new(FakeClient::new_with_confirmation_answer(
        ERROR_PAGE,
        SUBMITTED_VIEW,
    ));
    let client_handle = Arc::clone(&client);
    let service = SubmissionService::new(client);
    let form = service.begin("assign:22131066", 22131066).await.unwrap();

    let run = service.submit(&form.session_id, "", true).await.unwrap();

    assert_eq!(run.state, SubmitState::Submitted);
    assert!(run.view_html.is_some());
    let calls = client_handle.calls();
    let confirm_at = calls.iter().position(|call| call == "confirm").unwrap();
    assert!(
        calls[confirm_at..].iter().any(|call| call == "view"),
        "a confirmation answer that is not a view must be re-read"
    );
}

#[tokio::test]
async fn a_confirmation_that_only_left_a_draft_keeps_the_draft_and_its_page() {
    let client = Arc::new(FakeClient::new_with_confirmation_answer(
        ERROR_PAGE, DRAFT_VIEW,
    ));
    let service = SubmissionService::new(client);
    let form = service.begin("assign:22131066", 22131066).await.unwrap();

    let run = service.submit(&form.session_id, "", true).await.unwrap();

    assert_eq!(run.state, SubmitState::DraftNotConfirmed);
    assert_eq!(run.code.as_deref(), Some("confirm_failed"));
    assert!(
        run.view_html.as_deref().unwrap_or("").contains("Borrador"),
        "the re-read page must travel with the draft outcome"
    );
}

#[tokio::test]
async fn a_save_that_does_not_keep_the_submission_carries_the_page() {
    let client = Arc::new(FakeClient::new());
    {
        let mut inner = client.lock();
        // The save answers a page that parses but does not show a submission:
        // the run is a failure, but it must carry the page so the command can
        // clear the content hash and let the next sync reconcile it.
        inner.save_html = include_str!("fixtures/moodle/assign_view_22131066.html").to_string();
    }
    let service = SubmissionService::new(client);
    let form = service.begin("assign:22131066", 22131066).await.unwrap();

    let run = service.submit(&form.session_id, "", true).await.unwrap();

    assert_eq!(run.state, SubmitState::Failed);
    assert!(
        run.view_html.is_some(),
        "the page the save returned must travel with the failure"
    );
}

#[tokio::test]
async fn an_unverified_confirmation_is_not_reported_as_a_draft() {
    let client = Arc::new(FakeClient::new_with_confirmation_answer(
        ERROR_PAGE,
        include_str!("fixtures/moodle/assign_view_22131066.html"),
    ));
    let service = SubmissionService::new(client);
    let form = service.begin("assign:22131066", 22131066).await.unwrap();

    let run = service.submit(&form.session_id, "", true).await.unwrap();

    assert_eq!(run.state, SubmitState::Failed);
    assert_eq!(run.code.as_deref(), Some("confirm_unverified"));
    assert!(
        run.view_html.is_some(),
        "the page the re-read saw must travel with the failure"
    );
}
