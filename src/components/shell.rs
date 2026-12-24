use contracts::{RecoveryNoticeDto, SessionState, Source};
use dioxus::prelude::*;

use crate::components::primitives::{
    Alert, AlertVariant, Badge, BadgeVariant, Button, ButtonVariant, Progress, SkipLink,
};
use crate::components::sidebar::Sidebar;
use crate::domain::{SyncState, source_label};
use crate::format::format_stamp;
use crate::i18n::{Language, resolve_language, t};
use crate::net::use_online;
use crate::router::Route;
use crate::shortcut::use_search_shortcut;
use crate::state::{
    SessionHandle, SyncController, use_due_notifications, use_session, use_sync_controller,
};

/// The box of the search screen; the shortcut and the screen share it.
pub const SEARCH_INPUT: &str = "search-input";

#[component]
pub fn AppShell() -> Element {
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

    let running = view.state == SyncState::Running;
    let language = resolve_language(&rust_i18n::locale());
    let source = view.source.map(source_label);
    let last_update = view
        .last_run
        .as_ref()
        .and_then(|run| run.finished_at.as_deref())
        .map(|stamp| update_time(stamp, chrono::Local::now(), language))
        .map(|time| t("shell.lastUpdate").replace("%{time}", &time));
    let sync_label = if running {
        t("shell.syncing")
    } else {
        t("shell.sync")
    };

    rsx! {
        div { class: "min-h-svh bg-background text-foreground",
            SkipLink {}
            Sidebar {
                collapsed: is_collapsed,
                current,
                on_toggle: move |_| collapsed.toggle(),
            }
            div {
                class: if is_collapsed {
                    "ml-14 flex min-h-svh flex-col transition-[margin] duration-200"
                } else {
                    "ml-64 flex min-h-svh flex-col transition-[margin] duration-200"
                },
                header { class: "flex h-14 items-center gap-3 border-b border-border px-4",
                    SyncBadge {
                        state: view.state,
                        progress: view.progress,
                        session: session.clone(),
                    }
                    if running {
                        div { class: "flex items-center gap-2",
                            Progress { value: view.progress, class: "w-24" }
                            if let Some(source) = source {
                                span { class: "text-xs text-muted-foreground", "{source}" }
                            }
                        }
                    }
                    if let Some(text) = last_update {
                        span { class: "text-xs text-muted-foreground", "{text}" }
                    }
                    div { class: "ml-auto flex items-center gap-2",
                        if running {
                            Button {
                                variant: ButtonVariant::Outline,
                                onclick: move |_| cancel.call(()),
                                "{t(\"common.cancel\")}"
                            }
                        }
                        Button {
                            variant: ButtonVariant::Outline,
                            disabled: running,
                            onclick: move |_| start.call(()),
                            "{sync_label}"
                        }
                    }
                }
                main {
                    id: "main-content",
                    tabindex: "-1",
                    aria_label: t("a11y.mainContent"),
                    class: "flex-1 overflow-auto p-6 focus:outline-none",
                    ConnectionBanner { online: online() }
                    SyncErrorList { errors: view.errors.clone() }
                    SessionBanner {
                        state: session,
                        connecting,
                        on_connect: move |source| connect.call(source),
                    }
                    Outlet::<Route> {}
                }
            }
        }
    }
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

/// Data from the last sync is not "up to date" while a source has no session:
/// nothing can refresh it. A running or failed sync says more, so it wins.
pub fn sync_status_key(state: SyncState, session: Option<&SessionState>) -> &'static str {
    match (state, session) {
        (SyncState::Running, _) => "shell.syncStatus.running",
        (SyncState::Failed, _) => "shell.syncStatus.failed",
        (_, Some(SessionState::Disconnected)) => "session.disconnectedTitle",
        (_, Some(SessionState::Expired(_))) => "session.expiredTitle",
        (_, Some(SessionState::Partial)) => "session.partialTitle",
        (SyncState::Idle, _) => "shell.notSynced",
        (SyncState::Ok, _) => "shell.syncStatus.ok",
        (SyncState::Partial, _) => "shell.syncStatus.partial",
    }
}

#[component]
pub fn SyncBadge(
    state: SyncState,
    progress: u8,
    #[props(default)] session: Option<SessionState>,
) -> Element {
    let label = t(sync_status_key(state, session.as_ref()));
    let variant = if state == SyncState::Running {
        BadgeVariant::Secondary
    } else {
        BadgeVariant::Outline
    };

    rsx! {
        Badge { variant,
            "{label}"
            if state == SyncState::Running {
                span { class: "text-muted-foreground", "{progress}%" }
            }
        }
    }
}

#[component]
pub fn SessionBanner(
    state: Option<SessionState>,
    connecting: bool,
    on_connect: EventHandler<Option<Source>>,
) -> Element {
    let Some(state) = state else {
        return rsx! {};
    };

    if connecting || matches!(&state, SessionState::Connecting(_)) {
        return rsx! {
            Banner {
                title: t("session.connectingTitle"),
                body: t("session.connectingBody"),
            }
        };
    }

    match state {
        SessionState::Connected => rsx! {},
        SessionState::Disconnected => rsx! {
            Banner {
                title: t("session.disconnectedTitle"),
                body: t("session.disconnectedBody"),
                action: t("session.connect"),
                on_action: move |_| on_connect.call(None),
            }
        },
        SessionState::Expired(source) => rsx! {
            Banner {
                title: t("session.expiredTitle"),
                body: t("session.expiredBody").replace("%{source}", source_label(source)),
                action: t("session.reconnect"),
                on_action: move |_| on_connect.call(Some(source)),
            }
        },
        SessionState::Partial => rsx! {
            Banner {
                title: t("session.partialTitle"),
                body: t("session.partialBody"),
                action: t("session.reconnect"),
                on_action: move |_| on_connect.call(None),
            }
        },
        SessionState::Connecting(_) => rsx! {},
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
            class: "mb-6 flex flex-col gap-1 rounded-md border border-warning/40 bg-warning/5 p-3 text-sm text-warning-foreground",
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
        Alert { variant: AlertVariant::Destructive, class: "mb-6",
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
            class: "m-4 flex flex-wrap items-center gap-3 rounded-lg border border-destructive/40 bg-destructive/5 p-3 text-sm",
            div { class: "flex min-w-0 flex-1 flex-col gap-1",
                span { class: "font-medium", "{title}" }
                span { class: "text-xs text-muted-foreground", "{body}" }
            }
            Button {
                variant: ButtonVariant::Outline,
                onclick: move |_| on_dismiss.call(()),
                "{dismiss}"
            }
        }
    }
}

#[component]
fn Banner(
    title: String,
    body: String,
    #[props(default)] action: Option<String>,
    #[props(default)] on_action: EventHandler<MouseEvent>,
) -> Element {
    rsx! {
        div {
            role: "status",
            class: "mb-6 flex flex-wrap items-center gap-3 rounded-lg border border-primary/30 bg-primary/5 p-3 text-sm",
            div { class: "flex min-w-0 flex-1 flex-col gap-1",
                span { class: "font-medium", "{title}" }
                span { class: "text-xs text-muted-foreground", "{body}" }
            }
            if let Some(action) = action {
                Button {
                    onclick: move |event| on_action.call(event),
                    "{action}"
                }
            }
        }
    }
}
