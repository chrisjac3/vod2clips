//! TikTok app keys, login and drafts (#127). Errors are user-facing text without any secret.

use std::path::PathBuf;

use serde::Serialize;
use tauri::Emitter;

use super::DbState;
use crate::db::{Db, DraftState, FileStats, TikTokDraft};
use crate::tiktok::{self, AuthError, UploadError};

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
    /// The login may read the numbers of posted videos (#325).
    stats: bool,
}

#[tauri::command]
pub async fn tiktok_status(state: tauri::State<'_, TikTokState>) -> Result<TikTokStatus, String> {
    let client_key = state.auth.client_key().map_err(|e| e.to_string())?;
    let user = state.auth.user().await.map_err(|e| e.to_string())?;
    let allowed = state.auth.may_read_stats().map_err(|e| e.to_string())? == Some(true);
    Ok(TikTokStatus {
        client_key,
        user,
        stats: allowed,
    })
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
/// `with_stats` also asks to read the numbers of posted videos, which the user's app must allow.
#[tauri::command]
pub async fn tiktok_login(
    app: tauri::AppHandle,
    state: tauri::State<'_, TikTokState>,
    with_stats: bool,
) -> Result<tiktok::TikTokUser, String> {
    use tauri_plugin_opener::OpenerExt;
    let login = state
        .auth
        .start_login(with_stats)
        .await
        .map_err(|e| e.to_string())?;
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
/// Returns the `publish_id` once TikTok has the file; [`tiktok_draft_status`] follows it. The
/// file is recorded as sent ([`tiktok_draft`]).
#[tauri::command]
pub async fn tiktok_upload_draft(
    app: tauri::AppHandle,
    state: tauri::State<'_, TikTokState>,
    db: tauri::State<'_, DbState>,
    path: PathBuf,
) -> Result<String, String> {
    let dir = super::clips::output_dir(crate::platform::current().as_ref())?;
    let mp4 = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"));
    if !mp4 || !path.is_file() || !super::clips::inside(&dir, &path) {
        return Err("only clips from the output folder can be sent to TikTok".to_owned());
    }
    let publish_id = state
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
        .map_err(|e| e.to_string())?;
    // TikTok has the draft: a failed record must not make the user send it again.
    let file = path.to_string_lossy();
    if let Err(e) = db.with_app(|db| {
        db.tiktok_draft_sent(&file, &publish_id, now_ms())
            .map_err(|e| e.to_string())
    }) {
        tracing::warn!("could not record the TikTok draft: {e}");
    }
    Ok(publish_id)
}

/// The latest draft sent of `path`, if any.
#[tauri::command]
pub async fn tiktok_draft(
    db: tauri::State<'_, DbState>,
    path: PathBuf,
) -> Result<Option<TikTokDraft>, String> {
    let file = path.to_string_lossy();
    db.with_app(|db| db.tiktok_draft(&file).map_err(|e| e.to_string()))
}

pub(super) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or_default()
}

/// Where a draft stands at TikTok: processing, in the inbox, posted, or failed.
#[tauri::command]
pub async fn tiktok_draft_status(
    state: tauri::State<'_, TikTokState>,
    db: tauri::State<'_, DbState>,
    publish_id: String,
) -> Result<tiktok::DraftStatus, String> {
    let status = state
        .auth
        .draft_status(&publish_id)
        .await
        .map_err(|e| e.to_string())?;
    let stored = draft_state(&status);
    if let Err(e) = db.with_app(|db| {
        db.set_tiktok_draft_state(&publish_id, stored)
            .map_err(|e| e.to_string())
    }) {
        tracing::warn!("could not record the TikTok draft state: {e}");
    }
    Ok(status)
}

fn draft_state(status: &tiktok::DraftStatus) -> DraftState {
    match status {
        tiktok::DraftStatus::Processing => DraftState::Processing,
        tiktok::DraftStatus::InInbox => DraftState::InInbox,
        tiktok::DraftStatus::Posted => DraftState::Posted,
        tiktok::DraftStatus::Failed { .. } => DraftState::Failed,
    }
}

/// A draft or video is asked for again after this long.
const STATS_MAX_AGE_MS: i64 = 60 * 60_000;
/// Drafts asked for in one go; TikTok allows 30 status requests per minute.
const DRAFTS_PER_REFRESH: u32 = 20;
const VIDEOS_PER_REFRESH: u32 = 100;

/// The numbers of posted clips for the gallery (#325).
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct TikTokStats {
    stats: Vec<FileStats>,
    /// Drafts were sent, but the login may not read numbers: the user has to connect again.
    reconnect: bool,
}

/// Views, likes, comments and shares per clip file. With `refresh`, TikTok is asked for whatever
/// is older than an hour; when it does not answer, the stored numbers stay. Empty without a login.
#[tauri::command]
pub async fn tiktok_stats(
    state: tauri::State<'_, TikTokState>,
    db: tauri::State<'_, DbState>,
    refresh: bool,
) -> Result<TikTokStats, String> {
    let dir = super::setup::data_dir(crate::platform::current().as_ref())?;
    let store = Store { db: &db, dir };
    stats(&state.auth, &store, refresh, now_ms()).await
}

/// The database in `dir`; opened for each step, as none may stay locked while TikTok answers.
struct Store<'a> {
    db: &'a DbState,
    dir: PathBuf,
}

impl Store<'_> {
    fn run<T>(&self, f: impl FnOnce(&Db) -> crate::db::Result<T>) -> Result<T, String> {
        self.db
            .with(Ok(self.dir.clone()), |db| f(db).map_err(|e| e.to_string()))
    }
}

async fn stats(
    auth: &tiktok::TikTokAuth,
    store: &Store<'_>,
    refresh: bool,
    now: i64,
) -> Result<TikTokStats, String> {
    let Some(allowed) = auth.may_read_stats().map_err(|e| e.to_string())? else {
        return Ok(TikTokStats::default());
    };
    let mut missing = !allowed;
    if allowed && refresh {
        match refresh_stats(auth, store, now).await {
            Ok(()) => {}
            Err(UploadError::Auth(AuthError::MissingScope)) => missing = true,
            Err(e) => tracing::warn!("no new TikTok numbers: {e}"),
        }
    }
    store.run(|db| {
        Ok(TikTokStats {
            stats: if missing {
                Vec::new()
            } else {
                db.tiktok_stats()?
            },
            reconnect: missing && db.has_tiktok_drafts()?,
        })
    })
}

/// Look for new posts of the drafts, then ask for the numbers of all posts, oldest first.
async fn refresh_stats(
    auth: &tiktok::TikTokAuth,
    store: &Store<'_>,
    now: i64,
) -> Result<(), UploadError> {
    let failed = |e: String| UploadError::Auth(AuthError::Store(e));
    let before = now - STATS_MAX_AGE_MS;
    let drafts = store
        .run(|db| db.tiktok_drafts_to_check(before, DRAFTS_PER_REFRESH))
        .map_err(failed)?;
    for id in drafts {
        let found = match auth.draft_posts(&id).await {
            Ok(found) => Some(found),
            // TikTok no longer knows this draft, or it belongs to another account
            Err(UploadError::Rejected(e)) => {
                tracing::debug!("a TikTok draft without a state: {e}");
                None
            }
            Err(UploadError::RateLimited) => break,
            Err(e) => return Err(e),
        };
        store
            .run(|db| {
                if let Some((status, videos)) = &found {
                    db.tiktok_draft_posts(&id, draft_state(status), videos)?;
                }
                db.tiktok_draft_checked(&id, now)
            })
            .map_err(failed)?;
    }
    let videos = store
        .run(|db| db.tiktok_posts_to_check(before, VIDEOS_PER_REFRESH))
        .map_err(failed)?;
    for ids in videos.chunks(tiktok::VIDEOS_PER_REQUEST) {
        let found = auth.video_stats(ids).await?;
        store
            .run(|db| db.set_tiktok_stats(ids, &found, now))
            .map_err(failed)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
