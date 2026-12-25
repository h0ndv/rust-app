use contracts::{
    ActivityRow, CourseDetailDto, CourseSectionDto, FileRow, GradeComponentDto, GradeRow,
    GradeTotalDto, ResourceDto, ScheduleEventDto, ScheduleRow, TopicDto,
};
use dioxus::prelude::*;

use crate::components::primitives::{Button, ButtonSize, ButtonVariant, TabBar, TabItem};
use crate::components::row_link::has_router;
use crate::components::screen::CRUMB;
use crate::components::{
    Badge, CARD, CARD_LIST, EmptyNote, ErrorNote, GradeTable, Loading, OpenRow, PageHeader,
    RowLink, RowText, Section,
};
use crate::domain::{TaskStatus, activity_type_key, task_status};
use crate::features::courses::course_line;
use crate::features::resources::{
    DownloadState, FileActions, ResourceRow, state_of, use_file_actions,
};
use crate::features::tasks::GROUPS;
use crate::format::{format_date_local, format_grade, format_size, format_total, weekdays};
use crate::i18n::{Language, resolve_language, t, tn};
use crate::icons;
use crate::router::Route;
use crate::state::use_app;
use crate::text::natural_cmp;
use crate::timetable::{merge_blocks, time_range};

fn active_language() -> Language {
    resolve_language(&rust_i18n::locale())
}

/// The activities of one Moodle topic. `id` is `None` for the trailing group of
/// those with no topic, or whose topic is not in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct TopicGroup {
    pub id: Option<String>,
    pub label: String,
    pub items: Vec<ActivityRow>,
}

/// Keeps the topic order and the incoming order inside each topic; empty topics
/// are left out.
pub fn group_topics(topics: &[TopicDto], activities: Vec<ActivityRow>) -> Vec<TopicGroup> {
    let mut groups: Vec<TopicGroup> = topics
        .iter()
        .map(|topic| TopicGroup {
            id: Some(topic.id.clone()),
            label: topic.name.clone(),
            items: Vec::new(),
        })
        .collect();
    let mut loose = Vec::new();

    for activity in activities {
        let slot = activity.section_id.as_deref().and_then(|section| {
            groups
                .iter_mut()
                .find(|group| group.id.as_deref() == Some(section))
        });
        match slot {
            Some(group) => group.items.push(activity),
            None => loose.push(activity),
        }
    }

    groups.retain(|group| !group.items.is_empty());
    if !loose.is_empty() {
        groups.push(TopicGroup {
            id: None,
            label: t("courseDetail.otherContents"),
            items: loose,
        });
    }
    groups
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

/// The parts of a course. One at a time: together they are several screens long.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CourseTab {
    #[default]
    Tasks,
    Contents,
    Resources,
    Grades,
    Schedule,
}

/// Work with a due date and a grade; the rest is material of the course page.
fn is_task(activity: &ActivityRow) -> bool {
    matches!(activity.modtype.as_str(), "assign" | "quiz")
}

/// The tab that holds the row a link points to.
pub fn focus_tab(detail: &CourseDetailDto, focus: Option<&str>) -> CourseTab {
    let Some(focus) = focus else {
        return CourseTab::default();
    };

    if detail.resources.iter().any(|file| file.id == focus) {
        return CourseTab::Resources;
    }
    match detail.tasks.iter().find(|activity| activity.id == focus) {
        Some(activity) if !is_task(activity) => CourseTab::Contents,
        _ => CourseTab::Tasks,
    }
}

/// An assignment opens its detail. Everything else only exists on Moodle.
#[component]
fn ActivityLine(
    activity: ActivityRow,
    focused: bool,
    language: Language,
    on_open: EventHandler<String>,
) -> Element {
    let kind = t(activity_type_key(&activity.modtype));
    let is_new = activity.acknowledged_at.is_none();
    let due = (is_task(&activity) || activity.due_at.is_some())
        .then(|| format_date_local(activity.due_at, language));
    let route = (activity.modtype == "assign").then(|| Route::TaskDetail {
        id: activity.id.clone(),
    });
    let content = rsx! {
        RowText { title: activity.name, meta: kind }
        if is_new {
            Badge { "{t(\"common.new\")}" }
        }
        if let Some(due) = due {
            span { class: "shrink-0 text-xs text-secondary-foreground", "{due}" }
        }
    };

    rsx! {
        li {
            id: "focus-{activity.id}",
            aria_current: focused.then_some("true"),
            class: if focused { "-mx-6 bg-link/10 px-6" },
            if route.is_some() {
                RowLink { route, class: "min-h-14", {content} }
            } else {
                OpenRow { url: activity.url, class: "min-h-14", on_open, {content} }
            }
        }
    }
}

/// Tasks grouped by what is left to do, like the Tasks screen.
#[component]
fn CourseTasks(
    tasks: Vec<ActivityRow>,
    focus: Option<String>,
    language: Language,
    on_open: EventHandler<String>,
) -> Element {
    if tasks.is_empty() {
        return rsx! {
            EmptyNote { "{t(\"courseDetail.noTasks\")}" }
        };
    }

    let groups = GROUPS
        .into_iter()
        .filter_map(|(status, key)| {
            let mut items: Vec<ActivityRow> = tasks
                .iter()
                .filter(|task| {
                    task_status(task.status.as_deref()).unwrap_or(TaskStatus::NoData) == status
                })
                .cloned()
                .collect();
            items.sort_by_key(|task| task.due_at.unwrap_or(i64::MAX));
            (!items.is_empty()).then_some((key, items))
        })
        .collect::<Vec<_>>();

    rsx! {
        for (key, items) in groups {
            Section { key: "{key}", title: t(key), note: items.len().to_string(),
                ul { class: CARD_LIST,
                    for activity in items {
                        ActivityLine {
                            key: "{activity.id}",
                            focused: focus.as_deref() == Some(activity.id.as_str()),
                            activity,
                            language,
                            on_open,
                        }
                    }
                }
            }
        }
    }
}

/// The course page as Moodle orders it, without the graded work.
#[component]
fn CourseContents(
    topics: Vec<TopicDto>,
    contents: Vec<ActivityRow>,
    focus: Option<String>,
    language: Language,
    on_open: EventHandler<String>,
) -> Element {
    if contents.is_empty() {
        return rsx! {
            EmptyNote { "{t(\"courseDetail.noContents\")}" }
        };
    }

    rsx! {
        for topic in group_topics(&topics, contents) {
            Section {
                key: "{topic.id.clone().unwrap_or_default()}",
                title: topic.label,
                note: topic.items.len().to_string(),
                ul { class: CARD_LIST,
                    for activity in topic.items {
                        ActivityLine {
                            key: "{activity.id}",
                            focused: focus.as_deref() == Some(activity.id.as_str()),
                            activity,
                            language,
                            on_open,
                        }
                    }
                }
            }
        }
    }
}

fn resource(file: FileRow) -> ResourceDto {
    ResourceDto {
        id: file.id,
        title: file.name,
        kind: "file".into(),
        mimetype: file.mimetype,
        size: file.size,
        url: file.url,
        downloaded: file.local_path.is_some(),
        ..Default::default()
    }
}

/// The files that "Download all" would add to the queue.
pub fn missing_files(files: &[FileRow], states: &[(String, DownloadState)]) -> Vec<String> {
    files
        .iter()
        .filter(|file| file.local_path.is_none() && !state_of(states, &file.id).is_pending())
        .map(|file| file.id.clone())
        .collect()
}

#[component]
fn CourseFiles(
    mut files: Vec<FileRow>,
    states: Vec<(String, DownloadState)>,
    focus: Option<String>,
    language: Language,
    on_open: EventHandler<String>,
    on_open_file: EventHandler<String>,
    on_download: EventHandler<String>,
) -> Element {
    if files.is_empty() {
        return rsx! {
            EmptyNote { "{t(\"courseDetail.noResources\")}" }
        };
    }

    files.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    let missing = missing_files(&files, &states);
    let size = files.iter().filter_map(|file| file.size).sum::<i64>();
    let summary = [
        tn("resources.count", files.len() as i64),
        format_size((size > 0).then_some(size), language),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");

    rsx! {
        section { class: "flex flex-col gap-3",
            div { class: "flex min-h-6 items-center justify-between gap-4",
                span { class: "text-secondary-foreground", "{summary}" }
                if !missing.is_empty() {
                    Button {
                        size: ButtonSize::Sm,
                        variant: ButtonVariant::Quiet,
                        onclick: move |_| {
                            for id in &missing {
                                on_download.call(id.clone());
                            }
                        },
                        "{t(\"courseDetail.downloadAll\")}"
                    }
                }
            }
            ul { class: CARD_LIST,
                for file in files {
                    ResourceRow {
                        key: "{file.id}",
                        focused: focus.as_deref() == Some(file.id.as_str()),
                        state: state_of(&states, &file.id),
                        resource: resource(file),
                        language,
                        on_open,
                        on_open_file,
                        on_download,
                    }
                }
            }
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

#[component]
fn GradeEntry(label: String, #[props(default)] meta: Option<String>, value: String) -> Element {
    rsx! {
        li { class: "flex min-h-11 items-center gap-3.5 py-2",
            span { class: "min-w-0 flex-1 truncate", title: "{label}", "{label}" }
            if let Some(meta) = meta {
                span { class: "text-xs text-muted-foreground capitalize", "{meta}" }
            }
            span { class: "font-semibold", "{value}" }
        }
    }
}

#[component]
fn CourseGrades(
    sections: Vec<CourseSectionDto>,
    components: Vec<GradeComponentDto>,
    totals: Vec<GradeTotalDto>,
    grades: Vec<GradeRow>,
    language: Language,
) -> Element {
    // An unpublished grade adds nothing to the official total above it.
    let grades = grades
        .into_iter()
        .filter(|row| row.grade.is_some())
        .collect::<Vec<_>>();
    if components.is_empty() && totals.is_empty() && grades.is_empty() {
        return rsx! {
            EmptyNote { "{t(\"courseDetail.noGrades\")}" }
        };
    }

    rsx! {
        if !totals.is_empty() {
            ul { class: CARD_LIST,
                for total in totals {
                    GradeEntry {
                        key: "{total.source}-{total.course}",
                        label: total_label(&total.source),
                        value: format_total(&total, language),
                    }
                }
            }
        }
        for (caption, rows) in component_tables(&sections, components) {
            Section { key: "{caption}", title: caption.clone(),
                div { class: CARD,
                    GradeTable { rows, label: caption, score: true, language }
                }
            }
        }
        if !grades.is_empty() {
            Section { title: t("courseDetail.grades"),
                ul { class: CARD_LIST,
                    for grade in grades {
                        GradeEntry {
                            key: "{grade.id}",
                            label: grade.name,
                            meta: grade.source,
                            value: format_grade(grade.grade, language),
                        }
                    }
                }
            }
        }
    }
}

fn class_block(block: ScheduleRow) -> ScheduleEventDto {
    ScheduleEventDto {
        id: block.id,
        title: block.title,
        day: block.day_of_week,
        start: block.start_time,
        end: block.end_time,
        room: block.room,
        building: block.building,
        instructor: block.instructor,
        ..Default::default()
    }
}

#[component]
fn CourseSchedule(schedule: Vec<ScheduleRow>, language: Language) -> Element {
    if schedule.is_empty() {
        return rsx! {
            EmptyNote { "{t(\"courseDetail.noSchedule\")}" }
        };
    }

    let days = weekdays(language);
    let classes = merge_blocks(schedule.into_iter().map(class_block).collect())
        .into_iter()
        .map(|class| {
            let day = class
                .day
                .and_then(|day| days.get(usize::try_from(day).ok()?.checked_sub(1)?))
                .cloned()
                .unwrap_or_else(|| t("schedule.classFallback"));
            let place = class
                .room
                .clone()
                .unwrap_or_else(|| t("courseDetail.noRoom"));
            let meta = match class.instructor.as_deref().filter(|name| !name.is_empty()) {
                Some(teacher) => format!("{place} · {teacher}"),
                None => place,
            };
            (day, meta, class)
        })
        .collect::<Vec<_>>();

    rsx! {
        ul { class: CARD_LIST,
            for (day, meta, class) in classes {
                li { key: "{class.id}", class: "flex min-h-14 items-center gap-3.5 py-2",
                    RowText { title: day, meta }
                    span { class: "shrink-0 text-secondary-foreground", "{time_range(&class)}" }
                }
            }
        }
    }
}

#[component]
pub fn CourseDetailView(
    detail: CourseDetailDto,
    #[props(default)] focus: Option<String>,
    #[props(default)] tab: CourseTab,
    #[props(default)] states: Vec<(String, DownloadState)>,
    on_tab: EventHandler<CourseTab>,
    on_open: EventHandler<String>,
    on_open_file: EventHandler<String>,
    on_download: EventHandler<String>,
) -> Element {
    let language = active_language();

    // Only a new target scrolls: the detail also changes when a download ends,
    // and that must not move the page.
    use_effect(use_reactive(
        (&detail.group.id, &focus, &tab),
        |(_, focus, _)| scroll_to_focus(focus.as_deref()),
    ));

    let line = course_line(&detail.group);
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
    let (tasks, contents): (Vec<_>, Vec<_>) = tasks.into_iter().partition(is_task);
    let tabs = [
        (CourseTab::Tasks, "courseDetail.tasks", Some(tasks.len())),
        (
            CourseTab::Contents,
            "courseDetail.contents",
            Some(contents.len()),
        ),
        (
            CourseTab::Resources,
            "courseDetail.resources",
            Some(resources.len()),
        ),
        (CourseTab::Grades, "courseDetail.grades", None),
        (CourseTab::Schedule, "courseDetail.schedule", None),
    ]
    .into_iter()
    .map(|(value, key, count)| TabItem {
        value,
        label: t(key),
        count,
    })
    .collect::<Vec<_>>();

    rsx! {
        div { class: "flex flex-col gap-7",
            PageHeader { title: group.name.clone(), subtitle: line, crumbs: crumbs() }
            TabBar {
                items: tabs,
                active: tab,
                aria_label: t("courseDetail.parts"),
                on_change: on_tab,
            }
            match tab {
                CourseTab::Tasks => rsx! {
                    CourseTasks { tasks, focus, language, on_open }
                },
                CourseTab::Contents => rsx! {
                    CourseContents { topics, contents, focus, language, on_open }
                },
                CourseTab::Resources => rsx! {
                    CourseFiles {
                        files: resources,
                        states,
                        focus,
                        language,
                        on_open,
                        on_open_file,
                        on_download,
                    }
                },
                CourseTab::Grades => rsx! {
                    CourseGrades { sections: group.sections, components, totals, grades, language }
                },
                CourseTab::Schedule => rsx! {
                    CourseSchedule { schedule, language }
                },
            }
        }
    }
}

/// The way back to the list. The name of the course is the title below it.
fn crumbs() -> Element {
    rsx! {
        nav { class: "flex text-xs text-muted-foreground", aria_label: t("taskDetail.breadcrumb"),
            if has_router() {
                Link {
                    to: Route::Courses {},
                    class: "-ml-1 inline-flex items-center gap-0.5 {CRUMB}",
                    {icons::chevron_left("")}
                    "{t(\"nav.courses\")}"
                }
            } else {
                span { "{t(\"nav.courses\")}" }
            }
        }
    }
}

#[component]
pub fn CourseDetailScreen(group_id: String, focus: Option<String>) -> Element {
    let app = use_app();
    let resource_api = app.api.clone();
    let data_version = app.data_version;
    let FileActions {
        states,
        on_open,
        on_open_file,
        on_download,
    } = use_file_actions();
    let mut course = use_resource(use_reactive((&group_id,), move |(group_id,)| {
        let _ = data_version();
        let api = resource_api.clone();
        async move { api.get_course(&group_id).await }
    }));

    // The chosen tab, until the link points somewhere else.
    let mut chosen = use_signal(|| None::<CourseTab>);
    use_effect(use_reactive((&group_id, &focus), move |_| chosen.set(None)));

    match course.cloned() {
        Some(Ok(detail)) => rsx! {
            CourseDetailView {
                tab: chosen().unwrap_or_else(|| focus_tab(&detail, focus.as_deref())),
                detail,
                focus,
                states: states(),
                on_tab: move |tab| chosen.set(Some(tab)),
                on_open,
                on_open_file,
                on_download,
            }
        },
        state => rsx! {
            div { class: "flex flex-col gap-7",
                PageHeader {
                    title: t("courseDetail.fallback"),
                    crumbs: crumbs(),
                }
                if let Some(Err(error)) = state {
                    ErrorNote { kind: error.kind, on_retry: move |_| course.restart() }
                } else {
                    Loading {}
                }
            }
        },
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
