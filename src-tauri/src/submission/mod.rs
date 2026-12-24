pub mod store;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ammonia::Builder;
use contracts::{SubmissionFileDto, SubmissionFormDto, SubmitState};
use regex::Regex;
use scraper::{Html, Selector};

use crate::error::AppError;
use crate::moodle::assign::{
    AssignmentView, CommentTarget, DraftFile, FormTarget, MoodleComment, SubmissionClient,
    SubmissionForm, UploadTarget, parse_assignment_view, parse_confirmation, parse_submission_form,
};
use crate::moodle::models::AssignmentState;

use self::store::{SESSION_TTL, StartOutcome, SubmissionSession, SubmissionStore};

/// A refusal the student can act on. The code is what the UI maps; the message
/// is a fallback for logs and tests, never something a caller should parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmissionFailure {
    pub code: &'static str,
    pub message: String,
}

impl SubmissionFailure {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for SubmissionFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for SubmissionFailure {}

/// What a coded operation can say: an expected refusal with a stable code, or
/// a transport/auth/parse failure that stays an `AppError`.
#[derive(Debug)]
pub enum SubmissionError {
    Failure(SubmissionFailure),
    App(AppError),
}

impl SubmissionError {
    fn failure(code: &'static str, message: impl Into<String>) -> Self {
        Self::Failure(SubmissionFailure::new(code, message))
    }

    /// The stable code when this is an expected refusal.
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Failure(failure) => Some(failure.code),
            Self::App(_) => None,
        }
    }
}

impl std::fmt::Display for SubmissionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failure(failure) => std::fmt::Display::fmt(failure, formatter),
            Self::App(error) => std::fmt::Display::fmt(error, formatter),
        }
    }
}

impl std::error::Error for SubmissionError {}

impl From<AppError> for SubmissionError {
    fn from(error: AppError) -> Self {
        Self::App(error)
    }
}

impl From<SubmissionFailure> for SubmissionError {
    fn from(failure: SubmissionFailure) -> Self {
        Self::Failure(failure)
    }
}

/// The outcome of one `submit` call. `view_html` is the page the service read
/// after the writes, so the caller can build the refreshed detail without
/// another request and without guessing what happened.
#[derive(Debug, Clone, PartialEq)]
pub struct SubmissionRun {
    pub state: SubmitState,
    pub code: Option<String>,
    pub message: Option<String>,
    pub view_html: Option<String>,
}

impl SubmissionRun {
    fn failed(code: &str, message: &str) -> Self {
        Self {
            state: SubmitState::Failed,
            code: Some(code.to_string()),
            message: Some(message.to_string()),
            view_html: None,
        }
    }

    fn submitted(view_html: String) -> Self {
        Self {
            state: SubmitState::Submitted,
            code: None,
            message: None,
            view_html: Some(view_html),
        }
    }

    fn draft_not_confirmed(message: &str) -> Self {
        Self {
            state: SubmitState::DraftNotConfirmed,
            code: Some("confirm_failed".to_string()),
            message: Some(message.to_string()),
            view_html: None,
        }
    }

    /// Attaches the page a re-read produced, even for a draft or a failure: the
    /// caller refreshes from it instead of showing a guess.
    fn with_view(mut self, view_html: Option<String>) -> Self {
        self.view_html = view_html;
        self
    }
}

/// Owns the short-lived submission sessions and drives the writes against the
/// `SubmissionClient`. The client is a trait so the tests never touch the
/// network.
pub struct SubmissionService {
    client: Arc<dyn SubmissionClient>,
    store: SubmissionStore,
}

impl SubmissionService {
    pub fn new(client: Arc<dyn SubmissionClient>) -> Self {
        Self {
            client,
            store: SubmissionStore::new(),
        }
    }

    pub async fn view(&self, cmid: i64) -> Result<String, AppError> {
        self.client.fetch_view(cmid).await
    }

    pub async fn edit_form(&self, cmid: i64) -> Result<String, AppError> {
        self.client.fetch_edit_form(cmid).await
    }

    /// Opens the editor: fetch and parse the view and the edit form, learn
    /// whether the confirmation will ask for the statement, and keep the
    /// session the rest of the flow needs.
    pub async fn begin(
        &self,
        activity_id: &str,
        cmid: i64,
    ) -> Result<SubmissionFormDto, SubmissionError> {
        if self.store.activity_in_flight(activity_id) {
            return Err(SubmissionError::failure(
                "in_flight",
                "a submission for this assignment is already running",
            ));
        }

        let view_html = self.client.fetch_view(cmid).await?;
        let view = parse_assignment_view(&view_html)?;

        // A group activity is never written, whatever the form offers.
        if view.group_submission {
            return Err(SubmissionError::failure(
                "group_not_supported",
                "group submissions are not supported in this version",
            ));
        }

        let edit_html = self.client.fetch_edit_form(cmid).await?;
        // An absent form is a read-only page (closed, not open, or
        // `error/nopermission`), not a broken parse.
        let Some(mut form) = parse_submission_form(&edit_html)? else {
            return Err(start_refusal(view.state));
        };

        // A failed lookup is not fatal: the editor opens and the upload
        // reports `no_upload_repo`.
        if form.has_files
            && form.repo_id.is_empty()
            && let Ok(repo) = self.client.fetch_upload_repository(&form).await
        {
            form.repo_id = repo;
        }

        // The edit form is the source of truth for the save, but the
        // confirmation page carries the statement when the edit form has none.
        // That page is optional here: the edit form alone opens the editor.
        let statement_html = form.statement_html.clone().map(|html| sanitize_html(&html));
        let (requires_statement, statement_html) = if statement_html.is_some() {
            (form.requires_statement, statement_html)
        } else {
            match self.client.fetch_confirm(cmid).await {
                Ok(html) => match parse_confirmation(&html) {
                    Ok(Some(confirm)) => (
                        form.requires_statement || confirm.requires_statement,
                        confirm.statement_html.map(|html| sanitize_html(&html)),
                    ),
                    _ => (form.requires_statement, None),
                },
                Err(_) => (form.requires_statement, None),
            }
        };

        let session_id = uuid::Uuid::new_v4().to_string();
        let session = SubmissionSession {
            activity_id: activity_id.to_string(),
            cmid,
            form: form.clone(),
            comment_target: view.comment_target.clone(),
            files: form.existing_files.clone(),
            requires_statement,
            statement_html: statement_html.clone(),
            group_submission: view.group_submission,
            picked: HashSet::new(),
            expires_at: std::time::Instant::now() + SESSION_TTL,
            submitting: false,
        };
        if self.store.insert(session_id.clone(), session) == StartOutcome::InFlight {
            return Err(SubmissionError::failure(
                "in_flight",
                "a submission for this assignment is already running",
            ));
        }

        let mut dto = form_dto(&form, &view);
        dto.session_id = session_id;
        dto.expires_at = chrono::Utc::now().timestamp() + SESSION_TTL.as_secs() as i64;
        dto.requires_statement = requires_statement;
        dto.statement_html = statement_html;
        Ok(dto)
    }

    /// Records the files the native picker returned for this session.
    pub fn remember_picked(&self, session_id: &str, paths: Vec<PathBuf>) -> bool {
        self.store.remember_picked(session_id, paths)
    }

    /// `None` means the session is gone; `Some(false)` means the path was not
    /// picked in this session.
    pub fn is_picked(&self, session_id: &str, path: &Path) -> Option<bool> {
        self.store.is_picked(session_id, path)
    }

    /// Validates the file against the parsed form limits before touching the
    /// network: Moodle drops oversized, over-count or mistyped files without
    /// an error, so a 200 is not proof that the file was attached.
    pub async fn upload_file(
        &self,
        session_id: &str,
        path: &Path,
    ) -> Result<SubmissionFileDto, SubmissionError> {
        let session = self.session(session_id)?;
        if session.group_submission {
            return Err(SubmissionError::failure(
                "group_not_supported",
                "group submissions are not supported in this version",
            ));
        }
        let form = &session.form;

        if !form.has_files {
            return Err(SubmissionError::failure(
                "no_files",
                "this assignment does not accept files",
            ));
        }
        if form.repo_id.is_empty() {
            return Err(SubmissionError::failure(
                "no_upload_repo",
                "the assignment form has no upload repository",
            ));
        }

        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| SubmissionError::failure("invalid_file", "the file has no usable name"))?
            .to_string();
        // The OS message carries no path, and the path is never logged.
        let metadata = std::fs::metadata(path).map_err(|error| {
            SubmissionError::failure(
                "file_not_found",
                format!("could not read the selected file: {error}"),
            )
        })?;
        if !metadata.is_file() {
            return Err(SubmissionError::failure(
                "invalid_file",
                "the selected path is not a file",
            ));
        }
        let size = metadata.len();

        if let Some(max) = form.max_bytes
            && size > max
        {
            return Err(SubmissionError::failure(
                "file_too_large",
                format!("the file exceeds the maximum size of {max} bytes"),
            ));
        }

        if let Some(max) = form.max_area_bytes {
            let mut total: u64 = 0;
            for file in &session.files {
                // An unknown size cannot be counted against the area limit, so
                // it is a reason to refuse instead of assuming zero.
                let Some(bytes) = file.size.and_then(|bytes| u64::try_from(bytes).ok()) else {
                    return Err(SubmissionError::failure(
                        "area_unverified",
                        "the existing file sizes cannot be checked against the area limit",
                    ));
                };
                total = total.saturating_add(bytes);
            }
            if total.saturating_add(size) > max {
                return Err(SubmissionError::failure(
                    "area_too_large",
                    format!("the files exceed the maximum total size of {max} bytes"),
                ));
            }
        }

        if let Some(max) = form.max_files
            && session.files.len() as u64 + 1 > max
        {
            return Err(SubmissionError::failure(
                "max_files",
                format!("the assignment accepts a maximum of {max} files"),
            ));
        }

        // An empty list of accepted types means every type is allowed. A
        // non-empty one that expands to nothing fails closed: an unknown bare
        // token is not an extension.
        if !form.accepted_types.is_empty()
            && !allowed_extensions(&form.accepted_types).contains(&extension_of(&name))
        {
            return Err(SubmissionError::failure(
                "file_type",
                "the file type is not accepted by this assignment",
            ));
        }

        let outcome = self
            .client
            .upload_draft_file(&upload_target(form), path)
            .await?;
        let Some(name) = outcome.file else {
            return Err(SubmissionError::failure(
                "upload_rejected",
                outcome
                    .error
                    .unwrap_or_else(|| "the upload was rejected".to_string()),
            ));
        };

        let file = DraftFile {
            name,
            size: Some(i64::try_from(size).unwrap_or(i64::MAX)),
            url: None,
        };
        if !self.store.append_file(session_id, file.clone()) {
            return Err(SubmissionError::failure(
                "session_expired",
                "the submission session expired; open the assignment again",
            ));
        }

        Ok(file_dto(&file))
    }

    /// Removes a name the session knows. A name it does not know is refused,
    /// so a stale UI cannot delete a file the student did not choose.
    pub async fn delete_file(
        &self,
        session_id: &str,
        name: &str,
    ) -> Result<Vec<SubmissionFileDto>, SubmissionError> {
        let session = self.session(session_id)?;
        if session.group_submission {
            return Err(SubmissionError::failure(
                "group_not_supported",
                "group submissions are not supported in this version",
            ));
        }
        if !session.files.iter().any(|file| file.name == name) {
            return Err(SubmissionError::failure(
                "file_not_found",
                "the assignment does not hold that file",
            ));
        }

        self.client
            .delete_draft_file(&upload_target(&session.form), name)
            .await?;

        let remaining = self.store.remove_file(session_id, name).ok_or_else(|| {
            SubmissionError::failure(
                "session_expired",
                "the submission session expired; open the assignment again",
            )
        })?;
        Ok(remaining.iter().map(file_dto).collect())
    }

    /// Saves the draft, re-reads, and confirms it when Moodle kept a draft.
    /// The session is consumed: a retry starts from `begin` again. Only a missing
    /// login keeps it, because Moodle turns the request away before writing: the
    /// student reconnects and sends the same text and files.
    pub async fn submit(
        &self,
        session_id: &str,
        online_text: &str,
        statement: bool,
    ) -> Result<SubmissionRun, AppError> {
        let session = match self.store.claim_submission(session_id) {
            store::SubmitClaim::Claimed(session) => *session,
            store::SubmitClaim::InFlight => {
                return Ok(SubmissionRun::failed(
                    "in_flight",
                    "the submission is already running",
                ));
            }
            store::SubmitClaim::Missing => {
                return Ok(SubmissionRun::failed(
                    "session_expired",
                    "the submission session expired; open the assignment again",
                ));
            }
        };

        let run = self.run(&session, online_text, statement).await;
        match run {
            Err(AppError::Unauthorized) => self.store.release_submission(session_id),
            _ => self.store.remove(session_id),
        }
        run
    }

    pub async fn cancel(&self, session_id: &str) {
        self.store.remove(session_id);
    }

    /// The activity and cmid a live session belongs to. `submit` consumes the
    /// session, so a command that must refresh the local row and the detail
    /// reads them before the write.
    pub fn session_target(&self, session_id: &str) -> Option<(String, i64)> {
        self.store
            .get(session_id)
            .map(|session| (session.activity_id, session.cmid))
    }

    pub async fn get_comments(
        &self,
        target: &CommentTarget,
    ) -> Result<Vec<MoodleComment>, AppError> {
        self.client.get_comments(target).await
    }

    /// `comment_ajax.php` answers JSON even when the comment was refused, so a
    /// non-error response is not proof: the page and its comment list are read
    /// before and after, and only a growing list proves the add.
    pub async fn add_comment(&self, cmid: i64, content: &str) -> Result<(), AppError> {
        let content = content.trim();
        if content.is_empty() {
            return Err(AppError::Internal("the comment is empty".into()));
        }

        let html = self.client.fetch_view(cmid).await?;
        let view = parse_assignment_view(&html)?;
        let target = view.comment_target.ok_or(AppError::Forbidden)?;
        let before = self.client.get_comments(&target).await?;

        self.client.add_comment(&target, content).await?;

        let after_html = self.client.fetch_view(cmid).await?;
        let after_view = parse_assignment_view(&after_html)?;
        let after_target = after_view.comment_target.ok_or(AppError::Forbidden)?;
        let after = self.client.get_comments(&after_target).await?;
        if !comment_landed(&before, &after) {
            return Err(AppError::Parse(
                "Moodle accepted the request but the comment is not on the page".into(),
            ));
        }

        Ok(())
    }

    /// The extensions the native dialog may filter by. Empty means "all
    /// types", which is what the filemanager config says for most assignments.
    pub async fn dialog_extensions(
        &self,
        session_id: &str,
    ) -> Result<Vec<String>, SubmissionError> {
        let session = self.session(session_id)?;
        Ok(allowed_extensions(&session.form.accepted_types)
            .into_iter()
            .map(|extension| extension.trim_start_matches('.').to_string())
            .collect())
    }

    fn session(&self, session_id: &str) -> Result<SubmissionSession, SubmissionFailure> {
        self.store.get(session_id).ok_or_else(|| {
            SubmissionFailure::new(
                "session_expired",
                "the submission session expired; open the assignment again",
            )
        })
    }

    async fn run(
        &self,
        session: &SubmissionSession,
        online_text: &str,
        statement: bool,
    ) -> Result<SubmissionRun, AppError> {
        // The written rule is absolute: no group submission, before any
        // statement check, draft listing or POST.
        if session.group_submission {
            return Ok(SubmissionRun::failed(
                "group_not_supported",
                "group submissions are not supported in this version",
            ));
        }

        let form = &session.form;

        // The review step's checkbox is mandatory when either page demands the
        // statement, and the check happens before any write.
        if session.requires_statement && !statement {
            return Ok(SubmissionRun::failed(
                "statement_required",
                "the statement must be accepted before submitting",
            ));
        }

        let target = upload_target(form);

        // Moodle silently drops a file it does not like: the draft area is the
        // only proof that the save will carry what the student sees.
        let listed = self.client.list_draft_files(&target).await?;
        if names(&listed) != names(&session.files) {
            return Ok(SubmissionRun::failed(
                "file_missing",
                "the draft area does not hold the files the submission expects",
            ));
        }

        let fields = save_fields(form, online_text);
        let form_target = FormTarget {
            action: form.action.clone(),
        };

        let html = match self.client.save_submission(&form_target, &fields).await {
            Ok(html) => html,
            // A timeout is not a failure: the POST may have landed. Re-read
            // before saying anything about what was sent.
            Err(error) => {
                if let Some(run) = self.re_read(session.cmid).await {
                    return Ok(run);
                }
                return Err(error);
            }
        };

        let view = match parse_assignment_view(&html) {
            Ok(view) => view,
            // The POST answered something that is not a view (a re-rendered
            // edit form, an exception page). Re-read once before reporting.
            Err(_) => {
                if let Some((state, page)) = self.re_read_page(session.cmid).await {
                    if let Some(run) = run_for_page(state, page.clone()) {
                        return Ok(run);
                    }
                    return Ok(SubmissionRun::failed(
                        &notice_code(&html, None),
                        "the assignment did not confirm the save",
                    )
                    .with_view(Some(page)));
                }
                return Ok(SubmissionRun::failed(
                    &notice_code(&html, None),
                    "the assignment did not confirm the save",
                ));
            }
        };

        match view.state {
            AssignmentState::Submitted => Ok(SubmissionRun::submitted(html)),
            // `savesubmission` keeps a draft when drafts are enabled: the
            // confirmation is the second half of the flow.
            AssignmentState::Draft | AssignmentState::Reopened => {
                self.confirm(session, statement).await
            }
            _ => Ok(SubmissionRun::failed(
                &notice_code(&html, view.notice.as_deref()),
                "the assignment did not keep the submission",
            )
            // The page is the only evidence of what happened; keep it so the
            // command can clear the content hash and the next sync re-reads.
            .with_view(Some(html))),
        }
    }

    async fn confirm(
        &self,
        session: &SubmissionSession,
        statement: bool,
    ) -> Result<SubmissionRun, AppError> {
        // The draft is already saved: every failure here is a draft outcome,
        // never a failed submission.
        let confirm_html = match self.client.fetch_confirm(session.cmid).await {
            Ok(html) => html,
            Err(_) => {
                return Ok(SubmissionRun::draft_not_confirmed(
                    "the draft was saved but the confirmation page could not be read",
                ));
            }
        };

        let confirm = match parse_confirmation(&confirm_html) {
            Ok(Some(confirm)) => confirm,
            Ok(None) => {
                return Ok(SubmissionRun::draft_not_confirmed(
                    "the draft was saved but Moodle did not offer a confirmation",
                ));
            }
            // A page that does not parse is not "no confirmation": say so.
            Err(_) => {
                return Ok(SubmissionRun::draft_not_confirmed(
                    "the draft was saved but the confirmation page could not be parsed",
                ));
            }
        };

        // The statement was already checked before the save, but a pack can
        // reveal it only on this page. The draft exists, so this is a draft
        // outcome, not a failed submission.
        if confirm.requires_statement && !statement {
            return Ok(SubmissionRun::draft_not_confirmed(
                "the draft was saved but the confirmation requires the statement",
            ));
        }

        let mut fields = confirm.hidden.clone();
        if confirm.requires_statement {
            set_field(&mut fields, "submissionstatement", "1");
        }
        set_field(&mut fields, "submitbutton", "Continuar");

        let target = FormTarget {
            action: confirm.action.clone(),
        };

        let final_html = match self.client.submit_for_grading(&target, &fields).await {
            Ok(html) => html,
            Err(_) => return Ok(self.confirmation_outcome(session.cmid).await),
        };

        match parse_assignment_view(&final_html) {
            Ok(view) if view.state == AssignmentState::Submitted => {
                Ok(SubmissionRun::submitted(final_html))
            }
            // An error page or a re-rendered form can follow a confirmation
            // that landed: the page decides, not the 200.
            _ => Ok(self.confirmation_outcome(session.cmid).await),
        }
    }

    /// The confirmation answer is ambiguous: re-read before reporting. A page
    /// that shows a draft is `DraftNotConfirmed`; a page that shows nothing
    /// decidable is unverified, so the UI refreshes instead of retrying and
    /// risking a second submission.
    async fn confirmation_outcome(&self, cmid: i64) -> SubmissionRun {
        match self.re_read_page(cmid).await {
            Some((state, html)) => run_for_page(state, html.clone()).unwrap_or_else(|| {
                SubmissionRun::failed(
                    "confirm_unverified",
                    "the confirmation answer could not be verified; refresh the assignment before retrying",
                )
                .with_view(Some(html))
            }),
            None => SubmissionRun::failed(
                "confirm_unverified",
                "the confirmation answer could not be verified; refresh the assignment before retrying",
            ),
        }
    }

    /// The authority after an ambiguous answer: only a page that shows the
    /// submission decides the outcome.
    async fn re_read(&self, cmid: i64) -> Option<SubmissionRun> {
        let (state, html) = self.re_read_page(cmid).await?;
        run_for_page(state, html)
    }

    async fn re_read_page(&self, cmid: i64) -> Option<(AssignmentState, String)> {
        let html = self.client.fetch_view(cmid).await.ok()?;
        let view = parse_assignment_view(&html).ok()?;
        Some((view.state, html))
    }
}

/// The coded refusal for a page that offers no edit form.
fn start_refusal(state: AssignmentState) -> SubmissionError {
    match state {
        AssignmentState::Closed => SubmissionError::failure("closed", "the assignment is closed"),
        AssignmentState::NotOpen => {
            SubmissionError::failure("not_open", "the assignment is not open yet")
        }
        _ => SubmissionError::failure("not_editable", "the assignment is not editable"),
    }
}

/// A submitted or draft page becomes a run; anything else leaves the outcome
/// undecided so the caller can decide with the page in hand.
fn run_for_page(state: AssignmentState, html: String) -> Option<SubmissionRun> {
    match state {
        AssignmentState::Submitted => Some(SubmissionRun::submitted(html)),
        AssignmentState::Draft | AssignmentState::Reopened => Some(
            SubmissionRun::draft_not_confirmed(
                "the draft was saved but it was not sent for grading",
            )
            .with_view(Some(html)),
        ),
        _ => None,
    }
}

/// Removes scripts, frames, forms, styles and every attribute; keeps the
/// structural tags the detail renders, tables included.
pub fn sanitize_html(input: &str) -> String {
    const ALLOWED: &[&str] = &[
        "p",
        "br",
        "strong",
        "em",
        "b",
        "i",
        "u",
        "s",
        "sub",
        "sup",
        "ul",
        "ol",
        "li",
        "a",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "table",
        "thead",
        "tbody",
        "tfoot",
        "tr",
        "td",
        "th",
        "caption",
        "colgroup",
        "col",
        "code",
        "pre",
        "blockquote",
        "hr",
        "dl",
        "dt",
        "dd",
        "div",
        "span",
    ];

    let mut builder = Builder::default();
    builder
        .tags(ALLOWED.iter().copied().collect::<HashSet<_>>())
        // Layout attributes of a table are safe and a rubric needs them; every
        // other attribute (no `href`, `src`, `style`, `class`, `id` or `on*`)
        // is dropped, so a link is text and an image is nothing.
        .tag_attributes(HashMap::from([
            ("td", HashSet::from(["colspan", "rowspan"])),
            ("th", HashSet::from(["colspan", "rowspan"])),
            ("col", HashSet::from(["span"])),
            ("ol", HashSet::from(["start"])),
        ]))
        .generic_attributes(HashSet::new())
        .url_schemes(HashSet::new())
        .link_rel(None)
        .strip_comments(true);

    builder.clean(input).to_string()
}

/// Moodle's online text is HTML: the plain textarea must not inject tags.
pub fn text_to_html(input: &str) -> String {
    if input.trim().is_empty() {
        return String::new();
    }

    let escaped = input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    let blank_line = Regex::new(r"\n[ \t]*\n").expect("valid regex");
    blank_line
        .split(&escaped)
        .map(str::trim)
        .filter(|block| !block.is_empty())
        .map(|block| format!("<p>{}</p>", block.replace('\n', "<br>")))
        .collect()
}

/// The editor's textarea carries HTML when the format is HTML or Moodle-auto.
/// Handing it to the UI verbatim and running it through `text_to_html` on save
/// would escape the tags, so the prefilled value is the block-aware plain text
/// the user sees; an unchanged submission round-trips.
fn plain_online_text(form: &SubmissionForm) -> String {
    if matches!(form.online_text_format, 0 | 1) {
        html_to_text(&form.online_text)
    } else {
        form.online_text.clone()
    }
}

/// HTML to text for a textarea: block elements become paragraphs (a blank
/// line), `<br>` a single line break, inline tags disappear, entities decode.
fn html_to_text(input: &str) -> String {
    if input.trim().is_empty() {
        return String::new();
    }

    let breaks = Regex::new(r"(?i)<br\s*/?>").expect("valid regex");
    let with_breaks = breaks.replace_all(input, "\n");
    let fragment = Html::parse_fragment(&with_breaks);
    let blocks = Selector::parse(
        "p, div, h1, h2, h3, h4, h5, h6, li, ul, ol, tr, td, th, table, blockquote, pre, dl, dt, dd",
    )
    .expect("valid selector");

    let mut paragraphs = Vec::new();
    for element in fragment.select(&blocks) {
        // A block that holds blocks contributes nothing itself: the inner
        // blocks carry the text, and reading the outer one would duplicate it.
        if element.select(&blocks).next().is_some() {
            continue;
        }
        let text = element.text().collect::<String>();
        if !text.trim().is_empty() {
            paragraphs.push(text);
        }
    }

    let raw = if paragraphs.is_empty() {
        fragment.root_element().text().collect::<String>()
    } else {
        paragraphs.join("\n\n")
    };

    normalize_lines(&raw)
}

/// Collapses the whitespace of every line, trims the edges and keeps at most
/// one blank line between paragraphs.
fn normalize_lines(raw: &str) -> String {
    let mut lines: Vec<String> = raw
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();

    while lines.first().is_some_and(|line| line.is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }

    let mut out: Vec<String> = Vec::new();
    let mut blank = false;
    for line in lines {
        if line.is_empty() {
            if !blank {
                out.push(String::new());
                blank = true;
            }
        } else {
            out.push(line);
            blank = false;
        }
    }

    out.join("\n")
}

/// The hidden fields the page shipped, with the values the session owns
/// overriding them, plus the button the form expects.
fn save_fields(form: &SubmissionForm, online_text: &str) -> Vec<(String, String)> {
    let mut fields = form.hidden.clone();

    if form.has_files && !form.itemid.is_empty() {
        set_field(&mut fields, "files_filemanager", &form.itemid);
    }

    if form.has_online_text {
        set_field(
            &mut fields,
            "onlinetext_editor[text]",
            &text_to_html(online_text),
        );
        set_field(
            &mut fields,
            "onlinetext_editor[format]",
            &form.online_text_format.to_string(),
        );
        let itemid = if form.online_text_itemid.is_empty() {
            "0"
        } else {
            &form.online_text_itemid
        };
        set_field(&mut fields, "onlinetext_editor[itemid]", itemid);
    }

    // Only the edit form's own checkbox is part of the save; the confirmation
    // has its own form and its own copy of the field.
    if form.requires_statement {
        set_field(&mut fields, "submissionstatement", "1");
    }

    set_field(&mut fields, "submitbutton", "Guardar cambios");
    fields
}

fn set_field(fields: &mut Vec<(String, String)>, name: &str, value: &str) {
    match fields.iter_mut().find(|(key, _)| key == name) {
        Some((_, current)) => *current = value.to_string(),
        None => fields.push((name.to_string(), value.to_string())),
    }
}

/// The editor DTO. The parser keeps the statement raw, so it is sanitized
/// here; `session_id` and `expires_at` belong to `begin`, and a preview built
/// from a detail page carries neither.
///
/// The preview is not the editor: it sees only the edit form, so a statement
/// the confirmation page alone reveals is not known yet. The form `begin`
/// returns is authoritative for `requires_statement` and `statement_html`.
pub fn form_dto(form: &SubmissionForm, view: &AssignmentView) -> SubmissionFormDto {
    SubmissionFormDto {
        session_id: String::new(),
        has_files: form.has_files,
        has_online_text: form.has_online_text,
        online_text: plain_online_text(form),
        existing_files: form.existing_files.iter().map(file_dto).collect(),
        max_files: limit(form.max_files),
        max_bytes: limit(form.max_bytes),
        max_area_bytes: limit(form.max_area_bytes),
        accepted_types: form.accepted_types.clone(),
        requires_statement: form.requires_statement,
        statement_html: form.statement_html.as_deref().map(sanitize_html),
        can_comment: view.comment_target.is_some(),
        expires_at: 0,
    }
}

fn file_dto(file: &DraftFile) -> SubmissionFileDto {
    SubmissionFileDto {
        name: file.name.clone(),
        size: file.size,
        url: file.url.clone(),
    }
}

fn names(files: &[DraftFile]) -> Vec<String> {
    let mut names: Vec<String> = files.iter().map(|file| file.name.clone()).collect();
    names.sort();
    names
}

fn limit(value: Option<u64>) -> Option<i64> {
    value.and_then(|value| i64::try_from(value).ok())
}

fn upload_target(form: &SubmissionForm) -> UploadTarget {
    UploadTarget {
        itemid: form.itemid.clone(),
        repo_id: form.repo_id.clone(),
        context_id: form.context_id,
        max_bytes: form.max_bytes,
        max_area_bytes: form.max_area_bytes,
        accepted_types: form.accepted_types.clone(),
    }
}

/// Moodle sends extensions (`.pdf`) and type groups (`document`, `image`,
/// `audio`, `video`, `archive`, `text`, `html`, `presentation`,
/// `spreadsheet`). A bare token that is not a known group is not an
/// extension: it matches nothing, so the upload fails closed.
const TYPE_GROUPS: &[(&str, &[&str])] = &[
    (
        "document",
        &[
            ".doc", ".docx", ".pdf", ".txt", ".rtf", ".odt", ".ods", ".odp", ".xls", ".xlsx",
            ".csv", ".ppt", ".pptx", ".pages", ".numbers", ".key",
        ],
    ),
    (
        "image",
        &[
            ".jpg", ".jpeg", ".png", ".gif", ".bmp", ".svg", ".webp", ".tif", ".tiff",
        ],
    ),
    (
        "audio",
        &[".mp3", ".wav", ".ogg", ".m4a", ".flac", ".aac", ".wma"],
    ),
    (
        "video",
        &[".mp4", ".mov", ".avi", ".mkv", ".webm", ".wmv", ".m4v"],
    ),
    (
        "archive",
        &[".zip", ".rar", ".7z", ".tar", ".gz", ".tgz", ".bz2"],
    ),
    (
        "text",
        &[
            ".txt", ".csv", ".rtf", ".html", ".htm", ".xml", ".md", ".css", ".json",
        ],
    ),
    ("html", &[".html", ".htm", ".xhtml"]),
    ("presentation", &[".ppt", ".pptx", ".odp", ".key"]),
    (
        "spreadsheet",
        &[".xls", ".xlsx", ".ods", ".csv", ".numbers"],
    ),
];

fn extension_of(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((_, extension)) if !extension.is_empty() => format!(".{}", extension.to_lowercase()),
        _ => String::new(),
    }
}

fn allowed_extensions(accepted: &[String]) -> Vec<String> {
    let mut allowed = Vec::new();
    for token in accepted {
        let token = token.trim().to_lowercase();
        if token.is_empty() {
            continue;
        }
        if let Some((_, group)) = TYPE_GROUPS.iter().find(|(name, _)| *name == token) {
            allowed.extend(group.iter().map(|extension| extension.to_string()));
        } else if let Some(extension) = token.strip_prefix("*.") {
            allowed.push(format!(".{extension}"));
        } else if token.starts_with('.') && token.len() > 1 {
            allowed.push(token);
        }
        // Anything else is not a group and not an extension: it allows nothing.
    }
    allowed.sort();
    allowed.dedup();
    allowed
}

/// `empty`, `closed`, `statement_required`, `submission_modified` or
/// `unknown`, read from the notices the rejected save shows.
fn notice_code(html: &str, notice: Option<&str>) -> String {
    let mut text = notice.unwrap_or("").to_lowercase();
    text.push(' ');
    text.push_str(&notices(html));
    classify_notice(&text)
}

fn classify_notice(text: &str) -> String {
    let contains = |needle: &str| text.contains(needle);

    if contains("cerrad")
        || contains("no se aceptan")
        || contains("no está abierta")
        || contains("not open")
        || contains("closed")
    {
        return "closed".to_string();
    }
    if contains("declaraci") || contains("statement") || contains("own work") {
        return "statement_required".to_string();
    }
    if contains("modificad") || contains("modified") {
        return "submission_modified".to_string();
    }
    if contains("vac")
        || contains("empty")
        || contains("nada que")
        || contains("nothing")
        || contains("debes agregar")
        || contains("must add")
        || contains("at least one")
    {
        return "empty".to_string();
    }
    "unknown".to_string()
}

/// The visible notices of the page, lowercased. It never includes the whole
/// page: the activity description could carry any of these words.
fn notices(html: &str) -> String {
    let doc = Html::parse_document(html);
    let selector =
        Selector::parse(".alert, .notification, .notifymessage, .errorbox, [role=\"alert\"]")
            .expect("valid selector");

    doc.select(&selector)
        .map(|element| {
            element
                .text()
                .collect::<Vec<_>>()
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The proof of a comment is the list growing with an entry the page did not
/// have. Text alone cannot prove it: the same text may already exist (a retry,
/// the teacher's copy), and a failed add must not hide behind it.
fn comment_landed(before: &[MoodleComment], after: &[MoodleComment]) -> bool {
    if after.len() <= before.len() {
        return false;
    }
    let known: HashSet<(&str, &str)> = before
        .iter()
        .map(|comment| (comment.id.as_str(), comment.content.as_str()))
        .collect();
    after
        .iter()
        .any(|comment| !known.contains(&(comment.id.as_str(), comment.content.as_str())))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoWriteClient;

    #[async_trait::async_trait]
    impl SubmissionClient for NoWriteClient {
        async fn fetch_view(&self, _cmid: i64) -> Result<String, AppError> {
            Err(AppError::Internal("unexpected read".into()))
        }

        async fn fetch_edit_form(&self, _cmid: i64) -> Result<String, AppError> {
            Err(AppError::Internal("unexpected read".into()))
        }

        async fn fetch_confirm(&self, _cmid: i64) -> Result<String, AppError> {
            Err(AppError::Internal("unexpected read".into()))
        }

        async fn fetch_upload_repository(
            &self,
            _form: &SubmissionForm,
        ) -> Result<String, AppError> {
            Err(AppError::Internal("unexpected read".into()))
        }

        async fn upload_draft_file(
            &self,
            _target: &UploadTarget,
            _path: &Path,
        ) -> Result<crate::moodle::assign::UploadOutcome, AppError> {
            panic!("a group submission must never upload")
        }

        async fn delete_draft_file(
            &self,
            _target: &UploadTarget,
            _name: &str,
        ) -> Result<(), AppError> {
            panic!("a group submission must never delete")
        }

        async fn list_draft_files(
            &self,
            _target: &UploadTarget,
        ) -> Result<Vec<DraftFile>, AppError> {
            panic!("a group submission must never read the draft area")
        }

        async fn save_submission(
            &self,
            _target: &FormTarget,
            _fields: &[(String, String)],
        ) -> Result<String, AppError> {
            panic!("a group submission must never save")
        }

        async fn submit_for_grading(
            &self,
            _target: &FormTarget,
            _fields: &[(String, String)],
        ) -> Result<String, AppError> {
            panic!("a group submission must never confirm")
        }

        async fn get_comments(
            &self,
            _target: &CommentTarget,
        ) -> Result<Vec<MoodleComment>, AppError> {
            Ok(Vec::new())
        }

        async fn add_comment(
            &self,
            _target: &CommentTarget,
            _content: &str,
        ) -> Result<(), AppError> {
            Ok(())
        }
    }

    fn group_session() -> SubmissionSession {
        SubmissionSession {
            activity_id: "assign:1".to_string(),
            cmid: 1,
            form: SubmissionForm {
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
                has_files: true,
                has_online_text: false,
                online_text: String::new(),
                online_text_format: 0,
                online_text_itemid: String::new(),
                requires_statement: false,
                statement_html: None,
                existing_files: Vec::new(),
            },
            comment_target: None,
            files: Vec::new(),
            requires_statement: false,
            statement_html: None,
            group_submission: true,
            picked: HashSet::new(),
            expires_at: std::time::Instant::now() + SESSION_TTL,
            submitting: false,
        }
    }

    #[tokio::test]
    async fn a_group_session_can_neither_upload_nor_save() {
        let service = SubmissionService::new(Arc::new(NoWriteClient));
        assert_eq!(
            service.store.insert("group".into(), group_session()),
            StartOutcome::Started
        );

        // The upload guard runs before the session is consumed.
        let error = service
            .upload_file("group", Path::new("entrega.pdf"))
            .await
            .unwrap_err();
        assert_eq!(error.code(), Some("group_not_supported"));

        let run = service.submit("group", "", true).await.unwrap();
        assert_eq!(run.state, SubmitState::Failed);
        assert_eq!(run.code.as_deref(), Some("group_not_supported"));
    }

    #[test]
    fn an_unknown_bare_token_allows_nothing() {
        assert!(allowed_extensions(&["unobtainium".to_string()]).is_empty());
        assert!(allowed_extensions(&["pdf".to_string()]).is_empty());
    }

    #[test]
    fn a_closed_or_unopened_page_has_its_own_refusal_code() {
        let code = |state| match start_refusal(state) {
            SubmissionError::Failure(failure) => failure.code,
            SubmissionError::App(_) => panic!("a page refusal is a coded failure"),
        };

        assert_eq!(code(AssignmentState::NotOpen), "not_open");
        assert_eq!(code(AssignmentState::Closed), "closed");
        assert_eq!(code(AssignmentState::New), "not_editable");
        assert_eq!(code(AssignmentState::Submitted), "not_editable");
    }

    #[test]
    fn the_type_groups_expand_to_extensions() {
        assert!(allowed_extensions(&["spreadsheet".to_string()]).contains(&".xlsx".to_string()));
        assert!(allowed_extensions(&["presentation".to_string()]).contains(&".pptx".to_string()));
        assert!(allowed_extensions(&["text".to_string()]).contains(&".txt".to_string()));
        assert!(allowed_extensions(&["html".to_string()]).contains(&".html".to_string()));
        assert!(allowed_extensions(&["archive".to_string()]).contains(&".zip".to_string()));
        assert!(!allowed_extensions(&["spreadsheet".to_string()]).contains(&".pdf".to_string()));
    }

    #[test]
    fn extensions_keep_their_dot_and_lowercase() {
        assert_eq!(
            allowed_extensions(&[".PDF".to_string()]),
            vec![".pdf".to_string()]
        );
        assert_eq!(
            allowed_extensions(&["*.pdf".to_string()]),
            vec![".pdf".to_string()]
        );
        assert_eq!(extension_of("Informe.PDF"), ".pdf");
        assert_eq!(extension_of("sin-extension"), "");
    }

    #[test]
    fn a_blank_line_starts_a_new_paragraph() {
        assert_eq!(
            text_to_html("uno\ncontinúa\n\n dos \n"),
            "<p>uno<br>continúa</p><p>dos</p>"
        );
    }

    #[test]
    fn html_text_keeps_paragraphs_and_line_breaks() {
        assert_eq!(
            html_to_text("<p>Hola <strong>mundo</strong></p><p>Segundo</p>"),
            "Hola mundo\n\nSegundo"
        );
        assert_eq!(html_to_text("<p>uno<br>dos</p>"), "uno\ndos");
        assert_eq!(html_to_text("<div><p>a</p><p>b</p></div>"), "a\n\nb");
        assert_eq!(html_to_text("&lt;p&gt; literal"), "<p> literal");
        assert_eq!(html_to_text("   "), "");
    }

    #[test]
    fn html_text_round_trips_through_the_save_format() {
        let text = html_to_text("<p>Hola <strong>mundo</strong></p><p>Dos</p>");
        assert_eq!(text, "Hola mundo\n\nDos");
        assert_eq!(
            text_to_html(&text),
            "<p>Hola mundo</p><p>Dos</p>",
            "no literal tags after the round trip"
        );
    }

    #[test]
    fn notices_are_classified() {
        let closed = "<div role=\"main\"><div class=\"alert\">La entrega está cerrada.</div></div>";
        assert_eq!(notice_code(closed, None), "closed");
        assert_eq!(
            notice_code("<p>Hola</p>", Some("Debes aceptar la declaración.")),
            "statement_required"
        );
        assert_eq!(
            notice_code("<p>Nada</p>", Some("La entrega fue modificada")),
            "submission_modified"
        );
        assert_eq!(notice_code("<p>Hola</p>", None), "unknown");
    }

    #[test]
    fn a_comment_is_proved_by_the_list_growing_with_a_new_entry() {
        let comment = |id: &str, content: &str| MoodleComment {
            id: id.to_string(),
            content: content.to_string(),
            time: None,
        };

        let before = vec![comment("1", "Hola")];
        let after_failed = vec![comment("1", "Hola")];
        assert!(!comment_landed(&before, &after_failed));

        // The same text twice must not prove the add: only the new id does.
        let after = vec![comment("1", "Hola"), comment("2", "Hola")];
        assert!(comment_landed(&before, &after));

        let after_new = vec![comment("1", "Hola"), comment("2", "Otra")];
        assert!(comment_landed(&before, &after_new));
    }

    #[test]
    fn a_script_inside_a_table_is_still_removed() {
        let html = sanitize_html("<table><tr><td>Nota<script>alert(1)</script></td></tr></table>");
        assert!(!html.contains("script"));
        assert!(!html.contains("alert"));
        assert!(html.contains("<td>Nota</td>"));
    }

    #[test]
    fn a_table_keeps_its_layout_but_never_an_event_handler() {
        let html = sanitize_html(
            r#"<table><tr><td colspan="2" onclick="steal()" class="c">Nota</td></tr></table>"#,
        );
        assert!(html.contains("colspan=\"2\""), "{html}");
        assert!(!html.contains("onclick"));
        assert!(!html.contains("class"));
    }
}
