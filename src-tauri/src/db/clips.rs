//! Finished clips, one row per `clip_done` event of the core. Rendering a VOD again replaces its
//! rows by index. A clip made from a Twitch clip (#136) has `vod_id = "clip:<slug>"`, a finished
//! video that only got subtitles (#230) `vod_id = "file:<id>"`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension as _, params};
use serde::Serialize;

use super::{Db, Result, TWITCH_CLIP_PREFIX, twitch_clip_slug};

/// Prefix of a finished video's id (#230) in the queue and in the `clips` table.
pub const OWN_VIDEO_PREFIX: &str = "file:";
use crate::protocol::{Envelope, Event};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Clip {
    pub vod_id: String,
    /// 1-based position in the VOD's selection; also the file name prefix (`01_…`).
    pub index: u32,
    pub title: String,
    /// The overlay text shown at the start of the clip.
    pub hook: String,
    pub caption: String,
    /// Position in the VOD, seconds.
    pub start: f64,
    pub end: f64,
    /// The version without music (`ohne_musik`), if rendered.
    pub clean_file: Option<String>,
    /// The version with music and effects (`mit_musik`), if rendered.
    pub music_file: Option<String>,
    /// UTC milliseconds.
    pub created_at: i64,
}

/// What a clip was made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipSource {
    /// A highlight of a past broadcast.
    Vod,
    /// One of the channel's Twitch clips (#136).
    TwitchClip,
    /// A finished video of the user's that only got subtitles (#230).
    OwnVideo,
}

impl Clip {
    #[must_use]
    pub fn source(&self) -> ClipSource {
        if twitch_clip_slug(&self.vod_id).is_some() {
            ClipSource::TwitchClip
        } else if self.vod_id.starts_with(OWN_VIDEO_PREFIX) {
            ClipSource::OwnVideo
        } else {
            ClipSource::Vod
        }
    }

    /// The clip of a `clip_done` event; `vod_id` is used when the event names neither a VOD nor a
    /// Twitch clip.
    #[must_use]
    pub fn from_event(envelope: &Envelope, vod_id: &str, now: i64) -> Option<Self> {
        let Event::ClipDone {
            index,
            title,
            hook,
            caption,
            start,
            end,
            files,
        } = &envelope.event
        else {
            return None;
        };
        let (clean_file, music_file) = Self::split_files(files);
        Some(Self {
            vod_id: match (&envelope.vod, &envelope.clip) {
                (Some(vod), _) => vod.clone(),
                (None, Some(slug)) => format!("{TWITCH_CLIP_PREFIX}{slug}"),
                (None, None) => vod_id.to_owned(),
            },
            index: *index,
            title: title.clone(),
            hook: hook.clone(),
            caption: caption.clone(),
            start: *start,
            end: *end,
            clean_file,
            music_file,
            created_at: now,
        })
    }

    /// Where the AI's edit of the clip lies, if there is one (`ai_cut.FOLDER` in the core):
    /// `<VOD folder>\ki_schnitt\<clip name>.mp4`.
    #[must_use]
    pub fn ai_file(&self) -> Option<PathBuf> {
        let file = Path::new(self.clean_file.as_ref().or(self.music_file.as_ref())?);
        let folder = file.parent()?.parent()?.join("ki_schnitt");
        Some(folder.join(file.file_name()?))
    }

    /// Every file the clip may have been posted from.
    #[must_use]
    pub fn files(&self) -> Vec<String> {
        let ai = self.ai_file().map(|f| f.to_string_lossy().into_owned());
        let own = [self.clean_file.clone(), self.music_file.clone(), ai];
        own.into_iter().flatten().collect()
    }

    /// The two files of a `clip_done` event, told apart by their folder.
    #[must_use]
    pub fn split_files(files: &[String]) -> (Option<String>, Option<String>) {
        // Split by hand: the core reports Windows paths, which `Path` only parses on Windows.
        let in_dir = |dir: &str| {
            files
                .iter()
                .find(|f| f.rsplit(['/', '\\']).nth(1) == Some(dir))
                .cloned()
        };
        (in_dir("ohne_musik"), in_dir("mit_musik"))
    }
}

impl Db {
    /// Save a finished clip; a clip with the same VOD and index is replaced.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn upsert_clip(&self, clip: &Clip) -> Result<()> {
        // Another passage under the same number (selected again) is another clip: not posted yet
        self.conn.execute(
            "DELETE FROM clip_posted WHERE vod_id = ?1 AND idx = ?2 AND EXISTS (
                 SELECT 1 FROM clips WHERE vod_id = ?1 AND idx = ?2
                 AND (end_s <= ?3 OR start_s >= ?4))",
            params![clip.vod_id, clip.index, clip.start, clip.end],
        )?;
        self.conn.execute(
            "INSERT OR REPLACE INTO clips
                 (vod_id, idx, title, hook, caption, start_s, end_s, clean_file, music_file,
                  created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                clip.vod_id,
                clip.index,
                clip.title,
                clip.hook,
                clip.caption,
                clip.start,
                clip.end,
                clip.clean_file,
                clip.music_file,
                clip.created_at
            ],
        )?;
        Ok(())
    }

    /// The captions of a VOD's clips by index, for [`Db::save_finished_clip`].
    ///
    /// # Errors
    /// SQLite errors.
    pub fn captions(&self, vod_id: &str) -> Result<HashMap<u32, String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT idx, caption FROM clips WHERE vod_id = ?1")?;
        let rows = stmt.query_map([vod_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Save a clip that a run finished. The run read the caption at its start: one that was edited
    /// since then (it differs from `before`, the captions at that time) stays (#496), unless the
    /// clip is another passage now.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn save_finished_clip(&self, clip: &Clip, before: &HashMap<u32, String>) -> Result<()> {
        let stored: Option<String> = self
            .conn
            .query_row(
                "SELECT caption FROM clips
                 WHERE vod_id = ?1 AND idx = ?2 AND end_s > ?3 AND start_s < ?4",
                params![clip.vod_id, clip.index, clip.start, clip.end],
                |r| r.get(0),
            )
            .optional()?;
        match (stored, before.get(&clip.index)) {
            (Some(caption), Some(old)) if caption != *old => self.upsert_clip(&Clip {
                caption,
                ..clip.clone()
            }),
            _ => self.upsert_clip(clip),
        }
    }

    /// Remove a clip from the gallery (#329); its files are the caller's job.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn delete_clip(&self, vod_id: &str, index: u32) -> Result<()> {
        self.conn.execute(
            "DELETE FROM clips WHERE vod_id = ?1 AND idx = ?2",
            params![vod_id, index],
        )?;
        self.conn.execute(
            "DELETE FROM clip_posted WHERE vod_id = ?1 AND idx = ?2",
            params![vod_id, index],
        )?;
        Ok(())
    }

    /// Change a clip's caption (#478).
    ///
    /// # Errors
    /// SQLite errors.
    pub fn set_clip_caption(&self, vod_id: &str, index: u32, caption: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE clips SET caption = ?3 WHERE vod_id = ?1 AND idx = ?2",
            params![vod_id, index, caption],
        )?;
        Ok(())
    }

    /// Mark a clip as posted or not posted by hand (#477).
    ///
    /// # Errors
    /// SQLite errors.
    pub fn set_clip_posted(&self, vod_id: &str, index: u32, posted: bool) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO clip_posted (vod_id, idx, posted) VALUES (?1, ?2, ?3)",
            params![vod_id, index, posted],
        )?;
        Ok(())
    }

    /// Whether each of `clips` was posted: the user's own mark, else whether TikTok reported a
    /// public video for one of its files or one was uploaded to YouTube as public.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn posted_marks(&self, clips: &[Clip]) -> Result<Vec<bool>> {
        let mut stmt = self
            .conn
            .prepare("SELECT vod_id, idx, posted FROM clip_posted")?;
        let marks = stmt
            .query_map([], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))?
            .collect::<rusqlite::Result<HashMap<(String, u32), bool>>>()?;
        let mut stmt = self.conn.prepare(
            "SELECT file FROM tiktok_posts
             UNION SELECT file FROM youtube_uploads WHERE privacy = 'public'",
        )?;
        let online = stmt
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<HashSet<String>>>()?;
        Ok(clips
            .iter()
            .map(|c| {
                let mark = marks.get(&(c.vod_id.clone(), c.index)).copied();
                mark.unwrap_or_else(|| c.files().iter().any(|f| online.contains(f)))
            })
            .collect())
    }

    /// Title of every known VOD by its id.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn vod_titles(&self) -> Result<HashMap<String, String>> {
        let mut stmt = self.conn.prepare("SELECT id, title FROM vods")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Clips, newest VOD or Twitch clip first and in their order within a VOD; an own video counts
    /// from when it got its subtitles.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn clips(&self) -> Result<Vec<Clip>> {
        let mut stmt = self.conn.prepare(
            "SELECT c.vod_id, c.idx, c.title, c.hook, c.caption, c.start_s, c.end_s,
                    c.clean_file, c.music_file, c.created_at
             FROM clips c
             LEFT JOIN vods v ON v.id = c.vod_id
             LEFT JOIN twitch_clips t ON 'clip:' || t.slug = c.vod_id
             ORDER BY COALESCE(v.created_at, t.created_at, c.created_at) DESC, c.vod_id DESC, c.idx",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Clip {
                vod_id: r.get(0)?,
                index: r.get(1)?,
                title: r.get(2)?,
                hook: r.get(3)?,
                caption: r.get(4)?,
                start: r.get(5)?,
                end: r.get(6)?,
                clean_file: r.get(7)?,
                music_file: r.get(8)?,
                created_at: r.get(9)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
}
