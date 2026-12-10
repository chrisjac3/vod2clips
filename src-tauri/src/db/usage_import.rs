//! Claude usage from the core's events and from the original pipeline's `logs/claude_usage.csv`.

use std::io::BufRead;

use chrono::{DateTime, LocalResult, NaiveDateTime, TimeZone};
use serde::Serialize;

use super::{Db, Result, TimeRange, UsageRow, UsageTotals};
use crate::protocol::{Envelope, Event};

impl UsageRow {
    /// The row for a `usage` event; `None` for other events or an unreadable timestamp.
    #[must_use]
    pub fn from_event(envelope: &Envelope, run_id: Option<i64>) -> Option<Self> {
        let Event::Usage {
            model,
            input,
            cache_write,
            cache_read,
            output,
            cost_usd,
            duration_s,
        } = &envelope.event
        else {
            return None;
        };
        let at = DateTime::parse_from_rfc3339(&envelope.ts)
            .ok()?
            .timestamp_millis();
        let int = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
        Some(Self {
            run_id,
            vod_id: envelope.vod.clone(),
            at,
            model: model.clone(),
            input: int(*input),
            cache_write: int(*cache_write),
            cache_read: int(*cache_read),
            output: int(*output),
            cost_usd: *cost_usd,
            duration_s: *duration_s,
        })
    }
}

/// The four figures of the usage display.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UsageSummary {
    /// `None` when no run is active.
    pub current_run: Option<UsageTotals>,
    pub last_5h: UsageTotals,
    pub today: UsageTotals,
    pub last_7_days: UsageTotals,
}

/// Outcome of a CSV import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ImportReport {
    pub imported: usize,
    /// Rows already in the database (an earlier import).
    pub duplicates: usize,
    /// Rows that could not be read.
    pub skipped: usize,
}

/// Column names of the original pipeline's CSV (`;`-separated, local time without zone).
const OLD_COLUMNS: [&str; 9] = [
    "zeit",
    "vod",
    "modell",
    "input",
    "cache_write",
    "cache_read",
    "output",
    "kosten_usd",
    "dauer_s",
];

impl Db {
    /// Current run, last 5 h, today and the last 7 days, as of `now` in its time zone.
    ///
    /// # Errors
    /// SQLite errors.
    pub fn usage_summary<Tz: TimeZone>(
        &self,
        now: &DateTime<Tz>,
        run_id: Option<i64>,
    ) -> Result<UsageSummary> {
        Ok(UsageSummary {
            current_run: run_id.map(|id| self.usage_of_run(id)).transpose()?,
            last_5h: self.usage_in(TimeRange::last_5h(now))?,
            today: self.usage_in(TimeRange::today(now))?,
            last_7_days: self.usage_in(TimeRange::last_7_days(now))?,
        })
    }

    /// Import `claude_usage.csv` of an existing installation. Times are read in `tz` (the zone the
    /// pipeline ran in). Rows that are already present are skipped, so importing twice is harmless.
    ///
    /// # Errors
    /// SQLite errors, an unreadable file, or a header that is not the old format.
    pub fn import_usage_csv<Tz: TimeZone>(
        &self,
        csv: impl BufRead,
        tz: &Tz,
    ) -> std::result::Result<ImportReport, String> {
        let mut lines = csv.lines();
        let header = lines
            .next()
            .transpose()
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
        let columns: Vec<&str> = header
            .trim_start_matches('\u{feff}')
            .trim()
            .split(';')
            .collect();
        let index = |name: &str| columns.iter().position(|c| c.trim() == name);
        let idx: Vec<usize> = OLD_COLUMNS
            .iter()
            .map(|c| {
                index(c).ok_or_else(|| format!("not a claude_usage.csv: column '{c}' missing"))
            })
            .collect::<std::result::Result<_, _>>()?;
        let mut report = ImportReport {
            imported: 0,
            duplicates: 0,
            skipped: 0,
        };
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        for line in lines {
            let line = line.map_err(|e| e.to_string())?;
            if line.trim().is_empty() {
                continue;
            }
            let fields: Vec<&str> = line.split(';').map(str::trim).collect();
            let Some(row) = parse_old_row(&fields, &idx, tz) else {
                report.skipped += 1;
                continue;
            };
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM usage WHERE at = ?1 AND model = ?2 AND input = ?3
                     AND output = ?4 AND COALESCE(vod_id, '') = COALESCE(?5, ''))",
                    rusqlite::params![row.at, row.model, row.input, row.output, row.vod_id],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            if exists {
                report.duplicates += 1;
            } else {
                self.insert_usage(&row).map_err(|e| e.to_string())?;
                report.imported += 1;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        tracing::info!(?report, "claude usage imported");
        Ok(report)
    }
}

fn parse_old_row<Tz: TimeZone>(fields: &[&str], idx: &[usize], tz: &Tz) -> Option<UsageRow> {
    let get = |i: usize| fields.get(idx[i]).copied();
    let local = NaiveDateTime::parse_from_str(get(0)?, "%Y-%m-%d %H:%M:%S").ok()?;
    let at = match tz.from_local_datetime(&local) {
        LocalResult::Single(t) | LocalResult::Ambiguous(t, _) => t.timestamp_millis(),
        // A wall time skipped by DST: the clock had already moved on by an hour.
        LocalResult::None => tz
            .from_local_datetime(&(local + chrono::Duration::hours(1)))
            .earliest()?
            .timestamp_millis(),
    };
    let int = |i: usize| get(i)?.parse::<i64>().ok();
    let float = |i: usize| get(i)?.replace(',', ".").parse::<f64>().ok();
    let vod = get(1).filter(|v| !v.is_empty()).map(str::to_owned);
    Some(UsageRow {
        run_id: None,
        vod_id: vod,
        at,
        model: get(2)?.to_owned(),
        input: int(3)?,
        cache_write: int(4)?,
        cache_read: int(5)?,
        output: int(6)?,
        cost_usd: float(7)?,
        duration_s: float(8)?,
    })
}
