use dioxus::prelude::*;

use crate::components::primitives::{Button, ButtonVariant};
use crate::error::{ERROR_KEY, ErrorKind};
use crate::i18n::t;

/// The soft surface of a section. It bleeds past the column so its text lines
/// up with the title, and it never sits inside another card.
pub const CARD: &str = "-mx-6 overflow-hidden rounded-2xl bg-card px-6 py-1.5";

/// [`CARD`] with one row per item, separated by hairlines.
pub const CARD_LIST: &str =
    "-mx-6 flex flex-col divide-y divide-border overflow-hidden rounded-2xl bg-card px-6 py-1.5";

/// A link of the path above a title.
pub const CRUMB: &str = "cursor-pointer rounded-sm underline-offset-4 hover:text-foreground hover:underline focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none";

/// Title of a screen. `crumbs` goes above it and `meta` below, next to the
/// subtitle's place.
#[component]
pub fn PageHeader(
    title: String,
    #[props(default)] subtitle: Option<String>,
    #[props(default)] crumbs: Option<Element>,
    #[props(default)] meta: Option<Element>,
    #[props(default)] actions: Option<Element>,
) -> Element {
    rsx! {
        header { class: "flex flex-wrap items-end justify-between gap-x-6 gap-y-3",
            div { class: "flex min-w-0 flex-col gap-1",
                if let Some(crumbs) = crumbs {
                    {crumbs}
                }
                h2 { class: "font-heading text-[40px]/12 font-normal tracking-[-1px] text-balance",
                    "{title}"
                }
                if let Some(subtitle) = subtitle {
                    p { class: "text-secondary-foreground", "{subtitle}" }
                }
                if let Some(meta) = meta {
                    {meta}
                }
            }
            if let Some(actions) = actions {
                {actions}
            }
        }
    }
}

#[component]
pub fn Screen(
    title: String,
    #[props(default)] subtitle: Option<String>,
    #[props(default)] actions: Option<Element>,
    children: Element,
) -> Element {
    rsx! {
        section { class: "flex flex-col gap-7",
            PageHeader { title, subtitle, actions }
            {children}
        }
    }
}

/// A titled block of a screen. `note` is the short figure on the right.
#[component]
pub fn Section(
    title: String,
    #[props(default)] note: Option<String>,
    #[props(default)] tooltip: Option<String>,
    children: Element,
) -> Element {
    rsx! {
        section { class: "flex flex-col gap-3",
            h3 { class: "flex items-baseline justify-between gap-4 font-semibold",
                span { class: "min-w-0", title: tooltip, "{title}" }
                if let Some(note) = note {
                    span { class: "shrink-0 font-medium text-muted-foreground", "{note}" }
                }
            }
            {children}
        }
    }
}

#[component]
pub fn Loading() -> Element {
    rsx! {
        div { class: "flex flex-col gap-2",
            span { class: "sr-only", role: "status", "{t(\"common.loading\")}" }
            div { class: CARD_LIST, aria_busy: "true",
                for _ in 0..3 {
                    div { class: "flex h-14 items-center",
                        div { class: "h-4 w-1/2 animate-pulse rounded-md bg-muted" }
                    }
                }
            }
        }
    }
}

#[component]
pub fn ErrorNote(kind: ErrorKind, #[props(default)] on_retry: Option<EventHandler<()>>) -> Element {
    let message = t(ERROR_KEY[kind as usize]);

    rsx! {
        div {
            role: "alert",
            class: "flex flex-wrap items-center gap-3 rounded-lg bg-error p-3 text-error-foreground",
            span { class: "min-w-0 flex-1", "{message}" }
            if let Some(on_retry) = on_retry {
                Button {
                    variant: ButtonVariant::Outline,
                    onclick: move |_| on_retry.call(()),
                    "{t(\"common.retry\")}"
                }
            }
        }
    }
}

#[component]
pub fn EmptyNote(children: Element) -> Element {
    rsx! {
        p { class: "-mx-6 rounded-2xl bg-card px-6 py-5 text-muted-foreground",
            {children}
        }
    }
}
