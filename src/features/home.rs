use contracts::{AgendaDayDto, DashboardDto, ResourceDto, ScheduleEventDto, TaskDto};
use dioxus::prelude::*;

use crate::components::{EmptyNote, ErrorNote, Loading, RowLink, Screen};
use crate::format::{format_agenda_date, format_date_local, weekdays};
use crate::i18n::{Language, resolve_language, t};
use crate::router::Route;
use crate::state::use_app;

fn agenda_has_items(dashboard: &DashboardDto) -> bool {
    dashboard
        .agenda
        .iter()
        .any(|day| !day.classes.is_empty() || !day.tasks.is_empty())
}

fn is_empty(dashboard: &DashboardDto) -> bool {
    dashboard.overdue.is_empty()
        && dashboard.due_soon.is_empty()
        && dashboard.next_classes.is_empty()
        && dashboard.new_resources.is_empty()
        && !agenda_has_items(dashboard)
}

fn active_language() -> Language {
    resolve_language(&rust_i18n::locale())
}

fn course_route(group_id: Option<&String>, focus: Option<&String>) -> Option<Route> {
    group_id.map(|group_id| Route::CourseDetail {
        group_id: group_id.clone(),
        focus: focus.cloned(),
    })
}

/// Only assignments have a detail screen; a quiz opens in its course.
pub fn task_route(task: &TaskDto) -> Option<Route> {
    if task.id.starts_with("assign:") {
        return Some(Route::TaskDetail {
            id: task.id.clone(),
        });
    }
    course_route(task.group_id.as_ref(), Some(&task.id))
}

pub fn class_route(event: &ScheduleEventDto) -> Option<Route> {
    course_route(event.group_id.as_ref(), None)
}

pub fn resource_route(resource: &ResourceDto) -> Option<Route> {
    course_route(resource.group_id.as_ref(), Some(&resource.id))
}

const LIST: &str =
    "flex flex-col divide-y divide-border overflow-hidden rounded-lg border border-border";

#[component]
fn TaskList(tasks: Vec<TaskDto>) -> Element {
    let language = active_language();

    rsx! {
        ul { class: LIST,
            for task in tasks {
                li { key: "{task.id}",
                    RowLink { route: task_route(&task), class: "flex flex-col gap-1 p-3",
                        span { class: "font-medium", "{task.title}" }
                        span { class: "text-xs text-muted-foreground",
                            "{task.course_name} · {format_date_local(task.due_at, language)}"
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn ClassList(events: Vec<ScheduleEventDto>) -> Element {
    rsx! {
        ul { class: LIST,
            for event in events {
                li { key: "{event.id}",
                    RowLink {
                        route: class_route(&event),
                        class: "flex flex-wrap items-center gap-2 p-3 text-sm",
                        span { class: "font-medium", "{event.title}" }
                        span { class: "text-muted-foreground",
                            "{event.start.as_deref().unwrap_or_default()} - {event.end.as_deref().unwrap_or_default()}"
                        }
                        if let Some(room) = event.room {
                            span { class: "text-muted-foreground", "{room}" }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn ResourceList(resources: Vec<ResourceDto>) -> Element {
    rsx! {
        ul { class: LIST,
            for resource in resources {
                li { key: "{resource.id}",
                    RowLink { route: resource_route(&resource), class: "block p-3 text-sm",
                        "{resource.title}"
                    }
                }
            }
        }
    }
}

fn agenda_label(index: usize, weekday: i64, date: &str, language: Language) -> String {
    let date = format_agenda_date(date, language);

    match index {
        0 => format!("{} · {date}", t("home.today")),
        1 => format!("{} · {date}", t("home.tomorrow")),
        _ => {
            let names = weekdays(language);
            let name = &names[(weekday.clamp(1, 7) - 1) as usize];
            format!("{name} · {date}")
        }
    }
}

#[component]
fn AgendaList(days: Vec<AgendaDayDto>) -> Element {
    let language = active_language();

    rsx! {
        div { class: "flex flex-col gap-4",
            for (index, day) in days.into_iter().enumerate() {
                if !day.classes.is_empty() || !day.tasks.is_empty() {
                    {
                        let AgendaDayDto {
                            date,
                            weekday,
                            classes,
                            tasks,
                        } = day;
                        rsx! {
                            div { key: "{date}", class: "flex flex-col gap-1",
                                h4 { class: "text-xs font-semibold tracking-wide text-muted-foreground uppercase",
                                    "{agenda_label(index, weekday, &date, language)}"
                                }
                                ul { class: LIST,
                                    for class in classes {
                                        li { key: "{class.id}",
                                            RowLink {
                                                route: class_route(&class),
                                                class: "flex flex-wrap items-center gap-2 p-2 text-sm",
                                                span { class: "text-muted-foreground",
                                                    "{class.start.as_deref().unwrap_or_default()} - {class.end.as_deref().unwrap_or_default()}"
                                                }
                                                span { class: "font-medium", "{class.title}" }
                                                if let Some(room) = class.room {
                                                    span { class: "text-xs text-muted-foreground", "{room}" }
                                                }
                                            }
                                        }
                                    }
                                    for task in tasks {
                                        li { key: "{task.id}",
                                            RowLink {
                                                route: task_route(&task),
                                                class: "flex flex-col gap-0.5 p-2 text-sm",
                                                span { class: "font-medium", "{task.title}" }
                                                span { class: "text-xs text-muted-foreground", "{task.course_name}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn HomeSections(dashboard: DashboardDto) -> Element {
    if is_empty(&dashboard) {
        return rsx! {
            EmptyNote { "{t(\"home.empty\")}" }
        };
    }

    let has_overdue = !dashboard.overdue.is_empty();
    let has_due_soon = !dashboard.due_soon.is_empty();
    let has_classes = !dashboard.next_classes.is_empty();
    let has_resources = !dashboard.new_resources.is_empty();
    let has_agenda = agenda_has_items(&dashboard);
    let agenda = dashboard.agenda;

    rsx! {
        div { class: "flex flex-col gap-8",
            if has_agenda {
                section { class: "flex flex-col gap-2",
                    h3 { class: "text-sm font-semibold", "{t(\"home.agenda\")}" }
                    AgendaList { days: agenda }
                }
            }
            if has_overdue {
                section { class: "flex flex-col gap-2",
                    h3 { class: "text-sm font-semibold", "{t(\"home.overdue\")}" }
                    TaskList { tasks: dashboard.overdue }
                }
            }
            if has_due_soon {
                section { class: "flex flex-col gap-2",
                    h3 { class: "text-sm font-semibold", "{t(\"home.dueSoon\")}" }
                    TaskList { tasks: dashboard.due_soon }
                }
            }
            if has_classes {
                section { class: "flex flex-col gap-2",
                    h3 { class: "text-sm font-semibold", "{t(\"home.nextClasses\")}" }
                    ClassList { events: dashboard.next_classes }
                }
            }
            if has_resources {
                section { class: "flex flex-col gap-2",
                    h3 { class: "text-sm font-semibold", "{t(\"home.newResources\")}" }
                    ResourceList { resources: dashboard.new_resources }
                }
            }
        }
    }
}

/// The dashboard plus the link to the full task list. It owns the `Link`
/// because the router context only exists outside the SSR tests.
#[component]
pub fn HomeView(dashboard: DashboardDto) -> Element {
    let empty = is_empty(&dashboard);

    rsx! {
        div { class: "flex flex-col gap-8",
            HomeSections { dashboard }
            if !empty {
                Link {
                    to: Route::Tasks {},
                    class: "text-sm text-primary underline-offset-4 hover:underline",
                    "{t(\"home.allTasks\")}"
                }
            }
        }
    }
}

#[component]
pub fn HomeScreen() -> Element {
    let app = use_app();
    let api = app.api.clone();
    let data_version = app.data_version;
    let mut dashboard = use_resource(move || {
        let _ = data_version();
        let api = api.clone();
        async move { api.get_dashboard().await }
    });

    let body = match dashboard.cloned() {
        Some(Ok(dashboard)) => rsx! { HomeView { dashboard } },
        Some(Err(error)) => {
            rsx! { ErrorNote { kind: error.kind, on_retry: move |_| dashboard.restart() } }
        }
        None => rsx! { Loading {} },
    };

    rsx! {
        Screen { title: t("home.title"), subtitle: t("home.subtitle"),
            {body}
        }
    }
}
