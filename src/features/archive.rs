use contracts::ArchiveEntryDto;
use dioxus::prelude::*;

use crate::components::{EmptyNote, ErrorNote, Loading, Screen};
use crate::course::course_name;
use crate::format::format_stamp;
use crate::i18n::{Language, resolve_language, t};
use crate::state::use_app;

fn active_language() -> Language {
    resolve_language(&rust_i18n::locale())
}

fn kind_key(kind: &str) -> &'static str {
    match kind {
        "task" => "archive.kinds.task",
        _ => "archive.kinds.resource",
    }
}

#[component]
pub fn ArchiveView(entries: Vec<ArchiveEntryDto>) -> Element {
    let language = active_language();

    if entries.is_empty() {
        return rsx! {
            EmptyNote { "{t(\"archive.empty\")}" }
        };
    }

    rsx! {
        div { class: "overflow-x-auto rounded-lg border border-border",
            table { class: "w-full text-sm",
                thead {
                    tr { class: "text-left text-xs text-muted-foreground",
                        th { scope: "col", class: "px-3 py-2 font-medium", "{t(\"archive.name\")}" }
                        th { scope: "col", class: "px-3 py-2 font-medium", "{t(\"archive.course\")}" }
                        th { scope: "col", class: "px-3 py-2 font-medium", "{t(\"archive.kind\")}" }
                        th { scope: "col", class: "px-3 py-2 font-medium", "{t(\"archive.archivedAt\")}" }
                    }
                }
                tbody {
                    for entry in entries {
                        tr { key: "{entry.id}", class: "border-t border-border",
                            th { scope: "row", class: "px-3 py-2 text-left font-normal", "{entry.name}" }
                            td {
                                class: "px-3 py-2 text-muted-foreground",
                                title: course_name(&entry.course).tooltip(),
                                "{course_name(&entry.course).short}"
                            }
                            td { class: "px-3 py-2 text-muted-foreground", "{t(kind_key(&entry.kind))}" }
                            td { class: "px-3 py-2 text-muted-foreground",
                                "{format_stamp(&entry.archived_at, language)}"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn ArchiveScreen() -> Element {
    let app = use_app();
    let api = app.api.clone();
    let data_version = app.data_version;
    let mut archive = use_resource(move || {
        let _ = data_version();
        let api = api.clone();
        async move { api.list_archive().await }
    });

    let body = match archive.cloned() {
        Some(Ok(entries)) => rsx! { ArchiveView { entries } },
        Some(Err(error)) => rsx! {
            ErrorNote { kind: error.kind, on_retry: move |_| archive.restart() }
        },
        None => rsx! { Loading {} },
    };

    rsx! {
        Screen { title: t("archive.title"), subtitle: t("archive.subtitle"),
            {body}
        }
    }
}
