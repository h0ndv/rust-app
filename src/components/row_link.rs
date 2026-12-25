use dioxus::prelude::*;

use crate::i18n::t;
use crate::icons;
use crate::router::Route;

/// Whether the component runs inside a router: a `Link` panics without one.
pub(crate) fn has_router() -> bool {
    try_consume_context::<dioxus::router::RouterContext>().is_some()
}

/// A row of a card list. With a destination the whole row is one link, so
/// there is a single target instead of a small one inside a wide row. Without a
/// destination, or without a router around it, the row stays as plain content.
#[component]
pub fn RowLink(
    route: Option<Route>,
    #[props(default)] class: String,
    children: Element,
) -> Element {
    let route = route.filter(|_| has_router());

    rsx! {
        if let Some(route) = route {
            Link {
                to: route,
                class: "-mx-6 flex items-center gap-3.5 px-6 py-2 transition-colors hover:bg-accent hover:duration-0 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none focus-visible:ring-inset {class}",
                {children}
                {icons::chevron_right("text-muted-foreground")}
            }
        } else {
            div { class: "flex items-center gap-3.5 py-2 {class}", {children} }
        }
    }
}

/// A row whose content only exists on its source: the whole row opens it there.
#[component]
pub fn OpenRow(
    url: Option<String>,
    #[props(default)] class: String,
    on_open: EventHandler<String>,
    children: Element,
) -> Element {
    rsx! {
        if let Some(url) = url {
            button {
                r#type: "button",
                title: t("taskDetail.openInMoodle"),
                class: "-mx-6 flex w-[calc(100%+3rem)] cursor-pointer items-center gap-3.5 px-6 py-2 text-left transition-colors hover:bg-accent hover:duration-0 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none focus-visible:ring-inset {class}",
                onclick: move |_| on_open.call(url.clone()),
                {children}
                {icons::external_link("text-muted-foreground")}
            }
        } else {
            div { class: "flex items-center gap-3.5 py-2 {class}", {children} }
        }
    }
}

/// The two lines on the left of a row. A title that is cut keeps its full text
/// as a tooltip.
#[component]
pub fn RowText(
    title: String,
    #[props(default)] meta: Option<String>,
    #[props(default)] meta_title: Option<String>,
) -> Element {
    rsx! {
        span { class: "flex min-w-0 flex-1 flex-col",
            span { class: "truncate", title: "{title}", "{title}" }
            if let Some(meta) = meta {
                span {
                    class: "truncate text-xs text-muted-foreground",
                    title: meta_title,
                    "{meta}"
                }
            }
        }
    }
}

/// The title of something that only exists on its source, such as a Moodle
/// announcement. It opens there, because no screen of the app can show it.
#[component]
pub fn SourceLink(url: String, title: String, on_open: EventHandler<String>) -> Element {
    rsx! {
        button {
            r#type: "button",
            title: t("taskDetail.openInMoodle"),
            class: "max-w-full cursor-pointer truncate rounded-sm text-left underline-offset-4 hover:underline focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
            onclick: move |_| on_open.call(url.clone()),
            "{title}"
        }
    }
}
