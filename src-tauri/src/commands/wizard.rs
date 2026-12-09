//! Wizard commands that need the window or the browser: folder picker, Twitch activation page,
//! and the import of an existing installation.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{DbState, Settings};
use crate::config::{ConfigError, ConfigStore};
use crate::db::Db;
use crate::importer::{self, ImportReport};
use crate::platform::{self, Platform};

/// Only Twitch pages may be opened this way.
const TWITCH_ORIGINS: [&str; 2] = ["https://www.twitch.tv/", "https://id.twitch.tv/"];

fn is_twitch_page(url: &str) -> bool {
    TWITCH_ORIGINS.iter().any(|o| url.starts_with(o)) && !url.contains(['\\', '@', ' '])
}

/// A native folder picker; `None` when cancelled.
#[tauri::command]
pub async fn pick_folder(app: tauri::AppHandle) -> Option<PathBuf> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_folder(move |folder| {
        let _ = tx.send(folder.and_then(|f| f.into_path().ok()));
    });
    rx.await.ok().flatten()
}

/// Open Twitch's activation page (the `verification_uri` of the device login) in the browser.
#[tauri::command]
pub async fn twitch_open_activation(app: tauri::AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !is_twitch_page(&url) {
        return Err(format!("not a Twitch page: {url}"));
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| format!("could not open the browser: {e}"))
}

#[derive(Debug, Serialize)]
pub struct ImportOutcome {
    settings: Settings,
    report: ImportReport,
    /// Whether the imported pipeline settings were saved (not when they need fixing first).
    saved: bool,
}

/// Import an installation of the original pipeline (copy only) and take over its pipeline
/// settings; the app settings (language, output folder) stay as they are.
#[tauri::command]
pub async fn import_installation(
    state: tauri::State<'_, DbState>,
    path: PathBuf,
) -> Result<ImportOutcome, String> {
    let platform = platform::current();
    let data_dir = platform
        .local_data_dir()
        .ok_or("no folder for local app data on this system")?;
    let store = super::setup::store(platform.as_ref())?;
    // Copying can take a while; keep the async workers free.
    tokio::task::block_in_place(|| {
        state.with_app(|db| import_into(&path, &data_dir, &store, db, platform.as_ref()))
    })
}

fn import_into(
    src: &Path,
    data_dir: &Path,
    store: &ConfigStore,
    db: &Db,
    platform: &dyn Platform,
) -> Result<ImportOutcome, String> {
    let targets = importer::Targets {
        assets: data_dir.join("assets"),
        prompts: data_dir.join("prompts"),
    };
    let now = chrono::Utc::now().timestamp_millis();
    let (imported, report) =
        importer::import(src, &targets, db, now, platform).map_err(|e| e.to_string())?;
    let mut config = store.load().map_err(|e| e.to_string())?;
    config.pipeline = imported.pipeline;
    let saved = match store.save(&config) {
        Ok(()) => true,
        // The report lists the problems; the user fixes them in the settings.
        Err(ConfigError::Invalid(_)) => false,
        Err(e) => return Err(e.to_string()),
    };
    Ok(ImportOutcome {
        settings: super::setup::load(store)?,
        report,
        saved,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_takes_over_the_pipeline_settings_and_keeps_the_app_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("TikTok");
        std::fs::create_dir_all(src.join("assets/musik")).unwrap();
        std::fs::write(
            src.join("config.json"),
            r#"{"channel": "examplechannel", "clips_per_vod": 4}"#,
        )
        .unwrap();
        std::fs::write(src.join("assets/musik/a.mp3"), b"m").unwrap();
        let store = ConfigStore::new(tmp.path().join("cfg/config.json"));
        let mut current = store.load().unwrap();
        current.app.output_dir = "D:/Clips".into();
        current.pipeline.channel = "other".into();
        store.save(&current).unwrap();
        let db = Db::open_in_memory().unwrap();

        let data = tmp.path().join("data");
        let out = import_into(&src, &data, &store, &db, platform::current().as_ref()).unwrap();
        assert!(out.saved);
        assert_eq!(out.report.copied, ["assets/musik/a.mp3"]);
        assert!(data.join("assets/music/a.mp3").is_file());
        let saved = store.load().unwrap();
        assert_eq!(saved.pipeline.channel, "examplechannel");
        assert_eq!(saved.pipeline.clips_per_vod, 4);
        assert_eq!(saved.app.output_dir, "D:/Clips", "app settings are kept");
    }

    #[test]
    fn invalid_imported_settings_fail_without_saving() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("TikTok");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("config.json"),
            r#"{"channel": "examplechannel", "clip_min_seconds": 0}"#,
        )
        .unwrap();
        let store = ConfigStore::new(tmp.path().join("cfg/config.json"));
        let db = Db::open_in_memory().unwrap();
        let err = import_into(
            &src,
            &tmp.path().join("data"),
            &store,
            &db,
            platform::current().as_ref(),
        )
        .unwrap_err();
        assert!(err.contains("clip_min_seconds"), "{err}");
        assert!(!store.path().exists());
    }

    #[test]
    fn only_twitch_pages_are_opened() {
        assert!(is_twitch_page("https://www.twitch.tv/activate"));
        assert!(is_twitch_page(
            "https://www.twitch.tv/activate?device-code=ABCDEFGH"
        ));
        assert!(is_twitch_page("https://id.twitch.tv/oauth2/device"));
        for bad in [
            "http://www.twitch.tv/activate",
            "https://www.twitch.tv.example.com/",
            "https://example.com/?https://www.twitch.tv/",
            "https://www.twitch.tv@example.com/",
            "file:///C:/Windows",
            "",
        ] {
            assert!(!is_twitch_page(bad), "{bad}");
        }
    }
}
