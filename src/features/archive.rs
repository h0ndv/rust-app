use contracts::ArchiveEntryDto;
use dioxus::prelude::*;

use crate::components::{
    CARD_LIST, EmptyNote, ErrorNote, Loading, OpenRow, RowText, Screen, TabBar, TabItem,
};
use crate::course::course_name;
use crate::format::format_stamp;
use crate::i18n::{Language, resolve_language, t};
use crate::open::use_open_in_app;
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArchiveTab {
    #[default]
    All,
    Tasks,
    Resources,
}

const ARCHIVE_TABS: [(ArchiveTab, &str); 3] = [
    (ArchiveTab::All, "search.filter.all"),
    (ArchiveTab::Tasks, "search.filter.tasks"),
    (ArchiveTab::Resources, "search.filter.resources"),
];

impl ArchiveTab {
    fn holds(self, entry: &ArchiveEntryDto) -> bool {
        match self {
            ArchiveTab::All => true,
            ArchiveTab::Tasks => entry.kind == "task",
            ArchiveTab::Resources => entry.kind != "task",
        }
    }
}

#[component]
fn ArchiveRow(
    entry: ArchiveEntryDto,
    language: Language,
    on_open: EventHandler<String>,
) -> Element {
    let course = course_name(&entry.course);
    let meta = [t(kind_key(&entry.kind)), course.short.clone()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let archived =
        t("archive.archivedAt").replace("%{date}", &format_stamp(&entry.archived_at, language));

    rsx! {
        li {
            OpenRow { url: entry.url, class: "min-h-14", on_open,
                RowText { title: entry.name, meta, meta_title: course.tooltip() }
                span { class: "shrink-0 text-xs text-secondary-foreground", "{archived}" }
            }
        }
    }
}

#[component]
pub fn ArchiveView(
    entries: Vec<ArchiveEntryDto>,
    #[props(default)] tab: ArchiveTab,
    #[props(default)] on_tab: EventHandler<ArchiveTab>,
    #[props(default)] on_open: EventHandler<String>,
) -> Element {
    let language = active_language();

    if entries.is_empty() {
        return rsx! {
            EmptyNote { "{t(\"archive.empty\")}" }
        };
    }

    let tabs = ARCHIVE_TABS
        .into_iter()
        .map(|(value, key)| TabItem {
            value,
            label: t(key),
            count: Some(entries.iter().filter(|entry| value.holds(entry)).count()),
        })
        .collect::<Vec<_>>();
    let shown = entries
        .into_iter()
        .filter(|entry| tab.holds(entry))
        .collect::<Vec<_>>();

    rsx! {
        div { class: "flex flex-col gap-7",
            TabBar { items: tabs, active: tab, aria_label: t("search.filters"), on_change: on_tab }
            if shown.is_empty() {
                EmptyNote { "{t(\"archive.empty\")}" }
            } else {
                ul { class: CARD_LIST,
                    for entry in shown {
                        ArchiveRow { key: "{entry.kind}-{entry.id}", entry, language, on_open }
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
    let on_open = use_open_in_app();
    let mut tab = use_signal(ArchiveTab::default);
    let mut archive = use_resource(move || {
        let _ = data_version();
        let api = api.clone();
        async move { api.list_archive().await }
    });

    let body = match archive.cloned() {
        Some(Ok(entries)) => rsx! {
            ArchiveView { entries, tab: tab(), on_tab: move |next| tab.set(next), on_open }
        },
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
