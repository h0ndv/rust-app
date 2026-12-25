#![cfg(not(target_arch = "wasm32"))]

mod common;

use std::rc::Rc;

use contracts::ArchiveEntryDto;
use dioxus::core::NoOpMutations;
use dioxus::prelude::*;
use rust_app_ui::api::Api;
use rust_app_ui::components::ToastStore;
use rust_app_ui::features::archive::{ArchiveScreen, ArchiveTab, ArchiveView};
use rust_app_ui::i18n::Language;
use rust_app_ui::state::{AppContext, SyncView};
use rust_app_ui::transport::Transport;
use serde_json::json;

fn entry(id: &str, kind: &str, name: &str, archived_at: &str) -> ArchiveEntryDto {
    ArchiveEntryDto {
        id: id.into(),
        kind: kind.into(),
        name: name.into(),
        course: "Mineria de Datos".into(),
        archived_at: archived_at.into(),
        url: Some("https://example.test/item".into()),
    }
}

#[component]
fn ViewHarness(entries: Vec<ArchiveEntryDto>, #[props(default)] tab: ArchiveTab) -> Element {
    rsx! {
        ArchiveView { entries, tab, on_tab: |_| {}, on_open: |_| {} }
    }
}

#[test]
fn the_archive_lists_tasks_and_resources_with_their_date() {
    let entries = vec![
        entry("f1", "resource", "Guia.pdf", "2026-11-25T10:00:00Z"),
        entry("a1", "task", "Taller 1", "2026-11-20T10:00:00Z"),
    ];

    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! {
            ViewHarness { entries }
        })
    });

    assert!(html.contains("Guia.pdf"), "html was {html}");
    assert!(html.contains("Taller 1"), "html was {html}");
    assert!(html.contains("Mineria de Datos"), "html was {html}");
    assert!(html.contains("Resource"), "html was {html}");
    assert!(html.contains("Activity"), "html was {html}");
    assert!(html.contains("Nov 25"), "html was {html}");
    assert_eq!(
        html.matches("title=\"Open in Moodle\"").count(),
        2,
        "each row opens its original: {html}"
    );
}

#[test]
fn a_tab_keeps_only_its_kind() {
    let entries = vec![
        entry("f1", "resource", "Guia.pdf", "2026-11-25T10:00:00Z"),
        entry("a1", "task", "Taller 1", "2026-11-20T10:00:00Z"),
    ];

    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! {
            ViewHarness { entries, tab: ArchiveTab::Tasks }
        })
    });

    assert!(html.contains("Taller 1"), "html was {html}");
    assert!(!html.contains("Guia.pdf"), "html was {html}");
}

#[test]
fn an_empty_archive_shows_the_empty_state() {
    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! {
            ViewHarness { entries: Vec::new() }
        })
    });

    assert!(html.contains("Nothing archived yet."), "html was {html}");
}

#[derive(Props, Clone)]
struct ScreenProps {
    transport: common::FakeTransport,
}

impl PartialEq for ScreenProps {
    fn eq(&self, other: &Self) -> bool {
        self.transport == other.transport
    }
}

fn screen(props: ScreenProps) -> Element {
    let transport: Rc<dyn Transport> = Rc::new(props.transport.clone());
    let api = use_hook(|| Api::new(transport));
    let toasts = use_hook(ToastStore::new);
    let sync = use_signal(SyncView::default);
    let session = use_signal(|| None::<contracts::SessionState>);
    let data_version = use_signal(|| 0u64);
    let language = use_signal(|| Language::En);
    let theme = use_signal(Default::default);
    use_context_provider(|| AppContext {
        api,
        sync,
        session,
        data_version,
        toasts,
        language,
        theme,
    });

    rsx! {
        ArchiveScreen {}
    }
}

#[test]
fn the_screen_fetches_the_archive() {
    let fake = common::FakeTransport::ok(json!([{
        "id": "a1",
        "kind": "task",
        "name": "Taller 1",
        "course": "Mineria de Datos",
        "archived_at": "2026-11-20T10:00:00Z",
        "url": null
    }]));

    let html = common::with_locale(Language::En, || {
        let mut vdom = VirtualDom::new_with_props(
            screen,
            ScreenProps {
                transport: fake.clone(),
            },
        );
        vdom.rebuild(&mut NoOpMutations);
        vdom.render_immediate(&mut NoOpMutations);
        vdom.render_immediate(&mut NoOpMutations);
        dioxus_ssr::render(&vdom)
    });

    assert_eq!(fake.last_command(), "list_archive");
    assert!(html.contains("Taller 1"), "html was {html}");
}
