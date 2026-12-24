use contracts::{AgendaDayDto, DashboardDto, ResourceDto, ScheduleEventDto, TaskDto};
use dioxus::prelude::*;

use crate::components::{EmptyNote, ErrorNote, Loading, RowLink, Screen};
use crate::course::course_name;
use crate::format::{format_agenda_date, format_date_local, weekdays};
use crate::i18n::{Language, resolve_language, t, tn};
use crate::router::Route;
use crate::state::use_app;

/// Rows of "To hand in" before the rest is left to the task list.
const TO_SUBMIT_ROWS: usize = 8;

/// Overdue tasks up to this many are listed; more are folded by course, so
/// old work does not push the rest of the screen away.
const OVERDUE_ROWS: usize = 5;

fn agenda_has_items(dashboard: &DashboardDto) -> bool {
    dashboard
        .agenda
        .iter()
        .any(|day| !day.classes.is_empty() || !day.tasks.is_empty())
}

fn is_empty(dashboard: &DashboardDto) -> bool {
    dashboard.overdue.is_empty()
        && dashboard.to_submit.is_empty()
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
fn TaskPlace(task: TaskDto, language: Language) -> Element {
    let course = course_name(&task.course_name);

    rsx! {
        span { class: "text-xs text-muted-foreground", title: course.tooltip(),
            "{course.short} · {format_date_local(task.due_at, language)}"
        }
    }
}

#[component]
fn TaskList(tasks: Vec<TaskDto>) -> Element {
    let language = active_language();

    rsx! {
        ul { class: LIST,
            for task in tasks {
                li { key: "{task.id}",
                    RowLink { route: task_route(&task), class: "flex flex-col gap-1 p-3",
                        span { class: "font-medium", "{task.title}" }
                        TaskPlace { task, language }
                    }
                }
            }
        }
    }
}

/// Overdue tasks of each course, in the order the courses first appear.
fn by_course(tasks: Vec<TaskDto>) -> Vec<(String, Vec<TaskDto>)> {
    let mut groups: Vec<(String, Vec<TaskDto>)> = Vec::new();
    for task in tasks {
        let key = task
            .group_id
            .clone()
            .unwrap_or_else(|| task.course_name.clone());
        match groups.iter_mut().find(|(id, _)| *id == key) {
            Some((_, items)) => items.push(task),
            None => groups.push((key, vec![task])),
        }
    }
    groups
}

#[component]
fn OverdueList(tasks: Vec<TaskDto>) -> Element {
    let language = active_language();

    if tasks.len() <= OVERDUE_ROWS {
        return rsx! {
            TaskList { tasks }
        };
    }

    let groups = by_course(tasks)
        .into_iter()
        .map(|(id, tasks)| (id, course_name(&tasks[0].course_name), tasks));

    rsx! {
        div { class: LIST,
            for (id, course, tasks) in groups {
                details { key: "{id}",
                    summary {
                        class: "cursor-pointer p-3 text-sm transition-colors hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none focus-visible:ring-inset",
                        title: course.tooltip(),
                        span { class: "font-medium", "{course.short}" }
                        span { class: "ml-2 text-xs text-muted-foreground",
                            "{tn(\"home.overdueCount\", tasks.len() as i64)}"
                        }
                    }
                    ul { class: "flex flex-col divide-y divide-border border-t border-border",
                        for task in tasks {
                            li { key: "{task.id}",
                                RowLink {
                                    route: task_route(&task),
                                    class: "flex flex-wrap items-baseline justify-between gap-2 p-3 pl-7 text-sm",
                                    span { "{task.title}" }
                                    span { class: "text-xs text-muted-foreground",
                                        "{format_date_local(task.due_at, language)}"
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
fn ToSubmitList(tasks: Vec<TaskDto>) -> Element {
    if tasks.is_empty() {
        return rsx! {
            p { class: "text-sm text-muted-foreground", "{t(\"home.nothingToSubmit\")}" }
        };
    }

    let hidden = tasks.len().saturating_sub(TO_SUBMIT_ROWS);
    let tasks: Vec<TaskDto> = tasks.into_iter().take(TO_SUBMIT_ROWS).collect();

    rsx! {
        TaskList { tasks }
        if hidden > 0 {
            p { class: "text-xs text-muted-foreground", "{tn(\"home.moreToSubmit\", hidden as i64)}" }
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
                                                span {
                                                    class: "font-medium",
                                                    title: course_name(&class.title).tooltip(),
                                                    "{course_name(&class.title).short}"
                                                }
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
                                                span {
                                                    class: "text-xs text-muted-foreground",
                                                    title: course_name(&task.course_name).tooltip(),
                                                    "{course_name(&task.course_name).short}"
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
}

#[component]
pub fn HomeSections(dashboard: DashboardDto) -> Element {
    if is_empty(&dashboard) {
        return rsx! {
            EmptyNote { "{t(\"home.empty\")}" }
        };
    }

    let has_overdue = !dashboard.overdue.is_empty();
    let has_resources = !dashboard.new_resources.is_empty();
    let has_agenda = agenda_has_items(&dashboard);
    let agenda = dashboard.agenda;

    rsx! {
        div { class: "flex flex-col gap-8",
            section { class: "flex flex-col gap-2",
                h3 { class: "text-sm font-semibold", "{t(\"home.toSubmit\")}" }
                ToSubmitList { tasks: dashboard.to_submit }
            }
            if has_overdue {
                section { class: "flex flex-col gap-2",
                    h3 { class: "text-sm font-semibold", "{t(\"home.overdue\")}" }
                    OverdueList { tasks: dashboard.overdue }
                }
            }
            if has_agenda {
                section { class: "flex flex-col gap-2",
                    h3 { class: "text-sm font-semibold", "{t(\"home.agenda\")}" }
                    AgendaList { days: agenda }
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
