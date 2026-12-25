use dioxus::prelude::*;

use crate::i18n::t;
use crate::icons;
use crate::router::Route;

pub struct NavItem {
    pub route: Route,
    pub label_key: &'static str,
    pub icon: fn(&str) -> Element,
}

const fn item(route: Route, label_key: &'static str, icon: fn(&str) -> Element) -> NavItem {
    NavItem {
        route,
        label_key,
        icon,
    }
}

/// The screens of the course work, most used first.
pub fn nav_items() -> [NavItem; 7] {
    [
        item(Route::Home {}, "nav.home", icons::home),
        item(Route::Tasks {}, "nav.tasks", icons::checklist),
        item(Route::Schedule {}, "nav.schedule", icons::calendar),
        item(Route::Courses {}, "nav.courses", icons::book_open),
        item(Route::Grades {}, "nav.grades", icons::chart_bar),
        item(Route::Resources {}, "nav.resources", icons::folder),
        item(Route::Archive {}, "nav.archive", icons::archive),
    ]
}

/// What stays at the foot of the rail.
pub fn footer_items() -> [NavItem; 2] {
    [
        item(Route::News {}, "nav.news", icons::notes),
        item(Route::Settings {}, "nav.settings", icons::sliders),
    ]
}

/// How much waits behind an entry of the rail. Zero shows nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavCounts {
    pub tasks: usize,
    pub news: usize,
}

impl NavCounts {
    fn of(self, route: &Route) -> Option<usize> {
        let count = match route {
            Route::Tasks {} => self.tasks,
            Route::News {} => self.news,
            _ => 0,
        };
        (count > 0).then_some(count)
    }
}

/// A detail screen belongs to the entry of its list, so the rail keeps that
/// item lit while a course or a task is open.
pub fn is_active(current: &Route, target: &Route) -> bool {
    match (current, target) {
        (Route::CourseDetail { .. }, Route::Courses {})
        | (Route::TaskDetail { .. }, Route::Tasks {}) => true,
        _ => std::mem::discriminant(current) == std::mem::discriminant(target),
    }
}

#[component]
fn NavLink(
    item: Route,
    label: String,
    icon: Element,
    count: Option<usize>,
    collapsed: bool,
    active: bool,
) -> Element {
    rsx! {
        Link {
            class: if active {
                "flex h-8 shrink-0 items-center gap-2.5 rounded-[5px] bg-sidebar-accent px-2 font-semibold text-sidebar-accent-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
            } else {
                "flex h-8 shrink-0 items-center gap-2.5 rounded-[5px] px-2 text-sidebar-foreground transition-colors hover:bg-accent hover:text-sidebar-accent-foreground hover:duration-0 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
            },
            to: item,
            aria_current: if active { "page" } else { "false" },
            aria_label: collapsed.then(|| label.clone()),
            title: collapsed.then(|| label.clone()),
            {icon}
            if !collapsed {
                span { class: "truncate", "{label}" }
                if let Some(count) = count {
                    span { class: "ml-auto text-xs font-medium", "{count}" }
                }
            }
        }
    }
}

#[component]
pub fn Sidebar(collapsed: bool, current: Route, #[props(default)] counts: NavCounts) -> Element {
    // `Link` also writes `aria-current`, from the exact address, and clears ours
    // when a list becomes its detail. A new key makes a new element, where ours
    // is the only value written.
    let link = |item: NavItem| {
        rsx! {
            NavLink {
                key: "{item.label_key}-{current == item.route}",
                label: t(item.label_key),
                icon: (item.icon)(""),
                count: counts.of(&item.route),
                active: is_active(&current, &item.route),
                collapsed,
                item: item.route,
            }
        }
    };

    rsx! {
        aside {
            class: if collapsed {
                "absolute top-11 bottom-0 left-0 flex w-14 flex-col px-3 pt-2 pb-2.5"
            } else {
                "absolute top-11 bottom-0 left-0 flex w-50 flex-col px-3 pt-2 pb-2.5"
            },
            nav {
                class: "flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto p-0.5 -m-0.5",
                aria_label: t("shell.navigation"),
                for item in nav_items() {
                    {link(item)}
                }
                div { class: "flex-1" }
                for item in footer_items() {
                    {link(item)}
                }
            }
        }
    }
}
