//! Tray icon (#29): the queue status as tooltip and quick actions in its menu. The frontend owns
//! the texts (i18n) and the queue state, and sends both with `tray_update`.

use std::sync::Arc;

use serde::Deserialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Window, WindowEvent, Wry};

use crate::jobs::Jobs;

pub const TRAY_ID: &str = "main";
const MAIN_WINDOW: &str = "main";
/// Asks the frontend to queue every open VOD (it knows which ones are live).
pub const PROCESS_EVENT: &str = "tray://process";

/// The menu entries whose text and state change.
struct Items {
    open: MenuItem<Wry>,
    process: MenuItem<Wry>,
    stop: MenuItem<Wry>,
    quit: MenuItem<Wry>,
}

/// Create the tray icon. Until the frontend sends its first update, the texts are English and
/// processing is off.
pub fn init(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open VOD2Clips", true, None::<&str>)?;
    let process = MenuItem::with_id(app, "process", "Process open VODs", false, None::<&str>)?;
    let stop = MenuItem::with_id(app, "stop", "Stop", false, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &PredefinedMenuItem::separator(app)?,
            &process,
            &stop,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip(crate::APP_NAME)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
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
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    app.manage(Items {
        open,
        process,
        stop,
        quit,
    });
    Ok(())
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "open" => show_main(app),
        "process" => {
            let _ = app.emit(PROCESS_EVENT, ());
        }
        "stop" => {
            if let Some(jobs) = app.try_state::<Arc<Jobs>>() {
                jobs.stop();
            }
        }
        "quit" => app.exit(0),
        _ => {}
    }
}

pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// With `app.close_to_tray`, closing the main window hides it; the tray brings it back or quits.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event
        && window.label() == MAIN_WINDOW
        && window.app_handle().tray_by_id(TRAY_ID).is_some()
        && crate::commands::app_settings().is_some_and(|a| a.close_to_tray)
    {
        api.prevent_close();
        let _ = window.hide();
    }
}

#[derive(Debug, Deserialize)]
pub struct Labels {
    open: String,
    process: String,
    stop: String,
    quit: String,
}

/// Texts in the UI language, the status as tooltip, and which actions are possible now.
#[tauri::command]
pub async fn tray_update(
    app: AppHandle,
    labels: Labels,
    tooltip: String,
    can_process: bool,
    can_stop: bool,
) -> Result<(), String> {
    let Some(items) = app.try_state::<Items>() else {
        return Ok(()); // no tray on this desktop
    };
    let e = |e: tauri::Error| e.to_string();
    items.open.set_text(labels.open).map_err(e)?;
    items.process.set_text(labels.process).map_err(e)?;
    items.process.set_enabled(can_process).map_err(e)?;
    items.stop.set_text(labels.stop).map_err(e)?;
    items.stop.set_enabled(can_stop).map_err(e)?;
    items.quit.set_text(labels.quit).map_err(e)?;
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        tray.set_tooltip(Some(tooltip)).map_err(e)?;
    }
    Ok(())
}
