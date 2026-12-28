//! Commands of the References tab (#167). A video is analysed by the core on this computer.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::setup;
use crate::jobs::Jobs;
use crate::platform;
use crate::references::{self, Profile, Reference};

/// Up to 10 minutes of speech on the CPU, and the first run downloads the speech model.
const TIMEOUT: Duration = Duration::from_mins(30);
pub(super) const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mov", "webm", "mkv", "m4v"];

fn dir() -> Result<PathBuf, String> {
    setup::data_dir(platform::current().as_ref())
}

#[tauri::command]
pub async fn references_list() -> Result<Vec<Reference>, String> {
    references::load(&dir()?)
}

/// Ask for a video; `null` when cancelled.
#[tauri::command]
pub async fn references_pick(app: tauri::AppHandle) -> Option<PathBuf> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("Video", VIDEO_EXTENSIONS)
        .pick_file(move |file| {
            let _ = tx.send(file.and_then(|f| f.into_path().ok()));
        });
    rx.await.ok().flatten()
}

/// Analyse a video and add its profile. Refused while a job runs: both would load the speech model.
#[tauri::command]
pub async fn references_add(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, Arc<Jobs>>,
    path: PathBuf,
) -> Result<Vec<Reference>, String> {
    super::ensure_no_job(&jobs.snapshot().state)?;
    if !is_local_video(&path) {
        return Err("only a video file on this computer can be added".into());
    }
    let name = path
        .file_name()
        .ok_or("not a file")?
        .to_string_lossy()
        .into_owned();
    let dir = dir()?;
    references::ensure_room(&references::load(&dir)?, &name)?;
    super::ensure_runtime(&app).await?;
    let profile = analyse(&app, &path, &references::sheet_path(&dir, &name)).await?;
    references::add(&dir, name, profile)
}

#[tauri::command]
pub async fn references_note(name: String, note: String) -> Result<Vec<Reference>, String> {
    references::set_note(&dir()?, &name, &note)
}

#[tauri::command]
pub async fn references_remove(name: String) -> Result<Vec<Reference>, String> {
    references::remove(&dir()?, &name)
}

/// An absolute path to an existing file with a video extension. ffmpeg also reads URLs and
/// protocols such as `concat:`, which must not come from the webview (#345).
pub(super) fn is_local_video(path: &Path) -> bool {
    path.is_absolute()
        && path.is_file()
        && path
            .extension()
            .is_some_and(|e| VIDEO_EXTENSIONS.iter().any(|v| e.eq_ignore_ascii_case(v)))
}

/// `vod2clips-core reference --config <file> --video <path>` in the app's runtime.
async fn analyse(app: &tauri::AppHandle, video: &Path, sheet: &Path) -> Result<Profile, String> {
    let platform = platform::current();
    let (layout, _) = super::runtime_paths(app, platform.as_ref())?;
    let config = super::jobs::reference_config(platform.as_ref())?;
    let mut cmd = tokio::process::Command::new(layout.core_exe());
    cmd.arg("reference")
        .arg("--config")
        .arg(config)
        .arg("--video")
        .arg(video)
        .arg("--sheet")
        .arg(sheet)
        .envs(layout.core_env())
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    platform.hide_console(&mut cmd);
    let out = tokio::time::timeout(TIMEOUT, cmd.output())
        .await
        .map_err(|_| "the analysis took too long".to_owned())?
        .map_err(|e| format!("could not start the core: {e}"))?;
    parse(out.status.success(), &out.stdout, &out.stderr)
}

fn parse(success: bool, stdout: &[u8], stderr: &[u8]) -> Result<Profile, String> {
    if !success {
        let err = String::from_utf8_lossy(stderr);
        let last = err.lines().rev().find(|l| !l.trim().is_empty());
        return Err(last.unwrap_or("could not analyse the video").to_owned());
    }
    serde_json::from_slice(stdout).map_err(|e| format!("unexpected output of the core: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_video_files_are_analysed() {
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("clip.MP4");
        std::fs::write(&video, b"x").unwrap();
        let text = dir.path().join("notes.txt");
        std::fs::write(&text, b"x").unwrap();
        assert!(is_local_video(&video));
        assert!(!is_local_video(&text));
        assert!(!is_local_video(&dir.path().join("missing.mp4")));
        assert!(!is_local_video(dir.path()));
        for bad in [
            "clip.mp4",
            "https://example.com/a.mp4",
            "concat:a.mp4|b.mp4",
        ] {
            assert!(!is_local_video(Path::new(bad)), "{bad}");
        }
    }

    #[test]
    fn the_profile_or_the_reason_comes_from_the_core() {
        let out = br#"{"duration_s": 24.4, "cuts_per_minute": 12.5, "words_per_minute": 180,
                       "hook": "Warte mal", "text": "Warte mal, was?"}"#;
        assert_eq!(parse(true, out, b"").unwrap().hook, "Warte mal");
        assert!(parse(true, b"", b"").is_err());
        let err = parse(false, b"", b"log line\ncould not analyse the video: x\n\n").unwrap_err();
        assert_eq!(err, "could not analyse the video: x");
    }
}
