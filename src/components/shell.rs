use contracts::{RecoveryNoticeDto, SessionState, Source, TaskFilter};
use dioxus::prelude::*;

use crate::components::primitives::{Alert, AlertVariant, Button, ButtonVariant, SkipLink};
use crate::components::sidebar::{NavCounts, Sidebar, is_active};
use crate::components::top_bar::TopBar;
use crate::domain::{SyncState, source_label};
use crate::features::tasks::{TaskTab, filter_tasks};
use crate::format::format_stamp;
use crate::history::history_steps;
use crate::i18n::{Language, resolve_language, t};
use crate::icons;
use crate::net::use_online;
use crate::router::Route;
use crate::shortcut::use_search_shortcut;
use crate::state::{
    SessionHandle, SyncController, use_app, use_due_notifications, use_session, use_sync_controller,
};

/// The box of the search screen; the shortcut and the screen share it.
pub const SEARCH_INPUT: &str = "search-input";

#[component]
pub fn AppShell() -> Element {
    let app = use_app();
    let current = use_route::<Route>();
    let mut collapsed = use_signal(|| false);
    let is_collapsed = collapsed();
    let SyncController {
        view,
        start,
        cancel,
    } = use_sync_controller();
    let SessionHandle {
        state: session,
        connecting,
        connect,
    } = use_session();
    use_due_notifications();
    let online = use_online();
    let screen = current.to_string();
    let screen = screen.split('?').next().unwrap_or("/").to_string();
    use_effect(use_reactive((&screen,), move |(screen,)| {
        focus_screen(&screen)
    }));

    let navigator = use_navigator();
    let mut search_requests = use_signal(|| 0u32);
    use_search_shortcut(SEARCH_INPUT, move || search_requests += 1);
    use_effect(move || {
        if search_requests() > 0 {
            navigator.push(Route::Search { q: None });
        }
    });

    let counts = use_nav_counts();
    let language = resolve_language(&rust_i18n::locale());
    let last_update = view
        .last_run
        .as_ref()
        .and_then(|run| run.finished_at.as_deref())
        .map(|stamp| update_time(stamp, chrono::Local::now(), language));

    rsx! {
        div { class: "relative h-svh overflow-hidden bg-sidebar text-foreground",
            SkipLink {}
            TopBar {
                collapsed: is_collapsed,
                searching: is_active(&current, &Route::Search { q: None }),
                on_toggle_rail: move |_| collapsed.toggle(),
                steps: history_steps(),
                on_toggle_theme: move |_| app.toggle_theme(),
                on_back: move |_| navigator.go_back(),
                on_forward: move |_| navigator.go_forward(),
            }
            Sidebar { collapsed: is_collapsed, current, counts }
            div {
                class: if is_collapsed {
                    "absolute top-11 right-1.5 bottom-10 left-14 overflow-hidden rounded-2xl border border-border bg-background shadow-sheet"
                } else {
                    "absolute top-11 right-1.5 bottom-10 left-50 overflow-hidden rounded-2xl border border-border bg-background shadow-sheet"
                },
                main {
                    id: "main-content",
                    tabindex: "-1",
                    aria_label: t("a11y.mainContent"),
                    class: "h-full overflow-x-hidden overflow-y-auto [scrollbar-gutter:stable] focus:outline-none",
                    div { class: "mx-auto flex w-full max-w-250 flex-col gap-6 px-10 pt-9 pb-10",
                        ConnectionBanner { online: online() }
                        SyncErrorList { errors: view.errors.clone() }
                        Outlet::<Route> {}
                    }
                }
            }
            div { class: "absolute right-3.5 bottom-2 flex items-center gap-2",
                SessionChip {
                    state: session,
                    connecting,
                    on_connect: move |source| connect.call(source),
                }
                SyncChip {
                    state: view.state,
                    progress: view.progress,
                    source: view.source,
                    last_update,
                    on_sync: move |_| start.call(()),
                    on_cancel: move |_| cancel.call(()),
                }
            }
        }
    }
}

/// The figures of the rail, read again whenever the local data changes. A
/// failed read leaves the rail without figures.
fn use_nav_counts() -> NavCounts {
    let app = use_app();
    let data_version = app.data_version;
    let counts = use_resource(move || {
        let _ = data_version();
        let api = app.api.clone();
        async move {
            let tasks = api.list_tasks(TaskFilter::All).await.unwrap_or_default();
            let news = api.list_news().await.unwrap_or_default();
            NavCounts {
                tasks: filter_tasks(&tasks, TaskTab::ToSubmit).len(),
                news: news.len(),
            }
        }
    });

    counts.cloned().unwrap_or_default()
}

/// Moves the focus to the content region after a screen change, so a keyboard
/// or screen-reader user lands on the new page instead of the old link. The
/// search screen starts in its box, ready to type.
#[cfg(target_arch = "wasm32")]
fn focus_screen(screen: &str) {
    use js_sys::wasm_bindgen::JsCast;

    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let search = (screen == "/buscar")
        .then(|| document.get_element_by_id(SEARCH_INPUT))
        .flatten();
    let target = search
        .or_else(|| document.get_element_by_id("main-content"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok());

    // The region outlives the screen, and so would its scroll position.
    if let Some(region) = document.get_element_by_id("main-content") {
        region.set_scroll_top(0);
    }
    if let Some(target) = target {
        let _ = target.focus();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_screen(_screen: &str) {}

/// The clock alone reads as today, so an older run carries its date.
pub fn update_time(
    finished_at: &str,
    now: chrono::DateTime<chrono::Local>,
    language: Language,
) -> String {
    match chrono::DateTime::parse_from_rfc3339(finished_at) {
        Ok(when) if when.with_timezone(&chrono::Local).date_naive() == now.date_naive() => when
            .with_timezone(&chrono::Local)
            .format("%H:%M")
            .to_string(),
        _ => format_stamp(finished_at, language),
    }
}

/// What the sync chip says. A good run shows only its time: "up to date" would
/// be wrong as soon as the session is lost.
pub fn sync_label(state: SyncState, last_update: Option<String>) -> Option<String> {
    let update = last_update.map(|time| t("shell.lastUpdate").replace("%{time}", &time));
    match state {
        SyncState::Running => Some(t("shell.syncStatus.running")),
        SyncState::Failed => Some(t("shell.syncStatus.failed")),
        SyncState::Partial => {
            let partial = t("shell.syncStatus.partial");
            Some(match update {
                Some(update) => format!("{partial} · {update}"),
                None => partial,
            })
        }
        SyncState::Ok => update,
        SyncState::Idle => Some(update.unwrap_or_else(|| t("shell.notSynced"))),
    }
}

const CHIP: &str = "flex h-6 items-center gap-1.5 rounded-lg bg-secondary px-2 font-mono text-xs font-normal whitespace-nowrap";
const CHIP_BUTTON: &str = "flex h-6 cursor-pointer items-center gap-1.5 rounded-lg bg-secondary px-2 font-mono text-xs font-normal whitespace-nowrap transition-colors hover:bg-accent hover:duration-0 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none";

#[component]
pub fn SyncChip(
    state: SyncState,
    progress: u8,
    #[props(default)] source: Option<Source>,
    #[props(default)] last_update: Option<String>,
    #[props(default)] on_sync: EventHandler<()>,
    #[props(default)] on_cancel: EventHandler<()>,
) -> Element {
    let label = sync_label(state, last_update);

    if state == SyncState::Running {
        return rsx! {
            span { class: CHIP, role: "status",
                {icons::loader("animate-spin text-muted-foreground")}
                if let Some(label) = label {
                    "{label} {progress}%"
                }
                if let Some(source) = source {
                    " · {source_label(source)}"
                }
            }
            button {
                r#type: "button",
                class: CHIP_BUTTON,
                onclick: move |_| on_cancel.call(()),
                "{t(\"common.cancel\")}"
            }
        };
    }

    rsx! {
        button {
            r#type: "button",
            class: CHIP_BUTTON,
            onclick: move |_| on_sync.call(()),
            {icons::reload("text-muted-foreground")}
            if let Some(label) = label {
                span { class: "text-muted-foreground", "{label} ·" }
            }
            "{t(\"shell.sync\")}"
        }
    }
}

/// A connected session needs no notice. Every other state says what is wrong
/// and connects with one click; the tooltip carries the explanation.
#[component]
pub fn SessionChip(
    state: Option<SessionState>,
    connecting: bool,
    on_connect: EventHandler<Option<Source>>,
) -> Element {
    let Some(state) = state else {
        return rsx! {};
    };

    if connecting || matches!(&state, SessionState::Connecting(_)) {
        return rsx! {
            span { class: CHIP, role: "status", title: t("session.connectingBody"),
                {icons::loader("animate-spin text-muted-foreground")}
                "{t(\"session.connectingTitle\")}"
            }
        };
    }

    let (title, body, action, source) = match state {
        SessionState::Connected | SessionState::Connecting(_) => return rsx! {},
        SessionState::Disconnected => (
            t("session.disconnectedTitle"),
            t("session.disconnectedBody"),
            t("session.connect"),
            None,
        ),
        SessionState::Expired(source) => (
            format!("{} · {}", t("session.expiredTitle"), source_label(source)),
            t("session.expiredBody").replace("%{source}", source_label(source)),
            t("session.reconnect"),
            Some(source),
        ),
        SessionState::Partial => (
            t("session.partialTitle"),
            t("session.partialBody"),
            t("session.reconnect"),
            None,
        ),
    };

    rsx! {
        span { role: "status",
            button {
                r#type: "button",
                class: CHIP_BUTTON,
                title: body,
                onclick: move |_| on_connect.call(source),
                span { class: "size-2 rounded-full bg-warning-foreground", aria_hidden: "true" }
                span { class: "text-muted-foreground", "{title} ·" }
                "{action}"
            }
        }
    }
}

#[component]
pub fn ConnectionBanner(online: bool) -> Element {
    if online {
        return rsx! {};
    }

    rsx! {
        div {
            role: "status",
            class: "flex flex-col gap-1 rounded-lg bg-warning p-3 text-warning-foreground",
            span { class: "font-medium", "{t(\"net.offlineTitle\")}" }
            span { class: "text-xs", "{t(\"net.offlineBody\")}" }
        }
    }
}

/// The messages the orchestrator collected, one per failed source or course.
/// They are technical on purpose: the interface localizes the title, not the
/// detail, because the detail names the endpoint that failed.
#[component]
pub fn SyncErrorList(errors: Vec<String>) -> Element {
    if errors.is_empty() {
        return rsx! {};
    }

    rsx! {
        Alert { variant: AlertVariant::Destructive,
            span { class: "font-medium", "{t(\"shell.syncErrors\")}" }
            ul { class: "flex flex-col gap-1 text-xs",
                for (index, error) in errors.iter().enumerate() {
                    li { key: "{index}", "{error}" }
                }
            }
        }
    }
}

#[component]
pub fn RecoveryBanner(notice: RecoveryNoticeDto, on_dismiss: EventHandler<()>) -> Element {
    let title = t("recovery.title");
    let body = t("recovery.body").replace("%{path}", &notice.backup_path);
    let dismiss = t("recovery.dismiss");

    rsx! {
        div {
            role: "status",
            class: "m-4 flex flex-wrap items-center gap-3 rounded-lg bg-error p-3 text-error-foreground",
            div { class: "flex min-w-0 flex-1 flex-col gap-1",
                span { class: "font-medium", "{title}" }
                span { class: "text-xs", "{body}" }
            }
            Button {
                variant: ButtonVariant::Outline,
                onclick: move |_| on_dismiss.call(()),
                "{dismiss}"
            }
        }
    }
}
