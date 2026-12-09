use chrono::{TimeZone, Utc};
use chrono_tz::Europe::Berlin;

use super::*;

const T0: i64 = 1_765_000_000_000; // 2025-12-06, arbitrary fixed "now" in ms

fn usage(at: i64, run_id: Option<i64>, input: i64, cost: f64) -> UsageRow {
    UsageRow {
        run_id,
        vod_id: Some("123".into()),
        at,
        model: "sonnet".into(),
        input,
        cache_write: 100,
        cache_read: 10,
        output: 7,
        cost_usd: cost,
        duration_s: 1.5,
    }
}

#[test]
fn migrations_create_the_schema_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.db");
    {
        let db = Db::open(&path).unwrap();
        assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
        db.upsert_vod("1", "chan", "t", None, None, T0).unwrap();
    }
    let db = Db::open(&path).unwrap(); // re-open: no migration runs again, data stays
    assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
    assert!(db.vod("1").unwrap().is_some());
    let mode: String = db
        .conn
        .pragma_query_value(None, "journal_mode", |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
}

#[test]
fn newer_databases_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.db");
    Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    assert!(matches!(Db::open(&path), Err(DbError::TooNew(99))));
}

#[test]
fn vod_crud_keeps_status_across_metadata_updates() {
    let db = Db::open_in_memory().unwrap();
    db.upsert_vod("2", "chan", "older", Some(T0 - 86_400_000), Some(3600), T0)
        .unwrap();
    db.upsert_vod("3", "chan", "newer", Some(T0), Some(7200), T0)
        .unwrap();
    db.upsert_vod("9", "other", "x", Some(T0), None, T0)
        .unwrap();
    assert!(
        db.set_vod_status("2", VodStatus::Done, None, Some("C:/out/2"), T0 + 1)
            .unwrap()
    );
    assert!(
        !db.set_vod_status("404", VodStatus::Done, None, None, T0)
            .unwrap()
    );

    db.upsert_vod(
        "2",
        "chan",
        "renamed",
        Some(T0 - 86_400_000),
        Some(3600),
        T0 + 2,
    )
    .unwrap();
    let vod = db.vod("2").unwrap().unwrap();
    assert_eq!(
        (vod.title.as_str(), vod.status, vod.out_dir.as_deref()),
        ("renamed", VodStatus::Done, Some("C:/out/2"))
    );
    assert_eq!(vod.updated_at, T0 + 2);

    let ids: Vec<_> = db.vods("chan").unwrap().into_iter().map(|v| v.id).collect();
    assert_eq!(ids, ["3", "2"]);

    db.set_vod_status(
        "3",
        VodStatus::Error,
        Some("claude_unavailable"),
        None,
        T0 + 3,
    )
    .unwrap();
    let pending = db.pending_vods("chan").unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].error.as_deref(), Some("claude_unavailable"));
    db.set_vod_status("3", VodStatus::Done, None, None, T0 + 4)
        .unwrap();
    assert_eq!(
        db.vod("3").unwrap().unwrap().error,
        None,
        "error cleared once done"
    );
    assert_eq!(db.pending_vods("chan").unwrap(), Vec::<Vod>::new());
}

#[test]
fn status_is_checked_by_the_database() {
    let db = Db::open_in_memory().unwrap();
    db.upsert_vod("1", "chan", "t", None, None, T0).unwrap();
    let bad = db
        .conn
        .execute("UPDATE vods SET status = 'exploded' WHERE id = '1'", []);
    assert!(bad.is_err());
}

#[test]
fn runs_are_started_and_finished() {
    let db = Db::open_in_memory().unwrap();
    let first = db.start_run(T0).unwrap();
    let second = db.start_run(T0 + 10).unwrap();
    db.finish_run(first, T0 + 5, Some(0), "1 VOD(s), 10 clip(s)")
        .unwrap();
    let run = db.run(first).unwrap().unwrap();
    assert_eq!(
        (run.finished_at, run.exit_code, run.summary.as_deref()),
        (Some(T0 + 5), Some(0), Some("1 VOD(s), 10 clip(s)"))
    );
    assert_eq!(db.run(second).unwrap().unwrap().finished_at, None);
    let ids: Vec<_> = db
        .recent_runs(10)
        .unwrap()
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(ids, [second, first]);
}

#[test]
fn usage_totals_for_run_and_windows() {
    let db = Db::open_in_memory().unwrap();
    let run = db.start_run(T0).unwrap();
    let now = Utc.timestamp_millis_opt(T0).unwrap();
    let hour = 3_600_000;
    db.insert_usage(&usage(T0 - hour, Some(run), 1, 0.25))
        .unwrap(); // this run, 1 h ago
    db.insert_usage(&usage(T0, Some(run), 2, 0.25)).unwrap(); // this run, now
    db.insert_usage(&usage(T0 - 6 * hour, None, 4, 1.0))
        .unwrap(); // outside 5 h
    db.insert_usage(&usage(T0 - 3 * 24 * hour, None, 8, 2.0))
        .unwrap(); // 3 days ago
    db.insert_usage(&usage(T0 - 8 * 24 * hour, None, 16, 4.0))
        .unwrap(); // older than 7 days

    let current = db.usage_of_run(run).unwrap();
    assert_eq!(
        (current.calls, current.input, current.cache_write),
        (2, 3, 200)
    );
    assert!((current.cost_usd - 0.5).abs() < 1e-9);
    assert_eq!(db.usage_in(TimeRange::last_5h(&now)).unwrap().input, 3);
    assert_eq!(
        db.usage_in(TimeRange::last_7_days(&now)).unwrap().input,
        1 + 2 + 4 + 8
    );
    assert_eq!(db.usage_of_run(run + 1).unwrap(), UsageTotals::default());
}

#[test]
fn today_starts_at_local_midnight() {
    let db = Db::open_in_memory().unwrap();
    // 00:30 in Berlin (CET, UTC+1) is 23:30 UTC of the previous day.
    let now = Berlin.with_ymd_and_hms(2026, 12, 9, 0, 30, 0).unwrap();
    let before_midnight = Berlin
        .with_ymd_and_hms(2026, 12, 8, 23, 50, 0)
        .unwrap()
        .timestamp_millis();
    let after_midnight = Berlin
        .with_ymd_and_hms(2026, 12, 9, 0, 10, 0)
        .unwrap()
        .timestamp_millis();
    db.insert_usage(&usage(before_midnight, None, 1, 0.0))
        .unwrap();
    db.insert_usage(&usage(after_midnight, None, 2, 0.0))
        .unwrap();
    assert_eq!(db.usage_in(TimeRange::today(&now)).unwrap().input, 2);
    assert_eq!(
        TimeRange::today(&now).from,
        Utc.with_ymd_and_hms(2026, 12, 8, 23, 0, 0)
            .unwrap()
            .timestamp_millis()
    );
}

#[test]
fn windows_follow_daylight_saving_changes() {
    // 2026-03-29: Berlin skips 02:00–03:00, that day has 23 hours.
    let now = Berlin.with_ymd_and_hms(2026, 3, 29, 12, 0, 0).unwrap();
    let today = TimeRange::today(&now);
    assert_eq!(
        today.from,
        Utc.with_ymd_and_hms(2026, 3, 28, 23, 0, 0)
            .unwrap()
            .timestamp_millis()
    );
    // Seven local days back crosses the change: midnight of 23 March is still UTC+1.
    let week = TimeRange::last_7_days(&now);
    assert_eq!(
        week.from,
        Utc.with_ymd_and_hms(2026, 3, 22, 23, 0, 0)
            .unwrap()
            .timestamp_millis()
    );
    // 2026-10-25: 03:00 back to 02:00; the next day's midnight is UTC+1 again.
    let autumn = Berlin.with_ymd_and_hms(2026, 10, 26, 8, 0, 0).unwrap();
    assert_eq!(
        TimeRange::today(&autumn).from,
        Utc.with_ymd_and_hms(2026, 10, 25, 23, 0, 0)
            .unwrap()
            .timestamp_millis()
    );
    assert_eq!(
        TimeRange::last_7_days(&autumn).from,
        Utc.with_ymd_and_hms(2026, 10, 19, 22, 0, 0)
            .unwrap()
            .timestamp_millis()
    );
    // A zone whose midnight does not exist on DST day (America/Santiago skips 00:00 in September).
    let santiago = chrono_tz::America::Santiago
        .with_ymd_and_hms(2026, 9, 6, 12, 0, 0)
        .unwrap();
    let start = TimeRange::today(&santiago).from;
    let local = chrono_tz::America::Santiago
        .timestamp_millis_opt(start)
        .unwrap();
    assert_eq!(
        local.format("%Y-%m-%d %H:%M").to_string(),
        "2026-09-06 01:00"
    );
}
