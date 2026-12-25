use std::path::Path;

use rust_app_lib::commands::data::{fts_query, search_hits};
use rust_app_lib::db::repo::Repo;
use rust_app_lib::db::{connect, migrate};

async fn pool_with(rows: &[(&str, &str, &str, &str)]) -> sqlx::SqlitePool {
    let pool = connect(Path::new(":memory:")).await.unwrap();
    migrate(&pool).await.unwrap();

    for (kind, id, title, body) in rows {
        sqlx::query("INSERT INTO search_index (kind, entity_id, title, body) VALUES (?, ?, ?, ?)")
            .bind(kind)
            .bind(id)
            .bind(title)
            .bind(body)
            .execute(&pool)
            .await
            .unwrap();
    }

    pool
}

#[test]
fn every_word_is_matched_as_a_prefix() {
    assert_eq!(
        fts_query("  minería   de datos ").as_deref(),
        Some("\"minería\"* AND \"de\"* AND \"datos\"*")
    );
    assert_eq!(fts_query("apriori"), Some("\"apriori\"*".into()));
    assert_eq!(fts_query("   "), None);
    assert_eq!(fts_query("!!!"), None);
}

#[test]
fn fts_operators_never_reach_the_query() {
    assert_eq!(
        fts_query("OR NEAR( x").as_deref(),
        Some("\"OR\"* AND \"NEAR\"* AND \"x\"*")
    );
}

#[tokio::test]
async fn words_do_not_need_to_be_adjacent() {
    let pool = pool_with(&[(
        "activity",
        "a1",
        "Taller",
        "reglas de asociación sobre boletas",
    )])
    .await;

    let hits = search_hits(&pool, "asociacion boletas").await.unwrap();

    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, "a1");
}

#[tokio::test]
async fn a_title_match_ranks_before_a_body_match() {
    let pool = pool_with(&[
        ("activity", "body", "Lectura", "apriori en el capitulo tres"),
        ("activity", "title", "Apriori", "material complementario"),
    ])
    .await;

    let hits = search_hits(&pool, "apriori").await.unwrap();

    assert_eq!(
        hits.iter().map(|hit| hit.id.as_str()).collect::<Vec<_>>(),
        vec!["title", "body"]
    );
}

#[tokio::test]
async fn hits_carry_the_course_title() {
    let pool = pool_with(&[("activity", "a1", "Taller", "reglas")]).await;

    sqlx::query(
        "INSERT INTO courses (id, source, fullname) VALUES ('c1', 'moodle', 'Minería de Datos')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO activities (id, course_id, name, modtype) VALUES ('a1', 'c1', 'Taller', 'assign')")
        .execute(&pool)
        .await
        .unwrap();

    let hits = search_hits(&pool, "taller").await.unwrap();

    assert_eq!(hits[0].course.as_deref(), Some("Minería de Datos"));
}

#[tokio::test]
async fn a_file_and_its_moodle_page_are_one_hit() {
    let pool = pool_with(&[
        ("activity", "resource:1", "Guía", ""),
        ("file", "f1", "Guía", ""),
        ("activity", "resource:2", "Guía sin archivo", ""),
    ])
    .await;
    for statement in [
        "INSERT INTO courses (id, source, fullname) VALUES ('c1', 'moodle', 'Course')",
        "INSERT INTO activities (id, course_id, name, modtype)
         VALUES ('resource:1', 'c1', 'Guía', 'resource'),
                ('resource:2', 'c1', 'Guía sin archivo', 'resource')",
        "INSERT INTO files (id, course_id, name, url) VALUES ('f1', 'c1', 'Guía', 'https://example.test/f')",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }

    let mut ids = search_hits(&pool, "guia")
        .await
        .unwrap()
        .into_iter()
        .map(|hit| hit.id)
        .collect::<Vec<_>>();
    ids.sort();

    assert_eq!(ids, ["f1", "resource:2"]);
}

#[tokio::test]
async fn a_blank_query_finds_nothing() {
    let pool = pool_with(&[("activity", "a1", "Taller", "reglas")]).await;

    assert!(search_hits(&pool, "   ").await.unwrap().is_empty());
}

#[tokio::test]
async fn recent_searches_keep_five_and_move_repeats_to_the_top() {
    let pool = connect(Path::new(":memory:")).await.unwrap();
    migrate(&pool).await.unwrap();
    let repo = Repo::new(pool);

    for (index, query) in ["uno", "dos", "tres", "cuatro", "cinco", "seis"]
        .iter()
        .enumerate()
    {
        repo.remember_search(query, &format!("2026-11-28T10:0{index}:00Z"))
            .await
            .unwrap();
    }

    assert_eq!(
        repo.recent_searches().await.unwrap(),
        vec!["seis", "cinco", "cuatro", "tres", "dos"]
    );

    repo.remember_search("  tres  ", "2026-11-28T11:00:00Z")
        .await
        .unwrap();

    assert_eq!(
        repo.recent_searches().await.unwrap(),
        vec!["tres", "seis", "cinco", "cuatro", "dos"]
    );
}

#[tokio::test]
async fn a_blank_search_is_not_remembered() {
    let pool = connect(Path::new(":memory:")).await.unwrap();
    migrate(&pool).await.unwrap();
    let repo = Repo::new(pool);

    repo.remember_search("   ", "2026-11-28T10:00:00Z")
        .await
        .unwrap();

    assert!(repo.recent_searches().await.unwrap().is_empty());
}
