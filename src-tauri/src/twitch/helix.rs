//! Past broadcasts of a channel from the Helix API, for a logged-in user (#25). Only archives:
//! no highlights or uploads, like the original pipeline.

use serde::{Deserialize, Serialize};

use super::{HTTP_TIMEOUT, Secret};

/// Twitch's API.
pub const HELIX_BASE: &str = "https://api.twitch.tv/helix";
/// Helix returns at most this many videos per page.
const PAGE: usize = 100;
/// Pages of clips asked for; they come with the most viewed first.
const CLIP_PAGES: usize = 5;
/// Clips made up to this long after the stream still count.
const CLIPS_AFTER_S: i64 = 24 * 3600;

/// A past broadcast. Also what `vod2clips-core list` prints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VodInfo {
    pub id: String,
    pub title: String,
    /// Stream start, UTC milliseconds.
    pub created_at: Option<i64>,
    pub duration_s: Option<i64>,
    /// The stream is still running; its VOD is not finished yet.
    pub live: bool,
}

/// A clip a viewer made of a VOD (#370), as the core gets it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ViewerClip {
    /// Second of the VOD where the clip starts.
    pub offset: i64,
    pub seconds: f64,
    /// Written by a viewer: only ever data.
    pub title: String,
    pub views: i64,
}

/// Where a Twitch clip lies in its VOD (#328).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipPlace {
    pub slug: String,
    pub vod_id: String,
    /// Second of the VOD where the clip starts.
    pub offset: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum HelixError {
    #[error("Twitch channel '{0}' not found")]
    ChannelNotFound(String),
    #[error("Twitch rejected the login; log in again")]
    Unauthorized,
    #[error("Twitch API: {0}")]
    Http(String),
}

impl From<reqwest::Error> for HelixError {
    fn from(e: reqwest::Error) -> Self {
        Self::Http(e.without_url().to_string())
    }
}

#[derive(Deserialize)]
struct Page<T> {
    data: Vec<T>,
    #[serde(default)]
    pagination: Pagination,
}

#[derive(Deserialize, Default)]
struct Pagination {
    cursor: Option<String>,
}

#[derive(Deserialize)]
struct User {
    id: String,
}

#[derive(Deserialize)]
struct Video {
    id: String,
    title: String,
    created_at: String,
    duration: String,
    stream_id: Option<String>,
}

#[derive(Deserialize)]
struct ClipRow {
    /// The slug.
    #[serde(default)]
    id: String,
    /// Empty when the VOD is not available.
    video_id: String,
    /// Not known for some minutes after the clip was made, and without a VOD.
    vod_offset: Option<i64>,
    duration: f64,
    title: String,
    view_count: i64,
}

#[derive(Deserialize)]
struct Stream {
    id: String,
}

pub struct Helix {
    http: reqwest::Client,
    base: String,
    client_id: String,
}

impl Helix {
    /// # Panics
    /// If the HTTP client cannot be built (no TLS backend), which is a build error.
    #[must_use]
    pub fn new(base: impl Into<String>, client_id: impl Into<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            .user_agent(concat!("VOD2Clips/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("HTTP client");
        Self {
            http,
            base: base.into(),
            client_id: client_id.into(),
        }
    }

    async fn get<T: serde::de::DeserializeOwned>(
        &self,
        token: &Secret,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<Page<T>, HelixError> {
        let response = self
            .http
            .get(format!("{}/{path}", self.base))
            .query(query)
            .bearer_auth(token.expose())
            .header("Client-Id", &self.client_id)
            .send()
            .await?;
        match response.status() {
            reqwest::StatusCode::UNAUTHORIZED => Err(HelixError::Unauthorized),
            status if !status.is_success() => Err(HelixError::Http(format!("{path}: {status}"))),
            _ => Ok(response.json().await?),
        }
    }

    async fn user_id(&self, token: &Secret, channel: &str) -> Result<String, HelixError> {
        let users: Page<User> = self.get(token, "users", &[("login", channel)]).await?;
        let user = users.data.into_iter().next();
        user.map(|u| u.id)
            .ok_or_else(|| HelixError::ChannelNotFound(channel.to_owned()))
    }

    /// The clips viewers made of the VOD `vod_id`, which started at `created_at` (UTC
    /// milliseconds), during the stream and the day after it.
    ///
    /// # Errors
    /// Unknown channel, a rejected token or network errors.
    pub async fn viewer_clips(
        &self,
        token: &Secret,
        channel: &str,
        vod_id: &str,
        created_at: i64,
        duration_s: Option<i64>,
    ) -> Result<Vec<ViewerClip>, HelixError> {
        let time = |ms: i64| {
            chrono::DateTime::from_timestamp_millis(ms)
                .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
                .ok_or_else(|| HelixError::Http("the VOD has no valid start time".into()))
        };
        let length = duration_s.unwrap_or(48 * 3600); // the longest stream Twitch keeps as one VOD
        let started_at = time(created_at)?;
        let ended_at = time(created_at + (length + CLIPS_AFTER_S) * 1000)?;
        let user_id = self.user_id(token, channel).await?;
        let first = PAGE.to_string();
        let mut clips = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..CLIP_PAGES {
            let mut query = vec![
                ("broadcaster_id", user_id.as_str()),
                ("started_at", started_at.as_str()),
                ("ended_at", ended_at.as_str()),
                ("first", first.as_str()),
            ];
            if let Some(after) = &cursor {
                query.push(("after", after));
            }
            let page: Page<ClipRow> = self.get(token, "clips", &query).await?;
            let done = page.data.is_empty();
            clips.extend(page.data.into_iter().filter_map(|c| {
                Some(ViewerClip {
                    offset: c.vod_offset.filter(|_| c.video_id == vod_id)?,
                    seconds: c.duration,
                    title: c.title,
                    views: c.view_count,
                })
            }));
            // An empty cursor also means the last page
            cursor = page.pagination.cursor.filter(|c| !c.is_empty());
            if done || cursor.is_none() {
                break;
            }
        }
        Ok(clips)
    }

    /// Where the clips `slugs` (at most 100 count) lie in their VODs. Clips without a place are
    /// left out: the VOD is gone, or Twitch has not worked it out yet.
    ///
    /// # Errors
    /// A rejected token or network errors.
    pub async fn clip_places(
        &self,
        token: &Secret,
        slugs: &[String],
    ) -> Result<Vec<ClipPlace>, HelixError> {
        let query: Vec<_> = slugs
            .iter()
            .take(PAGE)
            .map(|s| ("id", s.as_str()))
            .collect();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let page: Page<ClipRow> = self.get(token, "clips", &query).await?;
        let place = |c: ClipRow| {
            Some(ClipPlace {
                offset: c.vod_offset.filter(|_| !c.video_id.is_empty())?,
                slug: c.id,
                vod_id: c.video_id,
            })
        };
        Ok(page.data.into_iter().filter_map(place).collect())
    }

    /// The newest `limit` past broadcasts of `channel`, newest first.
    ///
    /// # Errors
    /// Unknown channel, a rejected token or network errors.
    pub async fn vods(
        &self,
        token: &Secret,
        channel: &str,
        limit: usize,
    ) -> Result<Vec<VodInfo>, HelixError> {
        let user_id = self.user_id(token, channel).await?;
        let streams: Page<Stream> = self.get(token, "streams", &[("user_id", &user_id)]).await?;
        let live_stream = streams.data.into_iter().next().map(|s| s.id);

        let mut vods = Vec::new();
        let mut cursor: Option<String> = None;
        while vods.len() < limit {
            let first = (limit - vods.len()).min(PAGE).to_string();
            let mut query = vec![
                ("user_id", user_id.as_str()),
                ("type", "archive"),
                ("first", first.as_str()),
            ];
            if let Some(after) = &cursor {
                query.push(("after", after));
            }
            let page: Page<Video> = self.get(token, "videos", &query).await?;
            let done = page.data.is_empty();
            vods.extend(page.data.into_iter().map(|v| {
                VodInfo {
                    live: live_stream.is_some() && v.stream_id == live_stream,
                    created_at: chrono::DateTime::parse_from_rfc3339(&v.created_at)
                        .ok()
                        .map(|t| t.timestamp_millis()),
                    duration_s: parse_duration(&v.duration),
                    id: v.id,
                    title: v.title,
                }
            }));
            cursor = page.pagination.cursor;
            if done || cursor.is_none() {
                break;
            }
        }
        vods.truncate(limit);
        Ok(vods)
    }
}

/// Helix durations look like `3h2m1s`, `47m10s` or `9s`.
fn parse_duration(text: &str) -> Option<i64> {
    let mut total = 0_i64;
    let mut number = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let unit = match c {
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        total += number.parse::<i64>().ok()? * unit;
        number.clear();
    }
    (number.is_empty() && !text.is_empty()).then_some(total)
}

#[cfg(test)]
mod tests;
