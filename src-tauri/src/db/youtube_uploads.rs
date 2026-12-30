//! Clip files uploaded to YouTube (#561), so that the clip dialog can link the video and asks
//! before uploading a file again. One row per file, holding the latest upload.

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use super::{Db, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct YouTubeUpload {
    pub file: String,
    pub video_id: String,
    /// `private`, `unlisted` or `public`, as chosen for the upload.
    pub privacy: String,
    /// UTC milliseconds.
    pub sent_at: i64,
}

impl Db {
    /// Record an upload; replaces an earlier one of the same file.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn youtube_uploaded(&self, upload: &YouTubeUpload) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO youtube_uploads (file, video_id, privacy, sent_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![upload.file, upload.video_id, upload.privacy, upload.sent_at],
        )?;
        Ok(())
    }

    /// The latest upload of `file`, if there was one.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn youtube_upload(&self, file: &str) -> Result<Option<YouTubeUpload>> {
        Ok(self
            .conn
            .query_row(
                "SELECT file, video_id, privacy, sent_at FROM youtube_uploads WHERE file = ?1",
                [file],
                |r| {
                    Ok(YouTubeUpload {
                        file: r.get(0)?,
                        video_id: r.get(1)?,
                        privacy: r.get(2)?,
                        sent_at: r.get(3)?,
                    })
                },
            )
            .optional()?)
    }
}
