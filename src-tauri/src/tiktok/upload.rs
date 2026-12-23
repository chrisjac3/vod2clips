//! Drafts in the user's TikTok inbox (#127): Content Posting API, `video.upload`, `FILE_UPLOAD`.
//!
//! Flow: init (gets a `publish_id` and an upload URL valid for one hour), the file in ordered
//! chunks by `PUT` with `Content-Range`, then the status until TikTok has sent the draft to the
//! inbox. The `publish_id` comes back before the status wait, so a caller can store it and ask
//! for the status again later instead of uploading twice after a timeout.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::AsyncReadExt;

use super::{AuthError, TikTokAuth, network};

/// A file up to this size goes in one chunk ("at most 64 MB" per chunk; MB read as 10^6 to stay
/// on the safe side whichever unit TikTok means).
const SINGLE_MAX: u64 = 64_000_000;
/// Chunk size for bigger files; the last chunk takes the remainder (stays under 128 MB).
const CHUNK: u64 = 10_000_000;
/// A whole chunk may take long on a slow line; the client default of 30 s is for API calls.
const PUT_TIMEOUT: Duration = Duration::from_secs(600);
/// Tries per chunk when TikTok answers 5xx or the connection drops.
const CHUNK_ATTEMPTS: u32 = 3;
#[cfg(not(test))]
const RETRY_PAUSE: Duration = Duration::from_secs(2);
#[cfg(test)]
const RETRY_PAUSE: Duration = Duration::from_millis(1);
/// TikTok allows 30 status requests per minute.
pub const STATUS_INTERVAL: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UploadError {
    #[error(transparent)]
    Auth(#[from] AuthError),
    #[error("could not read the clip: {0}")]
    File(String),
    #[error(
        "TikTok allows at most 5 drafts in 24 hours that are not posted yet; post or delete some in the TikTok app first"
    )]
    TooManyDrafts,
    #[error("TikTok asks to wait a moment before the next upload")]
    RateLimited,
    #[error("the upload took longer than an hour; start it again")]
    Expired,
    #[error("TikTok rejected the upload: {0}")]
    Rejected(String),
    #[error("TikTok could not process the clip: {0}")]
    Failed(String),
}

/// Where a draft stands at TikTok.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DraftStatus {
    /// TikTok is still receiving or checking the file.
    Processing,
    /// In the user's TikTok inbox, waiting to be finished in the app.
    InInbox,
    /// The user has posted it.
    Posted,
    Failed {
        reason: String,
    },
}

#[derive(Deserialize)]
struct Envelope {
    data: Option<serde_json::Value>,
    error: Option<ApiError>,
}

#[derive(Deserialize)]
struct ApiError {
    code: String,
    #[serde(default)]
    message: String,
}

#[derive(Deserialize)]
struct InitData {
    publish_id: String,
    upload_url: String,
}

#[derive(Deserialize)]
pub(super) struct StatusData {
    status: String,
    #[serde(default)]
    fail_reason: String,
    /// Public videos made from the draft (#325), missing or null without any; the name is
    /// TikTok's spelling.
    #[serde(default, rename = "publicaly_available_post_id")]
    pub(super) posts: Option<Vec<serde_json::Value>>,
}

impl From<StatusData> for DraftStatus {
    fn from(data: StatusData) -> Self {
        match data.status.as_str() {
            "SEND_TO_USER_INBOX" => Self::InInbox,
            "PUBLISH_COMPLETE" => Self::Posted,
            "FAILED" => Self::Failed {
                reason: data.fail_reason,
            },
            _ => Self::Processing,
        }
    }
}

/// `(chunk_size, total_chunk_count)` as TikTok wants them: the count is the size divided by the
/// chunk size, rounded down, and the last chunk carries the rest.
#[must_use]
pub fn chunk_plan(size: u64) -> (u64, u64) {
    if size <= SINGLE_MAX {
        (size, 1)
    } else {
        (CHUNK, size / CHUNK)
    }
}

/// Byte range `(first, last)` of chunk `index` (0-based).
fn chunk_range(size: u64, chunk: u64, count: u64, index: u64) -> (u64, u64) {
    let first = index * chunk;
    let last = if index + 1 == count {
        size - 1
    } else {
        first + chunk - 1
    };
    (first, last)
}

#[cfg(test)]
pub fn chunk_range_for_test(size: u64, chunk: u64, count: u64, index: u64) -> (u64, u64) {
    chunk_range(size, chunk, count, index)
}

impl TikTokAuth {
    /// Upload `file` (MP4) as a draft. Returns the `publish_id` once TikTok has the whole file;
    /// then [`Self::draft_status`] tells when it is in the inbox. `progress` gets bytes sent.
    ///
    /// # Errors
    /// Login, file, API and network errors; see [`UploadError`].
    pub async fn upload_draft(
        &self,
        file: &Path,
        mut progress: impl FnMut(u64, u64) + Send,
    ) -> Result<String, UploadError> {
        let size = tokio::fs::metadata(file)
            .await
            .map_err(|e| UploadError::File(e.to_string()))?
            .len();
        if size == 0 {
            return Err(UploadError::File("the file is empty".to_owned()));
        }
        let (chunk, count) = chunk_plan(size);
        let access = self.access_token().await?;
        let resp = self
            .http
            .post(format!("{}/v2/post/publish/inbox/video/init/", self.api))
            .bearer_auth(access.expose())
            .json(&json!({ "source_info": {
                "source": "FILE_UPLOAD", "video_size": size,
                "chunk_size": chunk, "total_chunk_count": count,
            }}))
            .send()
            .await
            .map_err(network)?;
        let init: InitData = api_data(resp).await?;
        self.check_upload_url(&init.upload_url)?;
        tracing::info!(size, count, "tiktok: draft upload started");

        let mut reader = tokio::fs::File::open(file)
            .await
            .map_err(|e| UploadError::File(e.to_string()))?;
        for index in 0..count {
            let (first, last) = chunk_range(size, chunk, count, index);
            let len = usize::try_from(last - first + 1)
                .map_err(|_| UploadError::File("the clip is too large".to_owned()))?;
            let mut body = vec![0u8; len];
            reader
                .read_exact(&mut body)
                .await
                .map_err(|e| UploadError::File(e.to_string()))?;
            let range = format!("bytes {first}-{last}/{size}");
            let mut attempt = 1;
            let status = loop {
                let sent = self
                    .http
                    .put(&init.upload_url)
                    .timeout(PUT_TIMEOUT)
                    .header("Content-Type", "video/mp4")
                    .header("Content-Range", &range)
                    .body(body.clone())
                    .send()
                    .await;
                // TikTok's advice for a 5xx is to send the chunk again; a dropped line too.
                let retry = match &sent {
                    Ok(resp) => resp.status().is_server_error(),
                    Err(_) => true,
                };
                if retry && attempt < CHUNK_ATTEMPTS {
                    attempt += 1;
                    tokio::time::sleep(RETRY_PAUSE).await;
                    continue;
                }
                break sent.map_err(network)?.status().as_u16();
            };
            match (status, index + 1 == count) {
                (201, true) | (206, false) => progress(last + 1, size),
                (403, _) => return Err(UploadError::Expired),
                _ => {
                    return Err(UploadError::Rejected(format!(
                        "chunk {} of {count} answered {status}",
                        index + 1
                    )));
                }
            }
        }
        tracing::info!("tiktok: draft uploaded");
        Ok(init.publish_id)
    }

    /// Where the draft `publish_id` stands.
    ///
    /// # Errors
    /// Login, API and network errors.
    pub async fn draft_status(&self, publish_id: &str) -> Result<DraftStatus, UploadError> {
        Ok(self.fetch_status(publish_id).await?.into())
    }

    pub(super) async fn fetch_status(&self, publish_id: &str) -> Result<StatusData, UploadError> {
        let access = self.access_token().await?;
        let resp = self
            .http
            .post(format!("{}/v2/post/publish/status/fetch/", self.api))
            .bearer_auth(access.expose())
            .json(&json!({ "publish_id": publish_id }))
            .send()
            .await
            .map_err(network)?;
        api_data(resp).await
    }

    /// Ask for the status every [`STATUS_INTERVAL`] until the draft is no longer processing.
    ///
    /// # Errors
    /// [`UploadError::Failed`] with TikTok's reason, or the errors of [`Self::draft_status`].
    pub async fn wait_for_inbox(
        &self,
        publish_id: &str,
        interval: Duration,
    ) -> Result<DraftStatus, UploadError> {
        loop {
            match self.draft_status(publish_id).await? {
                DraftStatus::Processing => tokio::time::sleep(interval).await,
                DraftStatus::Failed { reason } => return Err(UploadError::Failed(reason)),
                done => return Ok(done),
            }
        }
    }

    /// The upload URL must point to TikTok (rule 7) or, in tests, to the API host.
    fn check_upload_url(&self, upload_url: &str) -> Result<(), UploadError> {
        let bad = || UploadError::Rejected("unexpected upload address".to_owned());
        let url = url::Url::parse(upload_url).map_err(|_| bad())?;
        let host = url.host_str().unwrap_or_default();
        let tiktok = url.scheme() == "https"
            && (host == "tiktokapis.com" || host.ends_with(".tiktokapis.com"));
        let same_as_api = url::Url::parse(&self.api).is_ok_and(|api| api.origin() == url.origin());
        if tiktok || same_as_api {
            Ok(())
        } else {
            Err(bad())
        }
    }
}

/// `data` of a TikTok API answer, with its error codes mapped. The error is read before
/// `data`, which TikTok sends as `{}` next to an error.
pub(super) async fn api_data<T: serde::de::DeserializeOwned>(
    resp: reqwest::Response,
) -> Result<T, UploadError> {
    let status = resp.status().as_u16();
    let Ok(body) = resp.json::<Envelope>().await else {
        return Err(match status {
            401 => UploadError::Auth(AuthError::NotLoggedIn),
            429 => UploadError::RateLimited,
            _ => UploadError::Rejected(format!("unreadable answer (HTTP {status})")),
        });
    };
    match body.error {
        Some(e) if e.code != "ok" => Err(match e.code.as_str() {
            "access_token_invalid" => UploadError::Auth(AuthError::NotLoggedIn),
            "scope_not_authorized" => UploadError::Auth(AuthError::MissingScope),
            "spam_risk_too_many_pending_share" => UploadError::TooManyDrafts,
            "rate_limit_exceeded" => UploadError::RateLimited,
            _ if e.message.is_empty() => UploadError::Rejected(e.code),
            _ => UploadError::Rejected(format!("{}: {}", e.code, e.message)),
        }),
        _ => body
            .data
            .and_then(|data| serde_json::from_value(data).ok())
            .ok_or_else(|| UploadError::Rejected(format!("unreadable answer (HTTP {status})"))),
    }
}
