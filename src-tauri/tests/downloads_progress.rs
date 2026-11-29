use std::io;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use futures::stream;
use rust_app_lib::http::chunked_copy;

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rust-app-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

type Reports = Arc<Mutex<Vec<(u64, Option<u64>)>>>;

fn collector() -> (Reports, impl Fn(u64, Option<u64>) + Send + Sync) {
    let reports: Reports = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&reports);
    let on_progress = move |received: u64, total: Option<u64>| {
        sink.lock().unwrap().push((received, total));
    };
    (reports, on_progress)
}

const CHUNK: usize = 64 * 1024;
const STEP: u64 = 256 * 1024;

#[tokio::test]
async fn copies_every_chunk_and_reports_each_step() {
    let dir = temp_dir("progress");
    let dest = dir.join("guia.pdf");
    let chunks: Vec<Result<Bytes, io::Error>> = (0..10)
        .map(|_| Ok(Bytes::from(vec![b'x'; CHUNK])))
        .collect();
    let (reports, on_progress) = collector();

    let written = chunked_copy(
        stream::iter(chunks),
        &dest,
        Some(10 * CHUNK as u64),
        None,
        &on_progress,
    )
    .await
    .unwrap();

    assert_eq!(written, 10 * CHUNK as u64);
    assert_eq!(std::fs::read(&dest).unwrap().len(), 10 * CHUNK);
    assert_eq!(
        *reports.lock().unwrap(),
        vec![
            (STEP, Some(10 * CHUNK as u64)),
            (2 * STEP, Some(10 * CHUNK as u64)),
            (10 * CHUNK as u64, Some(10 * CHUNK as u64)),
        ]
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn reports_a_final_step_even_without_a_known_total() {
    let dir = temp_dir("unknown");
    let dest = dir.join("guia.pdf");
    let chunks: Vec<Result<Bytes, io::Error>> =
        (0..9).map(|_| Ok(Bytes::from(vec![b'y'; CHUNK]))).collect();
    let (reports, on_progress) = collector();

    let written = chunked_copy(stream::iter(chunks), &dest, None, None, &on_progress)
        .await
        .unwrap();

    assert_eq!(written, 9 * CHUNK as u64);
    let reports = reports.lock().unwrap();
    assert!(reports.len() >= 2, "reports were {reports:?}");
    assert!(reports.iter().all(|(_, total)| total.is_none()));
    assert_eq!(reports.last().unwrap().0, 9 * CHUNK as u64);

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn a_broken_stream_leaves_nothing_behind() {
    let dir = temp_dir("broken");
    let dest = dir.join("guia.pdf");
    let chunks: Vec<Result<Bytes, io::Error>> = vec![
        Ok(Bytes::from(vec![b'z'; CHUNK])),
        Err(io::Error::new(io::ErrorKind::ConnectionReset, "gone")),
    ];
    let (_reports, on_progress) = collector();

    let result = chunked_copy(stream::iter(chunks), &dest, None, None, &on_progress).await;

    assert!(result.is_err());
    assert!(matches!(
        result.unwrap_err(),
        rust_app_lib::error::AppError::Network(_)
    ));
    assert!(!dest.exists(), "the final file must not exist");
    assert_eq!(
        std::fs::read_dir(&dir).unwrap().count(),
        0,
        "no partial file survives"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn the_copy_aborts_before_writing_past_the_limit() {
    let dir = temp_dir("limit");
    let dest = dir.join("video.mp4");
    let chunks: Vec<Result<Bytes, io::Error>> =
        (0..4).map(|_| Ok(Bytes::from(vec![b'v'; CHUNK]))).collect();
    let (_reports, on_progress) = collector();

    let result = chunked_copy(
        stream::iter(chunks),
        &dest,
        Some(4 * CHUNK as u64),
        Some(100 * 1024),
        &on_progress,
    )
    .await;

    assert!(result.is_err(), "the copy must stop at the limit");
    assert!(!dest.exists());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);

    std::fs::remove_dir_all(&dir).ok();
}
