use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use futures::stream::{self, StreamExt};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::auth::Source;
use crate::banner::models::{BannerComponent, BannerGrade};
use crate::db::linking::{course_groups, course_rows, link_courses, shortname_term};
use crate::db::models::{
    Activity, Announcement, FileItem, GradeComponent, GradeGpa, GradeItem, GradeTotal,
    ScheduleEvent, SourceStatus,
};
use crate::db::repo::ActivitySnapshot;
use crate::ellucian::models::{EllucianClass, InstructionalEvent};
use crate::error::AppError;
use crate::http::MAX_IN_FLIGHT;
use crate::moodle::models::{
    MoodleActivity, MoodleAnnouncement, MoodleCourse, MoodleEvent, MoodleFile,
};
use crate::sync::diff;
use crate::sync::sources::{MoodleActivityPage, SyncDeps};
use crate::sync::{SyncEvent, SyncRun, SyncStatus, SyncStatusKind, SyncTrigger};

const PROGRESS_STEPS: u8 = 7;

/// Their pages rarely change, so once a day is enough. A new or renamed
/// activity is still read at once, because its hash changes.
const SETTLED_PAGES: [&str; 7] = [
    "url",
    "quiz",
    "feedback",
    "h5pactivity",
    "scorm",
    "forum",
    "page",
];
const SETTLED_PAGE_AGE: chrono::Duration = chrono::Duration::hours(24);

/// An assignment without a grade is read on every run while its page is likely to
/// change: it waits for a grade, or its due date is near enough to submit.
const DUE_SOON: chrono::Duration = chrono::Duration::days(14);
const JUST_OVERDUE: chrono::Duration = chrono::Duration::days(7);

fn awaits_changes(state: &ActivitySnapshot, now: chrono::DateTime<Utc>) -> bool {
    match (state.graded, state.submitted) {
        (Some(true), _) | (_, None) => false,
        (_, Some(true)) => true,
        (_, Some(false)) => state.due_at.is_none_or(|due| {
            ((now - JUST_OVERDUE).timestamp()..=(now + DUE_SOON).timestamp()).contains(&due)
        }),
    }
}

fn read_recently(read_at: Option<&str>, now: chrono::DateTime<Utc>) -> bool {
    read_at
        .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
        .is_some_and(|read| now.signed_duration_since(read) < SETTLED_PAGE_AGE)
}

#[derive(Default)]
struct MoodleRun {
    courses: Vec<MoodleCourse>,
    synced: Vec<String>,
    reached: bool,
    errors: Vec<String>,
}

#[derive(Default)]
struct EllucianRun {
    classes: Vec<EllucianClass>,
    schedule: Vec<InstructionalEvent>,
    reached: bool,
    errors: Vec<String>,
}

#[derive(Default)]
struct BannerRun {
    grades: Vec<BannerGrade>,
    components: Vec<CourseComponents>,
    reached: bool,
    errors: Vec<String>,
}

struct CourseComponents {
    term: String,
    crn: String,
    fetched: Result<Vec<BannerComponent>, AppError>,
}

fn progress(step: u8) -> u8 {
    ((u32::from(step) * 100) / u32::from(PROGRESS_STEPS)).min(100) as u8
}

pub struct SyncOrchestrator {
    deps: SyncDeps,
    status: Mutex<SyncStatus>,
    cancel: Mutex<CancellationToken>,
    force_failure: Mutex<Option<Source>>,
    running: AtomicBool,
    last_run: Mutex<Option<std::time::Instant>>,
}

impl SyncOrchestrator {
    pub fn new(deps: SyncDeps) -> Self {
        Self {
            deps,
            status: Mutex::new(SyncStatus {
                state: SyncStatusKind::Ok,
                source: None,
                progress: 0,
                requests: 0,
                errors: Vec::new(),
            }),
            cancel: Mutex::new(CancellationToken::new()),
            force_failure: Mutex::new(None),
            running: AtomicBool::new(false),
            last_run: Mutex::new(Some(std::time::Instant::now())),
        }
    }

    pub fn status(&self) -> SyncStatus {
        self.status
            .lock()
            .map(|status| status.clone())
            .unwrap_or(SyncStatus {
                state: SyncStatusKind::Ok,
                source: None,
                progress: 0,
                requests: 0,
                errors: Vec::new(),
            })
    }

    pub fn cancel(&self) {
        if let Ok(token) = self.cancel.lock() {
            token.cancel();
        }
    }

    fn try_begin(&self) -> bool {
        !self.running.swap(true, Ordering::SeqCst)
    }

    fn end(&self) {
        self.running.store(false, Ordering::SeqCst);
    }

    /// Starts a run without waiting for it. The returned snapshot is the
    /// initial `running` state; the rest arrives through the events.
    pub fn start(self: &Arc<Self>, trigger: SyncTrigger) -> SyncStatus {
        if !self.try_begin() {
            return self.status();
        }

        self.publish(0, None, Vec::new());
        let status = self.status();
        let this = Arc::clone(self);

        let _task = tauri::async_runtime::spawn(async move {
            if let Err(error) = this.execute(trigger).await {
                tracing::warn!(%error, "manual sync failed");
            }
            this.end();
        });

        status
    }

    pub async fn run(&self, trigger: SyncTrigger) -> Result<SyncRun, AppError> {
        if !self.try_begin() {
            return Err(AppError::Internal("a sync is already running".into()));
        }
        let result = self.execute(trigger).await;
        self.end();
        result
    }

    async fn execute(&self, trigger: SyncTrigger) -> Result<SyncRun, AppError> {
        let result = self.run_inner(trigger).await;

        if let Ok(mut last) = self.last_run.lock() {
            *last = Some(std::time::Instant::now());
        }

        match result {
            Ok(run) => Ok(run),
            Err(error) => {
                let now = Utc::now().to_rfc3339();
                let run = SyncRun {
                    id: Uuid::new_v4().to_string(),
                    status: SyncStatusKind::Failed,
                    requests: self.deps.limiter.count(),
                    started_at: now.clone(),
                    finished_at: Some(now),
                };
                self.publish_final(
                    SyncStatusKind::Failed,
                    self.deps.limiter.count(),
                    vec![error.to_string()],
                );
                self.emit(SyncEvent::Finished(run.clone()));
                Err(error)
            }
        }
    }

    fn publish_final(&self, state: SyncStatusKind, requests: u32, errors: Vec<String>) {
        let status = SyncStatus {
            state,
            source: None,
            progress: 100,
            requests,
            errors,
        };
        if let Ok(mut guard) = self.status.lock() {
            *guard = status;
        }
    }

    /// Test seam: forces the failure of a source without touching the clients.
    pub async fn run_with_failure(&self, source: Source) -> Result<SyncRun, AppError> {
        if let Ok(mut forced) = self.force_failure.lock() {
            *forced = Some(source);
        }
        let result = self.run(SyncTrigger::Manual).await;
        if let Ok(mut forced) = self.force_failure.lock() {
            *forced = None;
        }
        result
    }

    /// One-minute heartbeat: reads the interval from the settings and runs when
    /// the elapsed time since the last run reaches it.
    pub fn spawn_scheduler(self: &Arc<Self>) {
        let this = Arc::clone(self);

        tauri::async_runtime::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(60));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            ticker.tick().await;

            loop {
                ticker.tick().await;

                let minutes = this.deps.repo.sync_interval_minutes().await.unwrap_or(30);
                let interval = Duration::from_secs(minutes.saturating_mul(60));
                let due = this
                    .last_run
                    .lock()
                    .map(|last| {
                        last.as_ref()
                            .map(|value| value.elapsed() >= interval)
                            .unwrap_or(true)
                    })
                    .unwrap_or(true);

                if !due {
                    continue;
                }

                if let Err(error) = this.run(SyncTrigger::Scheduled).await {
                    tracing::warn!(%error, "scheduled sync failed");
                }
            }
        });
    }

    async fn run_inner(&self, _trigger: SyncTrigger) -> Result<SyncRun, AppError> {
        let started_at = Utc::now().to_rfc3339();
        let run_started = std::time::Instant::now();
        let run_id = Uuid::new_v4().to_string();
        let token = self.fresh_token();
        let repo = &self.deps.repo;

        self.deps.limiter.reset_run();
        self.publish(0, None, Vec::new());

        // An interrupted run leaves `running` forever: it is closed
        // as failed when the next one starts.
        let _ = repo.finish_stale_runs(&started_at).await;

        repo.insert_sync_run(&crate::db::models::SyncRun {
            id: run_id.clone(),
            started_at: started_at.clone(),
            finished_at: None,
            status: "running".into(),
            requests: 0,
            errors_json: None,
        })
        .await?;

        let mut errors: Vec<String> = Vec::new();
        let mut successes = 0usize;
        let mut step = 0u8;

        for source in Source::ALL {
            let healthy = self.check_health(source).await;
            if !healthy {
                errors.push(format!("{}: no session", source.as_str()));
            }
            repo.upsert_source_status(&SourceStatus {
                source: source.as_str().to_string(),
                state: if healthy { "ok" } else { "failed" }.to_string(),
                last_checked_at: Some(Utc::now().to_rfc3339()),
                last_error: (!healthy).then(|| "no session".to_string()),
            })
            .await?;
        }
        step += 1;
        self.publish(progress(step), None, errors.clone());

        // Three different servers: the slow one is Moodle, which answers one
        // request at a time, so the other two cost nothing next to it.
        let (moodle, ellucian, banner) = tokio::join!(
            self.sync_moodle(&token, errors.clone()),
            self.fetch_ellucian(),
            self.fetch_banner(),
        );
        for (reached, source_errors) in [
            (moodle.reached, moodle.errors),
            (ellucian.reached, ellucian.errors),
            (banner.reached, banner.errors),
        ] {
            successes += usize::from(reached);
            errors.extend(source_errors);
        }
        let moodle_courses = moodle.courses;
        let synced_courses = moodle.synced;
        let banner_grades = banner.grades;
        step += 2;
        self.publish(progress(step), None, errors.clone());

        // A subject that comes only from Banner and already exists in the database is not duplicated.
        let links = link_courses(&moodle_courses, &banner_grades);
        let rows = course_rows(&moodle_courses, &banner_grades, &links);

        let mut by_crn: HashMap<String, String> = HashMap::new();
        let mut to_upsert = Vec::with_capacity(rows.len());

        for row in rows {
            if let Some(crn) = row.banner_crn.clone() {
                if row.moodle_id.is_none() {
                    match repo.course_id_by_crn(&crn).await {
                        Ok(Some(existing)) => {
                            by_crn.insert(crn, existing);
                            continue;
                        }
                        Ok(None) => {}
                        Err(error) => errors.push(format!("course {crn}: {error}")),
                    }
                }
                by_crn.insert(crn, row.id.clone());
            }
            to_upsert.push(row);
        }

        let groups = course_groups(&to_upsert);

        if let Err(error) = repo.upsert_catalog(&groups, &to_upsert).await {
            errors.push(format!("catalog: {error}"));
        }
        step += 1;
        self.publish(progress(step), None, errors.clone());

        if let Err(error) = self
            .persist_grades(&banner_grades, &by_crn, &mut errors)
            .await
        {
            errors.push(format!("grades: {error}"));
        }
        self.persist_components(banner.components, &by_crn, &mut errors)
            .await;
        step += 1;
        self.publish(progress(step), None, errors.clone());

        if let Err(error) = self
            .persist_schedule(&ellucian.classes, &ellucian.schedule, &by_crn, &mut errors)
            .await
        {
            errors.push(format!("schedule: {error}"));
        }
        step += 1;
        self.publish(progress(step), None, errors.clone());

        let stamp = Utc::now().to_rfc3339();
        for course_id in &synced_courses {
            if let Err(error) = repo.set_course_synced(course_id, &stamp).await {
                errors.push(format!("course {course_id}: {error}"));
            }
        }

        match diff::archive_stale(repo.pool(), Utc::now()).await {
            Ok(0) => {}
            Ok(archived) => tracing::debug!(archived, "archived stale items"),
            Err(error) => errors.push(format!("archive: {error}")),
        }

        match repo.archive_retention_days().await {
            Ok(days) => match diff::purge_archived(repo.pool(), Utc::now(), days).await {
                Ok(0) => {}
                Ok(purged) => tracing::debug!(purged, "purged archived items"),
                Err(error) => errors.push(format!("retention: {error}")),
            },
            Err(error) => errors.push(format!("retention: {error}")),
        }

        let state = if errors.is_empty() {
            SyncStatusKind::Ok
        } else if successes == 0 {
            SyncStatusKind::Failed
        } else {
            SyncStatusKind::Partial
        };

        let requests = self.deps.limiter.count();
        let finished_at = Utc::now().to_rfc3339();
        let errors_json =
            (!errors.is_empty()).then(|| serde_json::to_string(&errors).unwrap_or_default());

        repo.finish_sync_run(
            &run_id,
            status_str(state),
            i64::from(requests),
            errors_json.as_deref(),
            &finished_at,
        )
        .await?;

        let run = SyncRun {
            id: run_id,
            status: state,
            requests,
            started_at,
            finished_at: Some(finished_at),
        };

        if let Err(error) = repo.optimize().await {
            tracing::warn!(%error, "could not optimize the database after the sync");
        }

        tracing::info!(
            requests,
            elapsed_ms = run_started.elapsed().as_millis() as u64,
            "sync finished"
        );

        self.publish_final(state, requests, errors);
        self.emit(SyncEvent::Finished(run.clone()));

        Ok(run)
    }

    /// `earlier` are the errors already recorded, shown with this step's progress.
    async fn sync_moodle(&self, token: &CancellationToken, earlier: Vec<String>) -> MoodleRun {
        let mut run = MoodleRun::default();
        if let Err(error) = self.forced(Source::Moodle) {
            run.errors.push(format!("moodle: {error}"));
            return run;
        }

        match self.deps.moodle.courses().await {
            Ok(courses) => {
                run.courses = courses;
                run.reached = true;
            }
            Err(error) => run.errors.push(format!("moodle courses: {error}")),
        }
        let calendar = match self.deps.moodle.calendar().await {
            Ok(events) => due_dates(&events),
            Err(error) => {
                run.errors.push(format!("moodle calendar: {error}"));
                HashMap::new()
            }
        };
        self.publish(
            progress(2),
            Some(Source::Moodle),
            [earlier, run.errors.clone()].concat(),
        );

        for course in &run.courses {
            if token.is_cancelled() {
                run.errors.push("cancelled".into());
                break;
            }
            if let Err(error) = self.sync_course(course, &calendar, &mut run.errors).await {
                run.errors
                    .push(format!("moodle course {}: {error}", course.id));
                continue;
            }
            run.synced.push(format!("moodle:{}", course.id));
        }
        if !run.courses.is_empty() && !token.is_cancelled() {
            self.persist_moodle_totals(&run.courses, &mut run.errors)
                .await;
        }
        run
    }

    async fn fetch_ellucian(&self) -> EllucianRun {
        let mut run = EllucianRun::default();
        if let Err(error) = self.forced(Source::Ellucian) {
            run.errors.push(format!("ellucian: {error}"));
            return run;
        }

        match self.deps.ellucian.classes().await {
            Ok(classes) => {
                run.classes = classes;
                run.reached = true;
                match self.deps.ellucian.schedule(&run.classes).await {
                    Ok(events) => run.schedule = events,
                    Err(error) => run.errors.push(format!("ellucian schedule: {error}")),
                }
            }
            Err(error) => run.errors.push(format!("ellucian classes: {error}")),
        }
        run
    }

    async fn fetch_banner(&self) -> BannerRun {
        let mut run = BannerRun::default();
        if let Err(error) = self.forced(Source::Banner) {
            run.errors.push(format!("banner: {error}"));
            return run;
        }

        match self.fetch_banner_grades(&mut run.errors).await {
            Ok(grades) => {
                run.grades = grades;
                run.reached = true;
            }
            Err(error) => run.errors.push(format!("banner grades: {error}")),
        }
        for grade in run.grades.iter().filter(|grade| grade.has_component) {
            let fetched = self.deps.banner.components(&grade.term, &grade.crn).await;
            run.components.push(CourseComponents {
                term: grade.term.clone(),
                crn: grade.crn.clone(),
                fetched,
            });
        }
        run
    }

    /// Sections, activities and announcements of a course. A failure here
    /// does not take down the run: the course is not marked as synced.
    async fn sync_course(
        &self,
        course: &MoodleCourse,
        calendar: &HashMap<i64, i64>,
        errors: &mut Vec<String>,
    ) -> Result<(), AppError> {
        let repo = &self.deps.repo;
        let course_row_id = format!("moodle:{}", course.id);
        let baseline = diff::is_baseline(repo.pool(), &course_row_id).await?;
        let now = Utc::now().to_rfc3339();
        let started = std::time::Instant::now();

        let sections = self.deps.moodle.sections(course.id).await?;
        let announcements = self.course_announcements(course.id, &course_row_id).await;

        for (index, section) in sections.iter().enumerate() {
            let section_row_id = format!("{course_row_id}:{}", section.id);
            repo.upsert_section(&crate::db::models::Section {
                id: section_row_id.clone(),
                course_id: course_row_id.clone(),
                name: section.name.clone(),
                position: index as i64,
            })
            .await?;
        }

        // The database is read before the pages go out: a page future that held a
        // pool connection would starve the write waiting for it below.
        let mut activities: Vec<(String, MoodleActivity, bool)> = Vec::new();
        for section in sections {
            let section_row_id = format!("{course_row_id}:{}", section.id);
            for activity in section.activities {
                let needs_page = self.needs_page(&activity).await;
                activities.push((section_row_id.clone(), activity, needs_page));
            }
        }

        // `buffered` keeps the page order and the writes stay sequential, so a
        // run stores the same rows in the same order as a serial one.
        let mut pages = stream::iter(activities)
            .map(|(section_row_id, activity, needs_page)| async move {
                let fetched = if needs_page {
                    Some(self.deps.moodle.activity(&activity.url).await)
                } else {
                    None
                };
                (section_row_id, activity, fetched)
            })
            .buffered(MAX_IN_FLIGHT);

        while let Some((section_row_id, activity, fetched)) = pages.next().await {
            if let Err(error) = self
                .store_activity(
                    &course_row_id,
                    &section_row_id,
                    &activity,
                    fetched,
                    calendar,
                    baseline,
                    &now,
                    errors,
                )
                .await
            {
                errors.push(format!("moodle activity {}: {error}", activity.cmid));
            }
        }

        match announcements {
            Ok(items) => {
                for item in items {
                    let id = match item.id {
                        Some(discussion) => format!("moodle:{}:{discussion}", course.id),
                        None => format!("moodle:{}:{:x}", course.id, hash_text(&item.title)),
                    };
                    let is_new = !repo.announcement_exists(&id).await?;
                    repo.upsert_announcement(&Announcement {
                        id: id.clone(),
                        course_id: course_row_id.clone(),
                        title: item.title.clone(),
                        body: item.body.clone(),
                        url: item.url,
                        published_at: item.published_at,
                        first_seen_at: is_new.then(|| now.clone()),
                        acknowledged_at: (is_new && baseline).then(|| now.clone()),
                    })
                    .await?;

                    repo.index_entity("announcement", &id, &item.title, &item.body)
                        .await?;

                    if is_new && !baseline {
                        diff::mark_new(repo.pool(), "announcement", &id).await?;
                    }
                }
            }
            Err(error) => errors.push(format!("moodle announcements {}: {error}", course.id)),
        }

        tracing::debug!(
            course_id = course.id,
            elapsed_ms = started.elapsed().as_millis() as u64,
            "course synced"
        );

        Ok(())
    }

    /// The posts of the course's news forum. The forum is read on every run, but
    /// finding it costs the whole course page, so its address is kept for a day.
    async fn course_announcements(
        &self,
        course_id: i64,
        course_row_id: &str,
    ) -> Result<Vec<MoodleAnnouncement>, AppError> {
        let moodle = &self.deps.moodle;
        let known = self.deps.repo.news_forum(course_row_id).await?;
        if let Some(forum) = known.filter(|it| read_recently(Some(&it.checked_at), Utc::now())) {
            let Some(url) = forum.url else {
                return Ok(Vec::new());
            };
            match moodle.announcements(&url).await {
                // Deleted or hidden since the last look.
                Err(AppError::NotFound | AppError::Unauthorized) => {}
                result => return result,
            }
        }

        let url = moodle.news_forum(course_id).await?;
        self.deps
            .repo
            .save_news_forum(course_row_id, url.as_deref(), &Utc::now().to_rfc3339())
            .await?;
        match url {
            Some(url) => moodle.announcements(&url).await,
            None => Ok(Vec::new()),
        }
    }

    /// The overview names the courses without an id. Two courses sharing a name
    /// cannot be told apart, so neither gets a total.
    async fn persist_moodle_totals(&self, courses: &[MoodleCourse], errors: &mut Vec<String>) {
        let totals = match self.deps.moodle.grade_totals().await {
            Ok(totals) => totals,
            Err(error) => {
                errors.push(format!("moodle totals: {error}"));
                return;
            }
        };

        let repo = &self.deps.repo;
        let now = Utc::now().to_rfc3339();
        for course in courses {
            let name = collapse_spaces(&course.fullname);
            let same_name = |other: &str| collapse_spaces(other) == name;
            let mut rows = totals.iter().filter(|row| same_name(&row.course));
            let (Some(row), None) = (rows.next(), rows.next()) else {
                continue;
            };
            if courses.iter().filter(|c| same_name(&c.fullname)).count() > 1 {
                continue;
            }
            let Some(term) = shortname_term(&course.shortname) else {
                continue;
            };

            let course_id = format!("moodle:{}", course.id);
            let saved = match row.total {
                Some(total) => {
                    repo.upsert_grade_total(&GradeTotal {
                        course_id,
                        term,
                        total: Some(total),
                        max_total: None,
                        source: "moodle".into(),
                        updated_at: Some(now.clone()),
                    })
                    .await
                }
                None => repo.clear_grade_total(&course_id, &term, "moodle").await,
            };
            if let Err(error) = saved {
                errors.push(format!("moodle total {}: {error}", course.id));
            }
        }
    }

    /// `false` when the stored copy is still good or the activity has no page
    /// worth reading.
    async fn needs_page(&self, activity: &MoodleActivity) -> bool {
        // A `resource` is the file itself: requesting its page downloads the whole
        // PDF and adds nothing.
        if matches!(activity.modtype.as_str(), "" | "label" | "resource") || activity.url.is_empty()
        {
            return false;
        }

        let id = format!("{}:{}", activity.modtype, activity.cmid);
        // A failed read is reported by `store_activity`, which repeats it.
        let existing = self.deps.repo.activity_state(&id).await.ok().flatten();
        let settled = SETTLED_PAGES.contains(&activity.modtype.as_str());
        existing.is_none_or(|state| {
            state.content_hash.as_deref() != Some(content_hash(activity).as_str())
                || awaits_changes(&state, Utc::now())
                || (state.submitted.is_none()
                    && !(settled && read_recently(state.page_read_at.as_deref(), Utc::now())))
                // A graded activity stored before the grade was parsed is
                // read once more; an ungraded one keeps its `None`.
                || (state.graded == Some(true) && state.grade.is_none())
        })
    }

    #[allow(clippy::too_many_arguments)]
    async fn store_activity(
        &self,
        course_row_id: &str,
        section_row_id: &str,
        activity: &MoodleActivity,
        fetched: Option<Result<MoodleActivityPage, AppError>>,
        calendar: &HashMap<i64, i64>,
        baseline: bool,
        now: &str,
        errors: &mut Vec<String>,
    ) -> Result<(), AppError> {
        let repo = &self.deps.repo;
        if activity.modtype == "label" || activity.modtype.is_empty() {
            return Ok(());
        }

        let id = format!("{}:{}", activity.modtype, activity.cmid);
        let hash = content_hash(activity);
        let existing = repo.activity_state(&id).await?;
        let submitted_before = existing.as_ref().and_then(|state| state.submitted);
        let is_resource = activity.modtype == "resource";

        let mut page = MoodleActivityPage::default();
        let mut page_loaded = false;
        match fetched {
            Some(Ok(fetched)) => {
                page = fetched;
                page_loaded = true;
            }
            Some(Err(error)) => errors.push(format!("moodle page {}: {error}", activity.cmid)),
            None => {}
        }

        let assignment = page.assignment.as_ref();
        let submitted = assignment.map(|value| value.submitted).or(submitted_before);

        // A skipped page must not erase what the last parse stored: only a page
        // that was actually read can clear a field.
        let previous = existing.as_ref();
        let graded = match assignment {
            Some(value) => Some(value.graded),
            None => previous.and_then(|value| value.graded),
        };
        let due_at = match assignment {
            Some(value) => value
                .due_at
                .or_else(|| calendar.get(&activity.cmid).copied()),
            None => calendar
                .get(&activity.cmid)
                .copied()
                .or_else(|| previous.and_then(|value| value.due_at)),
        };
        let open_at = match assignment {
            Some(value) => value.open_at,
            None => previous.and_then(|value| value.open_at),
        };
        let cutoff_at = match assignment {
            Some(value) => value.cutoff_at,
            None => previous.and_then(|value| value.cutoff_at),
        };
        let grade = match assignment {
            Some(value) => value.grade,
            None => previous.and_then(|value| value.grade),
        };
        let description = if page_loaded {
            page.description.clone()
        } else {
            previous
                .map(|value| value.description.clone())
                .unwrap_or_default()
        };

        let is_new = existing.is_none();
        let status = activity_status(activity.modtype.as_str(), submitted, graded, due_at);

        repo.upsert_activity(&Activity {
            id: id.clone(),
            course_id: course_row_id.to_string(),
            section_id: Some(section_row_id.to_string()),
            cmid: Some(activity.cmid),
            name: activity.name.clone(),
            modtype: activity.modtype.clone(),
            url: (!activity.url.is_empty()).then(|| activity.url.clone()),
            due_at,
            open_at,
            cutoff_at,
            status: Some(status.to_string()),
            submitted,
            graded,
            grade,
            max_grade: None,
            description: description.clone(),
            content_hash: Some(hash),
            first_seen_at: is_new.then(|| now.to_string()),
            acknowledged_at: (is_new && baseline).then(|| now.to_string()),
            archived_at: None,
            last_seen_at: Some(now.to_string()),
        })
        .await?;

        if page_loaded {
            repo.mark_page_read(&id, now).await?;
        }

        repo.index_entity("activity", &id, &activity.name, &description)
            .await?;

        if is_new && !baseline {
            diff::mark_new(repo.pool(), "activity", &id).await?;
        }

        let files: Vec<MoodleFile> = if is_resource && !activity.url.is_empty() {
            vec![MoodleFile {
                name: activity.name.clone(),
                url: activity.url.clone(),
                mimetype: None,
                size: None,
            }]
        } else {
            page.files.clone()
        };

        for file in &files {
            let file_id = format!("file:{:x}", hash_text(&file.url));
            let is_new = !repo.file_exists(&file_id).await?;
            repo.upsert_file(&FileItem {
                id: file_id.clone(),
                activity_id: Some(id.clone()),
                course_id: Some(course_row_id.to_string()),
                name: file.name.clone(),
                url: file.url.clone(),
                mimetype: file.mimetype.clone(),
                size: file.size,
                kind: "file".into(),
                sha256: None,
                local_path: None,
                first_seen_at: is_new.then(|| now.to_string()),
                acknowledged_at: (is_new && baseline).then(|| now.to_string()),
                archived_at: None,
                last_seen_at: Some(now.to_string()),
            })
            .await?;

            repo.index_entity("file", &file_id, &file.name, "").await?;

            if is_new && !baseline {
                diff::mark_new(repo.pool(), "file", &file_id).await?;
            }
        }

        Ok(())
    }

    async fn fetch_banner_grades(
        &self,
        errors: &mut Vec<String>,
    ) -> Result<Vec<BannerGrade>, AppError> {
        let periods = self.deps.banner.periods().await?;
        let term = periods
            .iter()
            .find(|period| period.code != "-1")
            .map(|period| period.code.clone())
            .ok_or(AppError::NotFound)?;

        let levels = self.deps.banner.levels(&term).await?;
        let level = levels
            .first()
            .map(|level| level.code.clone())
            .unwrap_or_else(|| "02".to_string());

        let grades = self.deps.banner.grades(&term, &level).await?;
        self.persist_gpa(&term, errors).await;

        Ok(grades)
    }

    /// Banner answers `NotFound` when no GPA is published yet; that is not a
    /// sync failure and it leaves the previous row untouched.
    async fn persist_gpa(&self, term: &str, errors: &mut Vec<String>) {
        match self.deps.banner.gpa(term).await {
            Ok(gpa) => {
                let row = GradeGpa {
                    term: term.to_string(),
                    selected_term: gpa.selected_term,
                    cumulative: gpa.cumulative,
                    source: "banner".into(),
                    updated_at: Some(Utc::now().to_rfc3339()),
                };

                if let Err(error) = self.deps.repo.upsert_gpa(&row).await {
                    errors.push(format!("gpa: {error}"));
                }
            }
            Err(AppError::NotFound) => {}
            Err(error) => errors.push(format!("banner gpa: {error}")),
        }
    }

    async fn persist_grades(
        &self,
        grades: &[BannerGrade],
        by_crn: &HashMap<String, String>,
        errors: &mut Vec<String>,
    ) -> Result<(), AppError> {
        let repo = &self.deps.repo;
        let now = Utc::now().to_rfc3339();

        for grade in grades {
            let Some(course_id) = by_crn.get(&grade.crn) else {
                continue;
            };
            let value = grade_number(grade.final_grade.as_deref());

            if let Err(error) = repo
                .upsert_grade_item(&GradeItem {
                    id: format!("banner:{}:{}", grade.term, grade.crn),
                    course_id: course_id.clone(),
                    term: grade.term.clone(),
                    name: grade.title.clone(),
                    category: None,
                    grade: value,
                    max_grade: Some(7.0),
                    weight: None,
                    contribution: None,
                    source: "banner".into(),
                    raw_json: serde_json::to_string(grade).ok(),
                })
                .await
            {
                errors.push(format!("grade {}: {error}", grade.crn));
            }

            if let Err(error) = repo
                .upsert_grade_total(&GradeTotal {
                    course_id: course_id.clone(),
                    term: grade.term.clone(),
                    total: value,
                    max_total: Some(7.0),
                    source: "banner".into(),
                    updated_at: Some(now.clone()),
                })
                .await
            {
                errors.push(format!("total {}: {error}", grade.crn));
            }
        }

        Ok(())
    }

    /// A course whose request fails keeps the components stored by an earlier
    /// run; the error names only the CRN.
    async fn persist_components(
        &self,
        components: Vec<CourseComponents>,
        by_crn: &HashMap<String, String>,
        errors: &mut Vec<String>,
    ) {
        let now = Utc::now().to_rfc3339();

        for CourseComponents { term, crn, fetched } in components {
            let Some(course_id) = by_crn.get(&crn) else {
                continue;
            };

            let components = match fetched {
                Ok(components) => components,
                Err(error) => {
                    errors.push(format!("components {crn}: {error}"));
                    continue;
                }
            };

            let prefix = format!("banner:{term}:{crn}:");
            let rows: Vec<GradeComponent> = components
                .into_iter()
                .map(|component| GradeComponent {
                    id: format!("{prefix}{}", component.id),
                    course_id: course_id.clone(),
                    term: term.clone(),
                    crn: crn.clone(),
                    parent_id: component
                        .parent_id
                        .map(|parent| format!("{prefix}{parent}")),
                    title: component.title,
                    weight: component.weight,
                    score: component.score,
                    max_score: component.max_score,
                    grade: component.grade,
                    percentage: component.percentage,
                    must_pass: component.must_pass,
                    stage: component.stage,
                    position: component.position,
                    updated_at: Some(now.clone()),
                    code: component.code,
                    grade_text: component.grade_text,
                })
                .collect();

            if let Err(error) = self
                .deps
                .repo
                .replace_grade_components(course_id, &term, &crn, &rows)
                .await
            {
                errors.push(format!("components {crn}: {error}"));
            }
        }
    }

    async fn persist_schedule(
        &self,
        classes: &[EllucianClass],
        events: &[InstructionalEvent],
        by_crn: &HashMap<String, String>,
        errors: &mut Vec<String>,
    ) -> Result<(), AppError> {
        let by_section: HashMap<&str, &str> = classes
            .iter()
            .filter_map(|class| {
                by_crn
                    .get(&class.crn)
                    .map(|course_id| (class.section_id.as_str(), course_id.as_str()))
            })
            .collect();

        for event in events {
            let course_id = event
                .section_id
                .as_deref()
                .and_then(|section| by_section.get(section))
                .map(|value| value.to_string());

            if let Err(error) = self
                .deps
                .repo
                .upsert_schedule_event(&ScheduleEvent {
                    id: event.id.clone(),
                    course_id,
                    title: event.title.clone().unwrap_or_default(),
                    day_of_week: Some(event.day_of_week),
                    start_time: Some(event.start_time.clone()),
                    end_time: Some(event.end_time.clone()),
                    room: event.room.clone(),
                    building: event.building.clone(),
                    instructor: event.instructor.clone(),
                    term: event.term.clone(),
                    raw_json: None,
                    starts_on: event.starts_on.clone(),
                    ends_on: event.ends_on.clone(),
                })
                .await
            {
                errors.push(format!("block {}: {error}", event.id));
            }
        }

        Ok(())
    }

    fn fresh_token(&self) -> CancellationToken {
        let mut guard = self
            .cancel
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.is_cancelled() {
            *guard = CancellationToken::new();
        }
        guard.clone()
    }

    fn is_forced(&self, source: Source) -> bool {
        self.force_failure
            .lock()
            .map(|forced| *forced == Some(source))
            .unwrap_or(false)
    }

    fn forced(&self, source: Source) -> Result<(), AppError> {
        if self.is_forced(source) {
            Err(AppError::Unauthorized)
        } else {
            Ok(())
        }
    }

    async fn check_health(&self, source: Source) -> bool {
        if self.is_forced(source) {
            return false;
        }
        let result = match source {
            Source::Moodle => self.deps.moodle.health().await,
            Source::Ellucian => self.deps.ellucian.health().await,
            Source::Banner => self.deps.banner.health().await,
        };
        matches!(result, Ok(true))
    }

    fn publish(&self, progress: u8, source: Option<Source>, errors: Vec<String>) {
        let status = SyncStatus {
            state: SyncStatusKind::Running,
            source: source.map(contracts::Source::from),
            progress: progress.min(100),
            requests: self.deps.limiter.count(),
            errors,
        };

        if let Ok(mut guard) = self.status.lock() {
            *guard = status.clone();
        }
        self.emit(SyncEvent::Progress(status));
    }

    fn emit(&self, event: SyncEvent) {
        let Some(emitter) = &self.deps.emitter else {
            return;
        };

        let (name, payload) = match event {
            SyncEvent::Progress(status) => ("sync://progress", serde_json::to_value(status)),
            SyncEvent::Finished(run) => ("sync://finished", serde_json::to_value(run)),
        };

        if let Ok(payload) = payload {
            emitter(name, payload);
        }
    }
}

fn status_str(kind: SyncStatusKind) -> &'static str {
    match kind {
        SyncStatusKind::Running => "running",
        SyncStatusKind::Ok => "ok",
        SyncStatusKind::Partial => "partial",
        SyncStatusKind::Failed => "failed",
    }
}

fn hash_text(text: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

fn collapse_spaces(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn content_hash(activity: &MoodleActivity) -> String {
    format!(
        "{:x}",
        hash_text(&format!(
            "{}|{}|{}",
            activity.name, activity.modtype, activity.url
        ))
    )
}

fn due_dates(events: &[MoodleEvent]) -> HashMap<i64, i64> {
    events
        .iter()
        .filter(|event| event.instance > 0 && event.timesort > 0)
        .map(|event| (event.instance, event.timesort))
        .collect()
}

fn grade_number(value: Option<&str>) -> Option<f64> {
    value
        .map(|text| text.trim().replace(',', "."))
        .and_then(|text| text.parse().ok())
}

pub(crate) fn activity_status(
    modtype: &str,
    submitted: Option<bool>,
    graded: Option<bool>,
    due_at: Option<i64>,
) -> &'static str {
    let now = Utc::now().timestamp();

    if graded == Some(true) {
        return "graded";
    }
    if submitted == Some(true) {
        return "submitted";
    }
    if matches!(modtype, "assign" | "quiz") {
        return match due_at {
            Some(due) if due < now => "overdue",
            Some(_) => "pending",
            // An assignment without a due date is still pending work; only the
            // quiz keeps `no_data` for a missing date.
            None if modtype == "assign" => "pending",
            None => "no_data",
        };
    }
    if due_at.is_some() {
        "unconfirmed"
    } else {
        "informational"
    }
}

#[cfg(test)]
mod tests {
    use super::activity_status;

    #[test]
    fn activity_status_uses_canonical_codes() {
        let past = Some(1);
        let future = Some(4_000_000_000);

        assert_eq!(
            activity_status("assign", Some(true), None, past),
            "submitted"
        );
        assert_eq!(activity_status("assign", None, Some(true), past), "graded");
        assert_eq!(activity_status("assign", None, None, past), "overdue");
        assert_eq!(activity_status("assign", None, None, future), "pending");
        assert_eq!(activity_status("assign", None, None, None), "pending");
        assert_eq!(
            activity_status("resource", None, None, future),
            "unconfirmed"
        );
        assert_eq!(
            activity_status("resource", None, None, None),
            "informational"
        );
    }

    #[test]
    fn an_assign_without_a_due_date_is_pending() {
        assert_eq!(activity_status("assign", None, None, None), "pending");
    }
}
