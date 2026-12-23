use contracts::SubmissionDraftDto;
use sqlx::SqlitePool;

use crate::error::AppError;

/// A draft older than this belongs to an editor nobody finished; resurrecting
/// it months later would be worse than losing it.
const DRAFT_TTL: &str = "-7 days";

pub async fn load(
    pool: &SqlitePool,
    activity_id: &str,
) -> Result<Option<SubmissionDraftDto>, AppError> {
    let row: Option<(String, Option<String>, String, i64)> = sqlx::query_as(
        "SELECT online_text, base_text, comment, statement_accepted
         FROM submission_drafts
         WHERE activity_id = ? AND updated_at >= datetime('now', ?)",
    )
    .bind(activity_id)
    .bind(DRAFT_TTL)
    .fetch_optional(pool)
    .await
    .map_err(|error| AppError::Internal(format!("could not read the submission draft: {error}")))?;

    Ok(row.map(
        |(online_text, base_text, comment, statement_accepted)| SubmissionDraftDto {
            online_text,
            base_text,
            comment,
            statement_accepted: statement_accepted != 0,
        },
    ))
}

/// Saving an empty draft drops the row: it holds nothing Moodle does not have.
pub async fn save(
    pool: &SqlitePool,
    activity_id: &str,
    draft: &SubmissionDraftDto,
) -> Result<(), AppError> {
    if draft.is_empty() {
        return clear(pool, activity_id).await;
    }

    sqlx::query(
        "INSERT INTO submission_drafts
            (activity_id, online_text, base_text, comment, statement_accepted, updated_at)
         VALUES (?, ?, ?, ?, ?, datetime('now'))
         ON CONFLICT(activity_id) DO UPDATE SET
            online_text = excluded.online_text,
            base_text = excluded.base_text,
            comment = excluded.comment,
            statement_accepted = excluded.statement_accepted,
            updated_at = excluded.updated_at",
    )
    .bind(activity_id)
    .bind(&draft.online_text)
    .bind(&draft.base_text)
    .bind(&draft.comment)
    .bind(i64::from(draft.statement_accepted))
    .execute(pool)
    .await
    .map_err(|error| AppError::Internal(format!("could not save the submission draft: {error}")))?;

    sqlx::query("DELETE FROM submission_drafts WHERE updated_at < datetime('now', ?)")
        .bind(DRAFT_TTL)
        .execute(pool)
        .await
        .map_err(|error| AppError::Internal(format!("could not prune the drafts: {error}")))?;

    Ok(())
}

/// The text and the statement reached Moodle. The comment is a separate write
/// that has not happened yet, so it stays until it is posted.
pub async fn keep_comment(pool: &SqlitePool, activity_id: &str) -> Result<(), AppError> {
    let comment = load(pool, activity_id)
        .await?
        .map(|draft| draft.comment)
        .filter(|comment| !comment.trim().is_empty())
        .unwrap_or_default();

    save(
        pool,
        activity_id,
        &SubmissionDraftDto {
            comment,
            ..Default::default()
        },
    )
    .await
}

/// Drops the drafted comment once it is posted. A different comment, sent from
/// the read-only box, leaves the draft alone.
pub async fn comment_posted(
    pool: &SqlitePool,
    activity_id: &str,
    content: &str,
) -> Result<(), AppError> {
    let Some(mut draft) = load(pool, activity_id).await? else {
        return Ok(());
    };
    if draft.comment.trim() != content.trim() {
        return Ok(());
    }
    draft.comment.clear();
    save(pool, activity_id, &draft).await
}

pub async fn clear(pool: &SqlitePool, activity_id: &str) -> Result<(), AppError> {
    sqlx::query("DELETE FROM submission_drafts WHERE activity_id = ?")
        .bind(activity_id)
        .execute(pool)
        .await
        .map_err(|error| {
            AppError::Internal(format!("could not clear the submission draft: {error}"))
        })?;
    Ok(())
}
