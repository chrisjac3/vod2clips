//! Public TikTok videos made from the drafts the app sent, with their numbers (#325).

use rusqlite::params;
use serde::Serialize;

use super::{ClipSource, Db, DraftState, Result};
use crate::tiktok::VideoStats;

/// The numbers of all videos posted from one clip file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileStats {
    pub file: String,
    pub views: i64,
    pub likes: i64,
    pub comments: i64,
    pub shares: i64,
}

/// A clip on TikTok with the views it got (#476), as an example for the selection.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PostedClip {
    pub title: String,
    pub hook: String,
    pub seconds: f64,
    pub views: i64,
    pub likes: i64,
}

/// A post collects most of its views in the first days: its numbers count from then on.
const MATURE_MS: i64 = 3 * 24 * 60 * 60 * 1000;

impl Db {
    /// Drafts whose videos are not known yet and that were not asked for since `before` (UTC
    /// milliseconds): the ones never asked first, then the ones waiting longest.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn tiktok_drafts_to_check(&self, before: i64, limit: u32) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT publish_id FROM tiktok_drafts d
             WHERE state != 'failed' AND checked_at <= ?1
               AND NOT EXISTS (SELECT 1 FROM tiktok_posts p WHERE p.publish_id = d.publish_id)
             ORDER BY checked_at, sent_at DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![before, limit], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Remember when a draft was asked for, also when TikTok did not know it.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn tiktok_draft_checked(&self, publish_id: &str, now: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE tiktok_drafts SET checked_at = ?2 WHERE publish_id = ?1",
            params![publish_id, now],
        )?;
        Ok(())
    }

    /// Store what TikTok reported for a draft: its state and the videos posted from it.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn tiktok_draft_posts(
        &self,
        publish_id: &str,
        state: DraftState,
        video_ids: &[String],
    ) -> Result<()> {
        self.set_tiktok_draft_state(publish_id, state)?;
        for id in video_ids {
            self.conn.execute(
                "INSERT OR IGNORE INTO tiktok_posts (video_id, publish_id, file)
                 SELECT ?2, publish_id, file FROM tiktok_drafts WHERE publish_id = ?1",
                params![publish_id, id],
            )?;
        }
        Ok(())
    }

    /// Videos whose numbers were not asked for since `before`, the ones waiting longest first.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn tiktok_posts_to_check(&self, before: i64, limit: u32) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT video_id FROM tiktok_posts WHERE checked_at <= ?1
             ORDER BY checked_at LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![before, limit], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Store the numbers TikTok gave for the videos `asked`. One that is missing in `found` was
    /// deleted or made private: its old numbers go.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn set_tiktok_stats(&self, asked: &[String], found: &[VideoStats], now: i64) -> Result<()> {
        for id in asked {
            let s = found.iter().find(|s| s.video_id == *id);
            self.conn.execute(
                "UPDATE tiktok_posts SET views = ?2, likes = ?3, comments = ?4, shares = ?5,
                 checked_at = ?6, posted_at = COALESCE(?7, posted_at) WHERE video_id = ?1",
                params![
                    id,
                    s.map(|s| s.views),
                    s.map(|s| s.likes),
                    s.map(|s| s.comments),
                    s.map(|s| s.shares),
                    now,
                    s.and_then(|s| s.posted_at)
                ],
            )?;
        }
        Ok(())
    }

    /// The known numbers per clip file.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn tiktok_stats(&self) -> Result<Vec<FileStats>> {
        let mut stmt = self.conn.prepare(
            "SELECT file, SUM(views), SUM(likes), SUM(comments), SUM(shares) FROM tiktok_posts
             WHERE views IS NOT NULL GROUP BY file ORDER BY file",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(FileStats {
                file: r.get(0)?,
                views: r.get(1)?,
                likes: r.get(2)?,
                comments: r.get(3)?,
                shares: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The clips of VODs and Twitch clips whose post was at least three days old when its numbers
    /// were taken. A clip posted in several versions counts with its best one.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn posted_clips(&self) -> Result<Vec<PostedClip>> {
        let mut stmt = self.conn.prepare(
            "SELECT file, views, likes FROM tiktok_posts
             WHERE views IS NOT NULL AND checked_at - posted_at >= ?1",
        )?;
        let rows = stmt.query_map([MATURE_MS], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
        let posts: Vec<(String, (i64, i64))> = rows.collect::<rusqlite::Result<_>>()?;
        let mut found = Vec::new();
        for clip in self.clips()? {
            if clip.source() == ClipSource::OwnVideo {
                continue; // not chosen by the selection
            }
            let files = clip.files();
            let best = posts
                .iter()
                .filter(|(file, _)| files.contains(file))
                .map(|(_, numbers)| *numbers)
                .max();
            if let Some((views, likes)) = best {
                found.push(PostedClip {
                    seconds: ((clip.end - clip.start) * 10.0).round() / 10.0,
                    title: clip.title,
                    hook: clip.hook,
                    views,
                    likes,
                });
            }
        }
        Ok(found)
    }

    /// Whether any draft was sent that TikTok did not refuse.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn has_tiktok_drafts(&self) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM tiktok_drafts WHERE state != 'failed')",
            [],
            |r| r.get(0),
        )?)
    }
}
