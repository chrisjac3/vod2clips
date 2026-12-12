//! Assets view: list, add (copy), remove. The files are previewed through the asset protocol,
//! which is allowed for the assets folder only.

use std::path::PathBuf;

use serde::Serialize;

use super::setup;
use crate::assets::{self, AddReport, AssetFile, Kind};
use crate::platform;

#[derive(Debug, Serialize)]
pub struct AssetsView {
    dir: PathBuf,
    /// The overlay the clips get, relative to the assets folder with `/`; empty when they get none.
    active_overlay: String,
    files: Vec<AssetFile>,
}

fn assets_dir() -> Result<PathBuf, String> {
    Ok(setup::data_dir(platform::current().as_ref())?.join("assets"))
}

/// All assets of every kind.
#[tauri::command]
pub async fn assets_list(app: tauri::AppHandle) -> Result<AssetsView, String> {
    use tauri::Manager;
    let dir = assets_dir()?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    if let Err(e) = app.asset_protocol_scope().allow_directory(&dir, true) {
        tracing::warn!("could not allow the assets folder for previews: {e}");
    }
    let platform = platform::current();
    let active_overlay = setup::load(&setup::store(platform.as_ref())?)
        .ok()
        .map(|s| s.config.pipeline.overlay)
        .filter(|o| o.enabled)
        .and_then(|o| assets::active_overlay(&dir, &o.file))
        .unwrap_or_default();
    let files = tokio::task::spawn_blocking({
        let dir = dir.clone();
        move || {
            Kind::ALL
                .iter()
                .flat_map(|&k| assets::list(&dir, k))
                .collect()
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(AssetsView {
        dir,
        active_overlay,
        files,
    })
}

/// Copy files or folders (dropped or picked) into the kind's folder.
#[tauri::command]
pub async fn assets_add(kind: Kind, paths: Vec<PathBuf>) -> Result<AddReport, String> {
    let dir = assets_dir()?;
    tokio::task::spawn_blocking(move || assets::add(&dir, kind, &paths))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("could not add the files: {e}"))
}

/// Ask for files of a kind; empty when cancelled.
#[tauri::command]
pub async fn assets_pick(app: tauri::AppHandle, kind: Kind) -> Vec<PathBuf> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter(kind.dir(), kind.extensions())
        .pick_files(move |files| {
            let paths = files
                .unwrap_or_default()
                .into_iter()
                .filter_map(|f| f.into_path().ok())
                .collect();
            let _ = tx.send(paths);
        });
    rx.await.unwrap_or_default()
}

/// Use this overlay (a name from the list) in the clips, and turn the overlay on.
#[tauri::command]
pub async fn assets_use_overlay(name: String) -> Result<(), String> {
    let usable = assets::list(&assets_dir()?, Kind::Overlay)
        .iter()
        .any(|f| f.name == name && f.problem.is_none());
    if !usable {
        return Err(format!("{name} cannot be used as the overlay"));
    }
    let store = setup::store(platform::current().as_ref())?;
    let mut config = store.load().map_err(|e| e.to_string())?;
    config.pipeline.overlay.enabled = true;
    config.pipeline.overlay.file = assets::overlay_setting(&name);
    store.save(&config).map_err(|e| e.to_string())
}

/// Delete an asset from the app's assets folder (the copy; the original is not touched).
#[tauri::command]
pub async fn assets_remove(kind: Kind, name: String) -> Result<(), String> {
    assets::remove(&assets_dir()?, kind, &name)
}

/// Delete a folder of assets with its files (#161).
#[tauri::command]
pub async fn assets_remove_folder(kind: Kind, folder: String) -> Result<(), String> {
    assets::remove_folder(&assets_dir()?, kind, &folder)
}

/// The fonts installed on this computer, one per family (#162). Their folders may be read by the
/// webview, for the previews in the settings.
#[tauri::command]
pub async fn fonts_installed(app: tauri::AppHandle) -> Result<Vec<assets::InstalledFont>, String> {
    use tauri::Manager;
    let platform = platform::current();
    let (dirs, depth) = (platform.font_dirs(), platform.font_depth());
    for dir in dirs.iter().filter(|d| d.is_dir()) {
        if let Err(e) = app.asset_protocol_scope().allow_directory(dir, true) {
            tracing::warn!("could not allow {} for font previews: {e}", dir.display());
        }
    }
    tokio::task::spawn_blocking(move || assets::installed_fonts(&dirs, depth))
        .await
        .map_err(|e| e.to_string())
}

/// Open the kind's folder in Explorer.
#[tauri::command]
pub async fn assets_open_folder(app: tauri::AppHandle, kind: Kind) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let dir = assets_dir()?.join(kind.dir());
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| format!("could not open the folder: {e}"))
}
