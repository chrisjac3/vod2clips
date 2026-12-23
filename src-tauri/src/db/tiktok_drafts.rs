//! Clip files sent to the user's TikTok inbox as drafts (#127). TikTok counts unposted drafts
//! (at most 5 in 24 hours), so the clip dialog shows that a file was sent and asks before sending
//! it again. One row per file, holding the latest draft.

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use super::{Db, Result};

/// Where a draft stands at TikTok, as last asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftState {
    Processing,
    InInbox,
    Posted,
    Failed,
}

impl DraftState {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Processing => "processing",
            Self::InInbox => "in_inbox",
            Self::Posted => "posted",
            Self::Failed => "failed",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "in_inbox" => Self::InInbox,
            "posted" => Self::Posted,
            "failed" => Self::Failed,
            _ => Self::Processing,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TikTokDraft {
    pub file: String,
    pub publish_id: String,
    pub state: DraftState,
    /// UTC milliseconds.
    pub sent_at: i64,
}

impl Db {
    /// Record that `file` was sent as the draft `publish_id`; replaces an earlier draft of it.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn tiktok_draft_sent(&self, file: &str, publish_id: &str, now: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO tiktok_drafts (file, publish_id, state, sent_at)
             VALUES (?1, ?2, 'processing', ?3)
             ON CONFLICT (file) DO UPDATE SET publish_id = ?2, state = 'processing', sent_at = ?3,
                 checked_at = 0",
            params![file, publish_id, now],
        )?;
        Ok(())
    }

    /// Store the state TikTok reported for `publish_id`. An id no longer on record is ignored.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn set_tiktok_draft_state(&self, publish_id: &str, state: DraftState) -> Result<()> {
        self.conn.execute(
            "UPDATE tiktok_drafts SET state = ?2 WHERE publish_id = ?1",
            params![publish_id, state.as_str()],
        )?;
        Ok(())
    }

    /// The latest draft of `file`, if it was ever sent.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn tiktok_draft(&self, file: &str) -> Result<Option<TikTokDraft>> {
        Ok(self
            .conn
            .query_row(
                "SELECT file, publish_id, state, sent_at FROM tiktok_drafts WHERE file = ?1",
                [file],
                |r| {
                    Ok(TikTokDraft {
                        file: r.get(0)?,
                        publish_id: r.get(1)?,
                        state: DraftState::parse(&r.get::<_, String>(2)?),
                        sent_at: r.get(3)?,
                    })
                },
            )
            .optional()?)
    }
}
