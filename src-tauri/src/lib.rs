pub mod auth;
pub mod banner;
pub mod calendar;
pub mod capture;
pub mod commands;
pub mod db;
pub mod ellucian;
pub mod error;
pub mod events;
pub mod export;
pub mod http;
pub mod moodle;
pub mod security;
pub mod state;
pub mod submission;
pub mod sync;
pub mod tray;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tracing_subscriber::prelude::*;

use auth::SessionManager;
use db::repo::Repo;
use http::HttpClient;
use moodle::client::MoodleClient;
use state::AppState;
use submission::SubmissionService;
use sync::{Downloads, LiveSources, SyncDeps, SyncOrchestrator};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::from_default_env())
        .with(tracing_subscriber::fmt::layer())
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let main_config = app
                .config()
                .app
                .windows
                .iter()
                .find(|window| window.label == auth::MAIN_WINDOW)
                .expect("main window config");

            // The dev server port comes from the effective `build.devUrl`; the
            // dev script starts `dx` on the same value, so the guard follows
            // the config instead of a hardcoded constant.
            let dev_port = if tauri::is_dev() {
                app.config()
                    .build
                    .dev_url
                    .as_ref()
                    .and_then(|url| url.port())
            } else {
                None
            };

            tauri::WebviewWindowBuilder::from_config(app.handle(), main_config)?
                .on_navigation(move |url| crate::security::app_url(url, dev_port))
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                .build()?;

            let handle = app.handle().clone();
            let emitter = tauri_emitter(handle.clone());
            let session = Arc::new(SessionManager::new(
                handle.clone(),
                Some(Arc::clone(&emitter)),
            ));
            session.spawn_health_loop(Duration::from_secs(15 * 60));
            app.manage(Arc::clone(&session));

            let data_dir = app.path().app_data_dir()?;
            let (pool, recovery) =
                tauri::async_runtime::block_on(db::open_with_recovery(&data_dir.join("panel.db")))?;

            let repo = Repo::new(pool.clone());
            let http = HttpClient::new(auth::USER_AGENT);
            let live = Arc::new(LiveSources::new(http.clone(), Arc::clone(&session)));

            // The write side shares the pace and the session of the sync, but
            // lives behind its own client so a read path never reaches the
            // submission methods.
            let submissions = Arc::new(SubmissionService::new(Arc::new(MoodleClient::new(
                http.unmetered(),
                Arc::clone(&session),
            ))));

            let sync = Arc::new(SyncOrchestrator::new(SyncDeps {
                moodle: live.clone(),
                ellucian: live.clone(),
                banner: live.clone(),
                repo: repo.clone(),
                limiter: http.limiter(),
                emitter: Some(Arc::clone(&emitter)),
            }));
            sync.spawn_scheduler();

            let folder = downloads_folder(&data_dir);
            let downloads = Downloads::new(repo.clone(), live, folder.clone(), Some(emitter));

            let language = tauri::async_runtime::block_on(repo.language())
                .unwrap_or_else(|_| "en".to_string());

            app.manage(AppState::new(pool, repo, Arc::clone(&sync), folder));
            app.manage(recovery);
            app.manage(sync);
            app.manage(downloads);
            app.manage(submissions);

            tray::build(app.handle(), &language)?;

            Ok(())
        })
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. }
                if window.label() == auth::MAIN_WINDOW =>
            {
                // The tray keeps the process, the scheduler and the
                // notification listener alive; only Quit exits.
                api.prevent_close();
                let _ = window.hide();
            }
            tauri::WindowEvent::Focused(true)
                if window.label() == auth::MAIN_WINDOW
                    && let Some(session) =
                        window.app_handle().try_state::<Arc<SessionManager>>() =>
            {
                let session = Arc::clone(session.inner());
                tauri::async_runtime::spawn(async move { session.refresh_on_focus().await });
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::connect,
            commands::session_state,
            commands::refresh_session,
            commands::start_sync,
            commands::cancel_sync,
            commands::sync_status,
            commands::get_dashboard,
            commands::has_local_data,
            commands::list_courses,
            commands::get_course,
            commands::list_tasks,
            commands::list_resources,
            commands::list_grades,
            commands::get_schedule,
            commands::list_news,
            commands::acknowledge,
            commands::acknowledge_all,
            commands::search,
            commands::recent_searches,
            commands::get_settings,
            commands::list_sync_runs,
            commands::list_source_status,
            commands::list_archive,
            commands::save_settings,
            commands::set_language,
            commands::set_theme,
            commands::set_window_theme,
            commands::open_in_app,
            commands::download_file,
            commands::open_downloaded,
            commands::open_downloads_folder,
            commands::pick_downloads_folder,
            commands::notification_permission,
            commands::request_notification_permission,
            commands::send_notification,
            commands::export_data,
            commands::export_calendar,
            commands::clear_downloads,
            commands::recovery_notice,
            commands::reset_onboarding,
            commands::clear_data,
            commands::get_task_detail,
            commands::begin_submission,
            commands::save_submission_draft,
            commands::upload_submission_file,
            commands::delete_submission_file,
            commands::pick_submission_files,
            commands::pick_submission_files_agent,
            commands::submit_assignment,
            commands::cancel_submission,
            commands::add_submission_comment
        ])
        .run(tauri::generate_context!())
        .expect("failed to start rust-app");
}

fn downloads_folder(data_dir: &std::path::Path) -> PathBuf {
    std::env::var("USERPROFILE")
        .map(|home| PathBuf::from(home).join("Downloads").join("rust-app"))
        .unwrap_or_else(|_| data_dir.join("downloads"))
}

/// The emitter lives in the binary: the lib does not import the Tauri symbols
/// that drag WebView2 into the tests.
fn tauri_emitter(app: AppHandle) -> events::EventEmitter {
    use tauri::Emitter;
    Arc::new(move |event: &str, payload: serde_json::Value| {
        let _ = app.emit(event, payload);
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn smoke() {
        assert_eq!(2 + 2, 4);
    }
}
