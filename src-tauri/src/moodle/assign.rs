use std::path::Path;

use async_trait::async_trait;
use regex::Regex;
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;

use crate::error::AppError;
use crate::moodle::models::{AssignmentState, MoodleFile};
use crate::moodle::parser::{
    ensure_logged_in, files_from, parse_activity_dates, parse_description_attachments,
    parse_description_html, parse_submission_state,
};

/// The comment plugin configuration embedded in the view page. The id and the
/// area are the pair Moodle expects when a comment is added later.
///
/// The non-JS URL fallback cannot recover `courseid` (the URL never carries it)
/// nor the client id, so those fields are `0` and empty in that path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentTarget {
    pub itemid: String,
    pub area: String,
    pub course_id: i64,
    pub context_id: i64,
    pub component: String,
    pub client_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoodleComment {
    pub id: String,
    pub content: String,
    pub time: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AssignmentView {
    pub state: AssignmentState,
    pub status_raw: String,
    pub grading_status: String,
    pub graded: bool,
    pub grade: Option<f64>,
    pub feedback_html: Option<String>,
    pub graded_on: Option<String>,
    pub open_at: Option<i64>,
    pub due_at: Option<i64>,
    pub cutoff_at: Option<i64>,
    pub description_html: String,
    pub attachments: Vec<MoodleFile>,
    pub submitted_files: Vec<MoodleFile>,
    pub online_text: Option<String>,
    pub can_edit: bool,
    pub group_submission: bool,
    pub notice: Option<String>,
    pub comment_target: Option<CommentTarget>,
}

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("valid CSS selector")
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn text_of(element: ElementRef<'_>) -> String {
    collapse(&element.text().collect::<String>())
}

fn number(text: &str) -> Option<f64> {
    let cleaned = text.replace('\u{a0}', " ");
    let regex = Regex::new(r"-?\d+(?:[.,]\d+)?").expect("valid regex");
    let found = regex.find(&cleaned)?.as_str();
    found.replace(',', ".").parse().ok()
}

/// The forms carry the action as a hidden input, but a link or a plain form
/// query is also valid Moodle markup.
fn has_action(doc: &Html, action: &str) -> bool {
    let input = selector(&format!("input[name=\"action\"][value=\"{action}\"]"));
    if doc.select(&input).next().is_some() {
        return true;
    }
    let form = selector(&format!("form[action*=\"action={action}\"]"));
    if doc.select(&form).next().is_some() {
        return true;
    }
    let link = selector(&format!("a[href*=\"action={action}\"]"));
    doc.select(&link).next().is_some()
}

/// Notices only count inside the activity area: the course page and the theme
/// place unrelated banners elsewhere, and a generic word must never close an
/// assignment.
fn activity_scope(element: ElementRef<'_>) -> bool {
    for ancestor in element.ancestors().filter_map(ElementRef::wrap) {
        if ancestor.value().attr("role") == Some("main") {
            return true;
        }
        let id = ancestor.value().attr("id").unwrap_or("");
        if matches!(id, "region-main" | "page-content" | "maincontent") {
            return true;
        }
        let class = ancestor.value().attr("class").unwrap_or("");
        if class.split_whitespace().any(|token| {
            matches!(
                token,
                "submissionstatustable"
                    | "activity-information"
                    | "activity-description"
                    | "activity-header"
            )
        }) {
            return true;
        }
    }
    false
}

/// Returns the text and the state only for submission-specific wording.
fn submission_notice(element: ElementRef<'_>) -> Option<(String, AssignmentState)> {
    let text = text_of(element);
    let lower = text.to_lowercase();

    if lower.contains("no se aceptan") || (lower.contains("entrega") && lower.contains("cerrad")) {
        return Some((text, AssignmentState::Closed));
    }
    if lower.contains("no está abierta") || lower.contains("no esta abierta") {
        return Some((text, AssignmentState::NotOpen));
    }
    None
}

fn notice_from_doc(doc: &Html) -> Option<(String, AssignmentState)> {
    for element in doc.select(&selector(".alert, .notification")) {
        if !activity_scope(element) {
            continue;
        }
        if let Some(notice) = submission_notice(element) {
            return Some(notice);
        }
    }
    None
}

fn json_text(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

fn json_i64(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(|value| match value {
        Value::String(text) => text.parse().ok(),
        Value::Number(number) => number.as_i64(),
        _ => None,
    })
}

fn comment_init(html: &str) -> Option<Value> {
    let regex =
        Regex::new(r"(?s)M\.core_comment\.init\([^,]+,\s*(\{[^{}]*\})").expect("valid regex");
    let json = regex.captures(html)?.get(1)?.as_str();
    serde_json::from_str(json).ok()
}

fn query_param(href: &str, key: &str) -> Option<String> {
    let pattern = format!(r"(?:[?&]|\b){key}=([^&]*)");
    let regex = Regex::new(&pattern).ok()?;
    let value = regex.captures(href)?.get(1)?.as_str();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn comment_target_from_url(doc: &Html) -> Option<CommentTarget> {
    let link = doc
        .select(&selector("a.showcommentsnonjs"))
        .next()
        .or_else(|| doc.select(&selector("a[href*=\"nonjscomment\"]")).next())?;
    let href = link.value().attr("href")?;

    let itemid = query_param(href, "comment_itemid")?;
    Some(CommentTarget {
        itemid,
        area: query_param(href, "comment_area").unwrap_or_default(),
        course_id: 0,
        context_id: query_param(href, "comment_context")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0),
        component: query_param(href, "comment_component").unwrap_or_default(),
        client_id: String::new(),
    })
}

fn comment_target(doc: &Html, html: &str) -> Option<CommentTarget> {
    if let Some(init) = comment_init(html) {
        return Some(CommentTarget {
            itemid: json_text(&init, "itemid"),
            area: json_text(&init, "commentarea"),
            course_id: json_i64(&init, "courseid").unwrap_or(0),
            context_id: json_i64(&init, "contextid").unwrap_or(0),
            component: json_text(&init, "component"),
            client_id: json_text(&init, "client_id"),
        });
    }
    comment_target_from_url(doc)
}

fn feedback_from_doc(doc: &Html) -> (Option<f64>, Option<String>, Option<String>) {
    let mut grade = None;
    let mut graded_on = None;
    let mut feedback_html = None;

    for row in doc.select(&selector(".feedback .feedbacktable tr")) {
        let cells: Vec<ElementRef<'_>> = row.select(&selector("th, td")).collect();
        if cells.len() < 2 {
            continue;
        }

        match text_of(cells[0]).as_str() {
            "Calificación" => grade = number(&text_of(cells[1])),
            "Calificado sobre" => {
                let text = text_of(cells[1]);
                if !text.is_empty() {
                    graded_on = Some(text);
                }
            }
            "Comentarios de retroalimentación" => {
                // Moodle renders the visible summary plus a hidden `full_...`
                // copy of the same feedback. Keeping the cell would duplicate
                // the paragraph and the rubric once sanitized.
                let container = cells[1]
                    .select(&selector("[class*=\"summary_assignfeedback_comments_\"]"))
                    .next()
                    .or_else(|| cells[1].select(&selector(".plugincontentsummary")).next())
                    .unwrap_or(cells[1]);
                let html = container.inner_html();
                if !html.trim().is_empty() {
                    feedback_html = Some(html);
                }
            }
            _ => {}
        }
    }

    (grade, feedback_html, graded_on)
}

pub fn parse_assignment_view(html: &str) -> Result<AssignmentView, AppError> {
    if html.trim().is_empty() {
        return Err(AppError::Parse("empty HTML".into()));
    }

    let doc = Html::parse_document(html);

    let mut status_raw = String::new();
    let mut grading_status = String::new();
    let mut submitted_files = Vec::new();
    let mut online_text = None;
    let mut group_submission = false;

    if let Some(table) = doc.select(&selector(".submissionstatustable")).next() {
        for row in table.select(&selector("tr")) {
            let cells: Vec<ElementRef<'_>> = row.select(&selector("th, td")).collect();
            if cells.len() < 2 {
                continue;
            }

            let label = text_of(cells[0]);
            let cell = cells[1];
            match label.as_str() {
                "Estado de la entrega" => status_raw = text_of(cell),
                "Estado de la calificación" => grading_status = text_of(cell),
                "Archivos enviados" => submitted_files = files_from(cell),
                "Comentarios en línea" => {
                    let text = text_of(cell);
                    if !text.is_empty() {
                        online_text = Some(text);
                    }
                }
                "Grupo" => group_submission = true,
                _ => {}
            }
        }
    }

    let (notice, notice_state) = match notice_from_doc(&doc) {
        Some((text, state)) => (Some(text), Some(state)),
        None => (None, None),
    };
    let page_state = parse_submission_state(&status_raw);
    // The status row is the truth about what the student did. A page that
    // shows a submission and also a "no more submissions" notice is still
    // submitted: the notice only decides a page with nothing better to say.
    let state = match page_state {
        AssignmentState::Draft | AssignmentState::Submitted | AssignmentState::Reopened => {
            page_state
        }
        _ => notice_state.unwrap_or(page_state),
    };
    let dates = parse_activity_dates(html);
    let (grade, feedback_html, graded_on) = feedback_from_doc(&doc);
    let graded = grade.is_some() || grading_status.eq_ignore_ascii_case("calificado");

    Ok(AssignmentView {
        state,
        status_raw,
        grading_status,
        graded,
        grade,
        feedback_html,
        graded_on,
        open_at: dates.open_at,
        due_at: dates.due_at,
        cutoff_at: dates.cutoff_at,
        description_html: parse_description_html(html),
        attachments: parse_description_attachments(html),
        submitted_files,
        online_text,
        can_edit: has_action(&doc, "editsubmission"),
        group_submission,
        notice,
        comment_target: comment_target(&doc, html),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftFile {
    pub name: String,
    pub size: Option<i64>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmissionForm {
    pub action: String,
    pub hidden: Vec<(String, String)>,
    pub sesskey: String,
    pub cmid: i64,
    pub user_id: i64,
    pub itemid: String,
    pub repo_id: String,
    pub client_id: String,
    pub context_id: i64,
    pub max_files: Option<u64>,
    pub max_bytes: Option<u64>,
    pub max_area_bytes: Option<u64>,
    pub accepted_types: Vec<String>,
    pub has_files: bool,
    pub has_online_text: bool,
    pub online_text: String,
    pub online_text_format: i64,
    pub online_text_itemid: String,
    pub requires_statement: bool,
    /// Raw inner HTML of the statement label. The service must run it through
    /// `sanitize_html` before rendering; the parser keeps it verbatim.
    pub statement_html: Option<String>,
    pub existing_files: Vec<DraftFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmationForm {
    pub action: String,
    pub hidden: Vec<(String, String)>,
    pub requires_statement: bool,
    /// Raw inner HTML of the statement label. The service must run it through
    /// `sanitize_html` before rendering; the parser keeps it verbatim.
    pub statement_html: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadOutcome {
    pub file: Option<String>,
    pub error: Option<String>,
    pub renamed_from: Option<String>,
}

/// The edit page answers with a fatal error when the submission is closed or
/// read-only. That is an expected state, not a parse failure. The generic
/// wording only counts inside the activity area, so a theme or footer notice
/// cannot turn a parse regression into an intentional closed page.
fn closed_page(doc: &Html, html: &str) -> bool {
    if html.to_lowercase().contains("error/nopermission") {
        return true;
    }
    notice_from_doc(doc).is_some()
}

fn hidden_fields(form: ElementRef<'_>) -> Vec<(String, String)> {
    form.select(&selector("input[type=\"hidden\"][name]"))
        .filter_map(|input| {
            let name = input.value().attr("name")?.to_string();
            let value = input.value().attr("value").unwrap_or("").to_string();
            Some((name, value))
        })
        .collect()
}

fn input_value(scope: ElementRef<'_>, name: &str) -> Option<String> {
    let input = selector(&format!("input[name=\"{name}\"]"));
    scope
        .select(&input)
        .next()
        .and_then(|input| input.value().attr("value"))
        .map(str::to_string)
}

/// Returns the JSON object that follows `marker`, braces included. It scans
/// with a depth counter and ignores braces inside strings, so nested objects
/// and URLs in the Moodle config do not cut it short.
fn extract_json_object<'a>(text: &'a str, marker: &str) -> Option<&'a str> {
    let rest = &text[text.find(marker)?..];
    let open = rest.find('{')?;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for (offset, byte) in rest.bytes().enumerate().skip(open) {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(&rest[open..=offset]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Moodle spells "no limit" as `-1`; every other value is a real limit.
fn limit(value: Option<i64>) -> Option<u64> {
    match value {
        Some(value) if value >= 0 => Some(value as u64),
        _ => None,
    }
}

fn upload_repository(config: &Value) -> String {
    let Some(repositories) = config.get("repositories").and_then(Value::as_object) else {
        return String::new();
    };
    for (key, repository) in repositories {
        if repository.get("type").and_then(Value::as_str) == Some("upload") {
            return key.clone();
        }
    }
    String::new()
}

/// Current Moodle ships an empty `repositories` map, so the id cannot be read
/// from the form; 5 is the upload repository the picker requests.
pub fn upload_repository_fields(form: &SubmissionForm) -> Vec<(String, String)> {
    vec![
        ("repo_id".to_string(), "5".to_string()),
        ("p".to_string(), String::new()),
        ("page".to_string(), String::new()),
        ("env".to_string(), String::new()),
        ("sesskey".to_string(), form.sesskey.clone()),
        ("client_id".to_string(), form.client_id.clone()),
        ("itemid".to_string(), form.itemid.clone()),
        (
            "maxbytes".to_string(),
            form.max_bytes
                .map(|value| value.to_string())
                .unwrap_or_default(),
        ),
        (
            "areamaxbytes".to_string(),
            form.max_area_bytes
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-1".to_string()),
        ),
        ("ctx_id".to_string(), form.context_id.to_string()),
    ]
}

pub fn upload_repository_id(text: &str) -> Result<String, AppError> {
    let value: Value = serde_json::from_str(text).map_err(|error| {
        AppError::Parse(format!("the file picker answered invalid JSON: {error}"))
    })?;
    ensure_logged_in(&value)?;
    if value.get("upload").and_then(Value::as_object).is_none() {
        return Err(AppError::Parse(
            "the file picker offered no upload repository".into(),
        ));
    }
    let id = json_text(&value, "repo_id");
    if id.is_empty() {
        Err(AppError::Parse(
            "the file picker did not name the upload repository".into(),
        ))
    } else {
        Ok(id)
    }
}

fn draft_file(value: &Value) -> Option<DraftFile> {
    // Moodle marks archives as `zip` as well as plain files as `file`; only a
    // directory is not a draft file. Dropping archives would turn a valid
    // upload into a "missing file" on the re-list check.
    let kind = value.get("type").and_then(Value::as_str).unwrap_or("file");
    if kind == "folder" {
        return None;
    }
    let name = json_text(value, "filename");
    if name.is_empty() {
        return None;
    }
    Some(DraftFile {
        name,
        size: json_i64(value, "size"),
        url: value
            .get("url")
            .and_then(Value::as_str)
            .filter(|url| !url.is_empty())
            .map(str::to_string),
    })
}

/// Every filemanager config on the page, in document order. A page can carry
/// more than one (the online-text draft area also initializes a filemanager),
/// and the first one is not necessarily the submission area.
fn filemanager_configs(html: &str) -> Vec<Value> {
    const MARKER: &str = "M.form_filemanager.init";
    let mut configs = Vec::new();
    let mut offset = 0;
    while let Some(found) = html[offset..].find(MARKER) {
        let start = offset + found;
        if let Some(json) = extract_json_object(&html[start..], MARKER)
            && let Ok(value) = serde_json::from_str(json)
        {
            configs.push(value);
        }
        offset = start + MARKER.len();
    }
    configs
}

/// Picks the config of the submission filemanager: by `target`, then by the
/// hidden `files_filemanager` itemid. A single config is the only safe
/// fallback; with several candidates there is no way to know which is right.
fn submission_filemanager<'a>(
    configs: &'a [Value],
    files_itemid: Option<&str>,
) -> Option<&'a Value> {
    if let Some(config) = configs
        .iter()
        .find(|config| json_text(config, "target") == "id_files_filemanager")
    {
        return Some(config);
    }
    if let Some(itemid) = files_itemid
        && let Some(config) = configs
            .iter()
            .find(|config| json_text(config, "itemid") == itemid)
    {
        return Some(config);
    }
    if configs.len() == 1 {
        return configs.first();
    }
    None
}

fn statement_from(doc: &Html, form: ElementRef<'_>) -> (bool, Option<String>) {
    let Some(input) = form
        .select(&selector("input[name=\"submissionstatement\"]"))
        .next()
    else {
        return (false, None);
    };
    let Some(id) = input.value().attr("id") else {
        return (true, None);
    };
    let label = doc
        .select(&selector(&format!("label[for=\"{id}\"]")))
        .next();
    let html = label
        .map(|label| label.inner_html().trim().to_string())
        .filter(|html| !html.is_empty());
    (true, html)
}

/// The submission form among the page's `mform`s. A page can carry other forms
/// before the real one (a filter, a rating), so the save action comes first and
/// a submission editor is the fallback; the first `mform` is never assumed.
fn submission_form(doc: &Html) -> Option<ElementRef<'_>> {
    let forms: Vec<ElementRef<'_>> = doc.select(&selector("form[id^=\"mform\"]")).collect();
    let save = selector("input[name=\"action\"][value=\"savesubmission\"]");
    let editor = selector(
        "input[name=\"files_filemanager\"], textarea[name=\"onlinetext_editor[text]\"],
         input[name=\"onlinetext_editor[format]\"]",
    );

    let holds = |form: &ElementRef<'_>, part: &Selector| form.select(part).next().is_some();

    forms
        .iter()
        .find(|form| holds(form, &save))
        .or_else(|| forms.iter().find(|form| holds(form, &editor)))
        .copied()
}

pub fn parse_submission_form(html: &str) -> Result<Option<SubmissionForm>, AppError> {
    if html.trim().is_empty() {
        return Err(AppError::Parse("empty HTML".into()));
    }

    let doc = Html::parse_document(html);
    let Some(form) = submission_form(&doc) else {
        if closed_page(&doc, html) {
            return Ok(None);
        }
        return Err(AppError::Parse("missing submission form".into()));
    };

    let hidden = hidden_fields(form);
    let lookup = |name: &str| {
        hidden
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    };

    let files_itemid = lookup("files_filemanager").filter(|value| !value.is_empty());
    let configs = filemanager_configs(html);
    let config = submission_filemanager(&configs, files_itemid.as_deref()).cloned();
    if files_itemid.is_some() && config.is_none() {
        return Err(AppError::Parse(
            "missing submission filemanager config".into(),
        ));
    }
    let textarea = form
        .select(&selector("textarea[name=\"onlinetext_editor[text]\"]"))
        .next();

    let accepted_types = config
        .as_ref()
        .and_then(|config| config.get("accepted_types"))
        .and_then(Value::as_array)
        .map(|types| {
            types
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let existing_files = config
        .as_ref()
        .and_then(|config| config.get("list"))
        .and_then(Value::as_array)
        .map(|files| files.iter().filter_map(draft_file).collect())
        .unwrap_or_default();
    let context_id = config
        .as_ref()
        .and_then(|config| config.get("context"))
        .and_then(|context| json_i64(context, "id"))
        .unwrap_or(0);
    let (requires_statement, statement_html) = statement_from(&doc, form);

    Ok(Some(SubmissionForm {
        action: form.value().attr("action").unwrap_or("").to_string(),
        sesskey: lookup("sesskey").unwrap_or_default(),
        cmid: lookup("id")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0),
        user_id: lookup("userid")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0),
        itemid: files_itemid
            .clone()
            .or_else(|| {
                config
                    .as_ref()
                    .map(|config| json_text(config, "itemid"))
                    .filter(|value| !value.is_empty())
            })
            .unwrap_or_default(),
        repo_id: config.as_ref().map(upload_repository).unwrap_or_default(),
        client_id: config
            .as_ref()
            .map(|config| json_text(config, "client_id"))
            .unwrap_or_default(),
        context_id,
        max_files: limit(
            config
                .as_ref()
                .and_then(|config| json_i64(config, "maxfiles")),
        ),
        max_bytes: limit(
            config
                .as_ref()
                .and_then(|config| json_i64(config, "maxbytes")),
        ),
        max_area_bytes: limit(
            config
                .as_ref()
                .and_then(|config| json_i64(config, "areamaxbytes")),
        ),
        accepted_types,
        has_files: files_itemid.is_some() || config.is_some(),
        has_online_text: textarea.is_some(),
        online_text: textarea
            .map(|textarea| textarea.text().collect::<String>())
            .unwrap_or_default(),
        online_text_format: input_value(form, "onlinetext_editor[format]")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0),
        online_text_itemid: input_value(form, "onlinetext_editor[itemid]").unwrap_or_default(),
        requires_statement,
        statement_html,
        existing_files,
        hidden,
    }))
}

pub fn parse_confirmation(html: &str) -> Result<Option<ConfirmationForm>, AppError> {
    if html.trim().is_empty() {
        return Ok(None);
    }

    let doc = Html::parse_document(html);
    let confirm = selector("input[name=\"action\"][value=\"confirmsubmit\"]");
    let Some(form) = doc
        .select(&selector("form"))
        .find(|form| form.select(&confirm).next().is_some())
    else {
        return Ok(None);
    };

    let (requires_statement, statement_html) = statement_from(&doc, form);

    Ok(Some(ConfirmationForm {
        action: form.value().attr("action").unwrap_or("").to_string(),
        hidden: hidden_fields(form),
        requires_statement,
        statement_html,
    }))
}

pub fn parse_upload_outcome(json: &str) -> Result<UploadOutcome, AppError> {
    let value: Value = serde_json::from_str(json)
        .map_err(|error| AppError::Parse(format!("invalid upload response: {error}")))?;
    ensure_logged_in(&value)?;

    if let Some(error) = value
        .get("error")
        .and_then(Value::as_str)
        .filter(|error| !error.is_empty())
    {
        return Ok(UploadOutcome {
            file: None,
            error: Some(error.to_string()),
            renamed_from: None,
        });
    }

    if let Some(file) = value.get("file").and_then(Value::as_str) {
        return Ok(UploadOutcome {
            file: Some(file.to_string()),
            error: None,
            renamed_from: None,
        });
    }

    if value.get("event").and_then(Value::as_str) == Some("fileexists") {
        let filename = |key: &str| {
            value
                .get(key)
                .and_then(|file| file.get("filename"))
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        let Some(file) = filename("newfile") else {
            return Err(AppError::Parse(
                "upload duplicate without a new name".into(),
            ));
        };
        return Ok(UploadOutcome {
            file: Some(file),
            error: None,
            renamed_from: filename("existingfile"),
        });
    }

    Err(AppError::Parse("unexpected upload response".into()))
}

/// Keeps only the fields the app renders. Moodle also sends the author's
/// `fullname`, which must never be stored.
pub fn parse_comments_json(json: &str) -> Result<Vec<MoodleComment>, AppError> {
    let value: Value = serde_json::from_str(json)
        .map_err(|error| AppError::Parse(format!("invalid comment list: {error}")))?;
    let items = match &value {
        Value::Array(items) => items,
        Value::Object(object) => match object.get("list") {
            Some(Value::Array(items)) => items,
            _ => {
                return Err(AppError::Parse("comment list without a list array".into()));
            }
        },
        _ => {
            return Err(AppError::Parse(
                "comment list is not an object or array".into(),
            ));
        }
    };

    Ok(items
        .iter()
        .map(|item| MoodleComment {
            id: json_text(item, "id"),
            content: json_text(item, "content"),
            time: match item.get("time") {
                Some(Value::String(time)) if !time.is_empty() => Some(time.clone()),
                Some(Value::Number(time)) => Some(time.to_string()),
                _ => None,
            },
        })
        .collect())
}

/// The draft area an upload lands in, taken from the edit form's filemanager
/// config. Nothing here is derived from a file name or a user id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadTarget {
    pub itemid: String,
    pub repo_id: String,
    pub context_id: i64,
    pub max_bytes: Option<u64>,
    pub max_area_bytes: Option<u64>,
    pub accepted_types: Vec<String>,
}

/// The form a save or a confirmation is posted to. `action` is the page's own
/// action attribute, never a URL built from the cmid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormTarget {
    pub action: String,
}

/// The text fields of `repository_ajax.php?action=upload`, minus the file
/// part. `maxbytes` and `areamaxbytes` are always sent: the endpoint defaults
/// `maxbytes` to 0, which rejects every non-empty file, so "no limit" is
/// spelled `-1` (Moodle's unlimited sentinel). `areamaxbytes` uses the same
/// sentinel, matching its own default.
pub fn upload_text_fields(
    target: &UploadTarget,
    file_name: &str,
    sesskey: &str,
) -> Vec<(String, String)> {
    let mut fields = vec![
        ("sesskey".to_string(), sesskey.to_string()),
        ("repo_id".to_string(), target.repo_id.clone()),
        ("itemid".to_string(), target.itemid.clone()),
        ("ctx_id".to_string(), target.context_id.to_string()),
        ("savepath".to_string(), "/".to_string()),
        ("title".to_string(), file_name.to_string()),
    ];

    let max_bytes = target
        .max_bytes
        .map_or_else(|| "-1".to_string(), |bytes| bytes.to_string());
    fields.push(("maxbytes".to_string(), max_bytes));

    let max_area_bytes = target
        .max_area_bytes
        .map_or_else(|| "-1".to_string(), |bytes| bytes.to_string());
    fields.push(("areamaxbytes".to_string(), max_area_bytes));

    for accepted in &target.accepted_types {
        fields.push(("accepted_types[]".to_string(), accepted.clone()));
    }

    fields
}

/// The draft-file listing answers `{"list": [...]}` with the same entry shape
/// as the filemanager config. A payload without a list is an error: the caller
/// compares this listing with the files it expects and must never read a
/// broken response as an empty draft area.
pub fn parse_draft_files(json: &str) -> Result<Vec<DraftFile>, AppError> {
    let value: Value = serde_json::from_str(json)
        .map_err(|error| AppError::Parse(format!("invalid draft file list: {error}")))?;
    ensure_logged_in(&value)?;
    let list = value
        .get("list")
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::Parse("draft file list without a list array".into()))?;

    Ok(list.iter().filter_map(draft_file).collect())
}

/// The write side of the assignment flow. It is a trait so the submission
/// service and its commands can be exercised with a fake that never touches
/// the network.
#[async_trait]
pub trait SubmissionClient: Send + Sync {
    async fn fetch_view(&self, cmid: i64) -> Result<String, AppError>;
    async fn fetch_edit_form(&self, cmid: i64) -> Result<String, AppError>;
    async fn fetch_confirm(&self, cmid: i64) -> Result<String, AppError>;
    async fn fetch_upload_repository(&self, form: &SubmissionForm) -> Result<String, AppError>;
    async fn upload_draft_file(
        &self,
        target: &UploadTarget,
        path: &Path,
    ) -> Result<UploadOutcome, AppError>;
    async fn delete_draft_file(&self, target: &UploadTarget, name: &str) -> Result<(), AppError>;
    async fn list_draft_files(&self, target: &UploadTarget) -> Result<Vec<DraftFile>, AppError>;
    async fn save_submission(
        &self,
        target: &FormTarget,
        fields: &[(String, String)],
    ) -> Result<String, AppError>;
    async fn submit_for_grading(
        &self,
        target: &FormTarget,
        fields: &[(String, String)],
    ) -> Result<String, AppError>;
    async fn get_comments(&self, target: &CommentTarget) -> Result<Vec<MoodleComment>, AppError>;
    async fn add_comment(&self, target: &CommentTarget, content: &str) -> Result<(), AppError>;
}
