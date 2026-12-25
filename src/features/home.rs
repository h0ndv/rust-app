use contracts::{AgendaDayDto, DashboardDto, ResourceDto, ScheduleEventDto, TaskDto};
use dioxus::prelude::*;

use crate::components::{
    CARD_LIST, EmptyNote, ErrorNote, Loading, RowLink, RowText, Screen, Section,
};
use crate::course::course_name;
use crate::format::{format_agenda_date, format_date_local, weekdays};
use crate::i18n::{Language, resolve_language, t, tn};
use crate::icons;
use crate::router::Route;
use crate::state::use_app;
use crate::timetable::{merge_blocks, time_range};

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

/// A task with its course below and its date on the right.
#[component]
fn TaskRow(task: TaskDto, language: Language) -> Element {
    let course = course_name(&task.course_name);

    rsx! {
        RowLink { route: task_route(&task), class: "min-h-14",
            RowText { title: task.title, meta: course.short.clone(), meta_title: course.tooltip() }
            span { class: "shrink-0 text-xs text-secondary-foreground",
                "{format_date_local(task.due_at, language)}"
            }
        }
    }
}

#[component]
fn TaskList(tasks: Vec<TaskDto>) -> Element {
    let language = active_language();

    rsx! {
        ul { class: CARD_LIST,
            for task in tasks {
                li { key: "{task.id}", TaskRow { task, language } }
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
        div { class: CARD_LIST,
            for (id, course, tasks) in groups {
                details { key: "{id}", class: "group",
                    summary {
                        class: "-mx-6 flex min-h-11 cursor-pointer list-none items-center gap-3.5 px-6 py-2 transition-colors hover:bg-accent hover:duration-0 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none focus-visible:ring-inset [&::-webkit-details-marker]:hidden",
                        title: course.tooltip(),
                        span { class: "min-w-0 flex-1 truncate", "{course.short}" }
                        span { class: "text-xs text-secondary-foreground",
                            "{tn(\"home.overdueCount\", tasks.len() as i64)}"
                        }
                        {icons::chevron_down("text-muted-foreground group-open:rotate-180")}
                    }
                    ul { class: "flex flex-col divide-y divide-border border-t border-border pl-4",
                        for task in tasks {
                            li { key: "{task.id}",
                                RowLink { route: task_route(&task), class: "-ml-10 min-h-11 pl-10",
                                    RowText { title: task.title }
                                    span { class: "shrink-0 text-xs text-secondary-foreground",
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
            EmptyNote { "{t(\"home.nothingToSubmit\")}" }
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
        ul { class: CARD_LIST,
            for resource in resources {
                li { key: "{resource.id}",
                    RowLink { route: resource_route(&resource), class: "min-h-11",
                        RowText { title: resource.title }
                    }
                }
            }
        }
    }
}

/// `Thursday · Nov 26`.
fn day_label(day: &AgendaDayDto, language: Language) -> String {
    let names = weekdays(language);
    let name = &names[(day.weekday.clamp(1, 7) - 1) as usize];
    format!("{name} · {}", format_agenda_date(&day.date, language))
}

/// The classes of the day. The rest of the week lives in Schedule.
#[component]
fn TodayClasses(classes: Vec<ScheduleEventDto>) -> Element {
    if classes.is_empty() {
        return rsx! {
            EmptyNote { "{t(\"schedule.noClasses\")}" }
        };
    }

    let rows = merge_blocks(classes)
        .into_iter()
        .map(|class| (course_name(&class.title), class));

    rsx! {
        ul { class: CARD_LIST,
            for (course, class) in rows {
                li { key: "{class.id}",
                    RowLink { route: class_route(&class), class: "min-h-11",
                        span { class: "w-28 shrink-0 text-secondary-foreground",
                            "{time_range(&class)}"
                        }
                        span { class: "min-w-0 flex-1 truncate", title: course.tooltip(), "{course.short}" }
                        if let Some(room) = class.room {
                            span { class: "shrink-0 text-xs text-secondary-foreground", "{room}" }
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

    let language = active_language();
    let has_agenda = agenda_has_items(&dashboard);
    let today = dashboard.agenda.into_iter().next().filter(|_| has_agenda);
    let count = |items: &[TaskDto]| (!items.is_empty()).then(|| items.len().to_string());

    rsx! {
        div { class: "flex flex-col gap-7",
            Section { title: t("home.toSubmit"), note: count(&dashboard.to_submit),
                ToSubmitList { tasks: dashboard.to_submit }
            }
            if let Some(day) = today {
                Section { title: t("home.today"), note: day_label(&day, language),
                    TodayClasses { classes: day.classes }
                }
            }
            if !dashboard.overdue.is_empty() {
                Section { title: t("home.overdue"), note: count(&dashboard.overdue),
                    OverdueList { tasks: dashboard.overdue }
                }
            }
            if !dashboard.new_resources.is_empty() {
                Section { title: t("home.newResources"),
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
        div { class: "flex flex-col gap-7",
            HomeSections { dashboard }
            if !empty {
                Link {
                    to: Route::Tasks {},
                    class: "self-start text-link underline-offset-4 hover:underline",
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
