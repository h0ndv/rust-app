use chrono::{Duration, Utc};
use sqlx::SqlitePool;

use rust_app_lib::db::repo::Repo;
use rust_app_lib::db::{connect, migrate};
use rust_app_lib::sync::purge_archived;

async fn pool() -> SqlitePool {
    let pool = connect(std::path::Path::new(":memory:")).await.unwrap();
    migrate(&pool).await.unwrap();

    sqlx::query("INSERT INTO course_groups (id, code, name) VALUES ('g1', 'IGR-1', 'Mineria')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO courses (id, group_id, source, fullname) VALUES ('c1', 'g1', 'moodle', 'Mineria')",
    )
    .execute(&pool)
    .await
    .unwrap();

    pool
}

fn stamp(days_ago: i64) -> String {
    (Utc::now() - Duration::days(days_ago)).to_rfc3339()
}

async fn task(pool: &SqlitePool, id: &str, archived_at: Option<&str>) {
    sqlx::query(
        "INSERT INTO activities (id, course_id, name, modtype, archived_at)
         VALUES (?, 'c1', ?, 'assign', ?)",
    )
    .bind(id)
    .bind(id)
    .bind(archived_at)
    .execute(pool)
    .await
    .unwrap();
}

async fn file(pool: &SqlitePool, id: &str, archived_at: Option<&str>) {
    sqlx::query(
        "INSERT INTO files (id, course_id, name, url, kind, archived_at)
         VALUES (?, 'c1', ?, 'https://x/1', 'file', ?)",
    )
    .bind(id)
    .bind(id)
    .bind(archived_at)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn purge_drops_only_archives_older_than_the_window() {
    let pool = pool().await;
    let old = stamp(100);
    let recent = stamp(10);
    task(&pool, "old", Some(&old)).await;
    task(&pool, "recent", Some(&recent)).await;
    task(&pool, "live", None).await;
    file(&pool, "old-file", Some(&old)).await;
    file(&pool, "recent-file", Some(&recent)).await;

    let removed = purge_archived(&pool, Utc::now(), 90).await.unwrap();

    assert_eq!(removed, 2);
    let tasks: Vec<String> = sqlx::query_scalar("SELECT id FROM activities ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(tasks, ["live", "recent"]);
    let files: Vec<String> = sqlx::query_scalar("SELECT id FROM files ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(files, ["recent-file"]);
}

#[tokio::test]
async fn a_zero_window_keeps_every_archive() {
    let pool = pool().await;
    task(&pool, "old", Some(&stamp(1000))).await;
    file(&pool, "old-file", Some(&stamp(1000))).await;

    assert_eq!(purge_archived(&pool, Utc::now(), 0).await.unwrap(), 0);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM activities")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn purge_removes_the_downloaded_copy_too() {
    let pool = pool().await;
    let path = std::env::temp_dir().join(format!(
        "rust-app-purge-{}-{}.pdf",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    tokio::fs::write(&path, b"guia").await.unwrap();
    sqlx::query(
        "INSERT INTO files (id, course_id, name, url, kind, local_path, archived_at)
         VALUES ('old-file', 'c1', 'Guia.pdf', 'https://x/g', 'file', ?, ?)",
    )
    .bind(path.to_string_lossy().to_string())
    .bind(stamp(100))
    .execute(&pool)
    .await
    .unwrap();

    purge_archived(&pool, Utc::now(), 90).await.unwrap();

    assert!(
        !path.exists(),
        "the downloaded copy stayed at {}",
        path.display()
    );
}

#[tokio::test]
async fn the_retention_setting_defaults_to_ninety_days() {
    let repo = Repo::new(pool().await);

    assert_eq!(repo.archive_retention_days().await.unwrap(), 90);

    sqlx::query("INSERT INTO settings (key, value) VALUES ('archive_retention_days', '30')")
        .execute(repo.pool())
        .await
        .unwrap();
    assert_eq!(repo.archive_retention_days().await.unwrap(), 30);

    sqlx::query("UPDATE settings SET value = 'not a number' WHERE key = 'archive_retention_days'")
        .execute(repo.pool())
        .await
        .unwrap();
    assert_eq!(repo.archive_retention_days().await.unwrap(), 90);
}

#[tokio::test]
async fn clearing_the_local_tables_keeps_the_settings() {
    let pool = pool().await;
    sqlx::query(
        "INSERT INTO sync_runs (id, started_at, status) VALUES ('r1', '2026-11-28T10:00:00Z', 'ok')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO settings (key, value) VALUES ('theme', 'dark')")
        .execute(&pool)
        .await
        .unwrap();

    let deleted = rust_app_lib::commands::clear_local_tables(&pool)
        .await
        .unwrap();

    assert!(deleted >= 3, "deleted {deleted} rows");
    let courses: i64 = sqlx::query_scalar("SELECT count(*) FROM courses")
        .fetch_one(&pool)
        .await
        .unwrap();
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM sync_runs")
        .fetch_one(&pool)
        .await
        .unwrap();
    let settings: i64 = sqlx::query_scalar("SELECT count(*) FROM settings")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((courses, runs, settings), (0, 0, 1));
}
