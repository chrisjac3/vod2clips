//! VOD2Clips desktop backend.

pub mod claude;
pub mod config;
pub mod db;
pub mod platform;
pub mod protocol;
pub mod sidecar;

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

/// Claude Code location, version and login state for the settings card and the setup wizard.
#[tauri::command]
async fn claude_status() -> claude::ClaudeStatus {
    claude::status(claude::find_installed(), platform::current().as_ref()).await
}

/// Open a terminal with `claude auth login`; resolves with the new status once it is closed.
#[tauri::command]
async fn claude_login() -> Result<claude::ClaudeStatus, String> {
    let platform = platform::current();
    let bin = claude::find_installed().ok_or("Claude Code is not installed")?;
    let mut terminal = claude::open_login(&bin, platform.as_ref())
        .map_err(|e| format!("could not open a terminal: {e}"))?;
    let _ = terminal.wait().await;
    Ok(claude::status(Some(bin), platform.as_ref()).await)
}

/// Starts the Tauri application.
///
/// # Panics
/// Panics if the Tauri runtime cannot be created (e.g. `WebView2` missing).
pub fn run() {
    init_tracing();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting {APP_NAME}");
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![claude_status, claude_login])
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
