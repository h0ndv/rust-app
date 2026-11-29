use std::sync::Arc;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::auth::MAIN_WINDOW;
use crate::sync::{SyncOrchestrator, SyncTrigger};

pub struct TrayLabels {
    pub open: &'static str,
    pub sync: &'static str,
    pub quit: &'static str,
}

/// The tray is native chrome, so the labels come from the saved language at
/// startup. Switching language in Settings does not rebuild the menu until the
/// next launch.
pub fn tray_labels(language: &str) -> TrayLabels {
    match language {
        "es" => TrayLabels {
            open: "Abrir",
            sync: "Sincronizar ahora",
            quit: "Salir",
        },
        _ => TrayLabels {
            open: "Open",
            sync: "Sync now",
            quit: "Quit",
        },
    }
}

/// Adds the icon to the notification area. Closing the main window hides it and
/// leaves the process (and the scheduler) running; only `Quit` exits.
pub fn build(app: &AppHandle, language: &str) -> tauri::Result<()> {
    let labels = tray_labels(language);

    let open = MenuItem::with_id(app, "open", labels.open, true, None::<&str>)?;
    let sync = MenuItem::with_id(app, "sync", labels.sync, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", labels.quit, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &sync, &quit])?;

    let builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .tooltip("rust-app")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main(app),
            "sync" => {
                if let Some(sync) = app.try_state::<Arc<SyncOrchestrator>>() {
                    sync.inner().start(SyncTrigger::Manual);
                }
                show_main(app);
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });

    let icon = app.default_window_icon().cloned().unwrap_or_else(|| {
        tauri::image::Image::from_bytes(include_bytes!("../icons/32x32.png"))
            .expect("the bundled tray icon")
    });

    builder.icon(icon).build(app)?;
    Ok(())
}

fn show_main(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
        return;
    };

    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
}

#[cfg(test)]
mod tests {
    use super::tray_labels;

    #[test]
    fn labels_follow_the_saved_language() {
        let spanish = tray_labels("es");
        assert_eq!(spanish.open, "Abrir");
        assert_eq!(spanish.sync, "Sincronizar ahora");
        assert_eq!(spanish.quit, "Salir");
    }

    #[test]
    fn unknown_languages_fall_back_to_english() {
        let english = tray_labels("fr");
        assert_eq!(english.open, "Open");
        assert_eq!(english.quit, "Quit");
    }
}
