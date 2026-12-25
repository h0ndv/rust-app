use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone, Utc};
use contracts::{ActivityRow, CourseDetailDto, FileRow};
use sqlx::FromRow;
use tauri::State;

use crate::db::repo::CourseGroupDto;
use crate::error::AppError;
use crate::state::AppState;

use super::Cmd;
use super::dto::{
    AgendaDayDto, DashboardDto, GradeRowDto, GradeTotalDto, GradesDto, NewsItemDto, NewsKind,
    ResourceDto, ResourceFilter, ScheduleEventDto, SearchHitDto, SearchResultsDto, SettingsDto,
    TaskDto, TaskFilter,
};

fn fail(error: impl std::fmt::Display) -> AppError {
    AppError::Internal(error.to_string())
}

pub fn normalize_language(value: &str) -> String {
    let value = value.trim().to_ascii_lowercase();
    let valid = !value.is_empty()
        && value.len() <= 35
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-');

    if valid { value } else { "en".to_string() }
}

async fn upsert_setting(pool: &sqlx::SqlitePool, key: &str, value: &str) -> Cmd<()> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES (?, ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await
    .map_err(fail)?;

    Ok(())
}

pub fn normalize_status(value: Option<&str>) -> Option<String> {
    value.map(|value| {
        match value {
            "atrasada" => "overdue",
            "pendiente" => "pending",
            "entregada" => "submitted",
            "calificada" => "graded",
            "sin_datos" => "no_data",
            "por_confirmar" => "unconfirmed",
            "informativa" => "informational",
            other => other,
        }
        .to_string()
    })
}

pub fn normalize_kind(value: &str) -> String {
    match value {
        "archivo" => "file",
        other => other,
    }
    .to_string()
}

pub fn normalize_schedule_title(value: &str) -> String {
    if value == "Clase" {
        return String::new();
    }
    value.to_string()
}

#[derive(FromRow)]
struct TaskRow {
    id: String,
    course_id: String,
    course_fullname: String,
    course_section: Option<String>,
    course_shortname: Option<String>,
    group_id: Option<String>,
    name: String,
    due_at: Option<i64>,
    status: Option<String>,
    submitted: Option<bool>,
    grade: Option<f64>,
    url: Option<String>,
    acknowledged_at: Option<String>,
}

#[derive(FromRow)]
struct ResourceRow {
    id: String,
    course_id: Option<String>,
    course_fullname: Option<String>,
    name: String,
    kind: String,
    mimetype: Option<String>,
    size: Option<i64>,
    url: String,
    acknowledged_at: Option<String>,
    local_path: Option<String>,
    group_id: Option<String>,
}

#[derive(FromRow)]
struct ScheduleRow {
    id: String,
    course_title: Option<String>,
    title: String,
    day_of_week: Option<i64>,
    start_time: Option<String>,
    end_time: Option<String>,
    room: Option<String>,
    building: Option<String>,
    instructor: Option<String>,
    group_id: Option<String>,
    starts_on: Option<String>,
    ends_on: Option<String>,
}

#[derive(FromRow)]
struct GradeRow {
    course_id: String,
    course_fullname: String,
    group_id: Option<String>,
    group_name: Option<String>,
    group_code: Option<String>,
    section: Option<String>,
    name: String,
    grade: Option<f64>,
    max_grade: Option<f64>,
    source: String,
}

#[derive(FromRow)]
struct TotalRow {
    course_fullname: String,
    total: Option<f64>,
    max_total: Option<f64>,
    source: String,
}

#[derive(FromRow)]
struct SyncRunRow {
    id: String,
    started_at: String,
    finished_at: Option<String>,
    status: String,
    requests: i64,
    errors_json: Option<String>,
}

#[derive(FromRow)]
struct ArchiveRow {
    id: String,
    kind: String,
    name: String,
    course: String,
    archived_at: String,
    url: Option<String>,
}

#[derive(FromRow)]
struct NewsRow {
    kind: String,
    id: String,
    course_title: Option<String>,
    group_id: Option<String>,
    title: String,
    body: String,
    published_at: Option<i64>,
    url: Option<String>,
}

impl From<TaskRow> for TaskDto {
    fn from(row: TaskRow) -> Self {
        Self {
            id: row.id,
            course_id: row.course_id,
            course_name: row.course_fullname,
            title: row.name,
            due_at: row.due_at,
            status: normalize_status(row.status.as_deref()),
            submitted: row.submitted.unwrap_or(false),
            grade: row.grade,
            url: row.url,
            is_new: row.acknowledged_at.is_none(),
            course_section: row.course_section,
            course_shortname: row.course_shortname,
            group_id: row.group_id,
        }
    }
}

impl From<ResourceRow> for ResourceDto {
    fn from(row: ResourceRow) -> Self {
        Self {
            id: row.id,
            course_id: row.course_id,
            course: row.course_fullname,
            title: row.name,
            kind: normalize_kind(&row.kind),
            mimetype: row.mimetype,
            size: row.size,
            url: row.url,
            is_new: row.acknowledged_at.is_none(),
            downloaded: row.local_path.is_some(),
            group_id: row.group_id,
        }
    }
}

impl From<ScheduleRow> for ScheduleEventDto {
    fn from(row: ScheduleRow) -> Self {
        Self {
            id: row.id,
            course: row.course_title,
            title: row.title,
            day: row.day_of_week,
            start: row.start_time,
            end: row.end_time,
            room: row.room,
            building: row.building,
            instructor: row.instructor,
            group_id: row.group_id,
            starts_on: row.starts_on,
            ends_on: row.ends_on,
        }
    }
}

async fn load_tasks(pool: &sqlx::SqlitePool) -> Cmd<Vec<TaskDto>> {
    let rows: Vec<TaskRow> = sqlx::query_as(
        "SELECT a.id, a.course_id, c.fullname AS course_fullname,
                c.section AS course_section, c.shortname AS course_shortname,
                c.group_id, a.name, a.due_at,
                a.status, a.submitted, a.grade, a.url, a.acknowledged_at
         FROM activities a
         JOIN courses c ON c.id = a.course_id
         WHERE a.archived_at IS NULL AND a.modtype IN ('assign', 'quiz')
         ORDER BY COALESCE(a.due_at, 0)",
    )
    .fetch_all(pool)
    .await
    .map_err(fail)?;

    Ok(rows.into_iter().map(TaskDto::from).collect())
}

async fn load_resources(state: &AppState) -> Cmd<Vec<ResourceDto>> {
    let rows: Vec<ResourceRow> = sqlx::query_as(
        "SELECT f.id, f.course_id, c.fullname AS course_fullname, f.name, f.kind,
                f.mimetype, f.size, f.url, f.acknowledged_at, f.local_path, c.group_id
         FROM files f
         LEFT JOIN courses c ON c.id = f.course_id
         WHERE f.archived_at IS NULL
         ORDER BY f.name",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(fail)?;

    Ok(rows.into_iter().map(ResourceDto::from).collect())
}

async fn load_schedule(state: &AppState) -> Cmd<Vec<ScheduleEventDto>> {
    let rows: Vec<ScheduleRow> = sqlx::query_as(
        "SELECT s.id, c.fullname AS course_title, s.title, s.day_of_week, s.start_time,
                s.end_time, s.room, s.building, s.instructor, c.group_id,
                s.starts_on, s.ends_on
         FROM schedule_events s
         LEFT JOIN courses c ON c.id = s.course_id
         ORDER BY s.day_of_week, s.start_time",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(fail)?;

    Ok(rows.into_iter().map(ScheduleEventDto::from).collect())
}

/// Whether a weekly block is given on that day. Dates compare as text because
/// they are stored as `YYYY-MM-DD`; a block without them has no known limit.
fn runs_on(event: &ScheduleEventDto, date: NaiveDate) -> bool {
    let date = date.format("%Y-%m-%d").to_string();
    event.starts_on.as_ref().is_none_or(|first| *first <= date)
        && event.ends_on.as_ref().is_none_or(|last| date <= *last)
}

/// Today plus the next six local days. Classes come from the weekly schedule,
/// within the dates of each block; tasks come from `due_at` mapped to the local day.
/// The window is exactly seven days so the interface can label the first two.
pub fn build_agenda(
    tasks: &[TaskDto],
    schedule: &[ScheduleEventDto],
    today: NaiveDate,
) -> Vec<AgendaDayDto> {
    (0..7)
        .map(|offset| {
            let date = today + Duration::days(offset);
            let weekday = i64::from(date.weekday().number_from_monday());

            let mut classes: Vec<ScheduleEventDto> = schedule
                .iter()
                .filter(|event| event.day == Some(weekday) && runs_on(event, date))
                .cloned()
                .collect();
            classes.sort_by(|left, right| left.start.cmp(&right.start));

            let due: Vec<TaskDto> = tasks
                .iter()
                .filter(|task| !task.submitted)
                .filter(|task| task.due_at.and_then(local_date) == Some(date))
                .cloned()
                .collect();

            AgendaDayDto {
                date: date.format("%Y-%m-%d").to_string(),
                weekday,
                classes,
                tasks: due,
            }
        })
        .collect()
}

fn local_date(epoch: i64) -> Option<NaiveDate> {
    Local
        .timestamp_opt(epoch, 0)
        .single()
        .map(|when| when.date_naive())
}

/// Orders the week from `today` and wraps into the next one, so a Friday still
/// sees Monday's class ahead.
fn next_classes(mut schedule: Vec<ScheduleEventDto>, today: NaiveDate) -> Vec<ScheduleEventDto> {
    let weekday = i64::from(today.weekday().number_from_monday());
    let offset = |event: &ScheduleEventDto| {
        let day = event.day.unwrap_or(weekday);
        (day - weekday).rem_euclid(7)
    };

    schedule.retain(|event| {
        event.day.is_some_and(|day| (1..=7).contains(&day))
            && runs_on(event, today + Duration::days(offset(event)))
    });
    schedule.sort_by(|left, right| {
        offset(left)
            .cmp(&offset(right))
            .then_with(|| left.start.cmp(&right.start))
    });

    schedule
}

/// What is left to hand in: every pending task, plus a quiz or an unconfirmed
/// one due between `now` and `soon`. Undated work goes last instead of being lost.
pub fn tasks_to_submit(tasks: &[TaskDto], now: i64, soon: i64) -> Vec<TaskDto> {
    let mut left: Vec<TaskDto> = tasks
        .iter()
        .filter(|task| !task.submitted)
        .filter(|task| match task.status.as_deref() {
            Some("pending") => true,
            Some("overdue" | "graded" | "informational") => false,
            _ => task.due_at.is_some_and(|due| (now..=soon).contains(&due)),
        })
        .cloned()
        .collect();
    left.sort_by_key(|task| task.due_at.unwrap_or(i64::MAX));
    left
}

#[tauri::command]
pub async fn get_dashboard(state: State<'_, AppState>) -> Cmd<DashboardDto> {
    let now = Utc::now().timestamp();
    let soon = now + Duration::days(7).num_seconds();

    let tasks = load_tasks(&state.pool).await?;
    let overdue: Vec<TaskDto> = tasks
        .iter()
        .filter(|task| task.status.as_deref() == Some("overdue"))
        .cloned()
        .collect();
    let due_soon: Vec<TaskDto> = tasks
        .iter()
        .filter(|task| !task.submitted && task.due_at.is_some_and(|due| due >= now && due <= soon))
        .cloned()
        .collect();

    let to_submit = tasks_to_submit(&tasks, now, soon);

    let schedule = load_schedule(&state).await?;
    let today = Local::now().date_naive();
    let agenda = build_agenda(&tasks, &schedule, today);
    let upcoming: Vec<ScheduleEventDto> =
        next_classes(schedule, today).into_iter().take(5).collect();

    let new_resources: Vec<ResourceDto> = load_resources(&state)
        .await?
        .into_iter()
        .filter(|resource| resource.is_new)
        .take(5)
        .collect();

    Ok(DashboardDto {
        overdue,
        due_soon,
        next_classes: upcoming,
        new_resources,
        agenda,
        to_submit,
    })
}

#[tauri::command]
pub async fn has_local_data(state: State<'_, AppState>) -> Cmd<bool> {
    Ok(state.repo.course_count().await? > 0)
}

#[tauri::command]
pub async fn list_courses(state: State<'_, AppState>) -> Cmd<Vec<CourseGroupDto>> {
    state.repo.list_course_groups().await
}

#[tauri::command]
pub async fn get_course(state: State<'_, AppState>, group_id: String) -> Cmd<CourseDetailDto> {
    let mut detail = state.repo.get_course_detail(&group_id).await?;

    for task in &mut detail.tasks {
        task.status = normalize_status(task.status.as_deref());
    }
    for resource in &mut detail.resources {
        resource.kind = normalize_kind(&resource.kind);
    }
    for block in &mut detail.schedule {
        block.title = normalize_schedule_title(&block.title);
    }

    Ok(to_contract(detail))
}

fn component_dto(row: crate::db::models::GradeComponent) -> contracts::GradeComponentDto {
    contracts::GradeComponentDto {
        id: row.id,
        parent_id: row.parent_id,
        crn: row.crn,
        code: row.code,
        title: row.title,
        weight: row.weight,
        score: row.score,
        max_score: row.max_score,
        grade: row.grade,
        grade_text: row.grade_text,
        percentage: row.percentage,
        must_pass: row.must_pass,
        stage: row.stage,
    }
}

pub fn to_contract(detail: crate::db::repo::CourseDetailDto) -> CourseDetailDto {
    let course = detail.group.name.clone();

    CourseDetailDto {
        group: detail.group,
        topics: detail
            .topics
            .into_iter()
            .map(|row| contracts::TopicDto {
                id: row.id,
                name: row.name,
            })
            .collect(),
        tasks: detail
            .tasks
            .into_iter()
            .map(|row| ActivityRow {
                id: row.id,
                name: row.name,
                modtype: row.modtype,
                status: row.status,
                due_at: row.due_at,
                url: row.url,
                acknowledged_at: row.acknowledged_at,
                section_id: row.section_id,
            })
            .collect(),
        resources: detail
            .resources
            .into_iter()
            .map(|row| FileRow {
                id: row.id,
                name: row.name,
                url: row.url,
                mimetype: row.mimetype,
                size: row.size,
                local_path: row.local_path,
            })
            .collect(),
        grades: detail
            .grades
            .into_iter()
            .map(|row| contracts::GradeRow {
                id: row.id,
                name: row.name,
                grade: row.grade,
                max_grade: row.max_grade,
                source: row.source,
            })
            .collect(),
        totals: detail
            .totals
            .into_iter()
            .map(|row| contracts::GradeTotalDto {
                course: course.clone(),
                total: row.total,
                max_total: row.max_total,
                source: row.source,
            })
            .collect(),
        components: detail.components.into_iter().map(component_dto).collect(),
        schedule: detail
            .schedule
            .into_iter()
            .map(|row| contracts::ScheduleRow {
                id: row.id,
                title: row.title,
                day_of_week: row.day_of_week,
                start_time: row.start_time,
                end_time: row.end_time,
                room: row.room,
                building: row.building,
                instructor: row.instructor,
            })
            .collect(),
    }
}

#[tauri::command]
pub async fn list_tasks(state: State<'_, AppState>, filter: TaskFilter) -> Cmd<Vec<TaskDto>> {
    let tasks = load_tasks(&state.pool).await?;

    Ok(tasks
        .into_iter()
        .filter(|task| match filter {
            TaskFilter::All => true,
            TaskFilter::Overdue => task.status.as_deref() == Some("overdue"),
            TaskFilter::Pending => task.status.as_deref() == Some("pending"),
            TaskFilter::Submitted => task.submitted,
            TaskFilter::Graded => task.grade.is_some(),
            TaskFilter::NoData => task.status.as_deref() == Some("no_data"),
            TaskFilter::Unconfirmed => task.status.as_deref() == Some("unconfirmed"),
            TaskFilter::Informational => task.status.as_deref() == Some("informational"),
        })
        .collect())
}

#[tauri::command]
pub async fn list_resources(
    state: State<'_, AppState>,
    filter: ResourceFilter,
) -> Cmd<Vec<ResourceDto>> {
    let resources = load_resources(&state).await?;

    Ok(resources
        .into_iter()
        .filter(|resource| match filter {
            ResourceFilter::All => true,
            ResourceFilter::New => resource.is_new,
            ResourceFilter::Downloaded => resource.downloaded,
        })
        .collect())
}

#[tauri::command]
pub async fn list_grades(state: State<'_, AppState>, term: Option<String>) -> Cmd<GradesDto> {
    grades_payload(&state.pool, &state.repo, term).await
}

/// The course label without Moodle's term prefix: the group name, with the
/// code and section apart so a lecture and its lab can be told apart.
fn grade_course_label(row: &GradeRow) -> (String, Option<String>) {
    let name = row
        .group_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| row.course_fullname.clone());
    let section = match (row.group_code.as_deref(), row.section.as_deref()) {
        (Some(code), Some(section)) => Some(format!("{code}-{section}")),
        (Some(code), None) => Some(code.to_string()),
        (None, Some(section)) => Some(section.to_string()),
        (None, None) => None,
    };
    (name, section)
}

pub async fn grades_payload(
    pool: &sqlx::SqlitePool,
    repo: &crate::db::repo::Repo,
    term: Option<String>,
) -> Result<GradesDto, AppError> {
    let terms: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT term FROM grade_items ORDER BY term DESC")
            .fetch_all(pool)
            .await
            .map_err(fail)?;

    let selected = term
        .or_else(|| terms.first().cloned())
        .unwrap_or_else(|| "202620".to_string());

    let banner: Vec<GradeRow> = sqlx::query_as(
        "SELECT g.course_id, c.fullname AS course_fullname, c.group_id,
                cg.name AS group_name, cg.code AS group_code, c.section,
                g.name, g.grade, g.max_grade, g.source
         FROM grade_items g
         JOIN courses c ON c.id = g.course_id
         LEFT JOIN course_groups cg ON cg.id = c.group_id
         WHERE g.source = 'banner' AND g.term = ?
         ORDER BY COALESCE(cg.name, c.fullname), c.section",
    )
    .bind(&selected)
    .fetch_all(pool)
    .await
    .map_err(fail)?;

    let components: Vec<crate::db::models::GradeComponent> = sqlx::query_as(
        "SELECT * FROM grade_components
         WHERE term = ?
         ORDER BY course_id, position",
    )
    .bind(&selected)
    .fetch_all(pool)
    .await
    .map_err(fail)?;

    let totals: Vec<TotalRow> = sqlx::query_as(
        "SELECT c.fullname AS course_fullname, t.total, t.max_total, t.source
         FROM grade_totals t
         JOIN courses c ON c.id = t.course_id
         WHERE t.source = 'moodle'
         ORDER BY c.fullname",
    )
    .fetch_all(pool)
    .await
    .map_err(fail)?;

    let gpa = repo.gpa_for(&selected).await?;

    Ok(GradesDto {
        term: selected,
        terms,
        banner: banner
            .into_iter()
            .map(|row| {
                let (course, section) = grade_course_label(&row);
                let components = components
                    .iter()
                    .filter(|component| component.course_id == row.course_id)
                    .cloned()
                    .map(component_dto)
                    .collect();
                GradeRowDto {
                    course,
                    name: row.name,
                    grade: row.grade,
                    max_grade: row.max_grade,
                    source: row.source,
                    group_id: row.group_id,
                    section,
                    components,
                }
            })
            .collect(),
        moodle_totals: totals
            .into_iter()
            .map(|row| GradeTotalDto {
                course: row.course_fullname,
                total: row.total,
                max_total: row.max_total,
                source: row.source,
            })
            .collect(),
        gpa,
    })
}

#[tauri::command]
pub async fn get_schedule(state: State<'_, AppState>) -> Cmd<Vec<ScheduleEventDto>> {
    let mut events = load_schedule(&state).await?;
    for event in &mut events {
        event.title = normalize_schedule_title(&event.title);
    }
    Ok(events)
}

#[tauri::command]
pub async fn list_news(state: State<'_, AppState>) -> Cmd<Vec<NewsItemDto>> {
    news_items(&state.pool).await
}

pub async fn news_items(pool: &sqlx::SqlitePool) -> Cmd<Vec<NewsItemDto>> {
    let rows: Vec<NewsRow> = sqlx::query_as(
        "SELECT 'announcement' AS kind, a.id, c.fullname AS course_title, c.group_id,
                a.title, a.body, a.published_at, a.url
         FROM announcements a
         LEFT JOIN courses c ON c.id = a.course_id
         WHERE a.acknowledged_at IS NULL
         UNION ALL
         SELECT 'file', f.id, c.fullname, c.group_id, f.name, '', NULL, NULL
         FROM files f
         LEFT JOIN courses c ON c.id = f.course_id
         WHERE f.acknowledged_at IS NULL AND f.archived_at IS NULL
         UNION ALL
         SELECT 'activity', a.id, c.fullname, c.group_id, a.name, a.description, a.due_at, NULL
         FROM activities a
         LEFT JOIN courses c ON c.id = a.course_id
         WHERE a.acknowledged_at IS NULL AND a.archived_at IS NULL
           AND a.modtype IN ('assign', 'quiz')
         ORDER BY published_at DESC
         LIMIT 100",
    )
    .fetch_all(pool)
    .await
    .map_err(fail)?;

    Ok(rows
        .into_iter()
        .map(|row| NewsItemDto {
            id: row.id,
            course: row.course_title,
            group_id: row.group_id,
            title: row.title,
            body: row.body,
            published_at: row.published_at,
            kind: row.kind,
            url: row.url,
        })
        .collect())
}

#[tauri::command]
pub async fn acknowledge(state: State<'_, AppState>, kind: NewsKind, id: String) -> Cmd<()> {
    crate::sync::acknowledge(&state.pool, kind.as_str(), &id).await
}

#[tauri::command]
pub async fn acknowledge_all(state: State<'_, AppState>, kind: Option<NewsKind>) -> Cmd<u64> {
    crate::sync::acknowledge_all(&state.pool, kind.map(NewsKind::as_str)).await
}

#[derive(FromRow)]
struct SearchRow {
    kind: String,
    entity_id: String,
    title: String,
    body: String,
    group_id: Option<String>,
    course: Option<String>,
    url: Option<String>,
}

/// FTS5 expression for what the user typed: every alphanumeric run becomes a
/// quoted prefix, joined with AND. Quoting keeps operators such as `OR`, `-` or
/// `NEAR(` out of the query, and prefixes let `asociacion` still find
/// `asociación` after diacritics are folded.
pub fn fts_query(input: &str) -> Option<String> {
    let tokens: Vec<String> = input
        .split_whitespace()
        .map(|token| {
            token
                .chars()
                .filter(|character| character.is_alphanumeric())
                .collect::<String>()
        })
        .filter(|token| !token.is_empty())
        .take(8)
        .collect();

    if tokens.is_empty() {
        return None;
    }

    Some(
        tokens
            .iter()
            .map(|token| format!("\"{token}\"*"))
            .collect::<Vec<_>>()
            .join(" AND "),
    )
}

pub async fn search_hits(pool: &sqlx::SqlitePool, cleaned: &str) -> Cmd<Vec<SearchHitDto>> {
    let Some(expression) = fts_query(cleaned) else {
        return Ok(Vec::new());
    };

    let rows: Vec<SearchRow> = sqlx::query_as(
        "SELECT search_index.kind, search_index.entity_id,
                search_index.title, search_index.body,
                c.group_id AS group_id, c.fullname AS course, an.url AS url
         FROM search_index
         LEFT JOIN activities a
           ON search_index.kind = 'activity' AND a.id = search_index.entity_id
         LEFT JOIN files f
           ON search_index.kind = 'file' AND f.id = search_index.entity_id
         LEFT JOIN announcements an
           ON search_index.kind = 'announcement' AND an.id = search_index.entity_id
         LEFT JOIN courses c
           ON c.id = COALESCE(a.course_id, f.course_id, an.course_id)
         WHERE search_index MATCH ?
           -- Moodle's page of a file repeats the file under the same name.
           AND NOT (a.modtype IS 'resource' AND EXISTS (
             SELECT 1 FROM files twin
             WHERE twin.course_id = a.course_id AND twin.name = a.name
               AND twin.archived_at IS NULL))
         ORDER BY bm25(search_index, 0.0, 0.0, 10.0, 1.0), search_index.title
         LIMIT 50",
    )
    .bind(expression)
    .fetch_all(pool)
    .await
    .map_err(fail)?;

    Ok(rows
        .into_iter()
        .map(|row| SearchHitDto {
            kind: row.kind,
            id: row.entity_id,
            title: row.title,
            body: row.body,
            group_id: row.group_id,
            course: row.course,
            url: row.url,
        })
        .collect())
}

/// `remember` keeps the query among the recent ones. The interface searches
/// while the user types, and those half words are not worth keeping.
#[tauri::command]
pub async fn search(
    state: State<'_, AppState>,
    query: String,
    remember: bool,
) -> Cmd<SearchResultsDto> {
    let cleaned: String = query
        .chars()
        .filter(|character| character.is_alphanumeric() || character.is_whitespace())
        .collect();
    let cleaned = cleaned.trim();

    if cleaned.is_empty() {
        return Ok(SearchResultsDto {
            query,
            total: 0,
            items: Vec::new(),
        });
    }

    let items = search_hits(&state.pool, cleaned).await?;

    if remember
        && let Err(error) = state
            .repo
            .remember_search(cleaned, &Utc::now().to_rfc3339())
            .await
    {
        tracing::warn!(%error, "could not remember the search");
    }

    Ok(SearchResultsDto {
        query,
        total: items.len(),
        items,
    })
}

#[tauri::command]
pub async fn recent_searches(state: State<'_, AppState>) -> Cmd<Vec<String>> {
    state.repo.recent_searches().await
}

#[tauri::command]
pub async fn export_calendar(state: State<'_, AppState>) -> Cmd<String> {
    let tasks = load_tasks(&state.pool).await?;
    let schedule = load_schedule(&state).await?;
    let folder = state.repo.downloads_dir(&state.downloads_fallback).await?;

    let ics =
        crate::calendar::calendar_ics(&tasks, &schedule, Local::now().date_naive(), Utc::now());
    let path = crate::calendar::write_calendar(&folder, &ics).await?;

    Ok(path.display().to_string())
}

/// Newest first, capped so the Settings screen stays small. A stored payload
/// that does not decode leaves the run without errors rather than failing.
pub async fn load_sync_runs(
    pool: &sqlx::SqlitePool,
    limit: i64,
) -> Cmd<Vec<contracts::SyncRunDto>> {
    let limit = limit.clamp(1, 100);
    let rows: Vec<SyncRunRow> = sqlx::query_as(
        "SELECT id, started_at, finished_at, status, requests, errors_json
             FROM sync_runs ORDER BY started_at DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(fail)?;

    Ok(rows
        .into_iter()
        .map(|row| contracts::SyncRunDto {
            id: row.id,
            started_at: row.started_at,
            finished_at: row.finished_at,
            status: row.status,
            requests: row.requests,
            errors: row
                .errors_json
                .and_then(|json| serde_json::from_str(&json).ok())
                .unwrap_or_default(),
        })
        .collect())
}

#[tauri::command]
pub async fn list_sync_runs(
    state: State<'_, AppState>,
    limit: Option<i64>,
) -> Cmd<Vec<contracts::SyncRunDto>> {
    load_sync_runs(&state.pool, limit.unwrap_or(10)).await
}

/// Last stored health per source, in the connection order. A row with an
/// unknown source is skipped instead of failing the whole screen.
pub async fn load_source_status(pool: &sqlx::SqlitePool) -> Cmd<Vec<contracts::SourceStatusDto>> {
    let rows: Vec<crate::db::models::SourceStatus> =
        sqlx::query_as("SELECT source, state, last_checked_at, last_error FROM source_status")
            .fetch_all(pool)
            .await
            .map_err(fail)?;

    let mut rows: Vec<contracts::SourceStatusDto> = rows
        .into_iter()
        .filter_map(|row| {
            let source = match row.source.as_str() {
                "moodle" => contracts::Source::Moodle,
                "ellucian" => contracts::Source::Ellucian,
                "banner" => contracts::Source::Banner,
                _ => return None,
            };
            Some(contracts::SourceStatusDto {
                source,
                state: row.state,
                last_checked_at: row.last_checked_at,
                last_error: row.last_error,
            })
        })
        .collect();

    rows.sort_by_key(|row| match row.source {
        contracts::Source::Moodle => 0,
        contracts::Source::Ellucian => 1,
        contracts::Source::Banner => 2,
    });

    Ok(rows)
}

#[tauri::command]
pub async fn list_source_status(
    state: State<'_, AppState>,
) -> Cmd<Vec<contracts::SourceStatusDto>> {
    load_source_status(&state.pool).await
}

/// Everything the sources stopped publishing, newest first. The rows stay
/// until the retention window purges them.
pub async fn load_archive(pool: &sqlx::SqlitePool) -> Cmd<Vec<contracts::ArchiveEntryDto>> {
    let rows: Vec<ArchiveRow> = sqlx::query_as(
        "SELECT a.id, 'task' AS kind, a.name, c.fullname AS course, a.archived_at, a.url
         FROM activities a JOIN courses c ON c.id = a.course_id
         WHERE a.archived_at IS NOT NULL
         UNION ALL
         SELECT f.id, 'resource' AS kind, f.name, COALESCE(c.fullname, '') AS course,
                f.archived_at, f.url
         FROM files f LEFT JOIN courses c ON c.id = f.course_id
         WHERE f.archived_at IS NOT NULL
         ORDER BY archived_at DESC, name",
    )
    .fetch_all(pool)
    .await
    .map_err(fail)?;

    Ok(rows
        .into_iter()
        .map(|row| contracts::ArchiveEntryDto {
            id: row.id,
            kind: row.kind,
            name: row.name,
            course: row.course,
            archived_at: row.archived_at,
            url: row.url,
        })
        .collect())
}

#[tauri::command]
pub async fn list_archive(state: State<'_, AppState>) -> Cmd<Vec<contracts::ArchiveEntryDto>> {
    load_archive(&state.pool).await
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Cmd<SettingsDto> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT key, value FROM settings")
        .fetch_all(&state.pool)
        .await
        .map_err(fail)?;

    let mut settings = SettingsDto::default();
    for (key, value) in rows {
        match key.as_str() {
            "sync_interval_minutes" => settings.sync_interval_minutes = value.parse().unwrap_or(30),
            "archive_retention_days" => {
                settings.archive_retention_days = value
                    .parse()
                    .unwrap_or_else(|_| contracts::default_archive_retention_days())
            }
            "downloads_dir" => settings.downloads_dir = value,
            "theme" => settings.theme = value,
            "notifications" => settings.notifications = value == "true",
            "language" => settings.language = normalize_language(&value),
            _ => {}
        }
    }

    settings.language = normalize_language(&settings.language);

    if settings.downloads_dir.is_empty() {
        settings.downloads_dir = state.downloads_fallback.display().to_string();
    }

    Ok(settings)
}

#[tauri::command]
pub async fn save_settings(state: State<'_, AppState>, settings: SettingsDto) -> Cmd<()> {
    let language = normalize_language(&settings.language);
    let pairs = [
        (
            "sync_interval_minutes",
            settings.sync_interval_minutes.to_string(),
        ),
        (
            "archive_retention_days",
            settings.archive_retention_days.to_string(),
        ),
        ("downloads_dir", settings.downloads_dir),
        ("theme", settings.theme),
        ("notifications", settings.notifications.to_string()),
        ("language", language),
    ];

    for (key, value) in pairs {
        upsert_setting(&state.pool, key, &value).await?;
    }

    Ok(())
}

#[tauri::command]
pub async fn set_language(state: State<'_, AppState>, language: String) -> Cmd<()> {
    let language = normalize_language(&language);
    upsert_setting(&state.pool, "language", &language).await
}

fn normalize_theme(theme: &str) -> &'static str {
    match theme {
        "light" => "light",
        "dark" => "dark",
        _ => "system",
    }
}

#[tauri::command]
pub async fn set_theme(state: State<'_, AppState>, theme: String) -> Cmd<()> {
    upsert_setting(&state.pool, "theme", normalize_theme(&theme)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_themes_are_stored() {
        assert_eq!(normalize_theme("light"), "light");
        assert_eq!(normalize_theme("dark"), "dark");
        assert_eq!(normalize_theme("system"), "system");
        assert_eq!(normalize_theme("nonsense"), "system");
    }

    #[test]
    fn task_row_keeps_the_course_section() {
        let row = TaskRow {
            id: "assign:1".into(),
            course_id: "c1".into(),
            course_fullname: "Mineria de Datos".into(),
            course_section: Some("00G".into()),
            course_shortname: Some("30061.202620".into()),
            group_id: None,
            name: "Actividad 1".into(),
            due_at: None,
            status: Some("pending".into()),
            submitted: Some(false),
            grade: None,
            url: None,
            acknowledged_at: None,
        };

        let dto = TaskDto::from(row);
        assert_eq!(dto.course_section.as_deref(), Some("00G"));
        assert_eq!(dto.course_shortname.as_deref(), Some("30061.202620"));
    }

    #[tokio::test]
    async fn load_tasks_carries_the_course_section_and_shortname() {
        let pool = crate::db::connect(std::path::Path::new(":memory:"))
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();

        for statement in [
            "INSERT INTO course_groups (id, code, name) VALUES ('g1', 'IGR-00167', 'Minería de Datos')",
            "INSERT INTO courses (id, group_id, source, fullname, section, shortname)
             VALUES ('c1', 'g1', 'moodle', 'Semestre Pregrado 2026 - 2 Minería de Datos', '00G', '30061.202620')",
            "INSERT INTO activities (id, course_id, name, modtype, status)
             VALUES ('assign:1', 'c1', 'Actividad 1', 'assign', 'pending')",
        ] {
            sqlx::query(statement).execute(&pool).await.unwrap();
        }

        let tasks = load_tasks(&pool).await.unwrap();

        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].id, "assign:1");
        assert_eq!(tasks[0].course_section.as_deref(), Some("00G"));
        assert_eq!(tasks[0].course_shortname.as_deref(), Some("30061.202620"));
    }

    #[tokio::test]
    async fn grades_carry_the_group_label_and_every_component() {
        let pool = crate::db::connect(std::path::Path::new(":memory:"))
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();
        let repo = crate::db::repo::Repo::new(pool.clone());

        for statement in [
            "INSERT INTO course_groups (id, code, name) VALUES ('g1', 'IGR-00167', 'Minería de Datos')",
            "INSERT INTO courses (id, group_id, source, fullname, section, banner_crn)
             VALUES ('c1', 'g1', 'moodle', 'Semestre Pregrado 2026 - 2 Minería de Datos (IGR-00167-00G)', '00G', '30061')",
            "INSERT INTO grade_items (id, course_id, term, name, source)
             VALUES ('banner:202620:30061', 'c1', '202620', 'Minería De Datos', 'banner')",
        ] {
            sqlx::query(statement).execute(&pool).await.unwrap();
        }
        let component =
            |id: &str, parent: Option<&str>, position: i64| crate::db::models::GradeComponent {
                id: id.into(),
                course_id: "c1".into(),
                term: "202620".into(),
                crn: "30061".into(),
                parent_id: parent.map(str::to_string),
                title: id.into(),
                weight: Some(50.0),
                score: None,
                max_score: None,
                grade: Some(6.0),
                percentage: None,
                must_pass: None,
                stage: None,
                position,
                updated_at: None,
                code: id.into(),
                grade_text: Some("6,0".into()),
            };
        repo.replace_grade_components(
            "c1",
            "202620",
            "30061",
            &[
                component("CPR", None, 0),
                component("CPR:1", Some("CPR"), 1),
                component("NEX", None, 2),
            ],
        )
        .await
        .unwrap();

        let grades = grades_payload(&pool, &repo, None).await.unwrap();

        let row = &grades.banner[0];
        assert_eq!(row.course, "Minería de Datos");
        assert_eq!(row.section.as_deref(), Some("IGR-00167-00G"));
        assert_eq!(row.group_id.as_deref(), Some("g1"));
        assert_eq!(
            row.components
                .iter()
                .map(|c| c.code.as_str())
                .collect::<Vec<_>>(),
            ["CPR", "CPR:1", "NEX"],
            "children are listed after their parent"
        );
    }

    #[test]
    fn normalizes_language_tags() {
        assert_eq!(normalize_language("en"), "en");
        assert_eq!(normalize_language("es"), "es");
        assert_eq!(normalize_language("ES"), "es");
        assert_eq!(normalize_language("fr"), "fr");
        assert_eq!(normalize_language("pt-BR"), "pt-br");
        assert_eq!(normalize_language("EN"), "en");
        assert_eq!(normalize_language(""), "en");
        assert_eq!(normalize_language("not a language"), "en");
    }

    #[test]
    fn normalizes_legacy_status_values() {
        assert_eq!(
            normalize_status(Some("atrasada")).as_deref(),
            Some("overdue")
        );
        assert_eq!(
            normalize_status(Some("pendiente")).as_deref(),
            Some("pending")
        );
        assert_eq!(
            normalize_status(Some("overdue")).as_deref(),
            Some("overdue")
        );
        assert_eq!(normalize_status(None), None);
    }

    #[test]
    fn normalizes_legacy_file_kind() {
        assert_eq!(normalize_kind("archivo"), "file");
        assert_eq!(normalize_kind("file"), "file");
    }

    #[test]
    fn normalizes_legacy_schedule_title() {
        assert_eq!(normalize_schedule_title("Clase"), "");
        assert_eq!(
            normalize_schedule_title("Minería de Datos"),
            "Minería de Datos"
        );
    }

    fn sample_detail() -> crate::db::repo::CourseDetailDto {
        use crate::db::models::{Activity, FileItem, GradeItem, GradeTotal, ScheduleEvent};

        crate::db::repo::CourseDetailDto {
            group: CourseGroupDto {
                id: "group-1".into(),
                code: "MAT101".into(),
                name: "Calculo I".into(),
                sections: Vec::new(),
            },
            topics: Vec::new(),
            tasks: vec![Activity {
                id: "task-1".into(),
                course_id: "course-1".into(),
                section_id: Some("section-1".into()),
                cmid: Some(42),
                name: "Lab 1".into(),
                modtype: "assign".into(),
                url: Some("https://moodle.test/mod/assign/view.php?id=42".into()),
                due_at: Some(1_760_000_000),
                open_at: None,
                cutoff_at: None,
                status: Some("overdue".into()),
                submitted: Some(false),
                graded: Some(false),
                grade: None,
                max_grade: Some(100.0),
                description: "Report attached".into(),
                content_hash: Some("hash".into()),
                first_seen_at: Some("2026-11-01T10:00:00Z".into()),
                acknowledged_at: Some("2026-11-20T10:00:00Z".into()),
                archived_at: None,
                last_seen_at: Some("2026-11-24T10:00:00Z".into()),
            }],
            resources: vec![FileItem {
                id: "file-1".into(),
                activity_id: Some("task-1".into()),
                course_id: Some("course-1".into()),
                name: "guia.pdf".into(),
                url: "https://moodle.test/pluginfile.php/1/guia.pdf".into(),
                mimetype: Some("application/pdf".into()),
                size: Some(2048),
                kind: "file".into(),
                sha256: Some("abc".into()),
                local_path: Some("C:\\Users\\test\\Downloads\\guia.pdf".into()),
                first_seen_at: Some("2026-11-01T10:00:00Z".into()),
                acknowledged_at: None,
                archived_at: None,
                last_seen_at: Some("2026-11-24T10:00:00Z".into()),
            }],
            grades: vec![GradeItem {
                id: "grade-1".into(),
                course_id: "course-1".into(),
                term: "202620".into(),
                name: "Certamen 1".into(),
                category: Some("Pruebas".into()),
                grade: Some(5.5),
                max_grade: Some(7.0),
                weight: Some(30.0),
                contribution: Some(1.65),
                source: "banner".into(),
                raw_json: Some("{}".into()),
            }],
            totals: vec![GradeTotal {
                course_id: "course-1".into(),
                term: "202620".into(),
                total: Some(6.5),
                max_total: Some(7.0),
                source: "banner".into(),
                updated_at: Some("2026-11-24T10:00:00Z".into()),
            }],
            components: Vec::new(),
            schedule: vec![ScheduleEvent {
                id: "slot-1".into(),
                course_id: Some("course-1".into()),
                title: "Clase".into(),
                day_of_week: Some(2),
                start_time: Some("08:30".into()),
                end_time: Some("10:00".into()),
                room: Some("A-201".into()),
                building: Some("Edificio A".into()),
                instructor: Some("Ana Perez".into()),
                term: Some("202620".into()),
                raw_json: Some("{}".into()),
                starts_on: Some("2026-08-10".into()),
                ends_on: Some("2026-12-31".into()),
            }],
        }
    }

    #[test]
    fn get_course_payload_matches_the_contract() {
        let contract = to_contract(sample_detail());

        let json = serde_json::to_string(&contract).unwrap();
        let parsed: CourseDetailDto = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed, contract);
        assert_eq!(parsed.group.name, "Calculo I");
        assert_eq!(parsed.tasks.len(), 1);
        assert_eq!(parsed.resources.len(), 1);
        assert_eq!(parsed.grades.len(), 1);
        assert_eq!(parsed.totals.len(), 1);
        assert_eq!(parsed.totals[0].source, "banner");
        assert_eq!(parsed.totals[0].course, "Calculo I");
        assert_eq!(parsed.schedule.len(), 1);
        assert_eq!(parsed.tasks[0].status.as_deref(), Some("overdue"));
        assert_eq!(
            parsed.tasks[0].acknowledged_at.as_deref(),
            Some("2026-11-20T10:00:00Z")
        );
        assert_eq!(
            parsed.resources[0].local_path.as_deref(),
            Some("C:\\Users\\test\\Downloads\\guia.pdf")
        );
        assert_eq!(parsed.grades[0].grade, Some(5.5));
        assert_eq!(parsed.schedule[0].day_of_week, Some(2));
        assert_eq!(parsed.tasks[0].section_id.as_deref(), Some("section-1"));

        for hidden in [
            "course_id",
            "submitted",
            "description",
            "sha256",
            "raw_json",
            "term",
        ] {
            assert!(!json.contains(hidden), "{hidden} leaked into {json}");
        }
    }

    fn class(day: i64, start: &str) -> ScheduleEventDto {
        ScheduleEventDto {
            title: format!("clase {day} {start}"),
            day: Some(day),
            start: Some(start.to_string()),
            ..Default::default()
        }
    }

    fn days(schedule: &[ScheduleEventDto]) -> Vec<Option<i64>> {
        schedule.iter().map(|event| event.day).collect()
    }

    /// November 2026 starts on a Sunday, so the 1st plus N is weekday N.
    fn on_weekday(weekday: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, 1 + weekday).expect("a date")
    }

    #[test]
    fn a_finished_block_is_not_a_next_class() {
        let mut last_friday = class(5, "09:00");
        last_friday.ends_on = Some("2026-11-06".into());
        let mut ended = class(1, "08:00");
        ended.ends_on = Some("2026-11-06".into());

        let ordered = next_classes(vec![ended, last_friday], on_weekday(5));

        assert_eq!(days(&ordered), vec![Some(5)]);
    }

    #[test]
    fn wraps_next_classes_into_the_next_week() {
        let schedule = vec![class(1, "08:00"), class(3, "10:00"), class(5, "09:00")];

        let ordered = next_classes(schedule, on_weekday(5));

        assert_eq!(days(&ordered), vec![Some(5), Some(1), Some(3)]);
    }

    #[test]
    fn keeps_classes_of_the_current_day_in_time_order() {
        let schedule = vec![class(2, "12:00"), class(2, "08:00"), class(4, "09:00")];

        let ordered = next_classes(schedule, on_weekday(2));

        let starts: Vec<Option<&str>> =
            ordered.iter().map(|event| event.start.as_deref()).collect();
        assert_eq!(starts, vec![Some("08:00"), Some("12:00"), Some("09:00")]);
    }

    #[test]
    fn drops_classes_without_a_weekday() {
        let schedule = vec![ScheduleEventDto::default(), class(2, "08:00")];

        let ordered = next_classes(schedule, on_weekday(1));

        assert_eq!(days(&ordered), vec![Some(2)]);
    }

    #[tokio::test]
    async fn upsert_setting_writes_only_the_requested_key() {
        let pool = crate::db::connect(std::path::Path::new(":memory:"))
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();

        upsert_setting(&pool, "language", "es").await.unwrap();
        upsert_setting(&pool, "theme", "dark").await.unwrap();

        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT key, value FROM settings ORDER BY key")
                .fetch_all(&pool)
                .await
                .unwrap();

        assert_eq!(
            rows,
            vec![
                ("language".to_string(), "es".to_string()),
                ("theme".to_string(), "dark".to_string()),
            ]
        );
    }

    #[tokio::test]
    async fn recent_sync_runs_decode_their_errors_newest_first() {
        let pool = crate::db::connect(std::path::Path::new(":memory:"))
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();

        for (id, started, status, errors) in [
            ("run-1", "2026-11-27T10:00:00Z", "ok", None),
            (
                "run-2",
                "2026-11-28T10:00:00Z",
                "partial",
                Some(r#"["banner: no session"]"#),
            ),
        ] {
            sqlx::query(
                "INSERT INTO sync_runs (id, started_at, status, requests, errors_json)
                 VALUES (?, ?, ?, 7, ?)",
            )
            .bind(id)
            .bind(started)
            .bind(status)
            .bind(errors)
            .execute(&pool)
            .await
            .unwrap();
        }

        let runs = load_sync_runs(&pool, 10).await.unwrap();

        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].id, "run-2");
        assert_eq!(runs[0].status, "partial");
        assert_eq!(runs[0].requests, 7);
        assert_eq!(runs[0].errors, ["banner: no session"]);
        assert!(runs[1].errors.is_empty());

        assert_eq!(load_sync_runs(&pool, 1).await.unwrap().len(), 1);
        assert_eq!(load_sync_runs(&pool, 0).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn the_archive_lists_archived_tasks_and_files_newest_first() {
        let pool = crate::db::connect(std::path::Path::new(":memory:"))
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();

        for statement in [
            "INSERT INTO course_groups (id, code, name) VALUES ('g1', 'IGR-1', 'Mineria')",
            "INSERT INTO courses (id, group_id, source, fullname) VALUES ('c1', 'g1', 'moodle', 'Mineria')",
            "INSERT INTO activities (id, course_id, name, modtype, url, archived_at)
             VALUES ('task-1', 'c1', 'Taller 1', 'assign', 'https://x/t1', '2026-11-20T10:00:00Z')",
            "INSERT INTO activities (id, course_id, name, modtype)
             VALUES ('task-live', 'c1', 'Vigente', 'assign')",
            "INSERT INTO files (id, course_id, name, url, kind, archived_at)
             VALUES ('file-1', 'c1', 'Guia.pdf', 'https://x/g', 'file', '2026-11-25T10:00:00Z')",
        ] {
            sqlx::query(statement).execute(&pool).await.unwrap();
        }

        let rows = load_archive(&pool).await.unwrap();

        assert_eq!(
            rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["file-1", "task-1"]
        );
        assert_eq!(rows[0].kind, "resource");
        assert_eq!(rows[0].course, "Mineria");
        assert_eq!(rows[0].url.as_deref(), Some("https://x/g"));
        assert_eq!(rows[1].kind, "task");
    }

    #[tokio::test]
    async fn source_status_comes_back_in_source_order() {
        let pool = crate::db::connect(std::path::Path::new(":memory:"))
            .await
            .unwrap();
        crate::db::migrate(&pool).await.unwrap();

        for (source, state, error) in [
            ("banner", "failed", Some("no session")),
            ("moodle", "ok", None),
            ("ellucian", "failed", None),
        ] {
            sqlx::query(
                "INSERT INTO source_status (source, state, last_checked_at, last_error)
                 VALUES (?, ?, ?, ?)",
            )
            .bind(source)
            .bind(state)
            .bind("2026-12-03T10:00:00Z")
            .bind(error)
            .execute(&pool)
            .await
            .unwrap();
        }

        let rows = load_source_status(&pool).await.unwrap();

        assert_eq!(
            rows.iter().map(|row| row.source).collect::<Vec<_>>(),
            vec![
                contracts::Source::Moodle,
                contracts::Source::Ellucian,
                contracts::Source::Banner
            ]
        );
        assert_eq!(rows[2].state, "failed");
        assert_eq!(rows[2].last_error.as_deref(), Some("no session"));
        assert_eq!(
            rows[0].last_checked_at.as_deref(),
            Some("2026-12-03T10:00:00Z")
        );
    }
}
