//! Views, likes, comments and shares of posted drafts (#325): `video.list`, own videos only.
//!
//! TikTok reports the ids of the posts made from a draft once they are public and through its
//! moderation; those ids are then asked for their numbers, so nothing is matched by guessing.

use serde::Deserialize;
use serde_json::{Value, json};

use super::upload::{StatusData, UploadError, api_data};
use super::{DraftStatus, TikTokAuth, network};

/// Videos TikTok answers for in one request.
pub const VIDEOS_PER_REQUEST: usize = 20;
const FIELDS: &str = "id,view_count,like_count,comment_count,share_count,create_time";

/// The numbers of one TikTok video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoStats {
    pub video_id: String,
    pub views: i64,
    pub likes: i64,
    pub comments: i64,
    pub shares: i64,
    /// UTC milliseconds.
    pub posted_at: Option<i64>,
}

#[derive(Deserialize)]
struct Videos {
    /// Missing or null when TikTok knows none of the ids.
    #[serde(default)]
    videos: Option<Vec<Video>>,
}

#[derive(Deserialize)]
struct Video {
    id: Value,
    #[serde(default)]
    view_count: Value,
    #[serde(default)]
    like_count: Value,
    #[serde(default)]
    comment_count: Value,
    #[serde(default)]
    share_count: Value,
    /// UTC seconds.
    #[serde(default)]
    create_time: Value,
}

/// TikTok's docs leave open whether its 64-bit numbers come as JSON numbers or strings.
fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn count(v: &Value) -> i64 {
    text(v).and_then(|s| s.parse().ok()).unwrap_or_default()
}

impl TikTokAuth {
    /// Where the draft `publish_id` stands, and the ids of the public videos made from it.
    ///
    /// # Errors
    /// Login, API and network errors.
    pub async fn draft_posts(
        &self,
        publish_id: &str,
    ) -> Result<(DraftStatus, Vec<String>), UploadError> {
        let data: StatusData = self.fetch_status(publish_id).await?;
        let posts = data.posts.iter().flatten().filter_map(text).collect();
        Ok((data.into(), posts))
    }

    /// The numbers of the user's own videos `ids` (at most [`VIDEOS_PER_REQUEST`]). Videos that
    /// were deleted or made private are missing from the answer.
    ///
    /// # Errors
    /// [`super::AuthError::MissingScope`] without the permission; login, API and network errors.
    pub async fn video_stats(&self, ids: &[String]) -> Result<Vec<VideoStats>, UploadError> {
        let access = self.access_token().await?;
        let resp = self
            .http
            .post(format!("{}/v2/video/query/", self.api))
            .query(&[("fields", FIELDS)])
            .bearer_auth(access.expose())
            .json(&json!({ "filters": { "video_ids": ids } }))
            .send()
            .await
            .map_err(network)?;
        let found: Videos = api_data(resp).await?;
        let stats = found.videos.iter().flatten().filter_map(|v| {
            Some(VideoStats {
                video_id: text(&v.id)?,
                views: count(&v.view_count),
                likes: count(&v.like_count),
                comments: count(&v.comment_count),
                shares: count(&v.share_count),
                posted_at: Some(count(&v.create_time) * 1000).filter(|at| *at > 0),
            })
        });
        Ok(stats.collect())
    }
}
