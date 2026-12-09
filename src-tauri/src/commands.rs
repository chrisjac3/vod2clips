//! Tauri commands called by the frontend. Errors are user-facing text; none of them carries a token.

use std::sync::Arc;

use serde::Serialize;
use tokio::sync::Mutex;

use crate::{claude, platform, twitch};

/// Claude Code location, version and login state for the settings card and the setup wizard.
#[tauri::command]
pub async fn claude_status() -> claude::ClaudeStatus {
    claude::status(claude::find_installed(), platform::current().as_ref()).await
}

/// Open a terminal with `claude auth login`; resolves with the new status once it is closed.
#[tauri::command]
pub async fn claude_login() -> Result<claude::ClaudeStatus, String> {
    let platform = platform::current();
    let bin = claude::find_installed().ok_or("Claude Code is not installed")?;
    let mut terminal = claude::open_login(&bin, platform.as_ref())
        .map_err(|e| format!("could not open a terminal: {e}"))?;
    let _ = terminal.wait().await;
    Ok(claude::status(Some(bin), platform.as_ref()).await)
}

/// Twitch login state shared by the commands.
pub struct TwitchState {
    auth: twitch::TwitchAuth,
    pending: Mutex<Option<twitch::DeviceLogin>>,
}

impl TwitchState {
    #[must_use]
    pub fn new() -> Self {
        let store: Arc<dyn twitch::TokenStore> = Arc::new(twitch::KeyringStore::new());
        Self {
            auth: twitch::TwitchAuth::new(twitch::ID_BASE, twitch::client_id(), store),
            pending: Mutex::new(None),
        }
    }
}

impl Default for TwitchState {
    fn default() -> Self {
        Self::new()
    }
}

/// What the login dialog shows: the code to enter and where.
#[derive(Serialize)]
pub struct TwitchLoginPrompt {
    user_code: String,
    verification_uri: String,
    expires_in_s: u64,
}

/// Start a Twitch login; then call `twitch_login_wait`.
#[tauri::command]
pub async fn twitch_login_start(
    state: tauri::State<'_, TwitchState>,
) -> Result<TwitchLoginPrompt, String> {
    let login = state.auth.start_login().await.map_err(|e| e.to_string())?;
    let prompt = TwitchLoginPrompt {
        user_code: login.user_code.clone(),
        verification_uri: login.verification_uri.clone(),
        expires_in_s: login
            .expires_at
            .saturating_duration_since(std::time::Instant::now())
            .as_secs(),
    };
    *state.pending.lock().await = Some(login);
    Ok(prompt)
}

/// Wait until the user has entered the code (or it expired).
#[tauri::command]
pub async fn twitch_login_wait(
    state: tauri::State<'_, TwitchState>,
) -> Result<twitch::TwitchUser, String> {
    let login = state
        .pending
        .lock()
        .await
        .clone()
        .ok_or("no Twitch login in progress")?;
    let result = state.auth.wait_for_login(&login).await;
    state.pending.lock().await.take();
    result.map_err(|e| e.to_string())
}

/// The logged-in Twitch account, or `null`.
#[tauri::command]
pub async fn twitch_status(
    state: tauri::State<'_, TwitchState>,
) -> Result<Option<twitch::TwitchUser>, String> {
    state.auth.user().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn twitch_logout(state: tauri::State<'_, TwitchState>) -> Result<(), String> {
    state.auth.logout().await.map_err(|e| e.to_string())
}
