#![cfg(not(target_arch = "wasm32"))]

mod common;

use std::rc::Rc;

use common::{FakeToasts, FakeTransport};
use contracts::ResourceDto;
use dioxus::prelude::*;
use rust_app_ui::api::Api;
use rust_app_ui::components::ToastKind;
use rust_app_ui::features::resources::{
    DownloadState, ResourcesView, download_file, filter_resources, open_downloaded_file,
};
use rust_app_ui::i18n::{Language, t};
use serde_json::{Value, json};

fn file(id: &str, course: Option<&str>) -> ResourceDto {
    ResourceDto {
        id: id.into(),
        course: course.map(str::to_string),
        title: id.into(),
        kind: "file".into(),
        size: Some(2048),
        url: format!("https://example.test/{id}"),
        ..Default::default()
    }
}

#[component]
fn ResourcesHarness(
    resources: Vec<ResourceDto>,
    #[props(default)] states: Vec<(String, DownloadState)>,
    #[props(default)] query: String,
) -> Element {
    rsx! {
        ResourcesView {
            resources,
            query,
            states,
            on_open: |_| {},
            on_open_file: |_| {},
            on_download: |_| {},
        }
    }
}

fn render(resources: Vec<ResourceDto>) -> String {
    dioxus_ssr::render_element(rsx! {
        ResourcesHarness { resources }
    })
}

fn render_state(resources: Vec<ResourceDto>, id: &str, state: DownloadState) -> String {
    let states = vec![(id.to_string(), state)];

    dioxus_ssr::render_element(rsx! {
        ResourcesHarness { resources, states }
    })
}

#[test]
fn groups_by_course_and_shows_download_state() {
    let mut saved = file("saved", Some("Curso A"));
    saved.downloaded = true;

    let html = common::with_locale(Language::En, || {
        render(vec![file("fresh", Some("Curso A")), saved])
    });

    assert!(html.contains("Curso A"), "html was {html}");
    assert!(html.contains("Downloaded"), "html was {html}");
    assert!(html.contains("Download"), "html was {html}");
}

#[test]
fn numbered_files_follow_their_number() {
    let html = common::with_locale(Language::En, || {
        render(vec![
            file("Clase 10", Some("Course")),
            file("Clase 2", Some("Course")),
        ])
    });

    let second = html.find(">Clase 2<").expect("the second class");
    let tenth = html.find(">Clase 10<").expect("the tenth class");
    assert!(second < tenth, "html was {html}");
}

#[test]
fn groups_keep_the_first_seen_order() {
    let html = common::with_locale(Language::En, || {
        render(vec![
            file("b1", Some("Course B")),
            file("a1", Some("Course A")),
            file("b2", Some("Course B")),
        ])
    });

    let positions = ["Course B", "b1", "b2", "Course A", "a1"].map(|needle| {
        html.find(needle)
            .unwrap_or_else(|| panic!("{needle} missing in {html}"))
    });
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "order was {positions:?} in {html}"
    );
    assert_eq!(html.matches("Course B").count(), 1, "html was {html}");
}

#[test]
fn a_missing_course_falls_back_to_the_no_course_group() {
    let html = common::with_locale(Language::En, || {
        render(vec![file("loose", None), file("filed", Some("Course A"))])
    });

    assert!(html.contains("No course"), "html was {html}");
    assert!(html.contains("Course A"), "html was {html}");
}

#[test]
fn rows_show_the_title_new_badge_kind_and_size() {
    let mut fresh = file("slides", Some("Course A"));
    fresh.is_new = true;
    let mut strange = file("misc", Some("Course A"));
    strange.kind = "mystery".into();
    strange.size = None;

    let html = common::with_locale(Language::En, || render(vec![fresh, strange]));

    assert!(html.contains("slides"), "html was {html}");
    assert_eq!(html.matches(">New<").count(), 1, "html was {html}");
    assert!(html.contains(">File<"), "html was {html}");
    assert!(html.contains(">2 KB<"), "html was {html}");
    assert!(html.contains(">Other<"), "html was {html}");
}

#[test]
fn only_pending_files_offer_a_download_button() {
    let mut saved = file("saved", Some("Course A"));
    saved.downloaded = true;
    let pending = file("pending", Some("Course A"));

    let html = common::with_locale(Language::En, || render(vec![saved, pending]));

    assert_eq!(html.matches(">Downloaded<").count(), 1, "html was {html}");
    assert_eq!(html.matches(">Download<").count(), 1, "html was {html}");
}

#[test]
fn every_title_opens_the_file_in_moodle() {
    let html = common::with_locale(Language::En, || {
        render(vec![
            file("a", Some("Course A")),
            file("b", Some("Course A")),
        ])
    });

    assert_eq!(
        html.matches("title=\"Open in Moodle\"").count(),
        2,
        "html was {html}"
    );
    assert!(html.contains("2 files"), "html was {html}");
}

#[test]
fn a_downloading_row_shows_the_percentage_and_a_bar() {
    let html = common::with_locale(Language::En, || {
        render_state(
            vec![
                file("busy", Some("Course A")),
                file("idle", Some("Course A")),
            ],
            "busy",
            DownloadState::Downloading {
                received: 512,
                total: Some(2048),
            },
        )
    });

    assert!(html.contains("25%"), "html was {html}");
    assert!(html.contains("progressbar"), "html was {html}");
    assert!(html.contains("width: 25%"), "html was {html}");
    assert_eq!(html.matches(">Download<").count(), 1, "html was {html}");
}

#[test]
fn an_unknown_total_keeps_the_download_indeterminate() {
    let html = common::with_locale(Language::En, || {
        render_state(
            vec![file("busy", Some("Course A"))],
            "busy",
            DownloadState::Downloading {
                received: 10,
                total: None,
            },
        )
    });

    assert!(html.contains("Downloading…"), "html was {html}");
    assert!(!html.contains("1%"), "html was {html}");
    assert!(html.contains("progressbar"), "html was {html}");
}

#[test]
fn a_queued_row_waits_without_offering_another_download() {
    let html = common::with_locale(Language::En, || {
        render_state(
            vec![file("queued", Some("Course A"))],
            "queued",
            DownloadState::Queued,
        )
    });

    assert!(html.contains("Queued"), "html was {html}");
    assert_eq!(html.matches(">Download<").count(), 0, "html was {html}");
}

#[test]
fn a_failed_download_offers_retry() {
    let html = common::with_locale(Language::En, || {
        render_state(
            vec![file("broken", Some("Course A"))],
            "broken",
            DownloadState::Failed,
        )
    });

    assert!(html.contains(">Retry<"), "html was {html}");
    assert_eq!(html.matches(">Download<").count(), 0, "html was {html}");
}

#[test]
fn a_downloaded_row_offers_opening_the_local_file() {
    let mut saved = file("saved", Some("Course A"));
    saved.downloaded = true;

    let html = common::with_locale(Language::En, || render(vec![saved]));

    assert!(html.contains(">Open file<"), "html was {html}");
    assert!(html.contains(">Downloaded<"), "html was {html}");
}

#[test]
fn an_empty_list_shows_the_empty_note() {
    let html = common::with_locale(Language::En, || render(Vec::new()));

    assert!(html.contains("No resources synced yet."), "html was {html}");
}

#[test]
fn the_copy_follows_the_locale() {
    let mut saved = file("saved", None);
    saved.is_new = true;
    saved.kind = "archivo".into();
    saved.downloaded = true;
    let pending = file("pending", Some("Ramo A"));

    let html = common::with_locale(Language::Es, || render(vec![saved, pending]));

    assert!(html.contains("Sin ramo"), "html was {html}");
    assert!(html.contains("Nuevo"), "html was {html}");
    assert!(html.contains("Archivo"), "html was {html}");
    assert!(html.contains("Descargado"), "html was {html}");
    assert!(html.contains("Descargar"), "html was {html}");
    assert!(html.contains("Abrir"), "html was {html}");
}

#[tokio::test]
async fn a_successful_download_sends_the_file_id() {
    let fake = FakeTransport::ok(Value::Null);
    let api = Api::new(Rc::new(fake.clone()));
    let toasts = FakeToasts::default();

    let completed = download_file(&api, &toasts, "file-7").await;

    assert!(completed);
    assert_eq!(fake.last_command(), "download_file");
    assert_eq!(fake.last_args(), json!({ "fileId": "file-7" }));
    assert!(toasts.items().is_empty());
}

#[tokio::test]
async fn a_failed_download_shows_a_localized_toast() {
    let fake = FakeTransport::err(json!({
        "kind": "network", "message": "offline"
    }));
    let api = Api::new(Rc::new(fake));
    let toasts = FakeToasts::default();

    let completed = download_file(&api, &toasts, "file-7").await;

    assert!(!completed);
    let items = toasts.items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, t("errors.network"));
    assert_eq!(items[0].kind, ToastKind::Error);
}

#[tokio::test]
async fn opening_a_downloaded_file_sends_the_file_id() {
    let fake = FakeTransport::ok(Value::Null);
    let api = Api::new(Rc::new(fake.clone()));
    let toasts = FakeToasts::default();

    open_downloaded_file(&api, &toasts, "file-7").await;

    assert_eq!(fake.last_command(), "open_downloaded");
    assert_eq!(fake.last_args(), json!({ "fileId": "file-7" }));
    assert!(toasts.items().is_empty());
}

#[tokio::test]
async fn a_file_removed_by_hand_shows_a_localized_toast() {
    let fake = FakeTransport::err(json!({
        "kind": "not_found", "message": "gone"
    }));
    let api = Api::new(Rc::new(fake));
    let toasts = FakeToasts::default();

    open_downloaded_file(&api, &toasts, "file-7").await;

    let items = toasts.items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, t("errors.not_found"));
    assert_eq!(items[0].kind, ToastKind::Error);
}

#[test]
fn the_search_ignores_case_accents_and_word_order() {
    let mining = "Semestre Pregrado 2026 - 2 Minería de Datos (IGR-00167-00G)";
    let files = vec![
        file("Presentación Árboles.pdf", Some(mining)),
        // The same accent as a Mac writes it: a letter plus a mark.
        file("Evaluacio\u{301}n 1.docx", Some(mining)),
        file("Guía.pdf", Some("Pentesting")),
    ];
    let found = |query: &str| -> Vec<String> {
        filter_resources(files.clone(), query)
            .into_iter()
            .map(|file| file.title)
            .collect()
    };

    assert_eq!(found("ARBOLES presentacion"), ["Presentación Árboles.pdf"]);
    assert_eq!(found("evaluación"), ["Evaluacio\u{301}n 1.docx"]);
    assert_eq!(found("mineria").len(), 2);
    assert_eq!(found("pentesting guia"), ["Guía.pdf"]);
    assert_eq!(found("  ").len(), 3);
    assert!(found("semestre").is_empty());
}

#[test]
fn a_search_without_matches_repeats_the_query() {
    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! {
            ResourcesHarness { resources: vec![file("a", Some("Course A"))], query: " zzz " }
        })
    });

    assert!(html.contains("“zzz”"), "html was {html}");
    assert!(!html.contains("Course A"), "html was {html}");
}

#[test]
fn sections_of_a_course_stay_apart_under_the_short_name() {
    let html = common::with_locale(Language::En, || {
        render(vec![
            file(
                "a",
                Some("Semestre Pregrado 2026 - 2 Pentesting (COM-00110-XOZ)"),
            ),
            file(
                "b",
                Some("Semestre Pregrado 2026 - 2 Pentesting (COM-00110-XWC)"),
            ),
        ])
    });

    assert_eq!(html.matches("<h3").count(), 2, "html was {html}");
    assert!(html.contains(">Pentesting · XOZ<"), "html was {html}");
    assert!(html.contains(">Pentesting · XWC<"), "html was {html}");
    assert!(!html.contains("Semestre"), "html was {html}");
}
