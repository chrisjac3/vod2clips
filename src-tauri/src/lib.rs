//! VOD2Clips desktop backend.

pub mod assets;
mod check;
pub mod claude;
pub mod codex;
mod commands;
pub mod config;
pub mod db;
pub mod jobs;
pub mod keychain;
pub mod learned;
pub mod local_ai;
pub mod logs;
mod loopback;
mod notify;
pub mod platform;
pub mod protocol;
pub mod queue;
pub mod references;
pub mod review;
pub mod runtime;
pub mod schedule;
pub mod sidecar;
#[cfg(test)]
mod test_util;
pub mod tiktok;
pub mod tools;
mod tray;
pub mod twitch;
pub mod youtube;

use tracing_subscriber::EnvFilter;

/// Name shown in window titles and logs.
pub const APP_NAME: &str = "VOD2Clips";

/// Default log filter; overridable with `RUST_LOG`.
const DEFAULT_LOG_FILTER: &str = "info,vod2clips_lib=debug";

/// The folder of the app's and the core's log files.
#[must_use]
pub fn logs_dir() -> Option<std::path::PathBuf> {
    commands::data_dir(platform::current().as_ref())
        .ok()
        .map(|d| d.join("logs"))
}

/// Logs to stderr and, when the logs folder is usable, to a daily rolling file there. Keep the
/// returned guard until exit so the last lines reach the file.
fn init_tracing() -> Option<tracing_appender::non_blocking::WorkerGuard> {
    use tracing_subscriber::layer::SubscriberExt as _;
    use tracing_subscriber::util::SubscriberInitExt as _;

    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_LOG_FILTER));
    let file = logs_dir().and_then(|dir| logs::file_writer(&dir).ok());
    let (file_layer, guard) = match file {
        Some((writer, guard)) => (
            Some(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(writer),
            ),
            Some(guard),
        ),
        None => (None, None),
    };
    // A second init (e.g. in tests) is harmless, so the error is ignored.
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .with(file_layer)
        .try_init();
    guard
}

/// Jobs, the tray and the start checks, once the app is built.
#[expect(
    clippy::unnecessary_wraps,
    reason = "the signature Tauri's setup hook expects"
)]
fn setup(app: &mut tauri::App, start: check::Start) -> Result<(), Box<dyn std::error::Error>> {
    commands::init_jobs(app.handle());
    // Without a tray (e.g. no tray support on this desktop) the app works as before.
    if let Err(e) = tray::init(app.handle()) {
        tracing::warn!("no tray icon: {e}");
    }
    check::on_start(app.handle(), start);
    Ok(())
}

/// Starts the Tauri application.
///
/// # Panics
/// Panics if the Tauri runtime cannot be created (e.g. `WebView2` missing).
#[expect(clippy::too_many_lines, reason = "the list of commands")]
pub fn run() {
    platform::current().prepare_environment();
    let _log_guard = init_tracing();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting {APP_NAME}");
    let start = check::Start::from_args(std::env::args());
    tauri::Builder::default()
        // First, so a second start never gets further than handing over its arguments.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            check::on_second_start(app, &args);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(commands::TwitchState::new())
        .manage(commands::TikTokState::new())
        .manage(commands::YouTubeState::new())
        .manage(commands::RuntimeLock::default())
        .manage(commands::ToolsLock::default())
        .manage(commands::ModelDownload::default())
        .manage(commands::DbState::default())
        .setup(move |app| setup(app, start))
        .on_window_event(tray::on_window_event)
        .invoke_handler(tauri::generate_handler![
            commands::claude_status,
            commands::claude_login,
            commands::codex_status,
            commands::codex_login,
            commands::local_models,
            commands::twitch_login_start,
            commands::twitch_login_wait,
            commands::twitch_status,
            commands::twitch_logout,
            commands::tiktok_status,
            commands::tiktok_set_app,
            commands::tiktok_remove_app,
            commands::tiktok_login,
            commands::tiktok_logout,
            commands::tiktok_upload_draft,
            commands::tiktok_draft_status,
            commands::tiktok_draft,
            commands::tiktok_stats,
            commands::youtube_status,
            commands::youtube_set_app,
            commands::youtube_remove_app,
            commands::youtube_login,
            commands::youtube_logout,
            commands::youtube_upload,
            commands::youtube_uploaded,
            commands::youtube_open,
            commands::runtime_status,
            commands::runtime_install,
            commands::whisper_model_fetch,
            commands::tools_status,
            commands::tools_install,
            commands::tools_updates,
            commands::usage_summary,
            commands::usage_import_csv,
            commands::system_check,
            commands::settings_load,
            commands::settings_save,
            commands::settings_defaults,
            commands::settings_validate,
            commands::setup_finish,
            commands::schedule_status,
            commands::pick_folder,
            commands::twitch_open_activation,
            commands::open_support_page,
            commands::update_check,
            commands::update_install,
            commands::assets_list,
            commands::assets_add,
            commands::assets_pick,
            commands::assets_use_overlay,
            commands::assets_remove,
            commands::assets_remove_folder,
            commands::fonts_installed,
            commands::references_list,
            commands::references_pick,
            commands::references_add,
            commands::references_note,
            commands::references_remove,
            commands::assets_open_folder,
            commands::clips_list,
            commands::clip_ai_plan,
            commands::clip_thumbnail,
            commands::clip_reveal,
            commands::clips_delete,
            commands::clips_set_posted,
            commands::clip_set_caption,
            commands::learned_count,
            commands::learned_forget,
            commands::clip_editors,
            commands::clip_open_in,
            commands::jobs_state,
            commands::jobs_enqueue,
            commands::jobs_render_clips,
            commands::jobs_ai_cut,
            commands::jobs_ai_change,
            commands::jobs_enqueue_twitch_clips,
            commands::own_videos_pick,
            commands::own_videos_check,
            commands::jobs_add_own_videos,
            commands::twitch_clips_list,
            commands::review_twitch_moments,
            commands::review_load,
            commands::review_save,
            commands::review_combine,
            commands::review_split,
            commands::review_preview,
            commands::review_proxy,
            commands::review_still,
            commands::review_chat_activity,
            commands::previews_usage,
            commands::previews_delete,
            commands::jobs_stop,
            commands::jobs_resume,
            commands::vods_list,
            commands::vods_refresh,
            commands::logs_search,
            commands::logs_export,
            commands::logs_open_folder,
            tray::tray_update,
            notify::notify,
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
