//! The channel's Twitch clips (#136), as the core's `clips` command lists them, with the status of
//! rendering them. A Twitch clip goes `open → queued → running → done | error`, like a VOD without
//! the review. In the queue and in `clips` it is known as `clip:<slug>`.

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::{Db, Result, VodStatus};

/// Prefix of a Twitch clip's id in the queue and in the `clips` table.
pub const TWITCH_CLIP_PREFIX: &str = "clip:";

/// The slug of a Twitch clip's id (`clip:<slug>`), or `None` for a VOD id.
#[must_use]
pub fn twitch_clip_slug(id: &str) -> Option<&str> {
    id.strip_prefix(TWITCH_CLIP_PREFIX)
}

/// One entry of the core's `clips` output.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TwitchClipInfo {
    pub slug: String,
    #[serde(default)]
    pub title: String,
    /// UTC milliseconds.
    #[serde(default)]
    pub created_at: Option<i64>,
    #[serde(default)]
    pub duration_s: Option<f64>,
    #[serde(default)]
    pub views: i64,
    #[serde(default)]
    pub thumbnail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TwitchClip {
    pub slug: String,
    pub channel: String,
    pub title: String,
    /// When the clip was made, UTC milliseconds.
    pub created_at: Option<i64>,
    pub duration_s: Option<f64>,
    pub views: i64,
    /// Preview image URL on Twitch's CDN.
    pub thumbnail: Option<String>,
    pub status: VodStatus,
    pub error: Option<String>,
    pub out_dir: Option<String>,
    pub updated_at: i64,
}

/// The part of a VOD the user already made a clip of, from a Twitch clip (#328).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TwitchMoment {
    pub title: String,
    /// Seconds in the VOD.
    pub start: f64,
    pub end: f64,
}

/// In the gallery, or about to be. The status alone does not tell: rendering a clip again and
/// stopping it leaves the clip in the gallery.
const MADE: &str = "(status IN ('queued', 'running')
    OR EXISTS (SELECT 1 FROM clips c WHERE c.vod_id = 'clip:' || twitch_clips.slug))";

const SELECT: &str =
    "SELECT slug, channel, title, created_at, duration_s, views, thumbnail, status,
    error, out_dir, updated_at FROM twitch_clips";

fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<TwitchClip> {
    Ok(TwitchClip {
        slug: r.get(0)?,
        channel: r.get(1)?,
        title: r.get(2)?,
        created_at: r.get(3)?,
        duration_s: r.get(4)?,
        views: r.get(5)?,
        thumbnail: r.get(6)?,
        status: VodStatus::parse(&r.get::<_, String>(7)?),
        error: r.get(8)?,
        out_dir: r.get(9)?,
        updated_at: r.get(10)?,
    })
}

impl Db {
    /// Insert a Twitch clip or update its metadata; status, error and output folder are kept.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn upsert_twitch_clip(&self, channel: &str, info: &TwitchClipInfo, now: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO twitch_clips
                 (slug, channel, title, created_at, duration_s, views, thumbnail, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (slug) DO UPDATE SET channel = ?2, title = ?3, created_at = ?4,
                 duration_s = ?5, views = ?6, thumbnail = ?7, updated_at = ?8",
            params![
                info.slug,
                channel,
                info.title,
                info.created_at,
                info.duration_s,
                info.views,
                info.thumbnail,
                now
            ],
        )?;
        Ok(())
    }

    /// # Errors
    /// SQLite errors.
    pub fn twitch_clip(&self, slug: &str) -> Result<Option<TwitchClip>> {
        Ok(self
            .conn
            .query_row(&format!("{SELECT} WHERE slug = ?1"), [slug], from_row)
            .optional()?)
    }

    /// The Twitch clips of a channel seen so far, newest first.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn twitch_clips(&self, channel: &str) -> Result<Vec<TwitchClip>> {
        let mut stmt = self.conn.prepare(&format!(
            "{SELECT} WHERE channel = ?1 ORDER BY created_at DESC, slug"
        ))?;
        let rows = stmt.query_map([channel], from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Whether `title` is the title of one of the channel's known streams.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn is_stream_title(&self, channel: &str, title: &str) -> Result<bool> {
        let plain = |t: &str| {
            let words: Vec<_> = t.split_whitespace().map(str::to_lowercase).collect();
            words.join(" ")
        };
        let wanted = plain(title);
        let mut stmt = self
            .conn
            .prepare("SELECT title FROM vods WHERE channel = ?1 COLLATE NOCASE")?;
        let titles = stmt.query_map([channel], |r| r.get::<_, String>(0))?;
        for known in titles {
            if !wanted.is_empty() && plain(&known?) == wanted {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Rendered Twitch clips of `channel` whose place in a VOD is not known, made after `since`
    /// (UTC milliseconds); the newest `limit`.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn unplaced_twitch_clips(
        &self,
        channel: &str,
        since: i64,
        limit: u32,
    ) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT slug FROM twitch_clips
             WHERE channel = ?1 AND created_at >= ?2 AND vod_offset IS NULL AND {MADE}
             ORDER BY created_at DESC LIMIT ?3"
        ))?;
        let rows = stmt.query_map(params![channel, since, limit], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Remember that a Twitch clip starts at second `offset` of the VOD `vod_id`.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn place_twitch_clip(&self, slug: &str, vod_id: &str, offset: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE twitch_clips SET vod_id = ?2, vod_offset = ?3 WHERE slug = ?1",
            params![slug, vod_id, offset],
        )?;
        Ok(())
    }

    /// The moments of the VOD `vod_id` the user already made from Twitch clips, in time order.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn twitch_moments(&self, vod_id: &str) -> Result<Vec<TwitchMoment>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT title, CAST(vod_offset AS REAL), vod_offset + duration_s FROM twitch_clips
             WHERE vod_id = ?1 AND duration_s > 0 AND {MADE} ORDER BY vod_offset, slug"
        ))?;
        let rows = stmt.query_map([vod_id], |r| {
            Ok(TwitchMoment {
                title: r.get(0)?,
                start: r.get(1)?,
                end: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Set the rendering status; `error` and `out_dir` work as in [`Db::set_vod_status`].
    ///
    /// # Errors
    /// SQLite errors. Returns `false` if the Twitch clip is unknown.
    pub fn set_twitch_clip_status(
        &self,
        slug: &str,
        status: VodStatus,
        error: Option<&str>,
        out_dir: Option<&str>,
        now: i64,
    ) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE twitch_clips SET status = ?2, error = ?3, out_dir = COALESCE(?4, out_dir),
                 updated_at = ?5
             WHERE slug = ?1",
            params![slug, status.as_str(), error, out_dir, now],
        )?;
        Ok(changed == 1)
    }
}
