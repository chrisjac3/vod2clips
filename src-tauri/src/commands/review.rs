//! The review before rendering (#33): read and save a VOD's clip selection.

use std::path::PathBuf;

use super::setup;
use crate::platform;
use crate::review::{self, ReviewClip};

fn vod_dir(vod_id: &str) -> Result<PathBuf, String> {
    if !review::valid_vod_id(vod_id) {
        return Err(format!("not a VOD id: {vod_id}"));
    }
    Ok(setup::data_dir(platform::current().as_ref())?
        .join("data")
        .join(vod_id))
}

/// The selected clips of a VOD with their subtitle words.
#[tauri::command]
pub async fn review_load(vod_id: String) -> Result<Vec<ReviewClip>, String> {
    let dir = vod_dir(&vod_id)?;
    tokio::task::spawn_blocking(move || review::load(&dir))
        .await
        .map_err(|e| e.to_string())?
}

/// Save the edited clips into the VOD's `selection.json`.
#[tauri::command]
pub async fn review_save(vod_id: String, clips: Vec<ReviewClip>) -> Result<(), String> {
    let dir = vod_dir(&vod_id)?;
    tokio::task::spawn_blocking(move || review::save(&dir, &clips))
        .await
        .map_err(|e| e.to_string())?
}
