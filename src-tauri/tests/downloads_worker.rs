use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use rust_app_lib::db::repo::Repo;
use rust_app_lib::error::AppError;
use rust_app_lib::moodle::models::{
    MoodleAnnouncement, MoodleCourse, MoodleEvent, MoodleGradeTotal, MoodleSection,
};
use rust_app_lib::sync::sources::MoodleActivityPage;
use rust_app_lib::sync::{Downloads, MoodleSource};
use serde_json::Value;

type Events = Arc<Mutex<Vec<(String, Value)>>>;

struct FakeMoodle;

#[async_trait]
impl MoodleSource for FakeMoodle {
    async fn health(&self) -> Result<bool, AppError> {
        Ok(true)
    }

    async fn courses(&self) -> Result<Vec<MoodleCourse>, AppError> {
        unreachable!("the worker never lists courses")
    }

    async fn calendar(&self) -> Result<Vec<MoodleEvent>, AppError> {
        unreachable!("the worker never reads the calendar")
    }

    async fn sections(&self, _course_id: i64) -> Result<Vec<MoodleSection>, AppError> {
        unreachable!("the worker never lists sections")
    }

    async fn activity(&self, _url: &str) -> Result<MoodleActivityPage, AppError> {
        unreachable!("the worker never reads an activity")
    }

    async fn news_forum(&self, _course_id: i64) -> Result<Option<String>, AppError> {
        unreachable!("the worker never looks for a forum")
    }

    async fn announcements(&self, _forum_url: &str) -> Result<Vec<MoodleAnnouncement>, AppError> {
        unreachable!("the worker never reads announcements")
    }

    async fn grade_totals(&self) -> Result<Vec<MoodleGradeTotal>, AppError> {
        unreachable!("the worker never reads the grade totals")
    }

    async fn download(&self, _url: &str, dest: &Path) -> Result<PathBuf, AppError> {
        tokio::fs::write(dest, vec![b'a'; 600 * 1024])
            .await
            .map_err(|e| AppError::Internal(e.to_string()))?;
        Ok(dest.to_path_buf())
    }

    async fn download_with_progress(
        &self,
        url: &str,
        dest: &Path,
        on_progress: Arc<dyn Fn(u64, Option<u64>) + Send + Sync>,
    ) -> Result<PathBuf, AppError> {
        let dest = self.download(url, dest).await?;
        on_progress(300 * 1024, Some(600 * 1024));
        on_progress(600 * 1024, Some(600 * 1024));
        Ok(dest)
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rust-app-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn repo_with_file() -> (Repo, sqlx::SqlitePool) {
    let pool = rust_app_lib::db::connect(Path::new(":memory:"))
        .await
        .unwrap();
    rust_app_lib::db::migrate(&pool).await.unwrap();

    sqlx::query(
        "INSERT INTO files (id, name, url, mimetype)
         VALUES ('f1', 'guia.pdf', 'https://example.test/guia.pdf', 'application/pdf')",
    )
    .execute(&pool)
    .await
    .unwrap();

    (Repo::new(pool.clone()), pool)
}

#[tokio::test]
async fn a_download_reports_started_progress_and_finished() {
    let dir = temp_dir("worker");
    let (repo, pool) = repo_with_file().await;
    let events: Events = Arc::new(Mutex::new(Vec::new()));

    let sink = Arc::clone(&events);
    let emitter: rust_app_lib::sync::EventEmitter = Arc::new(move |event: &str, payload: Value| {
        sink.lock().unwrap().push((event.to_string(), payload));
    });

    let downloads = Downloads::new(
        repo,
        Arc::new(FakeMoodle),
        dir.clone(),
        Some(Arc::clone(&emitter)),
    );
    downloads.enqueue("f1".into());

    for _ in 0..20 {
        if events
            .lock()
            .unwrap()
            .iter()
            .any(|(name, _)| name == "download://finished")
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    let events = events.lock().unwrap().clone();
    let names: Vec<&str> = events.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "download://started",
            "download://progress",
            "download://progress",
            "download://finished"
        ]
    );
    assert_eq!(events[0].1, serde_json::json!("f1"));
    assert_eq!(
        events[1].1,
        serde_json::json!({"fileId": "f1", "received": 300 * 1024, "total": 600 * 1024})
    );
    assert_eq!(
        events[2].1,
        serde_json::json!({"fileId": "f1", "received": 600 * 1024, "total": 600 * 1024})
    );

    let saved: Option<String> = sqlx::query_scalar("SELECT local_path FROM files WHERE id = 'f1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(
        saved
            .as_deref()
            .is_some_and(|path| Path::new(path).exists()),
        "the path was {saved:?}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn a_failed_download_reports_the_error_without_marking_the_file() {
    struct Broken;

    #[async_trait]
    impl MoodleSource for Broken {
        async fn health(&self) -> Result<bool, AppError> {
            Ok(true)
        }
        async fn courses(&self) -> Result<Vec<MoodleCourse>, AppError> {
            unreachable!()
        }
        async fn calendar(&self) -> Result<Vec<MoodleEvent>, AppError> {
            unreachable!()
        }
        async fn sections(&self, _course_id: i64) -> Result<Vec<MoodleSection>, AppError> {
            unreachable!()
        }
        async fn activity(&self, _url: &str) -> Result<MoodleActivityPage, AppError> {
            unreachable!()
        }
        async fn news_forum(&self, _course_id: i64) -> Result<Option<String>, AppError> {
            unreachable!()
        }
        async fn announcements(
            &self,
            _forum_url: &str,
        ) -> Result<Vec<MoodleAnnouncement>, AppError> {
            unreachable!()
        }
        async fn grade_totals(&self) -> Result<Vec<MoodleGradeTotal>, AppError> {
            unreachable!()
        }
        async fn download(&self, _url: &str, _dest: &Path) -> Result<PathBuf, AppError> {
            Err(AppError::Network("offline".into()))
        }
    }

    let dir = temp_dir("worker-error");
    let (repo, pool) = repo_with_file().await;
    let events: Events = Arc::new(Mutex::new(Vec::new()));

    let sink = Arc::clone(&events);
    let emitter: rust_app_lib::sync::EventEmitter = Arc::new(move |event: &str, payload: Value| {
        sink.lock().unwrap().push((event.to_string(), payload));
    });

    let downloads = Downloads::new(repo, Arc::new(Broken), dir.clone(), Some(emitter));
    downloads.enqueue("f1".into());

    for _ in 0..20 {
        if events
            .lock()
            .unwrap()
            .iter()
            .any(|(name, _)| name == "download://error")
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    let events = events.lock().unwrap().clone();
    let names: Vec<&str> = events.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        vec!["download://started", "download://error"],
        "events were {events:?}"
    );

    let saved: Option<String> = sqlx::query_scalar("SELECT local_path FROM files WHERE id = 'f1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(saved, None);

    std::fs::remove_dir_all(&dir).ok();
}
