use dioxus::prelude::*;

use crate::history::HistorySteps;
use crate::i18n::t;
use crate::icons;
use crate::router::Route;

const BUTTON: &str = "flex size-8 shrink-0 cursor-pointer items-center justify-center rounded-[5px] text-sidebar-foreground transition-colors hover:bg-accent hover:text-sidebar-accent-foreground hover:duration-0 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none disabled:pointer-events-none disabled:opacity-40";
const BUTTON_ACTIVE: &str = "flex size-8 shrink-0 cursor-pointer items-center justify-center rounded-[5px] bg-sidebar-accent text-sidebar-accent-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none";

/// What serves every screen: the rail and the history on the left, the actions
/// on the right. A new action is one more button of the right group.
#[component]
pub fn TopBar(
    collapsed: bool,
    searching: bool,
    #[props(default)] steps: HistorySteps,
    on_toggle_rail: EventHandler<()>,
    on_toggle_theme: EventHandler<()>,
    on_back: EventHandler<()>,
    on_forward: EventHandler<()>,
) -> Element {
    let rail = if collapsed {
        t("shell.expand")
    } else {
        t("shell.collapse")
    };
    let theme = t("shell.toggleTheme");
    let back = t("shell.back");
    let forward = t("shell.forward");

    rsx! {
        header { class: "absolute inset-x-0 top-0 flex h-11 items-center pr-3.5 pl-3",
            button {
                r#type: "button",
                class: BUTTON,
                aria_label: "{rail}",
                aria_expanded: if collapsed { "false" } else { "true" },
                title: "{rail}",
                onclick: move |_| on_toggle_rail.call(()),
                {icons::sidebar("")}
            }
            span { class: "truncate pl-0.5 font-heading text-[22px]/8 font-normal tracking-[-0.5px]",
                "rust-app"
            }
            // As wide as the open rail, so they stay put when it collapses.
            div { class: "absolute left-31 flex",
                button {
                    r#type: "button",
                    class: BUTTON,
                    aria_label: "{back}",
                    title: "{back}",
                    disabled: !steps.back,
                    onclick: move |_| on_back.call(()),
                    {icons::arrow_left("")}
                }
                button {
                    r#type: "button",
                    class: BUTTON,
                    aria_label: "{forward}",
                    title: "{forward}",
                    disabled: !steps.forward,
                    onclick: move |_| on_forward.call(()),
                    {icons::arrow_right("")}
                }
            }
            div { class: "ml-auto flex items-center gap-1",
                // `Link` writes its own `aria-current`; see `Sidebar`.
                Link {
                    key: "search-{searching}",
                    class: if searching { BUTTON_ACTIVE } else { BUTTON },
                    to: Route::Search { q: None },
                    aria_current: if searching { "page" } else { "false" },
                    aria_label: t("nav.search"),
                    title: format!("{} (Ctrl+K)", t("nav.search")),
                    {icons::search("")}
                }
                button {
                    r#type: "button",
                    class: BUTTON,
                    aria_label: "{theme}",
                    title: "{theme}",
                    onclick: move |_| on_toggle_theme.call(()),
                    // The style sheet picks the icon, so it also follows Windows.
                    {icons::moon("dark:hidden")}
                    {icons::sun("hidden dark:block")}
                }
            }
        }
    }
}
