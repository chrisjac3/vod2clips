//! Past broadcasts of a channel from the Helix API, for a logged-in user (#25). Only archives:
//! no highlights or uploads, like the original pipeline.

use serde::{Deserialize, Serialize};

use super::{HTTP_TIMEOUT, Secret};

/// Twitch's API.
pub const HELIX_BASE: &str = "https://api.twitch.tv/helix";
/// Helix returns at most this many videos per page.
const PAGE: usize = 100;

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
        let users: Page<User> = self.get(token, "users", &[("login", channel)]).await?;
        let user_id = users
            .data
            .into_iter()
            .next()
            .ok_or_else(|| HelixError::ChannelNotFound(channel.to_owned()))?
            .id;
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
