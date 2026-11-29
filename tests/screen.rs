#![cfg(not(target_arch = "wasm32"))]

mod common;

use dioxus::prelude::*;
use rust_app_ui::components::{EmptyNote, ErrorNote, Loading, Screen};
use rust_app_ui::error::ErrorKind;
use rust_app_ui::i18n::Language;

#[test]
fn screen_shows_loading_error_and_empty() {
    common::with_locale(Language::En, || {
        let loading = dioxus_ssr::render_element(rsx! { Loading {} });
        assert!(loading.contains("Loading"), "html was {loading}");

        let error = dioxus_ssr::render_element(rsx! { ErrorNote { kind: ErrorKind::Network } });
        assert!(error.to_lowercase().contains("network"), "html was {error}");

        let empty = dioxus_ssr::render_element(rsx! { EmptyNote { "nothing here" } });
        assert!(empty.contains("nothing here"), "html was {empty}");
    });
}

#[test]
fn loading_renders_skeletons_and_keeps_the_accessible_label() {
    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! { Loading {} })
    });

    assert!(
        html.contains("Loading"),
        "the label stays for readers: {html}"
    );
    assert_eq!(
        html.matches("animate-pulse").count(),
        3,
        "three skeleton rows: {html}"
    );
    assert!(html.contains("aria-busy"), "html was {html}");
}

#[component]
fn RetryError() -> Element {
    rsx! {
        ErrorNote { kind: ErrorKind::Network, on_retry: move |_| {} }
    }
}

#[test]
fn error_note_offers_retry_only_when_it_can_retry() {
    let with_retry = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! { RetryError {} })
    });
    let without_retry = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! { ErrorNote { kind: ErrorKind::Network } })
    });

    assert!(with_retry.contains("Retry"), "html was {with_retry}");
    assert!(
        with_retry.contains("role=\"alert\""),
        "html was {with_retry}"
    );
    assert!(!without_retry.contains("Retry"), "html was {without_retry}");
}

#[test]
fn screen_renders_title_subtitle_and_actions() {
    let html = dioxus_ssr::render_element(rsx! {
        Screen {
            title: "Tasks",
            subtitle: "Pending work",
            actions: rsx! { button { "Refresh" } },
            p { "content" }
        }
    });

    assert!(html.contains("Tasks"), "html was {html}");
    assert!(html.contains("Pending work"), "html was {html}");
    assert!(html.contains("Refresh"), "html was {html}");
    assert!(html.contains("content"), "html was {html}");
}
