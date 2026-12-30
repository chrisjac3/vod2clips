//! YouTube project, login and uploads (#561). Errors are user-facing text without any secret.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::Emitter;

use super::DbState;
use crate::db::YouTubeUpload;
use crate::youtube::{self, Channel, VideoInfo};

/// YouTube login state shared by the commands.
pub struct YouTubeState {
    auth: youtube::YouTubeAuth,
    /// Files on their way: the clip dialog may be closed and opened again meanwhile, and a second
    /// upload would make a second video.
    running: Mutex<HashSet<PathBuf>>,
}

/// Marks a file as being uploaded until dropped.
struct Running<'a> {
    files: &'a Mutex<HashSet<PathBuf>>,
    path: PathBuf,
}

impl<'a> Running<'a> {
    /// `None` if the file is already on its way.
    fn start(files: &'a Mutex<HashSet<PathBuf>>, path: &Path) -> Option<Self> {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        let mut running = files.lock().unwrap_or_else(PoisonError::into_inner);
        // Not `then_some`: a refused entry would be dropped here and wait for this very lock.
        running.insert(path.clone()).then(|| Self { files, path })
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let mut running = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        running.remove(&self.path);
    }
}

impl YouTubeState {
    #[must_use]
    pub fn new() -> Self {
        Self {
            auth: youtube::YouTubeAuth::from_keyring(),
            running: Mutex::default(),
        }
    }
}

impl Default for YouTubeState {
    fn default() -> Self {
        Self::new()
    }
}

/// What the settings show: the project's client id (not secret) and the channel.
#[derive(Serialize)]
pub struct YouTubeStatus {
    client_id: Option<String>,
    channel: Option<Channel>,
}

#[tauri::command]
pub async fn youtube_status(
    state: tauri::State<'_, YouTubeState>,
) -> Result<YouTubeStatus, String> {
    Ok(YouTubeStatus {
        client_id: state.auth.client_id().map_err(|e| e.to_string())?,
        channel: state.auth.channel().map_err(|e| e.to_string())?,
    })
}

/// Store the user's own Google project. The secret only goes into the credential store.
#[tauri::command]
pub async fn youtube_set_app(
    state: tauri::State<'_, YouTubeState>,
    client_id: String,
    client_secret: String,
) -> Result<(), String> {
    state
        .auth
        .set_app(&client_id, &client_secret)
        .map_err(|e| e.to_string())
}

/// Log out and forget the project.
#[tauri::command]
pub async fn youtube_remove_app(state: tauri::State<'_, YouTubeState>) -> Result<(), String> {
    state.auth.remove_app().await.map_err(|e| e.to_string())
}

/// Open Google's login page in the browser and wait for the redirect (at most five minutes).
#[tauri::command]
pub async fn youtube_login(
    app: tauri::AppHandle,
    state: tauri::State<'_, YouTubeState>,
) -> Result<Channel, String> {
    let login = state.auth.start_login().await.map_err(|e| e.to_string())?;
    open(&app, &login.url)?;
    state
        .auth
        .finish_login(login, youtube::LOGIN_TIMEOUT)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn youtube_logout(state: tauri::State<'_, YouTubeState>) -> Result<(), String> {
    state.auth.logout().await.map_err(|e| e.to_string())
}

/// Bytes of an upload YouTube has so far, for the progress bar.
#[derive(Clone, Serialize)]
struct UploadProgress {
    path: PathBuf,
    sent: u64,
    total: u64,
}

/// Upload a finished clip (an MP4 in the output folder) as a new video of the user's channel. The
/// file is recorded as uploaded ([`youtube_uploaded`]).
#[tauri::command]
pub async fn youtube_upload(
    app: tauri::AppHandle,
    state: tauri::State<'_, YouTubeState>,
    db: tauri::State<'_, DbState>,
    path: PathBuf,
    info: VideoInfo,
) -> Result<YouTubeUpload, String> {
    let dir = super::clips::output_dir(crate::platform::current().as_ref())?;
    let mp4 = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"));
    if !mp4 || !path.is_file() || !super::clips::inside(&dir, &path) {
        return Err("only clips from the output folder can be uploaded to YouTube".to_owned());
    }
    let _running = Running::start(&state.running, &path)
        .ok_or("this clip is already being uploaded to YouTube")?;
    let video_id = state
        .auth
        .upload(&path, &info, |sent, total| {
            let update = UploadProgress {
                path: path.clone(),
                sent,
                total,
            };
            let _ = app.emit("youtube://upload", update);
        })
        .await
        .map_err(|e| e.to_string())?;
    let upload = YouTubeUpload {
        file: path.to_string_lossy().into_owned(),
        video_id,
        privacy: info.privacy.as_str().to_owned(),
        sent_at: super::tiktok::now_ms(),
    };
    // The video is on YouTube: a failed record must not make the user upload it again.
    if let Err(e) = db.with_app(|db| db.youtube_uploaded(&upload).map_err(|e| e.to_string())) {
        tracing::warn!("could not record the YouTube upload: {e}");
    }
    Ok(upload)
}

/// The latest upload of `path`, if any.
#[tauri::command]
pub async fn youtube_uploaded(
    db: tauri::State<'_, DbState>,
    path: PathBuf,
) -> Result<Option<YouTubeUpload>, String> {
    let file = path.to_string_lossy();
    db.with_app(|db| db.youtube_upload(&file).map_err(|e| e.to_string()))
}

/// The pages [`youtube_open`] opens. The frontend cannot pass any other address.
#[derive(Debug, Deserialize)]
#[serde(tag = "page", rename_all = "snake_case")]
pub enum YouTubePage {
    /// YouTube's rules want both of these linked where an app uploads videos.
    Terms,
    Privacy,
    /// Where the user creates their project.
    Console,
    Video {
        id: String,
    },
}

impl YouTubePage {
    fn url(&self) -> Result<String, String> {
        Ok(match self {
            Self::Terms => "https://www.youtube.com/t/terms".to_owned(),
            Self::Privacy => "https://policies.google.com/privacy".to_owned(),
            Self::Console => "https://console.cloud.google.com/".to_owned(),
            Self::Video { id } if youtube::valid_id(id) => {
                format!("https://www.youtube.com/watch?v={id}")
            }
            Self::Video { .. } => return Err("not a YouTube video".to_owned()),
        })
    }
}

/// Open one of YouTube's or Google's pages in the default browser.
#[tauri::command]
pub async fn youtube_open(app: tauri::AppHandle, page: YouTubePage) -> Result<(), String> {
    open(&app, &page.url()?)
}

fn open(app: &tauri::AppHandle, url: &str) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| format!("could not open the browser: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_uploaded_once_at_a_time() {
        let files = Mutex::default();
        let first = Running::start(&files, Path::new("a.mp4"));
        assert!(first.is_some());
        assert!(Running::start(&files, Path::new("a.mp4")).is_none());
        assert!(Running::start(&files, Path::new("b.mp4")).is_some());
        drop(first);
        assert!(Running::start(&files, Path::new("a.mp4")).is_some());
    }

    #[test]
    fn only_known_pages_open() {
        let url = |json: serde_json::Value| {
            serde_json::from_value::<YouTubePage>(json)
                .map_err(|e| e.to_string())
                .and_then(|p| p.url())
        };
        assert_eq!(
            url(serde_json::json!({"page": "video", "id": "a-B_9"})).unwrap(),
            "https://www.youtube.com/watch?v=a-B_9"
        );
        assert!(url(serde_json::json!({"page": "video", "id": "a&b=c"})).is_err());
        assert!(url(serde_json::json!({"page": "https://example.com"})).is_err());
        assert!(url(serde_json::json!({"page": "terms"})).is_ok());
    }
}
