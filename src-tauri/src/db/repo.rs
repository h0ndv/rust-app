use std::path::{Path, PathBuf};

use serde::Serialize;
use sqlx::SqlitePool;

use crate::db::models::{
    Activity, Announcement, Course, CourseGroup, FileItem, GradeComponent, GradeGpa, GradeItem,
    GradeTotal, ScheduleEvent, Section, SourceStatus, SyncRun,
};
use crate::error::AppError;

pub use contracts::{CourseGroupDto, CourseSectionDto};

const UPSERT_COURSE: &str = "INSERT INTO courses (
        id, group_id, source, moodle_id, banner_crn, shortname, fullname,
        section, term, teacher, moodle_url, banner_url, last_synced_at
     ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
     ON CONFLICT(id) DO UPDATE SET
        group_id = excluded.group_id,
        source = excluded.source,
        moodle_id = excluded.moodle_id,
        banner_crn = excluded.banner_crn,
        shortname = excluded.shortname,
        fullname = excluded.fullname,
        section = excluded.section,
        term = excluded.term,
        teacher = excluded.teacher,
        moodle_url = excluded.moodle_url,
        banner_url = excluded.banner_url,
        last_synced_at = COALESCE(excluded.last_synced_at, courses.last_synced_at)";

/// Where a course publishes its announcements; no `url` means it has no forum.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct NewsForum {
    pub url: Option<String>,
    pub checked_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CourseDetailDto {
    pub group: CourseGroupDto,
    pub topics: Vec<Section>,
    pub tasks: Vec<Activity>,
    pub resources: Vec<FileItem>,
    pub grades: Vec<GradeItem>,
    pub totals: Vec<GradeTotal>,
    pub components: Vec<GradeComponent>,
    pub schedule: Vec<ScheduleEvent>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ActivitySnapshot {
    pub content_hash: Option<String>,
    pub submitted: Option<bool>,
    pub graded: Option<bool>,
    pub grade: Option<f64>,
    pub open_at: Option<i64>,
    pub due_at: Option<i64>,
    pub cutoff_at: Option<i64>,
    pub description: String,
    pub page_read_at: Option<String>,
}

#[derive(sqlx::FromRow)]
struct SectionRow {
    id: String,
    fullname: String,
    shortname: Option<String>,
    section: Option<String>,
    term: Option<String>,
    teacher: Option<String>,
    source: String,
    banner_crn: Option<String>,
    next_due_at: Option<i64>,
    pending_tasks: i64,
}

#[derive(Clone)]
pub struct Repo {
    pool: SqlitePool,
}

impl Repo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub async fn course_count(&self) -> Result<i64, AppError> {
        sqlx::query_scalar("SELECT count(*) FROM courses")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not count courses: {e}")))
    }

    pub async fn sync_interval_minutes(&self) -> Result<u64, AppError> {
        let value: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
            .bind("sync_interval_minutes")
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not read the interval: {e}")))?;

        Ok(value
            .and_then(|value| value.trim().parse::<u64>().ok())
            .unwrap_or(30)
            .clamp(5, 24 * 60))
    }

    /// Days an archived task or resource is kept before the sync purges it.
    /// Zero means keep everything.
    pub async fn archive_retention_days(&self) -> Result<u32, AppError> {
        let value: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
            .bind("archive_retention_days")
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not read the retention: {e}")))?;

        Ok(value
            .and_then(|value| value.trim().parse::<u32>().ok())
            .unwrap_or(90))
    }

    /// The interface language saved in Settings. The tray reads it once at
    /// startup, so the native menu matches before the webview exists.
    pub async fn language(&self) -> Result<String, AppError> {
        let value: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
            .bind("language")
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not read the language: {e}")))?;

        Ok(value
            .map(|value| crate::commands::data::normalize_language(&value))
            .unwrap_or_else(|| "en".to_string()))
    }

    pub async fn downloads_dir(&self, fallback: &Path) -> Result<PathBuf, AppError> {
        let value: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
            .bind("downloads_dir")
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not read the folder: {e}")))?;

        let value = value.unwrap_or_default();
        let value = value.trim();

        if value.is_empty() {
            Ok(fallback.to_path_buf())
        } else {
            Ok(PathBuf::from(value))
        }
    }

    pub async fn upsert_course(&self, course: &Course) -> Result<(), AppError> {
        sqlx::query(UPSERT_COURSE)
            .bind(&course.id)
            .bind(&course.group_id)
            .bind(&course.source)
            .bind(course.moodle_id)
            .bind(&course.banner_crn)
            .bind(&course.shortname)
            .bind(&course.fullname)
            .bind(&course.section)
            .bind(&course.term)
            .bind(&course.teacher)
            .bind(&course.moodle_url)
            .bind(&course.banner_url)
            .bind(&course.last_synced_at)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not save {}: {e}", course.id)))?;
        Ok(())
    }

    /// Groups and courses in a single transaction: the catalog is replaced or
    /// updated by id, never duplicated.
    pub async fn upsert_catalog(
        &self,
        groups: &[CourseGroup],
        courses: &[Course],
    ) -> Result<(), AppError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| AppError::Internal(format!("could not open the transaction: {e}")))?;

        for group in groups {
            sqlx::query(
                "INSERT INTO course_groups (id, code, name) VALUES (?, ?, ?)
                 ON CONFLICT(id) DO UPDATE SET code = excluded.code, name = excluded.name",
            )
            .bind(&group.id)
            .bind(&group.code)
            .bind(&group.name)
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::Internal(format!("could not save {}: {e}", group.code)))?;
        }

        for course in courses {
            sqlx::query(UPSERT_COURSE)
                .bind(&course.id)
                .bind(&course.group_id)
                .bind(&course.source)
                .bind(course.moodle_id)
                .bind(&course.banner_crn)
                .bind(&course.shortname)
                .bind(&course.fullname)
                .bind(&course.section)
                .bind(&course.term)
                .bind(&course.teacher)
                .bind(&course.moodle_url)
                .bind(&course.banner_url)
                .bind(&course.last_synced_at)
                .execute(&mut *tx)
                .await
                .map_err(|e| AppError::Internal(format!("could not save {}: {e}", course.id)))?;
        }

        tx.commit()
            .await
            .map_err(|e| AppError::Internal(format!("could not commit: {e}")))
    }

    pub async fn list_course_groups(&self) -> Result<Vec<CourseGroupDto>, AppError> {
        let groups: Vec<CourseGroup> = sqlx::query_as("SELECT * FROM course_groups ORDER BY code")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not read the groups: {e}")))?;

        let mut out = Vec::with_capacity(groups.len());
        for group in groups {
            let sections = self.sections_for(&group.id).await?;
            out.push(CourseGroupDto {
                id: group.id,
                code: group.code,
                name: group.name,
                sections,
            });
        }
        Ok(out)
    }

    async fn sections_for(&self, group_id: &str) -> Result<Vec<CourseSectionDto>, AppError> {
        let now = chrono::Utc::now().timestamp();

        let rows: Vec<SectionRow> = sqlx::query_as(
            "SELECT c.id, c.fullname, c.shortname, c.section, c.term, c.teacher, c.source,
                    c.banner_crn,
                    (SELECT MIN(a.due_at) FROM activities a
                      WHERE a.course_id = c.id AND a.archived_at IS NULL AND a.due_at > ?
                        AND a.modtype IN ('assign', 'quiz')
                        AND COALESCE(a.submitted, 0) = 0 AND COALESCE(a.graded, 0) = 0)
                        AS next_due_at,
                    (SELECT COUNT(*) FROM activities a
                      WHERE a.course_id = c.id AND a.archived_at IS NULL
                        AND a.modtype IN ('assign', 'quiz')
                        AND a.status IN ('overdue', 'pending', 'atrasada', 'pendiente'))
                        AS pending_tasks
             FROM courses c
             WHERE c.group_id = ?
             ORDER BY c.section",
        )
        .bind(now)
        .bind(group_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not read the sections: {e}")))?;

        Ok(rows
            .into_iter()
            .map(|row| CourseSectionDto {
                id: row.id,
                fullname: row.fullname,
                shortname: row.shortname,
                section: row.section,
                term: row.term,
                teacher: row.teacher,
                source: row.source,
                banner_crn: row.banner_crn,
                next_due_at: row.next_due_at,
                pending_tasks: row.pending_tasks,
            })
            .collect())
    }

    pub async fn get_course_detail(&self, group_id: &str) -> Result<CourseDetailDto, AppError> {
        let group: CourseGroup = sqlx::query_as("SELECT * FROM course_groups WHERE id = ?")
            .bind(group_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not read the group: {e}")))?
            .ok_or(AppError::NotFound)?;

        let sections = self.sections_for(&group.id).await?;

        let topics: Vec<Section> = sqlx::query_as(
            "SELECT s.* FROM sections s
             JOIN courses c ON c.id = s.course_id
             WHERE c.group_id = ?
             ORDER BY c.id, s.position",
        )
        .bind(&group.id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not read the course sections: {e}")))?;

        let tasks: Vec<Activity> = sqlx::query_as(
            "SELECT a.* FROM activities a
             JOIN courses c ON c.id = a.course_id
             WHERE c.group_id = ? AND a.archived_at IS NULL
             ORDER BY COALESCE(a.due_at, 0)",
        )
        .bind(&group.id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not read the tasks: {e}")))?;

        let resources: Vec<FileItem> = sqlx::query_as(
            "SELECT f.* FROM files f
             JOIN courses c ON c.id = f.course_id
             WHERE c.group_id = ? AND f.archived_at IS NULL
             ORDER BY f.name",
        )
        .bind(&group.id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not read the resources: {e}")))?;

        let grades: Vec<GradeItem> = sqlx::query_as(
            "SELECT g.* FROM grade_items g
             JOIN courses c ON c.id = g.course_id
             WHERE c.group_id = ?
             ORDER BY g.name",
        )
        .bind(&group.id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not read the grades: {e}")))?;

        let totals: Vec<GradeTotal> = sqlx::query_as(
            "SELECT t.* FROM grade_totals t
             JOIN courses c ON c.id = t.course_id
             WHERE c.group_id = ?
             ORDER BY t.source",
        )
        .bind(&group.id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not read the grade totals: {e}")))?;

        let components: Vec<GradeComponent> = sqlx::query_as(
            "SELECT g.* FROM grade_components g
             JOIN courses c ON c.id = g.course_id
             WHERE c.group_id = ?
             ORDER BY g.crn, g.position",
        )
        .bind(&group.id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not read the grade components: {e}")))?;

        let schedule: Vec<ScheduleEvent> = sqlx::query_as(
            "SELECT s.* FROM schedule_events s
             JOIN courses c ON c.id = s.course_id
             WHERE c.group_id = ?
             ORDER BY s.day_of_week, s.start_time",
        )
        .bind(&group.id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not read the schedule: {e}")))?;

        Ok(CourseDetailDto {
            group: CourseGroupDto {
                id: group.id,
                code: group.code,
                name: group.name,
                sections,
            },
            topics,
            tasks,
            resources,
            grades,
            totals,
            components,
            schedule,
        })
    }
}

impl Repo {
    pub async fn upsert_section(&self, section: &Section) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO sections (id, course_id, name, position) VALUES (?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                course_id = excluded.course_id,
                name = excluded.name,
                position = excluded.position",
        )
        .bind(&section.id)
        .bind(&section.course_id)
        .bind(&section.name)
        .bind(section.position)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not save section {}: {e}", section.id)))
        .map(|_| ())
    }

    pub async fn upsert_activity(&self, activity: &Activity) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO activities (
                id, course_id, section_id, cmid, name, modtype, url, due_at, open_at,
                cutoff_at, status, submitted, graded, grade, max_grade, description,
                content_hash, first_seen_at, acknowledged_at, archived_at, last_seen_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                course_id = excluded.course_id,
                section_id = excluded.section_id,
                cmid = excluded.cmid,
                name = excluded.name,
                modtype = excluded.modtype,
                url = excluded.url,
                due_at = excluded.due_at,
                open_at = excluded.open_at,
                cutoff_at = excluded.cutoff_at,
                status = excluded.status,
                submitted = excluded.submitted,
                graded = excluded.graded,
                grade = excluded.grade,
                max_grade = excluded.max_grade,
                description = excluded.description,
                content_hash = excluded.content_hash,
                first_seen_at = COALESCE(activities.first_seen_at, excluded.first_seen_at),
                acknowledged_at = COALESCE(activities.acknowledged_at, excluded.acknowledged_at),
                last_seen_at = excluded.last_seen_at",
        )
        .bind(&activity.id)
        .bind(&activity.course_id)
        .bind(&activity.section_id)
        .bind(activity.cmid)
        .bind(&activity.name)
        .bind(&activity.modtype)
        .bind(&activity.url)
        .bind(activity.due_at)
        .bind(activity.open_at)
        .bind(activity.cutoff_at)
        .bind(&activity.status)
        .bind(activity.submitted)
        .bind(activity.graded)
        .bind(activity.grade)
        .bind(activity.max_grade)
        .bind(&activity.description)
        .bind(&activity.content_hash)
        .bind(&activity.first_seen_at)
        .bind(&activity.acknowledged_at)
        .bind(&activity.archived_at)
        .bind(&activity.last_seen_at)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not save activity {}: {e}", activity.id)))
        .map(|_| ())
    }

    pub async fn upsert_file(&self, file: &FileItem) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO files (
                id, activity_id, course_id, name, url, mimetype, size, kind, sha256,
                local_path, first_seen_at, acknowledged_at, archived_at, last_seen_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                activity_id = excluded.activity_id,
                course_id = excluded.course_id,
                name = excluded.name,
                url = excluded.url,
                mimetype = excluded.mimetype,
                size = excluded.size,
                kind = excluded.kind,
                first_seen_at = COALESCE(files.first_seen_at, excluded.first_seen_at),
                acknowledged_at = COALESCE(files.acknowledged_at, excluded.acknowledged_at),
                last_seen_at = excluded.last_seen_at",
        )
        .bind(&file.id)
        .bind(&file.activity_id)
        .bind(&file.course_id)
        .bind(&file.name)
        .bind(&file.url)
        .bind(&file.mimetype)
        .bind(file.size)
        .bind(&file.kind)
        .bind(&file.sha256)
        .bind(&file.local_path)
        .bind(&file.first_seen_at)
        .bind(&file.acknowledged_at)
        .bind(&file.archived_at)
        .bind(&file.last_seen_at)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not save file {}: {e}", file.id)))
        .map(|_| ())
    }

    pub async fn upsert_grade_item(&self, item: &GradeItem) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO grade_items (
                id, course_id, term, name, category, grade, max_grade, weight,
                contribution, source, raw_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                course_id = excluded.course_id,
                term = excluded.term,
                name = excluded.name,
                category = excluded.category,
                grade = excluded.grade,
                max_grade = excluded.max_grade,
                weight = excluded.weight,
                contribution = excluded.contribution,
                source = excluded.source,
                raw_json = excluded.raw_json",
        )
        .bind(&item.id)
        .bind(&item.course_id)
        .bind(&item.term)
        .bind(&item.name)
        .bind(&item.category)
        .bind(item.grade)
        .bind(item.max_grade)
        .bind(item.weight)
        .bind(item.contribution)
        .bind(&item.source)
        .bind(&item.raw_json)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not save grade {}: {e}", item.id)))
        .map(|_| ())
    }

    /// Banner answers with the full list of a course row, so the stored rows
    /// for that row are swapped in one transaction and removed components go away.
    pub async fn replace_grade_components(
        &self,
        course_id: &str,
        term: &str,
        crn: &str,
        rows: &[GradeComponent],
    ) -> Result<(), AppError> {
        let fail = |e: sqlx::Error| {
            AppError::Internal(format!("could not save the components of {crn}: {e}"))
        };
        let mut transaction = self.pool.begin().await.map_err(fail)?;

        sqlx::query("DELETE FROM grade_components WHERE course_id = ? AND term = ? AND crn = ?")
            .bind(course_id)
            .bind(term)
            .bind(crn)
            .execute(&mut *transaction)
            .await
            .map_err(fail)?;

        for row in rows {
            sqlx::query(
                "INSERT INTO grade_components (
                    id, course_id, term, crn, parent_id, title, weight, score, max_score,
                    grade, percentage, must_pass, stage, position, updated_at, code,
                    grade_text
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(id) DO UPDATE SET
                    course_id = excluded.course_id,
                    term = excluded.term,
                    crn = excluded.crn,
                    parent_id = excluded.parent_id,
                    title = excluded.title,
                    weight = excluded.weight,
                    score = excluded.score,
                    max_score = excluded.max_score,
                    grade = excluded.grade,
                    percentage = excluded.percentage,
                    must_pass = excluded.must_pass,
                    stage = excluded.stage,
                    position = excluded.position,
                    updated_at = excluded.updated_at,
                    code = excluded.code,
                    grade_text = excluded.grade_text",
            )
            .bind(&row.id)
            .bind(&row.course_id)
            .bind(&row.term)
            .bind(&row.crn)
            .bind(&row.parent_id)
            .bind(&row.title)
            .bind(row.weight)
            .bind(row.score)
            .bind(row.max_score)
            .bind(row.grade)
            .bind(row.percentage)
            .bind(row.must_pass)
            .bind(&row.stage)
            .bind(row.position)
            .bind(&row.updated_at)
            .bind(&row.code)
            .bind(&row.grade_text)
            .execute(&mut *transaction)
            .await
            .map_err(fail)?;
        }

        transaction.commit().await.map_err(fail)
    }

    pub async fn upsert_grade_total(&self, total: &GradeTotal) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO grade_totals (course_id, term, total, max_total, source, updated_at)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(course_id, term, source) DO UPDATE SET
                total = excluded.total,
                max_total = excluded.max_total,
                updated_at = excluded.updated_at",
        )
        .bind(&total.course_id)
        .bind(&total.term)
        .bind(total.total)
        .bind(total.max_total)
        .bind(&total.source)
        .bind(&total.updated_at)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not save the total: {e}")))
        .map(|_| ())
    }

    /// The source stopped publishing the total: keeping the old one would show
    /// a grade nobody stands behind.
    pub async fn clear_grade_total(
        &self,
        course_id: &str,
        term: &str,
        source: &str,
    ) -> Result<(), AppError> {
        sqlx::query("DELETE FROM grade_totals WHERE course_id = ? AND term = ? AND source = ?")
            .bind(course_id)
            .bind(term)
            .bind(source)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not clear the total: {e}")))
            .map(|_| ())
    }

    pub async fn upsert_gpa(&self, gpa: &GradeGpa) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO grade_gpa (term, selected_term, cumulative, source, updated_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(term) DO UPDATE SET
                selected_term = excluded.selected_term,
                cumulative = excluded.cumulative,
                source = excluded.source,
                updated_at = excluded.updated_at",
        )
        .bind(&gpa.term)
        .bind(gpa.selected_term)
        .bind(gpa.cumulative)
        .bind(&gpa.source)
        .bind(&gpa.updated_at)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not save the GPA: {e}")))
        .map(|_| ())
    }

    /// The term GPA the interface shows. `None` means Banner has not published
    /// one for that term; it is not an error and it is never a Moodle average.
    pub async fn gpa_for(&self, term: &str) -> Result<Option<f64>, AppError> {
        sqlx::query_scalar::<_, Option<f64>>("SELECT selected_term FROM grade_gpa WHERE term = ?")
            .bind(term)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not read the GPA: {e}")))
            .map(Option::flatten)
    }

    pub async fn upsert_schedule_event(&self, event: &ScheduleEvent) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO schedule_events (
                id, course_id, title, day_of_week, start_time, end_time, room,
                building, instructor, term, raw_json, starts_on, ends_on
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                course_id = excluded.course_id,
                title = excluded.title,
                day_of_week = excluded.day_of_week,
                start_time = excluded.start_time,
                end_time = excluded.end_time,
                room = excluded.room,
                building = excluded.building,
                instructor = excluded.instructor,
                term = excluded.term,
                raw_json = excluded.raw_json,
                starts_on = excluded.starts_on,
                ends_on = excluded.ends_on",
        )
        .bind(&event.id)
        .bind(&event.course_id)
        .bind(&event.title)
        .bind(event.day_of_week)
        .bind(&event.start_time)
        .bind(&event.end_time)
        .bind(&event.room)
        .bind(&event.building)
        .bind(&event.instructor)
        .bind(&event.term)
        .bind(&event.raw_json)
        .bind(&event.starts_on)
        .bind(&event.ends_on)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not save block {}: {e}", event.id)))
        .map(|_| ())
    }

    pub async fn upsert_announcement(&self, announcement: &Announcement) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO announcements (
                id, course_id, title, body, url, published_at, first_seen_at, acknowledged_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                course_id = excluded.course_id,
                title = excluded.title,
                body = excluded.body,
                url = excluded.url,
                published_at = excluded.published_at,
                first_seen_at = COALESCE(announcements.first_seen_at, excluded.first_seen_at),
                acknowledged_at = COALESCE(announcements.acknowledged_at, excluded.acknowledged_at)",
        )
        .bind(&announcement.id)
        .bind(&announcement.course_id)
        .bind(&announcement.title)
        .bind(&announcement.body)
        .bind(&announcement.url)
        .bind(announcement.published_at)
        .bind(&announcement.first_seen_at)
        .bind(&announcement.acknowledged_at)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not save announcement {}: {e}", announcement.id)))
        .map(|_| ())
    }

    pub async fn upsert_source_status(&self, status: &SourceStatus) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO source_status (source, state, last_checked_at, last_error)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(source) DO UPDATE SET
                state = excluded.state,
                last_checked_at = excluded.last_checked_at,
                last_error = excluded.last_error",
        )
        .bind(&status.source)
        .bind(&status.state)
        .bind(&status.last_checked_at)
        .bind(&status.last_error)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not save the state: {e}")))
        .map(|_| ())
    }

    pub async fn insert_sync_run(&self, run: &SyncRun) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO sync_runs (id, started_at, finished_at, status, requests, errors_json)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&run.id)
        .bind(&run.started_at)
        .bind(&run.finished_at)
        .bind(&run.status)
        .bind(run.requests)
        .bind(&run.errors_json)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not open the run: {e}")))
        .map(|_| ())
    }

    pub async fn finish_sync_run(
        &self,
        id: &str,
        status: &str,
        requests: i64,
        errors_json: Option<&str>,
        finished_at: &str,
    ) -> Result<(), AppError> {
        sqlx::query(
            "UPDATE sync_runs SET status = ?, requests = ?, errors_json = ?, finished_at = ?
             WHERE id = ?",
        )
        .bind(status)
        .bind(requests)
        .bind(errors_json)
        .bind(finished_at)
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not close the run: {e}")))
        .map(|_| ())
    }

    pub async fn mark_page_read(&self, id: &str, read_at: &str) -> Result<(), AppError> {
        sqlx::query("UPDATE activities SET page_read_at = ? WHERE id = ?")
            .bind(read_at)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not date the page: {e}")))
            .map(|_| ())
    }

    /// Stored hash, submission state and page-derived values, to avoid
    /// re-requesting the page of an activity that did not change without
    /// losing what the last parse stored.
    pub async fn activity_state(&self, id: &str) -> Result<Option<ActivitySnapshot>, AppError> {
        sqlx::query_as(
            "SELECT content_hash, submitted, graded, grade, open_at, due_at, cutoff_at,
                    description, page_read_at
             FROM activities WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not read the activity: {e}")))
    }

    pub async fn set_course_synced(&self, course_id: &str, at: &str) -> Result<(), AppError> {
        sqlx::query("UPDATE courses SET last_synced_at = ? WHERE id = ?")
            .bind(at)
            .bind(course_id)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not mark the course: {e}")))
            .map(|_| ())
    }

    pub async fn file_for_download(
        &self,
        id: &str,
    ) -> Result<Option<(String, String, Option<String>)>, AppError> {
        sqlx::query_as("SELECT url, name, mimetype FROM files WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not read the file: {e}")))
    }

    pub async fn mark_downloaded(&self, id: &str, path: &str) -> Result<(), AppError> {
        sqlx::query("UPDATE files SET local_path = ? WHERE id = ?")
            .bind(path)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not save the path: {e}")))
            .map(|_| ())
    }

    pub async fn local_path(&self, id: &str) -> Result<Option<String>, AppError> {
        sqlx::query_scalar::<_, Option<String>>("SELECT local_path FROM files WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not read the file path: {e}")))
            .map(Option::flatten)
    }

    pub async fn downloaded_paths(&self) -> Result<Vec<(String, String)>, AppError> {
        sqlx::query_as("SELECT id, local_path FROM files WHERE local_path IS NOT NULL")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not read downloaded files: {e}")))
    }

    pub async fn clear_downloaded(&self, id: &str) -> Result<(), AppError> {
        sqlx::query("UPDATE files SET local_path = NULL WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not clear the downloaded file: {e}")))
            .map(|_| ())
    }
}

impl Repo {
    pub async fn file_exists(&self, id: &str) -> Result<bool, AppError> {
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM files WHERE id = ?")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not read the file: {e}")))?;
        Ok(count > 0)
    }

    pub async fn news_forum(&self, course_id: &str) -> Result<Option<NewsForum>, AppError> {
        sqlx::query_as("SELECT url, checked_at FROM news_forums WHERE course_id = ?")
            .bind(course_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not read the news forum: {e}")))
    }

    pub async fn save_news_forum(
        &self,
        course_id: &str,
        url: Option<&str>,
        checked_at: &str,
    ) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO news_forums (course_id, url, checked_at) VALUES (?, ?, ?)
             ON CONFLICT(course_id) DO UPDATE SET
                url = excluded.url,
                checked_at = excluded.checked_at",
        )
        .bind(course_id)
        .bind(url)
        .bind(checked_at)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not save the news forum: {e}")))
        .map(|_| ())
    }

    pub async fn announcement_exists(&self, id: &str) -> Result<bool, AppError> {
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM announcements WHERE id = ?")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not read the announcement: {e}")))?;
        Ok(count > 0)
    }
}

impl Repo {
    pub async fn course_id_by_crn(&self, crn: &str) -> Result<Option<String>, AppError> {
        sqlx::query_scalar(
            "SELECT id FROM courses WHERE banner_crn = ?
             ORDER BY (moodle_id IS NULL) LIMIT 1",
        )
        .bind(crn)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not look up the CRN: {e}")))
    }
}

impl Repo {
    pub async fn finish_stale_runs(&self, at: &str) -> Result<u64, AppError> {
        sqlx::query(
            "UPDATE sync_runs SET status = 'failed', finished_at = ?, errors_json = ?
             WHERE status = 'running'",
        )
        .bind(at)
        .bind(r#"["corrida interrumpida"]"#)
        .execute(&self.pool)
        .await
        .map(|result| result.rows_affected())
        .map_err(|e| AppError::Internal(format!("could not close runs: {e}")))
    }
}

impl Repo {
    /// Keeps the search index up to date. FTS5 has no upsert: the previous row
    /// is deleted and the new one is inserted.
    pub async fn index_entity(
        &self,
        kind: &str,
        id: &str,
        title: &str,
        body: &str,
    ) -> Result<(), AppError> {
        sqlx::query("DELETE FROM search_index WHERE kind = ? AND entity_id = ?")
            .bind(kind)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not clear the index: {e}")))?;

        sqlx::query("INSERT INTO search_index (kind, entity_id, title, body) VALUES (?, ?, ?, ?)")
            .bind(kind)
            .bind(id)
            .bind(title)
            .bind(body)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not index: {e}")))
            .map(|_| ())
    }
}

impl Repo {
    /// Keeps the newest five queries. A repeat moves to the top instead of
    /// duplicating, and a blank search is ignored.
    pub async fn remember_search(&self, query: &str, at: &str) -> Result<(), AppError> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(());
        }

        sqlx::query(
            "INSERT INTO recent_searches (query, searched_at) VALUES (?, ?)
             ON CONFLICT(query) DO UPDATE SET searched_at = excluded.searched_at",
        )
        .bind(query)
        .bind(at)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not save the search: {e}")))?;

        sqlx::query(
            "DELETE FROM recent_searches
             WHERE query NOT IN (
                SELECT query FROM recent_searches
                ORDER BY searched_at DESC, query LIMIT 5
             )",
        )
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not trim the searches: {e}")))?;

        Ok(())
    }

    pub async fn recent_searches(&self) -> Result<Vec<String>, AppError> {
        sqlx::query_scalar(
            "SELECT query FROM recent_searches ORDER BY searched_at DESC, query LIMIT 5",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("could not read the searches: {e}")))
    }

    /// Keeps index statistics fresh and trims the WAL after a sync. Safe to
    /// call on an in-memory database; both statements are no-ops there.
    pub async fn optimize(&self) -> Result<(), AppError> {
        sqlx::query("PRAGMA optimize")
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not optimize the database: {e}")))?;

        sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("could not truncate the WAL: {e}")))?;

        Ok(())
    }
}
