//! Claude usage per call (replaces `logs/claude_usage.csv`) and its aggregation windows.

use chrono::{DateTime, Days, LocalResult, NaiveTime, TimeZone};
use rusqlite::params;
use serde::Serialize;

use super::{Db, Result};

/// One `usage` event of the core.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UsageRow {
    pub run_id: Option<i64>,
    pub vod_id: Option<String>,
    /// UTC milliseconds.
    pub at: i64,
    pub model: String,
    pub input: i64,
    pub cache_write: i64,
    pub cache_read: i64,
    pub output: i64,
    pub cost_usd: f64,
    pub duration_s: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct UsageTotals {
    pub calls: i64,
    pub input: i64,
    pub cache_write: i64,
    pub cache_read: i64,
    pub output: i64,
    pub cost_usd: f64,
    pub duration_s: f64,
}

/// Half-open interval `[from, to)` in UTC milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeRange {
    pub from: i64,
    pub to: i64,
}

impl TimeRange {
    /// The last five hours up to `now` (the Claude subscription's rolling window).
    #[must_use]
    pub fn last_5h<Tz: TimeZone>(now: &DateTime<Tz>) -> Self {
        let to = now.timestamp_millis();
        Self {
            from: to - 5 * 3_600_000,
            to: to + 1,
        }
    }

    /// Since local midnight of `now`'s day, in `now`'s time zone.
    #[must_use]
    pub fn today<Tz: TimeZone>(now: &DateTime<Tz>) -> Self {
        Self {
            from: local_midnight(now, 0),
            to: now.timestamp_millis() + 1,
        }
    }

    /// Today and the six local days before it.
    #[must_use]
    pub fn last_7_days<Tz: TimeZone>(now: &DateTime<Tz>) -> Self {
        Self {
            from: local_midnight(now, 6),
            to: now.timestamp_millis() + 1,
        }
    }
}

/// Start of the local day `days_back` days before `now`'s date. A midnight skipped by a DST
/// change counts from the first existing instant of that day.
fn local_midnight<Tz: TimeZone>(now: &DateTime<Tz>, days_back: u64) -> i64 {
    let tz = now.timezone();
    let date = now
        .date_naive()
        .checked_sub_days(Days::new(days_back))
        .expect("date in range");
    let mut time = NaiveTime::MIN;
    loop {
        match tz.from_local_datetime(&date.and_time(time)) {
            LocalResult::Single(t) => return t.timestamp_millis(),
            LocalResult::Ambiguous(first, _) => return first.timestamp_millis(),
            LocalResult::None => time += chrono::Duration::minutes(15),
        }
    }
}

const TOTALS: &str = "SELECT COUNT(*), COALESCE(SUM(input), 0), COALESCE(SUM(cache_write), 0),
    COALESCE(SUM(cache_read), 0), COALESCE(SUM(output), 0), COALESCE(SUM(cost_usd), 0),
    COALESCE(SUM(duration_s), 0) FROM usage";

fn totals_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<UsageTotals> {
    Ok(UsageTotals {
        calls: r.get(0)?,
        input: r.get(1)?,
        cache_write: r.get(2)?,
        cache_read: r.get(3)?,
        output: r.get(4)?,
        cost_usd: r.get(5)?,
        duration_s: r.get(6)?,
    })
}

impl Db {
    /// # Errors
    /// SQLite errors.
    pub fn insert_usage(&self, row: &UsageRow) -> Result<()> {
        self.conn.execute(
            "INSERT INTO usage (run_id, vod_id, at, model, input, cache_write, cache_read, output,
                                cost_usd, duration_s)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                row.run_id,
                row.vod_id,
                row.at,
                row.model,
                row.input,
                row.cache_write,
                row.cache_read,
                row.output,
                row.cost_usd,
                row.duration_s
            ],
        )?;
        Ok(())
    }

    /// Totals of all calls in `range`.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn usage_in(&self, range: TimeRange) -> Result<UsageTotals> {
        Ok(self.conn.query_row(
            &format!("{TOTALS} WHERE at >= ?1 AND at < ?2"),
            [range.from, range.to],
            totals_from_row,
        )?)
    }

    /// Totals of one run (the "current run" figure).
    ///
    /// # Errors
    /// SQLite errors.
    pub fn usage_of_run(&self, run_id: i64) -> Result<UsageTotals> {
        Ok(self.conn.query_row(
            &format!("{TOTALS} WHERE run_id = ?1"),
            [run_id],
            totals_from_row,
        )?)
    }
}
