use contracts::{NewsItemDto, NewsKind};
use dioxus::prelude::*;

use crate::api::Api;
use crate::components::primitives::{Button, ButtonSize, ButtonVariant, ConfirmButton};
use crate::components::{
    CARD_LIST, EmptyNote, ErrorNote, Loading, Screen, SourceLink, Toast, ToastKind, ToastSink,
};
use crate::course::course_name;
use crate::domain::{ItemKind, item_kind, item_label_key};
use crate::features::search::{SearchFilter, SearchFilters, filter_counts};
use crate::format::format_date_local;
use crate::i18n::{resolve_language, t};
use crate::open::open_in_app;
use crate::router::{Route, item_route};
use crate::state::{spawn_future, use_app};

/// Where the item opens, or the course list when its course is unknown.
pub fn news_route(item: &NewsItemDto) -> Route {
    item_route(&item.kind, &item.id, item.group_id.as_deref()).unwrap_or(Route::Courses {})
}

pub fn news_link(item: &NewsItemDto) -> String {
    let link = news_route(item).to_string();

    // The optional query leaves a bare `?` when it is absent; the React href
    // does not carry it.
    link.strip_suffix('?').unwrap_or(&link).to_string()
}

/// The command only accepts the three backend kinds; resource and unknown
/// values stay on the closest valid one.
fn news_kind(item: &NewsItemDto) -> NewsKind {
    match item_kind(Some(&item.kind)) {
        Some(ItemKind::Announcement) => NewsKind::Announcement,
        Some(ItemKind::File | ItemKind::Resource) => NewsKind::File,
        _ => NewsKind::Activity,
    }
}

pub async fn mark_read(api: &Api, item: &NewsItemDto) -> bool {
    api.acknowledge(news_kind(item), &item.id).await.is_ok()
}

/// The list holds what was not opened yet, so an item that opens is read.
/// Without an address, the link of the row already took the student there.
pub async fn open_item(api: &Api, toasts: &dyn ToastSink, item: &NewsItemDto) -> bool {
    let opened = match &item.url {
        Some(url) => open_in_app(api, toasts, url).await,
        None => true,
    };
    opened && mark_read(api, item).await
}

/// When it happened, or when it is due: the date of an activity is its
/// deadline, not the day it was published.
pub fn news_date(item: &NewsItemDto) -> Option<String> {
    let language = resolve_language(&rust_i18n::locale());
    let date = format_date_local(Some(item.published_at?), language);

    Some(match item_kind(Some(&item.kind)) {
        Some(ItemKind::Activity) => t("news.due").replace("%{date}", &date),
        _ => date,
    })
}

/// What a filter marks when it asks for everything at once.
fn filter_kind(filter: SearchFilter) -> Option<NewsKind> {
    match filter {
        SearchFilter::All => None,
        SearchFilter::Tasks => Some(NewsKind::Activity),
        SearchFilter::Resources => Some(NewsKind::File),
        SearchFilter::Announcements => Some(NewsKind::Announcement),
    }
}

pub async fn mark_all_read(api: &Api, toasts: &dyn ToastSink, filter: SearchFilter) -> bool {
    match api.acknowledge_all(filter_kind(filter)).await {
        Ok(_) => true,
        Err(error) => {
            toasts.push(Toast::new(ToastKind::Error, t(error.key())));
            false
        }
    }
}

#[component]
pub fn NewsItemBody(
    item: NewsItemDto,
    #[props(default)] link: Option<Route>,
    #[props(default)] busy: bool,
    #[props(default)] on_open: EventHandler<NewsItemDto>,
    on_acknowledge: EventHandler<NewsItemDto>,
) -> Element {
    let title = item.title.clone();
    let url = item.url.clone();
    let course = item.course.as_deref().map(course_name).unwrap_or_default();
    let details = [
        Some(t(item_label_key(&item.kind, &item.id))),
        Some(course.short.clone()),
        news_date(&item),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let body = item.body.clone();
    let opened = item.clone();
    let acknowledge = item.clone();

    rsx! {
        li { class: "flex min-h-14 items-start gap-6 py-3",
            div { class: "flex min-w-0 flex-1 flex-col items-start",
                if let Some(url) = url {
                    SourceLink { url, title, on_open: move |_| on_open.call(opened.clone()) }
                } else if let Some(route) = link {
                    Link {
                        to: route,
                        onclick: move |_| on_open.call(opened.clone()),
                        class: "max-w-full truncate rounded-sm underline-offset-4 hover:underline focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
                        "{title}"
                    }
                } else {
                    span { class: "max-w-full truncate", title: "{title}", "{title}" }
                }
                span { class: "text-xs text-muted-foreground", title: course.tooltip(), "{details}" }
                if !body.is_empty() {
                    p { class: "mt-1 line-clamp-2 max-w-[75ch] text-secondary-foreground", "{body}" }
                }
            }
            Button {
                size: ButtonSize::Sm,
                variant: ButtonVariant::Quiet,
                disabled: busy,
                onclick: move |_| on_acknowledge.call(acknowledge.clone()),
                "{t(\"common.markRead\")}"
            }
        }
    }
}

#[component]
pub fn NewsView(
    items: Vec<NewsItemDto>,
    #[props(default)] filter: SearchFilter,
    #[props(default)] busy: Option<String>,
    #[props(default)] on_filter: EventHandler<SearchFilter>,
    #[props(default)] on_open: EventHandler<NewsItemDto>,
    on_acknowledge: EventHandler<NewsItemDto>,
) -> Element {
    if items.is_empty() {
        return rsx! {
            EmptyNote { "{t(\"news.empty\")}" }
        };
    }

    let counts = filter_counts(items.iter().map(|item| item.kind.as_str()));
    let shown = items
        .into_iter()
        .filter(|item| filter.matches(&item.kind))
        .collect::<Vec<_>>();

    rsx! {
        div { class: "flex flex-col gap-7",
            SearchFilters { active: filter, counts, on_change: on_filter }
            if shown.is_empty() {
                EmptyNote { "{t(\"news.emptyFilter\")}" }
            } else {
                ul { class: CARD_LIST,
                    for item in shown {
                        NewsItemBody {
                            key: "{item.kind}-{item.id}",
                            busy: busy.as_deref() == Some(item.id.as_str()),
                            link: item_route(&item.kind, &item.id, item.group_id.as_deref()),
                            item,
                            on_open,
                            on_acknowledge,
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn NewsScreen() -> Element {
    let app = use_app();
    let resource_api = app.api.clone();
    let data_version = app.data_version;
    let mut busy = use_signal(|| None::<String>);
    let mut filter = use_signal(SearchFilter::default);

    let mut news = use_resource(move || {
        let _ = data_version();
        let api = resource_api.clone();
        async move { api.list_news().await }
    });

    let item_context = app.clone();
    let on_acknowledge = move |item: NewsItemDto| {
        busy.set(Some(item.id.clone()));
        let context = item_context.clone();

        spawn_future(async move {
            if mark_read(&context.api, &item).await {
                context.data_changed();
            }
            busy.set(None);
        });
    };

    // The screen may be gone by then: nothing here touches its signals.
    let open_context = app.clone();
    let on_open = move |item: NewsItemDto| {
        let context = open_context.clone();

        spawn_future(async move {
            if open_item(&context.api, &context.toasts, &item).await {
                context.data_changed();
            }
        });
    };

    let on_all = move |_: ()| {
        let context = app.clone();
        spawn_future(async move {
            if mark_all_read(&context.api, &context.toasts, filter()).await {
                context.data_changed();
            }
        });
    };

    let has_shown = matches!(
        &*news.read(),
        Some(Ok(items)) if items.iter().any(|item| filter().matches(&item.kind))
    );
    let actions = has_shown.then(|| {
        rsx! {
            ConfirmButton {
                label: t("news.markAll"),
                confirm: t("news.markAllConfirm"),
                variant: ButtonVariant::Quiet,
                confirm_variant: ButtonVariant::Primary,
                on_confirm: on_all,
            }
        }
    });

    let body = match news.cloned() {
        Some(Ok(items)) => rsx! {
            NewsView {
                items,
                filter: filter(),
                busy: busy(),
                on_filter: move |next| filter.set(next),
                on_open,
                on_acknowledge,
            }
        },
        Some(Err(error)) => {
            rsx! { ErrorNote { kind: error.kind, on_retry: move |_| news.restart() } }
        }
        None => rsx! { Loading {} },
    };

    rsx! {
        Screen { title: t("news.title"), subtitle: t("news.subtitle"), actions,
            {body}
        }
    }
}
