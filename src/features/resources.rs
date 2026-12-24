use std::rc::Rc;

use contracts::{ResourceDto, ResourceFilter};
use dioxus::prelude::*;

use crate::api::Api;
use crate::components::primitives::{Button, ButtonSize, ButtonVariant, TextInput};
use crate::components::{EmptyNote, ErrorNote, Loading, Screen, Toast, ToastKind, ToastSink};
use crate::course::course_name;
use crate::domain::{ITEM_KIND_KEY, ItemKind, item_kind};
use crate::events::{
    on_download_error, on_download_finished, on_download_progress, on_download_started,
};
use crate::features::search::no_results;
use crate::format::format_size;
use crate::i18n::{Language, resolve_language, t};
use crate::open::open_in_app;
use crate::state::{spawn_future, use_app};

fn active_language() -> Language {
    resolve_language(&rust_i18n::locale())
}

fn kind_key(kind: &str) -> &'static str {
    let kind = item_kind(Some(kind)).unwrap_or(ItemKind::Other);
    ITEM_KIND_KEY[kind as usize]
}

/// Lowercase without accents, so `mineria` finds `Minería`. Files uploaded from
/// a Mac carry the accent as a separate mark, which is dropped too.
fn fold(text: &str) -> String {
    text.chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            other => other,
        })
        .collect()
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

fn state_of(states: &[(String, DownloadState)], id: &str) -> DownloadState {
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
fn ResourceRow(
    resource: ResourceDto,
    language: Language,
    #[props(default)] state: DownloadState,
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

    rsx! {
        li { class: "flex flex-wrap items-center gap-3 p-3 text-sm",
            span { class: "min-w-0 flex-1 truncate", "{title}" }
            if is_new {
                span { class: "rounded bg-primary/10 px-2 py-0.5 text-xs font-medium text-primary",
                    "{t(\"common.new\")}"
                }
            }
            span { class: "text-xs text-muted-foreground uppercase", "{t(kind)}" }
            span { class: "text-xs text-muted-foreground", "{size}" }
            if downloaded {
                span { class: "text-xs text-success-foreground", "{t(\"resources.downloaded\")}" }
                Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Ghost,
                    class: "text-primary",
                    onclick: move |_| on_open_file.call(id.clone()),
                    "{t(\"resources.openFile\")}"
                }
            } else {
                match state {
                    DownloadState::Idle => rsx! {
                        Button {
                            size: ButtonSize::Sm,
                            variant: ButtonVariant::Ghost,
                            class: "text-primary",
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
                            variant: ButtonVariant::Ghost,
                            class: "text-primary",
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
            Button {
                size: ButtonSize::Sm,
                variant: ButtonVariant::Ghost,
                class: "text-primary",
                onclick: move |_| on_open.call(url.clone()),
                "{t(\"common.open\")}"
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

    let groups = groups
        .into_iter()
        .map(|(course, items)| (course_name(&course), course, items));

    rsx! {
        div { class: "flex flex-col gap-8",
            for (name, course, items) in groups {
                section { key: "{course}", class: "flex flex-col gap-2",
                    h3 { class: "text-sm font-semibold", title: name.tooltip(),
                        "{name.short}"
                        if let Some(section) = name.section.as_deref() {
                            span { class: "ml-2 text-xs font-normal text-muted-foreground", "{section}" }
                        }
                    }
                    ul { class: "flex flex-col divide-y divide-border rounded-lg border border-border",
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

#[component]
pub fn ResourcesScreen() -> Element {
    let app = use_app();
    let resource_api = app.api.clone();
    let data_version = app.data_version;
    let mut states = use_signal(Vec::<(String, DownloadState)>::new);
    let mut query = use_signal(String::new);

    let mut resources = use_resource(move || {
        let _ = data_version();
        let api = resource_api.clone();
        async move { api.list_resources(ResourceFilter::All).await }
    });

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

    let on_open = {
        let api = app.api.clone();
        let toasts = app.toasts.clone();
        move |url: String| {
            let api = api.clone();
            let toasts = toasts.clone();
            spawn_future(async move {
                open_in_app(&api, &toasts, &url).await;
            });
        }
    };

    let on_open_file = {
        let api = app.api.clone();
        let toasts = app.toasts.clone();
        let mut data_version = app.data_version;
        move |id: String| {
            let api = api.clone();
            let toasts = toasts.clone();
            spawn_future(async move {
                if !open_downloaded_file(&api, &toasts, &id).await {
                    // The backend drops the record when the file is gone; the
                    // list has to reload so the row stops offering it.
                    let next = (*data_version.peek()).wrapping_add(1);
                    data_version.set(next);
                }
            });
        }
    };

    let on_download = {
        let api = app.api.clone();
        let toasts = app.toasts.clone();
        move |id: String| {
            if state_of(&states.peek(), &id).is_pending() {
                return;
            }

            let mut tracked = states;
            set_state(&mut tracked, &id, DownloadState::Queued);
            let api = api.clone();
            let toasts = toasts.clone();
            spawn_future(async move {
                if !download_file(&api, &toasts, &id).await {
                    set_state(&mut tracked, &id, DownloadState::Failed);
                }
            });
        }
    };

    let body = match resources.cloned() {
        Some(Ok(resources)) => rsx! {
            if !resources.is_empty() {
                TextInput {
                    class: "max-w-sm",
                    placeholder: t("resources.search"),
                    aria_label: t("resources.search"),
                    value: query(),
                    oninput: move |value| query.set(value),
                }
            }
            ResourcesView {
                resources,
                query: query(),
                states: states(),
                on_open,
                on_open_file,
                on_download,
            }
        },
        Some(Err(error)) => {
            rsx! { ErrorNote { kind: error.kind, on_retry: move |_| resources.restart() } }
        }
        None => rsx! { Loading {} },
    };

    rsx! {
        Screen { title: t("resources.title"), subtitle: t("resources.subtitle"),
            {body}
        }
    }
}
