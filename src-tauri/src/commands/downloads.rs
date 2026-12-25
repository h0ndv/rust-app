use std::path::PathBuf;

use tauri::{State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::commands::Cmd;
use crate::db::repo::Repo;
use crate::error::AppError;
use crate::state::AppState;

/// Path of a downloaded file that still exists. A record pointing to a file
/// the user deleted by hand is cleared, so the interface stops offering it.
pub async fn resolve_downloaded_path(repo: &Repo, file_id: &str) -> Result<PathBuf, AppError> {
    let Some(path) = repo.local_path(file_id).await? else {
        return Err(AppError::NotFound);
    };

    let path = PathBuf::from(path);
    if !path.is_file() {
        repo.clear_downloaded(file_id).await?;
        return Err(AppError::NotFound);
    }

    Ok(path)
}

#[tauri::command]
pub async fn open_downloaded(state: State<'_, AppState>, file_id: String) -> Cmd<()> {
    let path = resolve_downloaded_path(&state.repo, &file_id).await?;

    tauri_plugin_opener::open_path(&path, None::<&str>)
        .map_err(|error| AppError::Internal(format!("could not open the file: {error}")))
}

#[tauri::command]
pub async fn open_downloads_folder(state: State<'_, AppState>) -> Cmd<()> {
    let folder = state.repo.downloads_dir(&state.downloads_fallback).await?;

    // The folder is created on the first download; opening it before that
    // failed with an internal error.
    tokio::fs::create_dir_all(&folder)
        .await
        .map_err(|error| AppError::Internal(format!("could not create the folder: {error}")))?;

    tauri_plugin_opener::open_path(&folder, None::<&str>)
        .map_err(|error| AppError::Internal(format!("could not open the folder: {error}")))
}

/// Asks for a folder and returns it, or `None` when the dialog is dismissed.
/// Nothing is stored here: the interface saves it with the other settings.
#[tauri::command]
pub async fn pick_downloads_folder(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Cmd<Option<String>> {
    let current = state.repo.downloads_dir(&state.downloads_fallback).await?;

    // The native dialog blocks its thread, so it never runs on the async
    // runtime that also drives the window.
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let dialog = window.dialog().file().set_parent(&window);
        let dialog = if current.is_dir() {
            dialog.set_directory(current)
        } else {
            dialog
        };
        dialog.blocking_pick_folder()
    })
    .await
    .map_err(|error| AppError::Internal(format!("the folder dialog failed: {error}")))?;

    Ok(picked
        .and_then(|folder| folder.into_path().ok())
        .map(|folder| folder.display().to_string()))
}
