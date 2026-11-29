use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BannerOption {
    pub code: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BannerGrade {
    pub subject: String,
    pub number: String,
    pub crn: String,
    pub section: String,
    pub title: String,
    pub final_grade: Option<String>,
    pub midterm_grade: Option<String>,
    pub history_final_grade: Option<String>,
    pub calculated_final_grade: Option<String>,
    pub term: String,
    pub term_title: String,
    pub level: String,
    pub has_component: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TermGpa {
    pub selected_term: Option<f64>,
    pub cumulative: Option<f64>,
}

/// One row of Banner's "Componentes" table. Numbers are parsed from Banner's
/// comma-decimal strings; `grade_text` keeps the grade as sent, since it can be
/// a letter such as `AP`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BannerComponent {
    pub id: String,
    pub parent_id: Option<String>,
    pub code: String,
    pub title: String,
    pub weight: Option<f64>,
    pub score: Option<f64>,
    pub max_score: Option<f64>,
    pub grade: Option<f64>,
    pub grade_text: Option<String>,
    pub percentage: Option<f64>,
    pub must_pass: Option<bool>,
    pub stage: Option<String>,
    pub has_children: bool,
    pub position: i64,
}
