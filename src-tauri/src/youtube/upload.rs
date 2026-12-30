//! Uploading a clip to the user's channel (#561): `videos.insert` with a resumable session.
//!
//! Flow: the title, description and visibility open a session, whose address comes back in
//! `Location`; the file follows in chunks by `PUT`. YouTube answers 308 with the bytes it has so
//! far and 200 or 201 with the video at the end. After a 5xx or a dropped line it is asked what
//! has arrived, so nothing is sent twice.

use std::io::SeekFrom;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::{AuthError, YouTubeAuth, network};

/// Must be a multiple of 256 KiB.
pub(super) const CHUNK: u64 = 8 * 1024 * 1024;
/// A whole chunk may take long on a slow line; the client default of 30 s is for API calls.
const PUT_TIMEOUT: Duration = Duration::from_secs(600);
/// Failed tries in a row, with none of the file arriving, before the upload is given up.
const ATTEMPTS: u32 = 5;
#[cfg(not(test))]
const RETRY_PAUSE: Duration = Duration::from_secs(2);
#[cfg(test)]
const RETRY_PAUSE: Duration = Duration::from_millis(1);
/// YouTube's limits: characters of a title and bytes of a description.
const TITLE_CHARS: usize = 100;
const DESCRIPTION_BYTES: usize = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Privacy {
    Private,
    Unlisted,
    Public,
}

impl Privacy {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Unlisted => "unlisted",
            Self::Public => "public",
        }
    }
}

/// What the user entered for the video.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct VideoInfo {
    pub title: String,
    pub description: String,
    pub privacy: Privacy,
    pub made_for_kids: bool,
}

impl VideoInfo {
    /// YouTube refuses these too, but only after the round trip and in less clear words. Nothing
    /// is cut off or replaced: that would change what the user wrote.
    fn check(&self) -> Result<(), UploadError> {
        if self.title.trim().is_empty() || self.title.chars().count() > TITLE_CHARS {
            return Err(UploadError::Title);
        }
        if self.description.len() > DESCRIPTION_BYTES {
            return Err(UploadError::Description);
        }
        if [&self.title, &self.description]
            .iter()
            .any(|s| s.contains(['<', '>']))
        {
            return Err(UploadError::Brackets);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UploadError {
    #[error(transparent)]
    Auth(#[from] AuthError),
    #[error("could not read the clip: {0}")]
    File(String),
    #[error("the title needs 1 to {TITLE_CHARS} characters")]
    Title,
    #[error("the description is too long for YouTube (at most {DESCRIPTION_BYTES} bytes)")]
    Description,
    #[error("YouTube does not allow < and > in the title and the description")]
    Brackets,
    #[error("your channel has reached YouTube's upload limit for today")]
    ChannelLimit,
    #[error("the upload address is no longer valid; start the upload again")]
    Expired,
    #[error("YouTube rejected the upload: {0}")]
    Rejected(String),
}

#[derive(Deserialize)]
struct ErrorBody {
    error: ApiError,
}

#[derive(Deserialize)]
struct ApiError {
    #[serde(default)]
    message: String,
    #[serde(default)]
    errors: Vec<ErrorDetail>,
}

#[derive(Deserialize)]
struct ErrorDetail {
    #[serde(default)]
    reason: String,
}

#[derive(Deserialize)]
struct Video {
    id: String,
}

/// How YouTube answered a chunk or the question what has arrived.
enum Answer {
    Done(String),
    /// Bytes it has so far.
    Received(u64),
    /// Not reached or a server error, with the reason.
    Failed(String),
}

impl YouTubeAuth {
    /// Upload `file` (MP4) as a new video and return its id. `progress` gets the bytes YouTube has.
    ///
    /// # Errors
    /// Login, file, API and network errors; see [`UploadError`].
    pub async fn upload(
        &self,
        file: &Path,
        info: &VideoInfo,
        mut progress: impl FnMut(u64, u64) + Send,
    ) -> Result<String, UploadError> {
        let unreadable = |e: std::io::Error| UploadError::File(e.to_string());
        info.check()?;
        let mut reader = tokio::fs::File::open(file).await.map_err(unreadable)?;
        let size = reader.metadata().await.map_err(unreadable)?.len();
        if size == 0 {
            return Err(UploadError::File("the file is empty".to_owned()));
        }
        let session = self.start_session(info, size).await?;
        tracing::info!(size, "youtube: upload started");

        let mut sent = 0;
        let mut failures = 0;
        let mut ask = false;
        loop {
            let (range, body) = if ask {
                (format!("bytes */{size}"), Vec::new())
            } else {
                let len = usize::try_from(CHUNK.min(size - sent)).unwrap_or(usize::MAX);
                let mut body = vec![0; len];
                reader
                    .seek(SeekFrom::Start(sent))
                    .await
                    .map_err(unreadable)?;
                reader.read_exact(&mut body).await.map_err(unreadable)?;
                let last = (sent + CHUNK).min(size) - 1;
                (format!("bytes {sent}-{last}/{size}"), body)
            };
            let reason = match self.put(&session, &range, body).await? {
                Answer::Done(id) => {
                    progress(size, size);
                    tracing::info!("youtube: uploaded");
                    return Ok(id);
                }
                Answer::Received(bytes) if bytes > size => {
                    return Err(UploadError::Rejected("unexpected byte count".to_owned()));
                }
                Answer::Received(bytes) => {
                    let moved = bytes > sent;
                    sent = bytes;
                    // With the whole file there, only the video is missing: ask for it.
                    ask = sent == size;
                    if moved && !ask {
                        failures = 0;
                        progress(sent, size);
                        continue;
                    }
                    "it does not take the file".to_owned()
                }
                Answer::Failed(reason) => {
                    ask = true;
                    reason
                }
            };
            failures += 1;
            if failures >= ATTEMPTS {
                return Err(AuthError::Network(reason).into());
            }
            tokio::time::sleep(RETRY_PAUSE * 2u32.pow(failures - 1)).await;
        }
    }

    /// Open an upload session and return its address.
    async fn start_session(&self, info: &VideoInfo, size: u64) -> Result<String, UploadError> {
        let access = self.access_token().await?;
        let resp = self
            .http
            .post(format!("{}/upload/youtube/v3/videos", self.endpoints.api))
            .query(&[("uploadType", "resumable"), ("part", "snippet,status")])
            .bearer_auth(access.expose())
            .header("X-Upload-Content-Length", size)
            .header("X-Upload-Content-Type", "video/mp4")
            .json(&json!({
                "snippet": { "title": info.title, "description": info.description },
                "status": {
                    "privacyStatus": info.privacy.as_str(),
                    "selfDeclaredMadeForKids": info.made_for_kids,
                },
            }))
            .send()
            .await
            .map_err(network)?;
        if !resp.status().is_success() {
            return Err(api_error(resp).await);
        }
        let address = resp
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        self.check_address(address)?;
        Ok(address.to_owned())
    }

    async fn put(&self, session: &str, range: &str, body: Vec<u8>) -> Result<Answer, UploadError> {
        let access = match self.access_token().await {
            Err(AuthError::Network(reason)) => return Ok(Answer::Failed(reason)),
            access => access?,
        };
        let sent = self
            .http
            .put(session)
            .timeout(PUT_TIMEOUT)
            .bearer_auth(access.expose())
            .header("Content-Type", "video/mp4")
            .header("Content-Length", body.len())
            .header("Content-Range", range)
            .body(body)
            .send()
            .await;
        let resp = match sent {
            Ok(resp) => resp,
            Err(e) => return Ok(Answer::Failed(e.without_url().to_string())),
        };
        match resp.status().as_u16() {
            200 | 201 => match resp.json::<Video>().await {
                Ok(video) if valid_id(&video.id) => Ok(Answer::Done(video.id)),
                // The video is there, so this must not send it a second time.
                _ => Err(UploadError::Rejected(
                    "the clip was uploaded, but the answer names no video; look in YouTube Studio"
                        .to_owned(),
                )),
            },
            308 => Ok(Answer::Received(received(
                resp.headers()
                    .get(reqwest::header::RANGE)
                    .and_then(|v| v.to_str().ok()),
            ))),
            404 | 410 => Err(UploadError::Expired),
            status if status >= 500 => Ok(Answer::Failed(format!("YouTube answered {status}"))),
            _ => Err(api_error(resp).await),
        }
    }

    /// The upload address must be Google's (rule 7) or, in tests, on the API host: the clip and
    /// the token go there.
    fn check_address(&self, address: &str) -> Result<(), UploadError> {
        let bad = || UploadError::Rejected("unexpected upload address".to_owned());
        let url = url::Url::parse(address).map_err(|_| bad())?;
        let host = url.host_str().unwrap_or_default();
        let google = url.scheme() == "https"
            && (host == "googleapis.com" || host.ends_with(".googleapis.com"));
        let same_as_api =
            url::Url::parse(&self.endpoints.api).is_ok_and(|api| api.origin() == url.origin());
        if google || same_as_api {
            Ok(())
        } else {
            Err(bad())
        }
    }
}

/// Whether `id` looks like a video id, so that it can go into a link.
#[must_use]
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Bytes YouTube has, from a header like `bytes=0-999999`; without the header it has none.
fn received(range: Option<&str>) -> u64 {
    range
        .and_then(|r| r.rsplit('-').next())
        .and_then(|last| last.trim().parse::<u64>().ok())
        .map_or(0, |last| last.saturating_add(1))
}

/// The error of a refused API request.
pub(super) async fn api_error(resp: reqwest::Response) -> UploadError {
    let status = resp.status().as_u16();
    let Ok(ErrorBody { error }) = resp.json::<ErrorBody>().await else {
        return match status {
            401 => AuthError::NotLoggedIn.into(),
            _ => UploadError::Rejected(format!("HTTP {status}")),
        };
    };
    let reason = error.errors.first().map_or("", |e| e.reason.as_str());
    match reason {
        "youtubeSignupRequired" => AuthError::NoChannel.into(),
        "uploadLimitExceeded" => UploadError::ChannelLimit,
        "quotaExceeded" => AuthError::QuotaExceeded.into(),
        "accessNotConfigured" => AuthError::ApiDisabled.into(),
        "insufficientPermissions" => AuthError::MissingScope.into(),
        _ if status == 401 => AuthError::NotLoggedIn.into(),
        _ if !error.message.is_empty() => UploadError::Rejected(error.message),
        _ => UploadError::Rejected(format!("HTTP {status} {reason}")),
    }
}

#[cfg(test)]
pub(super) fn received_for_test(range: Option<&str>) -> u64 {
    received(range)
}
