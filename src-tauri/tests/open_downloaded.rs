use std::path::Path;

use rust_app_lib::commands::downloads::resolve_downloaded_path;
use rust_app_lib::db::repo::Repo;
use rust_app_lib::error::AppError;

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rust-app-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn repo_with(id: &str, local_path: Option<&str>) -> (Repo, sqlx::SqlitePool) {
    let pool = rust_app_lib::db::connect(Path::new(":memory:"))
        .await
        .unwrap();
    rust_app_lib::db::migrate(&pool).await.unwrap();

    sqlx::query(
        "INSERT INTO files (id, name, url, local_path)
         VALUES (?, 'guia.pdf', 'https://example.test/guia.pdf', ?)",
    )
    .bind(id)
    .bind(local_path)
    .execute(&pool)
    .await
    .unwrap();

    (Repo::new(pool.clone()), pool)
}

#[tokio::test]
async fn resolves_the_path_of_a_downloaded_file() {
    let dir = temp_dir("open-ok");
    let file = dir.join("guia.pdf");
    std::fs::write(&file, b"pdf").unwrap();
    let (repo, _pool) = repo_with("f1", Some(&file.display().to_string())).await;

    let resolved = resolve_downloaded_path(&repo, "f1").await.unwrap();

    assert_eq!(resolved, file);
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn a_missing_file_clears_the_record_and_reports_not_found() {
    let dir = temp_dir("open-missing");
    let (repo, pool) = repo_with("f1", Some(&dir.join("gone.pdf").display().to_string())).await;

    let result = resolve_downloaded_path(&repo, "f1").await;

    assert!(matches!(result, Err(AppError::NotFound)), "was {result:?}");
    let saved: Option<String> = sqlx::query_scalar("SELECT local_path FROM files WHERE id = 'f1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(saved, None);

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn an_unrecorded_file_reports_not_found() {
    let (repo, _pool) = repo_with("f1", None).await;

    let result = resolve_downloaded_path(&repo, "f1").await;

    assert!(matches!(result, Err(AppError::NotFound)), "was {result:?}");
}
