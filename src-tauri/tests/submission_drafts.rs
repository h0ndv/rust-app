use std::path::Path;

use contracts::SubmissionDraftDto;
use rust_app_lib::db::{connect, drafts, migrate};

async fn test_pool() -> sqlx::SqlitePool {
    let pool = connect(Path::new(":memory:")).await.unwrap();
    migrate(&pool).await.unwrap();

    sqlx::query(
        "INSERT INTO courses (id, source, fullname) VALUES ('moodle:1', 'moodle', 'Course')",
    )
    .execute(&pool)
    .await
    .unwrap();
    for id in ["assign:1", "assign:2", "assign:3"] {
        sqlx::query("INSERT INTO activities (id, course_id, name, modtype) VALUES (?, 'moodle:1', 'Task', 'assign')")
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
    }
    pool
}

fn draft(text: &str, comment: &str, statement: bool) -> SubmissionDraftDto {
    SubmissionDraftDto {
        online_text: text.into(),
        base_text: None,
        comment: comment.into(),
        statement_accepted: statement,
    }
}

#[tokio::test]
async fn a_draft_round_trips_per_activity() {
    let pool = test_pool().await;

    drafts::save(&pool, "assign:1", &draft("texto", "comentario", true))
        .await
        .unwrap();

    assert_eq!(
        drafts::load(&pool, "assign:1").await.unwrap(),
        Some(draft("texto", "comentario", true))
    );
    assert_eq!(drafts::load(&pool, "assign:2").await.unwrap(), None);
}

#[tokio::test]
async fn saving_the_same_activity_keeps_one_row() {
    let pool = test_pool().await;

    drafts::save(&pool, "assign:1", &draft("uno", "", false))
        .await
        .unwrap();
    drafts::save(&pool, "assign:1", &draft("dos", "c", false))
        .await
        .unwrap();

    assert_eq!(
        drafts::load(&pool, "assign:1").await.unwrap(),
        Some(draft("dos", "c", false))
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM submission_drafts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn an_empty_draft_is_deleted() {
    let pool = test_pool().await;
    drafts::save(&pool, "assign:1", &draft("texto", "", false))
        .await
        .unwrap();

    drafts::save(&pool, "assign:1", &draft("", "", false))
        .await
        .unwrap();

    assert_eq!(drafts::load(&pool, "assign:1").await.unwrap(), None);
}

#[tokio::test]
async fn clearing_removes_only_that_activity() {
    let pool = test_pool().await;
    drafts::save(&pool, "assign:1", &draft("uno", "", false))
        .await
        .unwrap();
    drafts::save(&pool, "assign:2", &draft("dos", "", false))
        .await
        .unwrap();

    drafts::clear(&pool, "assign:1").await.unwrap();

    assert_eq!(drafts::load(&pool, "assign:1").await.unwrap(), None);
    assert!(drafts::load(&pool, "assign:2").await.unwrap().is_some());
}

#[tokio::test]
async fn a_draft_older_than_seven_days_is_pruned_on_the_next_save() {
    let pool = test_pool().await;
    sqlx::query(
        "INSERT INTO submission_drafts
            (activity_id, online_text, comment, statement_accepted, updated_at)
         VALUES ('assign:1', 'viejo', '', 0, datetime('now', '-8 days'))",
    )
    .execute(&pool)
    .await
    .unwrap();

    drafts::save(&pool, "assign:2", &draft("nuevo", "", false))
        .await
        .unwrap();

    assert_eq!(drafts::load(&pool, "assign:1").await.unwrap(), None);
    assert!(drafts::load(&pool, "assign:2").await.unwrap().is_some());
}

#[tokio::test]
async fn a_draft_older_than_seven_days_is_not_loaded() {
    let pool = test_pool().await;
    for (id, age) in [("assign:1", "-8 days"), ("assign:2", "-6 days")] {
        sqlx::query(
            "INSERT INTO submission_drafts
                (activity_id, online_text, comment, statement_accepted, updated_at)
             VALUES (?, 'viejo', '', 0, datetime('now', ?))",
        )
        .bind(id)
        .bind(age)
        .execute(&pool)
        .await
        .unwrap();
    }

    assert_eq!(drafts::load(&pool, "assign:1").await.unwrap(), None);
    assert!(drafts::load(&pool, "assign:2").await.unwrap().is_some());
}

#[tokio::test]
async fn a_landed_submission_keeps_only_the_unposted_comment() {
    let pool = test_pool().await;
    drafts::save(&pool, "assign:1", &draft("texto", "comentario", true))
        .await
        .unwrap();
    drafts::save(&pool, "assign:2", &draft("texto", "  ", true))
        .await
        .unwrap();

    drafts::keep_comment(&pool, "assign:1").await.unwrap();
    drafts::keep_comment(&pool, "assign:2").await.unwrap();

    assert_eq!(
        drafts::load(&pool, "assign:1").await.unwrap(),
        Some(draft("", "comentario", false))
    );
    assert_eq!(drafts::load(&pool, "assign:2").await.unwrap(), None);
}

#[tokio::test]
async fn posting_a_comment_clears_only_the_same_draft_comment() {
    let pool = test_pool().await;
    drafts::save(&pool, "assign:1", &draft("", "comentario ", false))
        .await
        .unwrap();
    drafts::save(&pool, "assign:2", &draft("texto", "comentario", false))
        .await
        .unwrap();

    drafts::comment_posted(&pool, "assign:1", "otro")
        .await
        .unwrap();
    assert!(drafts::load(&pool, "assign:1").await.unwrap().is_some());

    drafts::comment_posted(&pool, "assign:1", "comentario")
        .await
        .unwrap();
    drafts::comment_posted(&pool, "assign:2", "comentario")
        .await
        .unwrap();
    assert_eq!(drafts::load(&pool, "assign:1").await.unwrap(), None);
    assert_eq!(
        drafts::load(&pool, "assign:2").await.unwrap(),
        Some(draft("texto", "", false))
    );
}

#[tokio::test]
async fn a_cleared_text_is_stored_with_the_text_it_replaced() {
    let pool = test_pool().await;
    let cleared = SubmissionDraftDto {
        base_text: Some("previo".into()),
        ..draft("", "", false)
    };
    drafts::save(&pool, "assign:1", &cleared).await.unwrap();
    assert_eq!(
        drafts::load(&pool, "assign:1").await.unwrap(),
        Some(cleared)
    );

    let untouched = SubmissionDraftDto {
        base_text: Some("previo".into()),
        ..draft("previo", "", false)
    };
    drafts::save(&pool, "assign:1", &untouched).await.unwrap();
    assert_eq!(drafts::load(&pool, "assign:1").await.unwrap(), None);
}
