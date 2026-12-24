#![cfg(not(target_arch = "wasm32"))]

mod common;

use std::str::FromStr;

use contracts::{RecoveryNoticeDto, SessionState, Source};
use dioxus::prelude::*;
use rust_app_ui::components::shell::sync_status_key;
use rust_app_ui::components::sidebar::is_active;
use rust_app_ui::components::{
    ConnectionBanner, LanguageSelect, RecoveryBanner, SessionBanner, SyncBadge, SyncErrorList,
};
use rust_app_ui::domain::SyncState;
use rust_app_ui::i18n::Language;
use rust_app_ui::router::Route;

#[component]
fn SyncErrorListHarness(errors: Vec<String>) -> Element {
    rsx! {
        SyncErrorList { errors }
    }
}

#[component]
fn SessionBannerHarness(state: Option<SessionState>, connecting: bool) -> Element {
    rsx! {
        SessionBanner { state, connecting, on_connect: |_| {} }
    }
}

#[component]
fn LanguageSelectHarness(value: Language) -> Element {
    rsx! {
        LanguageSelect { value, on_change: |_| {} }
    }
}

#[component]
fn RecoveryBannerHarness(notice: RecoveryNoticeDto) -> Element {
    rsx! {
        RecoveryBanner { notice, on_dismiss: |_| {} }
    }
}

#[test]
fn route_round_trips_course_detail_with_focus() {
    let route = Route::from_str("/ramos/abc?focus=task-1").unwrap();
    assert_eq!(
        route,
        Route::CourseDetail {
            group_id: "abc".into(),
            focus: Some("task-1".into())
        }
    );
    assert_eq!(route.to_string(), "/ramos/abc?focus=task-1");
}

#[test]
fn every_top_level_route_round_trips_its_path() {
    let routes = [
        (Route::Home {}, "/"),
        (Route::Courses {}, "/ramos"),
        (Route::Tasks {}, "/tareas"),
        (Route::Resources {}, "/recursos"),
        (Route::Grades {}, "/notas"),
        (Route::Schedule {}, "/horario"),
        (Route::News {}, "/novedades"),
        (Route::Archive {}, "/archivo"),
        (Route::Search { q: None }, "/buscar"),
        (Route::Settings {}, "/ajustes"),
    ];

    for (route, path) in routes {
        // An optional query leaves a bare `?`, like CourseDetail.
        assert_eq!(route.to_string().trim_end_matches('?'), path);
        assert_eq!(Route::from_str(path).unwrap(), route);
    }
}

#[test]
fn course_detail_without_focus_round_trips() {
    let route = Route::from_str("/ramos/abc").unwrap();
    assert_eq!(
        route,
        Route::CourseDetail {
            group_id: "abc".into(),
            focus: None
        }
    );
    // Dioxus writes the query marker even when the optional argument is absent.
    assert_eq!(route.to_string().trim_end_matches('?'), "/ramos/abc");
}

#[test]
fn session_banner_shows_the_expired_source() {
    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! {
            SessionBannerHarness { state: Some(SessionState::Expired(Source::Moodle)), connecting: false }
        })
    });

    assert!(html.contains("Session expired"), "html was {html}");
    assert!(html.contains("Moodle"), "html was {html}");
    assert!(html.contains("Reconnect"), "html was {html}");
}

#[test]
fn session_banner_offers_connect_without_a_session() {
    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! {
            SessionBannerHarness { state: Some(SessionState::Disconnected), connecting: false }
        })
    });

    assert!(html.contains("No session"), "html was {html}");
    assert!(html.contains("Connect"), "html was {html}");
}

#[test]
fn session_banner_hides_when_connected() {
    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! {
            SessionBannerHarness { state: Some(SessionState::Connected), connecting: false }
        })
    });

    assert!(!html.contains("Session expired"), "html was {html}");
    assert!(!html.contains("No session"), "html was {html}");
}

#[test]
fn sync_badge_shows_running() {
    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! { SyncBadge { state: SyncState::Running, progress: 42 } })
    });

    assert!(html.contains("42"), "html was {html}");
    assert!(html.contains("Syncing"), "html was {html}");
}

#[test]
fn sync_badge_shows_the_idle_label() {
    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! { SyncBadge { state: SyncState::Idle, progress: 0 } })
    });

    assert!(html.contains("Not synced yet"), "html was {html}");
}

#[test]
fn language_select_lists_both_languages() {
    let html = dioxus_ssr::render_element(rsx! {
        LanguageSelectHarness { value: Language::En }
    });

    assert!(html.contains("English"), "html was {html}");
    assert!(html.contains("Español"), "html was {html}");
    assert!(html.contains("value=\"en\""), "html was {html}");
}

#[test]
fn recovery_banner_shows_the_backup_path_and_dismisses() {
    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! {
            RecoveryBannerHarness {
                notice: RecoveryNoticeDto {
                    backup_path: "C:\\data\\panel.db.corrupt-1".into(),
                    reason: "not a database".into(),
                },
            }
        })
    });

    assert!(html.contains("panel.db.corrupt-1"), "html was {html}");
    assert!(html.contains("Dismiss"), "html was {html}");
}

#[test]
fn sync_errors_name_the_failed_sources() {
    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! {
            SyncErrorListHarness {
                errors: vec![
                    "moodle pagina 22053263: timeout".into(),
                    "banner notas: offline".into(),
                ],
            }
        })
    });

    assert!(html.contains("problems"), "html was {html}");
    assert!(html.contains("moodle pagina 22053263"), "html was {html}");
    assert!(html.contains("banner notas"), "html was {html}");
    assert_eq!(html.matches("<li").count(), 2, "html was {html}");
}

#[test]
fn sync_errors_stay_hidden_without_failures() {
    let html = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! {
            SyncErrorListHarness { errors: Vec::new() }
        })
    });

    assert!(html.is_empty(), "html was {html}");
}

#[test]
fn an_offline_shell_warns_about_the_connection() {
    let offline = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! { ConnectionBanner { online: false } })
    });
    let online = common::with_locale(Language::En, || {
        dioxus_ssr::render_element(rsx! { ConnectionBanner { online: true } })
    });

    assert!(offline.contains("No connection"), "html was {offline}");
    assert!(offline.contains("network"), "html was {offline}");
    assert!(online.is_empty(), "html was {online}");
}

#[test]
fn the_last_update_carries_its_date_unless_it_was_today() {
    use chrono::{Duration, Local, TimeZone};

    let now = Local.with_ymd_and_hms(2026, 12, 23, 15, 0, 0).unwrap();
    let stamp = |when: chrono::DateTime<Local>| when.to_rfc3339();
    let label = |when| rust_app_ui::components::shell::update_time(&stamp(when), now, Language::En);

    common::with_locale(Language::En, || {
        assert_eq!(label(now - Duration::hours(2)), "13:00");
        let older = label(now - Duration::days(18));
        assert!(older.starts_with("Dec 05"), "label was {older}");
    });
}

#[test]
fn stored_data_is_not_up_to_date_without_a_session() {
    let key = |state, session: SessionState| sync_status_key(state, Some(&session));

    assert_eq!(
        key(SyncState::Ok, SessionState::Connected),
        "shell.syncStatus.ok"
    );
    assert_eq!(sync_status_key(SyncState::Ok, None), "shell.syncStatus.ok");
    assert_eq!(
        key(SyncState::Ok, SessionState::Disconnected),
        "session.disconnectedTitle"
    );
    assert_eq!(
        key(SyncState::Ok, SessionState::Expired(Source::Moodle)),
        "session.expiredTitle"
    );
    assert_eq!(
        key(SyncState::Ok, SessionState::Partial),
        "session.partialTitle"
    );
    assert_eq!(
        key(SyncState::Running, SessionState::Disconnected),
        "shell.syncStatus.running"
    );
    assert_eq!(
        key(SyncState::Failed, SessionState::Disconnected),
        "shell.syncStatus.failed"
    );
}

#[test]
fn a_detail_screen_keeps_its_list_active() {
    let task = Route::TaskDetail {
        id: "assign:1".into(),
    };

    assert!(is_active(&task, &Route::Tasks {}));
    assert!(!is_active(&task, &Route::Courses {}));
}
