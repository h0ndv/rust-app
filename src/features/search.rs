use contracts::{SearchHitDto, SearchResultsDto};
use dioxus::prelude::*;

use crate::components::primitives::{Button, ButtonSize, ButtonVariant, TextInput};
use crate::components::shell::SEARCH_INPUT;
use crate::components::{EmptyNote, ErrorNote, Loading, Screen, SourceLink};
use crate::course::course_name;
use crate::domain::{ITEM_KIND_KEY, ItemKind, item_kind};
use crate::i18n::t;
use crate::open::open_in_app;
use crate::router::Route;
use crate::state::{spawn_future, use_app};

pub use crate::shortcut::is_search_shortcut;

pub fn normalize_query(input: &str) -> String {
    input.trim().to_string()
}

/// Percent-encodes a query value for `/buscar?q=`. The router decodes it back
/// through the `url` crate, so non-ASCII text such as `minería` survives the
/// round trip.
pub fn encode_query(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            b' ' => "+".to_string(),
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// The URL of a search, or the bare screen when the box is empty.
pub fn search_url(query: &str) -> String {
    if query.is_empty() {
        "/buscar".to_string()
    } else {
        format!("/buscar?q={}", encode_query(query))
    }
}

pub fn search_route(hit: &SearchHitDto) -> Route {
    let Some(group_id) = hit.group_id.clone() else {
        return Route::Courses {};
    };

    let focus =
        (item_kind(Some(&hit.kind)) != Some(ItemKind::Announcement)).then(|| hit.id.clone());

    Route::CourseDetail { group_id, focus }
}

pub fn search_link(hit: &SearchHitDto) -> String {
    let link = search_route(hit).to_string();

    // The optional query leaves a bare `?` when it is absent; the React href
    // does not carry it.
    link.strip_suffix('?').unwrap_or(&link).to_string()
}

/// Which kinds the result list keeps. `All` is the default and costs nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchFilter {
    #[default]
    All,
    Tasks,
    Resources,
    Announcements,
}

pub const SEARCH_FILTERS: [(SearchFilter, &str); 4] = [
    (SearchFilter::All, "search.filter.all"),
    (SearchFilter::Tasks, "search.filter.tasks"),
    (SearchFilter::Resources, "search.filter.resources"),
    (SearchFilter::Announcements, "search.filter.announcements"),
];

impl SearchFilter {
    fn matches(self, kind: &str) -> bool {
        match self {
            SearchFilter::All => true,
            SearchFilter::Tasks => kind == "activity",
            SearchFilter::Resources => matches!(kind, "file" | "resource"),
            SearchFilter::Announcements => kind == "announcement",
        }
    }
}

pub fn filter_hits(hits: Vec<SearchHitDto>, filter: SearchFilter) -> Vec<SearchHitDto> {
    if filter == SearchFilter::All {
        return hits;
    }

    hits.into_iter()
        .filter(|hit| filter.matches(&hit.kind))
        .collect()
}

pub fn no_results(query: &str) -> String {
    t("search.noResults").replace("%{query}", query)
}

#[component]
fn SearchHit(hit: SearchHitDto, on_open: EventHandler<String>) -> Element {
    let kind = item_kind(Some(&hit.kind)).unwrap_or(ItemKind::Other);
    let label = t(ITEM_KIND_KEY[kind as usize]);
    let title = hit.title.clone();
    let body = hit.body.clone();
    let course = hit.course.as_deref().map(course_name);
    let url = hit.url.clone();
    let link = hit.group_id.is_some().then(|| search_route(&hit));

    rsx! {
        li { class: "flex flex-col gap-1 p-3",
            div { class: "flex flex-wrap items-center gap-2",
                span { class: "rounded bg-muted px-2 py-0.5 text-xs font-medium uppercase",
                    "{label}"
                }
                span { class: "text-sm font-medium",
                    if let Some(url) = url {
                        SourceLink { url, title, on_open }
                    } else if let Some(route) = link {
                        Link {
                            to: route,
                            title: t("common.openCourse"),
                            class: "underline-offset-4 hover:underline",
                            "{title}"
                        }
                    } else {
                        "{title}"
                    }
                }
                if let Some(course) = course {
                    span {
                        class: "text-xs text-muted-foreground",
                        title: course.tooltip(),
                        "{course.short}"
                    }
                }
            }
            if !body.is_empty() {
                p { class: "text-xs text-muted-foreground", "{body}" }
            }
        }
    }
}

#[component]
pub fn SearchResultsView(
    results: SearchResultsDto,
    #[props(default)] filter: SearchFilter,
    #[props(default)] on_open: EventHandler<String>,
) -> Element {
    let items = filter_hits(results.items, filter);

    if items.is_empty() {
        return rsx! {
            EmptyNote { "{no_results(&results.query)}" }
        };
    }

    rsx! {
        ul { class: "flex flex-col divide-y divide-border rounded-lg border border-border",
            for hit in items {
                SearchHit { key: "{hit.kind}-{hit.id}", hit, on_open }
            }
        }
    }
}

#[component]
pub fn SearchFilters(active: SearchFilter, on_change: EventHandler<SearchFilter>) -> Element {
    rsx! {
        div { class: "flex flex-wrap gap-2", role: "group", aria_label: t("search.filters"),
            for (value, key) in SEARCH_FILTERS {
                Button {
                    key: "{key}",
                    size: ButtonSize::Sm,
                    variant: if active == value {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Outline
                    },
                    class: "rounded-full",
                    aria_pressed: (active == value).to_string(),
                    onclick: move |_| on_change.call(value),
                    "{t(key)}"
                }
            }
        }
    }
}

#[component]
pub fn RecentSearches(queries: Vec<String>, on_pick: EventHandler<String>) -> Element {
    if queries.is_empty() {
        return rsx! {};
    }

    rsx! {
        div { class: "flex flex-col gap-2",
            span { class: "text-xs font-medium text-muted-foreground uppercase",
                "{t(\"search.recent\")}"
            }
            div { class: "flex flex-wrap gap-2",
                for query in queries {
                    Button {
                        key: "{query}",
                        size: ButtonSize::Sm,
                        variant: ButtonVariant::Outline,
                        class: "rounded-full",
                        onclick: {
                            let query = query.clone();
                            move |_| on_pick.call(query.clone())
                        },
                        "{query}"
                    }
                }
            }
        }
    }
}

#[component]
pub fn SearchScreen(q: Option<String>) -> Element {
    let app = use_app();
    let resource_api = app.api.clone();
    let data_version = app.data_version;
    let start = q.clone().unwrap_or_default();
    let mut input = use_signal(|| start.clone());
    let mut query = use_signal(|| start.clone());
    let mut filter = use_signal(SearchFilter::default);

    // The router reuses the scope between two `/buscar?q=` URLs, so the prop
    // has to reach the signals or the list would show the previous query. The
    // guard compares against the last prop, not the typed text, so it never
    // overwrites what the user is writing.
    let mut synced = use_signal(|| start.clone());
    use_effect(use_reactive((&q,), move |(next,)| {
        let next = next.unwrap_or_default();
        if *synced.peek() == next {
            return;
        }
        synced.set(next.clone());
        input.set(next.clone());
        query.set(next);
    }));

    let recent_api = app.api.clone();
    let recent = use_resource(move || {
        let api = recent_api.clone();
        async move { api.recent_searches().await }
    });

    let mut results = use_resource(move || {
        let _ = data_version();
        let query = query();
        let api = resource_api.clone();
        async move {
            if query.is_empty() {
                return None;
            }

            Some(api.search(&query).await)
        }
    });

    let pending = matches!(*results.state().read(), UseResourceState::Pending);
    let mut submit = move |text: String| {
        let cleaned = normalize_query(&text);
        input.set(cleaned.clone());
        query.set(cleaned.clone());
        push_search_route(&cleaned);
    };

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

    let body = if query().is_empty() {
        let recents = match recent.cloned() {
            Some(Ok(items)) => items,
            _ => Vec::new(),
        };
        rsx! {
            div { class: "flex flex-col gap-6",
                if !recents.is_empty() {
                    RecentSearches {
                        queries: recents,
                        on_pick: move |query: String| submit(query),
                    }
                }
                EmptyNote { "{t(\"search.emptyQuery\")}" }
            }
        }
    } else if pending {
        rsx! { Loading {} }
    } else {
        match results.cloned() {
            Some(Some(Ok(results))) => {
                rsx! { SearchResultsView { results, filter: filter(), on_open } }
            }
            Some(Some(Err(error))) => {
                rsx! { ErrorNote { kind: error.kind, on_retry: move |_| results.restart() } }
            }
            _ => rsx! { Loading {} },
        }
    };

    rsx! {
        Screen { title: t("search.title"), subtitle: t("search.subtitle"),
            form {
                class: "flex gap-2",
                onsubmit: move |event| {
                    event.prevent_default();
                    submit(input());
                },
                TextInput {
                    id: SEARCH_INPUT,
                    class: "flex-1",
                    placeholder: t("search.placeholder"),
                    aria_label: t("search.title"),
                    aria_keyshortcuts: "Control+K",
                    value: input(),
                    oninput: move |value| input.set(value),
                }
                Button {
                    html_type: "submit",
                    "{t(\"search.button\")}"
                }
            }
            SearchFilters { active: filter(), on_change: move |next| filter.set(next) }
            {body}
        }
    }
}

/// Pushes `/buscar?q=` through the router when the screen runs inside one. The
/// SSR tests render the screen without a router, so the URL is best effort.
fn push_search_route(query: &str) {
    let Some(router) = try_consume_context::<dioxus::router::RouterContext>() else {
        return;
    };

    let _ = router.push(dioxus::router::NavigationTarget::Internal(search_url(
        query,
    )));
}
