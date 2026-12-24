use contracts::{GradeComponentDto, GradeRowDto, GradesDto};
use dioxus::prelude::*;

use crate::components::primitives::{Button, ButtonSize, ButtonVariant};
use crate::components::primitives::{Select, SelectOption};
use crate::components::{EmptyNote, ErrorNote, Loading, Screen};
use crate::course::course_name;
use crate::features::course_detail::{component_grade, component_tree};
use crate::features::courses::course_route;
use crate::format::{format_grade, format_number};
use crate::i18n::{Language, resolve_language, t};
use crate::state::use_app;

fn active_language() -> Language {
    resolve_language(&rust_i18n::locale())
}

/// Chile's 1.0–7.0 scale passes at 4.0. Letters such as `AP` have no number
/// and are never flagged.
fn is_failing(component: &GradeComponentDto) -> bool {
    component
        .grade
        .is_some_and(|grade| (1.0..4.0).contains(&grade))
}

#[component]
fn ComponentLine(component: GradeComponentDto, child: bool, language: Language) -> Element {
    let weight = component
        .weight
        .map(|weight| format!("{}%", format_number(weight, language)))
        .unwrap_or_else(|| "—".into());
    let grade = component_grade(&component, language);
    let grade_class = if is_failing(&component) {
        "py-1.5 text-right font-semibold tabular-nums text-destructive-foreground"
    } else if component.grade.is_none() && component.grade_text.is_none() {
        "py-1.5 text-right tabular-nums text-muted-foreground"
    } else {
        "py-1.5 text-right font-semibold tabular-nums"
    };

    rsx! {
        tr { class: "border-t border-border/60",
            th {
                scope: "row",
                class: if child { "py-1.5 pr-3 pl-5 text-left font-normal text-muted-foreground" } else { "py-1.5 pr-3 text-left font-normal" },
                "{component.title}"
                if component.must_pass == Some(true) {
                    span { class: "ml-2 rounded bg-muted px-1.5 py-0.5 text-[11px] text-muted-foreground",
                        "{t(\"courseDetail.components.mustPass\")}"
                    }
                }
            }
            td { class: "py-1.5 pr-3 text-right text-muted-foreground tabular-nums", "{weight}" }
            td { class: grade_class, "{grade}" }
        }
    }
}

#[component]
fn CourseGradeCard(row: GradeRowDto, language: Language, on_open: EventHandler<String>) -> Element {
    let group_id = row.group_id.clone();
    let name = course_name(&row.course);
    let final_grade = format_grade(row.grade, language);
    let final_class = if row.grade.is_some() {
        "text-lg font-semibold tabular-nums"
    } else {
        "text-sm text-muted-foreground"
    };

    rsx! {
        article {
            class: "flex flex-col gap-3 rounded-xl border border-border p-4",
            aria_label: "{name.full}",
            header { class: "flex items-start justify-between gap-4",
                div { class: "min-w-0",
                    h4 {
                        class: "font-medium leading-snug",
                        title: name.tooltip(),
                        "{name.short}"
                    }
                    if let Some(section) = row.section.as_deref() {
                        p { class: "text-xs text-muted-foreground", "{section}" }
                    }
                }
                div { class: "shrink-0 text-right",
                    p { class: "text-[11px] tracking-wide text-muted-foreground uppercase",
                        "{t(\"grades.finalGrade\")}"
                    }
                    p { class: final_class, "{final_grade}" }
                }
            }
            if row.components.is_empty() {
                p { class: "text-sm text-muted-foreground",
                    "{t(\"courseDetail.components.empty\")}"
                }
            } else {
                table { class: "w-full text-sm",
                    thead {
                        tr { class: "text-[11px] tracking-wide text-muted-foreground uppercase",
                            th { scope: "col", class: "pb-1 text-left font-medium",
                                "{t(\"courseDetail.components.name\")}"
                            }
                            th { scope: "col", class: "pb-1 pr-3 text-right font-medium",
                                "{t(\"courseDetail.components.weight\")}"
                            }
                            th { scope: "col", class: "pb-1 text-right font-medium",
                                "{t(\"courseDetail.components.grade\")}"
                            }
                        }
                    }
                    tbody {
                        for (parent, children) in component_tree(&row.components) {
                            ComponentLine {
                                key: "{parent.id}",
                                component: parent,
                                child: false,
                                language,
                            }
                            for component in children {
                                ComponentLine {
                                    key: "{component.id}",
                                    component,
                                    child: true,
                                    language,
                                }
                            }
                        }
                    }
                }
            }
            if let Some(group_id) = group_id {
                div { class: "mt-auto",
                    Button {
                        size: ButtonSize::Sm,
                        variant: ButtonVariant::Ghost,
                        class: "-ml-2 text-primary",
                        onclick: move |_| on_open.call(group_id.clone()),
                        "{t(\"courses.viewDetail\")}"
                    }
                }
            }
        }
    }
}

/// Moodle totals come per section, so a lecture and its lab need the section
/// once the name is short.
#[component]
fn TotalCourse(course: String) -> Element {
    let name = course_name(&course);

    rsx! {
        td { class: "py-2", title: name.tooltip(),
            "{name.short}"
            if let Some(section) = name.section.as_deref() {
                span { class: "ml-2 text-xs text-muted-foreground", "{section}" }
            }
        }
    }
}

/// It never averages Banner and Moodle, and shows Banner's component values as sent.
#[component]
pub fn GradesView(grades: GradesDto, #[props(default)] on_open: EventHandler<String>) -> Element {
    let language = active_language();
    let GradesDto {
        banner,
        moodle_totals,
        gpa,
        ..
    } = grades;

    rsx! {
        div { class: "flex flex-col gap-8",
            section { class: "flex flex-col gap-2",
                h3 { class: "text-sm font-semibold", "{t(\"grades.official\")}" }
                if banner.is_empty() {
                    EmptyNote { "{t(\"grades.notPublishedYet\")}" }
                } else {
                    div { class: "grid gap-4 lg:grid-cols-2",
                        for row in banner {
                            CourseGradeCard {
                                key: "{row.course}-{row.name}-{row.section.clone().unwrap_or_default()}",
                                row,
                                language,
                                on_open,
                            }
                        }
                    }
                }
            }

            section { class: "flex flex-col gap-2",
                h3 { class: "text-sm font-semibold", "{t(\"grades.moodleTotal\")}" }
                if moodle_totals.is_empty() {
                    EmptyNote { "{t(\"grades.notPublishedYet\")}" }
                } else {
                    table { class: "w-full text-sm", aria_label: t("grades.moodleTotal"),
                        thead {
                            tr { class: "border-b border-border text-left text-xs tracking-wide text-muted-foreground uppercase",
                                th { scope: "col", class: "py-2", "{t(\"grades.course\")}" }
                                th { scope: "col", class: "py-2 text-right", "{t(\"grades.total\")}" }
                            }
                        }
                        tbody {
                            for row in moodle_totals {
                                tr { key: "{row.course}", class: "border-b border-border/60",
                                    TotalCourse { course: row.course.clone() }
                                    td { class: "py-2 text-right font-medium",
                                        "{format_grade(row.total, language)}"
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if let Some(gpa) = gpa {
                p { class: "text-sm text-muted-foreground",
                    {rust_i18n::t!("grades.termGpa", value = format_grade(Some(gpa), language))
                        .to_string()}
                }
            }
        }
    }
}

#[component]
pub fn GradesScreen() -> Element {
    let app = use_app();
    let navigator = use_navigator();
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
            GradesView {
                grades: data,
                on_open: move |group_id: String| {
                    navigator.push(course_route(&group_id));
                },
            }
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
