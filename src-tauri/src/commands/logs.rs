//! Logs view: search the log files and export them redacted for a bug report.

use std::path::PathBuf;

use serde::Serialize;

use crate::logs::{self, Level, LogLine, Logs};

/// Lines sent to the view at most; the newest ones win.
const MAX_LINES: usize = 2000;

#[derive(Debug, Serialize)]
pub struct LogPage {
    /// The newest matching lines, oldest first.
    lines: Vec<LogLine>,
    /// How many lines matched in total.
    total: usize,
    /// The logs folder, for "Open folder".
    dir: Option<PathBuf>,
}

fn logs_dir() -> Result<PathBuf, String> {
    crate::logs_dir().ok_or_else(|| "no folder for app data".to_owned())
}

/// Lines of all log files containing `query` (case-insensitive) at `level` or above.
#[tauri::command]
pub async fn logs_search(query: String, level: Option<Level>) -> Result<LogPage, String> {
    let dir = logs_dir()?;
    tokio::task::spawn_blocking(move || {
        let logs = Logs::read(&dir).map_err(|e| format!("could not read the logs: {e}"))?;
        let (lines, total) = logs.search(&query, level, MAX_LINES);
        Ok(LogPage {
            lines: lines.into_iter().cloned().collect(),
            total,
            dir: Some(dir),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// `system.json` (versions, OS, system check) and `config.json` for the diagnostics zip (#332),
/// plus the channel name to redact. Parts that cannot be read are left out, not fatal.
fn diagnostics(app: &tauri::AppHandle) -> (Vec<(&'static str, String)>, String) {
    let platform = crate::platform::current();
    let system = serde_json::json!({
        "app_version": app.package_info().version.to_string(),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "system_check": super::setup::system_check_with(platform.as_ref(), tauri::webview_version().ok()).ok(),
    });
    let mut files = vec![("system.json", format!("{system:#}"))];
    let config =
        super::setup::store(platform.as_ref()).and_then(|s| s.load().map_err(|e| e.to_string()));
    let channel = match config {
        Ok(config) => {
            if let Ok(text) = serde_json::to_string_pretty(&config) {
                files.push(("config.json", text));
            }
            config.pipeline.channel
        }
        Err(_) => String::new(),
    };
    (files, channel)
}

/// Ask where to save, then write all logs, the system check and the settings redacted into a
/// zip there; `None` when cancelled.
#[tauri::command]
pub async fn logs_export(app: tauri::AppHandle) -> Result<Option<PathBuf>, String> {
    use tauri_plugin_dialog::DialogExt;
    let dir = logs_dir()?;
    let name = format!(
        "vod2clips-diagnostics-{}.zip",
        chrono::Local::now().format("%Y%m%d-%H%M")
    );
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_file_name(name)
        .add_filter("Zip", &["zip"])
        .save_file(move |path| {
            let _ = tx.send(path.and_then(|p| p.into_path().ok()));
        });
    let Some(dest) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let out = dest.clone();
    let (extra, channel) = diagnostics(&app);
    tokio::task::spawn_blocking(move || logs::export(&dir, &dest, &extra, &channel))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("could not write the zip: {e}"))?;
    Ok(Some(out))
}

/// Open the logs folder in the file manager.
#[tauri::command]
pub async fn logs_open_folder(app: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let dir = logs_dir()?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| format!("could not open the folder: {e}"))
}
