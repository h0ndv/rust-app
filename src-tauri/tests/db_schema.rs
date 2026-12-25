use std::path::Path;

use rust_app_lib::db::models::{Activity, Course, GradeComponent, GradeGpa};
use rust_app_lib::db::repo::Repo;
use rust_app_lib::db::{connect, migrate};

async fn test_pool() -> sqlx::SqlitePool {
    let pool = connect(Path::new(":memory:")).await.unwrap();
    migrate(&pool).await.unwrap();
    pool
}

#[tokio::test]
async fn sync_interval_defaults_and_clamps() {
    let pool = test_pool().await;
    let repo = Repo::new(pool.clone());

    assert_eq!(repo.sync_interval_minutes().await.unwrap(), 30);

    for (value, expected) in [("5", 5), ("0", 5), ("nope", 30), ("99999", 1440)] {
        sqlx::query(
            "INSERT INTO settings (key, value) VALUES ('sync_interval_minutes', ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )
        .bind(value)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(repo.sync_interval_minutes().await.unwrap(), expected);
    }
}

#[tokio::test]
async fn downloads_dir_uses_setting_or_fallback() {
    let pool = test_pool().await;
    let repo = Repo::new(pool.clone());
    let fallback = std::path::Path::new("C:\\fallback");

    assert_eq!(
        repo.downloads_dir(fallback).await.unwrap(),
        fallback.to_path_buf()
    );

    sqlx::query(
        "INSERT INTO settings (key, value) VALUES ('downloads_dir', 'C:\\chosen')
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        repo.downloads_dir(fallback).await.unwrap(),
        std::path::PathBuf::from("C:\\chosen")
    );

    sqlx::query("UPDATE settings SET value = '   ' WHERE key = 'downloads_dir'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        repo.downloads_dir(fallback).await.unwrap(),
        fallback.to_path_buf()
    );
}

#[tokio::test]
async fn acknowledge_all_follows_the_kind_and_counts_what_changed() {
    let pool = test_pool().await;

    for statement in [
        "INSERT INTO courses (id, source, fullname) VALUES ('moodle:1', 'moodle', 'Course')",
        "INSERT INTO activities (id, course_id, name, modtype)
         VALUES ('assign:1', 'moodle:1', 'Task', 'assign')",
        "INSERT INTO activities (id, course_id, name, modtype, acknowledged_at)
         VALUES ('assign:2', 'moodle:1', 'Seen', 'assign', '2026-01-01T00:00:00Z')",
        "INSERT INTO announcements (id, course_id, title, body)
         VALUES ('a1', 'moodle:1', 'Notice', '')",
        "INSERT INTO events (id, kind, entity_id, created_at)
         VALUES ('e1', 'activity', 'assign:1', '2026-11-21T10:00:00Z')",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }

    let all = |kind| rust_app_lib::sync::acknowledge_all(&pool, kind);
    assert_eq!(all(Some("announcement")).await.unwrap(), 1);
    let unread: i64 =
        sqlx::query_scalar("SELECT count(*) FROM activities WHERE acknowledged_at IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(unread, 1, "the other kinds stay unread");

    assert_eq!(all(None).await.unwrap(), 1);
    assert_eq!(all(None).await.unwrap(), 0);
    assert!(all(Some("bogus")).await.is_err());

    let seen: String =
        sqlx::query_scalar("SELECT acknowledged_at FROM activities WHERE id = 'assign:2'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(seen, "2026-01-01T00:00:00Z", "the first reading is kept");
    let event: Option<String> =
        sqlx::query_scalar("SELECT acknowledged_at FROM events WHERE id = 'e1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(event.is_some());
}

#[tokio::test]
async fn acknowledge_marks_the_entity_and_event() {
    let pool = test_pool().await;

    sqlx::query(
        "INSERT INTO courses (id, source, fullname)
         VALUES ('moodle:1', 'moodle', 'Course')",
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO activities (id, course_id, name, modtype)
         VALUES ('assign:1', 'moodle:1', 'Task', 'assign')",
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO events (id, kind, entity_id, created_at)
         VALUES ('activity:assign:1', 'activity', 'assign:1', '2026-11-21T10:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();

    rust_app_lib::sync::acknowledge(&pool, "activity", "assign:1")
        .await
        .unwrap();

    let activity: Option<String> =
        sqlx::query_scalar("SELECT acknowledged_at FROM activities WHERE id = 'assign:1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let event: Option<String> =
        sqlx::query_scalar("SELECT acknowledged_at FROM events WHERE entity_id = 'assign:1'")
            .fetch_one(&pool)
            .await
            .unwrap();

    assert!(activity.is_some());
    assert!(event.is_some());
}

#[tokio::test]
async fn creates_all_tables() {
    let pool = test_pool().await;
    for table in [
        "course_groups",
        "courses",
        "sections",
        "activities",
        "files",
        "grade_items",
        "grade_totals",
        "grade_gpa",
        "schedule_events",
        "announcements",
        "sync_runs",
        "source_status",
        "settings",
        "events",
        "course_links",
        "search_index",
        "recent_searches",
        "news_forums",
        "grade_components",
        "submission_drafts",
    ] {
        let exists: i64 =
            sqlx::query_scalar("SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?")
                .bind(table)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(exists, 1, "missing {table}");
    }
}

#[tokio::test]
async fn the_growing_queries_have_their_indexes() {
    let pool = test_pool().await;
    let indexes: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type='index' AND name LIKE 'idx_%'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    for index in [
        "idx_activities_course_live_due",
        "idx_files_live_name",
        "idx_grade_items_term_source",
        "idx_grade_components_term_position",
        "idx_sync_runs_started",
        "idx_courses_banner_crn",
        "idx_announcements_unread",
    ] {
        assert!(indexes.iter().any(|name| name == index), "missing {index}");
    }
}

#[tokio::test]
async fn the_saved_language_defaults_to_english_and_is_normalized() {
    let pool = test_pool().await;
    let repo = Repo::new(pool.clone());

    assert_eq!(repo.language().await.unwrap(), "en");

    sqlx::query(
        "INSERT INTO settings (key, value) VALUES ('language', ' es ') 
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(repo.language().await.unwrap(), "es");

    sqlx::query("UPDATE settings SET value = 'es<bad>' WHERE key = 'language'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(repo.language().await.unwrap(), "en");
}

#[tokio::test]
async fn schema_can_be_applied_twice() {
    let pool = test_pool().await;
    migrate(&pool).await.unwrap();
}

#[tokio::test]
async fn the_term_gpa_round_trips_and_overwrites() {
    let pool = test_pool().await;
    let repo = Repo::new(pool.clone());

    assert_eq!(repo.gpa_for("202620").await.unwrap(), None);

    repo.upsert_gpa(&GradeGpa {
        term: "202620".into(),
        selected_term: Some(5.8),
        cumulative: Some(5.6),
        source: "banner".into(),
        updated_at: Some("2026-11-28T10:00:00Z".into()),
    })
    .await
    .unwrap();
    assert_eq!(repo.gpa_for("202620").await.unwrap(), Some(5.8));

    repo.upsert_gpa(&GradeGpa {
        term: "202620".into(),
        selected_term: Some(6.0),
        cumulative: Some(5.9),
        source: "banner".into(),
        updated_at: Some("2026-11-29T10:00:00Z".into()),
    })
    .await
    .unwrap();

    assert_eq!(repo.gpa_for("202620").await.unwrap(), Some(6.0));
    assert_eq!(repo.gpa_for("202610").await.unwrap(), None);

    let cumulative: Option<f64> =
        sqlx::query_scalar("SELECT cumulative FROM grade_gpa WHERE term = '202620'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cumulative, Some(5.9), "the cumulative value is kept too");
}

#[tokio::test]
async fn courses_and_activities_round_trip() {
    let pool = test_pool().await;
    let repo = Repo::new(pool.clone());

    let course = Course {
        id: "moodle:821065".into(),
        group_id: Some("IGR-00167".into()),
        source: "moodle".into(),
        moodle_id: Some(821065),
        banner_crn: None,
        shortname: Some("30061.202620".into()),
        fullname: "Minería de Datos (IGR-00167-00G)".into(),
        section: Some("00G".into()),
        term: Some("202620".into()),
        teacher: Some("Santo Tomás".into()),
        moodle_url: Some("https://aulasvirtuales.santotomas.cl/course/view.php?id=821065".into()),
        banner_url: None,
        last_synced_at: Some("2026-11-17T10:00:00Z".into()),
    };

    repo.upsert_course(&course).await.unwrap();
    assert_eq!(repo.course_count().await.unwrap(), 1);

    let fetched: Course = sqlx::query_as("SELECT * FROM courses WHERE id = ?")
        .bind(&course.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(fetched.fullname, course.fullname);
    assert_eq!(fetched.moodle_id, Some(821065));

    sqlx::query(
        "INSERT INTO activities (id, course_id, cmid, name, modtype, due_at, submitted)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind("assign:22053263")
    .bind(&course.id)
    .bind(22053263_i64)
    .bind("Taller de Apriori")
    .bind("assign")
    .bind(1_800_000_000_i64)
    .bind(false)
    .execute(&pool)
    .await
    .unwrap();

    let activity: Activity = sqlx::query_as("SELECT * FROM activities WHERE id = ?")
        .bind("assign:22053263")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(activity.name, "Taller de Apriori");
    assert_eq!(activity.submitted, Some(false));
    assert_eq!(activity.description, "");
    assert!(activity.acknowledged_at.is_none());
}

/// Characterization: the real startup uses a file in `app_data_dir`,
/// not `:memory:`. It covers the path with `create_if_missing` and WAL.
#[tokio::test]
async fn file_database_persists_between_opens() {
    let dir = std::env::temp_dir().join(format!("rust-app-test-{}", uuid::Uuid::new_v4()));
    let db_path = dir.join("panel.db");

    {
        let pool = connect(&db_path).await.unwrap();
        migrate(&pool).await.unwrap();
        Repo::new(pool.clone())
            .upsert_course(&Course {
                id: "banner:12345".into(),
                group_id: None,
                source: "banner".into(),
                moodle_id: None,
                banner_crn: Some("12345".into()),
                shortname: None,
                fullname: "Curso Sin Aula Virtual".into(),
                section: Some("00G".into()),
                term: Some("202620".into()),
                teacher: None,
                moodle_url: None,
                banner_url: None,
                last_synced_at: None,
            })
            .await
            .unwrap();
        pool.close().await;
    }

    let pool = connect(&db_path).await.unwrap();
    migrate(&pool).await.unwrap();
    assert_eq!(Repo::new(pool.clone()).course_count().await.unwrap(), 1);
    pool.close().await;

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn search_index_answers_match() {
    let pool = test_pool().await;

    sqlx::query("INSERT INTO search_index (kind, entity_id, title, body) VALUES (?, ?, ?, ?)")
        .bind("activity")
        .bind("assign:22053263")
        .bind("Taller de Apriori")
        .bind("reglas de asociación sobre boletas")
        .execute(&pool)
        .await
        .unwrap();

    let found: i64 =
        sqlx::query_scalar("SELECT count(*) FROM search_index WHERE search_index MATCH ?")
            .bind("apriori")
            .fetch_one(&pool)
            .await
            .unwrap();

    assert_eq!(found, 1);
}

#[tokio::test]
async fn file_database_uses_wal_normal_synchronous_and_size_limit() {
    let dir = std::env::temp_dir().join(format!("rust-app-pragmas-{}", uuid::Uuid::new_v4()));
    let db_path = dir.join("panel.db");

    let pool = connect(&db_path).await.unwrap();
    migrate(&pool).await.unwrap();

    let journal: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&pool)
        .await
        .unwrap();
    let synchronous: i64 = sqlx::query_scalar("PRAGMA synchronous")
        .fetch_one(&pool)
        .await
        .unwrap();
    let limit: i64 = sqlx::query_scalar("PRAGMA journal_size_limit")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(journal, "wal");
    assert_eq!(synchronous, 1, "NORMAL");
    assert_eq!(limit, 8 * 1024 * 1024);

    pool.close().await;
    std::fs::remove_dir_all(&dir).ok();
}

fn component(id: &str, course: &str, grade: Option<f64>) -> GradeComponent {
    GradeComponent {
        id: format!("banner:202620:10335:{id}"),
        course_id: course.into(),
        term: "202620".into(),
        crn: "10335".into(),
        parent_id: None,
        code: "CPR".into(),
        title: format!("Component {id}"),
        weight: Some(30.0),
        score: None,
        max_score: None,
        grade,
        grade_text: grade.map(|value| value.to_string()),
        percentage: None,
        must_pass: None,
        stage: None,
        position: 0,
        updated_at: None,
    }
}

async fn component_ids(pool: &sqlx::SqlitePool) -> Vec<String> {
    sqlx::query_scalar("SELECT id FROM grade_components ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn replacing_components_drops_the_ones_banner_removed() {
    let pool = test_pool().await;
    let repo = Repo::new(pool.clone());

    repo.replace_grade_components(
        "c1",
        "202620",
        "10335",
        &[component("a", "c1", None), component("b", "c1", None)],
    )
    .await
    .unwrap();
    repo.replace_grade_components("c1", "202620", "10335", &[component("a", "c1", None)])
        .await
        .unwrap();

    assert_eq!(component_ids(&pool).await, ["banner:202620:10335:a"]);
}

#[tokio::test]
async fn replacing_one_course_leaves_the_others_alone() {
    let pool = test_pool().await;
    let repo = Repo::new(pool.clone());

    repo.replace_grade_components("c1", "202620", "10335", &[component("a", "c1", None)])
        .await
        .unwrap();
    let mut other = component("z", "c2", None);
    other.id = "banner:202620:20000:z".into();
    other.crn = "20000".into();
    repo.replace_grade_components("c2", "202620", "20000", &[other])
        .await
        .unwrap();

    assert_eq!(
        component_ids(&pool).await,
        ["banner:202620:10335:a", "banner:202620:20000:z"]
    );
}

#[tokio::test]
async fn a_zero_grade_round_trips() {
    let pool = test_pool().await;
    let repo = Repo::new(pool.clone());

    repo.replace_grade_components("c1", "202620", "10335", &[component("a", "c1", Some(0.0))])
        .await
        .unwrap();

    let grade: Option<f64> = sqlx::query_scalar("SELECT grade FROM grade_components")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(grade, Some(0.0));
}

#[tokio::test]
async fn a_letter_grade_is_kept_as_text() {
    let pool = test_pool().await;
    let repo = Repo::new(pool.clone());
    let mut attendance = component("a", "c1", None);
    attendance.code = "ATTRGRD".into();
    attendance.grade_text = Some("AP".into());

    repo.replace_grade_components("c1", "202620", "10335", &[attendance])
        .await
        .unwrap();

    let (code, text): (String, Option<String>) =
        sqlx::query_as("SELECT code, grade_text FROM grade_components")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(code, "ATTRGRD");
    assert_eq!(text.as_deref(), Some("AP"));
}
