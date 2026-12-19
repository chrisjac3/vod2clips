//! The review before rendering (#33): read and save a VOD's clip selection.

use std::path::PathBuf;

use super::setup;
use crate::db::twitch_clip_slug;
use crate::platform;
use crate::review::{self, ReviewClip};

/// The data folder of a VOD, or of a Twitch clip (`clip:<slug>`, #237).
fn vod_dir(vod_id: &str) -> Result<PathBuf, String> {
    let data = || setup::data_dir(platform::current().as_ref()).map(|d| d.join("data"));
    if let Some(slug) = twitch_clip_slug(vod_id) {
        if !super::valid_slug(slug) {
            return Err(format!("not a Twitch clip: {slug}"));
        }
        return Ok(data()?.join("clips").join(slug));
    }
    if !review::valid_vod_id(vod_id) {
        return Err(format!("not a VOD id: {vod_id}"));
    }
    Ok(data()?.join(vod_id))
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

/// Where to play clip `number` (1-based) of a VOD from, for the times shown in the review
/// (#169). Without a local `vod.mp4`, a 480p section around the clip is downloaded first.
#[tauri::command]
pub async fn review_preview(
    app: tauri::AppHandle,
    vod_id: String,
    number: usize,
    start: f64,
    end: f64,
) -> Result<review::Preview, String> {
    use tauri::Manager;
    let dir = vod_dir(&vod_id)?;
    let plan = review::preview(&dir, number, start, end)?;
    if let Some((from, to)) = plan.fetch {
        if twitch_clip_slug(&vod_id).is_some() {
            return Err("the Twitch clip's video is no longer there".into());
        }
        fetch_section(&vod_id, &plan.file, number, from, to).await?;
    }
    app.asset_protocol_scope()
        .allow_file(&plan.file)
        .map_err(|e| e.to_string())?;
    Ok(plan)
}

/// Seconds `from` to `to` of the VOD into `file`, with `TwitchDownloaderCLI`. Earlier previews of
/// the same clip (other times) are removed.
async fn fetch_section(
    vod_id: &str,
    file: &std::path::Path,
    number: usize,
    from: u64,
    to: u64,
) -> Result<(), String> {
    let platform = platform::current();
    let tools = setup::data_dir(platform.as_ref())?.join("tools");
    let downloader = crate::tools::binary(&tools, "TwitchDownloaderCLI");
    if !downloader.is_file() {
        return Err("TwitchDownloaderCLI is missing: run the setup again".into());
    }
    let ffmpeg = crate::tools::binary(&tools, "ffmpeg");
    let ffmpeg = if ffmpeg.is_file() {
        ffmpeg.into_os_string()
    } else {
        "ffmpeg".into() // macOS: the user's own ffmpeg on PATH
    };
    let folder = file.parent().ok_or("no preview folder")?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let prefix = format!("{number:02}_");
    if let Ok(entries) = std::fs::read_dir(folder) {
        for old in entries.filter_map(Result::ok) {
            if old.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = std::fs::remove_file(old.path());
            }
        }
    }
    let part = file.with_extension("part.mp4");
    let mut cmd = tokio::process::Command::new(&downloader);
    cmd.arg("videodownload")
        .args(["--id", vod_id])
        .args(["-b", &format!("{from}s"), "-e", &format!("{to}s")])
        .args(["-q", review::PREVIEW_QUALITY])
        .arg("-o")
        .arg(&part)
        .arg("--ffmpeg-path")
        .arg(&ffmpeg)
        .arg("--temp-path")
        .arg(folder.join("tmp"))
        .args(["--collision", "Overwrite"])
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    platform.hide_console(&mut cmd);
    let out = cmd
        .output()
        .await
        .map_err(|e| format!("TwitchDownloaderCLI: {e}"))?;
    let _ = std::fs::remove_dir_all(folder.join("tmp"));
    if !out.status.success() || !part.is_file() {
        let _ = std::fs::remove_file(&part);
        let err = String::from_utf8_lossy(&out.stderr);
        let last = err
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("");
        return Err(format!("the preview could not be downloaded: {last}"));
    }
    std::fs::rename(&part, file).map_err(|e| e.to_string())
}
