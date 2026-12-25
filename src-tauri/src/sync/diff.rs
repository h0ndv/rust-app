use chrono::{DateTime, Duration, Utc};
use sqlx::SqlitePool;

use crate::error::AppError;

/// A course is a baseline when it has no activities yet: everything that
/// appears in that run starts out already seen.
pub async fn is_baseline(pool: &SqlitePool, course_id: &str) -> Result<bool, AppError> {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM activities WHERE course_id = ?")
        .bind(course_id)
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not count activities: {e}")))?;
    Ok(count == 0)
}

pub async fn mark_new(pool: &SqlitePool, kind: &str, id: &str) -> Result<(), AppError> {
    sqlx::query(
        "INSERT OR IGNORE INTO events (id, kind, entity_id, created_at)
         VALUES (?, ?, ?, ?)",
    )
    .bind(format!("{kind}:{id}"))
    .bind(kind)
    .bind(id)
    .bind(Utc::now().to_rfc3339())
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("could not record the novelty: {e}")))
    .map(|_| ())
}

pub async fn acknowledge(pool: &SqlitePool, kind: &str, id: &str) -> Result<(), AppError> {
    let table = match kind {
        "activity" => "activities",
        "file" => "files",
        "announcement" => "announcements",
        other => return Err(AppError::Internal(format!("unknown type: {other}"))),
    };

    let now = Utc::now().to_rfc3339();
    sqlx::query(&format!(
        "UPDATE {table} SET acknowledged_at = ? WHERE id = ?"
    ))
    .bind(&now)
    .bind(id)
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("could not recognize the item: {e}")))?;

    sqlx::query("UPDATE events SET acknowledged_at = ? WHERE entity_id = ?")
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not recognize the novelty: {e}")))?;

    Ok(())
}

/// Marks every unread item as seen, or only those of one kind. Returns how many
/// items changed.
pub async fn acknowledge_all(pool: &SqlitePool, kind: Option<&str>) -> Result<u64, AppError> {
    let tables = match kind {
        None => vec!["activities", "files", "announcements"],
        Some("activity") => vec!["activities"],
        Some("file") => vec!["files"],
        Some("announcement") => vec!["announcements"],
        Some(other) => return Err(AppError::Internal(format!("unknown type: {other}"))),
    };
    let failed = |e: sqlx::Error| AppError::Internal(format!("could not recognize the items: {e}"));

    let now = Utc::now().to_rfc3339();
    let mut transaction = pool.begin().await.map_err(failed)?;
    let mut changed = 0;

    for table in tables {
        sqlx::query(&format!(
            "UPDATE events SET acknowledged_at = ?
             WHERE acknowledged_at IS NULL
               AND entity_id IN (SELECT id FROM {table} WHERE acknowledged_at IS NULL)"
        ))
        .bind(&now)
        .execute(&mut *transaction)
        .await
        .map_err(failed)?;

        changed += sqlx::query(&format!(
            "UPDATE {table} SET acknowledged_at = ? WHERE acknowledged_at IS NULL"
        ))
        .bind(&now)
        .execute(&mut *transaction)
        .await
        .map_err(failed)?
        .rows_affected();
    }

    transaction.commit().await.map_err(failed)?;
    Ok(changed)
}

/// Archives what has not been seen for 7 days, only from courses that synced
/// well in the last hour. A failed course archives nothing.
pub async fn archive_stale(pool: &SqlitePool, now: DateTime<Utc>) -> Result<u64, AppError> {
    let cutoff = (now - Duration::days(7)).to_rfc3339();
    let synced_after = (now - Duration::hours(1)).to_rfc3339();
    let stamp = now.to_rfc3339();

    let activities = sqlx::query(
        "UPDATE activities SET archived_at = ?
         WHERE archived_at IS NULL
           AND (last_seen_at IS NULL OR last_seen_at < ?)
           AND course_id IN (
                SELECT id FROM courses
                WHERE last_synced_at IS NOT NULL AND last_synced_at >= ?
           )",
    )
    .bind(&stamp)
    .bind(&cutoff)
    .bind(&synced_after)
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("could not archive tasks: {e}")))?
    .rows_affected();

    let files = sqlx::query(
        "UPDATE files SET archived_at = ?
         WHERE archived_at IS NULL
           AND (last_seen_at IS NULL OR last_seen_at < ?)
           AND course_id IN (
                SELECT id FROM courses
                WHERE last_synced_at IS NOT NULL AND last_synced_at >= ?
           )",
    )
    .bind(&stamp)
    .bind(&cutoff)
    .bind(&synced_after)
    .execute(pool)
    .await
    .map_err(|e| AppError::Internal(format!("could not archive resources: {e}")))?
    .rows_affected();

    Ok(activities + files)
}

/// Deletes archived tasks and resources older than the retention window. A
/// window of zero keeps everything.
pub async fn purge_archived(
    pool: &SqlitePool,
    now: DateTime<Utc>,
    days: u32,
) -> Result<u64, AppError> {
    if days == 0 {
        return Ok(0);
    }

    let cutoff = (now - Duration::days(i64::from(days))).to_rfc3339();

    let paths: Vec<String> = sqlx::query_scalar(
        "SELECT local_path FROM files
         WHERE archived_at IS NOT NULL AND archived_at < ? AND local_path IS NOT NULL",
    )
    .bind(&cutoff)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::Internal(format!("could not read the downloaded copies: {e}")))?;

    // The copy belongs to the record: keep the folder free of orphans. A file
    // locked by another program stays on disk; the row still goes.
    for path in &paths {
        let _ = tokio::fs::remove_file(path).await;
    }

    let files = sqlx::query("DELETE FROM files WHERE archived_at IS NOT NULL AND archived_at < ?")
        .bind(&cutoff)
        .execute(pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not purge resources: {e}")))?
        .rows_affected();

    let activities =
        sqlx::query("DELETE FROM activities WHERE archived_at IS NOT NULL AND archived_at < ?")
            .bind(&cutoff)
            .execute(pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not purge tasks: {e}")))?
            .rows_affected();

    Ok(activities + files)
}
