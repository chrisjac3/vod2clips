//! TikTok app keys and login (#127). Errors are user-facing text without any secret.

use serde::Serialize;

use crate::tiktok;

/// TikTok login state shared by the commands.
pub struct TikTokState {
    pub(crate) auth: tiktok::TikTokAuth,
}

impl TikTokState {
    #[must_use]
    pub fn new() -> Self {
        Self {
            auth: tiktok::TikTokAuth::from_keyring(),
        }
    }
}

impl Default for TikTokState {
    fn default() -> Self {
        Self::new()
    }
}

/// What the settings show: the app's client key (not secret) and the logged-in account.
#[derive(Serialize)]
pub struct TikTokStatus {
    client_key: Option<String>,
    user: Option<tiktok::TikTokUser>,
}

#[tauri::command]
pub async fn tiktok_status(state: tauri::State<'_, TikTokState>) -> Result<TikTokStatus, String> {
    let client_key = state.auth.client_key().map_err(|e| e.to_string())?;
    let user = state.auth.user().await.map_err(|e| e.to_string())?;
    Ok(TikTokStatus { client_key, user })
}

/// Store the user's own TikTok app. The secret only goes into the credential store.
#[tauri::command]
pub async fn tiktok_set_app(
    state: tauri::State<'_, TikTokState>,
    client_key: String,
    client_secret: String,
) -> Result<(), String> {
    state
        .auth
        .set_app(&client_key, &client_secret)
        .map_err(|e| e.to_string())
}

/// Log out and forget the app keys.
#[tauri::command]
pub async fn tiktok_remove_app(state: tauri::State<'_, TikTokState>) -> Result<(), String> {
    state.auth.remove_app().await.map_err(|e| e.to_string())
}

/// Open TikTok's login page in the browser and wait for the redirect (at most five minutes).
#[tauri::command]
pub async fn tiktok_login(
    app: tauri::AppHandle,
    state: tauri::State<'_, TikTokState>,
) -> Result<tiktok::TikTokUser, String> {
    use tauri_plugin_opener::OpenerExt;
    let login = state.auth.start_login().await.map_err(|e| e.to_string())?;
    app.opener()
        .open_url(login.url.clone(), None::<&str>)
        .map_err(|e| format!("could not open the browser: {e}"))?;
    state
        .auth
        .finish_login(login, tiktok::LOGIN_TIMEOUT)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn tiktok_logout(state: tauri::State<'_, TikTokState>) -> Result<(), String> {
    state.auth.logout().await.map_err(|e| e.to_string())
}
