use contracts::{TaskDto, TaskFilter};
use dioxus::prelude::*;

use crate::components::{
    Badge, CARD_LIST, EmptyNote, ErrorNote, Loading, RowLink, RowText, Screen, Section, TabBar,
    TabItem,
};
use crate::course::course_name;
use crate::domain::{TaskStatus, task_status};
use crate::features::home::task_route;
use crate::format::{format_date_local, format_grade};
use crate::i18n::{Language, resolve_language, t};
use crate::state::use_app;

/// Pending goes first: overdue work is often long and mostly settled.
pub(crate) const GROUPS: [(TaskStatus, &str); 7] = [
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

/// The whole row opens the task: its detail, or its course when it is a quiz.
#[component]
fn TaskRow(task: TaskDto, language: Language) -> Element {
    let course = course_name(&task.course_name);
    let meta = match task.course_section.as_deref() {
        Some(section) => format!("{} · {section}", course.short),
        None => course.short.clone(),
    };

    rsx! {
        li {
            RowLink { route: task_route(&task), class: "min-h-14",
                RowText { title: task.title, meta, meta_title: course.tooltip() }
                if task.is_new {
                    Badge { "{t(\"common.new\")}" }
                }
                span { class: "shrink-0 text-xs text-secondary-foreground",
                    "{format_date_local(task.due_at, language)}"
                }
                if let Some(grade) = task.grade {
                    span { class: "shrink-0 font-semibold",
                        "{format_grade(Some(grade), language)}"
                    }
                }
            }
        }
    }
}

#[component]
pub fn TasksView(tasks: Vec<TaskDto>) -> Element {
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
        div { class: "flex flex-col gap-7",
            for (status, key, items) in groups {
                Section { key: "{status:?}", title: t(key), note: items.len().to_string(),
                    ul { class: CARD_LIST,
                        for task in items {
                            TaskRow { key: "{task.id}", task, language }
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
    let items = TASK_TABS
        .into_iter()
        .map(|(value, key)| TabItem {
            value,
            label: t(key),
            count: tasks
                .as_ref()
                .map(|tasks| tasks.iter().filter(|task| value.holds(task)).count()),
        })
        .collect::<Vec<_>>();

    rsx! {
        TabBar { items, active, aria_label: t("tasks.title"), on_change }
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
    let body = match tasks.cloned() {
        Some(Ok(tasks)) => rsx! {
            TasksView { tasks: filter_tasks(&tasks, TAB()) }
        },
        Some(Err(error)) => {
            rsx! { ErrorNote { kind: error.kind, on_retry: move |_| tasks.restart() } }
        }
        None => rsx! { Loading {} },
    };

    rsx! {
        Screen { title: t("tasks.title"), subtitle: t("tasks.subtitle"),
            TaskFilters { tasks: loaded, active: TAB(), on_change: move |tab| *TAB.write() = tab }
            {body}
        }
    }
}
