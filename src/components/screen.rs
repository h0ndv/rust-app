use dioxus::prelude::*;

use crate::components::primitives::{Button, ButtonVariant};
use crate::error::{ERROR_KEY, ErrorKind};
use crate::i18n::t;

#[component]
pub fn Screen(
    title: String,
    #[props(default)] subtitle: Option<String>,
    #[props(default)] actions: Option<Element>,
    children: Element,
) -> Element {
    rsx! {
        section { class: "flex flex-col gap-6",
            header { class: "flex flex-wrap items-start justify-between gap-3",
                div { class: "flex flex-col gap-1",
                    h2 { class: "text-xl font-semibold tracking-tight", "{title}" }
                    if let Some(subtitle) = subtitle {
                        p { class: "text-sm text-muted-foreground", "{subtitle}" }
                    }
                }
                if let Some(actions) = actions {
                    {actions}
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
            div { class: "flex flex-col gap-2", aria_busy: "true",
                for _ in 0..3 {
                    div { class: "h-4 animate-pulse rounded-md bg-muted" }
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
            class: "flex flex-wrap items-center gap-3 rounded-md border border-destructive/40 bg-destructive/5 p-3 text-sm text-destructive-foreground",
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
        p { class: "rounded-lg border border-dashed border-border p-6 text-sm text-muted-foreground",
            {children}
        }
    }
}
