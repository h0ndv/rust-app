use contracts::{
    DeleteResultDto, PickResultDto, StartResultDto, SubmissionDraftDto, SubmissionDto,
    SubmissionFileDto, SubmissionFormDto, SubmissionState, SubmitOutcome, SubmitState,
    TaskDetailDto, UploadResultDto,
};
use dioxus::prelude::*;

use crate::api::Api;
use crate::components::row_link::has_router;
use crate::components::screen::CRUMB;
use crate::components::{
    Alert, AlertVariant, Badge, BadgeVariant, Button, ButtonSize, ButtonVariant, CARD_LIST,
    Checkbox, EmptyNote, ErrorNote, Loading, PageHeader, Screen, Section, Spinner, TextArea, Toast,
    ToastKind, ToastSink,
};
use crate::course::course_name;
use crate::domain::{TASK_STATUS_KEY, TaskStatus, task_status};
use crate::error::{ErrorKind, UiError};
use crate::features::courses::course_route;
use crate::features::settings::confirm_clear;
use crate::format::{format_date_local, format_grade, format_size, format_stamp};
use crate::i18n::{Language, resolve_language, t, tn};
use crate::icons;
use crate::open::open_in_app;
use crate::router::Route;
use crate::state::{sleep_ms, spawn_future, use_app};

fn active_language() -> Language {
    resolve_language(&rust_i18n::locale())
}

/// Moodle sends sanitized HTML for the description, the statement, the
/// feedback and the comments. `prose` needs the typography plugin this bundle
/// does not ship, and the base reset strips paragraph margins and list
/// markers, so every rich-text container restores readable defaults here.
const RICH_TEXT: &str = "text-sm/[22px] text-secondary-foreground [&_p]:my-2 [&_p:first-child]:mt-0 [&_p:last-child]:mb-0 [&_ul]:my-2 [&_ul]:list-disc [&_ul]:pl-5 [&_ol]:my-2 [&_ol]:list-decimal [&_ol]:pl-5 [&_h1]:mb-2 [&_h1]:text-base [&_h1]:font-semibold [&_h2]:mb-2 [&_h2]:text-sm [&_h2]:font-semibold [&_h3]:mb-1 [&_h3]:text-sm [&_h3]:font-semibold [&_a]:text-link [&_a]:underline [&_blockquote]:my-2 [&_blockquote]:border-l-2 [&_blockquote]:border-border [&_blockquote]:pl-3 [&_table]:my-2 [&_table]:w-full [&_td]:border [&_td]:border-border [&_td]:p-1 [&_th]:border [&_th]:border-border [&_th]:p-1 [&_pre]:my-2 [&_pre]:overflow-auto [&_pre]:rounded [&_pre]:bg-muted [&_pre]:p-2 [&_code]:text-xs";

/// The screen states of the detail. `Read` is the synced body; the other four
/// belong to the editor the screen drives through [`EditorState`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DetailMode {
    #[default]
    Read,
    Edit,
    Review,
    Submitting,
    Result,
}

/// Every stable code a submission command can return, in one list so the
/// catalog test can walk it.
pub const SUBMISSION_CODES: [&str; 22] = [
    "closed",
    "not_open",
    "not_editable",
    "group_not_supported",
    "in_flight",
    "session_expired",
    "file_too_large",
    "file_type",
    "max_files",
    "file_not_found",
    "no_upload_repo",
    "no_files",
    "invalid_file",
    "area_too_large",
    "area_unverified",
    "upload_rejected",
    "statement_required",
    "file_missing",
    "submission_modified",
    "empty",
    "confirm_failed",
    "confirm_unverified",
];

/// The result's failure line. A coded refusal uses its catalog label; a
/// transport failure has no code and carries a message that is already
/// localized by the screen.
fn failure_label(outcome: &SubmitOutcome) -> String {
    match outcome.code.as_deref() {
        Some(code) => t(submission_code_key(Some(code))),
        None => outcome
            .message
            .clone()
            .unwrap_or_else(|| t("errors.submission.unknown")),
    }
}

/// The catalog key for a submission code. An unknown code and a missing one
/// share the fallback, so a newer backend never renders a raw token.
pub fn submission_code_key(code: Option<&str>) -> &'static str {
    match code {
        Some("closed") => "errors.submission.closed",
        Some("not_open") => "errors.submission.not_open",
        Some("not_editable") => "errors.submission.not_editable",
        Some("group_not_supported") => "errors.submission.group_not_supported",
        Some("in_flight") => "errors.submission.in_flight",
        Some("session_expired") => "errors.submission.session_expired",
        Some("file_too_large") => "errors.submission.file_too_large",
        Some("file_type") => "errors.submission.file_type",
        Some("max_files") => "errors.submission.max_files",
        Some("file_not_found") => "errors.submission.file_not_found",
        Some("no_upload_repo") => "errors.submission.no_upload_repo",
        Some("no_files") => "errors.submission.no_files",
        Some("invalid_file") => "errors.submission.invalid_file",
        Some("area_too_large") => "errors.submission.area_too_large",
        Some("area_unverified") => "errors.submission.area_unverified",
        Some("upload_rejected") => "errors.submission.upload_rejected",
        Some("statement_required") => "errors.submission.statement_required",
        Some("file_missing") => "errors.submission.file_missing",
        Some("submission_modified") => "errors.submission.submission_modified",
        Some("empty") => "errors.submission.empty",
        Some("confirm_failed") => "errors.submission.confirm_failed",
        Some("confirm_unverified") => "errors.submission.confirm_unverified",
        _ => "errors.submission.unknown",
    }
}

/// The editor's state machine. Native builds never run `spawn_future`, so the
/// screen cannot be exercised with `cargo test`; every transition lives here,
/// the screen only feeds it the result of a command. The reducer holds no
/// Dioxus or API types, so a landed submission can never be dropped by a
/// rendering detail.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditorState {
    pub mode: DetailMode,
    pub form: Option<SubmissionFormDto>,
    pub files: Vec<SubmissionFileDto>,
    pub text: String,
    /// Moodle's text when this one was started; see [`Self::text_conflict`].
    pub base_text: Option<String>,
    pub comment: String,
    pub statement: bool,
    pub outcome: Option<SubmitOutcome>,
    /// The comment is being posted: the result must not claim it failed yet.
    pub comment_pending: bool,
    /// The comment did not post; the result offers the comment retry.
    pub comment_failed: bool,
}

impl EditorState {
    /// Seeds the editor from the freshly opened form. A local draft wins over
    /// the server text: it is what the student was writing when the app closed.
    pub fn begin(&mut self, form: SubmissionFormDto, draft: Option<SubmissionDraftDto>) {
        self.files = form.existing_files.clone();
        self.text = form.online_text.clone();
        self.base_text = Some(form.online_text.clone());
        match draft {
            Some(draft) => {
                if form.has_online_text && draft.text_changed() {
                    self.text = draft.online_text;
                    self.base_text = draft.base_text;
                }
                self.comment = draft.comment;
                self.statement = draft.statement_accepted;
            }
            None => {
                self.comment.clear();
                self.statement = false;
            }
        }
        self.outcome = None;
        self.comment_pending = false;
        self.comment_failed = false;
        self.form = Some(form);
        self.mode = DetailMode::Edit;
    }

    /// What the editor would lose on a restart. Text equal to Moodle's counts
    /// as untouched, so it never hides a newer version written on the web.
    pub fn local_draft(&self) -> SubmissionDraftDto {
        let base_text = match self.form.as_ref() {
            Some(form) if form.online_text == self.text => Some(form.online_text.clone()),
            _ => self.base_text.clone(),
        };
        SubmissionDraftDto {
            online_text: self.text.clone(),
            base_text,
            comment: self.comment.clone(),
            statement_accepted: self.statement,
        }
    }

    /// Whether cancelling would lose something the student added here.
    pub fn has_unsent_work(&self) -> bool {
        self.form.as_ref().is_some_and(|form| {
            self.text != form.online_text
                || !self.comment.trim().is_empty()
                || self.files != form.existing_files
        })
    }

    /// The restored text was started from a version Moodle no longer has, so
    /// submitting it would replace a newer one.
    pub fn text_conflict(&self) -> bool {
        self.form.as_ref().is_some_and(|form| {
            form.has_online_text
                && self.text != form.online_text
                && self.base_text.as_ref() != Some(&form.online_text)
        })
    }

    pub fn use_moodle_text(&mut self) {
        if let Some(form) = self.form.as_ref() {
            self.text = form.online_text.clone();
            self.base_text = Some(form.online_text.clone());
        }
    }

    /// A retry after a failed or unconfirmed submission: the new session
    /// reseeds the form and the files, while both the typed text and the typed
    /// comment survive because neither was written by the dead session. The
    /// statement is accepted again. Text is only restored when the new form
    /// still has an online-text field; otherwise the text would be lost and the
    /// backend would ignore it.
    pub fn retry(&mut self, form: SubmissionFormDto) {
        let text = std::mem::take(&mut self.text);
        let comment = std::mem::take(&mut self.comment);
        self.begin(form, None);
        if self.form.as_ref().is_some_and(|form| form.has_online_text) {
            self.text = text;
        }
        self.comment = comment;
    }

    /// An expected refusal (`closed`, `not_open`, `not_editable`,
    /// `group_not_supported`, `in_flight`) is not an error and leaves nothing
    /// to edit.
    pub fn start_refused(&mut self) {
        self.reset();
    }

    /// A dead session invalidates the form and every draft file.
    pub fn session_expired(&mut self) {
        self.reset();
    }

    fn reset(&mut self) {
        *self = Self::default();
    }

    /// Uploaded files are keyed by name: a re-upload of the same name replaces
    /// the row instead of stacking a duplicate.
    pub fn uploaded(&mut self, file: SubmissionFileDto) {
        match self.files.iter_mut().find(|known| known.name == file.name) {
            Some(known) => *known = file,
            None => self.files.push(file),
        }
    }

    /// Deleting answers with the full list, which is the new truth.
    pub fn deleted(&mut self, files: Vec<SubmissionFileDto>) {
        self.files = files;
    }

    pub fn review(&mut self) {
        if self.form.is_some() {
            self.mode = DetailMode::Review;
        }
    }

    /// Review goes back to the same draft, never to a fresh form.
    pub fn edit(&mut self) {
        if self.form.is_some() {
            self.mode = DetailMode::Edit;
        }
    }

    pub fn submitting(&mut self) {
        self.mode = DetailMode::Submitting;
    }

    /// The submission landed: the draft is spent and must not resubmit, the
    /// outcome keeps the result. The comment survives so it can be posted on
    /// its own.
    pub fn submitted(&mut self, outcome: SubmitOutcome) {
        self.form = None;
        self.files.clear();
        self.text.clear();
        self.base_text = None;
        self.statement = false;
        self.comment_pending = false;
        self.comment_failed = false;
        self.outcome = Some(outcome);
        self.mode = DetailMode::Result;
    }

    /// Moodle saved a draft but did not confirm it: the draft, the text, the
    /// comment and the statement stay for the retry.
    pub fn draft(&mut self, outcome: SubmitOutcome) {
        self.comment_pending = false;
        self.comment_failed = false;
        self.outcome = Some(outcome);
        self.mode = DetailMode::Result;
    }

    /// A pre-write refusal changes nothing on Moodle, so the editor data stays
    /// and the result can go back to the draft.
    pub fn failed(&mut self, outcome: SubmitOutcome) {
        self.comment_pending = false;
        self.comment_failed = false;
        self.outcome = Some(outcome);
        self.mode = DetailMode::Result;
    }

    /// The command itself failed. Without a login Moodle writes nothing and the
    /// backend keeps the session, so the review stays with its files, ready to
    /// send again after reconnecting.
    pub fn submit_error(&mut self, kind: ErrorKind, message: String) {
        if kind == ErrorKind::Unauthorized {
            self.review();
            return;
        }
        self.failed(SubmitOutcome {
            state: SubmitState::Failed,
            code: None,
            message: Some(message),
            detail: None,
        });
    }

    pub fn cancelled(&mut self) {
        self.reset();
    }

    /// The comment request is in flight: neither a failure warning nor a
    /// second post is valid until it answers.
    pub fn comment_pending(&mut self) {
        self.comment_pending = true;
        self.comment_failed = false;
    }

    /// A posted comment is done; the box clears and the mode is untouched.
    pub fn comment_added(&mut self) {
        self.comment.clear();
        self.comment_pending = false;
        self.comment_failed = false;
    }

    /// A failed comment never undoes a landed submission: the text stays so
    /// the result screen can retry only the comment, and a late failure keeps
    /// the result visible.
    pub fn comment_failed(&mut self) {
        self.comment_pending = false;
        self.comment_failed = true;
        self.mode = DetailMode::Result;
    }
}

/// The badge label for a submission state. Closed and not-open assignments are
/// announced as an alert instead, so they carry no badge label.
fn state_key(state: SubmissionState) -> Option<&'static str> {
    match state {
        SubmissionState::Draft => Some("taskDetail.draft"),
        SubmissionState::Submitted | SubmissionState::Graded | SubmissionState::Reopened => {
            Some("taskDetail.submitted")
        }
        SubmissionState::New | SubmissionState::Unknown => Some("taskDetail.notSubmitted"),
        SubmissionState::Closed | SubmissionState::NotOpen => None,
    }
}

fn state_variant(state: SubmissionState) -> BadgeVariant {
    match state {
        SubmissionState::Submitted | SubmissionState::Graded => BadgeVariant::Success,
        SubmissionState::Draft => BadgeVariant::Warning,
        _ => BadgeVariant::Outline,
    }
}

fn status_variant(status: TaskStatus) -> BadgeVariant {
    match status {
        TaskStatus::Overdue => BadgeVariant::Destructive,
        TaskStatus::Pending => BadgeVariant::Warning,
        TaskStatus::Submitted | TaskStatus::Graded => BadgeVariant::Success,
        _ => BadgeVariant::Outline,
    }
}

/// The backend sends stable tokens for the warnings it generates itself and
/// Moodle notices as text; only the tokens are translated here.
fn warning_text(warning: &str) -> String {
    match warning {
        "comments_unavailable" => t("taskDetail.warnings.commentsUnavailable"),
        "edit_form_unavailable" => t("taskDetail.warnings.editFormUnavailable"),
        "live_unavailable" => t("taskDetail.warnings.liveUnavailable"),
        other => other.to_string(),
    }
}

/// Moodle sends the grading state as page copy ("Calificado"). The only value a
/// graded detail carries is localized; anything else is shown as sent.
fn grading_status_label(status: &str) -> Option<String> {
    let status = status.trim();
    if status.is_empty() {
        None
    } else if status.eq_ignore_ascii_case("calificado") {
        Some(t("status.graded"))
    } else {
        Some(status.to_string())
    }
}

#[component]
fn FileLine(
    name: String,
    size: Option<i64>,
    url: Option<String>,
    language: Language,
    on_open: EventHandler<String>,
) -> Element {
    let size_label = format_size(size, language);
    let label = format!("{}: {name}", t("taskDetail.openInMoodle"));

    rsx! {
        li { class: "flex min-h-11 items-center gap-3.5 py-2",
            span { class: "min-w-0 flex-1 truncate", "{name}" }
            if !size_label.is_empty() {
                span { class: "text-xs text-muted-foreground", "{size_label}" }
            }
            if let Some(url) = url {
                Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Quiet,
                    aria_label: label,
                    onclick: move |_| on_open.call(url.clone()),
                    "{t(\"common.open\")}"
                }
            }
        }
    }
}

#[component]
fn DateRows(rows: Vec<(String, String)>) -> Element {
    rsx! {
        dl { class: "flex flex-col divide-y divide-border",
            for (label, value) in rows {
                div { key: "{label}", class: "flex min-h-11 items-center justify-between gap-4 py-2",
                    dt { "{label}" }
                    dd { class: "text-secondary-foreground", "{value}" }
                }
            }
        }
    }
}

/// A draft file row: the editor adds a remove control, the review shows the
/// same row without one.
#[component]
fn DraftFileLine(
    name: String,
    size: Option<i64>,
    language: Language,
    #[props(default)] busy: bool,
    #[props(default)] on_delete: Option<EventHandler<String>>,
) -> Element {
    let size_label = format_size(size, language);
    let label = format!("{}: {name}", t("taskDetail.removeFile"));
    let removed = name.clone();

    rsx! {
        li { class: "flex min-h-11 items-center gap-3.5 py-2",
            span { class: "min-w-0 flex-1 truncate", "{name}" }
            if !size_label.is_empty() {
                span { class: "text-xs text-muted-foreground", "{size_label}" }
            }
            if let Some(on_delete) = on_delete {
                Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Ghost,
                    class: "text-error-foreground",
                    disabled: busy,
                    aria_label: label,
                    onclick: move |_| on_delete.call(removed.clone()),
                    "{t(\"taskDetail.removeFile\")}"
                }
            }
        }
    }
}

/// One part of what is about to be handed in.
#[component]
fn ReviewBlock(label: String, children: Element) -> Element {
    rsx! {
        div { class: "flex flex-col gap-1 py-3",
            h4 { class: "text-xs text-muted-foreground", "{label}" }
            {children}
        }
    }
}

/// Comments arrive sanitized from the backend, so only the allowed structural
/// tags reach `dangerous_inner_html`.
#[component]
fn CommentEntry(content: String, time: Option<String>, language: Language) -> Element {
    let stamp = time.map(|time| format_stamp(&time, language));

    rsx! {
        li { class: "flex flex-col gap-1 py-3",
            if let Some(stamp) = stamp {
                span { class: "text-xs text-muted-foreground", "{stamp}" }
            }
            div { class: RICH_TEXT, dangerous_inner_html: content }
        }
    }
}

/// The read-only detail, the editor, the review, the in-flight state and the
/// result, all driven by the screen's [`EditorState`]. `DetailMode` decides
/// which of them are shown.
#[component]
pub fn TaskDetailView(
    detail: TaskDetailDto,
    mode: DetailMode,
    form: Option<SubmissionFormDto>,
    draft_files: Vec<SubmissionFileDto>,
    text: String,
    comment: String,
    statement: bool,
    outcome: Option<SubmitOutcome>,
    on_begin: EventHandler<()>,
    on_open: EventHandler<String>,
    on_back: EventHandler<()>,
    /// In-flight uploads and deletes; a submit has its own `Submitting` mode.
    #[props(default)]
    busy: bool,
    /// The comment request is in flight; the result shows it instead of a
    /// failure warning.
    #[props(default)]
    comment_pending: bool,
    /// The comment did not post; the result offers the comment retry.
    #[props(default)]
    comment_failed: bool,
    /// The text belongs to a local draft older than Moodle's version.
    #[props(default)]
    text_conflict: bool,
    #[props(default)] on_use_moodle_text: Option<EventHandler<()>>,
    #[props(default)] on_upload: Option<EventHandler<()>>,
    #[props(default)] on_delete: Option<EventHandler<String>>,
    #[props(default)] on_review: Option<EventHandler<()>>,
    /// Review goes back to the editor without asking Moodle for a new form.
    #[props(default)]
    on_edit: Option<EventHandler<()>>,
    #[props(default)] on_submit: Option<EventHandler<()>>,
    #[props(default)] on_cancel: Option<EventHandler<()>>,
    #[props(default)] on_retry: Option<EventHandler<()>>,
    /// "Done" and "Reload": drops the override and refetches the detail.
    #[props(default)]
    on_reload: Option<EventHandler<()>>,
    /// Posts a comment: the read-only box and the retry after a landed
    /// submission with a comment that did not post.
    #[props(default)]
    on_comment: Option<EventHandler<String>>,
    #[props(default)] on_text: Option<EventHandler<String>>,
    #[props(default)] on_comment_change: Option<EventHandler<String>>,
    #[props(default)] on_statement: Option<EventHandler<bool>>,
) -> Element {
    let language = active_language();

    let TaskDetailDto {
        id: _,
        title,
        course,
        status,
        submitted,
        graded,
        grade,
        open_at,
        due_at,
        cutoff_at,
        description_html,
        attachments,
        submission,
        grading,
        form: _,
        warnings,
        url,
    } = detail;

    let SubmissionDto {
        state,
        can_edit,
        group_submission,
        files,
        online_text,
        comments,
        comment_enabled,
    } = submission;

    let editable = can_edit && !group_submission;
    let name = course_name(if course.group_name.is_empty() {
        &course.fullname
    } else {
        &course.group_name
    });
    let course_line = [
        Some(name.full.as_str()),
        course.section.as_deref(),
        course.shortname.as_deref(),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let course_link =
        (!course.group_id.is_empty() && has_router()).then(|| course_route(&course.group_id));
    let edit_label = if submitted {
        t("taskDetail.updateSubmission")
    } else if matches!(state, SubmissionState::Draft | SubmissionState::Reopened) {
        t("taskDetail.editSubmission")
    } else {
        t("taskDetail.addSubmission")
    };
    let due_label = match due_at {
        Some(due_at) => format_date_local(Some(due_at), language),
        None => t("taskDetail.noDueDate"),
    };
    let dates = [
        (t("taskDetail.dueAt"), Some(due_label)),
        (
            t("taskDetail.openAt"),
            open_at.map(|at| format_date_local(Some(at), language)),
        ),
        (
            t("taskDetail.cutoffAt"),
            cutoff_at.map(|at| format_date_local(Some(at), language)),
        ),
    ]
    .into_iter()
    .filter_map(|(label, value)| Some((label, value?)))
    .collect::<Vec<_>>();
    let status_badge = task_status(status.as_deref())
        .map(|status| (t(TASK_STATUS_KEY[status as usize]), status_variant(status)));
    let grade = grading.as_ref().and_then(|grading| grading.grade).or(grade);

    // The review stays disabled until a required statement is accepted, and
    // the upload controls wait for the in-flight command to finish.
    let needs_statement = form
        .as_ref()
        .is_some_and(|form| form.requires_statement && !statement);
    let submit_blocked = busy || needs_statement;
    // An assignment asks for files, for a text or for both.
    let asks_files = !draft_files.is_empty() || form.as_ref().is_none_or(|form| form.has_files);
    let asks_text =
        !text.trim().is_empty() || form.as_ref().is_none_or(|form| form.has_online_text);
    // The result's retry posts the comment as it is at render time; cloning
    // keeps the read-only box's own binding free.
    let retry_comment = comment.clone();

    rsx! {
        div { class: "flex flex-col gap-7",
            PageHeader {
                title,
                crumbs: rsx! {
                    nav { class: "flex items-center gap-1.5 text-xs text-muted-foreground",
                        aria_label: t("taskDetail.breadcrumb"),
                        button {
                            r#type: "button",
                            class: CRUMB,
                            onclick: move |_| on_back.call(()),
                            "{t(\"nav.tasks\")}"
                        }
                        span { aria_hidden: "true", "›" }
                        if let Some(route) = course_link {
                            Link { to: route, class: CRUMB, title: name.tooltip(), "{name.short}" }
                        } else {
                            span { title: name.tooltip(), "{name.short}" }
                        }
                    }
                },
                meta: rsx! {
                    div { class: "flex flex-wrap items-center gap-2.5 text-secondary-foreground",
                        if let Some((label, variant)) = status_badge {
                            Badge { variant, "{label}" }
                        }
                        span { "{course_line}" }
                        if let Some(url) = url {
                            button {
                                r#type: "button",
                                class: "cursor-pointer rounded-sm text-link underline-offset-4 hover:underline focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
                                onclick: move |_| on_open.call(url.clone()),
                                "{t(\"taskDetail.openInMoodle\")}"
                            }
                        }
                    }
                },
            }

            if state == SubmissionState::Closed {
                Alert { variant: AlertVariant::Warning, "{t(\"taskDetail.closed\")}" }
            }
            if state == SubmissionState::NotOpen {
                Alert { variant: AlertVariant::Warning, "{t(\"taskDetail.notOpen\")}" }
            }
            for (index, warning) in warnings.into_iter().enumerate() {
                Alert { key: "{index}", variant: AlertVariant::Warning, "{warning_text(&warning)}" }
            }

            // Before the description, which can be several screens long: the state
            // and the button to hand in are why the page was opened.
            Section { title: t("taskDetail.submission"),
                if group_submission && mode == DetailMode::Read {
                    Alert { variant: AlertVariant::Warning, "{t(\"taskDetail.groupBlocked\")}" }
                }
                // Reading, the dates close the card below instead.
                if mode != DetailMode::Read {
                    div { class: CARD_LIST, DateRows { rows: dates.clone() } }
                }
                match mode {
                    DetailMode::Read => rsx! {
                        div { class: CARD_LIST,
                            if state_key(state).is_some() || editable {
                                div { class: "flex min-h-14 flex-wrap items-center gap-3.5 py-2",
                                    div { class: "flex min-w-0 flex-1 flex-col items-start gap-0.5",
                                        if let Some(key) = state_key(state) {
                                            Badge { variant: state_variant(state), "{t(key)}" }
                                        }
                                        if editable {
                                            span { class: "text-xs text-muted-foreground",
                                                "{t(\"taskDetail.reviewHint\")}"
                                            }
                                        }
                                    }
                                    if editable {
                                        Button {
                                            disabled: busy,
                                            onclick: move |_| on_begin.call(()),
                                            {icons::upload("")}
                                            "{edit_label}"
                                        }
                                    }
                                }
                            }
                            if !files.is_empty() {
                                ul {
                                    class: "flex flex-col divide-y divide-border",
                                    aria_label: t("taskDetail.files"),
                                    for file in files {
                                        FileLine {
                                            key: "{file.name}",
                                            name: file.name,
                                            size: file.size,
                                            url: file.url,
                                            language,
                                            on_open,
                                        }
                                    }
                                }
                            }
                            if let Some(online_text) = online_text {
                                p { class: "max-w-[70ch] py-3 whitespace-pre-line text-secondary-foreground",
                                    "{online_text}"
                                }
                            }
                            DateRows { rows: dates.clone() }
                        }
                    },
                    DetailMode::Edit => rsx! {
                        div { class: "flex flex-col gap-5 pt-2",
                            if asks_files {
                                div { class: "flex flex-col gap-2",
                                    div { class: "flex min-h-6 items-center justify-between gap-4",
                                        h4 { class: "font-medium", "{t(\"taskDetail.files\")}" }
                                        if form.as_ref().is_some_and(|form| form.has_files) {
                                            Button {
                                                size: ButtonSize::Sm,
                                                variant: ButtonVariant::Outline,
                                                disabled: busy,
                                                onclick: move |_| {
                                                    if let Some(handler) = on_upload {
                                                        handler.call(());
                                                    }
                                                },
                                                "{t(\"taskDetail.addFiles\")}"
                                            }
                                        }
                                    }
                                    if draft_files.is_empty() {
                                        EmptyNote { "{t(\"taskDetail.noFiles\")}" }
                                    } else {
                                        ul { class: CARD_LIST,
                                            for file in draft_files {
                                                DraftFileLine {
                                                    key: "{file.name}",
                                                    name: file.name,
                                                    size: file.size,
                                                    language,
                                                    busy,
                                                    on_delete,
                                                }
                                            }
                                        }
                                    }
                                    if let Some(form) = form.as_ref() {
                                        div { class: "flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground",
                                            if let Some(max_files) = form.max_files {
                                                span { "{tn(\"taskDetail.maxFiles\", max_files)}" }
                                            }
                                            if let Some(max_bytes) = form.max_bytes {
                                                span {
                                                    "{rust_i18n::t!(\"taskDetail.maxBytes\", size = format_size(Some(max_bytes), language))}"
                                                }
                                            }
                                            if !form.accepted_types.is_empty() {
                                                span {
                                                    "{rust_i18n::t!(\"taskDetail.acceptedTypes\", types = form.accepted_types.join(\", \"))}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if text_conflict {
                                Alert { variant: AlertVariant::Warning,
                                    p { "{t(\"taskDetail.textConflict\")}" }
                                    div { class: "flex flex-wrap gap-2",
                                        Button {
                                            size: ButtonSize::Sm,
                                            variant: ButtonVariant::Outline,
                                            disabled: busy,
                                            onclick: move |_| {
                                                if let Some(handler) = on_use_moodle_text {
                                                    handler.call(());
                                                }
                                            },
                                            "{t(\"taskDetail.useMoodleText\")}"
                                        }
                                    }
                                }
                            }
                            if form.as_ref().is_some_and(|form| form.has_online_text) {
                                TextArea {
                                    label: t("taskDetail.onlineText"),
                                    value: text.clone(),
                                    rows: 6,
                                    oninput: move |value| {
                                        if let Some(handler) = on_text {
                                            handler.call(value);
                                        }
                                    },
                                }
                            }
                            if form.as_ref().is_some_and(|form| form.can_comment) {
                                TextArea {
                                    label: t("taskDetail.comment"),
                                    value: comment.clone(),
                                    rows: 3,
                                    oninput: move |value| {
                                        if let Some(handler) = on_comment_change {
                                            handler.call(value);
                                        }
                                    },
                                }
                            }
                            if let Some(form) = form.as_ref() {
                                if form.requires_statement {
                                    div { class: "-mx-6 flex flex-col gap-2 rounded-2xl bg-card px-6 py-4",
                                        h4 { class: "font-medium", "{t(\"taskDetail.statement\")}" }
                                        if let Some(statement_html) = form.statement_html.clone() {
                                            // Sanitized by the backend before it reaches the UI.
                                            div { class: RICH_TEXT, dangerous_inner_html: statement_html }
                                        }
                                        Checkbox {
                                            checked: statement,
                                            label: t("taskDetail.statementAccept"),
                                            onchange: move |checked| {
                                                if let Some(handler) = on_statement {
                                                    handler.call(checked);
                                                }
                                            },
                                        }
                                    }
                                }
                            }
                            div { class: "flex flex-wrap items-center gap-2",
                                Button {
                                    variant: ButtonVariant::Outline,
                                    disabled: busy,
                                    onclick: move |_| {
                                        if let Some(handler) = on_cancel {
                                            handler.call(());
                                        }
                                    },
                                    "{t(\"common.cancel\")}"
                                }
                                Button {
                                    disabled: submit_blocked,
                                    onclick: move |_| {
                                        if let Some(handler) = on_review {
                                            handler.call(());
                                        }
                                    },
                                    "{t(\"taskDetail.review\")}"
                                }
                                if needs_statement {
                                    span { class: "ml-2 text-xs text-muted-foreground",
                                        "{t(\"taskDetail.statementNeeded\")}"
                                    }
                                }
                            }
                        }
                    },
                    DetailMode::Review => rsx! {
                        div { class: "flex flex-col gap-4",
                            p { class: "text-secondary-foreground", "{t(\"taskDetail.reviewTitle\")}" }
                            div { class: CARD_LIST,
                                if asks_files {
                                    ReviewBlock { label: t("taskDetail.files"),
                                        if draft_files.is_empty() {
                                            p { class: "text-muted-foreground", "{t(\"taskDetail.noFiles\")}" }
                                        } else {
                                            ul {
                                                for file in draft_files {
                                                    DraftFileLine {
                                                        key: "{file.name}",
                                                        name: file.name,
                                                        size: file.size,
                                                        language,
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                if asks_text {
                                    ReviewBlock { label: t("taskDetail.onlineText"),
                                        if text.trim().is_empty() {
                                            p { class: "text-muted-foreground", "{t(\"taskDetail.noText\")}" }
                                        } else {
                                            p { class: "max-w-[70ch] whitespace-pre-line", "{text}" }
                                        }
                                    }
                                }
                                if !comment.trim().is_empty() {
                                    ReviewBlock { label: t("taskDetail.comment"),
                                        p { class: "max-w-[70ch] whitespace-pre-line", "{comment}" }
                                    }
                                }
                                if statement {
                                    p { class: "flex items-center gap-2 py-3",
                                        {icons::check("text-success-foreground")}
                                        "{t(\"taskDetail.statementAccepted\")}"
                                    }
                                }
                            }
                            div { class: "flex flex-wrap gap-2",
                                Button {
                                    variant: ButtonVariant::Outline,
                                    onclick: move |_| {
                                        if let Some(handler) = on_edit {
                                            handler.call(());
                                        }
                                    },
                                    "{t(\"taskDetail.backToEdit\")}"
                                }
                                Button {
                                    disabled: busy,
                                    onclick: move |_| {
                                        if let Some(handler) = on_submit {
                                            handler.call(());
                                        }
                                    },
                                    "{t(\"taskDetail.submit\")}"
                                }
                            }
                        }
                    },
                    DetailMode::Submitting => rsx! {
                        div { class: "flex items-center gap-3 text-sm",
                            Spinner {}
                            span { "{t(\"taskDetail.submitting\")}" }
                        }
                    },
                    DetailMode::Result => rsx! {
                        if let Some(outcome) = outcome.as_ref() {
                            div { class: "flex flex-col gap-3",
                                match outcome.state {
                                    SubmitState::Submitted => rsx! {
                                        Alert { variant: AlertVariant::Success, "{t(\"taskDetail.success\")}" }
                                        if comment_pending {
                                            div { class: "flex items-center gap-3 text-sm",
                                                Spinner {}
                                                span { "{t(\"taskDetail.postingComment\")}" }
                                            }
                                        } else if comment_failed {
                                            Alert { variant: AlertVariant::Warning,
                                                span { class: "font-medium",
                                                    "{t(\"taskDetail.commentNotPosted\")}"
                                                }
                                                span { "{t(\"taskDetail.commentFailed\")}" }
                                            }
                                            Button {
                                                size: ButtonSize::Sm,
                                                disabled: busy || comment_pending,
                                                onclick: move |_| {
                                                    if let Some(handler) = on_comment {
                                                        handler.call(retry_comment.clone());
                                                    }
                                                },
                                                "{t(\"taskDetail.retryComment\")}"
                                            }
                                        }
                                        Button {
                                            onclick: move |_| {
                                                if let Some(handler) = on_reload {
                                                    handler.call(());
                                                }
                                            },
                                            "{t(\"taskDetail.done\")}"
                                        }
                                    },
                                    SubmitState::DraftNotConfirmed => rsx! {
                                        Alert { variant: AlertVariant::Warning,
                                            "{t(\"taskDetail.draftNotConfirmed\")}"
                                        }
                                        if let Some(code) = outcome.code.as_deref() {
                                            p { class: "text-xs text-muted-foreground",
                                                "{t(submission_code_key(Some(code)))}"
                                            }
                                        }
                                        Button {
                                            disabled: busy,
                                            onclick: move |_| {
                                                if let Some(handler) = on_retry {
                                                    handler.call(());
                                                }
                                            },
                                            "{t(\"taskDetail.retry\")}"
                                        }
                                    },
                                    SubmitState::Failed => rsx! {
                                        Alert { variant: AlertVariant::Destructive,
                                            "{t(\"taskDetail.failed\")}"
                                        }
                                        p { class: "text-xs text-muted-foreground",
                                            "{failure_label(outcome)}"
                                        }
                                        div { class: "flex flex-wrap gap-2",
                                            if form.is_some() {
                                                // The dead session is spent: reopening
                                                // goes through `begin_submission`, which
                                                // reseeds the form under a live session.
                                                Button {
                                                    variant: ButtonVariant::Outline,
                                                    disabled: busy,
                                                    onclick: move |_| {
                                                        if let Some(handler) = on_retry {
                                                            handler.call(());
                                                        }
                                                    },
                                                    "{t(\"taskDetail.backToEdit\")}"
                                                }
                                            }
                                            Button {
                                                onclick: move |_| {
                                                    if let Some(handler) = on_reload {
                                                        handler.call(());
                                                    }
                                                },
                                                "{t(\"taskDetail.reload\")}"
                                            }
                                        }
                                    },
                                }
                            }
                        }
                    },
                }
            }

            Section { title: t("taskDetail.description"),
                div { class: "max-w-[70ch] {RICH_TEXT}", dangerous_inner_html: description_html }
            }

            if !attachments.is_empty() {
                Section { title: t("taskDetail.attachments"),
                    ul { class: CARD_LIST,
                        for attachment in attachments {
                            FileLine {
                                key: "{attachment.url}",
                                name: attachment.name,
                                size: attachment.size,
                                url: Some(attachment.url),
                                language,
                                on_open,
                            }
                        }
                    }
                }
            }

            if graded || grading.is_some() || grade.is_some() {
                Section { title: t("taskDetail.grade"),
                    div { class: "flex flex-wrap items-baseline gap-3",
                        span { class: "font-heading text-[28px]/8 font-normal",
                            "{format_grade(grade, language)}"
                        }
                        if let Some(grading) = grading.as_ref() {
                            if let Some(status) = grading_status_label(&grading.status) {
                                span { class: "text-xs text-muted-foreground", "{status}" }
                            }
                            if let Some(graded_on) = grading.graded_on.as_deref() {
                                span { class: "text-xs text-muted-foreground",
                                    "{format_stamp(graded_on, language)}"
                                }
                            }
                        }
                    }
                    h5 { class: "text-xs text-muted-foreground",
                        "{t(\"taskDetail.feedback\")}"
                    }
                    match grading.as_ref().and_then(|grading| grading.feedback_html.as_deref()) {
                        Some(feedback) => rsx! {
                            div { class: RICH_TEXT, dangerous_inner_html: feedback }
                        },
                        None => rsx! {
                            p { class: "text-sm text-muted-foreground", "{t(\"taskDetail.noFeedback\")}" }
                        },
                    }
                }
            }

            if comment_enabled || !comments.is_empty() {
                Section { title: t("taskDetail.comments"),
                    if comments.is_empty() {
                        p { class: "text-sm text-muted-foreground", "{t(\"taskDetail.noComments\")}" }
                    } else {
                        ul { class: CARD_LIST,
                            for entry in comments {
                                CommentEntry {
                                    key: "{entry.id}",
                                    content: entry.content,
                                    time: entry.time,
                                    language,
                                }
                            }
                        }
                    }
                    // Group submissions have no comment target, and the editor
                    // has its own comment area.
                    if mode == DetailMode::Read && comment_enabled && !group_submission {
                        div { class: "flex flex-col gap-2",
                            TextArea {
                                label: t("taskDetail.comment"),
                                value: comment.clone(),
                                rows: 3,
                                oninput: move |value| {
                                    if let Some(handler) = on_comment_change {
                                        handler.call(value);
                                    }
                                },
                            }
                            div { class: "flex flex-wrap gap-2",
                                Button {
                                    size: ButtonSize::Sm,
                                    variant: ButtonVariant::Outline,
                                    disabled: busy || comment_pending || comment.trim().is_empty(),
                                    onclick: move |_| {
                                        if let Some(handler) = on_comment {
                                            handler.call(comment.clone());
                                        }
                                    },
                                    "{t(\"taskDetail.postComment\")}"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The session is dead: the next read is the only way to a usable page.
async fn refresh_detail(api: &Api, activity_id: &str) -> Option<TaskDetailDto> {
    api.get_task_detail(activity_id).await.ok()
}

/// An expired login is only announced by a session check, so the banner that
/// reconnects appears with the message that asks for it.
fn command_failed(api: &Api, toasts: &impl ToastSink, error: &UiError) {
    toasts.push(Toast::new(ToastKind::Error, t(error.key())));
    if error.kind == ErrorKind::Unauthorized {
        let api = api.clone();
        spawn_future(async move {
            let _ = api.refresh_session().await;
        });
    }
}

/// A draft that cannot be saved never interrupts the editor.
async fn save_draft(api: &Api, activity_id: &str, draft: &SubmissionDraftDto) {
    let _ = api.save_submission_draft(activity_id, draft).await;
}

#[component]
pub fn TaskDetailScreen(id: String) -> Element {
    let app = use_app();
    let navigator = use_navigator();
    let api = app.api.clone();
    let resource_api = api.clone();
    let data_version = app.data_version;
    let current_id = id.clone();
    let mut detail = use_resource(use_reactive((&current_id,), move |(id,)| {
        let _ = data_version();
        let api = resource_api.clone();
        async move { api.get_task_detail(&id).await }
    }));

    let mut editor = use_signal(EditorState::default);
    let mut busy = use_signal(|| false);
    // The result of a landed submission is authoritative until "Done": the
    // resource may still hold the pre-submit page.
    let mut snapshot = use_signal(|| None::<TaskDetailDto>);

    // A different activity never inherits this one's editor, form or result.
    use_effect(use_reactive((&id,), move |_| {
        editor.set(EditorState::default());
        busy.set(false);
        snapshot.set(None);
    }));

    // The editor survives a restart: each change debounces into SQLite, and
    // leaving the editor cancels whatever was still pending. The review still
    // belongs to the editor, so the last keystrokes are not dropped there.
    let draft_generation = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(0u32)));
    use_effect({
        let api = api.clone();
        let activity_id = id.clone();
        let generation = std::rc::Rc::clone(&draft_generation);
        move || {
            let draft = {
                let editor = editor.read();
                let editing = matches!(editor.mode, DetailMode::Edit | DetailMode::Review);
                if !editing || editor.form.is_none() {
                    generation.set(generation.get() + 1);
                    return;
                }
                editor.local_draft()
            };
            let next = generation.get() + 1;
            generation.set(next);
            let api = api.clone();
            let activity_id = activity_id.clone();
            let generation = std::rc::Rc::clone(&generation);
            spawn_future(async move {
                sleep_ms(400).await;
                if generation.get() != next {
                    return;
                }
                save_draft(&api, &activity_id, &draft).await;
            });
        }
    });

    let state = detail.cloned();
    let current = snapshot().or_else(|| match &state {
        Some(Ok(detail)) => Some(detail.clone()),
        _ => None,
    });

    let on_open = {
        let api = api.clone();
        let toasts = app.toasts.clone();
        move |url: String| {
            let api = api.clone();
            let toasts = toasts.clone();
            spawn_future(async move {
                open_in_app(&api, &toasts, &url).await;
            });
        }
    };

    let on_begin = {
        let api = api.clone();
        let toasts = app.toasts.clone();
        let activity_id = id.clone();
        let mut detail = detail;
        move |_: ()| {
            let api = api.clone();
            let toasts = toasts.clone();
            let activity_id = activity_id.clone();
            busy.set(true);
            spawn_future(async move {
                let result = api.begin_submission(&activity_id).await;
                busy.set(false);
                match result {
                    Ok(start) => {
                        let StartResultDto {
                            code, form, draft, ..
                        } = start;
                        match form {
                            Some(form) => editor.write().begin(form, draft),
                            None => {
                                let code = code.as_deref();
                                toasts.push(Toast::new(
                                    ToastKind::Warning,
                                    t(submission_code_key(code)),
                                ));
                                editor.write().start_refused();
                                if code == Some("session_expired") {
                                    // The page is the authority again: re-read it
                                    // instead of shadowing the resource.
                                    snapshot.set(None);
                                    detail.restart();
                                }
                            }
                        }
                    }
                    Err(error) => {
                        command_failed(&api, &toasts, &error);
                    }
                }
            });
        }
    };

    let on_upload = {
        let api = api.clone();
        let toasts = app.toasts.clone();
        let mut detail = detail;
        move |_: ()| {
            let Some(session_id) = editor
                .peek()
                .form
                .as_ref()
                .map(|form| form.session_id.clone())
            else {
                return;
            };
            if busy() {
                return;
            }
            let api = api.clone();
            let toasts = toasts.clone();
            busy.set(true);
            spawn_future(async move {
                let picked = api.pick_submission_files(&session_id).await;
                match picked {
                    Ok(pick) => {
                        let PickResultDto {
                            code,
                            files: picked,
                            skipped,
                            ..
                        } = pick;
                        // A refusal while picking (an expired session) stops
                        // before any upload is attempted.
                        if code.is_none() {
                            if skipped > 0 {
                                toasts.push(Toast::new(
                                    ToastKind::Warning,
                                    tn("taskDetail.skipped", skipped as i64),
                                ));
                            }
                            for picked_file in picked {
                                let uploaded = api
                                    .upload_submission_file(&session_id, &picked_file.path)
                                    .await;
                                match uploaded {
                                    Ok(UploadResultDto {
                                        code: Some(code), ..
                                    }) => {
                                        toasts.push(Toast::new(
                                            ToastKind::Warning,
                                            t(submission_code_key(Some(&code))),
                                        ));
                                        if code == "session_expired" {
                                            editor.write().session_expired();
                                            snapshot.set(None);
                                            detail.restart();
                                        }
                                        break;
                                    }
                                    Ok(UploadResultDto {
                                        file: Some(file), ..
                                    }) => editor.write().uploaded(file),
                                    Ok(_) => break,
                                    Err(error) => {
                                        command_failed(&api, &toasts, &error);
                                        break;
                                    }
                                }
                            }
                        } else {
                            let code = code.as_deref();
                            toasts
                                .push(Toast::new(ToastKind::Warning, t(submission_code_key(code))));
                            if code == Some("session_expired") {
                                editor.write().session_expired();
                                snapshot.set(None);
                                detail.restart();
                            }
                        }
                    }
                    Err(error) => {
                        command_failed(&api, &toasts, &error);
                    }
                }
                busy.set(false);
            });
        }
    };

    let on_delete = {
        let api = api.clone();
        let toasts = app.toasts.clone();
        let mut detail = detail;
        move |name: String| {
            let Some(session_id) = editor
                .peek()
                .form
                .as_ref()
                .map(|form| form.session_id.clone())
            else {
                return;
            };
            if busy() {
                return;
            }
            let api = api.clone();
            let toasts = toasts.clone();
            busy.set(true);
            spawn_future(async move {
                let result = api.delete_submission_file(&session_id, &name).await;
                busy.set(false);
                match result {
                    Ok(DeleteResultDto {
                        code: Some(code), ..
                    }) => {
                        toasts.push(Toast::new(
                            ToastKind::Warning,
                            t(submission_code_key(Some(&code))),
                        ));
                        if code == "session_expired" {
                            editor.write().session_expired();
                            snapshot.set(None);
                            detail.restart();
                        }
                    }
                    Ok(DeleteResultDto { files, .. }) => editor.write().deleted(files),
                    Err(error) => {
                        command_failed(&api, &toasts, &error);
                    }
                }
            });
        }
    };

    let on_review = move |_: ()| editor.write().review();
    let on_edit = move |_: ()| editor.write().edit();
    let on_cancel = {
        let api = api.clone();
        let toasts = app.toasts.clone();
        let mut detail = detail;
        move |_: ()| {
            let Some(session_id) = editor
                .peek()
                .form
                .as_ref()
                .map(|form| form.session_id.clone())
            else {
                editor.write().cancelled();
                return;
            };
            if busy() {
                return;
            }
            if editor.peek().has_unsent_work() && !confirm_clear(&t("taskDetail.cancelConfirm")) {
                return;
            }
            let api = api.clone();
            let toasts = toasts.clone();
            busy.set(true);
            spawn_future(async move {
                let result = api.cancel_submission(&session_id).await;
                busy.set(false);
                if let Err(error) = result {
                    command_failed(&api, &toasts, &error);
                }
                editor.write().cancelled();
                // The page is the authority again: drop the snapshot and read.
                snapshot.set(None);
                detail.restart();
            });
        }
    };

    let on_submit = {
        let api = api.clone();
        let toasts = app.toasts.clone();
        let activity_id = id.clone();
        let mut data_version = app.data_version;
        move |_: ()| {
            let Some(form) = editor.peek().form.clone() else {
                return;
            };
            let text = editor.peek().text.clone();
            let statement = editor.peek().statement;
            let draft = editor.peek().local_draft();
            editor.write().submitting();
            let api = api.clone();
            let toasts = toasts.clone();
            let activity_id = activity_id.clone();
            spawn_future(async move {
                // Submitting cancels the pending autosave, and the backend
                // keeps the comment from this row until it is posted.
                save_draft(&api, &activity_id, &draft).await;
                match api
                    .submit_assignment(&form.session_id, &text, statement)
                    .await
                {
                    Ok(outcome) => {
                        let comment = editor.peek().comment.clone();
                        let landed = outcome.detail.clone();
                        match outcome.state {
                            SubmitState::Submitted => {
                                // The id of the refreshed detail is the comment
                                // target; the activity id is the same value.
                                let target = landed
                                    .as_ref()
                                    .map(|detail| detail.id.clone())
                                    .unwrap_or_else(|| activity_id.clone());
                                let has_comment = !comment.trim().is_empty();
                                editor.write().submitted(outcome);
                                // Pending is announced before the first await so
                                // the success page never claims a failure early.
                                if has_comment {
                                    editor.write().comment_pending();
                                }
                                let next = match landed {
                                    Some(detail) => Some(detail),
                                    None => refresh_detail(&api, &activity_id).await,
                                };
                                if let Some(detail) = next {
                                    snapshot.set(Some(detail));
                                }
                                let version = (*data_version.peek()).wrapping_add(1);
                                data_version.set(version);
                                // A comment is a second write: its failure is
                                // never a failed submission and never retries
                                // the submission.
                                if has_comment {
                                    busy.set(true);
                                    let result =
                                        api.add_submission_comment(&target, &comment).await;
                                    busy.set(false);
                                    match result {
                                        Ok(()) => editor.write().comment_added(),
                                        Err(error) => {
                                            editor.write().comment_failed();
                                            command_failed(&api, &toasts, &error);
                                        }
                                    }
                                }
                            }
                            SubmitState::DraftNotConfirmed => editor.write().draft(outcome),
                            SubmitState::Failed => editor.write().failed(outcome),
                        }
                    }
                    Err(error) => {
                        // The write may have landed: the result offers a reload
                        // instead of resubmitting. The message is localized here
                        // because the backend's English copy is internal.
                        command_failed(&api, &toasts, &error);
                        editor.write().submit_error(error.kind, t(error.key()));
                    }
                }
            });
        }
    };

    let on_retry = {
        let api = api.clone();
        let toasts = app.toasts.clone();
        let activity_id = id.clone();
        move |_: ()| {
            if busy() {
                return;
            }
            let api = api.clone();
            let toasts = toasts.clone();
            let activity_id = activity_id.clone();
            busy.set(true);
            spawn_future(async move {
                let result = api.begin_submission(&activity_id).await;
                busy.set(false);
                match result {
                    Ok(StartResultDto {
                        form: Some(form), ..
                    }) => editor.write().retry(form),
                    Ok(StartResultDto {
                        code, form: None, ..
                    }) => {
                        // The refusal stays on the result screen: the draft
                        // may still be there after a later retry.
                        toasts.push(Toast::new(
                            ToastKind::Warning,
                            t(submission_code_key(code.as_deref())),
                        ));
                    }
                    Err(error) => {
                        command_failed(&api, &toasts, &error);
                    }
                }
            });
        }
    };

    let on_reload = {
        let mut detail = detail;
        move |_: ()| {
            editor.write().cancelled();
            snapshot.set(None);
            detail.restart();
        }
    };

    let on_comment = {
        let api = api.clone();
        let toasts = app.toasts.clone();
        let activity_id = id.clone();
        let mut detail = detail;
        move |content: String| {
            let content = content.trim().to_string();
            if content.is_empty() || busy() || editor.peek().comment_pending {
                return;
            }
            // A retry lives under the landed result and keeps its snapshot; the
            // read-only box refetches the page instead.
            let retrying = editor.peek().mode == DetailMode::Result;
            let target = snapshot
                .peek()
                .as_ref()
                .map(|detail| detail.id.clone())
                .unwrap_or_else(|| activity_id.clone());
            // The pending banner belongs to the landed result; the read-only
            // box only needs `busy` to protect the button.
            if retrying {
                editor.write().comment_pending();
            }
            busy.set(true);
            let api = api.clone();
            let toasts = toasts.clone();
            spawn_future(async move {
                let result = api.add_submission_comment(&target, &content).await;
                busy.set(false);
                match result {
                    Ok(()) => {
                        editor.write().comment_added();
                        if !retrying {
                            snapshot.set(None);
                            detail.restart();
                        }
                    }
                    Err(error) => {
                        // A read-only comment never turns the page into a
                        // result: only the retry under a landed submission
                        // records the failure.
                        if retrying {
                            editor.write().comment_failed();
                        }
                        command_failed(&api, &toasts, &error);
                    }
                }
            });
        }
    };

    let on_text = move |value: String| editor.write().text = value;
    let on_use_moodle_text = move |_: ()| editor.write().use_moodle_text();
    let on_comment_change = move |value: String| editor.write().comment = value;
    let on_statement = move |checked: bool| editor.write().statement = checked;

    if let Some(detail) = current {
        let text_conflict = editor.read().text_conflict();
        let EditorState {
            mode,
            form,
            files,
            text,
            base_text: _,
            comment,
            statement,
            outcome,
            comment_pending,
            comment_failed,
        } = editor();

        return rsx! {
            TaskDetailView {
                detail,
                mode,
                form,
                draft_files: files,
                text,
                comment,
                statement,
                outcome,
                busy: busy(),
                comment_pending,
                comment_failed,
                text_conflict,
                on_use_moodle_text,
                on_begin,
                on_open,
                on_back: move |_| {
                    navigator.push(Route::Tasks {});
                },
                on_upload,
                on_delete,
                on_review,
                on_edit,
                on_submit,
                on_cancel,
                on_retry,
                on_reload,
                on_comment,
                on_text,
                on_comment_change,
                on_statement,
            }
        };
    }

    let body = match state {
        // A task that is not an assignment (or no longer synced) has no
        // detail; say so quietly instead of offering a retry that cannot
        // succeed.
        Some(Err(error)) if error.kind == ErrorKind::NotFound => rsx! {
            EmptyNote { "{t(\"taskDetail.noDetail\")}" }
        },
        Some(Err(error)) => {
            rsx! { ErrorNote { kind: error.kind, on_retry: move |_| detail.restart() } }
        }
        _ => rsx! { Loading {} },
    };

    rsx! {
        Screen { title: t("taskDetail.title"),
            {body}
        }
    }
}
