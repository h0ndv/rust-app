use contracts::{
    ActivityRow, CourseDetailDto, CourseSectionDto, FileRow, GradeComponentDto, GradeRow,
    GradeTotalDto, ScheduleRow, TopicDto,
};
use dioxus::prelude::*;

use crate::api::Api;
use crate::components::primitives::{Button, ButtonSize, ButtonVariant};
use crate::components::{EmptyNote, ErrorNote, Loading, Screen};
use crate::components::{Toast, ToastKind, ToastSink};
use crate::domain::{TASK_STATUS_KEY, TaskStatus, task_status};
use crate::format::{format_date_local, format_grade, format_number};
use crate::i18n::{Language, resolve_language, t};
use crate::open::open_in_app;
use crate::router::Route;
use crate::state::{spawn_future, use_app};

fn active_language() -> Language {
    resolve_language(&rust_i18n::locale())
}

/// The tasks of one Moodle topic. `id` is `None` for the trailing group of
/// tasks with no topic, or whose topic is not in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct TopicGroup {
    pub id: Option<String>,
    pub label: String,
    pub tasks: Vec<ActivityRow>,
}

/// Keeps the topic order and the incoming task order inside each topic; topics
/// with no task are left out.
pub fn group_tasks(topics: &[TopicDto], tasks: Vec<ActivityRow>) -> Vec<TopicGroup> {
    let mut groups: Vec<TopicGroup> = topics
        .iter()
        .map(|topic| TopicGroup {
            id: Some(topic.id.clone()),
            label: topic.name.clone(),
            tasks: Vec::new(),
        })
        .collect();
    let mut loose = Vec::new();

    for task in tasks {
        let slot = task.section_id.as_deref().and_then(|section| {
            groups
                .iter_mut()
                .find(|group| group.id.as_deref() == Some(section))
        });
        match slot {
            Some(group) => group.tasks.push(task),
            None => loose.push(task),
        }
    }

    groups.retain(|group| !group.tasks.is_empty());
    if !loose.is_empty() {
        groups.push(TopicGroup {
            id: None,
            label: t("courseDetail.otherTasks"),
            tasks: loose,
        });
    }
    groups
}

/// Each top-level component with its children, in Banner's order. A child
/// whose parent is not in the list is shown at the root rather than dropped.
pub fn component_tree(
    rows: &[GradeComponentDto],
) -> Vec<(GradeComponentDto, Vec<GradeComponentDto>)> {
    let is_parent = |id: &str| {
        rows.iter()
            .any(|row| row.parent_id.is_none() && row.id == id)
    };
    let mut tree: Vec<(GradeComponentDto, Vec<GradeComponentDto>)> = Vec::new();

    for row in rows {
        match row.parent_id.as_deref() {
            Some(parent) if is_parent(parent) => {
                if let Some((_, children)) = tree.iter_mut().find(|(node, _)| node.id == parent) {
                    children.push(row.clone());
                }
            }
            _ => tree.push((row.clone(), Vec::new())),
        }
    }
    tree
}

const DASH: &str = "—";

pub fn component_grade(row: &GradeComponentDto, language: Language) -> String {
    match (row.grade, row.grade_text.as_deref()) {
        (Some(grade), _) => format_grade(Some(grade), language),
        (None, Some(text)) => text.to_string(),
        (None, None) => DASH.into(),
    }
}

fn component_cells(row: &GradeComponentDto, language: Language) -> [String; 5] {
    let weight = row
        .weight
        .map(|weight| format!("{}%", format_number(weight, language)))
        .unwrap_or_else(|| DASH.into());
    let score = match (row.score, row.max_score) {
        (Some(score), Some(max)) => format!(
            "{} / {}",
            format_number(score, language),
            format_number(max, language)
        ),
        (Some(score), None) => format_number(score, language),
        _ => DASH.into(),
    };
    let grade = component_grade(row, language);
    let percentage = row
        .percentage
        .map(|value| format_number(value, language))
        .unwrap_or_else(|| DASH.into());
    let stage = match row.stage.as_deref() {
        Some("F") => t("courseDetail.components.stageFinal"),
        Some("M") => t("courseDetail.components.stageMidterm"),
        _ => String::new(),
    };
    [weight, score, grade, percentage, stage]
}

#[component]
fn ComponentRow(row: GradeComponentDto, child: bool, language: Language) -> Element {
    let [weight, score, grade, percentage, stage] = component_cells(&row, language);
    let title_class = if child {
        "py-2 pr-3 pl-6 text-left font-normal text-muted-foreground"
    } else {
        "py-2 pr-3 pl-3 text-left font-medium"
    };

    rsx! {
        tr { class: "border-t border-border",
            th { scope: "row", class: title_class,
                "{row.title}"
                if row.must_pass == Some(true) {
                    span { class: "ml-2 rounded bg-primary/10 px-1.5 py-0.5 text-xs text-primary",
                        "{t(\"courseDetail.components.mustPass\")}"
                    }
                }
            }
            td { class: "px-3 py-2 tabular-nums", "{weight}" }
            td { class: "px-3 py-2 tabular-nums", "{score}" }
            td { class: "px-3 py-2 font-medium tabular-nums", "{grade}" }
            td { class: "px-3 py-2 tabular-nums", "{percentage}" }
            td { class: "px-3 py-2 text-muted-foreground", "{stage}" }
        }
    }
}

const COMPONENT_COLUMNS: [&str; 6] = [
    "courseDetail.components.name",
    "courseDetail.components.weight",
    "courseDetail.components.score",
    "courseDetail.components.grade",
    "courseDetail.components.percentage",
    "courseDetail.components.stage",
];

#[component]
fn ComponentTable(caption: String, rows: Vec<GradeComponentDto>, language: Language) -> Element {
    let tree = component_tree(&rows);

    rsx! {
        div { class: "overflow-x-auto rounded-lg border border-border",
            table { class: "w-full text-sm",
                caption { class: "px-3 py-2 text-left text-xs text-muted-foreground", "{caption}" }
                thead {
                    tr { class: "text-left text-xs text-muted-foreground",
                        for key in COMPONENT_COLUMNS {
                            th { scope: "col", class: "px-3 py-2 font-medium", "{t(key)}" }
                        }
                    }
                }
                tbody {
                    for (parent, children) in tree {
                        ComponentRow { key: "{parent.id}", row: parent, child: false, language }
                        for row in children {
                            ComponentRow { key: "{row.id}", row, child: true, language }
                        }
                    }
                }
            }
        }
    }
}

/// One table per Banner course row (a lecture and its lab are two CRNs).
fn component_tables(
    sections: &[CourseSectionDto],
    components: Vec<GradeComponentDto>,
) -> Vec<(String, Vec<GradeComponentDto>)> {
    let mut tables: Vec<(String, Vec<GradeComponentDto>)> = Vec::new();
    for row in components {
        match tables.iter_mut().find(|(crn, _)| *crn == row.crn) {
            Some((_, rows)) => rows.push(row),
            None => tables.push((row.crn.clone(), vec![row])),
        }
    }

    let title = t("courseDetail.components.title");
    let several = tables.len() > 1;
    tables
        .into_iter()
        .map(|(crn, rows)| {
            let caption = if several {
                let label = sections
                    .iter()
                    .find(|section| section.banner_crn.as_deref() == Some(crn.as_str()))
                    .and_then(|section| section.section.clone())
                    .unwrap_or(crn);
                format!("{title} · {label}")
            } else {
                title.clone()
            };
            (caption, rows)
        })
        .collect()
}

#[component]
fn SectionRow(section: CourseSectionDto) -> Element {
    let label = section
        .section
        .unwrap_or_else(|| t("courseDetail.noSection"));
    // Moodle rarely says who teaches; the schedule block carries the name.
    let text = match section.teacher.filter(|teacher| !teacher.is_empty()) {
        Some(teacher) => format!("{label} · {teacher}"),
        None => label,
    };

    rsx! {
        li { class: "rounded-md border border-border px-3 py-1", "{text}" }
    }
}

fn activity_type_key(modtype: &str) -> &'static str {
    match modtype {
        "assign" => "activityTypes.assign",
        "quiz" => "activityTypes.quiz",
        "forum" => "activityTypes.forum",
        _ => "kinds.activity",
    }
}

#[component]
fn TaskRow(
    task: ActivityRow,
    focus: Option<String>,
    language: Language,
    on_detail: EventHandler<String>,
) -> Element {
    let focused = focus.as_deref() == Some(task.id.as_str());
    let class = if focused {
        "flex flex-wrap items-center gap-3 p-3 text-sm bg-primary/5"
    } else {
        "flex flex-wrap items-center gap-3 p-3 text-sm"
    };
    let status = task_status(task.status.as_deref()).unwrap_or(TaskStatus::NoData);
    let status = t(TASK_STATUS_KEY[status as usize]);
    let due = format_date_local(task.due_at, language);
    let kind = t(activity_type_key(&task.modtype));
    let detail_id = task.id.clone();
    let detail_label = format!("{}: {}", t("taskDetail.viewDetail"), task.name);

    rsx! {
        li {
            id: "focus-{task.id}",
            aria_current: focused.then_some("true"),
            class,
            span { class: "rounded border border-border px-1.5 py-0.5 text-xs text-muted-foreground",
                "{kind}"
            }
            span { class: "min-w-0 flex-1 truncate", "{task.name}" }
            if task.acknowledged_at.is_none() {
                span { class: "rounded bg-primary/10 px-2 py-0.5 text-xs font-medium text-primary",
                    "{t(\"common.new\")}"
                }
            }
            span { class: "text-xs text-muted-foreground", "{status}" }
            span { class: "text-xs text-muted-foreground", "{due}" }
            // Only assignments have a detail screen; a quiz or forum row would
            // land on the assign-only `get_task_detail` guard.
            if task.modtype == "assign" {
                Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Outline,
                    aria_label: detail_label,
                    onclick: move |_| on_detail.call(detail_id.clone()),
                    "{t(\"taskDetail.viewDetail\")}"
                }
            }
        }
    }
}

#[component]
fn TopicTasks(
    topic: TopicGroup,
    focus: Option<String>,
    language: Language,
    on_detail: EventHandler<String>,
) -> Element {
    let heading = format!("topic-{}", topic.id.as_deref().unwrap_or("other"));

    rsx! {
        section { class: "flex flex-col gap-1", aria_labelledby: "{heading}",
            h4 { id: "{heading}", class: "text-xs font-medium text-muted-foreground",
                "{topic.label}"
            }
            ul { class: "flex flex-col divide-y divide-border rounded-lg border border-border",
                for task in topic.tasks {
                    TaskRow {
                        key: "{task.id}",
                        task,
                        focus: focus.clone(),
                        language,
                        on_detail,
                    }
                }
            }
        }
    }
}

/// PDFs and images open in a viewer; other types only offer "Open".
pub fn previewable(mimetype: Option<&str>) -> bool {
    matches!(mimetype, Some(kind) if kind == "application/pdf" || kind.starts_with("image/"))
}

/// A downloaded copy opens with the system viewer; anything else, or a copy
/// deleted by hand, opens in the authenticated in-app window. Returns `false`
/// when the local copy was missing, so the caller can reload the detail.
pub async fn preview_file(api: &Api, toasts: &dyn ToastSink, file: &FileRow) -> bool {
    if file.local_path.is_some() {
        match api.open_downloaded(&file.id).await {
            Ok(()) => return true,
            Err(error) => {
                toasts.push(Toast::new(ToastKind::Error, t(error.key())));
                open_in_app(api, toasts, &file.url).await;
                return false;
            }
        }
    }
    open_in_app(api, toasts, &file.url).await;
    true
}

#[component]
fn ResourceRow(
    resource: FileRow,
    focus: Option<String>,
    on_open: EventHandler<String>,
    on_preview: EventHandler<FileRow>,
) -> Element {
    let focused = focus.as_deref() == Some(resource.id.as_str());
    let class = if focused {
        "flex flex-wrap items-center gap-3 p-3 text-sm bg-primary/5"
    } else {
        "flex flex-wrap items-center gap-3 p-3 text-sm"
    };
    let url = resource.url.clone();
    let preview = previewable(resource.mimetype.as_deref()).then(|| resource.clone());
    let preview_label = format!("{} {}", t("courseDetail.preview"), resource.name);

    rsx! {
        li {
            id: "focus-{resource.id}",
            aria_current: focused.then_some("true"),
            class,
            span { class: "min-w-0 flex-1 truncate", "{resource.name}" }
            if let Some(file) = preview {
                Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Ghost,
                    aria_label: preview_label,
                    onclick: move |_| on_preview.call(file.clone()),
                    "{t(\"courseDetail.preview\")}"
                }
            }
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

#[component]
fn GradeEntry(grade: GradeRow, language: Language) -> Element {
    rsx! {
        li { class: "flex items-center gap-3 p-3 text-sm",
            span { class: "min-w-0 flex-1 truncate", "{grade.name}" }
            span { class: "text-xs text-muted-foreground uppercase", "{grade.source}" }
            span { class: "font-medium", "{format_grade(grade.grade, language)}" }
        }
    }
}

fn total_label(source: &str) -> String {
    match source {
        "banner" => t("grades.official"),
        "moodle" => t("grades.moodleTotal"),
        _ => source.to_string(),
    }
}

/// Banner and Moodle stay apart: each total is shown as sent, never combined.
fn total_value(total: &GradeTotalDto, language: Language) -> String {
    match total.max_total {
        Some(max) => format!(
            "{} / {}",
            format_grade(total.total, language),
            format_grade(Some(max), language)
        ),
        None => format_grade(total.total, language),
    }
}

#[component]
fn ScheduleEntry(block: ScheduleRow) -> Element {
    let title = if block.title.is_empty() {
        t("schedule.classFallback")
    } else {
        block.title
    };
    let start = block.start_time.unwrap_or_default();
    let end = block.end_time.unwrap_or_default();
    let room = block.room.unwrap_or_else(|| t("courseDetail.noRoom"));

    rsx! {
        li { class: "p-3 text-sm", "{title} · {start} - {end} · {room}" }
    }
}

#[component]
pub fn CourseDetailView(
    detail: CourseDetailDto,
    #[props(default)] focus: Option<String>,
    on_open: EventHandler<String>,
    on_detail: EventHandler<String>,
    #[props(default)] on_preview: EventHandler<FileRow>,
) -> Element {
    let language = active_language();

    // The effect tracks both values: rows that arrive with a new detail are
    // scrolled once they exist in the DOM.
    use_effect(use_reactive((&detail, &focus), |(_, focus)| {
        scroll_to_focus(focus.as_deref());
    }));

    let CourseDetailDto {
        group,
        topics,
        tasks,
        resources,
        grades,
        totals,
        components,
        schedule,
    } = detail;
    let tables = component_tables(&group.sections, components);

    rsx! {
        div { class: "flex flex-col gap-8",
            section { class: "flex flex-col gap-2",
                h3 { class: "text-sm font-semibold", "{t(\"courseDetail.sections\")}" }
                ul { class: "flex flex-wrap gap-2 text-sm",
                    for section in group.sections {
                        SectionRow { key: "{section.id}", section }
                    }
                }
            }

            section { class: "flex flex-col gap-2",
                h3 { class: "text-sm font-semibold", "{t(\"courseDetail.components.title\")}" }
                if tables.is_empty() {
                    EmptyNote { "{t(\"courseDetail.components.empty\")}" }
                } else {
                    for (caption, rows) in tables {
                        ComponentTable { key: "{caption}", caption, rows, language }
                    }
                }
            }

            section { class: "flex flex-col gap-2",
                h3 { class: "text-sm font-semibold", "{t(\"courseDetail.tasks\")}" }
                if tasks.is_empty() {
                    EmptyNote { "{t(\"courseDetail.noTasks\")}" }
                } else {
                    for topic in group_tasks(&topics, tasks) {
                        TopicTasks {
                            key: "{topic.id.clone().unwrap_or_default()}",
                            topic,
                            focus: focus.clone(),
                            language,
                            on_detail,
                        }
                    }
                }
            }

            section { class: "flex flex-col gap-2",
                h3 { class: "text-sm font-semibold", "{t(\"courseDetail.resources\")}" }
                if resources.is_empty() {
                    EmptyNote { "{t(\"courseDetail.noResources\")}" }
                } else {
                    ul { class: "flex flex-col divide-y divide-border rounded-lg border border-border",
                        for resource in resources {
                            ResourceRow {
                                key: "{resource.id}",
                                resource,
                                focus: focus.clone(),
                                on_open,
                                on_preview,
                            }
                        }
                    }
                }
            }

            section { class: "flex flex-col gap-2",
                h3 { class: "text-sm font-semibold", "{t(\"courseDetail.grades\")}" }
                if totals.is_empty() && grades.is_empty() {
                    EmptyNote { "{t(\"courseDetail.noGrades\")}" }
                } else {
                    if !totals.is_empty() {
                        dl { class: "flex flex-wrap gap-6 rounded-lg border border-border px-3 py-3 text-sm",
                            for total in totals {
                                div { key: "{total.source}", class: "flex flex-col gap-1",
                                    dt { class: "text-xs text-muted-foreground",
                                        "{total_label(&total.source)}"
                                    }
                                    dd { class: "font-medium tabular-nums",
                                        "{total_value(&total, language)}"
                                    }
                                }
                            }
                        }
                    }
                    if !grades.is_empty() {
                        ul { class: "flex flex-col divide-y divide-border rounded-lg border border-border",
                            for grade in grades {
                                GradeEntry { key: "{grade.id}", grade, language }
                            }
                        }
                    }
                }
            }

            section { class: "flex flex-col gap-2",
                h3 { class: "text-sm font-semibold", "{t(\"courseDetail.schedule\")}" }
                if schedule.is_empty() {
                    EmptyNote { "{t(\"courseDetail.noSchedule\")}" }
                } else {
                    ul { class: "flex flex-col divide-y divide-border rounded-lg border border-border",
                        for block in schedule {
                            ScheduleEntry { key: "{block.id}", block }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn CourseDetailScreen(group_id: String, focus: Option<String>) -> Element {
    let app = use_app();
    let navigator = use_navigator();
    let api = app.api.clone();
    let resource_api = api.clone();
    let data_version = app.data_version;
    let current_group = group_id.clone();
    let mut course = use_resource(use_reactive((&current_group,), move |(group_id,)| {
        let _ = data_version();
        let api = resource_api.clone();
        async move { api.get_course(&group_id).await }
    }));

    let state = course.cloned();
    let title = match &state {
        Some(Ok(detail)) => detail.group.name.clone(),
        _ => t("courseDetail.fallback"),
    };
    let subtitle = match &state {
        Some(Ok(detail)) => Some(detail.group.code.clone()),
        _ => None,
    };

    let actions = rsx! {
        Button {
            size: ButtonSize::Sm,
            variant: ButtonVariant::Ghost,
            class: "text-primary",
            onclick: move |_| navigator.go_back(),
            "{t(\"courseDetail.back\")}"
        }
    };

    let on_open = {
        let api = api.clone();
        let toasts = app.toasts.clone();
        move |url: String| {
            let api = api.clone();
            let toasts = toasts.clone();
            spawn_future(async move {
                open_in_app(&api, &toasts, &url).await;
            });
        }
    };

    let on_preview = {
        let api = api.clone();
        let toasts = app.toasts.clone();
        let mut data_version = app.data_version;
        move |file: FileRow| {
            let api = api.clone();
            let toasts = toasts.clone();
            spawn_future(async move {
                if !preview_file(&api, &toasts, &file).await {
                    let next = (*data_version.peek()).wrapping_add(1);
                    data_version.set(next);
                }
            });
        }
    };

    let on_detail = move |id: String| {
        navigator.push(Route::TaskDetail { id });
    };

    let body = match state {
        Some(Ok(detail)) => rsx! {
            CourseDetailView { detail, focus, on_open, on_detail, on_preview }
        },
        Some(Err(error)) => {
            rsx! { ErrorNote { kind: error.kind, on_retry: move |_| course.restart() } }
        }
        None => rsx! { Loading {} },
    };

    rsx! {
        Screen { title, subtitle, actions,
            {body}
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn scroll_to_focus(focus: Option<&str>) {
    let Some(focus) = focus else {
        return;
    };
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(element) = document.get_element_by_id(&format!("focus-{focus}")) else {
        return;
    };

    let options = web_sys::ScrollIntoViewOptions::new();
    options.set_block(web_sys::ScrollLogicalPosition::Center);
    element.scroll_into_view_with_scroll_into_view_options(&options);
}

#[cfg(not(target_arch = "wasm32"))]
fn scroll_to_focus(_focus: Option<&str>) {}
