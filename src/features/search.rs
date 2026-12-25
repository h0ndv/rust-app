use contracts::{SearchHitDto, SearchResultsDto};
use dioxus::prelude::*;

use crate::components::primitives::{Button, ButtonSize, ButtonVariant, TextInput};
use crate::components::shell::SEARCH_INPUT;
use crate::components::{
    CARD_LIST, EmptyNote, ErrorNote, Loading, OpenRow, RowLink, RowText, Screen, Section, TabBar,
    TabItem,
};
use crate::course::course_name;
use crate::domain::item_label_key;
use crate::i18n::t;
use crate::icons;
use crate::open::use_open_in_app;
use crate::router::{Route, item_route};
use crate::state::{sleep_ms, spawn_future, use_app};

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
    item_route(&hit.kind, &hit.id, hit.group_id.as_deref()).unwrap_or(Route::Courses {})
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
    pub fn matches(self, kind: &str) -> bool {
        match self {
            SearchFilter::All => true,
            SearchFilter::Tasks => kind == "activity",
            SearchFilter::Resources => matches!(kind, "file" | "resource"),
            SearchFilter::Announcements => kind == "announcement",
        }
    }
}

/// How many items each filter holds, in the order of [`SEARCH_FILTERS`].
pub fn filter_counts<'a>(kinds: impl Iterator<Item = &'a str> + Clone) -> Vec<usize> {
    SEARCH_FILTERS
        .into_iter()
        .map(|(filter, _)| kinds.clone().filter(|kind| filter.matches(kind)).count())
        .collect()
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
fn HitText(title: String, meta: String, meta_title: Option<String>, body: String) -> Element {
    rsx! {
        span { class: "flex min-w-0 flex-1 flex-col",
            RowText { title, meta, meta_title }
            if !body.is_empty() {
                span { class: "mt-1 line-clamp-2 max-w-[75ch] text-secondary-foreground", "{body}" }
            }
        }
    }
}

#[component]
fn SearchHit(hit: SearchHitDto, on_open: EventHandler<String>) -> Element {
    let label = t(item_label_key(&hit.kind, &hit.id));
    let course = hit.course.as_deref().map(course_name).unwrap_or_default();
    let meta = if course.short.is_empty() {
        label
    } else {
        format!("{label} · {}", course.short)
    };
    let meta_title = course.tooltip();
    let route = item_route(&hit.kind, &hit.id, hit.group_id.as_deref());

    rsx! {
        li {
            if hit.url.is_some() {
                OpenRow { url: hit.url, class: "min-h-14", on_open,
                    HitText { title: hit.title, meta, meta_title, body: hit.body }
                }
            } else {
                RowLink { route, class: "min-h-14",
                    HitText { title: hit.title, meta, meta_title, body: hit.body }
                }
            }
        }
    }
}

#[component]
pub fn SearchResultsView(
    results: SearchResultsDto,
    #[props(default)] filter: SearchFilter,
    #[props(default)] on_filter: EventHandler<SearchFilter>,
    #[props(default)] on_open: EventHandler<String>,
    #[props(default)] on_pick: EventHandler<()>,
) -> Element {
    if results.items.is_empty() {
        return rsx! {
            EmptyNote { "{no_results(&results.query)}" }
        };
    }

    let counts = filter_counts(results.items.iter().map(|hit| hit.kind.as_str()));
    let items = filter_hits(results.items, filter);

    rsx! {
        div { class: "flex flex-col gap-7",
            SearchFilters { active: filter, counts, on_change: on_filter }
            if items.is_empty() {
                EmptyNote { "{no_results(&results.query)}" }
            } else {
                ul { class: CARD_LIST, onclick: move |_| on_pick.call(()),
                    for hit in items {
                        SearchHit { key: "{hit.kind}-{hit.id}", hit, on_open }
                    }
                }
            }
        }
    }
}

#[component]
pub fn SearchFilters(
    active: SearchFilter,
    counts: Vec<usize>,
    on_change: EventHandler<SearchFilter>,
) -> Element {
    let items = SEARCH_FILTERS
        .into_iter()
        .enumerate()
        .map(|(index, (value, key))| TabItem {
            value,
            label: t(key),
            count: counts.get(index).copied(),
        })
        .collect::<Vec<_>>();

    rsx! {
        TabBar { items, active, aria_label: t("search.filters"), on_change }
    }
}

#[component]
pub fn RecentSearches(queries: Vec<String>, on_pick: EventHandler<String>) -> Element {
    if queries.is_empty() {
        return rsx! {};
    }

    rsx! {
        Section { title: t("search.recent"),
            div { class: "flex flex-wrap gap-2",
                for query in queries {
                    Button {
                        key: "{query}",
                        size: ButtonSize::Sm,
                        variant: ButtonVariant::Quiet,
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

/// How long the box stays still before it searches.
const TYPING_MS: u32 = 200;

/// `submitted` separates a search from the words typed on the way to it: only
/// the first one is kept among the recent searches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Query {
    text: String,
    submitted: bool,
}

#[component]
pub fn SearchScreen(q: Option<String>) -> Element {
    let app = use_app();
    let resource_api = app.api.clone();
    let data_version = app.data_version;
    let start = q.clone().unwrap_or_default();
    let mut input = use_signal(|| start.clone());
    let mut query = use_signal(|| Query {
        text: start.clone(),
        submitted: false,
    });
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
        // A submit already searched for it and then changed the address.
        if query.peek().text != next {
            input.set(next.clone());
            query.set(Query {
                text: next,
                submitted: false,
            });
        }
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
            if query.text.is_empty() {
                return None;
            }

            Some(api.search(&query.text, query.submitted).await)
        }
    });

    let mut submit = move |text: String| {
        let cleaned = normalize_query(&text);
        input.set(cleaned.clone());
        query.set(Query {
            text: cleaned.clone(),
            submitted: true,
        });
        push_search_route(&cleaned);
    };

    // Each key starts the wait again. The task belongs to the screen, so
    // leaving it drops a search that nobody would see.
    let mut waiting = use_signal(|| None::<dioxus::core::Task>);
    let on_type = move |value: String| {
        input.set(value.clone());
        if let Some(task) = waiting.take() {
            task.cancel();
        }
        waiting.set(Some(spawn(async move {
            sleep_ms(TYPING_MS).await;
            let text = normalize_query(&value);
            if query.peek().text != text {
                query.set(Query {
                    text,
                    submitted: false,
                });
            }
        })));
    };

    let on_open = use_open_in_app();
    let pick_api = app.api.clone();
    let on_pick = move |_: ()| {
        let Query { text, submitted } = query.peek().clone();
        if submitted {
            return;
        }
        let api = pick_api.clone();
        spawn_future(async move {
            let _ = api.search(&text, true).await;
        });
    };

    let body = if query.read().text.is_empty() {
        let recents = match recent.cloned() {
            Some(Ok(items)) => items,
            _ => Vec::new(),
        };
        rsx! {
            div { class: "flex flex-col gap-7",
                if !recents.is_empty() {
                    RecentSearches {
                        queries: recents,
                        on_pick: move |query: String| submit(query),
                    }
                }
                EmptyNote { "{t(\"search.emptyQuery\")}" }
            }
        }
    } else {
        // The last results stay until the next ones arrive, so the list does
        // not flicker with every key.
        match results.cloned() {
            Some(Some(Ok(results))) => {
                rsx! {
                    SearchResultsView {
                        results,
                        filter: filter(),
                        on_filter: move |next| filter.set(next),
                        on_open,
                        on_pick,
                    }
                }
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
                div { class: "relative flex-1",
                    {icons::search("pointer-events-none absolute top-2.5 left-3 text-muted-foreground")}
                    TextInput {
                        id: SEARCH_INPUT,
                        class: "pl-9",
                        placeholder: t("search.placeholder"),
                        aria_label: t("search.title"),
                        aria_keyshortcuts: "Control+K",
                        value: input(),
                        oninput: on_type,
                    }
                }
                Button {
                    html_type: "submit",
                    "{t(\"search.button\")}"
                }
            }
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
