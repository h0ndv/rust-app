#![cfg(not(target_arch = "wasm32"))]

mod common;

use std::any::Any;
use std::rc::Rc;
use std::str::FromStr;

use common::FakeTransport;
use contracts::{
    AssignmentFileDto, GradingDto, SessionState, SubmissionCommentDto, SubmissionDraftDto,
    SubmissionDto, SubmissionFileDto, SubmissionFormDto, SubmissionState, SubmitOutcome,
    SubmitState, TaskCourseDto, TaskDetailDto,
};
use dioxus::core::{AttributeValue, ElementId, Event, NoOpMutations, Template, WriteMutations};
use dioxus::history::{History, MemoryHistory};
use dioxus::html::{
    PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData, set_event_converter,
};
use dioxus::prelude::*;
use dioxus::router::components::HistoryProvider;
use rust_app_ui::api::Api;
use rust_app_ui::components::{TextArea, ToastStore};
use rust_app_ui::error::ErrorKind;
use rust_app_ui::features::task_detail::{
    DetailMode, EditorState, SUBMISSION_CODES, TaskDetailScreen, TaskDetailView,
    submission_code_key,
};
use rust_app_ui::i18n::{Language, t};
use rust_app_ui::router::Route;
use rust_app_ui::state::{AppContext, SyncView};
use serde_json::json;

const OPEN_AT: i64 = 1_794_873_600;
const DUE_AT: i64 = 1_795_521_600;

fn graded_detail() -> TaskDetailDto {
    TaskDetailDto {
        id: "assign:22131066".into(),
        title: "Actividad 1.4 Preprocesamiento".into(),
        course: TaskCourseDto {
            group_id: "moodle:30061".into(),
            group_name: "Mineria de Datos".into(),
            section: Some("00G".into()),
            shortname: Some("30061.202620".into()),
            fullname: "Mineria de Datos".into(),
            teacher: Some("Ana Perez".into()),
        },
        status: Some("calificada".into()),
        submitted: true,
        graded: true,
        grade: Some(5.0),
        open_at: Some(OPEN_AT),
        due_at: Some(DUE_AT),
        cutoff_at: None,
        description_html: "<p>Entrega de la actividad.</p>".into(),
        attachments: vec![AssignmentFileDto {
            name: "Enunciado.pdf".into(),
            url: "https://example.test/enunciado.pdf".into(),
            mimetype: Some("application/pdf".into()),
            size: Some(2048),
        }],
        submission: SubmissionDto {
            state: SubmissionState::Graded,
            can_edit: false,
            group_submission: false,
            files: vec![SubmissionFileDto {
                name: "informe.pdf".into(),
                size: Some(4096),
                url: Some("https://example.test/informe.pdf".into()),
            }],
            online_text: Some("Comentario en linea".into()),
            comments: vec![SubmissionCommentDto {
                id: "c1".into(),
                content: "<p>Buen trabajo.</p>".into(),
                time: Some("2026-11-25T12:00:00Z".into()),
            }],
            comment_enabled: true,
        },
        grading: Some(GradingDto {
            grade: Some(5.0),
            status: "Calificado".into(),
            graded_on: Some("2026-11-25".into()),
            feedback_html: Some("<p>Buen trabajo, revisa la pauta.</p>".into()),
        }),
        form: None,
        warnings: Vec::new(),
        url: None,
    }
}

#[component]
fn DetailHarness(detail: TaskDetailDto) -> Element {
    rsx! {
        TaskDetailView {
            detail,
            mode: DetailMode::Read,
            form: None,
            draft_files: Vec::new(),
            text: String::new(),
            comment: String::new(),
            statement: false,
            outcome: None,
            on_begin: move |_| {},
            on_open: move |_| {},
            on_back: move |_| {},
        }
    }
}

fn render(detail: TaskDetailDto) -> String {
    dioxus_ssr::render_element(rsx! {
        DetailHarness { detail }
    })
}

#[test]
fn read_only_detail_shows_grade_and_feedback() {
    let html = common::with_locale(Language::En, || render(graded_detail()));

    assert!(html.contains("5.0"), "html was {html}");
    assert!(html.contains("Feedback"), "html was {html}");
    assert!(!html.contains("Entregar"), "html was {html}");
    assert!(!html.contains("Edit submission"), "html was {html}");
    assert!(!html.contains("Update submission"), "html was {html}");
}

#[test]
fn a_group_assignment_blocks_the_editor() {
    let mut detail = graded_detail();
    detail.submission.group_submission = true;
    detail.submission.can_edit = true;

    let html = common::with_locale(Language::Es, || render(detail));

    assert!(html.contains("no soportado"), "html was {html}");
    assert!(!html.contains("Entregar"), "html was {html}");
    assert!(!html.contains("Editar entrega"), "html was {html}");
    assert!(!html.contains("Actualizar entrega"), "html was {html}");
}

#[test]
fn the_submission_button_comes_before_the_description() {
    let mut detail = graded_detail();
    detail.submission.can_edit = true;

    let html = common::with_locale(Language::Es, || render(detail));

    let button = html.find("Actualizar entrega").expect("the button");
    let description = html
        .find("Entrega de la actividad.")
        .expect("the description");
    assert!(button < description, "html was {html}");
}

#[test]
fn an_editable_submitted_detail_offers_the_update_label() {
    let mut detail = graded_detail();
    detail.submission.can_edit = true;

    let html = common::with_locale(Language::Es, || render(detail));

    assert!(html.contains("Actualizar entrega"), "html was {html}");
    assert!(!html.contains("Editar entrega"), "html was {html}");
    assert!(!html.contains("Entregar"), "html was {html}");
}

#[test]
fn an_editable_new_detail_offers_to_add_the_submission() {
    let mut detail = graded_detail();
    detail.submitted = false;
    detail.graded = false;
    detail.grade = None;
    detail.grading = None;
    detail.submission.state = SubmissionState::New;
    detail.submission.can_edit = true;

    let html = common::with_locale(Language::Es, || render(detail));

    assert!(html.contains("Hacer entrega"), "html was {html}");
    assert!(!html.contains("Editar entrega"), "html was {html}");
    assert!(!html.contains("Actualizar entrega"), "html was {html}");
    assert!(!html.contains("Entregar"), "html was {html}");
}

#[test]
fn warning_tokens_and_notices_show_in_an_alert() {
    let mut detail = graded_detail();
    detail.warnings = vec![
        "comments_unavailable".into(),
        "live_unavailable".into(),
        "La fecha de entrega ha pasado.".into(),
    ];

    let html = common::with_locale(Language::Es, || render(detail));

    assert!(
        html.contains("No se pudieron cargar los comentarios."),
        "html was {html}"
    );
    assert!(
        html.contains("No se pudo leer Moodle; se muestra la última página sincronizada."),
        "the live fallback is announced: {html}"
    );
    assert!(
        html.contains("La fecha de entrega ha pasado."),
        "html was {html}"
    );
    assert!(!html.contains("comments_unavailable"), "html was {html}");
    assert!(!html.contains("live_unavailable"), "html was {html}");
    assert!(html.contains("Calificación"), "html was {html}");
    assert!(html.contains("Retroalimentación"), "html was {html}");
}

#[test]
fn the_description_container_restores_readable_html() {
    let html = common::with_locale(Language::En, || render(graded_detail()));

    // The typography plugin is not bundled: `prose` produced no CSS and the
    // base reset stripped paragraph margins. The shared class must be there.
    let needle = "Entrega de la actividad.";
    let at = html
        .find(needle)
        .unwrap_or_else(|| panic!("no description in {html}"));
    let start = html[..at]
        .rfind("<div")
        .expect("a container around the copy");
    let container = &html[start..at];

    assert!(
        container.contains("[&#38;_p]:my-2")
            || container.contains("[&amp;_p]:my-2")
            || container.contains("[&_p]:my-2"),
        "the description lost its rich-text class: {container}"
    );
    assert!(
        container.contains("text-sm"),
        "the description lost its size: {container}"
    );
    assert!(
        !container.contains("prose"),
        "a `prose` class has no CSS in this bundle: {container}"
    );
}

#[test]
fn a_closed_detail_shows_the_notice() {
    let mut detail = graded_detail();
    detail.submission.state = SubmissionState::Closed;
    detail.submission.can_edit = false;

    let html = common::with_locale(Language::Es, || render(detail));

    assert!(html.contains("Esta tarea está cerrada."), "html was {html}");
    assert!(!html.contains("Editar entrega"), "html was {html}");
}

#[test]
fn task_detail_route_round_trips_the_activity_id() {
    let route = Route::TaskDetail {
        id: "assign:22131066".into(),
    };
    let text = route.to_string();
    let parsed = Route::from_str(&text).expect("a valid route");

    assert_eq!(parsed, route, "route was {text}");
}

#[tokio::test]
async fn the_api_asks_for_the_activity_detail() {
    let fake = FakeTransport::ok(serde_json::to_value(graded_detail()).expect("a detail payload"));
    let api = Api::new(Rc::new(fake.clone()));

    let detail = api.get_task_detail("assign:22131066").await.unwrap();

    assert_eq!(fake.last_command(), "get_task_detail");
    assert_eq!(fake.last_args(), json!({ "activityId": "assign:22131066" }));
    assert_eq!(detail.id, "assign:22131066");
    assert_eq!(detail.submission.state, SubmissionState::Graded);
}

/// Mirrors the production route pattern without the shell layout, so the screen
/// can mount with a memory history and a fake transport.
#[derive(Clone, Routable, Debug, PartialEq)]
#[rustfmt::skip]
enum TestRoute {
    #[route("/tareas", TasksStub)]
    Tasks {},
    #[route("/tareas/:id", RoutedTaskDetail)]
    TaskDetail { id: String },
}

#[component]
fn TasksStub() -> Element {
    rsx! {
        div { "tasks screen" }
    }
}

#[component]
fn RoutedTaskDetail(id: String) -> Element {
    rsx! {
        TaskDetailScreen { id }
    }
}

#[derive(Props, Clone)]
struct HarnessProps {
    transport: FakeTransport,
    history: Rc<MemoryHistory>,
}

impl PartialEq for HarnessProps {
    fn eq(&self, other: &Self) -> bool {
        self.transport == other.transport && Rc::ptr_eq(&self.history, &other.history)
    }
}

fn harness(props: HarnessProps) -> Element {
    let api = use_hook(|| Api::new(Rc::new(props.transport.clone())));
    let toasts = use_hook(ToastStore::new);
    let sync = use_signal(SyncView::default);
    let session = use_signal(|| None::<SessionState>);
    let data_version = use_signal(|| 0u64);
    let language = use_signal(|| Language::En);
    let theme = use_signal(Default::default);
    use_context_provider(|| AppContext {
        api,
        sync,
        session,
        data_version,
        toasts,
        language,
        theme,
    });

    let history = props.history.clone();

    rsx! {
        HistoryProvider {
            history: move |_| history.clone() as Rc<dyn History>,
            Router::<TestRoute> {}
        }
    }
}

#[derive(Default)]
struct Mutations {
    clicks: Vec<ElementId>,
}

impl WriteMutations for Mutations {
    fn append_children(&mut self, _id: ElementId, _m: usize) {}
    fn assign_node_id(&mut self, _path: &'static [u8], _id: ElementId) {}
    fn create_placeholder(&mut self, _id: ElementId) {}
    fn create_text_node(&mut self, _value: &str, _id: ElementId) {}
    fn load_template(&mut self, _template: Template, _index: usize, _id: ElementId) {}
    fn replace_node_with(&mut self, _id: ElementId, _m: usize) {}
    fn replace_placeholder_with_nodes(&mut self, _path: &'static [u8], _m: usize) {}
    fn insert_nodes_after(&mut self, _id: ElementId, _m: usize) {}
    fn insert_nodes_before(&mut self, _id: ElementId, _m: usize) {}
    fn set_attribute(
        &mut self,
        _name: &'static str,
        _ns: Option<&'static str>,
        _value: &AttributeValue,
        _id: ElementId,
    ) {
    }
    fn set_node_text(&mut self, _value: &str, _id: ElementId) {}
    fn create_event_listener(&mut self, name: &'static str, id: ElementId) {
        if name == "click" {
            self.clicks.push(id);
        }
    }
    fn remove_event_listener(&mut self, _name: &'static str, _id: ElementId) {}
    fn remove_node(&mut self, _id: ElementId) {}
    fn push_root(&mut self, _id: ElementId) {}
}

fn mounted(transport: FakeTransport) -> (VirtualDom, Rc<MemoryHistory>, Mutations) {
    let history = Rc::new(MemoryHistory::default());
    history.push("/tareas".to_string());
    history.push("/tareas/assign:1".to_string());

    let mut vdom = VirtualDom::new_with_props(
        harness,
        HarnessProps {
            transport,
            history: history.clone(),
        },
    );
    let mut mutations = Mutations::default();
    vdom.rebuild(&mut mutations);
    vdom.render_immediate(&mut mutations);

    (vdom, history, mutations)
}

#[test]
fn the_route_id_reaches_the_detail_fetch_and_renders() {
    let mut detail = graded_detail();
    detail.id = "assign:1".into();
    detail.title = "Actividad 1.1".into();
    let fake = FakeTransport::ok(serde_json::to_value(detail).expect("a detail payload"));

    let (vdom, _history, _mutations) = mounted(fake.clone());

    assert_eq!(
        fake.calls(),
        vec![(
            "get_task_detail".to_string(),
            json!({ "activityId": "assign:1" })
        )],
        "html was {}",
        dioxus_ssr::render(&vdom)
    );
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("Actividad 1.1"), "html was {html}");
}

#[test]
fn back_returns_to_the_task_list() {
    // No attachments or files: the back button is the only click listener, so
    // the test does not depend on the render order of the row buttons. The
    // read-only comment box is a second button, so it is off here.
    let mut detail = graded_detail();
    detail.attachments.clear();
    detail.submission.files.clear();
    detail.submission.comment_enabled = false;
    detail.course.group_id.clear();
    let fake = FakeTransport::ok(serde_json::to_value(detail).expect("a detail payload"));
    let (mut vdom, history, mutations) = mounted(fake);

    assert_eq!(history.current_route(), "/tareas/assign:1");
    assert_eq!(
        mutations.clicks.len(),
        1,
        "only the back button is clickable"
    );
    let back = mutations.clicks[0];

    static CONVERTER: std::sync::Once = std::sync::Once::new();
    CONVERTER.call_once(|| set_event_converter(Box::new(SerializedHtmlEventConverter)));

    let data = PlatformEventData::new(Box::new(SerializedMouseData::default()));
    let runtime = vdom.runtime();
    runtime.handle_event("click", Event::<dyn Any>::new(Rc::new(data), true), back);
    vdom.render_immediate(&mut NoOpMutations);

    assert_eq!(history.current_route(), "/tareas");
    let html = dioxus_ssr::render(&vdom);
    assert!(html.contains("tasks screen"), "html was {html}");
}

#[test]
fn the_breadcrumb_links_the_course() {
    let mut detail = graded_detail();
    detail.course.group_id = "g1".into();
    let fake = FakeTransport::ok(serde_json::to_value(detail).expect("a detail payload"));

    let (vdom, _history, _mutations) = mounted(fake);
    let html = dioxus_ssr::render(&vdom);

    assert!(html.contains("href=\"/ramos/g1"), "html was {html}");
}

#[test]
fn moodle_opens_only_with_an_address() {
    let mut linked = graded_detail();
    linked.attachments.clear();
    linked.url = Some("https://example.test/task".into());
    let mut plain = linked.clone();
    plain.url = None;

    common::with_locale(Language::En, || {
        assert!(render(linked).contains(">Open in Moodle<"));
        assert!(!render(plain).contains(">Open in Moodle<"));
    });
}

#[test]
fn a_not_found_detail_shows_the_empty_note() {
    let fake = FakeTransport::err(json!({
        "kind": "not_found",
        "message": "Activity not found"
    }));

    let html = common::with_locale(Language::En, || {
        let (vdom, _history, _mutations) = mounted(fake);
        dioxus_ssr::render(&vdom)
    });

    assert!(
        html.contains("No detail for this activity."),
        "html was {html}"
    );
    assert!(!html.contains("Retry"), "html was {html}");
}

// ---------------------------------------------------------------------------
// The editor, the review, the submission result and the comments.
// ---------------------------------------------------------------------------

fn submission_file(name: &str) -> SubmissionFileDto {
    SubmissionFileDto {
        name: name.into(),
        size: Some(2048),
        url: None,
    }
}

fn editable_detail() -> TaskDetailDto {
    let mut detail = graded_detail();
    detail.submission.can_edit = true;
    detail.submission.comment_enabled = true;
    detail
}

fn editable_form() -> SubmissionFormDto {
    SubmissionFormDto {
        session_id: "s-1".into(),
        has_files: true,
        has_online_text: true,
        online_text: "Texto previo".into(),
        existing_files: vec![submission_file("borrador.pdf")],
        max_files: Some(2),
        max_bytes: Some(1024 * 1024),
        max_area_bytes: None,
        accepted_types: vec!["pdf".into(), "docx".into()],
        requires_statement: true,
        statement_html: Some("<p>Acepto el trabajo propio.</p>".into()),
        can_comment: true,
        expires_at: 0,
    }
}

fn outcome(state: SubmitState, code: Option<&str>) -> SubmitOutcome {
    SubmitOutcome {
        state,
        code: code.map(str::to_string),
        message: None,
        detail: Some(editable_detail()),
    }
}

/// Event handlers can only be created inside a Dioxus runtime, so the view is
/// mounted through a component instead of building the props in the test.
#[derive(Props, Clone, PartialEq)]
struct EditorProps {
    detail: TaskDetailDto,
    mode: DetailMode,
    form: Option<SubmissionFormDto>,
    draft_files: Vec<SubmissionFileDto>,
    text: String,
    comment: String,
    statement: bool,
    outcome: Option<SubmitOutcome>,
    #[props(default)]
    comment_pending: bool,
    #[props(default)]
    comment_failed: bool,
}

#[component]
fn ConflictHarness(text_conflict: bool) -> Element {
    rsx! {
        TaskDetailView {
            detail: editable_detail(),
            mode: DetailMode::Edit,
            form: Some(editable_form()),
            draft_files: Vec::new(),
            text: "Mi borrador".to_string(),
            comment: String::new(),
            statement: false,
            outcome: None,
            text_conflict,
            on_begin: move |_| {},
            on_open: move |_| {},
            on_back: move |_| {},
        }
    }
}

#[component]
fn EditorHarness(props: EditorProps) -> Element {
    rsx! {
        TaskDetailView {
            detail: props.detail,
            mode: props.mode,
            form: props.form,
            draft_files: props.draft_files,
            text: props.text,
            comment: props.comment,
            statement: props.statement,
            outcome: props.outcome,
            comment_pending: props.comment_pending,
            comment_failed: props.comment_failed,
            on_begin: move |_| {},
            on_open: move |_| {},
            on_back: move |_| {},
            on_delete: move |_: String| {},
        }
    }
}

fn render_editor(props: EditorProps) -> String {
    dioxus_ssr::render_element(rsx! {
        EditorHarness {
            detail: props.detail,
            mode: props.mode,
            form: props.form,
            draft_files: props.draft_files,
            text: props.text,
            comment: props.comment,
            statement: props.statement,
            outcome: props.outcome,
            comment_pending: props.comment_pending,
            comment_failed: props.comment_failed,
        }
    })
}

/// The Failed result must reopen the editor through `begin_submission`, which
/// is the screen's `on_retry`; the handlers record which one fired.
#[component]
fn FailedResultHarness() -> Element {
    let mut handled = use_signal(|| "");

    rsx! {
        TaskDetailView {
            detail: editable_detail(),
            mode: DetailMode::Result,
            form: Some(editable_form()),
            draft_files: vec![submission_file("borrador.pdf")],
            text: "Mi respuesta".to_string(),
            comment: String::new(),
            statement: false,
            outcome: Some(outcome(SubmitState::Failed, Some("statement_required"))),
            on_begin: move |_| {},
            on_open: move |_| {},
            on_back: move |_| {},
            on_edit: move |_| handled.set("edited"),
            on_retry: move |_| handled.set("retried"),
        }
        span { "{handled}" }
    }
}

/// The English copy for a key, read under the locale lock so a parallel test
/// cannot flip the language between the render and the assertion.
fn en(key: &str) -> String {
    common::with_locale(Language::En, || t(key))
}

/// The button element that carries `label`, so a test can assert `disabled`
/// without depending on the order of the other buttons.
fn button_for(html: &str, label: &str) -> String {
    let needle = format!(">{label}</button>");
    let end = html
        .find(&needle)
        .unwrap_or_else(|| panic!("no {label} button in {html}"));
    let start = html[..end].rfind("<button").expect("a button start");

    html[start..end + needle.len()].to_string()
}

#[test]
fn the_editor_shows_the_draft_controls_the_hints_and_the_statement() {
    let html = common::with_locale(Language::En, || {
        render_editor(EditorProps {
            detail: editable_detail(),
            mode: DetailMode::Edit,
            form: Some(editable_form()),
            draft_files: vec![submission_file("borrador.pdf")],
            text: "Mi texto".into(),
            comment: "Mi comentario".into(),
            statement: false,
            outcome: None,
            comment_pending: false,
            comment_failed: false,
        })
    });

    assert!(html.contains("Add files"), "html was {html}");
    assert!(html.contains(">Remove<"), "html was {html}");
    assert!(html.contains("Online text"), "html was {html}");
    assert!(html.contains("Mi texto"), "html was {html}");
    assert!(html.contains("Comment"), "html was {html}");
    assert!(html.contains("Mi comentario"), "html was {html}");
    assert!(
        html.contains("Acepto el trabajo propio."),
        "html was {html}"
    );
    assert!(html.contains("At most 2 files"), "html was {html}");
    assert!(html.contains("Up to 1 MB"), "html was {html}");
    assert!(html.contains("Accepted: pdf, docx"), "html was {html}");
    assert!(
        button_for(&html, "Review and submit").contains(" disabled=true"),
        "the review must wait for the statement: {html}"
    );
}

#[test]
fn the_editor_limits_the_areas_to_what_the_form_allows() {
    let mut form = editable_form();
    form.has_online_text = false;
    form.can_comment = false;
    form.requires_statement = false;

    let html = common::with_locale(Language::En, || {
        render_editor(EditorProps {
            detail: editable_detail(),
            mode: DetailMode::Edit,
            form: Some(form),
            draft_files: vec![submission_file("borrador.pdf")],
            text: String::new(),
            comment: String::new(),
            statement: false,
            outcome: None,
            comment_pending: false,
            comment_failed: false,
        })
    });

    assert!(!html.contains(">Online text<"), "html was {html}");
    assert!(!html.contains(">Comment<"), "html was {html}");
    assert!(!html.contains("I accept the statement"), "html was {html}");
    assert!(
        !button_for(&html, "Review and submit").contains(" disabled=true"),
        "nothing blocks a review without a statement: {html}"
    );
}

#[test]
fn the_review_shows_the_draft_not_the_live_files() {
    let mut detail = editable_detail();
    detail.submission.files = vec![submission_file("ya-enviado.pdf")];

    let html = common::with_locale(Language::En, || {
        render_editor(EditorProps {
            detail,
            mode: DetailMode::Review,
            form: Some(editable_form()),
            draft_files: vec![submission_file("borrador.pdf")],
            text: "Mi respuesta".into(),
            comment: "Mi comentario".into(),
            statement: true,
            outcome: None,
            comment_pending: false,
            comment_failed: false,
        })
    });

    assert!(html.contains("borrador.pdf"), "html was {html}");
    assert!(
        !html.contains("ya-enviado.pdf"),
        "the review must use the draft files: {html}"
    );
    assert!(html.contains("Mi respuesta"), "html was {html}");
    assert!(html.contains("Mi comentario"), "html was {html}");
    assert!(html.contains("Statement accepted"), "html was {html}");
    assert!(html.contains(">Submit</button>"), "html was {html}");
}

#[test]
fn a_landed_submission_offers_only_a_comment_retry() {
    let html = common::with_locale(Language::En, || {
        render_editor(EditorProps {
            detail: editable_detail(),
            mode: DetailMode::Result,
            form: None,
            draft_files: Vec::new(),
            text: String::new(),
            comment: "Mi comentario".into(),
            statement: false,
            outcome: Some(outcome(SubmitState::Submitted, None)),
            comment_failed: true,
            comment_pending: false,
        })
    });

    assert!(html.contains(&en("taskDetail.success")), "html was {html}");
    assert!(
        html.contains(&en("taskDetail.commentNotPosted")),
        "the failed comment must be reported: {html}"
    );
    assert!(
        html.contains(&en("taskDetail.commentFailed")),
        "the failed comment explains itself: {html}"
    );
    assert!(html.contains("Retry comment"), "html was {html}");
    assert!(html.contains("Done"), "html was {html}");
    assert!(
        !html.contains(">Submit</button>"),
        "a landed submission is never resubmitted: {html}"
    );
}

#[test]
fn a_pending_comment_shows_progress_and_no_retry() {
    let html = common::with_locale(Language::En, || {
        render_editor(EditorProps {
            detail: editable_detail(),
            mode: DetailMode::Result,
            form: None,
            draft_files: Vec::new(),
            text: String::new(),
            comment: "Mi comentario".into(),
            statement: false,
            outcome: Some(outcome(SubmitState::Submitted, None)),
            comment_pending: true,
            comment_failed: false,
        })
    });

    assert!(html.contains(&en("taskDetail.success")), "html was {html}");
    assert!(
        html.contains(&en("taskDetail.postingComment")),
        "the pending comment must be announced: {html}"
    );
    assert!(html.contains("animate-spin"), "html was {html}");
    assert!(
        !html.contains(&en("taskDetail.commentNotPosted")),
        "a pending comment is not a failure: {html}"
    );
    assert!(
        !html.contains(&en("taskDetail.commentFailed")),
        "a pending comment is not a failure: {html}"
    );
    assert!(!html.contains("Retry comment"), "html was {html}");
}

#[test]
fn a_landed_submission_without_a_comment_is_clean() {
    let html = common::with_locale(Language::En, || {
        render_editor(EditorProps {
            detail: editable_detail(),
            mode: DetailMode::Result,
            form: None,
            draft_files: Vec::new(),
            text: String::new(),
            comment: String::new(),
            statement: false,
            outcome: Some(outcome(SubmitState::Submitted, None)),
            comment_pending: false,
            comment_failed: false,
        })
    });

    assert!(html.contains(&en("taskDetail.success")), "html was {html}");
    assert!(
        !html.contains(&en("taskDetail.commentFailed")),
        "no comment, no warning: {html}"
    );
    assert!(!html.contains("Retry comment"), "html was {html}");
    assert!(
        !html.contains(&en("taskDetail.postingComment")),
        "html was {html}"
    );
}

#[test]
fn an_unconfirmed_draft_says_so_and_offers_a_retry() {
    let html = common::with_locale(Language::En, || {
        render_editor(EditorProps {
            detail: editable_detail(),
            mode: DetailMode::Result,
            form: Some(editable_form()),
            draft_files: vec![submission_file("borrador.pdf")],
            text: "Mi respuesta".into(),
            comment: "Mi comentario".into(),
            statement: true,
            outcome: Some(outcome(
                SubmitState::DraftNotConfirmed,
                Some("confirm_failed"),
            )),
            comment_pending: false,
            comment_failed: false,
        })
    });

    assert!(
        html.contains("Saved as a draft, not confirmed."),
        "html was {html}"
    );
    assert!(html.contains("Retry"), "html was {html}");
    assert!(
        html.contains(&en("errors.submission.confirm_failed")),
        "the code label is shown: {html}"
    );
}

#[test]
fn a_failed_submission_shows_the_code_and_a_reload() {
    let html = common::with_locale(Language::En, || {
        render_editor(EditorProps {
            detail: editable_detail(),
            mode: DetailMode::Result,
            form: Some(editable_form()),
            draft_files: vec![submission_file("borrador.pdf")],
            text: String::new(),
            comment: String::new(),
            statement: false,
            outcome: Some(outcome(SubmitState::Failed, Some("statement_required"))),
            comment_pending: false,
            comment_failed: false,
        })
    });

    assert!(
        html.contains(&en("errors.submission.statement_required")),
        "html was {html}"
    );
    assert!(!html.contains("errors.submission"), "html was {html}");
    assert!(html.contains("Reload"), "html was {html}");
    assert!(
        html.contains(&en("taskDetail.backToEdit")),
        "a pre-write refusal can go back to the draft: {html}"
    );
    assert!(
        !button_for(&html, "Back to editing").contains(" disabled=true"),
        "the action waits for no command: {html}"
    );
}

#[test]
fn the_failed_result_reopens_through_the_retry_handler() {
    let mut vdom = VirtualDom::new(FailedResultHarness);
    let mut mutations = Mutations::default();
    vdom.rebuild(&mut mutations);
    vdom.render_immediate(&mut mutations);

    let clicks = mutations.clicks.clone();
    assert!(!clicks.is_empty(), "the result must offer its actions");

    static CONVERTER: std::sync::Once = std::sync::Once::new();
    CONVERTER.call_once(|| set_event_converter(Box::new(SerializedHtmlEventConverter)));

    let mut handled: Vec<&'static str> = Vec::new();
    for click in clicks {
        let data = PlatformEventData::new(Box::new(SerializedMouseData::default()));
        vdom.runtime()
            .handle_event("click", Event::<dyn Any>::new(Rc::new(data), true), click);
        vdom.render_immediate(&mut NoOpMutations);
        let html = dioxus_ssr::render(&vdom);
        for marker in ["edited", "retried"] {
            if html.contains(marker) && !handled.contains(&marker) {
                handled.push(marker);
            }
        }
    }

    assert!(
        handled.contains(&"retried"),
        "the failed result reopens through begin_submission: {handled:?}"
    );
    assert!(
        !handled.contains(&"edited"),
        "Review's on_edit must not reopen a dead session: {handled:?}"
    );
}

#[test]
fn a_failed_submission_without_a_form_offers_no_editor_entry() {
    let html = common::with_locale(Language::En, || {
        render_editor(EditorProps {
            detail: editable_detail(),
            mode: DetailMode::Result,
            form: None,
            draft_files: Vec::new(),
            text: String::new(),
            comment: String::new(),
            statement: false,
            outcome: Some(outcome(SubmitState::Failed, Some("empty"))),
            comment_pending: false,
            comment_failed: false,
        })
    });

    assert!(html.contains("Reload"), "html was {html}");
    assert!(
        !html.contains(&en("taskDetail.backToEdit")),
        "there is no draft to return to: {html}"
    );
}

#[test]
fn a_failure_without_a_code_shows_the_localized_message() {
    let message = common::with_locale(Language::En, || t("errors.network"));
    let html = common::with_locale(Language::En, || {
        render_editor(EditorProps {
            detail: editable_detail(),
            mode: DetailMode::Result,
            form: Some(editable_form()),
            draft_files: vec![submission_file("borrador.pdf")],
            text: String::new(),
            comment: String::new(),
            statement: false,
            outcome: Some(SubmitOutcome {
                state: SubmitState::Failed,
                code: None,
                message: Some(message.clone()),
                detail: None,
            }),
            comment_pending: false,
            comment_failed: false,
        })
    });

    assert!(html.contains(&message), "html was {html}");
    assert!(
        !html.contains(&en("errors.submission.unknown")),
        "a known message must not fall back to the generic label: {html}"
    );
}

#[test]
fn the_submitting_state_shows_a_spinner_and_no_action() {
    let html = common::with_locale(Language::En, || {
        render_editor(EditorProps {
            detail: editable_detail(),
            mode: DetailMode::Submitting,
            form: Some(editable_form()),
            draft_files: vec![submission_file("borrador.pdf")],
            text: String::new(),
            comment: String::new(),
            statement: true,
            outcome: None,
            comment_pending: false,
            comment_failed: false,
        })
    });

    assert!(html.contains("animate-spin"), "html was {html}");
    assert!(html.contains("Submitting"), "html was {html}");
    assert!(!html.contains(">Submit</button>"), "html was {html}");
}

#[test]
fn the_read_only_comment_box_follows_the_backend_and_the_group_gate() {
    let html = common::with_locale(Language::En, || render(graded_detail()));
    assert!(html.contains("<textarea"), "html was {html}");
    assert!(html.contains("Post comment"), "html was {html}");

    let mut disabled = graded_detail();
    disabled.submission.comment_enabled = false;
    let html = common::with_locale(Language::En, || render(disabled));
    assert!(!html.contains("<textarea"), "html was {html}");

    let mut group = graded_detail();
    group.submission.group_submission = true;
    group.submission.comment_enabled = true;
    let html = common::with_locale(Language::En, || render(group));
    assert!(!html.contains("<textarea"), "html was {html}");
}

#[test]
fn a_text_only_form_offers_no_upload() {
    let mut form = editable_form();
    form.has_files = false;
    form.existing_files.clear();

    let html = common::with_locale(Language::En, || {
        render_editor(EditorProps {
            detail: editable_detail(),
            mode: DetailMode::Edit,
            form: Some(form),
            draft_files: Vec::new(),
            text: String::new(),
            comment: String::new(),
            statement: false,
            outcome: None,
            comment_pending: false,
            comment_failed: false,
        })
    });

    assert!(
        !html.contains(&en("taskDetail.addFiles")),
        "a text-only assignment cannot upload: {html}"
    );
    assert!(
        !html.contains(&en("taskDetail.noFiles")),
        "nor does it miss a file: {html}"
    );
}

#[component]
fn TextAreaHarness() -> Element {
    rsx! {
        TextArea {
            label: "Online text",
            value: "Linea uno\nLinea dos",
            rows: 6,
            oninput: move |_| {},
        }
    }
}

#[test]
fn a_textarea_renders_its_value_label_and_rows() {
    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! {
            TextAreaHarness {}
        })
    });

    assert!(html.contains("<textarea"), "html was {html}");
    assert!(html.contains("Online text"), "html was {html}");
    assert!(html.contains("Linea uno"), "html was {html}");
    assert!(html.contains("Linea dos"), "html was {html}");
    assert!(html.contains(r#"rows="6""#), "html was {html}");
}

#[test]
fn every_submission_code_has_its_own_label() {
    common::with_locale(Language::En, || {
        let unknown = submission_code_key(None);
        assert_eq!(unknown, "errors.submission.unknown");
        assert_eq!(submission_code_key(Some("otro")), unknown);

        for code in SUBMISSION_CODES {
            let key = submission_code_key(Some(code));
            assert_ne!(key, unknown, "{code} falls back to the unknown label");
            let label = t(key);
            assert_ne!(label, key, "{code} echoes its catalog key");
            assert!(!label.is_empty(), "{code} has no copy");
        }
    });
}

// ---------------------------------------------------------------------------
// The pure reducer. `spawn_future` is a no-op off wasm, so the screen's async
// flows cannot run in `cargo test`; these tests pin the transitions instead.
// ---------------------------------------------------------------------------

#[test]
fn begin_seeds_the_editor_from_the_form() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);

    assert_eq!(editor.mode, DetailMode::Edit);
    assert_eq!(editor.files.len(), 1);
    assert_eq!(editor.files[0].name, "borrador.pdf");
    assert_eq!(editor.text, "Texto previo");
    assert_eq!(editor.comment, "");
    assert!(!editor.statement);
    assert!(editor.form.is_some());
}

#[test]
fn begin_seeds_the_editor_from_the_local_draft() {
    let mut editor = EditorState::default();
    editor.begin(
        editable_form(),
        Some(SubmissionDraftDto {
            online_text: "Sin enviar".into(),
            base_text: Some("Texto previo".into()),
            comment: "Comentario sin enviar".into(),
            statement_accepted: true,
        }),
    );

    assert_eq!(editor.text, "Sin enviar");
    assert_eq!(editor.comment, "Comentario sin enviar");
    assert!(editor.statement);
}

#[test]
fn cancelling_only_asks_when_something_would_be_lost() {
    let mut editor = EditorState::default();
    assert!(!editor.has_unsent_work());

    editor.begin(editable_form(), None);
    assert!(!editor.has_unsent_work());

    editor.comment = "  ".into();
    assert!(!editor.has_unsent_work());
    editor.comment = "Nota".into();
    assert!(editor.has_unsent_work());

    editor.begin(editable_form(), None);
    editor.text.push_str(" y algo más");
    assert!(editor.has_unsent_work());

    editor.begin(editable_form(), None);
    editor.uploaded(SubmissionFileDto {
        name: "nuevo.pdf".into(),
        ..Default::default()
    });
    assert!(editor.has_unsent_work());
}

#[test]
fn an_untouched_editor_has_nothing_to_save() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    assert!(editor.local_draft().is_empty());

    editor.text = "Texto nuevo".into();
    assert_eq!(editor.local_draft().online_text, "Texto nuevo");

    editor.text = "Texto previo".into();
    assert!(editor.local_draft().is_empty(), "back to Moodle's text");
}

#[test]
fn a_comment_draft_does_not_hide_a_newer_text_from_moodle() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    editor.comment = "Comentario sin enviar".into();
    let draft = editor.local_draft();

    let mut form = editable_form();
    form.online_text = "Editado en la web".into();
    let mut reopened = EditorState::default();
    reopened.begin(form, Some(draft));

    assert_eq!(reopened.text, "Editado en la web");
    assert_eq!(reopened.comment, "Comentario sin enviar");
}

#[test]
fn a_cleared_text_stays_cleared_after_a_restart() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    editor.text.clear();
    let draft = editor.local_draft();
    assert!(!draft.is_empty(), "clearing the text is a change");

    let mut reopened = EditorState::default();
    reopened.begin(editable_form(), Some(draft));

    assert_eq!(reopened.text, "");
    assert!(!reopened.text_conflict());
}

#[test]
fn a_draft_older_than_the_moodle_text_is_a_conflict_until_resolved() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    editor.text = "Mi borrador".into();
    assert!(!editor.text_conflict(), "Moodle has not changed");

    let mut form = editable_form();
    form.online_text = "Editado en la web".into();
    let mut reopened = EditorState::default();
    reopened.begin(form.clone(), Some(editor.local_draft()));
    assert_eq!(reopened.text, "Mi borrador", "the draft is not lost");
    assert!(reopened.text_conflict());

    let mut again = EditorState::default();
    again.begin(form, Some(reopened.local_draft()));
    assert!(again.text_conflict(), "autosave must not hide the conflict");

    again.use_moodle_text();
    assert_eq!(again.text, "Editado en la web");
    assert!(!again.text_conflict());
    assert!(again.local_draft().is_empty());
}

#[test]
fn the_editor_warns_about_a_newer_moodle_text() {
    let render = |text_conflict: bool| {
        common::with_locale(Language::En, || {
            dioxus_ssr::render_element(rsx! {
                ConflictHarness { text_conflict }
            })
        })
    };

    let html = render(true);
    assert!(
        html.contains("This text changed in Moodle"),
        "html was {html}"
    );
    button_for(&html, "Use the Moodle text");
    assert!(!render(false).contains("Use the Moodle text"));
}

#[test]
fn a_draft_without_an_online_text_field_keeps_the_form_text() {
    let mut form = editable_form();
    form.has_online_text = false;
    form.online_text = "Texto del servidor".into();

    let mut editor = EditorState::default();
    editor.begin(
        form,
        Some(SubmissionDraftDto {
            online_text: "Sin enviar".into(),
            base_text: Some("Texto previo".into()),
            comment: String::new(),
            statement_accepted: false,
        }),
    );

    assert_eq!(editor.text, "Texto del servidor");
}

#[test]
fn a_refusal_leaves_the_screen_read_only() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    editor.start_refused();

    assert_eq!(editor.mode, DetailMode::Read);
    assert!(editor.form.is_none());
    assert!(editor.files.is_empty());
}

#[test]
fn an_expired_session_drops_the_editor() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    editor.session_expired();

    assert_eq!(editor.mode, DetailMode::Read);
    assert!(editor.form.is_none());
    assert!(editor.text.is_empty());
}

#[test]
fn uploads_append_and_dedupe_by_name() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);

    editor.uploaded(submission_file("uno.pdf"));
    editor.uploaded(submission_file("dos.pdf"));
    assert_eq!(editor.files.len(), 3, "the seeded file plus two uploads");

    let mut replaced = submission_file("uno.pdf");
    replaced.size = Some(10);
    editor.uploaded(replaced);
    assert_eq!(editor.files.len(), 3, "a repeated name is not a new row");
    assert_eq!(
        editor
            .files
            .iter()
            .find(|file| file.name == "uno.pdf")
            .and_then(|file| file.size),
        Some(10)
    );
}

#[test]
fn a_delete_answers_with_the_new_file_list() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);

    editor.deleted(vec![submission_file("queda.pdf")]);

    assert_eq!(editor.files.len(), 1);
    assert_eq!(editor.files[0].name, "queda.pdf");
}

#[test]
fn a_landed_submission_spends_the_draft_and_keeps_the_comment() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    editor.comment = "Mi comentario".into();
    editor.statement = true;

    editor.submitted(outcome(SubmitState::Submitted, None));

    assert_eq!(editor.mode, DetailMode::Result);
    assert!(editor.form.is_none());
    assert!(editor.files.is_empty());
    assert!(editor.text.is_empty());
    assert!(!editor.statement);
    assert_eq!(editor.comment, "Mi comentario");
    assert_eq!(
        editor.outcome.as_ref().map(|outcome| outcome.state),
        Some(SubmitState::Submitted)
    );
}

#[test]
fn an_unconfirmed_draft_keeps_everything_for_the_retry() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    editor.uploaded(submission_file("uno.pdf"));
    editor.comment = "Mi comentario".into();
    editor.statement = true;

    editor.draft(outcome(
        SubmitState::DraftNotConfirmed,
        Some("confirm_failed"),
    ));

    assert_eq!(editor.mode, DetailMode::Result);
    assert!(editor.form.is_some());
    assert_eq!(editor.files.len(), 2);
    assert_eq!(editor.text, "Texto previo");
    assert_eq!(editor.comment, "Mi comentario");
    assert!(editor.statement);
}

#[test]
fn a_failed_submission_keeps_the_editor_data() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    editor.comment = "Mi comentario".into();

    editor.failed(outcome(SubmitState::Failed, Some("empty")));

    assert_eq!(editor.mode, DetailMode::Result);
    assert!(editor.form.is_some());
    assert_eq!(editor.text, "Texto previo");
    assert_eq!(editor.comment, "Mi comentario");
}

#[test]
fn a_submit_without_a_login_goes_back_to_the_review_with_everything() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    editor.uploaded(submission_file("nuevo.pdf"));
    editor.text = "Mi respuesta".into();
    editor.statement = true;
    let before = editor.clone();

    editor.submitting();
    editor.submit_error(ErrorKind::Unauthorized, "sesión vencida".into());

    assert_eq!(editor.mode, DetailMode::Review);
    assert_eq!(
        editor,
        EditorState {
            mode: DetailMode::Review,
            ..before
        }
    );
}

#[test]
fn any_other_submit_error_shows_a_failed_result() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);

    editor.submitting();
    editor.submit_error(ErrorKind::Network, "sin red".into());

    assert_eq!(editor.mode, DetailMode::Result);
    let outcome = editor.outcome.expect("a failed outcome");
    assert_eq!(outcome.state, SubmitState::Failed);
    assert_eq!(outcome.message.as_deref(), Some("sin red"));
}

#[test]
fn a_failed_result_reopens_with_a_new_session_and_keeps_the_draft_text() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    editor.text = "Mi respuesta".into();
    editor.comment = "Mi comentario".into();
    // `submit` spends the session for this outcome too: the old form must not
    // be reused, and the typed draft must survive the reseed.
    editor.failed(outcome(SubmitState::Failed, Some("session_expired")));
    assert_eq!(editor.mode, DetailMode::Result);

    let mut form = editable_form();
    form.session_id = "s-2".into();
    form.existing_files = vec![submission_file("nuevo.pdf")];
    // The server's draft text must never overwrite what the user typed.
    form.online_text = "Texto del servidor".into();
    editor.retry(form);

    assert_eq!(editor.mode, DetailMode::Edit);
    assert_eq!(editor.text, "Mi respuesta", "the typed text survives");
    assert_eq!(
        editor.comment, "Mi comentario",
        "the typed comment survives"
    );
    assert_eq!(
        editor.form.as_ref().map(|form| form.session_id.as_str()),
        Some("s-2"),
        "the new session replaces the spent one"
    );
    assert_eq!(editor.files.len(), 1);
    assert_eq!(
        editor.files[0].name, "nuevo.pdf",
        "the new form carries the files"
    );
    assert!(editor.outcome.is_none());
    assert!(!editor.statement, "the statement is accepted again");
}

#[test]
fn a_retry_after_an_unconfirmed_draft_keeps_the_draft_and_the_comment() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    editor.comment = "Mi comentario".into();
    editor.statement = true;
    editor.draft(outcome(
        SubmitState::DraftNotConfirmed,
        Some("confirm_failed"),
    ));

    let mut form = editable_form();
    form.existing_files = vec![submission_file("nuevo.pdf")];
    // The reseed must not overwrite the draft the user already wrote.
    form.online_text = "Texto nuevo".into();
    editor.retry(form);

    assert_eq!(editor.mode, DetailMode::Edit);
    assert_eq!(editor.comment, "Mi comentario", "the comment is never lost");
    assert_eq!(
        editor.text, "Texto previo",
        "the typed text survives the reseed"
    );
    assert_eq!(editor.files[0].name, "nuevo.pdf");
    assert!(!editor.statement, "the statement is accepted again");
    assert!(editor.outcome.is_none());
}

#[test]
fn a_retry_drops_the_text_when_the_new_form_has_no_online_text() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    editor.text = "Mi respuesta".into();
    editor.comment = "Mi comentario".into();
    editor.failed(outcome(SubmitState::Failed, Some("file_missing")));

    let mut form = editable_form();
    form.has_online_text = false;
    form.online_text.clear();
    editor.retry(form);

    assert_eq!(editor.mode, DetailMode::Edit);
    assert!(
        editor.text.is_empty(),
        "the typed text must not survive the reseed"
    );
    assert_eq!(editor.comment, "Mi comentario");
}

#[test]
fn a_failed_comment_flips_a_non_result_mode_and_sets_the_flag() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    editor.comment = "Mi comentario".into();
    assert_eq!(editor.mode, DetailMode::Edit);

    editor.comment_failed();

    assert_eq!(editor.mode, DetailMode::Result);
    assert!(editor.comment_failed);
    assert!(!editor.comment_pending);
    assert_eq!(editor.comment, "Mi comentario");
}

#[test]
fn a_pending_comment_clears_a_previous_failure() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    editor.comment = "Mi comentario".into();
    editor.submitted(outcome(SubmitState::Submitted, None));
    editor.comment_failed();
    assert!(editor.comment_failed);

    editor.comment_pending();

    assert!(editor.comment_pending);
    assert!(!editor.comment_failed, "a retry is not a known failure yet");
    assert_eq!(editor.comment, "Mi comentario");
}

#[test]
fn a_posted_comment_clears_the_text_and_the_flags() {
    let mut editor = EditorState::default();
    editor.begin(editable_form(), None);
    editor.comment = "Mi comentario".into();
    editor.submitted(outcome(SubmitState::Submitted, None));
    editor.comment_pending();

    editor.comment_added();

    assert_eq!(editor.comment, "");
    assert!(!editor.comment_pending);
    assert!(!editor.comment_failed);
    assert_eq!(editor.mode, DetailMode::Result);
}

// ---------------------------------------------------------------------------
// API payloads: the exact command and the exact JSON keys.
// ---------------------------------------------------------------------------

fn api(fake: &FakeTransport) -> Api {
    Api::new(Rc::new(fake.clone()))
}

#[tokio::test]
async fn begin_submission_sends_the_activity_id() {
    let fake = FakeTransport::ok(json!({
        "code": null,
        "message": null,
        "form": serde_json::to_value(editable_form()).expect("a form payload"),
    }));
    let start = api(&fake).begin_submission("assign:1").await.unwrap();

    assert_eq!(fake.last_command(), "begin_submission");
    assert_eq!(fake.last_args(), json!({ "activityId": "assign:1" }));
    assert!(start.form.is_some());
    assert!(start.code.is_none());
}

#[tokio::test]
async fn upload_submission_file_sends_the_session_and_the_path() {
    let fake = FakeTransport::ok(json!({
        "code": null,
        "message": null,
        "file": { "name": "uno.pdf", "size": 10, "url": null },
    }));
    let result = api(&fake)
        .upload_submission_file("s-1", "C:/tmp/uno.pdf")
        .await
        .unwrap();

    assert_eq!(fake.last_command(), "upload_submission_file");
    assert_eq!(
        fake.last_args(),
        json!({ "sessionId": "s-1", "path": "C:/tmp/uno.pdf" })
    );
    assert_eq!(
        result.file.map(|file| file.name),
        Some("uno.pdf".to_string())
    );
}

#[tokio::test]
async fn delete_submission_file_sends_the_session_and_the_name() {
    let fake = FakeTransport::ok(json!({
        "code": null,
        "message": null,
        "files": [{ "name": "queda.pdf", "size": 1, "url": null }],
    }));
    let result = api(&fake)
        .delete_submission_file("s-1", "uno.pdf")
        .await
        .unwrap();

    assert_eq!(fake.last_command(), "delete_submission_file");
    assert_eq!(
        fake.last_args(),
        json!({ "sessionId": "s-1", "name": "uno.pdf" })
    );
    assert_eq!(result.files.len(), 1);
}

#[tokio::test]
async fn pick_submission_files_reports_the_skipped_selections() {
    let fake = FakeTransport::ok(json!({
        "code": null,
        "message": null,
        "files": [{ "path": "C:/tmp/uno.pdf", "name": "uno.pdf", "size": 10 }],
        "skipped": 2,
    }));
    let result = api(&fake).pick_submission_files("s-1").await.unwrap();

    assert_eq!(fake.last_command(), "pick_submission_files");
    assert_eq!(fake.last_args(), json!({ "sessionId": "s-1" }));
    assert_eq!(result.files.len(), 1);
    assert_eq!(result.skipped, 2);
}

#[tokio::test]
async fn submit_assignment_sends_the_text_and_the_statement() {
    let fake = FakeTransport::ok(json!({
        "state": "submitted",
        "code": null,
        "message": null,
        "detail": null,
    }));
    let result = api(&fake)
        .submit_assignment("s-1", "Mi respuesta", true)
        .await
        .unwrap();

    assert_eq!(fake.last_command(), "submit_assignment");
    assert_eq!(
        fake.last_args(),
        json!({
            "sessionId": "s-1",
            "onlineText": "Mi respuesta",
            "statementAccepted": true,
        })
    );
    assert_eq!(result.state, SubmitState::Submitted);
}

#[tokio::test]
async fn submit_assignment_reads_an_unconfirmed_draft() {
    let fake = FakeTransport::ok(json!({
        "state": "draft_not_confirmed",
        "code": "confirm_failed",
        "message": null,
        "detail": null,
    }));
    let result = api(&fake)
        .submit_assignment("s-1", "", false)
        .await
        .unwrap();

    assert_eq!(result.state, SubmitState::DraftNotConfirmed);
    assert_eq!(result.code.as_deref(), Some("confirm_failed"));
}

#[tokio::test]
async fn cancel_submission_sends_the_session() {
    let fake = FakeTransport::ok(serde_json::Value::Null);
    api(&fake).cancel_submission("s-1").await.unwrap();

    assert_eq!(fake.last_command(), "cancel_submission");
    assert_eq!(fake.last_args(), json!({ "sessionId": "s-1" }));
}

#[tokio::test]
async fn add_submission_comment_sends_the_activity_and_the_content() {
    let fake = FakeTransport::ok(serde_json::Value::Null);
    api(&fake)
        .add_submission_comment("assign:1", "Buen trabajo")
        .await
        .unwrap();

    assert_eq!(fake.last_command(), "add_submission_comment");
    assert_eq!(
        fake.last_args(),
        json!({ "activityId": "assign:1", "content": "Buen trabajo" })
    );
}
