use contracts::GradeComponentDto;
use dioxus::prelude::*;

use crate::format::{format_grade, format_number};
use crate::i18n::{Language, t};

const DASH: &str = "—";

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

/// Chile's 1.0–7.0 scale passes at 4.0. Letters such as `AP` have no number
/// and are never flagged.
fn is_failing(component: &GradeComponentDto) -> bool {
    component
        .grade
        .is_some_and(|grade| (1.0..4.0).contains(&grade))
}

fn grade_text(row: &GradeComponentDto, language: Language) -> String {
    match (row.grade, row.grade_text.as_deref()) {
        (Some(grade), _) => format_grade(Some(grade), language),
        (None, Some(text)) => text.to_string(),
        (None, None) => DASH.into(),
    }
}

fn score_text(row: &GradeComponentDto, language: Language) -> String {
    match (row.score, row.max_score) {
        (Some(score), Some(max)) => format!(
            "{} / {}",
            format_number(score, language),
            format_number(max, language)
        ),
        (Some(score), None) => format_number(score, language),
        _ => DASH.into(),
    }
}

#[component]
fn GradeLine(row: GradeComponentDto, child: bool, score: bool, language: Language) -> Element {
    let weight = row
        .weight
        .map(|weight| format!("{}%", format_number(weight, language)))
        .unwrap_or_else(|| DASH.into());
    let grade_class = if is_failing(&row) {
        "py-1.5 text-right font-semibold text-error-foreground"
    } else if row.grade.is_none() && row.grade_text.is_none() {
        "py-1.5 text-right text-muted-foreground"
    } else {
        "py-1.5 text-right font-semibold"
    };

    rsx! {
        tr { class: "border-t border-border",
            th {
                scope: "row",
                class: if child {
                    "py-1.5 pr-3 pl-5 text-left font-normal text-secondary-foreground"
                } else {
                    "py-1.5 pr-3 text-left font-medium"
                },
                "{row.title}"
                if row.must_pass == Some(true) {
                    span { class: "ml-2 text-xs font-normal text-muted-foreground",
                        "{t(\"courseDetail.components.mustPass\")}"
                    }
                }
            }
            td { class: "py-1.5 pr-3 text-right whitespace-nowrap text-muted-foreground", "{weight}" }
            if score {
                td { class: "py-1.5 pr-3 text-right whitespace-nowrap text-muted-foreground",
                    "{score_text(&row, language)}"
                }
            }
            td { class: grade_class, "{grade_text(&row, language)}" }
        }
    }
}

/// Banner's components of one course, with the values as sent. `score` adds the
/// points behind each grade.
#[component]
pub fn GradeTable(
    rows: Vec<GradeComponentDto>,
    label: String,
    #[props(default)] score: bool,
    language: Language,
) -> Element {
    rsx! {
        table { class: "w-full", aria_label: label,
            thead {
                tr { class: "text-xs text-muted-foreground",
                    th { scope: "col", class: "py-1.5 text-left font-medium",
                        "{t(\"courseDetail.components.name\")}"
                    }
                    th { scope: "col", class: "w-20 py-1.5 pr-3 text-right font-medium",
                        "{t(\"courseDetail.components.weight\")}"
                    }
                    if score {
                        th { scope: "col", class: "w-32 py-1.5 pr-3 text-right font-medium",
                            "{t(\"courseDetail.components.score\")}"
                        }
                    }
                    th { scope: "col", class: "w-20 py-1.5 text-right font-medium",
                        "{t(\"courseDetail.components.grade\")}"
                    }
                }
            }
            tbody {
                for (parent, children) in component_tree(&rows) {
                    GradeLine { key: "{parent.id}", row: parent, child: false, score, language }
                    for row in children {
                        GradeLine { key: "{row.id}", row, child: true, score, language }
                    }
                }
            }
        }
    }
}
