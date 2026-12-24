use dioxus::prelude::*;

use crate::i18n::t;
use crate::router::Route;

/// The content of a list row. With a destination the whole row is one link, so
/// there is a single target instead of a small one inside a wide row. Without a
/// destination, or without a router around it, the row stays as plain content.
#[component]
pub fn RowLink(
    route: Option<Route>,
    #[props(default)] class: String,
    children: Element,
) -> Element {
    let routed = try_consume_context::<dioxus::router::RouterContext>().is_some();

    rsx! {
        if let Some(route) = route.filter(|_| routed) {
            Link {
                to: route,
                class: "{class} transition-colors hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none focus-visible:ring-inset",
                {children}
            }
        } else {
            div { class, {children} }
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
            class: "cursor-pointer rounded-sm text-left underline-offset-4 hover:underline focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
            onclick: move |_| on_open.call(url.clone()),
            "{title}"
        }
    }
}
