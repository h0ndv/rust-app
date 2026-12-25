use contracts::CourseGroupDto;
use dioxus::prelude::*;

use crate::components::{CARD_LIST, EmptyNote, ErrorNote, Loading, RowLink, RowText, Screen};
use crate::format::format_date_local;
use crate::i18n::{Language, resolve_language, t, tn};
use crate::router::Route;
use crate::state::use_app;

fn active_language() -> Language {
    resolve_language(&rust_i18n::locale())
}

pub fn course_route(group_id: &str) -> Route {
    Route::CourseDetail {
        group_id: group_id.into(),
        focus: None,
    }
}

/// `IGR-00167 · 00G, A0C · Ana Pérez`. Several sections of one course, such as a
/// lecture and its lab, share a row.
pub fn course_line(group: &CourseGroupDto) -> String {
    fn joined<'a>(values: impl Iterator<Item = Option<&'a str>>) -> String {
        let mut unique: Vec<&str> = Vec::new();
        for value in values.flatten().filter(|value| !value.is_empty()) {
            if !unique.contains(&value) {
                unique.push(value);
            }
        }
        unique.join(", ")
    }

    [
        group.code.clone(),
        joined(
            group
                .sections
                .iter()
                .map(|section| section.section.as_deref()),
        ),
        joined(
            group
                .sections
                .iter()
                .map(|section| section.teacher.as_deref()),
        ),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

#[component]
fn CourseRow(group: CourseGroupDto, language: Language) -> Element {
    let pending: i64 = group
        .sections
        .iter()
        .map(|section| section.pending_tasks)
        .sum();
    let due = group
        .sections
        .iter()
        .filter_map(|section| section.next_due_at)
        .min()
        .map(|due_at| {
            t("courses.nextDue").replace("%{date}", &format_date_local(Some(due_at), language))
        });

    rsx! {
        li {
            RowLink { route: course_route(&group.id), class: "min-h-16",
                RowText { title: group.name.clone(), meta: course_line(&group) }
                span { class: "flex shrink-0 flex-col items-end",
                    if pending > 0 {
                        span { class: "text-secondary-foreground", "{tn(\"courses.pending\", pending)}" }
                    }
                    if let Some(due) = due {
                        span { class: "text-xs text-muted-foreground", "{due}" }
                    }
                }
            }
        }
    }
}

#[component]
pub fn CoursesView(groups: Vec<CourseGroupDto>) -> Element {
    if groups.is_empty() {
        return rsx! {
            EmptyNote { "{t(\"courses.empty\")}" }
        };
    }

    let language = active_language();

    rsx! {
        ul { class: CARD_LIST,
            for group in groups {
                CourseRow { key: "{group.id}", group, language }
            }
        }
    }
}

#[component]
pub fn CoursesScreen() -> Element {
    let app = use_app();
    let api = app.api.clone();
    let data_version = app.data_version;
    let mut courses = use_resource(move || {
        let _ = data_version();
        let api = api.clone();
        async move { api.list_courses().await }
    });

    let body = match courses.cloned() {
        Some(Ok(groups)) => rsx! { CoursesView { groups } },
        Some(Err(error)) => {
            rsx! { ErrorNote { kind: error.kind, on_retry: move |_| courses.restart() } }
        }
        None => rsx! { Loading {} },
    };

    rsx! {
        Screen { title: t("courses.title"), subtitle: t("courses.subtitle"),
            {body}
        }
    }
}
