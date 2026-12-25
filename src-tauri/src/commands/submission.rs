use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Utc;
use sqlx::{FromRow, SqlitePool};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::db::drafts;
use crate::error::AppError;
use crate::moodle::assign::{
    AssignmentView, MoodleComment, SubmissionForm, parse_assignment_view, parse_submission_form,
};
use crate::moodle::models::{AssignmentState, MoodleFile};
use crate::state::AppState;
use crate::submission::{SubmissionError, SubmissionService, form_dto, sanitize_html};
use crate::sync::orchestrator::activity_status;

use super::Cmd;
use super::dto::{
    AssignmentFileDto, DeleteResultDto, GradingDto, PickResultDto, PickedFileDto, StartResultDto,
    SubmissionCommentDto, SubmissionDraftDto, SubmissionDto, SubmissionFileDto, SubmissionFormDto,
    SubmissionState, SubmitOutcome, SubmitState, TaskCourseDto, TaskDetailDto, UploadResultDto,
};

/// The local activity plus the course and group it belongs to. The `LEFT JOIN`
/// and the course row can be null, so those columns stay `Option`.
#[derive(Debug, Clone, FromRow, Default)]
pub struct TaskContextRow {
    pub id: String,
    pub cmid: Option<i64>,
    pub title: String,
    pub modtype: String,
    pub due_at: Option<i64>,
    pub open_at: Option<i64>,
    pub cutoff_at: Option<i64>,
    pub status: Option<String>,
    pub submitted: Option<bool>,
    pub graded: Option<bool>,
    pub grade: Option<f64>,
    /// The description the sync stored. It is the offline fallback for the
    /// live page, so a detail keeps a body when Moodle cannot be read.
    pub description: String,
    pub url: Option<String>,
    pub course_fullname: String,
    pub course_section: Option<String>,
    pub course_shortname: Option<String>,
    pub course_teacher: Option<String>,
    pub group_id: Option<String>,
    pub group_name: Option<String>,
}

const TASK_CONTEXT_SQL: &str = "SELECT a.id, a.cmid, a.name AS title, a.modtype, a.due_at,
        a.open_at, a.cutoff_at, a.status, a.submitted, a.graded, a.grade, a.description, a.url,
        c.fullname AS course_fullname, c.section AS course_section,
        c.shortname AS course_shortname, c.teacher AS course_teacher,
        g.id AS group_id, g.name AS group_name
   FROM activities a
   JOIN courses c ON c.id = a.course_id
   LEFT JOIN course_groups g ON g.id = c.group_id
   WHERE a.id = ? AND a.archived_at IS NULL";

const COMMENTS_WARNING: &str = "comments_unavailable";
const EDIT_FORM_WARNING: &str = "edit_form_unavailable";
/// The live page could not be read or parsed, so the detail is the local row.
/// The UI renders the offline snapshot with a retry hint instead of an error.
const LIVE_WARNING: &str = "live_unavailable";

async fn load_context(pool: &SqlitePool, activity_id: &str) -> Result<TaskContextRow, AppError> {
    sqlx::query_as::<_, TaskContextRow>(TASK_CONTEXT_SQL)
        .bind(activity_id)
        .fetch_optional(pool)
        .await
        .map_err(|error| AppError::Internal(format!("could not read the activity: {error}")))?
        .ok_or(AppError::NotFound)
}

/// The commands only drive Moodle assignments; anything else is not a detail.
fn assignment_cmid(context: &TaskContextRow) -> Cmd<i64> {
    if context.modtype != "assign" {
        return Err(AppError::NotFound);
    }
    context.cmid.ok_or(AppError::NotFound)
}

/// The edit form is the editability gate. A page that offers the action but
/// answers without a form (`error/nopermission`, a closed page) is read-only,
/// not a parse failure, and a date never decides it.
fn edit_form_for(view: &mut AssignmentView, html: &str) -> Cmd<Option<SubmissionForm>> {
    match parse_submission_form(html)? {
        Some(form) => Ok(Some(form)),
        None => {
            view.can_edit = false;
            Ok(None)
        }
    }
}

/// A live page whose state could not be read is not an authority on the
/// submission; only then does the local row fill the gaps.
fn live_authority(view: &AssignmentView) -> bool {
    view.state != AssignmentState::Unknown
}

fn submission_state(state: AssignmentState) -> SubmissionState {
    match state {
        AssignmentState::New => SubmissionState::New,
        AssignmentState::Draft => SubmissionState::Draft,
        AssignmentState::Submitted => SubmissionState::Submitted,
        AssignmentState::Reopened => SubmissionState::Reopened,
        AssignmentState::Closed => SubmissionState::Closed,
        AssignmentState::NotOpen => SubmissionState::NotOpen,
        AssignmentState::Unknown => SubmissionState::Unknown,
    }
}

fn attachment_dto(file: &MoodleFile) -> AssignmentFileDto {
    AssignmentFileDto {
        name: file.name.clone(),
        url: file.url.clone(),
        mimetype: file.mimetype.clone(),
        size: file.size,
    }
}

fn submitted_file_dto(file: &MoodleFile) -> SubmissionFileDto {
    SubmissionFileDto {
        name: file.name.clone(),
        size: file.size,
        url: (!file.url.is_empty()).then(|| file.url.clone()),
    }
}

/// The comment list the parser keeps: id, content and time only. Moodle also
/// sends the author's full name, which is never read or stored.
fn comment_dto(comment: &MoodleComment) -> SubmissionCommentDto {
    SubmissionCommentDto {
        id: comment.id.clone(),
        content: comment.content.clone(),
        time: comment.time.clone(),
    }
}

fn grading_dto(view: &AssignmentView) -> Option<GradingDto> {
    if !view.graded {
        return None;
    }

    let status = if view.grading_status.trim().is_empty() {
        view.status_raw.clone()
    } else {
        view.grading_status.clone()
    };

    Some(GradingDto {
        grade: view.grade,
        status,
        graded_on: view.graded_on.clone(),
        feedback_html: view
            .feedback_html
            .as_deref()
            .map(sanitize_html)
            .filter(|html| !html.trim().is_empty()),
    })
}

fn course_dto(context: &TaskContextRow) -> TaskCourseDto {
    TaskCourseDto {
        group_id: context.group_id.clone().unwrap_or_default(),
        group_name: context.group_name.clone().unwrap_or_default(),
        section: context.course_section.clone(),
        shortname: context.course_shortname.clone(),
        fullname: context.course_fullname.clone(),
        teacher: context.course_teacher.clone(),
    }
}

/// Builds the detail from what the service already read. The statement and
/// the description are sanitized here; the notice heads the warnings.
pub fn detail_dto(
    context: &TaskContextRow,
    view: &AssignmentView,
    form: Option<&SubmissionFormDto>,
    comments: Vec<SubmissionCommentDto>,
    warnings: Vec<String>,
) -> TaskDetailDto {
    let mut all_warnings = Vec::new();
    if let Some(notice) = view.notice.as_ref() {
        all_warnings.push(notice.clone());
    }
    all_warnings.extend(warnings);

    // Moodle comments can carry HTML; only the allowed structural tags reach
    // the UI, exactly like the description.
    let comments = comments
        .into_iter()
        .map(|comment| SubmissionCommentDto {
            content: sanitize_html(&comment.content),
            ..comment
        })
        .collect();

    // A preview never carries a live session: the editor is opened by
    // `begin_submission`, which owns the id and the expiry.
    let form = form.map(|form| SubmissionFormDto {
        session_id: String::new(),
        expires_at: 0,
        ..form.clone()
    });

    // The live page is the authority once its state parses; an unreadable
    // state falls back to the local row instead of guessing.
    let live = live_authority(view);

    TaskDetailDto {
        id: context.id.clone(),
        title: context.title.clone(),
        course: course_dto(context),
        status: context.status.clone(),
        submitted: if live {
            view.state == AssignmentState::Submitted
        } else {
            context.submitted.unwrap_or(false)
        },
        graded: if live {
            view.graded
        } else {
            context.graded.unwrap_or(false)
        },
        grade: if live { view.grade } else { context.grade },
        open_at: if live { view.open_at } else { context.open_at },
        due_at: if live { view.due_at } else { context.due_at },
        cutoff_at: if live {
            view.cutoff_at
        } else {
            context.cutoff_at
        },
        description_html: sanitize_html(&view.description_html),
        attachments: view.attachments.iter().map(attachment_dto).collect(),
        submission: SubmissionDto {
            state: submission_state(view.state),
            can_edit: form.is_some() || view.can_edit,
            group_submission: view.group_submission,
            files: view
                .submitted_files
                .iter()
                .map(submitted_file_dto)
                .collect(),
            online_text: view.online_text.clone(),
            comments,
            comment_enabled: view.comment_target.is_some(),
        },
        grading: grading_dto(view),
        form,
        warnings: all_warnings,
        url: context.url.clone(),
    }
}

/// The stored description is text with one line per paragraph.
fn paragraphs(description: &str) -> String {
    description
        .lines()
        .map(|line| format!("<p>{line}</p>"))
        .collect()
}

/// The offline snapshot: the local activity row and nothing else. It is the
/// fallback for a detail whose live page could not be fetched or parsed, so it
/// never claims an editor, a file list or a comment box the app cannot prove.
pub fn local_detail(context: &TaskContextRow, warnings: Vec<String>) -> TaskDetailDto {
    let submitted = context.submitted.unwrap_or(false);
    let graded = context.graded.unwrap_or(false);
    let state = if graded {
        SubmissionState::Graded
    } else if submitted {
        SubmissionState::Submitted
    } else {
        SubmissionState::Unknown
    };

    TaskDetailDto {
        id: context.id.clone(),
        title: context.title.clone(),
        course: course_dto(context),
        status: context.status.clone(),
        submitted,
        graded,
        grade: context.grade,
        open_at: context.open_at,
        due_at: context.due_at,
        cutoff_at: context.cutoff_at,
        description_html: sanitize_html(&paragraphs(&context.description)),
        attachments: Vec::new(),
        submission: SubmissionDto {
            state,
            can_edit: false,
            group_submission: false,
            files: Vec::new(),
            online_text: None,
            comments: Vec::new(),
            comment_enabled: false,
        },
        grading: context.grade.map(|grade| GradingDto {
            grade: Some(grade),
            status: String::new(),
            graded_on: None,
            feedback_html: None,
        }),
        form: None,
        warnings,
        url: context.url.clone(),
    }
}

/// Comments are a secondary read: a failure becomes a warning instead of
/// hiding a detail that is otherwise complete.
async fn load_comments(
    submissions: &SubmissionService,
    view: &AssignmentView,
) -> (Vec<SubmissionCommentDto>, Vec<String>) {
    let Some(target) = view.comment_target.as_ref() else {
        return (Vec::new(), Vec::new());
    };

    match submissions.get_comments(target).await {
        Ok(comments) => (comments.iter().map(comment_dto).collect(), Vec::new()),
        Err(_) => (Vec::new(), vec![COMMENTS_WARNING.to_string()]),
    }
}

/// The editor for a refreshed detail. A failed read is a warning, never a
/// failure: the submission already landed and the page can be reopened.
async fn detail_edit_form(
    submissions: &SubmissionService,
    view: &mut AssignmentView,
    cmid: i64,
) -> (Option<SubmissionFormDto>, Vec<String>) {
    if !view.can_edit {
        return (None, Vec::new());
    }

    detail_form(view, submissions.edit_form(cmid).await)
}

/// The read's outcome without the network. An absent form is a read-only page
/// and an unreadable one is a warning, so neither can hide a detail. A form
/// that cannot be read also closes the editor: the design's rule is that an
/// absent form means `can_edit = false`, never a button that cannot work.
fn detail_form(
    view: &mut AssignmentView,
    edit_html: Result<String, AppError>,
) -> (Option<SubmissionFormDto>, Vec<String>) {
    let Ok(html) = edit_html else {
        view.can_edit = false;
        return (None, vec![EDIT_FORM_WARNING.to_string()]);
    };

    match edit_form_for(view, &html) {
        Ok(Some(form)) => (Some(form_dto(&form, view)), Vec::new()),
        Ok(None) => (None, Vec::new()),
        Err(_) => {
            view.can_edit = false;
            (None, vec![EDIT_FORM_WARNING.to_string()])
        }
    }
}

#[tauri::command]
pub async fn get_task_detail(
    state: State<'_, AppState>,
    submissions: State<'_, Arc<SubmissionService>>,
    activity_id: String,
) -> Cmd<TaskDetailDto> {
    let mut context = load_context(&state.pool, &activity_id).await?;
    let cmid = assignment_cmid(&context)?;

    // The detail is live; the local activity row is the offline fallback. A
    // page that cannot be fetched or parsed used to be a dead end, so it now
    // returns the local snapshot with `live_unavailable` and no editor.
    let live = submissions
        .view(cmid)
        .await
        .and_then(|html| parse_assignment_view(&html));
    let mut view = match live {
        Ok(view) => view,
        Err(error) => {
            // Keep the failure diagnosable: a parser regression must not look
            // like an ordinary offline moment.
            tracing::warn!(%error, "serving the local detail: the live page is unavailable");
            return Ok(local_detail(&context, vec![LIVE_WARNING.to_string()]));
        }
    };

    // The design's list/detail consistency rule: a graded page refreshes the
    // known grade. The UPDATE is narrow and never clears a grade.
    if let Some(grade) = grade_update(&view, &context) {
        let submitted = view.state == AssignmentState::Submitted;
        let status = activity_status("assign", Some(submitted), Some(view.graded), view.due_at);

        match save_live_grade(
            &state.pool,
            &context.id,
            grade,
            view.graded,
            submitted,
            status,
        )
        .await
        {
            Ok(()) => {
                context.grade = Some(grade);
                context.graded = Some(true);
                context.submitted = Some(submitted);
                context.status = Some(status.to_string());
            }
            Err(error) => {
                // The detail is still correct: the page already shows it.
                tracing::warn!(%error, "could not update the grade from the detail page");
            }
        }
    }

    let mut warnings = Vec::new();
    // A preview form is a nicety, never a reason to fail the detail: a failed
    // read degrades to `form = None` plus `edit_form_unavailable`.
    let (form, form_warnings) = detail_edit_form(&submissions, &mut view, cmid).await;
    warnings.extend(form_warnings);

    let (comments, comment_warnings) = load_comments(&submissions, &view).await;
    warnings.extend(comment_warnings);

    Ok(detail_dto(
        &context,
        &view,
        form.as_ref(),
        comments,
        warnings,
    ))
}

#[tauri::command]
pub async fn begin_submission(
    state: State<'_, AppState>,
    submissions: State<'_, Arc<SubmissionService>>,
    activity_id: String,
) -> Cmd<StartResultDto> {
    let context = load_context(&state.pool, &activity_id).await?;
    let cmid = assignment_cmid(&context)?;

    match submissions.begin(&activity_id, cmid).await {
        Ok(form) => {
            // A draft that cannot be read must not keep the editor closed.
            let draft = drafts::load(&state.pool, &activity_id)
                .await
                .unwrap_or_else(|error| {
                    tracing::warn!(%error, "could not load the submission draft");
                    None
                });
            Ok(StartResultDto {
                form: Some(form),
                draft,
                ..Default::default()
            })
        }
        Err(SubmissionError::Failure(failure)) => Ok(StartResultDto {
            code: Some(failure.code.to_string()),
            message: Some(failure.message),
            form: None,
            draft: None,
        }),
        Err(SubmissionError::App(error)) => Err(error),
    }
}

#[tauri::command]
pub async fn save_submission_draft(
    state: State<'_, AppState>,
    activity_id: String,
    draft: SubmissionDraftDto,
) -> Cmd<()> {
    drafts::save(&state.pool, &activity_id, &draft).await?;
    Ok(())
}

#[tauri::command]
pub async fn upload_submission_file(
    submissions: State<'_, Arc<SubmissionService>>,
    session_id: String,
    path: String,
) -> Cmd<UploadResultDto> {
    let path = Path::new(&path);
    // Only a path the picker returned in this session may be uploaded, so a
    // renderer bug cannot turn this command into an arbitrary file read.
    match submissions.is_picked(&session_id, path) {
        Some(true) => {}
        Some(false) => {
            return Ok(UploadResultDto {
                code: Some("invalid_file".to_string()),
                message: Some("the file was not picked in this session".to_string()),
                file: None,
            });
        }
        None => {
            return Ok(UploadResultDto {
                code: Some("session_expired".to_string()),
                message: Some(
                    "the submission session expired; open the assignment again".to_string(),
                ),
                file: None,
            });
        }
    }

    match submissions.upload_file(&session_id, path).await {
        Ok(file) => Ok(UploadResultDto {
            file: Some(file),
            ..Default::default()
        }),
        Err(SubmissionError::Failure(failure)) => Ok(UploadResultDto {
            code: Some(failure.code.to_string()),
            message: Some(failure.message),
            file: None,
        }),
        Err(SubmissionError::App(error)) => Err(error),
    }
}

#[tauri::command]
pub async fn delete_submission_file(
    submissions: State<'_, Arc<SubmissionService>>,
    session_id: String,
    name: String,
) -> Cmd<DeleteResultDto> {
    match submissions.delete_file(&session_id, &name).await {
        Ok(files) => Ok(DeleteResultDto {
            files,
            ..Default::default()
        }),
        Err(SubmissionError::Failure(failure)) => Ok(DeleteResultDto {
            code: Some(failure.code.to_string()),
            message: Some(failure.message),
            files: Vec::new(),
        }),
        Err(SubmissionError::App(error)) => Err(error),
    }
}

/// The filter label is app copy, not Moodle's, so it follows the saved
/// language instead of being hardcoded.
fn dialog_filter_label(language: &str) -> &'static str {
    if language.to_ascii_lowercase().starts_with("es") {
        "Archivos admitidos"
    } else {
        "Allowed files"
    }
}

fn picked_file(path: PathBuf) -> Option<PickedFileDto> {
    let metadata = std::fs::metadata(&path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    let name = path.file_name()?.to_string_lossy().to_string();

    Some(PickedFileDto {
        path: path.to_string_lossy().to_string(),
        name,
        size: i64::try_from(metadata.len()).unwrap_or(i64::MAX),
    })
}

fn agent_picked_files(paths: Vec<String>) -> (Vec<PickedFileDto>, usize) {
    let total = paths.len();
    let files = paths
        .into_iter()
        .filter_map(|path| picked_file(PathBuf::from(path)))
        .collect::<Vec<_>>();
    let skipped = total.saturating_sub(files.len());
    (files, skipped)
}

#[tauri::command]
pub async fn pick_submission_files(
    app: AppHandle,
    state: State<'_, AppState>,
    submissions: State<'_, Arc<SubmissionService>>,
    session_id: String,
) -> Cmd<PickResultDto> {
    let extensions = match submissions.dialog_extensions(&session_id).await {
        Ok(extensions) => extensions,
        Err(SubmissionError::Failure(failure)) => {
            return Ok(PickResultDto {
                code: Some(failure.code.to_string()),
                message: Some(failure.message),
                files: Vec::new(),
                skipped: 0,
            });
        }
        Err(SubmissionError::App(error)) => return Err(error),
    };

    let language = state
        .repo
        .language()
        .await
        .unwrap_or_else(|_| "en".to_string());
    let label = dialog_filter_label(&language);

    // The native dialog blocks its thread, so it never runs on the async
    // runtime that also drives the window.
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let dialog = app.dialog().file();
        let dialog = if extensions.is_empty() {
            dialog
        } else {
            let filters: Vec<&str> = extensions.iter().map(String::as_str).collect();
            dialog.add_filter(label, &filters)
        };
        dialog.blocking_pick_files()
    })
    .await
    .map_err(|error| AppError::Internal(format!("the file dialog failed: {error}")))?;

    let picked = picked.unwrap_or_default();
    let total = picked.len();
    let files: Vec<PickedFileDto> = picked
        .into_iter()
        .filter_map(|file| file.into_path().ok())
        .filter_map(picked_file)
        .collect();
    let skipped = total.saturating_sub(files.len());
    let picked_paths: Vec<PathBuf> = files.iter().map(|file| PathBuf::from(&file.path)).collect();
    if !submissions.remember_picked(&session_id, picked_paths) {
        return Ok(PickResultDto {
            code: Some("session_expired".to_string()),
            message: Some("the submission session expired; open the assignment again".to_string()),
            files: Vec::new(),
            skipped: 0,
        });
    }

    Ok(PickResultDto {
        files,
        skipped,
        ..Default::default()
    })
}

/// Debug-only: release builds refuse it.
#[tauri::command]
pub async fn pick_submission_files_agent(
    submissions: State<'_, Arc<SubmissionService>>,
    session_id: String,
    paths: Vec<String>,
) -> Cmd<PickResultDto> {
    if !cfg!(debug_assertions) {
        return Err(AppError::Forbidden);
    }

    let (files, skipped) = agent_picked_files(paths);
    let picked_paths: Vec<PathBuf> = files.iter().map(|file| PathBuf::from(&file.path)).collect();
    if !submissions.remember_picked(&session_id, picked_paths) {
        return Ok(PickResultDto {
            code: Some("session_expired".to_string()),
            message: Some("the submission session expired; open the assignment again".to_string()),
            files: Vec::new(),
            skipped: 0,
        });
    }

    Ok(PickResultDto {
        files,
        skipped,
        ..Default::default()
    })
}

/// The live grade is persisted only when the page is authoritative, carries a
/// grade and it differs from the local row; a narrow UPDATE never clears a
/// grade. An unreadable page is no authority: it must not rewrite the row.
fn grade_update(view: &AssignmentView, context: &TaskContextRow) -> Option<f64> {
    if !live_authority(view) {
        return None;
    }
    if !view.graded {
        return None;
    }
    let grade = view.grade?;
    if context.grade == Some(grade) && context.graded == Some(true) {
        return None;
    }
    Some(grade)
}

/// Writes the grade the live page shows together with the submission flag it
/// implies, so a graded row can never keep `submitted = false`.
async fn save_live_grade(
    pool: &SqlitePool,
    activity_id: &str,
    grade: f64,
    graded: bool,
    submitted: bool,
    status: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE activities SET grade = ?, graded = ?, submitted = ?, status = ? WHERE id = ?",
    )
    .bind(grade)
    .bind(graded)
    .bind(submitted)
    .bind(status)
    .bind(activity_id)
    .execute(pool)
    .await
    .map_err(|error| AppError::Internal(format!("could not update the grade: {error}")))?;

    Ok(())
}

/// Persists the result the run produced. The caller has already written the
/// same values on `context`, so the detail reflects the row even if this
/// bookkeeping fails.
async fn save_activity_result(
    pool: &SqlitePool,
    context: &TaskContextRow,
    status: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE activities SET submitted = ?, graded = ?, grade = ?, open_at = ?, due_at = ?,
            cutoff_at = ?, status = ?, content_hash = NULL, last_seen_at = ? WHERE id = ?",
    )
    .bind(context.submitted.unwrap_or(false))
    .bind(context.graded.unwrap_or(false))
    .bind(context.grade)
    .bind(context.open_at)
    .bind(context.due_at)
    .bind(context.cutoff_at)
    .bind(status)
    .bind(Utc::now().to_rfc3339())
    .bind(&context.id)
    .execute(pool)
    .await
    .map_err(|error| AppError::Internal(format!("could not update the activity: {error}")))?;

    Ok(())
}

/// Whether a run carries a result worth persisting. A pre-write refusal
/// (`statement_required`, `file_missing`, `group_not_supported`, `in_flight`,
/// `session_expired`) changed nothing on Moodle and must not downgrade an
/// already-submitted row; a failed run that did reach the write is handled
/// apart, by clearing only the page hash.
fn persists(state: SubmitState) -> bool {
    !matches!(state, SubmitState::Failed)
}

/// Drops the reconciliation marker so the next sync re-reads the page. It
/// touches neither the submission flag nor the grade: an unverified
/// confirmation is not proof that nothing landed.
async fn clear_content_hash(pool: &SqlitePool, activity_id: &str) -> Result<(), AppError> {
    sqlx::query("UPDATE activities SET content_hash = NULL, last_seen_at = ? WHERE id = ?")
        .bind(Utc::now().to_rfc3339())
        .bind(activity_id)
        .execute(pool)
        .await
        .map_err(|error| {
            AppError::Internal(format!("could not clear the activity hash: {error}"))
        })?;

    Ok(())
}

/// Writes a landed run on the local row. The live page decides when its state
/// parses; a draft over an earlier submission keeps the row submitted, and a
/// draft that was never confirmed does not clear the hash of a refusal.
///
/// A `Failed` run normally changed nothing and leaves the row untouched. The
/// exception is a failed run that carries a page: it did reach the write (an
/// unverified confirmation, a save re-read as undecidable), so only the
/// `content_hash` is cleared and the stored submission state stays as it was.
async fn persist_run(
    pool: &SqlitePool,
    context: &mut TaskContextRow,
    state: SubmitState,
    view: Option<&AssignmentView>,
) {
    if !persists(state) {
        // The write may have landed: forget what the last page parse knew so
        // the next sync reads it again. Everything else stays untouched.
        if view.is_some()
            && let Err(error) = clear_content_hash(pool, &context.id).await
        {
            tracing::warn!(%error, "could not clear the activity hash after a submission");
        }
        return;
    }

    let page = match view {
        Some(view) if live_authority(view) => Some(view),
        _ => None,
    };

    // Only a `Submitted` run proves a submission; a draft over an existing
    // submission keeps the local flag.
    let submitted = if state == SubmitState::Submitted {
        true
    } else {
        context.submitted.unwrap_or(false)
    };
    let graded = page.map_or_else(|| context.graded.unwrap_or(false), |view| view.graded);
    // An ungraded live page clears an old grade instead of keeping it.
    let grade = page.map_or(context.grade, |view| view.grade);
    let open_at = page.map_or(context.open_at, |view| view.open_at);
    let due_at = page.map_or(context.due_at, |view| view.due_at);
    let cutoff_at = page.map_or(context.cutoff_at, |view| view.cutoff_at);
    let status = activity_status("assign", Some(submitted), Some(graded), due_at);

    // The detail must not show the row as it was before the write, even when
    // the UPDATE below fails.
    context.submitted = Some(submitted);
    context.graded = Some(graded);
    context.grade = grade;
    context.open_at = open_at;
    context.due_at = due_at;
    context.cutoff_at = cutoff_at;
    context.status = Some(status.to_string());

    if let Err(error) = save_activity_result(pool, context, status).await {
        // The submission already landed: bookkeeping is retried by the next
        // sync (the hash was cleared), never by resubmitting.
        tracing::warn!(%error, "could not update the activity after a submission");
    }
}

#[tauri::command]
pub async fn submit_assignment(
    state: State<'_, AppState>,
    submissions: State<'_, Arc<SubmissionService>>,
    session_id: String,
    online_text: String,
    statement_accepted: bool,
) -> Cmd<SubmitOutcome> {
    // `submit` consumes the session, so the activity it belongs to is read
    // first; a missing session is reported by the run itself.
    let target = submissions.session_target(&session_id);

    let run = submissions
        .submit(&session_id, &online_text, statement_accepted)
        .await?;

    // The write reached Moodle (saved or confirmed): the draft is no longer the
    // only copy of the text, but it still is of the comment. An ambiguous
    // failure keeps everything so a retry still has the text.
    if run.state != SubmitState::Failed
        && let Some((activity_id, _)) = target.as_ref()
        && let Err(error) = drafts::keep_comment(&state.pool, activity_id).await
    {
        tracing::warn!(%error, "could not clear the submitted draft");
    }

    // A missing local row never turns a finished write into an error the
    // student would retry.
    let mut context = match target.as_ref() {
        Some((activity_id, _)) => load_context(&state.pool, activity_id).await.ok(),
        None => None,
    };
    let mut view = run
        .view_html
        .as_deref()
        .and_then(|html| parse_assignment_view(html).ok());

    if let Some(context) = context.as_mut() {
        persist_run(&state.pool, context, run.state, view.as_ref()).await;
    }

    let cmid = target.as_ref().map(|(_, cmid)| *cmid);
    let detail = match (context.as_mut(), view.as_mut()) {
        (Some(context), Some(view)) => {
            let mut warnings = Vec::new();
            // The refreshed detail offers the editor again when the page still
            // does; a failed read is only a warning after the write landed.
            let form = match cmid {
                Some(cmid) => {
                    let (form, form_warnings) = detail_edit_form(&submissions, view, cmid).await;
                    warnings.extend(form_warnings);
                    form
                }
                None => None,
            };
            let (comments, comment_warnings) = load_comments(&submissions, view).await;
            warnings.extend(comment_warnings);
            Some(detail_dto(context, view, form.as_ref(), comments, warnings))
        }
        _ => None,
    };

    Ok(SubmitOutcome {
        state: run.state,
        code: run.code,
        message: run.message,
        detail,
    })
}

#[tauri::command]
pub async fn cancel_submission(
    state: State<'_, AppState>,
    submissions: State<'_, Arc<SubmissionService>>,
    session_id: String,
) -> Cmd<()> {
    // Cancelling discards the draft too: the session is gone, so reopening the
    // editor must not resurrect what the student abandoned.
    let target = submissions.session_target(&session_id);
    submissions.cancel(&session_id).await;
    if let Some((activity_id, _)) = target
        && let Err(error) = drafts::clear(&state.pool, &activity_id).await
    {
        tracing::warn!(%error, "could not clear the submission draft");
    }
    Ok(())
}

#[tauri::command]
pub async fn add_submission_comment(
    state: State<'_, AppState>,
    submissions: State<'_, Arc<SubmissionService>>,
    activity_id: String,
    content: String,
) -> Cmd<()> {
    let context = load_context(&state.pool, &activity_id).await?;
    let cmid = assignment_cmid(&context)?;

    submissions.add_comment(cmid, &content).await?;

    // The comment landed: a local cleanup error must not invite a second post.
    if let Err(error) = drafts::comment_posted(&state.pool, &activity_id, &content).await {
        tracing::warn!(%error, "could not clear the posted comment draft");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use sqlx::Row;

    use super::*;

    async fn test_pool() -> SqlitePool {
        let pool = crate::db::connect(std::path::Path::new(":memory:"))
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();
        pool
    }

    async fn seed_activity(pool: &SqlitePool) {
        sqlx::query(
            "INSERT INTO course_groups (id, code, name)
             VALUES ('g1', 'IGR-00167', 'Mineria de Datos')",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO courses (id, group_id, source, fullname, section, shortname, teacher)
             VALUES ('c1', 'g1', 'moodle', 'Mineria de Datos (IGR-00167-00G)', '00G',
                     '30061.202620', 'Docente')",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO activities (id, course_id, cmid, name, modtype, due_at, status,
                content_hash)
             VALUES ('assign:21932246', 'c1', 21932246, 'Actividad', 'assign', 1, 'overdue',
                     'hash')",
        )
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn the_context_reads_the_activity_group_and_course() {
        let pool = test_pool().await;
        seed_activity(&pool).await;

        let context = load_context(&pool, "assign:21932246").await.unwrap();

        assert_eq!(context.cmid, Some(21932246));
        assert_eq!(context.title, "Actividad");
        assert_eq!(context.modtype, "assign");
        assert_eq!(context.group_id.as_deref(), Some("g1"));
        assert_eq!(context.group_name.as_deref(), Some("Mineria de Datos"));
        assert_eq!(context.course_section.as_deref(), Some("00G"));
        assert_eq!(context.course_teacher.as_deref(), Some("Docente"));
        assert!(matches!(
            load_context(&pool, "assign:missing").await,
            Err(AppError::NotFound)
        ));
    }

    #[tokio::test]
    async fn a_finished_submission_updates_the_row_and_clears_the_hash() {
        let pool = test_pool().await;
        seed_activity(&pool).await;

        let mut context = load_context(&pool, "assign:21932246").await.unwrap();
        context.submitted = Some(true);
        context.graded = Some(false);
        context.due_at = Some(1);
        let status = activity_status("assign", Some(true), Some(false), Some(1));
        context.status = Some(status.to_string());

        save_activity_result(&pool, &context, status).await.unwrap();

        let row = sqlx::query(
            "SELECT submitted, graded, grade, status, content_hash, last_seen_at
             FROM activities WHERE id = ?",
        )
        .bind("assign:21932246")
        .fetch_one(&pool)
        .await
        .unwrap();

        assert!(row.get::<bool, _>("submitted"));
        assert!(!row.get::<bool, _>("graded"));
        assert!(row.get::<Option<String>, _>("content_hash").is_none());
        assert_eq!(row.get::<String, _>("status"), "submitted");
        assert!(row.get::<Option<String>, _>("last_seen_at").is_some());

        let mut context = load_context(&pool, "assign:21932246").await.unwrap();
        context.submitted = Some(false);
        context.graded = Some(true);
        context.grade = Some(6.5);
        let status = activity_status("assign", Some(false), Some(true), Some(1));

        save_activity_result(&pool, &context, status).await.unwrap();

        let row = sqlx::query("SELECT graded, grade, status FROM activities WHERE id = ?")
            .bind("assign:21932246")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(row.get::<bool, _>("graded"));
        assert_eq!(row.get::<Option<f64>, _>("grade"), Some(6.5));
        assert_eq!(row.get::<String, _>("status"), "graded");
    }

    #[tokio::test]
    async fn a_refused_run_leaves_the_row_untouched() {
        let pool = test_pool().await;
        seed_activity(&pool).await;
        sqlx::query("UPDATE activities SET submitted = 1, status = 'submitted' WHERE id = ?")
            .bind("assign:21932246")
            .execute(&pool)
            .await
            .unwrap();

        let mut context = load_context(&pool, "assign:21932246").await.unwrap();
        let submitted = context.submitted;
        let status = context.status.clone();

        persist_run(&pool, &mut context, SubmitState::Failed, None).await;

        let row = sqlx::query(
            "SELECT submitted, status, content_hash, last_seen_at
             FROM activities WHERE id = ?",
        )
        .bind("assign:21932246")
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(context.submitted, submitted);
        assert_eq!(context.status, status);
        assert!(row.get::<bool, _>("submitted"));
        assert_eq!(row.get::<String, _>("status"), "submitted");
        assert_eq!(
            row.get::<Option<String>, _>("content_hash").as_deref(),
            Some("hash"),
            "a pre-write refusal must not force a re-read"
        );
        assert!(
            row.get::<Option<String>, _>("last_seen_at").is_none(),
            "a pre-write refusal must not rewrite the row"
        );
    }

    #[tokio::test]
    async fn a_unverified_confirmation_clears_the_hash_but_not_the_row() {
        let pool = test_pool().await;
        seed_activity(&pool).await;
        sqlx::query("UPDATE activities SET submitted = 1, status = 'submitted' WHERE id = ?")
            .bind("assign:21932246")
            .execute(&pool)
            .await
            .unwrap();

        let view = parse_assignment_view(include_str!(
            "../../tests/fixtures/moodle/assign_view_22131066.html"
        ))
        .unwrap();
        let mut context = load_context(&pool, "assign:21932246").await.unwrap();

        // A pre-write refusal has no page: nothing to reconcile.
        persist_run(&pool, &mut context, SubmitState::Failed, None).await;

        let row = sqlx::query("SELECT content_hash FROM activities WHERE id = ?")
            .bind("assign:21932246")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            row.get::<Option<String>, _>("content_hash").as_deref(),
            Some("hash"),
            "a failed run without a page must not force a re-read"
        );

        // An unverified confirmation did reach the write and carries the page
        // it re-read: only the hash goes, so the next sync reads it again.
        persist_run(&pool, &mut context, SubmitState::Failed, Some(&view)).await;

        let row = sqlx::query(
            "SELECT submitted, status, content_hash, last_seen_at FROM activities WHERE id = ?",
        )
        .bind("assign:21932246")
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(
            row.get::<Option<String>, _>("content_hash").is_none(),
            "an unverified confirmation must make the sync re-read the page"
        );
        assert!(
            row.get::<bool, _>("submitted"),
            "an unverified confirmation must not clear the submission"
        );
        assert_eq!(row.get::<String, _>("status"), "submitted");
        assert!(row.get::<Option<String>, _>("last_seen_at").is_some());
    }

    #[test]
    fn a_failed_edit_form_read_degrades_to_a_warning() {
        let mut view = parse_assignment_view(include_str!(
            "../../tests/fixtures/moodle/assign_view_22131066.html"
        ))
        .unwrap();
        assert!(view.can_edit, "the fixture offers editsubmission");

        let (form, warnings) = detail_form(&mut view, Err(AppError::Network("timeout".into())));

        assert!(form.is_none());
        assert_eq!(warnings, vec![EDIT_FORM_WARNING.to_string()]);
        assert!(
            !view.can_edit,
            "a form that could not be read must not leave an editor button"
        );
    }

    #[test]
    fn an_edit_form_that_does_not_parse_is_only_a_warning() {
        let mut view = parse_assignment_view(include_str!(
            "../../tests/fixtures/moodle/assign_view_22131066.html"
        ))
        .unwrap();

        let (form, warnings) = detail_form(&mut view, Ok("<p>Hola</p>".to_string()));

        assert!(form.is_none());
        assert_eq!(warnings, vec![EDIT_FORM_WARNING.to_string()]);
        assert!(!view.can_edit);
    }

    #[tokio::test]
    async fn a_draft_run_keeps_the_earlier_submission_and_clears_a_stale_grade() {
        let pool = test_pool().await;
        seed_activity(&pool).await;
        sqlx::query(
            "UPDATE activities SET submitted = 1, graded = 1, grade = 6.5, status = 'graded'
             WHERE id = ?",
        )
        .bind("assign:21932246")
        .execute(&pool)
        .await
        .unwrap();

        let view = parse_assignment_view(include_str!(
            "../../tests/fixtures/moodle/assign_view_22131066.html"
        ))
        .unwrap();
        assert!(!view.graded, "the page is ungraded");

        let mut context = load_context(&pool, "assign:21932246").await.unwrap();
        persist_run(
            &pool,
            &mut context,
            SubmitState::DraftNotConfirmed,
            Some(&view),
        )
        .await;

        assert_eq!(context.submitted, Some(true), "a draft does not undo it");
        assert_eq!(context.graded, Some(false));
        assert_eq!(context.grade, None);

        let row =
            sqlx::query("SELECT submitted, graded, grade, status FROM activities WHERE id = ?")
                .bind("assign:21932246")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(row.get::<bool, _>("submitted"));
        assert!(!row.get::<bool, _>("graded"));
        assert_eq!(row.get::<Option<f64>, _>("grade"), None);
        assert_eq!(row.get::<String, _>("status"), "submitted");
    }

    #[tokio::test]
    async fn a_live_grade_update_never_clears_the_hash() {
        let pool = test_pool().await;
        seed_activity(&pool).await;

        let view = parse_assignment_view(include_str!(
            "../../tests/fixtures/moodle/assign_view_22042887.html"
        ))
        .unwrap();
        assert_eq!(view.state, AssignmentState::Submitted);
        assert_eq!(view.grade, Some(5.0));

        let mut context = load_context(&pool, "assign:21932246").await.unwrap();
        assert_eq!(grade_update(&view, &context), Some(5.0));

        let submitted = view.state == AssignmentState::Submitted;
        let status = activity_status("assign", Some(submitted), Some(view.graded), view.due_at);
        save_live_grade(&pool, &context.id, 5.0, view.graded, submitted, status)
            .await
            .unwrap();

        let row = sqlx::query(
            "SELECT grade, graded, submitted, status, content_hash FROM activities WHERE id = ?",
        )
        .bind("assign:21932246")
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(row.get::<Option<f64>, _>("grade"), Some(5.0));
        assert!(row.get::<bool, _>("graded"));
        assert!(
            row.get::<bool, _>("submitted"),
            "a graded page also writes the submission flag"
        );
        assert_eq!(row.get::<String, _>("status"), "graded");
        assert_eq!(
            row.get::<Option<String>, _>("content_hash").as_deref(),
            Some("hash"),
            "a grade refresh must not force a full re-read"
        );

        context.grade = Some(5.0);
        context.graded = Some(true);
        assert_eq!(
            grade_update(&view, &context),
            None,
            "an unchanged grade is not rewritten"
        );

        let mut unreadable = view.clone();
        unreadable.state = AssignmentState::Unknown;
        unreadable.grade = Some(7.0);
        assert_eq!(
            grade_update(&unreadable, &context),
            None,
            "an unreadable page must not rewrite the grade or the flags"
        );
    }

    #[test]
    fn only_a_landed_run_persists() {
        assert!(!persists(SubmitState::Failed));
        assert!(persists(SubmitState::Submitted));
        assert!(persists(SubmitState::DraftNotConfirmed));
    }

    #[test]
    fn the_dialog_filter_follows_the_saved_language() {
        assert_eq!(dialog_filter_label("es"), "Archivos admitidos");
        assert_eq!(dialog_filter_label("es-CL"), "Archivos admitidos");
        assert_eq!(dialog_filter_label("en"), "Allowed files");
        assert_eq!(dialog_filter_label(""), "Allowed files");
    }

    #[test]
    fn an_absent_edit_form_is_read_only_despite_the_dates() {
        let mut view = parse_assignment_view(include_str!(
            "../../tests/fixtures/moodle/assign_view_20191231.html"
        ))
        .unwrap();
        assert!(view.can_edit, "the page offers editsubmission");

        let form = edit_form_for(
            &mut view,
            include_str!("../../tests/fixtures/moodle/assign_edit_nopermission.html"),
        )
        .unwrap();

        assert!(form.is_none());
        assert!(
            !view.can_edit,
            "the absent form locks the editor, not the dates"
        );
    }

    #[test]
    fn a_parsed_edit_form_keeps_the_view_editable() {
        let mut view = parse_assignment_view(include_str!(
            "../../tests/fixtures/moodle/assign_view_22131066.html"
        ))
        .unwrap();

        let form = edit_form_for(
            &mut view,
            include_str!("../../tests/fixtures/moodle/assign_edit_22131066.html"),
        )
        .unwrap();

        assert!(form.is_some());
        assert!(view.can_edit);
    }

    #[test]
    fn agent_picked_files_skip_directories_and_missing_paths() {
        let folder =
            std::env::temp_dir().join(format!("rust-app-agent-pick-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("agent_upload.txt");
        std::fs::write(&file, b"test").unwrap();

        let (files, skipped) = agent_picked_files(vec![
            file.to_string_lossy().to_string(),
            folder.to_string_lossy().to_string(),
            folder.join("missing.txt").to_string_lossy().to_string(),
        ]);

        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "agent_upload.txt");
        assert_eq!(files[0].size, 4);
        assert_eq!(skipped, 2);

        let _ = std::fs::remove_dir_all(&folder);
    }
}
