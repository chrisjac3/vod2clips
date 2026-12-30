//! State database (ADR 0004): `%LOCALAPPDATA%\VOD2Clips\state.db`, SQLite in WAL mode, schema
//! migrations via `PRAGMA user_version`. Times are stored as UTC milliseconds since the epoch.

mod clips;
mod tiktok_drafts;
mod tiktok_posts;
mod twitch_clips;
mod usage;
mod usage_import;
mod youtube_uploads;

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

pub use clips::{Clip, ClipSource, OWN_VIDEO_PREFIX};
pub use tiktok_drafts::{DraftState, TikTokDraft};
pub use tiktok_posts::{FileStats, PostedClip};
pub use twitch_clips::{
    TWITCH_CLIP_PREFIX, TwitchClip, TwitchClipInfo, TwitchMoment, twitch_clip_slug,
};
pub use usage::{TimeRange, UsageRow, UsageTotals};
pub use usage_import::{ImportReport, UsageSummary};
pub use youtube_uploads::YouTubeUpload;

/// Schema steps; index `i` upgrades from `user_version` i to i + 1.
const MIGRATIONS: &[&str] = &[
    // 0 → 1
    "CREATE TABLE vods (
        id          TEXT PRIMARY KEY,
        channel     TEXT NOT NULL,
        title       TEXT NOT NULL DEFAULT '',
        created_at  INTEGER,
        duration_s  INTEGER,
        status      TEXT NOT NULL DEFAULT 'open'
                    CHECK (status IN ('open', 'queued', 'running', 'done', 'error')),
        error       TEXT,
        out_dir     TEXT,
        updated_at  INTEGER NOT NULL
    );
    CREATE INDEX vods_channel_created ON vods (channel, created_at DESC);
    CREATE TABLE runs (
        id          INTEGER PRIMARY KEY AUTOINCREMENT,
        started_at  INTEGER NOT NULL,
        finished_at INTEGER,
        exit_code   INTEGER,
        summary     TEXT
    );
    CREATE TABLE usage (
        id          INTEGER PRIMARY KEY AUTOINCREMENT,
        run_id      INTEGER REFERENCES runs (id) ON DELETE SET NULL,
        vod_id      TEXT,
        at          INTEGER NOT NULL,
        model       TEXT NOT NULL,
        input       INTEGER NOT NULL DEFAULT 0,
        cache_write INTEGER NOT NULL DEFAULT 0,
        cache_read  INTEGER NOT NULL DEFAULT 0,
        output      INTEGER NOT NULL DEFAULT 0,
        cost_usd    REAL NOT NULL DEFAULT 0,
        duration_s  REAL NOT NULL DEFAULT 0
    );
    CREATE INDEX usage_at ON usage (at);
    CREATE INDEX usage_run ON usage (run_id);",
    // 1 → 2
    "CREATE TABLE clips (
        vod_id      TEXT NOT NULL,
        idx         INTEGER NOT NULL,
        title       TEXT NOT NULL DEFAULT '',
        hook        TEXT NOT NULL DEFAULT '',
        caption     TEXT NOT NULL DEFAULT '',
        start_s     REAL NOT NULL,
        end_s       REAL NOT NULL,
        clean_file  TEXT,
        music_file  TEXT,
        created_at  INTEGER NOT NULL,
        PRIMARY KEY (vod_id, idx)
    );
    CREATE INDEX clips_created ON clips (created_at DESC);",
    // 2 → 3: status `review` (#33). SQLite cannot change a CHECK, so the table is copied.
    "CREATE TABLE vods_new (
        id          TEXT PRIMARY KEY,
        channel     TEXT NOT NULL,
        title       TEXT NOT NULL DEFAULT '',
        created_at  INTEGER,
        duration_s  INTEGER,
        status      TEXT NOT NULL DEFAULT 'open'
                    CHECK (status IN ('open', 'queued', 'running', 'review', 'done', 'error')),
        error       TEXT,
        out_dir     TEXT,
        updated_at  INTEGER NOT NULL
    );
    INSERT INTO vods_new SELECT id, channel, title, created_at, duration_s, status, error, out_dir,
        updated_at FROM vods;
    DROP TABLE vods;
    ALTER TABLE vods_new RENAME TO vods;
    CREATE INDEX vods_channel_created ON vods (channel, created_at DESC);",
    // 3 → 4: the channel's Twitch clips (#136). Their rendered clips are in `clips` with
    // `vod_id = 'clip:<slug>'`.
    "CREATE TABLE twitch_clips (
        slug        TEXT PRIMARY KEY,
        channel     TEXT NOT NULL,
        title       TEXT NOT NULL DEFAULT '',
        created_at  INTEGER,
        duration_s  REAL,
        views       INTEGER NOT NULL DEFAULT 0,
        thumbnail   TEXT,
        status      TEXT NOT NULL DEFAULT 'open'
                    CHECK (status IN ('open', 'queued', 'running', 'done', 'error')),
        error       TEXT,
        out_dir     TEXT,
        updated_at  INTEGER NOT NULL
    );
    CREATE INDEX twitch_clips_channel_created ON twitch_clips (channel, created_at DESC);",
    // 4 → 5: clip files sent to the TikTok inbox as drafts (#127), so they are not sent twice
    // by accident. One row per file: the latest draft.
    "CREATE TABLE tiktok_drafts (
        file        TEXT PRIMARY KEY,
        publish_id  TEXT NOT NULL,
        state       TEXT NOT NULL DEFAULT 'processing'
                    CHECK (state IN ('processing', 'in_inbox', 'posted', 'failed')),
        sent_at     INTEGER NOT NULL
    );
    CREATE INDEX tiktok_drafts_publish_id ON tiktok_drafts (publish_id);",
    // 5 → 6: where a Twitch clip lies in its VOD (#328); asked once, as Twitch forgets it with
    // the VOD.
    "ALTER TABLE twitch_clips ADD COLUMN vod_id TEXT;
    ALTER TABLE twitch_clips ADD COLUMN vod_offset INTEGER;",
    // 6 → 7: public TikTok videos made from the drafts and their numbers (#325); no numbers: not
    // asked yet, deleted or private. `checked_at`: when TikTok was last asked, 0 for never.
    "ALTER TABLE tiktok_drafts ADD COLUMN checked_at INTEGER NOT NULL DEFAULT 0;
    CREATE TABLE tiktok_posts (
        video_id   TEXT PRIMARY KEY,
        publish_id TEXT NOT NULL,
        file       TEXT NOT NULL,
        views      INTEGER,
        likes      INTEGER,
        comments   INTEGER,
        shares     INTEGER,
        checked_at INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX tiktok_posts_publish_id ON tiktok_posts (publish_id);",
    // 7 → 8: when a video was posted (#476), so that only numbers of old enough posts are compared.
    "ALTER TABLE tiktok_posts ADD COLUMN posted_at INTEGER;",
    // 8 → 9: clips the user marked as posted or not posted by hand (#477); this wins over what
    // TikTok reported. A table of its own, as rendering a clip again replaces its row.
    "CREATE TABLE clip_posted (
        vod_id TEXT NOT NULL,
        idx    INTEGER NOT NULL,
        posted INTEGER NOT NULL,
        PRIMARY KEY (vod_id, idx)
    );",
    // 9 → 10: clip files uploaded to YouTube (#561). One row per file: the latest upload.
    "CREATE TABLE youtube_uploads (
        file      TEXT PRIMARY KEY,
        video_id  TEXT NOT NULL,
        privacy   TEXT NOT NULL CHECK (privacy IN ('private', 'unlisted', 'public')),
        sent_at   INTEGER NOT NULL
    );",
];

/// Current schema version.
pub const SCHEMA_VERSION: u32 = 10;

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("state database: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("state database was created by a newer version (schema {0})")]
    TooNew(u32),
}

pub type Result<T> = std::result::Result<T, DbError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VodStatus {
    Open,
    Queued,
    Running,
    /// The selection is ready and waits for the review before rendering (#33).
    Review,
    Done,
    Error,
}

impl VodStatus {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Review => "review",
            Self::Done => "done",
            Self::Error => "error",
        }
    }

    pub(crate) fn parse(value: &str) -> Self {
        match value {
            "queued" => Self::Queued,
            "running" => Self::Running,
            "review" => Self::Review,
            "done" => Self::Done,
            "error" => Self::Error,
            _ => Self::Open,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Vod {
    pub id: String,
    pub channel: String,
    pub title: String,
    /// Stream start, UTC milliseconds.
    pub created_at: Option<i64>,
    pub duration_s: Option<i64>,
    pub status: VodStatus,
    pub error: Option<String>,
    pub out_dir: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Run {
    pub id: i64,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub exit_code: Option<i32>,
    pub summary: Option<String>,
}

pub struct Db {
    conn: Connection,
}

impl Db {
    /// Open (or create) the database and bring its schema up to date.
    ///
    /// # Errors
    /// SQLite errors, or [`DbError::TooNew`] for a database from a newer app.
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    /// In-memory database (tests, previews).
    ///
    /// # Errors
    /// SQLite errors.
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let mut db = Self { conn };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&mut self) -> Result<()> {
        let version: u32 = self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(DbError::TooNew(version));
        }
        for (to, sql) in (1..).zip(MIGRATIONS).skip(version as usize) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", to)?;
            tx.commit()?;
            tracing::info!(to, "state database migrated");
        }
        Ok(())
    }

    /// Schema version stored in the database.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn schema_version(&self) -> Result<u32> {
        Ok(self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?)
    }

    /// Insert a VOD or update its metadata; status, error and output folder are kept, and a known
    /// start or duration when it is not reported this time.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn upsert_vod(
        &self,
        id: &str,
        channel: &str,
        title: &str,
        created_at: Option<i64>,
        duration_s: Option<i64>,
        now: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO vods (id, channel, title, created_at, duration_s, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (id) DO UPDATE SET channel = ?2, title = ?3,
                 created_at = COALESCE(?4, created_at), duration_s = COALESCE(?5, duration_s),
                 updated_at = ?6",
            params![id, channel, title, created_at, duration_s, now],
        )?;
        Ok(())
    }

    /// Set the processing status; `error` and `out_dir` replace the previous values.
    ///
    /// # Errors
    /// SQLite errors. Returns `false` if the VOD is unknown.
    pub fn set_vod_status(
        &self,
        id: &str,
        status: VodStatus,
        error: Option<&str>,
        out_dir: Option<&str>,
        now: i64,
    ) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE vods SET status = ?2, error = ?3, out_dir = COALESCE(?4, out_dir), updated_at = ?5
             WHERE id = ?1",
            params![id, status.as_str(), error, out_dir, now],
        )?;
        Ok(changed == 1)
    }

    /// Like [`Db::set_vod_status`], for a job after which the VOD keeps its status.
    ///
    /// # Errors
    /// SQLite errors. Returns `false` if the VOD is unknown.
    pub fn set_vod_error(
        &self,
        id: &str,
        error: Option<&str>,
        out_dir: Option<&str>,
        now: i64,
    ) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE vods SET error = ?2, out_dir = COALESCE(?3, out_dir), updated_at = ?4
             WHERE id = ?1",
            params![id, error, out_dir, now],
        )?;
        Ok(changed == 1)
    }

    /// # Errors
    /// SQLite errors.
    pub fn vod(&self, id: &str) -> Result<Option<Vod>> {
        Ok(self
            .conn
            .query_row(&format!("{VOD_SELECT} WHERE id = ?1"), [id], vod_from_row)
            .optional()?)
    }

    /// VODs of a channel, newest stream first.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn vods(&self, channel: &str) -> Result<Vec<Vod>> {
        let mut stmt = self.conn.prepare(&format!(
            "{VOD_SELECT} WHERE channel = ?1 ORDER BY created_at DESC, id DESC"
        ))?;
        let rows = stmt.query_map([channel], vod_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// VODs that a queue still has to process (`open` or `error`), oldest first.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn pending_vods(&self, channel: &str) -> Result<Vec<Vod>> {
        let mut stmt = self.conn.prepare(&format!(
            "{VOD_SELECT} WHERE channel = ?1 AND status IN ('open', 'error') ORDER BY created_at, id"
        ))?;
        let rows = stmt.query_map([channel], vod_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// After a restart: VODs and Twitch clips left `queued` or `running` go back to `open`.
    /// Returns how many.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn reset_unfinished(&self, now: i64) -> Result<usize> {
        let vods = self.conn.execute(
            "UPDATE vods SET status = 'open', updated_at = ?1 WHERE status IN ('queued', 'running')",
            [now],
        )?;
        let clips = self.conn.execute(
            "UPDATE twitch_clips SET status = 'open', updated_at = ?1
             WHERE status IN ('queued', 'running')",
            [now],
        )?;
        Ok(vods + clips)
    }

    /// # Errors
    /// SQLite errors.
    pub fn start_run(&self, now: i64) -> Result<i64> {
        self.conn
            .execute("INSERT INTO runs (started_at) VALUES (?1)", [now])?;
        Ok(self.conn.last_insert_rowid())
    }

    /// # Errors
    /// SQLite errors.
    pub fn finish_run(
        &self,
        id: i64,
        now: i64,
        exit_code: Option<i32>,
        summary: &str,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE runs SET finished_at = ?2, exit_code = ?3, summary = ?4 WHERE id = ?1",
            params![id, now, exit_code, summary],
        )?;
        Ok(())
    }

    /// # Errors
    /// SQLite errors.
    pub fn run(&self, id: i64) -> Result<Option<Run>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, started_at, finished_at, exit_code, summary FROM runs WHERE id = ?1",
                [id],
                |r| {
                    Ok(Run {
                        id: r.get(0)?,
                        started_at: r.get(1)?,
                        finished_at: r.get(2)?,
                        exit_code: r.get(3)?,
                        summary: r.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    /// After a restart: runs that never finished are closed as interrupted. Returns how many.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn close_unfinished_runs(&self, now: i64) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE runs SET finished_at = ?1, summary = 'interrupted' WHERE finished_at IS NULL",
            [now],
        )?)
    }

    /// The newest run that has not finished, if any.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn active_run(&self) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM runs WHERE finished_at IS NULL ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Most recent runs first.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn recent_runs(&self, limit: u32) -> Result<Vec<Run>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, started_at, finished_at, exit_code, summary FROM runs ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit], |r| {
            Ok(Run {
                id: r.get(0)?,
                started_at: r.get(1)?,
                finished_at: r.get(2)?,
                exit_code: r.get(3)?,
                summary: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

const VOD_SELECT: &str = "SELECT id, channel, title, created_at, duration_s, status, error, out_dir, updated_at FROM vods";

fn vod_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Vod> {
    Ok(Vod {
        id: r.get(0)?,
        channel: r.get(1)?,
        title: r.get(2)?,
        created_at: r.get(3)?,
        duration_s: r.get(4)?,
        status: VodStatus::parse(&r.get::<_, String>(5)?),
        error: r.get(6)?,
        out_dir: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

#[cfg(test)]
mod tests;
