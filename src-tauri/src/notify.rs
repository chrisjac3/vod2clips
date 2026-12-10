//! Desktop notifications (#29): the frontend decides when and with which texts; a click brings
//! the window back and opens the given view.

use tauri::{AppHandle, Emitter};

use crate::platform;

/// Tells the frontend which view to open after a click on a notification.
pub const NAVIGATE_EVENT: &str = "app://navigate";

/// Show a notification unless `app.notifications` is off. Returns whether it was shown.
#[tauri::command]
pub async fn notify(app: AppHandle, title: String, body: String, view: String) -> bool {
    if !crate::commands::app_settings().is_some_and(|a| a.notifications) {
        return false;
    }
    let app_id = app.config().identifier.clone();
    let handle = app.clone();
    let on_click = Box::new(move || {
        crate::tray::show_main(&handle);
        let _ = handle.emit(NAVIGATE_EVENT, &view);
    });
    // Showing a toast is a blocking OS call.
    tokio::task::spawn_blocking(move || {
        platform::current().notify(&app_id, &title, &body, on_click)
    })
    .await
    .unwrap_or(false)
}
