//! TikTok app keys, login and drafts (#127). Errors are user-facing text without any secret.

use std::path::PathBuf;

use serde::Serialize;
use tauri::Emitter;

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

/// Bytes of a draft upload sent so far, for the progress bar.
#[derive(Clone, Serialize)]
struct UploadProgress {
    path: PathBuf,
    sent: u64,
    total: u64,
}

/// Send a finished clip (an MP4 in the output folder) to the user's TikTok inbox as a draft.
/// Returns the `publish_id` once TikTok has the file; [`tiktok_draft_status`] follows it.
#[tauri::command]
pub async fn tiktok_upload_draft(
    app: tauri::AppHandle,
    state: tauri::State<'_, TikTokState>,
    path: PathBuf,
) -> Result<String, String> {
    let dir = super::clips::output_dir(crate::platform::current().as_ref())?;
    let mp4 = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"));
    if !mp4 || !path.is_file() || !super::clips::inside(&dir, &path) {
        return Err("only clips from the output folder can be sent to TikTok".to_owned());
    }
    state
        .auth
        .upload_draft(&path, |sent, total| {
            let update = UploadProgress {
                path: path.clone(),
                sent,
                total,
            };
            let _ = app.emit("tiktok://upload", update);
        })
        .await
        .map_err(|e| e.to_string())
}

/// Where a draft stands at TikTok: processing, in the inbox, posted, or failed.
#[tauri::command]
pub async fn tiktok_draft_status(
    state: tauri::State<'_, TikTokState>,
    publish_id: String,
) -> Result<tiktok::DraftStatus, String> {
    state
        .auth
        .draft_status(&publish_id)
        .await
        .map_err(|e| e.to_string())
}
