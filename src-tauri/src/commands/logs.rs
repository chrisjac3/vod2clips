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

/// Ask where to save, then write all logs redacted into a zip there; `None` when cancelled.
#[tauri::command]
pub async fn logs_export(app: tauri::AppHandle) -> Result<Option<PathBuf>, String> {
    use tauri_plugin_dialog::DialogExt;
    let dir = logs_dir()?;
    let name = format!(
        "vod2clips-logs-{}.zip",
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
    tokio::task::spawn_blocking(move || logs::export(&dir, &dest))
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
