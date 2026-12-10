//! VOD2Clips desktop backend.

pub mod claude;
mod commands;
pub mod config;
pub mod db;
pub mod importer;
pub mod jobs;
pub mod platform;
pub mod protocol;
pub mod queue;
pub mod runtime;
pub mod sidecar;
#[cfg(test)]
mod test_util;
pub mod tools;
pub mod twitch;

use tracing_subscriber::EnvFilter;

/// Name shown in window titles and logs.
pub const APP_NAME: &str = "VOD2Clips";

/// Default log filter; overridable with `RUST_LOG`.
const DEFAULT_LOG_FILTER: &str = "info,vod2clips_lib=debug";

fn init_tracing() {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_LOG_FILTER));
    // A second init (e.g. in tests) is harmless, so the error is ignored.
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

/// Starts the Tauri application.
///
/// # Panics
/// Panics if the Tauri runtime cannot be created (e.g. `WebView2` missing).
pub fn run() {
    init_tracing();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting {APP_NAME}");
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(commands::TwitchState::new())
        .manage(commands::RuntimeLock::default())
        .manage(commands::ToolsLock::default())
        .manage(commands::DbState::default())
        .setup(|app| {
            commands::init_jobs(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::claude_status,
            commands::claude_login,
            commands::twitch_login_start,
            commands::twitch_login_wait,
            commands::twitch_status,
            commands::twitch_logout,
            commands::runtime_status,
            commands::runtime_install,
            commands::tools_status,
            commands::tools_install,
            commands::tools_updates,
            commands::usage_summary,
            commands::usage_import_csv,
            commands::system_check,
            commands::settings_load,
            commands::settings_save,
            commands::pick_folder,
            commands::twitch_open_activation,
            commands::import_installation,
            commands::jobs_state,
            commands::jobs_enqueue,
            commands::jobs_stop,
            commands::jobs_resume,
            commands::vods_list,
            commands::vods_refresh,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the Tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_log_filter_parses() {
        assert!(EnvFilter::try_new(DEFAULT_LOG_FILTER).is_ok());
    }

    #[test]
    fn tracing_init_is_idempotent() {
        init_tracing();
        init_tracing();
    }
}
