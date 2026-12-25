use contracts::{GradeRowDto, GradeTotalDto, GradesDto};
use dioxus::prelude::*;

use crate::components::primitives::{Select, SelectOption};
use crate::components::row_link::has_router;
use crate::components::{CARD_LIST, EmptyNote, ErrorNote, GradeTable, Loading, Screen, Section};
use crate::course::course_name;
use crate::features::courses::course_route;
use crate::format::{format_grade, format_total};
use crate::i18n::{Language, resolve_language, t};
use crate::state::use_app;

fn active_language() -> Language {
    resolve_language(&rust_i18n::locale())
}

#[component]
fn CourseGradeCard(row: GradeRowDto, final_pending: bool, language: Language) -> Element {
    let name = course_name(&row.course);
    let route = row
        .group_id
        .as_deref()
        .map(course_route)
        .filter(|_| has_router());

    rsx! {
        article {
            class: "flex flex-col gap-1.5 rounded-2xl bg-card px-6 py-4",
            aria_label: "{name.full}",
            header { class: "flex items-start justify-between gap-4",
                div { class: "min-w-0",
                    h4 { class: "font-semibold", title: name.tooltip(),
                        if let Some(route) = route {
                            Link {
                                to: route,
                                class: "rounded-sm underline-offset-4 hover:underline focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
                                "{name.short}"
                            }
                        } else {
                            "{name.short}"
                        }
                    }
                    if let Some(section) = row.section.as_deref() {
                        p { class: "text-xs text-muted-foreground", "{section}" }
                    }
                }
                div { class: "shrink-0 text-right",
                    if row.grade.is_some() {
                        p { class: "font-semibold", "{format_grade(row.grade, language)}" }
                        p { class: "text-xs text-muted-foreground", "{t(\"grades.finalGrade\")}" }
                    } else if final_pending {
                        p { class: "text-xs text-muted-foreground", "{t(\"grades.finalPending\")}" }
                    }
                }
            }
            if row.components.is_empty() {
                p { class: "text-muted-foreground", "{t(\"courseDetail.components.empty\")}" }
            } else {
                GradeTable {
                    rows: row.components,
                    label: t("courseDetail.components.title"),
                    language,
                }
            }
        }
    }
}

/// Moodle totals come per section, so a lecture and its lab need the section
/// once the name is short.
#[component]
fn TotalRow(total: GradeTotalDto, language: Language) -> Element {
    let name = course_name(&total.course);

    rsx! {
        li { class: "flex min-h-11 items-center gap-3.5 py-2",
            span { class: "min-w-0 flex-1 truncate", title: name.tooltip(),
                "{name.short}"
                if let Some(section) = name.section.as_deref() {
                    span { class: "ml-2 text-xs text-muted-foreground", "{section}" }
                }
            }
            span {
                class: if total.total.is_some() { "font-semibold" } else { "text-xs text-muted-foreground" },
                "{format_total(&total, language)}"
            }
        }
    }
}

/// Until the first final grade comes out, one note says it for every course.
/// It never averages Banner and Moodle, and shows Banner's component values as sent.
#[component]
pub fn GradesView(grades: GradesDto) -> Element {
    let language = active_language();
    let GradesDto {
        banner,
        moodle_totals,
        gpa,
        ..
    } = grades;
    let any_final = banner.iter().any(|row| row.grade.is_some());
    let note = gpa
        .map(|gpa| t("grades.termGpa").replace("%{value}", &format_grade(Some(gpa), language)))
        .or_else(|| (!any_final && !banner.is_empty()).then(|| t("grades.finalsPending")));

    rsx! {
        div { class: "flex flex-col gap-7",
            Section { title: t("grades.official"), note,
                if banner.is_empty() {
                    EmptyNote { "{t(\"grades.notPublishedYet\")}" }
                } else {
                    div { class: "-mx-6 grid items-start gap-3 lg:grid-cols-2",
                        for row in banner {
                            CourseGradeCard {
                                key: "{row.course}-{row.name}-{row.section.clone().unwrap_or_default()}",
                                row,
                                final_pending: any_final,
                                language,
                            }
                        }
                    }
                }
            }

            Section { title: t("grades.moodleTotal"),
                if moodle_totals.is_empty() {
                    EmptyNote { "{t(\"grades.notPublishedYet\")}" }
                } else {
                    ul { class: CARD_LIST,
                        for total in moodle_totals {
                            TotalRow { key: "{total.course}", total, language }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn GradesScreen() -> Element {
    let app = use_app();
    let api = app.api.clone();
    let data_version = app.data_version;
    let mut term = use_signal(|| None::<String>);

    let mut grades = use_resource(move || {
        let _ = data_version();
        let selected = term();
        let api = api.clone();
        async move { api.list_grades(selected.as_deref()).await }
    });

    let state = grades.cloned();
    let actions = match &state {
        Some(Ok(data)) if data.terms.len() > 1 => {
            let selected = data.term.clone();
            let terms = data.terms.clone();

            Some(rsx! {
                Select {
                    value: selected,
                    options: terms
                        .into_iter()
                        .map(|item| SelectOption {
                            value: item.clone(),
                            label: item,
                        })
                        .collect(),
                    aria_label: t("grades.term"),
                    onchange: move |value| term.set(Some(value)),
                }
            })
        }
        _ => None,
    };

    let body = match state {
        Some(Ok(data)) => rsx! {
            GradesView { grades: data }
        },
        Some(Err(error)) => {
            rsx! { ErrorNote { kind: error.kind, on_retry: move |_| grades.restart() } }
        }
        None => rsx! { Loading {} },
    };

    rsx! {
        Screen { title: t("grades.title"), subtitle: t("grades.subtitle"), actions,
            {body}
        }
    }
}
