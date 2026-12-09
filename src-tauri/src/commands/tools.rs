//! Commands for the external tools and models (ADR 0008).

use serde::Serialize;
use tokio::sync::Mutex;

use crate::{platform, tools};

/// Only one tool installation at a time.
#[derive(Default)]
pub struct ToolsLock(Mutex<()>);

#[derive(Debug, Serialize)]
pub struct ToolInfo {
    id: &'static str,
    version: &'static str,
    /// Download size in bytes.
    size: u64,
    installed: bool,
}

#[derive(Debug, Serialize)]
pub struct ToolsStatus {
    dir: std::path::PathBuf,
    tools: Vec<ToolInfo>,
    /// The ffmpeg on `PATH`: its version, or why it cannot be used.
    system_ffmpeg: Result<String, tools::FfmpegProblem>,
}

/// One progress update, emitted as `tools://progress`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToolProgress {
    id: &'static str,
    pct: u8,
}

#[derive(Debug, Serialize)]
pub struct ToolUpdate {
    id: &'static str,
    current: &'static str,
    latest: String,
}

fn tools_dir(platform: &dyn platform::Platform) -> Result<std::path::PathBuf, String> {
    Ok(platform
        .local_data_dir()
        .ok_or("no folder for local app data on this system")?
        .join("tools"))
}

fn status(
    t: &tools::Tools,
    assets: &[tools::Asset],
    system_ffmpeg: Result<String, tools::FfmpegProblem>,
) -> ToolsStatus {
    let missing: Vec<&str> = t.missing(assets).iter().map(|a| a.id).collect();
    ToolsStatus {
        dir: t.dir.clone(),
        tools: assets
            .iter()
            .map(|a| ToolInfo {
                id: a.id,
                version: a.version,
                size: a.size,
                installed: !missing.contains(&a.id),
            })
            .collect(),
        system_ffmpeg,
    }
}

/// Which tools are in place, and whether the system ffmpeg could be used instead.
#[tauri::command]
pub async fn tools_status() -> Result<ToolsStatus, String> {
    let platform = platform::current();
    let t = tools::Tools::new(tools_dir(platform.as_ref())?);
    let ffmpeg = tools::probe_ffmpeg(std::path::Path::new("ffmpeg"), platform.as_ref()).await;
    Ok(status(&t, &tools::pinned(), ffmpeg))
}

/// Download what is missing (without ffmpeg when `use_system_ffmpeg`). Emits `tools://progress`.
#[tauri::command]
pub async fn tools_install(
    app: tauri::AppHandle,
    lock: tauri::State<'_, ToolsLock>,
    use_system_ffmpeg: bool,
) -> Result<ToolsStatus, String> {
    use tauri::Emitter;
    let _guard = lock
        .0
        .try_lock()
        .map_err(|_| "the tools are already being installed")?;
    let platform = platform::current();
    let t = tools::Tools::new(tools_dir(platform.as_ref())?);
    let assets: Vec<_> = tools::pinned()
        .into_iter()
        .filter(|a| !(use_system_ffmpeg && a.id == "ffmpeg"))
        .collect();
    for asset in t.missing(&assets) {
        let last = std::sync::Mutex::new(None);
        t.install(asset, &|done, total| {
            if let Some(update) = throttle(&last, asset.id, done, total) {
                let _ = app.emit("tools://progress", update);
            }
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    let ffmpeg = tools::probe_ffmpeg(std::path::Path::new("ffmpeg"), platform.as_ref()).await;
    Ok(status(&t, &assets, ffmpeg))
}

/// Newer releases of the tools that come from GitHub.
#[tauri::command]
pub async fn tools_updates() -> Result<Vec<ToolUpdate>, String> {
    let t = tools::Tools::new(tools_dir(platform::current().as_ref())?);
    let mut updates = Vec::new();
    for asset in tools::pinned() {
        let Some(repo) = asset.repo else { continue };
        if let Some(latest) =
            tools::newer_release(t.http(), "https://api.github.com", repo, asset.version).await?
        {
            updates.push(ToolUpdate {
                id: asset.id,
                current: asset.version,
                latest,
            });
        }
    }
    Ok(updates)
}

/// An update when the whole percentage changed.
fn throttle(
    last: &std::sync::Mutex<Option<u8>>,
    id: &'static str,
    done: u64,
    total: u64,
) -> Option<ToolProgress> {
    let pct = u8::try_from(done.saturating_mul(100) / total.max(1))
        .unwrap_or(100)
        .min(100);
    let mut last = last.lock().ok()?;
    (*last != Some(pct)).then(|| {
        *last = Some(pct);
        ToolProgress { id, pct }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_is_sent_per_whole_percent() {
        let last = std::sync::Mutex::new(None);
        let sent: Vec<u8> = [0, 5, 9, 10, 55, 99, 100, 100]
            .into_iter()
            .filter_map(|done| throttle(&last, "x", done, 100))
            .map(|p| p.pct)
            .collect();
        assert_eq!(sent, [0, 5, 9, 10, 55, 99, 100]);
        assert_eq!(
            throttle(&std::sync::Mutex::new(None), "x", 10, 0).map(|p| p.pct),
            Some(100)
        );
    }

    #[test]
    fn status_lists_every_asset_with_its_state() {
        let tmp = tempfile::tempdir().unwrap();
        let t = tools::Tools::new(tmp.path().to_owned());
        let s = status(&t, &tools::pinned(), Err(tools::FfmpegProblem::NotFound));
        assert_eq!(s.tools.len(), tools::pinned().len());
        assert!(s.tools.iter().all(|i| !i.installed));
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(
            json["system_ffmpeg"],
            serde_json::json!({"Err": {"reason": "not_found"}})
        );
    }
}
