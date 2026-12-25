use std::rc::Rc;

use contracts::{ResourceDto, ResourceFilter};
use dioxus::prelude::*;

use crate::api::Api;
use crate::components::primitives::{Button, ButtonSize, ButtonVariant, TextInput};
use crate::components::{
    Badge, CARD_LIST, EmptyNote, ErrorNote, Loading, Screen, Section, SourceLink, Toast, ToastKind,
    ToastSink,
};
use crate::course::course_name;
use crate::domain::{ITEM_KIND_KEY, ItemKind, item_kind};
use crate::events::{
    on_download_error, on_download_finished, on_download_progress, on_download_started,
};
use crate::features::search::no_results;
use crate::format::format_size;
use crate::i18n::{Language, resolve_language, t, tn};
use crate::icons;
use crate::open::use_open_in_app;
use crate::state::{spawn_future, use_app};
use crate::text::{fold, natural_cmp};

fn active_language() -> Language {
    resolve_language(&rust_i18n::locale())
}

fn kind_key(kind: &str) -> &'static str {
    let kind = item_kind(Some(kind)).unwrap_or(ItemKind::Other);
    ITEM_KIND_KEY[kind as usize]
}

/// Keeps the files whose title or course has every word of the query.
pub fn filter_resources(resources: Vec<ResourceDto>, query: &str) -> Vec<ResourceDto> {
    let query = fold(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return resources;
    }

    resources
        .into_iter()
        .filter(|resource| {
            let course = resource.course.as_deref().unwrap_or_default();
            let text = fold(&format!("{} {}", resource.title, course_name(course).full));
            words.iter().all(|word| text.contains(word))
        })
        .collect()
}

/// Where a file is in the download queue. `Done` is not here: a finished file
/// is read from `ResourceDto::downloaded` after the list refreshes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum DownloadState {
    #[default]
    Idle,
    Queued,
    Downloading {
        received: u64,
        total: Option<u64>,
    },
    Failed,
}

impl DownloadState {
    /// Whole percentage, only when the server announced a length.
    pub fn percent(self) -> Option<u8> {
        match self {
            DownloadState::Downloading {
                received,
                total: Some(total),
            } if total > 0 => Some((received.min(total) * 100 / total) as u8),
            _ => None,
        }
    }

    pub fn is_pending(self) -> bool {
        matches!(
            self,
            DownloadState::Queued | DownloadState::Downloading { .. }
        )
    }
}

pub fn state_of(states: &[(String, DownloadState)], id: &str) -> DownloadState {
    states
        .iter()
        .find(|(key, _)| key == id)
        .map(|(_, state)| *state)
        .unwrap_or_default()
}

fn set_state(states: &mut Signal<Vec<(String, DownloadState)>>, id: &str, state: DownloadState) {
    let mut next = states();

    if state == DownloadState::Idle {
        next.retain(|(key, _)| key != id);
    } else {
        match next.iter_mut().find(|(key, _)| key == id) {
            Some(slot) => slot.1 = state,
            None => next.push((id.to_string(), state)),
        }
    }

    states.set(next);
}

#[component]
pub fn ResourceRow(
    resource: ResourceDto,
    language: Language,
    #[props(default)] state: DownloadState,
    #[props(default)] focused: bool,
    on_open: EventHandler<String>,
    on_open_file: EventHandler<String>,
    on_download: EventHandler<String>,
) -> Element {
    let ResourceDto {
        id,
        title,
        kind,
        size,
        url,
        is_new,
        downloaded,
        ..
    } = resource;
    let kind = kind_key(&kind);
    let size = format_size(size, language);
    let percent = state.percent();
    let anchor = format!("focus-{id}");

    rsx! {
        li {
            id: anchor,
            aria_current: focused.then_some("true"),
            class: if focused {
                "-mx-6 flex min-h-14 items-center gap-3.5 bg-link/10 px-6 py-2"
            } else {
                "flex min-h-14 items-center gap-3.5 py-2"
            },
            span { class: "flex size-10 shrink-0 items-center justify-center rounded-xl bg-secondary text-secondary-foreground",
                {icons::file("")}
            }
            div { class: "flex min-w-0 flex-1 flex-col items-start",
                SourceLink { url, title, on_open }
                span { class: "flex gap-1.5 text-xs text-muted-foreground",
                    span { "{t(kind)}" }
                    if !size.is_empty() {
                        span { aria_hidden: "true", "·" }
                        span { "{size}" }
                    }
                    if downloaded {
                        span { aria_hidden: "true", "·" }
                        span { class: "text-success-foreground", "{t(\"resources.downloaded\")}" }
                    }
                }
            }
            if is_new {
                Badge { "{t(\"common.new\")}" }
            }
            if downloaded {
                Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Quiet,
                    onclick: move |_| on_open_file.call(id.clone()),
                    "{t(\"resources.openFile\")}"
                }
            } else {
                match state {
                    DownloadState::Idle => rsx! {
                        Button {
                            size: ButtonSize::Sm,
                            variant: ButtonVariant::Quiet,
                            onclick: move |_| on_download.call(id.clone()),
                            "{t(\"resources.download\")}"
                        }
                    },
                    DownloadState::Queued => rsx! {
                        span { class: "text-xs text-muted-foreground", "{t(\"resources.queued\")}" }
                    },
                    DownloadState::Failed => rsx! {
                        Button {
                            size: ButtonSize::Sm,
                            variant: ButtonVariant::Quiet,
                            onclick: move |_| on_download.call(id.clone()),
                            "{t(\"common.retry\")}"
                        }
                    },
                    DownloadState::Downloading { .. } => rsx! {
                        div {
                            class: "h-1 w-24 overflow-hidden rounded-full bg-muted",
                            role: "progressbar",
                            aria_valuemin: "0",
                            aria_valuemax: "100",
                            aria_valuenow: percent.map(|value| value.to_string()),
                            div {
                                class: if percent.is_some() {
                                    "h-full bg-primary"
                                } else {
                                    "h-full w-1/3 animate-pulse bg-primary"
                                },
                                style: percent
                                    .map(|percent| format!("width: {percent}%"))
                                    .unwrap_or_default(),
                            }
                        }
                        span { class: "text-xs text-muted-foreground",
                            if let Some(percent) = percent {
                                "{percent}%"
                            } else {
                                "{t(\"resources.downloading\")}"
                            }
                        }
                    },
                }
            }
        }
    }
}

#[component]
pub fn ResourcesView(
    resources: Vec<ResourceDto>,
    #[props(default)] query: String,
    #[props(default)] states: Vec<(String, DownloadState)>,
    on_open: EventHandler<String>,
    on_open_file: EventHandler<String>,
    on_download: EventHandler<String>,
) -> Element {
    let language = active_language();

    if resources.is_empty() {
        return rsx! {
            EmptyNote { "{t(\"resources.empty\")}" }
        };
    }

    let resources = filter_resources(resources, &query);
    if resources.is_empty() {
        return rsx! {
            EmptyNote { "{no_results(query.trim())}" }
        };
    }

    let no_course = t("resources.noCourse");
    let mut groups: Vec<(String, Vec<ResourceDto>)> = Vec::new();
    for resource in resources {
        let course = resource.course.clone().unwrap_or_else(|| no_course.clone());
        match groups.iter_mut().find(|(name, _)| *name == course) {
            Some((_, items)) => items.push(resource),
            None => groups.push((course, vec![resource])),
        }
    }

    let groups = groups.into_iter().map(|(course, mut items)| {
        items.sort_by(|a, b| natural_cmp(&a.title, &b.title));
        (course_name(&course), course, items)
    });

    rsx! {
        div { class: "flex flex-col gap-7",
            for (name, course, items) in groups {
                Section {
                    key: "{course}",
                    title: match name.section.as_deref() {
                        Some(section) => format!("{} · {section}", name.short),
                        None => name.short.clone(),
                    },
                    tooltip: name.tooltip(),
                    note: tn("resources.count", items.len() as i64),
                    ul { class: CARD_LIST,
                        for resource in items {
                            ResourceRow {
                                key: "{resource.id}",
                                state: state_of(&states, &resource.id),
                                resource,
                                language,
                                on_open,
                                on_open_file,
                                on_download,
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Queues a download and turns a rejection into the localized toast. Returns
/// whether the enqueue was accepted; the worker reports completion through
/// `download://finished` and `download://error`.
pub async fn download_file(api: &Api, toasts: &dyn ToastSink, file_id: &str) -> bool {
    match api.download_file(file_id).await {
        Ok(()) => true,
        Err(error) => {
            toasts.push(Toast::new(ToastKind::Error, t(error.key())));
            false
        }
    }
}

/// Opens the local copy with the default application. A file deleted by hand
/// comes back as `not_found` and the backend drops the record.
pub async fn open_downloaded_file(api: &Api, toasts: &dyn ToastSink, file_id: &str) -> bool {
    match api.open_downloaded(file_id).await {
        Ok(()) => true,
        Err(error) => {
            toasts.push(Toast::new(ToastKind::Error, t(error.key())));
            false
        }
    }
}

/// What a list of files needs to open and download them.
#[derive(Clone, Copy, PartialEq)]
pub struct FileActions {
    pub states: Signal<Vec<(String, DownloadState)>>,
    pub on_open: EventHandler<String>,
    pub on_open_file: EventHandler<String>,
    pub on_download: EventHandler<String>,
}

/// Follows the download queue while the screen is open.
pub fn use_file_actions() -> FileActions {
    let app = use_app();
    let mut states = use_signal(Vec::<(String, DownloadState)>::new);

    let toasts = app.toasts.clone();
    use_hook(move || {
        let started = on_download_started(move |file_id: String| {
            set_state(
                &mut states,
                &file_id,
                DownloadState::Downloading {
                    received: 0,
                    total: None,
                },
            );
        });

        let progress = on_download_progress(move |progress: contracts::DownloadProgress| {
            set_state(
                &mut states,
                &progress.file_id,
                DownloadState::Downloading {
                    received: progress.received,
                    total: progress.total,
                },
            );
        });

        let mut finished_version = app.data_version;
        let finished = on_download_finished(move |file_id: String| {
            let mut tracked = states;
            set_state(&mut tracked, &file_id, DownloadState::Idle);
            let next = (*finished_version.peek()).wrapping_add(1);
            finished_version.set(next);
        });

        let mut failed_states = states;
        let error_toasts = toasts;
        let failed = on_download_error(move |file_id: String| {
            set_state(&mut failed_states, &file_id, DownloadState::Failed);
            error_toasts.push(Toast::new(ToastKind::Error, t("resources.downloadFailed")));
        });

        Rc::new((started, progress, finished, failed))
    });

    let file_context = app.clone();
    let on_open_file = use_callback(move |id: String| {
        let context = file_context.clone();
        spawn_future(async move {
            if !open_downloaded_file(&context.api, &context.toasts, &id).await {
                // The backend drops the record when the file is gone; the
                // list has to reload so the row stops offering it.
                context.data_changed();
            }
        });
    });

    let download_context = app.clone();
    let on_download = use_callback(move |id: String| {
        if state_of(&states.peek(), &id).is_pending() {
            return;
        }

        let mut tracked = states;
        set_state(&mut tracked, &id, DownloadState::Queued);
        let context = download_context.clone();
        spawn_future(async move {
            if !download_file(&context.api, &context.toasts, &id).await {
                set_state(&mut tracked, &id, DownloadState::Failed);
            }
        });
    });

    FileActions {
        states,
        on_open: use_open_in_app(),
        on_open_file,
        on_download,
    }
}

#[component]
pub fn ResourcesScreen() -> Element {
    let app = use_app();
    let resource_api = app.api.clone();
    let data_version = app.data_version;
    let files = use_file_actions();
    let mut query = use_signal(String::new);

    let mut resources = use_resource(move || {
        let _ = data_version();
        let api = resource_api.clone();
        async move { api.list_resources(ResourceFilter::All).await }
    });

    let has_files = matches!(&*resources.read(), Some(Ok(files)) if !files.is_empty());
    let actions = has_files.then(|| {
        rsx! {
            div { class: "relative w-75 max-w-full",
                {icons::search("pointer-events-none absolute top-2.5 left-3 text-muted-foreground")}
                TextInput {
                    class: "pl-9",
                    placeholder: t("resources.search"),
                    aria_label: t("resources.search"),
                    value: query(),
                    oninput: move |value| query.set(value),
                }
            }
        }
    });

    let body = match resources.cloned() {
        Some(Ok(resources)) => rsx! {
            ResourcesView {
                resources,
                query: query(),
                states: (files.states)(),
                on_open: files.on_open,
                on_open_file: files.on_open_file,
                on_download: files.on_download,
            }
        },
        Some(Err(error)) => {
            rsx! { ErrorNote { kind: error.kind, on_retry: move |_| resources.restart() } }
        }
        None => rsx! { Loading {} },
    };

    rsx! {
        Screen { title: t("resources.title"), subtitle: t("resources.subtitle"), actions,
            {body}
        }
    }
}
