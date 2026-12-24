pub mod auth;
pub mod data;
pub mod data_safety;
pub mod downloads;
pub mod dto;
pub mod notifications;
pub mod submission;
pub mod sync;
pub mod window;

pub use auth::*;
pub use data::*;
pub use data_safety::*;
pub use downloads::*;
pub use dto::*;
pub use notifications::*;
pub use submission::*;
pub use sync::*;
pub use window::*;

use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::error::AppError;
use crate::state::AppState;
use crate::sync::Downloads;

pub type Cmd<T> = Result<T, AppError>;

pub const BROWSER_WINDOW: &str = "browser";

#[tauri::command]
pub async fn open_in_app(app: AppHandle, url: String) -> Cmd<()> {
    let parsed = crate::security::parse_trusted(&url)?;

    let window = match app.get_webview_window(BROWSER_WINDOW) {
        Some(window) => window,
        None => {
            WebviewWindowBuilder::new(&app, BROWSER_WINDOW, WebviewUrl::External(parsed.clone()))
                .title("rust-app")
                .inner_size(1100.0, 800.0)
                .on_navigation(crate::security::trusted_source_url)
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                .build()
                .map_err(|error| AppError::Internal(error.to_string()))?
        }
    };

    window
        .navigate(parsed)
        .map_err(|error| AppError::Internal(error.to_string()))?;
    let _ = window.show();
    let _ = window.set_focus();
    Ok(())
}

#[tauri::command]
pub fn download_file(downloads: State<'_, Downloads>, file_id: String) -> Cmd<()> {
    downloads.enqueue(file_id);
    Ok(())
}

const CLEAR_ORDER: [&str; 18] = [
    "events",
    "search_index",
    "recent_searches",
    "announcements",
    "news_forums",
    "files",
    "activities",
    "sections",
    "grade_gpa",
    "grade_totals",
    "grade_components",
    "grade_items",
    "schedule_events",
    "course_links",
    "courses",
    "course_groups",
    "source_status",
    "sync_runs",
];

/// Deletes every local table except the settings. Returns the rows removed.
pub async fn clear_local_tables(pool: &sqlx::SqlitePool) -> Cmd<u64> {
    let mut deleted = 0u64;

    for table in CLEAR_ORDER {
        let result = sqlx::query(&format!("DELETE FROM {table}"))
            .execute(pool)
            .await
            .map_err(|error| AppError::Internal(error.to_string()))?;
        deleted += result.rows_affected();
    }

    Ok(deleted)
}

async fn clear_local(state: &AppState) -> Cmd<u64> {
    let paths = state.repo.downloaded_paths().await?;
    let _ = clear_recorded_paths(&paths).await;

    clear_local_tables(&state.pool).await
}

/// Deletes the local data. The WebView2 profile is left untouched.
#[tauri::command]
pub async fn clear_data(state: State<'_, AppState>) -> Cmd<u64> {
    clear_local(&state).await
}

/// Deletes the local data and the WebView2 browsing data, then marks the
/// session as disconnected. The interface reloads, so startup sees no data
/// and no session and shows the onboarding again.
#[tauri::command]
pub async fn reset_onboarding(
    app: AppHandle,
    state: State<'_, AppState>,
    session: State<'_, std::sync::Arc<crate::auth::SessionManager>>,
) -> Cmd<u64> {
    let deleted = clear_local(&state).await?;
    session.forget().await;

    let window = app
        .get_webview_window(crate::auth::MAIN_WINDOW)
        .ok_or_else(|| AppError::Internal("no main window available".into()))?;
    window
        .clear_all_browsing_data()
        .map_err(|error| AppError::Internal(error.to_string()))?;

    Ok(deleted)
}
