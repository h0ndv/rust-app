use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;

use rust_app_lib::auth::Source;
use rust_app_lib::banner::models::{BannerComponent, BannerGrade, BannerOption, TermGpa};
use rust_app_lib::db::models::{Course, CourseGroup};
use rust_app_lib::db::repo::Repo;
use rust_app_lib::db::{connect, migrate};
use rust_app_lib::ellucian::models::{EllucianClass, InstructionalEvent};
use rust_app_lib::error::AppError;
use rust_app_lib::http::rate_limit::RateLimiter;
use rust_app_lib::moodle::models::{
    AssignmentState, MoodleActivity, MoodleAnnouncement, MoodleAssignment, MoodleCourse,
    MoodleEvent, MoodleFile, MoodleGradeTotal, MoodleSection,
};
use rust_app_lib::state::AppState;
use rust_app_lib::sync::downloads::safe_name;
use rust_app_lib::sync::sources::{EllucianSource, MoodleActivityPage, MoodleSource, SyncDeps};
use rust_app_lib::sync::{BannerSource, SyncOrchestrator, SyncStatusKind, SyncTrigger};

#[derive(Default)]
struct FakeMoodle {
    calls: AtomicUsize,
    page_urls: std::sync::Mutex<Vec<String>>,
    fail_announcements: bool,
    /// The course page has no news forum.
    without_forum: bool,
    /// Bumped to move the forum: the previous address then answers `NotFound`.
    forum_moves: AtomicUsize,
    /// `course` for a look at the course page, or the forum address read.
    forum_reads: std::sync::Mutex<Vec<String>>,
    graded_page: bool,
    /// Extra activities whose pages take a moment, to observe the concurrency.
    slow_pages: usize,
    /// Their module type; `page` by default.
    slow_modtype: Option<&'static str>,
    in_flight: AtomicUsize,
    peak: AtomicUsize,
    /// Replaces the default published total.
    totals: std::sync::Mutex<Option<Vec<MoodleGradeTotal>>>,
    meeting: Meeting,
}

/// A point the three sources must reach together. A run that reads one source
/// after another never gets past it.
type Meeting = Option<Arc<tokio::sync::Barrier>>;

async fn meet(meeting: &Meeting) -> Result<(), AppError> {
    let Some(barrier) = meeting else {
        return Ok(());
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), barrier.wait())
        .await
        .map(|_| ())
        .map_err(|_| AppError::Network("the other sources were not running".into()))
}

#[async_trait]
impl MoodleSource for FakeMoodle {
    async fn health(&self) -> Result<bool, AppError> {
        Ok(true)
    }

    async fn courses(&self) -> Result<Vec<MoodleCourse>, AppError> {
        Ok(vec![MoodleCourse {
            id: 821_065,
            fullname: "Semestre Pregrado 2026 - 2 Minería de Datos (IGR-00167-00G)".into(),
            shortname: "30061.202620".into(),
            category: "PREGRADO".into(),
        }])
    }

    async fn calendar(&self) -> Result<Vec<MoodleEvent>, AppError> {
        Ok(Vec::new())
    }

    async fn sections(&self, _course_id: i64) -> Result<Vec<MoodleSection>, AppError> {
        meet(&self.meeting).await?;
        let round = self.calls.fetch_add(1, Ordering::SeqCst);
        let mut activities = vec![MoodleActivity {
            cmid: 100,
            name: "Taller 1".into(),
            modtype: "assign".into(),
            url: "https://aulasvirtuales.santotomas.cl/mod/assign/view.php?id=100".into(),
        }];

        if round >= 1 {
            activities.push(MoodleActivity {
                cmid: 200,
                name: "Taller 2".into(),
                modtype: "assign".into(),
                url: "https://aulasvirtuales.santotomas.cl/mod/assign/view.php?id=200".into(),
            });
        }

        activities.extend((0..self.slow_pages).map(|index| {
            let cmid = 1_000 + index as i64;
            MoodleActivity {
                cmid,
                name: format!("Lectura {index}"),
                modtype: self.slow_modtype.unwrap_or("page").into(),
                url: format!("https://aulasvirtuales.santotomas.cl/mod/page/view.php?id={cmid}"),
            }
        }));

        Ok(vec![MoodleSection {
            id: 3,
            name: "Unidad 2".into(),
            activities,
        }])
    }

    async fn activity(&self, url: &str) -> Result<MoodleActivityPage, AppError> {
        self.page_urls.lock().unwrap().push(url.to_string());
        if self.slow_pages > 0 {
            let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(now, Ordering::SeqCst);
            // Later pages answer first, so the order must come from the sync.
            let id: u64 = url.rsplit('=').next().unwrap().parse().unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(30 - (id % 10) * 2)).await;
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
        }
        let assignment = if self.graded_page {
            MoodleAssignment {
                state: AssignmentState::Submitted,
                submitted: true,
                graded: true,
                status_raw: "Enviado para calificar".into(),
                open_at: Some(1_700_000_000),
                due_at: Some(1_900_000_000),
                cutoff_at: None,
                grade: Some(5.5),
            }
        } else {
            MoodleAssignment {
                state: AssignmentState::New,
                submitted: false,
                graded: false,
                status_raw: "Todavía no se han realizado envíos".into(),
                open_at: None,
                due_at: Some(1_900_000_000),
                cutoff_at: None,
                grade: None,
            }
        };

        Ok(MoodleActivityPage {
            // Like the live source: only an assignment page has a submission.
            assignment: url.contains("/mod/assign/").then_some(assignment),
            description: "Enunciado del taller".into(),
            files: vec![MoodleFile {
                name: "enunciado.pdf".into(),
                url: "https://aulasvirtuales.santotomas.cl/pluginfile.php/1/mod_assign/introattachment/0/enunciado.pdf"
                    .into(),
                mimetype: Some("application/pdf".into()),
                size: Some(1024),
            }],
        })
    }

    async fn news_forum(&self, _course_id: i64) -> Result<Option<String>, AppError> {
        self.forum_reads.lock().unwrap().push("course".into());
        Ok((!self.without_forum).then(|| self.forum_url()))
    }

    async fn announcements(&self, forum_url: &str) -> Result<Vec<MoodleAnnouncement>, AppError> {
        self.forum_reads.lock().unwrap().push(forum_url.into());
        if self.fail_announcements {
            return Err(AppError::Parse("foro sin respuesta".into()));
        }
        if forum_url != self.forum_url() {
            return Err(AppError::NotFound);
        }
        Ok(vec![MoodleAnnouncement {
            id: Some(1),
            title: "Cambio de sala".into(),
            body: String::new(),
            url: None,
            published_at: None,
        }])
    }

    async fn grade_totals(&self) -> Result<Vec<MoodleGradeTotal>, AppError> {
        let planned = self.totals.lock().unwrap().clone();
        Ok(planned.unwrap_or_else(|| vec![overview_row(Some(5.5))]))
    }

    async fn download(&self, _url: &str, dest: &Path) -> Result<std::path::PathBuf, AppError> {
        Ok(dest.to_path_buf())
    }
}

impl FakeMoodle {
    fn forum_url(&self) -> String {
        format!("forum-{}", self.forum_moves.load(Ordering::SeqCst))
    }
}

/// The report pads the name with extra spaces, which must not break the match.
fn overview_row(total: Option<f64>) -> MoodleGradeTotal {
    MoodleGradeTotal {
        course: "Semestre Pregrado 2026 - 2  Minería de Datos (IGR-00167-00G) ".into(),
        total,
    }
}

#[derive(Default)]
struct FakeEllucian {
    meeting: Meeting,
}

#[async_trait]
impl EllucianSource for FakeEllucian {
    async fn health(&self) -> Result<bool, AppError> {
        Ok(true)
    }

    async fn classes(&self) -> Result<Vec<EllucianClass>, AppError> {
        meet(&self.meeting).await?;
        Ok(vec![EllucianClass {
            section_id: "sec-1".into(),
            crn: "30061".into(),
            subject: "IGR".into(),
            number: "00167".into(),
            title: "Minería de Datos".into(),
            term: "202620".into(),
            term_title: "Semestre Pregrado 2026 - 2".into(),
            moodle_shortname: None,
        }])
    }

    async fn schedule(
        &self,
        _classes: &[EllucianClass],
    ) -> Result<Vec<InstructionalEvent>, AppError> {
        Ok(vec![InstructionalEvent {
            id: "ev-1".into(),
            section_id: Some("sec-1".into()),
            title: Some("Minería de Datos".into()),
            term: Some("202620".into()),
            day_of_week: 5,
            start_time: "19:21".into(),
            end_time: "20:00".into(),
            room: Some("Sala 401".into()),
            building: Some("Dieciocho N° 1191".into()),
            instructor: Some("DOCENTE UNO DOS".into()),
            starts_on: Some("2026-08-10".into()),
            ends_on: Some("2026-12-31".into()),
        }])
    }
}

#[derive(Clone, Copy)]
enum GpaAnswer {
    Published,
    Missing,
    Failing,
}

/// One answer per `components` call for a CRN, consumed in order; an exhausted
/// list answers an empty table.
type ComponentPlan = std::collections::HashMap<String, Vec<Result<usize, String>>>;

struct FakeBanner {
    gpa_answer: GpaAnswer,
    rows: Vec<(String, bool)>,
    plan: std::sync::Mutex<ComponentPlan>,
    component_calls: std::sync::Mutex<Vec<String>>,
    meeting: Meeting,
}

impl FakeBanner {
    fn with_gpa(gpa_answer: GpaAnswer) -> Self {
        Self {
            gpa_answer,
            rows: vec![("30061".into(), true)],
            plan: std::sync::Mutex::new([("30061".to_string(), vec![Ok(3)])].into_iter().collect()),
            component_calls: std::sync::Mutex::new(Vec::new()),
            meeting: None,
        }
    }

    fn published() -> Self {
        Self::with_gpa(GpaAnswer::Published)
    }

    fn missing() -> Self {
        Self::with_gpa(GpaAnswer::Missing)
    }

    fn failing() -> Self {
        Self::with_gpa(GpaAnswer::Failing)
    }

    fn with_components(rows: &[(&str, bool)], plan: &[(&str, Vec<Result<usize, String>>)]) -> Self {
        Self {
            rows: rows
                .iter()
                .map(|(crn, has)| (crn.to_string(), *has))
                .collect(),
            plan: std::sync::Mutex::new(
                plan.iter()
                    .map(|(crn, answers)| (crn.to_string(), answers.clone()))
                    .collect(),
            ),
            ..Self::published()
        }
    }

    fn component_calls(&self) -> Vec<String> {
        self.component_calls.lock().unwrap().clone()
    }
}

fn fake_component(crn: &str, index: usize) -> BannerComponent {
    BannerComponent {
        id: format!("{crn}-{index}"),
        parent_id: None,
        code: format!("C{index}"),
        title: format!("Component {index}"),
        weight: Some(10.0),
        score: None,
        max_score: Some(100.0),
        grade: None,
        grade_text: None,
        percentage: None,
        must_pass: Some(false),
        stage: Some("F".into()),
        has_children: false,
        position: index as i64,
    }
}

#[async_trait]
impl BannerSource for FakeBanner {
    async fn health(&self) -> Result<bool, AppError> {
        Ok(true)
    }

    async fn periods(&self) -> Result<Vec<BannerOption>, AppError> {
        meet(&self.meeting).await?;
        Ok(vec![
            BannerOption {
                code: "-1".into(),
                description: "Todos los periodos".into(),
            },
            BannerOption {
                code: "202620".into(),
                description: "Semestre Pregrado 2026 - 2".into(),
            },
        ])
    }

    async fn levels(&self, _term: &str) -> Result<Vec<BannerOption>, AppError> {
        Ok(vec![BannerOption {
            code: "02".into(),
            description: "Profesional".into(),
        }])
    }

    async fn grades(&self, term: &str, _level: &str) -> Result<Vec<BannerGrade>, AppError> {
        Ok(self
            .rows
            .iter()
            .map(|(crn, has_component)| BannerGrade {
                subject: "IGR".into(),
                number: "00167".into(),
                crn: crn.clone(),
                section: "00G".into(),
                title: "Minería De Datos".into(),
                final_grade: None,
                midterm_grade: Some("6,2".into()),
                history_final_grade: None,
                calculated_final_grade: None,
                term: term.into(),
                term_title: "Semestre Pregrado 2026 - 2".into(),
                level: "02".into(),
                has_component: *has_component,
            })
            .collect())
    }

    async fn components(&self, _term: &str, crn: &str) -> Result<Vec<BannerComponent>, AppError> {
        self.component_calls.lock().unwrap().push(crn.to_string());
        let mut plan = self.plan.lock().unwrap();
        let answers = plan.entry(crn.to_string()).or_default();
        if answers.is_empty() {
            return Ok(Vec::new());
        }
        match answers.remove(0) {
            Ok(count) => Ok((0..count).map(|index| fake_component(crn, index)).collect()),
            Err(message) => Err(AppError::Network(message)),
        }
    }

    async fn gpa(&self, _term: &str) -> Result<TermGpa, AppError> {
        match self.gpa_answer {
            GpaAnswer::Published => Ok(TermGpa {
                selected_term: Some(5.9),
                cumulative: Some(5.7),
            }),
            GpaAnswer::Missing => Err(AppError::NotFound),
            GpaAnswer::Failing => Err(AppError::Network("offline".into())),
        }
    }
}

async fn test_state_with_moodle(moodle: Arc<dyn MoodleSource>) -> AppState {
    test_state_with_sources(moodle, Arc::new(FakeBanner::published())).await
}

async fn test_state_with_banner(banner: Arc<dyn BannerSource>) -> AppState {
    test_state_with_sources(Arc::new(FakeMoodle::default()), banner).await
}

async fn test_state_with_sources(
    moodle: Arc<dyn MoodleSource>,
    banner: Arc<dyn BannerSource>,
) -> AppState {
    test_state_with_all(moodle, Arc::new(FakeEllucian::default()), banner).await
}

async fn test_state_with_all(
    moodle: Arc<dyn MoodleSource>,
    ellucian: Arc<dyn EllucianSource>,
    banner: Arc<dyn BannerSource>,
) -> AppState {
    let pool = connect(Path::new(":memory:")).await.unwrap();
    migrate(&pool).await.unwrap();
    let repo = Repo::new(pool.clone());

    let deps = SyncDeps {
        moodle,
        ellucian,
        banner,
        repo: repo.clone(),
        limiter: Arc::new(RateLimiter::new(6, 600)),
        emitter: None,
    };

    AppState::new(
        pool,
        repo,
        Arc::new(SyncOrchestrator::new(deps)),
        std::env::temp_dir(),
    )
}

async fn test_state() -> AppState {
    test_state_with_moodle(Arc::new(FakeMoodle::default())).await
}

#[test]
fn limiter_counts_run_requests() {
    let limiter = RateLimiter::new(6, 10);
    assert_eq!(limiter.count(), 0);
}

#[tokio::test]
async fn status_is_terminal_after_run() {
    let state = test_state().await;
    state.sync.run(SyncTrigger::Manual).await.unwrap();

    let status = state.sync.status();
    assert_eq!(status.state, SyncStatusKind::Ok);
    assert_eq!(status.progress, 100);
}

#[tokio::test]
async fn activity_pages_are_read_four_at_a_time_and_stored_in_order() {
    let moodle = Arc::new(FakeMoodle {
        slow_pages: 12,
        ..Default::default()
    });
    let state = test_state_with_moodle(moodle.clone()).await;

    let run = state.sync.run(SyncTrigger::Manual).await.unwrap();

    assert_eq!(run.status, SyncStatusKind::Ok);
    assert_eq!(moodle.peak.load(Ordering::SeqCst), 4);
    let stored: Vec<i64> = sqlx::query_scalar("SELECT cmid FROM activities ORDER BY rowid")
        .fetch_all(&state.pool)
        .await
        .unwrap();
    let expected: Vec<i64> = std::iter::once(100).chain(1_000..1_012).collect();
    assert_eq!(stored, expected);
}

/// Page reads of each run for three activities of `modtype`; the third run
/// happens a day after the pages were read.
async fn page_reads_per_run(modtype: &'static str) -> [usize; 3] {
    let moodle = Arc::new(FakeMoodle {
        slow_pages: 3,
        slow_modtype: Some(modtype),
        ..Default::default()
    });
    let state = test_state_with_moodle(moodle.clone()).await;
    let mut reads = [0; 3];

    for (index, run) in reads.iter_mut().enumerate() {
        if index == 2 {
            sqlx::query("UPDATE activities SET page_read_at = ? WHERE modtype = ?")
                .bind((chrono::Utc::now() - chrono::Duration::hours(25)).to_rfc3339())
                .bind(modtype)
                .execute(&state.pool)
                .await
                .unwrap();
        }
        moodle.page_urls.lock().unwrap().clear();
        state.sync.run(SyncTrigger::Manual).await.unwrap();
        *run = moodle
            .page_urls
            .lock()
            .unwrap()
            .iter()
            .filter(|url| url.contains("id=100") && !url.ends_with("id=100"))
            .count();
    }
    reads
}

#[tokio::test]
async fn the_three_sources_are_read_at_the_same_time() {
    let meeting: Meeting = Some(Arc::new(tokio::sync::Barrier::new(3)));
    let state = test_state_with_all(
        Arc::new(FakeMoodle {
            meeting: meeting.clone(),
            ..Default::default()
        }),
        Arc::new(FakeEllucian {
            meeting: meeting.clone(),
        }),
        Arc::new(FakeBanner {
            meeting,
            ..FakeBanner::published()
        }),
    )
    .await;

    let run = state.sync.run(SyncTrigger::Manual).await.unwrap();

    assert_eq!(run.status, SyncStatusKind::Ok);
}

#[tokio::test]
async fn settled_pages_are_read_once_a_day() {
    for modtype in ["url", "forum", "page"] {
        assert_eq!(page_reads_per_run(modtype).await, [3, 0, 3], "{modtype}");
    }
}

/// What a run asked for to get the announcements.
async fn forum_reads(state: &AppState, moodle: &FakeMoodle) -> Vec<String> {
    moodle.forum_reads.lock().unwrap().clear();
    let run = state.sync.run(SyncTrigger::Manual).await.unwrap();
    assert_eq!(run.status, SyncStatusKind::Ok);
    moodle.forum_reads.lock().unwrap().clone()
}

#[tokio::test]
async fn the_news_forum_is_looked_up_once_a_day_and_read_on_every_run() {
    let moodle = Arc::new(FakeMoodle::default());
    let state = test_state_with_moodle(moodle.clone()).await;

    assert_eq!(forum_reads(&state, &moodle).await, ["course", "forum-0"]);
    assert_eq!(forum_reads(&state, &moodle).await, ["forum-0"]);

    sqlx::query("UPDATE news_forums SET checked_at = ?")
        .bind((chrono::Utc::now() - chrono::Duration::hours(25)).to_rfc3339())
        .execute(&state.pool)
        .await
        .unwrap();
    assert_eq!(forum_reads(&state, &moodle).await, ["course", "forum-0"]);
}

#[tokio::test]
async fn a_course_without_a_news_forum_is_not_searched_again_that_day() {
    let moodle = Arc::new(FakeMoodle {
        without_forum: true,
        ..Default::default()
    });
    let state = test_state_with_moodle(moodle.clone()).await;

    assert_eq!(forum_reads(&state, &moodle).await, ["course"]);
    assert!(forum_reads(&state, &moodle).await.is_empty());
}

#[tokio::test]
async fn a_news_forum_that_is_gone_is_looked_up_at_once() {
    let moodle = Arc::new(FakeMoodle::default());
    let state = test_state_with_moodle(moodle.clone()).await;
    forum_reads(&state, &moodle).await;

    moodle.forum_moves.fetch_add(1, Ordering::SeqCst);

    assert_eq!(
        forum_reads(&state, &moodle).await,
        ["forum-0", "course", "forum-1"]
    );
    assert_eq!(forum_reads(&state, &moodle).await, ["forum-1"]);
}

#[tokio::test]
async fn folders_are_read_on_every_run() {
    assert_eq!(page_reads_per_run("folder").await, [3, 3, 3]);
}

/// Whether a second run reads the assignment page again after the first one
/// stored it as `(submitted, graded, days until due)`.
async fn rereads_assignment(submitted: bool, graded: bool, due_in_days: Option<i64>) -> bool {
    let moodle = Arc::new(FakeMoodle::default());
    let state = test_state_with_moodle(moodle.clone()).await;
    state.sync.run(SyncTrigger::Manual).await.unwrap();

    let due =
        due_in_days.map(|days| (chrono::Utc::now() + chrono::Duration::days(days)).timestamp());
    sqlx::query(
        "UPDATE activities SET submitted = ?, graded = ?, grade = 6.0, due_at = ? WHERE cmid = 100",
    )
    .bind(submitted)
    .bind(graded)
    .bind(due)
    .execute(&state.pool)
    .await
    .unwrap();
    moodle.page_urls.lock().unwrap().clear();
    state.sync.run(SyncTrigger::Manual).await.unwrap();

    let urls = moodle.page_urls.lock().unwrap();
    urls.iter().any(|url| url.ends_with("id=100"))
}

#[tokio::test]
async fn only_assignments_that_can_change_are_read_again() {
    assert!(
        rereads_assignment(true, false, Some(-90)).await,
        "waits for a grade"
    );
    assert!(rereads_assignment(false, false, Some(3)).await, "due soon");
    assert!(
        rereads_assignment(false, false, Some(-3)).await,
        "just overdue"
    );
    assert!(rereads_assignment(false, false, None).await, "no due date");

    assert!(!rereads_assignment(true, true, Some(3)).await, "graded");
    assert!(
        !rereads_assignment(false, false, Some(30)).await,
        "far away"
    );
    assert!(
        !rereads_assignment(false, false, Some(-30)).await,
        "long overdue"
    );
}

#[tokio::test]
async fn a_grade_published_after_the_first_sync_arrives() {
    let moodle = Arc::new(FakeMoodle {
        graded_page: true,
        ..Default::default()
    });
    let state = test_state_with_moodle(moodle).await;
    state.sync.run(SyncTrigger::Manual).await.unwrap();
    sqlx::query("UPDATE activities SET graded = 0, grade = NULL, status = 'submitted'")
        .execute(&state.pool)
        .await
        .unwrap();

    state.sync.run(SyncTrigger::Manual).await.unwrap();

    let (grade, status): (Option<f64>, String) =
        sqlx::query_as("SELECT grade, status FROM activities WHERE cmid = 100")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(grade, Some(5.5));
    assert_eq!(status, "graded");
}

async fn moodle_totals(state: &AppState) -> Vec<Option<f64>> {
    sqlx::query_scalar("SELECT total FROM grade_totals WHERE source = 'moodle'")
        .fetch_all(&state.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_moodle_total_is_stored_and_dropped_when_it_is_withdrawn() {
    let moodle = Arc::new(FakeMoodle::default());
    let state = test_state_with_moodle(moodle.clone()).await;

    state.sync.run(SyncTrigger::Manual).await.unwrap();
    assert_eq!(moodle_totals(&state).await, [Some(5.5)]);

    *moodle.totals.lock().unwrap() = Some(Vec::new());
    state.sync.run(SyncTrigger::Manual).await.unwrap();
    assert_eq!(
        moodle_totals(&state).await,
        [Some(5.5)],
        "a missing row says nothing about the total"
    );

    *moodle.totals.lock().unwrap() = Some(vec![overview_row(None)]);
    state.sync.run(SyncTrigger::Manual).await.unwrap();
    assert!(moodle_totals(&state).await.is_empty());
}

#[tokio::test]
async fn an_ambiguous_course_name_gets_no_total() {
    let moodle = Arc::new(FakeMoodle::default());
    *moodle.totals.lock().unwrap() = Some(vec![overview_row(Some(5.5)), overview_row(Some(6.5))]);
    let state = test_state_with_moodle(moodle).await;

    state.sync.run(SyncTrigger::Manual).await.unwrap();

    assert!(moodle_totals(&state).await.is_empty());
}

#[tokio::test]
async fn announcement_failure_does_not_abort_the_course() {
    let moodle = Arc::new(FakeMoodle {
        calls: AtomicUsize::new(0),
        fail_announcements: true,
        ..Default::default()
    });
    let state = test_state_with_moodle(moodle).await;

    let run = state.sync.run(SyncTrigger::Manual).await.unwrap();

    assert_eq!(run.status, SyncStatusKind::Partial);
    assert_eq!(state.repo.course_count().await.unwrap(), 1);
}

#[tokio::test]
async fn a_skipped_page_keeps_the_open_date_and_grade() {
    let moodle = Arc::new(FakeMoodle {
        graded_page: true,
        ..Default::default()
    });
    let state = test_state_with_moodle(moodle.clone()).await;

    state.sync.run(SyncTrigger::Manual).await.unwrap();
    let first = stored_activity(&state).await;
    assert_eq!(first.0, Some(1_700_000_000));
    assert_eq!(first.1, Some(5.5));

    // The page is unchanged and already submitted, so the second run skips it.
    state.sync.run(SyncTrigger::Manual).await.unwrap();
    let second = stored_activity(&state).await;

    assert_eq!(
        second, first,
        "a skipped page must not erase the parsed open date or grade"
    );
    let page_reads = moodle
        .page_urls
        .lock()
        .unwrap()
        .iter()
        .filter(|url| url.contains("id=100"))
        .count();
    assert_eq!(
        page_reads, 1,
        "the unchanged activity must be fetched only once"
    );
}

async fn stored_activity(state: &AppState) -> (Option<i64>, Option<f64>) {
    sqlx::query_as("SELECT open_at, grade FROM activities WHERE id = 'assign:100'")
        .fetch_one(&state.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn start_returns_running_and_finishes() {
    let state = test_state().await;
    let status = state.sync.start(SyncTrigger::Manual);
    assert_eq!(status.state, SyncStatusKind::Running);

    for _ in 0..200 {
        if state.sync.status().state != SyncStatusKind::Running {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    assert_eq!(state.sync.status().state, SyncStatusKind::Ok);
}

#[tokio::test]
async fn full_run_saves_catalog() {
    let state = test_state().await;
    let run = state
        .sync
        .run(rust_app_lib::sync::SyncTrigger::Manual)
        .await
        .unwrap();

    assert_eq!(run.status, SyncStatusKind::Ok);
    assert_eq!(state.repo.course_count().await.unwrap(), 1);

    let groups = state.repo.list_course_groups().await.unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].code, "IGR-00167");
    assert_eq!(groups[0].name, "Minería de Datos");
    assert_eq!(groups[0].sections.len(), 1);

    let acknowledged: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM activities WHERE acknowledged_at IS NOT NULL AND archived_at IS NULL",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(acknowledged, 1, "one activity, already seen");

    let files: i64 = sqlx::query_scalar("SELECT count(*) FROM files")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(files, 1);

    let events: i64 = sqlx::query_scalar("SELECT count(*) FROM schedule_events")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(events, 1, "the Ellucian schedule");

    let totals: i64 = sqlx::query_scalar("SELECT count(*) FROM grade_totals")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(totals, 2, "Moodle and Banner totals kept apart");
}

#[tokio::test]
async fn expired_session_keeps_data_and_marks_partial() {
    let state = test_state().await;
    state
        .sync
        .run(rust_app_lib::sync::SyncTrigger::Manual)
        .await
        .unwrap();

    let run = state.sync.run_with_failure(Source::Moodle).await.unwrap();

    assert_eq!(run.status, SyncStatusKind::Partial);
    assert!(state.repo.course_count().await.unwrap() > 0);
    assert_eq!(
        state.repo.course_count().await.unwrap(),
        1,
        "the previous course is still there"
    );
}

#[tokio::test]
async fn second_run_marks_only_new_items() {
    let state = test_state().await;
    state
        .sync
        .run(rust_app_lib::sync::SyncTrigger::Manual)
        .await
        .unwrap();
    state
        .sync
        .run(rust_app_lib::sync::SyncTrigger::Manual)
        .await
        .unwrap();

    let old: Option<String> =
        sqlx::query_scalar("SELECT acknowledged_at FROM activities WHERE id = 'assign:100'")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    let new: Option<String> =
        sqlx::query_scalar("SELECT acknowledged_at FROM activities WHERE id = 'assign:200'")
            .fetch_one(&state.pool)
            .await
            .unwrap();

    assert!(old.is_some(), "the known activity stays acknowledged");
    assert!(new.is_none(), "the new one stays new");

    let events: i64 = sqlx::query_scalar("SELECT count(*) FROM events WHERE kind = 'activity'")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(events, 1, "only the event of the new activity");
}

#[tokio::test]
async fn archives_disappeared_items_only_if_course_synced() {
    let state = test_state().await;
    let now = chrono::Utc::now();
    let stale = (now - chrono::Duration::days(8)).to_rfc3339();
    let fresh = now.to_rfc3339();

    let repo = &state.repo;
    repo.upsert_catalog(
        &[CourseGroup {
            id: "IGR-00167".into(),
            code: "IGR-00167".into(),
            name: "Minería de Datos".into(),
        }],
        &[
            Course {
                id: "moodle:1".into(),
                group_id: Some("IGR-00167".into()),
                source: "moodle".into(),
                moodle_id: Some(1),
                banner_crn: None,
                shortname: Some("30061.202620".into()),
                fullname: "Minería de Datos".into(),
                section: Some("00G".into()),
                term: Some("202620".into()),
                teacher: None,
                moodle_url: None,
                banner_url: None,
                last_synced_at: Some(fresh.clone()),
            },
            Course {
                id: "moodle:2".into(),
                group_id: None,
                source: "moodle".into(),
                moodle_id: Some(2),
                banner_crn: None,
                shortname: Some("30060.202620".into()),
                fullname: "Ramo Caído".into(),
                section: None,
                term: None,
                teacher: None,
                moodle_url: None,
                banner_url: None,
                last_synced_at: Some(stale.clone()),
            },
        ],
    )
    .await
    .unwrap();

    for (id, course) in [("assign:1", "moodle:1"), ("assign:2", "moodle:2")] {
        sqlx::query(
            "INSERT INTO activities (id, course_id, name, modtype, last_seen_at)
             VALUES (?, ?, 'Vieja', 'assign', ?)",
        )
        .bind(id)
        .bind(course)
        .bind(&stale)
        .execute(&state.pool)
        .await
        .unwrap();
    }

    let archived = rust_app_lib::sync::archive_stale(&state.pool, now)
        .await
        .unwrap();
    assert_eq!(archived, 1);

    let archived_first: Option<String> =
        sqlx::query_scalar("SELECT archived_at FROM activities WHERE id = 'assign:1'")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    let archived_second: Option<String> =
        sqlx::query_scalar("SELECT archived_at FROM activities WHERE id = 'assign:2'")
            .fetch_one(&state.pool)
            .await
            .unwrap();

    assert!(archived_first.is_some(), "the course that synced archives");
    assert!(
        archived_second.is_none(),
        "the failed course archives nothing"
    );
}

#[test]
fn file_name_is_safe() {
    assert_eq!(safe_name("../../x.pdf"), "x.pdf");
    assert_eq!(safe_name("a\\b.pdf"), "b.pdf");
    assert_eq!(safe_name(".."), "archivo");

    let long = format!("{}.pdf", "a".repeat(300));
    let safe = safe_name(&long);
    assert_eq!(safe.chars().count(), 120);
    assert!(safe.ends_with(".pdf"));
}

#[tokio::test]
async fn full_run_saves_the_term_gpa() {
    let state = test_state().await;
    let run = state.sync.run(SyncTrigger::Manual).await.unwrap();

    assert_eq!(run.status, SyncStatusKind::Ok);
    assert_eq!(
        state.repo.gpa_for("202620").await.unwrap(),
        Some(5.9),
        "the selected-term GPA is persisted"
    );
    assert_eq!(
        state.repo.gpa_for("202610").await.unwrap(),
        None,
        "another term has no GPA"
    );
}

#[tokio::test]
async fn a_missing_gpa_does_not_fail_the_run() {
    let state = test_state_with_banner(Arc::new(FakeBanner::missing())).await;
    let run = state.sync.run(SyncTrigger::Manual).await.unwrap();

    assert_eq!(run.status, SyncStatusKind::Ok);
    assert_eq!(state.repo.gpa_for("202620").await.unwrap(), None);
}

#[tokio::test]
async fn a_gpa_error_marks_the_run_partial_and_keeps_the_grades() {
    let state = test_state_with_banner(Arc::new(FakeBanner::failing())).await;
    let run = state.sync.run(SyncTrigger::Manual).await.unwrap();

    assert_eq!(run.status, SyncStatusKind::Partial);

    let grades: i64 =
        sqlx::query_scalar("SELECT count(*) FROM grade_items WHERE source = 'banner'")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(grades, 1, "the grades still land");
    assert_eq!(state.repo.gpa_for("202620").await.unwrap(), None);
}

async fn components_for(state: &AppState, crn: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM grade_components WHERE crn = ?")
        .bind(crn)
        .fetch_one(&state.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_course_with_components_stores_them() {
    let state = test_state().await;
    let run = state.sync.run(SyncTrigger::Manual).await.unwrap();

    assert_eq!(run.status, SyncStatusKind::Ok);
    assert_eq!(components_for(&state, "30061").await, 3);
}

#[tokio::test]
async fn a_course_without_components_is_not_requested() {
    let banner = Arc::new(FakeBanner::with_components(&[("30061", false)], &[]));
    let state = test_state_with_banner(banner.clone()).await;
    state.sync.run(SyncTrigger::Manual).await.unwrap();

    assert!(banner.component_calls().is_empty());
    assert_eq!(components_for(&state, "30061").await, 0);
}

#[tokio::test]
async fn a_failing_course_keeps_its_components_and_the_others_still_sync() {
    let banner = Arc::new(FakeBanner::with_components(
        &[("30061", true), ("30060", true)],
        &[
            ("30061", vec![Ok(3), Err("offline".into())]),
            ("30060", vec![Ok(1), Ok(2)]),
        ],
    ));
    let state = test_state_with_banner(banner).await;

    state.sync.run(SyncTrigger::Manual).await.unwrap();
    let second = state.sync.run(SyncTrigger::Manual).await.unwrap();

    assert_eq!(
        components_for(&state, "30061").await,
        3,
        "kept from the first run"
    );
    assert_eq!(
        components_for(&state, "30060").await,
        2,
        "replaced by the second run"
    );
    assert_eq!(second.status, SyncStatusKind::Partial);
    let errors = state.sync.status().errors;
    assert!(
        errors.iter().any(|error| error.contains("30061")),
        "{errors:?}"
    );
    assert!(
        !errors.iter().any(|error| error.contains("30060")),
        "{errors:?}"
    );
}
