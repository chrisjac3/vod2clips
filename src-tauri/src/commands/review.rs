//! The review before rendering (#33): read and save a VOD's clip selection.

use std::path::{Path, PathBuf};

use super::setup;
use crate::db::twitch_clip_slug;
use crate::review::{self, ReviewClip};
use crate::{learned, platform};

/// The data folder of a VOD, or of a Twitch clip (`clip:<slug>`, #237).
pub(super) fn vod_dir(vod_id: &str) -> Result<PathBuf, String> {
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
    let root = setup::data_dir(platform::current().as_ref())?;
    tokio::task::spawn_blocking(move || {
        review::save(&dir, &clips)?;
        learn(&root, &dir, &vod_id);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Keep the review decisions the selection learns from (#324).
fn learn(root: &Path, dir: &Path, vod_id: &str) {
    // Only highlights of a VOD teach the selection; Twitch clips were picked by hand.
    if twitch_clip_slug(vod_id).is_none() {
        let now = chrono::Utc::now().timestamp_millis();
        // As they were stored: with the suggested times (#475)
        let kept = review::load(dir).and_then(|clips| {
            learned::record(root, vod_id, &clips, now).map_err(|e| e.to_string())
        });
        if let Err(e) = kept {
            tracing::warn!("could not keep the review decisions: {e}");
        }
    }
}

/// Combine clips (numbers from 1) of a VOD into a new one (#555); returns its number.
#[tauri::command]
pub async fn review_combine(vod_id: String, numbers: Vec<usize>) -> Result<usize, String> {
    let dir = vod_dir(&vod_id)?;
    let root = setup::data_dir(platform::current().as_ref())?;
    tokio::task::spawn_blocking(move || {
        let number = review::combine::combine(&dir, &numbers)?;
        learn(&root, &dir, &vod_id);
        Ok(number)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Take a combined clip apart again (#555).
#[tauri::command]
pub async fn review_split(vod_id: String, number: usize) -> Result<(), String> {
    let dir = vod_dir(&vod_id)?;
    let root = setup::data_dir(platform::current().as_ref())?;
    tokio::task::spawn_blocking(move || {
        review::combine::split(&dir, number)?;
        learn(&root, &dir, &vod_id);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// How many review decisions the selection learns from (#324).
#[tauri::command]
pub async fn learned_count() -> Result<usize, String> {
    let root = setup::data_dir(platform::current().as_ref())?;
    Ok(learned::load(&root).len())
}

/// Forget all review decisions (#324).
#[tauri::command]
pub async fn learned_forget() -> Result<(), String> {
    let root = setup::data_dir(platform::current().as_ref())?;
    learned::forget(&root).map_err(|e| format!("could not forget the decisions: {e}"))
}

/// Chat messages per second of a VOD from `from` to `to` (#304): counts only.
#[tauri::command]
pub async fn review_chat_activity(vod_id: String, from: f64, to: f64) -> Result<Vec<u32>, String> {
    let file = vod_dir(&vod_id)?.join("chat.json");
    tokio::task::spawn_blocking(move || review::chat::activity(&file, from, to))
        .await
        .map_err(|e| e.to_string())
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

/// One proxy is made at a time: two requests for the same clip would write the same file.
static PROXY_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Bytes the editor's previews take (#299).
#[tauri::command]
pub async fn previews_usage() -> Result<u64, String> {
    let data = setup::data_dir(platform::current().as_ref())?.join("data");
    tokio::task::spawn_blocking(move || review::proxy::usage(&data))
        .await
        .map_err(|e| e.to_string())
}

/// Delete every editor preview (#299); returns the bytes freed. Waits for a preview being made.
#[tauri::command]
pub async fn previews_delete() -> Result<u64, String> {
    let data = setup::data_dir(platform::current().as_ref())?.join("data");
    let _one = PROXY_LOCK.lock().await;
    tokio::task::spawn_blocking(move || review::proxy::delete_all(&data))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("could not delete the previews: {e}"))
}

/// The editor's proxy of clip `number` (1-based) of a VOD for `start` to `end` seconds (#298):
/// re-encoded for quick seeking from the local video, or from a 480p section fetched first. An
/// existing proxy that covers the range is used as it is.
#[tauri::command]
pub async fn review_proxy(
    app: tauri::AppHandle,
    vod_id: String,
    number: usize,
    start: f64,
    end: f64,
) -> Result<review::Preview, String> {
    use tauri::Manager;
    let dir = vod_dir(&vod_id)?;
    let (from, to) = review::proxy::range(start, end);
    #[expect(clippy::cast_precision_loss, reason = "seconds of a VOD")]
    let (from_s, to_s) = (from as f64, to as f64);
    // Checks the times as the review does, and says where the source is.
    let plan = review::preview(&dir, number, from_s, to_s)?;
    let folder = dir.join("proxy");
    let _one = PROXY_LOCK.lock().await;
    let (file, offset) = if let Some(found) = review::proxy::find(&folder, number, start, end) {
        found
    } else {
        if let Some((a, b)) = plan.fetch {
            if twitch_clip_slug(&vod_id).is_some() {
                return Err("the Twitch clip's video is no longer there".into());
            }
            fetch_section(&vod_id, &plan.file, number, a, b).await?;
        }
        let out = review::proxy::file(&folder, number, from, to);
        make_proxy(&plan.file, plan.start, to_s - from_s, &out).await?;
        review::proxy::remove_others(&folder, number, &out);
        if plan.fetch.is_some() {
            let _ = std::fs::remove_file(&plan.file); // the proxy replaces the section
        }
        (out, from)
    };
    app.asset_protocol_scope()
        .allow_file(&file)
        .map_err(|e| e.to_string())?;
    #[expect(clippy::cast_precision_loss, reason = "seconds of a VOD")]
    let offset = offset as f64;
    Ok(review::Preview {
        file,
        start: start - offset,
        end: end - offset,
        fetch: None,
    })
}

/// One frame; the time is mostly the start of the core.
const STILL_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(1);

/// The frame at VOD second `at` as the render makes it (#316), as a data URL. `request` is what
/// the monitor shows (see `still.py` in the core); the picture comes from the clip's proxy.
#[tauri::command]
pub async fn review_still(
    app: tauri::AppHandle,
    vod_id: String,
    number: usize,
    at: f64,
    mut request: serde_json::Value,
) -> Result<String, String> {
    use base64::Engine as _;
    let folder = vod_dir(&vod_id)?.join("proxy");
    super::ensure_runtime(&app).await?;
    let _one = PROXY_LOCK.lock().await;
    let (video, offset) =
        review::proxy::find(&folder, number, at, at).ok_or("load the preview first")?;
    #[expect(clippy::cast_precision_loss, reason = "seconds of a VOD")]
    let seconds = at - offset as f64;
    request
        .as_object_mut()
        .ok_or("not a request")?
        .insert("at".into(), seconds.into());
    let out = folder.join("still.png");
    let made = render_still(&app, &video, &request, &out).await;
    let bytes = made.and_then(|()| std::fs::read(&out).map_err(|e| e.to_string()));
    let _ = std::fs::remove_file(&out);
    let data = base64::engine::general_purpose::STANDARD.encode(bytes?);
    Ok(format!("data:image/png;base64,{data}"))
}

/// `vod2clips-core still` in the app's runtime, with the request on stdin.
async fn render_still(
    app: &tauri::AppHandle,
    video: &std::path::Path,
    request: &serde_json::Value,
    out: &std::path::Path,
) -> Result<(), String> {
    use tokio::io::AsyncWriteExt as _;
    let platform = platform::current();
    let (layout, _) = super::runtime_paths(app, platform.as_ref())?;
    let config = super::jobs::reference_config(platform.as_ref())?;
    let mut cmd = tokio::process::Command::new(layout.core_exe());
    cmd.arg("still")
        .arg("--config")
        .arg(config)
        .arg("--video")
        .arg(video)
        .arg("--out")
        .arg(out)
        .envs(layout.core_env())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    platform.hide_console(&mut cmd);
    let run = async {
        let mut child = cmd.spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            // A core that ends early says why on stderr
            let _ = stdin.write_all(request.to_string().as_bytes()).await;
        }
        child.wait_with_output().await
    };
    let done = tokio::time::timeout(STILL_TIMEOUT, run)
        .await
        .map_err(|_| "the frame took too long".to_owned())?
        .map_err(|e| format!("could not start the core: {e}"))?;
    if done.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&done.stderr);
    let last = err.lines().rev().find(|l| !l.trim().is_empty());
    Err(last.unwrap_or("could not render the frame").to_owned())
}

/// `length` seconds of `source` from `seek` seconds into the proxy `out`, with ffmpeg.
async fn make_proxy(
    source: &std::path::Path,
    seek: f64,
    length: f64,
    out: &std::path::Path,
) -> Result<(), String> {
    let platform = platform::current();
    let folder = out.parent().ok_or("no proxy folder")?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let part = out.with_extension("part.mp4");
    let mut cmd = tokio::process::Command::new(ffmpeg_binary(platform.as_ref())?);
    cmd.args(review::proxy::ffmpeg_args(source, seek, length, &part))
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    platform.hide_console(&mut cmd);
    let done = cmd
        .output()
        .await
        .map_err(|e| format!("could not run ffmpeg: {e}"))?;
    if !done.status.success() || !part.is_file() {
        let _ = std::fs::remove_file(&part);
        let err = String::from_utf8_lossy(&done.stderr);
        let last = err
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("");
        return Err(format!("the preview could not be prepared: {last}"));
    }
    std::fs::rename(&part, out).map_err(|e| e.to_string())
}

/// The ffmpeg the setup installed, else the system's on PATH, as a full path: `TwitchDownloaderCLI`
/// looks for a bare `ffmpeg` only in its working folder (#319).
fn ffmpeg_binary(platform: &dyn platform::Platform) -> Result<std::ffi::OsString, String> {
    let tools = setup::data_dir(platform)?.join("tools");
    let ffmpeg = crate::tools::binary(&tools, "ffmpeg");
    if ffmpeg.is_file() {
        return Ok(ffmpeg.into_os_string());
    }
    let name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    Ok(crate::claude::find_on_system(&[name])
        .map_or_else(|| "ffmpeg".into(), std::path::PathBuf::into_os_string))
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
    let ffmpeg = ffmpeg_binary(platform.as_ref())?;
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
    let temp = review::section_temp(file);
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
        .arg(&temp)
        .args(["--collision", "Overwrite"])
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    platform.hide_console(&mut cmd);
    let out = cmd
        .output()
        .await
        .map_err(|e| format!("TwitchDownloaderCLI: {e}"))?;
    let _ = std::fs::remove_dir_all(&temp);
    if !out.status.success() || !part.is_file() {
        let _ = std::fs::remove_file(&part);
        let err = String::from_utf8_lossy(&out.stderr);
        let why = review::downloader_error(&err);
        return Err(format!("the preview could not be downloaded: {why}"));
    }
    std::fs::rename(&part, file).map_err(|e| e.to_string())
}
