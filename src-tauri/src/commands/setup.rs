//! Commands for the first-run wizard and the settings view: system check and settings file.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::config::{self, Config, ConfigError, ConfigStore, FieldError};
use crate::platform::{self, Platform};

const GB: u64 = 1 << 30;

/// Rough disk needs, for the warning in the system check: Python runtime, tools, Whisper model and
/// one VOD being processed (a few hours of 1080p plus audio and clips).
const NEEDED_BASE: u64 = 15 * GB;
/// The CUDA libraries for faster-whisper.
const NEEDED_CUDA: u64 = 4 * GB;

#[derive(Debug, Serialize)]
pub struct SystemCheck {
    nvidia_gpu: bool,
    data_dir: PathBuf,
    /// Free bytes on the data folder's drive; `None` if unknown.
    free_bytes: Option<u64>,
    needed_bytes: u64,
    /// Installed `WebView2` runtime version; `None` if it could not be read.
    webview2: Option<String>,
}

pub(super) fn system_check_with(
    platform: &dyn Platform,
    webview2: Option<String>,
) -> Result<SystemCheck, String> {
    let data_dir = data_dir(platform)?;
    let nvidia_gpu = platform.has_nvidia_gpu();
    Ok(SystemCheck {
        nvidia_gpu,
        free_bytes: platform.free_space(&data_dir),
        needed_bytes: NEEDED_BASE + if nvidia_gpu { NEEDED_CUDA } else { 0 },
        data_dir,
        webview2,
    })
}

/// GPU, free disk space and `WebView2` version for the wizard's first step.
#[tauri::command]
pub async fn system_check() -> Result<SystemCheck, String> {
    system_check_with(platform::current().as_ref(), tauri::webview_version().ok())
}

/// The settings with what still needs attention.
#[derive(Debug, Serialize)]
pub struct Settings {
    pub(super) config: Config,
    /// Values to fix before a run (empty when everything is valid).
    pub(super) problems: Vec<FieldError>,
    /// Whether a settings file exists yet (false on first start).
    exists: bool,
    path: PathBuf,
    /// Where clips go: `app.output_dir`, or the default when it is empty.
    pub(super) output_dir: Option<PathBuf>,
}

/// Why saving failed.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SaveError {
    /// Field-level problems for the form.
    Invalid {
        problems: Vec<FieldError>,
    },
    Other {
        message: String,
    },
}

/// The app's data folder: `app.data_dir` from the settings, else the platform's local data folder.
/// Unreadable settings fall back to the default, so the app can still start and show them.
pub fn data_dir(platform: &dyn Platform) -> Result<PathBuf, String> {
    let chosen = store(platform)
        .ok()
        .and_then(|s| s.load().ok())
        .map(|c| c.app.data_dir.trim().to_owned())
        .filter(|d| !d.is_empty());
    match chosen {
        Some(dir) => Ok(PathBuf::from(dir)),
        None => platform
            .local_data_dir()
            .ok_or_else(|| "no folder for local app data on this system".to_owned()),
    }
}

pub(super) fn store(platform: &dyn Platform) -> Result<ConfigStore, String> {
    Ok(ConfigStore::new(
        platform
            .config_dir()
            .ok_or("no folder for settings on this system")?
            .join("config.json"),
    ))
}

pub(super) fn load(store: &ConfigStore) -> Result<Settings, String> {
    let config = store.load().map_err(|e| e.to_string())?;
    let output_dir = if config.app.output_dir.trim().is_empty() {
        default_output_dir(crate::platform::current().videos_dir().as_deref())
    } else {
        Some(PathBuf::from(&config.app.output_dir))
    };
    Ok(Settings {
        output_dir,
        problems: config::validate(&config),
        exists: store.path().is_file(),
        path: store.path().to_owned(),
        config,
    })
}

fn save(store: &ConfigStore, config: &Config) -> Result<Settings, SaveError> {
    store.save(config).map_err(|e| match e {
        ConfigError::Invalid(problems) => SaveError::Invalid { problems },
        other => SaveError::Other {
            message: other.to_string(),
        },
    })?;
    load(store).map_err(|message| SaveError::Other { message })
}

/// Load `%APPDATA%\VOD2Clips\config.json` (defaults on first start; older files are migrated).
#[tauri::command]
pub async fn settings_load() -> Result<Settings, String> {
    load(&store(platform::current().as_ref())?)
}

/// Validate and save the settings. A changed daily check is set up in Windows first, so the
/// file and the system never disagree.
#[tauri::command]
pub async fn settings_save(config: Config) -> Result<Settings, SaveError> {
    save_with_daily_check(platform::current().as_ref(), &config)
}

fn save_with_daily_check(platform: &dyn Platform, config: &Config) -> Result<Settings, SaveError> {
    let store = store(platform).map_err(|message| SaveError::Other { message })?;
    let before = store.load().map(|c| c.app).unwrap_or_default();
    // Settings that will not be saved must not change the system either
    if daily_check_changed(&before, &config.app) && config::validate(config).is_empty() {
        let exe = std::env::current_exe().map_err(|e| SaveError::Other {
            message: e.to_string(),
        })?;
        crate::schedule::apply(
            platform,
            config.app.daily_check,
            &config.app.daily_check_time,
            &exe,
        )
        .map_err(|e| SaveError::Other {
            message: format!("could not set up the daily check: {e}"),
        })?;
    }
    // A view that loaded the settings before the setup was finished must not undo that
    let mut config = config.clone();
    config.app.setup_done |= before.setup_done;
    save(&store, &config)
}

/// Remember that the setup is done (#504). Without a settings file nothing was set up yet, and
/// none is made: the wizard may ask again.
#[tauri::command]
pub async fn setup_finish() -> Result<(), String> {
    finish_setup(&store(platform::current().as_ref())?)
}

fn finish_setup(store: &ConfigStore) -> Result<(), String> {
    if !store.path().is_file() {
        return Ok(());
    }
    let mut config = store.load().map_err(|e| e.to_string())?;
    if config.app.setup_done {
        return Ok(());
    }
    config.app.setup_done = true;
    store.save(&config).map_err(|e| e.to_string())
}

/// Whether the daily check needs setting up again (a time change only matters for the task).
fn daily_check_changed(before: &crate::config::App, after: &crate::config::App) -> bool {
    use crate::config::DailyCheck;
    before.daily_check != after.daily_check
        || (after.daily_check == DailyCheck::Task
            && before.daily_check_time.trim() != after.daily_check_time.trim())
}

/// The daily check as Windows has it, and whether the original pipeline's task exists.
#[tauri::command]
pub async fn schedule_status() -> crate::schedule::Status {
    tokio::task::spawn_blocking(|| crate::schedule::status(platform::current().as_ref()))
        .await
        .unwrap_or(crate::schedule::Status {
            legacy_task: false,
            task: false,
            autostart: false,
        })
}

/// The default value of every pipeline setting (for "reset to defaults").
#[tauri::command]
pub async fn settings_defaults() -> crate::config::Pipeline {
    crate::config::Pipeline::default()
}

/// Check settings without saving them; each problem names its field.
#[tauri::command]
pub async fn settings_validate(config: Config) -> Vec<FieldError> {
    config::validate(&config)
}

/// The default output folder: `VOD2Clips` in the user's videos folder, if there is one.
#[must_use]
pub fn default_output_dir(videos: Option<&Path>) -> Option<PathBuf> {
    videos.map(|v| v.join(crate::APP_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_daily_check_is_set_up_again_only_when_it_changed() {
        use crate::config::{App, DailyCheck};
        let off = App::default();
        let task = App {
            daily_check: DailyCheck::Task,
            ..App::default()
        };
        assert!(!daily_check_changed(&off, &off));
        assert!(daily_check_changed(&off, &task));
        assert!(daily_check_changed(&task, &off));
        let later = App {
            daily_check_time: "07:15".into(),
            ..task.clone()
        };
        assert!(daily_check_changed(&task, &later));
        let autostart = App {
            daily_check: DailyCheck::Autostart,
            ..App::default()
        };
        let autostart_later = App {
            daily_check_time: "07:15".into(),
            ..autostart.clone()
        };
        assert!(
            !daily_check_changed(&autostart, &autostart_later),
            "the time does not matter for autostart"
        );
        let other = App {
            locale: "de".into(),
            ..App::default()
        };
        assert!(!daily_check_changed(&off, &other));
    }

    #[test]
    fn system_check_reports_space_against_the_need() {
        let check = system_check_with(platform::current().as_ref(), Some("140.0".into())).unwrap();
        assert!(check.needed_bytes >= NEEDED_BASE);
        // Only Windows reports free space so far (#37).
        assert!(
            check.free_bytes.is_some_and(|b| b > 0) || !cfg!(windows),
            "free space of the data drive"
        );
        let json = serde_json::to_value(&check).unwrap();
        assert_eq!(json["webview2"], "140.0");
    }

    #[test]
    fn settings_start_with_defaults_and_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(tmp.path().join("VOD2Clips").join("config.json"));
        let first = load(&store).unwrap();
        assert!(!first.exists);
        let videos = crate::platform::current().videos_dir().unwrap();
        assert_eq!(first.output_dir.unwrap(), videos.join("VOD2Clips"));
        assert_eq!(first.config, Config::default());

        let mut config = first.config;
        config.pipeline.channel = "examplechannel".into();
        let saved = save(&store, &config).unwrap();
        assert!(saved.exists);
        assert_eq!(saved.config.pipeline.channel, "examplechannel");
        let clips = if cfg!(windows) {
            "D:/Clips"
        } else {
            "/mnt/clips"
        };
        config.app.output_dir = clips.into();
        assert_eq!(
            save(&store, &config).unwrap().output_dir,
            Some(PathBuf::from(clips))
        );
        assert_eq!(load(&store).unwrap().config, config);
    }

    #[test]
    fn invalid_settings_come_back_per_field_and_are_not_written() {
        let tmp = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(tmp.path().join("config.json"));
        let mut config = Config::default();
        config.pipeline.clip_min_seconds = 0;
        let err = save(&store, &config).unwrap_err();
        let json = serde_json::to_value(&err).unwrap();
        assert_eq!(json["kind"], "invalid");
        assert!(
            json["problems"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["path"].as_str().unwrap().ends_with("clip_min_seconds")),
            "{json}"
        );
        assert!(!store.path().exists());
    }

    /// The real platform with its settings and data folders moved into a temp folder.
    struct Dirs {
        config: PathBuf,
        local: PathBuf,
    }

    impl Platform for Dirs {
        fn prepare(&self, cmd: &mut tokio::process::Command) {
            platform::current().prepare(cmd);
        }
        fn contain(
            &self,
            child: &tokio::process::Child,
        ) -> std::io::Result<Box<dyn platform::ProcessGroup>> {
            platform::current().contain(child)
        }
        fn keep_awake(&self) -> platform::Guard {
            platform::current().keep_awake()
        }
        fn hide_console(&self, cmd: &mut tokio::process::Command) {
            platform::current().hide_console(cmd);
        }
        fn open_terminal(
            &self,
            program: &Path,
            args: &[&str],
        ) -> std::io::Result<tokio::process::Child> {
            platform::current().open_terminal(program, args)
        }
        fn local_data_dir(&self) -> Option<PathBuf> {
            Some(self.local.clone())
        }
        fn config_dir(&self) -> Option<PathBuf> {
            Some(self.config.clone())
        }
        fn free_space(&self, path: &Path) -> Option<u64> {
            platform::current().free_space(path)
        }
        fn has_nvidia_gpu(&self) -> bool {
            false
        }
    }

    #[test]
    fn the_data_folder_is_the_chosen_one_or_the_default() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = Dirs {
            config: tmp.path().join("roaming"),
            local: tmp.path().join("local"),
        };
        // No settings yet: the platform's local data folder.
        assert_eq!(data_dir(&dirs).unwrap(), dirs.local);

        let store = store(&dirs).unwrap();
        let mut config = Config::default();
        config.app.data_dir = "  ".into();
        save(&store, &config).unwrap();
        assert_eq!(data_dir(&dirs).unwrap(), dirs.local, "blank means default");

        let chosen = tmp.path().join("D-drive").join("VOD2Clips");
        config.app.data_dir = chosen.to_string_lossy().into_owned();
        save(&store, &config).unwrap();
        assert_eq!(data_dir(&dirs).unwrap(), chosen);
        let check = system_check_with(&dirs, None).unwrap();
        assert_eq!(check.data_dir, chosen);

        // Broken settings must not lock the app out of its data.
        std::fs::write(store.path(), "{ not json").unwrap();
        assert_eq!(data_dir(&dirs).unwrap(), dirs.local);
    }

    #[test]
    fn invalid_settings_do_not_set_up_the_daily_check() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = Dirs {
            config: tmp.path().join("roaming"),
            local: tmp.path().join("local"),
        };
        let mut config = Config::default();
        config.app.daily_check = crate::config::DailyCheck::Task;
        // This platform has no scheduled tasks: setting one up fails
        let err = save_with_daily_check(&dirs, &config).unwrap_err();
        assert!(matches!(err, SaveError::Other { .. }), "{err:?}");

        config.pipeline.clip_min_seconds = 0;
        let err = save_with_daily_check(&dirs, &config).unwrap_err();
        assert!(matches!(err, SaveError::Invalid { .. }), "{err:?}");
    }

    #[test]
    fn a_finished_setup_is_remembered_in_the_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = Dirs {
            config: tmp.path().join("config"),
            local: tmp.path().join("local"),
        };
        let store = store(&dirs).unwrap();
        finish_setup(&store).unwrap();
        assert!(!store.path().exists(), "nothing was set up yet");

        let config = Config::default();
        assert!(
            !save_with_daily_check(&dirs, &config)
                .unwrap()
                .config
                .app
                .setup_done
        );
        finish_setup(&store).unwrap();
        assert!(store.load().unwrap().app.setup_done);
        // Saved by a view that still has the older settings
        assert!(
            save_with_daily_check(&dirs, &config)
                .unwrap()
                .config
                .app
                .setup_done
        );
    }

    #[test]
    fn output_defaults_to_the_videos_folder() {
        assert_eq!(
            default_output_dir(Some(Path::new("C:/Users/x/Videos"))),
            Some(PathBuf::from("C:/Users/x/Videos/VOD2Clips"))
        );
        assert_eq!(default_output_dir(None), None);
    }
}
