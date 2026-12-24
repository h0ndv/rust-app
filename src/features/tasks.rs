use contracts::{TaskDto, TaskFilter};
use dioxus::prelude::*;

use crate::components::primitives::{Button, ButtonSize, ButtonVariant};
use crate::components::{EmptyNote, ErrorNote, Loading, Screen};
use crate::course::course_name;
use crate::domain::{TaskStatus, task_status};
use crate::format::{format_date_local, format_grade};
use crate::i18n::{Language, resolve_language, t};
use crate::open::open_in_app;
use crate::router::Route;
use crate::state::{spawn_future, use_app};

/// Pending goes first: overdue work is often long and mostly settled.
const GROUPS: [(TaskStatus, &str); 7] = [
    (TaskStatus::Pending, "tasks.groups.pending"),
    (TaskStatus::Overdue, "tasks.groups.overdue"),
    (TaskStatus::Submitted, "tasks.groups.submitted"),
    (TaskStatus::Graded, "tasks.groups.graded"),
    (TaskStatus::NoData, "tasks.groups.no_data"),
    (TaskStatus::Unconfirmed, "tasks.groups.unconfirmed"),
    (TaskStatus::Informational, "tasks.groups.informational"),
];

/// The questions a student asks the list. The group headings keep the exact
/// status, so `All` still tells apart what the short list does not name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskTab {
    #[default]
    ToSubmit,
    Submitted,
    Graded,
    All,
}

pub const TASK_TABS: [(TaskTab, &str); 4] = [
    (TaskTab::ToSubmit, "tasks.filters.to_submit"),
    (TaskTab::Submitted, "tasks.filters.submitted"),
    (TaskTab::Graded, "tasks.filters.graded"),
    (TaskTab::All, "tasks.filters.all"),
];

impl TaskTab {
    /// A status the domain does not recognize has no group to show it in.
    fn holds(self, task: &TaskDto) -> bool {
        let Some(status) = task_status(task.status.as_deref()) else {
            return false;
        };
        match self {
            TaskTab::ToSubmit => matches!(status, TaskStatus::Pending | TaskStatus::Overdue),
            TaskTab::Submitted => status == TaskStatus::Submitted,
            TaskTab::Graded => status == TaskStatus::Graded,
            TaskTab::All => true,
        }
    }
}

pub fn filter_tasks(tasks: &[TaskDto], tab: TaskTab) -> Vec<TaskDto> {
    tasks
        .iter()
        .filter(|task| tab.holds(task))
        .cloned()
        .collect()
}

/// Kept while the app is open, so coming back from a task finds the same list.
static TAB: GlobalSignal<TaskTab> = Signal::global(TaskTab::default);

fn active_language() -> Language {
    resolve_language(&rust_i18n::locale())
}

#[component]
fn TaskRow(
    task: TaskDto,
    language: Language,
    on_open: EventHandler<String>,
    on_detail: EventHandler<String>,
) -> Element {
    let due = format_date_local(task.due_at, language);
    let url = task.url.clone();
    let course = course_name(&task.course_name);
    let detail_id = task.id.clone();
    let detail_label = format!("{}: {}", t("taskDetail.viewDetail"), task.title);
    // The orchestrator keys assignments as `assign:<cmid>`; the list also
    // carries quizzes, and `get_task_detail` only accepts assignments.
    let detailable = task.id.starts_with("assign:");

    rsx! {
        li { class: "flex flex-wrap items-center gap-3 p-3",
            div { class: "flex min-w-0 flex-1 flex-col",
                span { class: "flex min-w-0 items-center gap-2",
                    span { class: "truncate font-medium", "{task.title}" }
                    if task.is_new {
                        span { class: "rounded bg-primary/10 px-2 py-0.5 text-xs font-medium text-primary",
                            "{t(\"common.new\")}"
                        }
                    }
                }
                span { class: "flex min-w-0 items-center gap-2 text-xs text-muted-foreground",
                    span { class: "truncate", title: course.tooltip(), "{course.short}" }
                    if let Some(section) = task.course_section.as_deref() {
                        span { class: "shrink-0 rounded border border-border px-1.5 py-0.5",
                            "{section}"
                        }
                    }
                    if let Some(shortname) = task.course_shortname.as_deref() {
                        span { class: "shrink-0 rounded border border-border px-1.5 py-0.5",
                            "{shortname}"
                        }
                    }
                }
            }
            span { class: "text-xs text-muted-foreground", "{due}" }
            if let Some(grade) = task.grade {
                span { class: "text-sm font-medium", "{format_grade(Some(grade), language)}" }
            }
            if detailable {
                Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Outline,
                    aria_label: detail_label,
                    onclick: move |_| on_detail.call(detail_id.clone()),
                    "{t(\"taskDetail.viewDetail\")}"
                }
            }
            if let Some(url) = url {
                Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Ghost,
                    class: "text-primary",
                    onclick: move |_| on_open.call(url.clone()),
                    "{t(\"common.open\")}"
                }
            }
        }
    }
}

#[component]
pub fn TasksView(
    tasks: Vec<TaskDto>,
    on_open: EventHandler<String>,
    on_detail: EventHandler<String>,
) -> Element {
    let language = active_language();

    if tasks.is_empty() {
        return rsx! {
            EmptyNote { "{t(\"tasks.empty\")}" }
        };
    }

    // Statuses the domain does not recognize have no group.
    let groups: Vec<(TaskStatus, &str, Vec<TaskDto>)> = GROUPS
        .into_iter()
        .filter_map(|(status, key)| {
            let mut items: Vec<TaskDto> = tasks
                .iter()
                .filter(|task| task_status(task.status.as_deref()) == Some(status))
                .cloned()
                .collect();
            items.sort_by_key(|task| task.due_at.unwrap_or(i64::MAX));
            (!items.is_empty()).then_some((status, key, items))
        })
        .collect();

    rsx! {
        div { class: "flex flex-col gap-6",
            for (status, key, items) in groups {
                section { key: "{status:?}", class: "flex flex-col gap-2",
                    h3 { class: "text-xs font-semibold tracking-wide text-muted-foreground uppercase",
                        "{t(key)}"
                    }
                    ul { class: "flex flex-col divide-y divide-border rounded-lg border border-border",
                        for task in items {
                            TaskRow { key: "{task.id}", task, language, on_open, on_detail }
                        }
                    }
                }
            }
        }
    }
}

/// Each filter says how many tasks it holds, once the list is loaded.
#[component]
pub fn TaskFilters(
    tasks: Option<Vec<TaskDto>>,
    active: TaskTab,
    on_change: EventHandler<TaskTab>,
) -> Element {
    let label = |tab: TaskTab, key: &str| match &tasks {
        Some(tasks) => {
            let count = tasks.iter().filter(|task| tab.holds(task)).count();
            format!("{} ({count})", t(key))
        }
        None => t(key),
    };

    rsx! {
        div { class: "flex flex-wrap gap-2", role: "group", aria_label: t("tasks.title"),
            for (value, key) in TASK_TABS {
                Button {
                    key: "{key}",
                    size: ButtonSize::Sm,
                    variant: if value == active {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Outline
                    },
                    aria_pressed: (value == active).to_string(),
                    onclick: move |_| on_change.call(value),
                    "{label(value, key)}"
                }
            }
        }
    }
}

#[component]
pub fn TasksScreen() -> Element {
    let app = use_app();
    let resource_api = app.api.clone();
    let data_version = app.data_version;

    let mut tasks = use_resource(move || {
        let _ = data_version();
        let api = resource_api.clone();
        async move { api.list_tasks(TaskFilter::All).await }
    });

    let loaded = match tasks.cloned() {
        Some(Ok(tasks)) => Some(tasks),
        _ => None,
    };
    let actions = rsx! {
        TaskFilters { tasks: loaded, active: TAB(), on_change: move |tab| *TAB.write() = tab }
    };

    let on_open = {
        let api = app.api.clone();
        let toasts = app.toasts.clone();
        move |url: String| {
            let api = api.clone();
            let toasts = toasts.clone();
            spawn_future(async move {
                open_in_app(&api, &toasts, &url).await;
            });
        }
    };

    let navigator = use_navigator();
    let on_detail = move |id: String| {
        navigator.push(Route::TaskDetail { id });
    };

    let body = match tasks.cloned() {
        Some(Ok(tasks)) => rsx! {
            TasksView { tasks: filter_tasks(&tasks, TAB()), on_open, on_detail }
        },
        Some(Err(error)) => {
            rsx! { ErrorNote { kind: error.kind, on_retry: move |_| tasks.restart() } }
        }
        None => rsx! { Loading {} },
    };

    rsx! {
        Screen { title: t("tasks.title"), subtitle: t("tasks.subtitle"), actions,
            {body}
        }
    }
}
