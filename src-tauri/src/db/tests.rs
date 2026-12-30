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
fn version_2_databases_keep_their_vods_and_learn_the_review_status() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.db");
    {
        let conn = Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..2] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 2).unwrap();
        conn.execute(
            "INSERT INTO vods (id, channel, title, status, out_dir, updated_at)
             VALUES ('1', 'chan', 't', 'done', 'D:/out', 5)",
            [],
        )
        .unwrap();
    }
    let db = Db::open(&path).unwrap();
    assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
    let vod = db.vod("1").unwrap().unwrap();
    assert_eq!(vod.status, VodStatus::Done);
    assert_eq!(vod.out_dir.as_deref(), Some("D:/out"));
    assert!(
        db.set_vod_status("1", VodStatus::Review, None, None, T0)
            .unwrap()
    );
    assert_eq!(db.vod("1").unwrap().unwrap().status, VodStatus::Review);
    assert_eq!(db.vods("chan").unwrap().len(), 1);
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
    // Without a login Twitch does not always say when a VOD started
    db.upsert_vod("2", "chan", "renamed", None, None, T0 + 2)
        .unwrap();
    let vod = db.vod("2").unwrap().unwrap();
    assert_eq!(
        (vod.created_at, vod.duration_s),
        (Some(T0 - 86_400_000), Some(3600))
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

/// Same columns as the original pipeline's `logs/claude_usage.csv`, made-up values.
const OLD_CSV: &str =
    "\u{feff}zeit;vod;modell;input;cache_write;cache_read;output;kosten_usd;dauer_s
2026-12-08 17:35:08;1000000001;sonnet;2;99914;649;9297;0.4926949;60.6
2026-12-09 00:10:00;1000000002;sonnet;3;100334;649;12089;0.5222949;82.1
not a date;1;sonnet;1;1;1;1;0.1;1
2026-12-09 09:00:00;;opus;5;10;0;20;1,25;3.0

";

#[test]
fn old_csv_imports_once_in_local_time() {
    let db = Db::open_in_memory().unwrap();
    let report = db.import_usage_csv(OLD_CSV.as_bytes(), &Berlin).unwrap();
    assert_eq!(
        report,
        ImportReport {
            imported: 3,
            duplicates: 0,
            skipped: 1
        }
    );
    // Importing again adds nothing.
    let again = db.import_usage_csv(OLD_CSV.as_bytes(), &Berlin).unwrap();
    assert_eq!(
        again,
        ImportReport {
            imported: 0,
            duplicates: 3,
            skipped: 1
        }
    );

    // 17:35:08 in Berlin (CET) is 16:35:08 UTC.
    let first = Utc
        .with_ymd_and_hms(2026, 12, 8, 16, 35, 8)
        .unwrap()
        .timestamp_millis();
    let all = db
        .usage_in(TimeRange {
            from: 0,
            to: i64::MAX,
        })
        .unwrap();
    assert_eq!(
        (all.calls, all.input, all.cache_write, all.output),
        (3, 10, 200_258, 21_406)
    );
    assert!(
        (all.cost_usd - (0.492_694_9 + 0.522_294_9 + 1.25)).abs() < 1e-9,
        "decimal comma read"
    );
    assert_eq!(
        db.usage_in(TimeRange {
            from: first,
            to: first + 1
        })
        .unwrap()
        .calls,
        1
    );

    // "Today" on 9 December starts at local midnight: the 00:10 and 09:00 rows count, 17:35 does not.
    let now = Berlin.with_ymd_and_hms(2026, 12, 9, 12, 0, 0).unwrap();
    assert_eq!(db.usage_in(TimeRange::today(&now)).unwrap().calls, 2);
}

#[test]
fn old_csv_times_on_dst_days() {
    let db = Db::open_in_memory().unwrap();
    let csv = "zeit;vod;modell;input;cache_write;cache_read;output;kosten_usd;dauer_s
2026-03-29 02:30:00;1;sonnet;1;0;0;0;0;0
2026-10-25 02:30:00;2;sonnet;2;0;0;0;0;0
";
    assert_eq!(
        db.import_usage_csv(csv.as_bytes(), &Berlin)
            .unwrap()
            .imported,
        2
    );
    // 02:30 does not exist on 29 March (clocks jump to 03:00): read as 03:30 CEST = 01:30 UTC.
    let spring = Utc
        .with_ymd_and_hms(2026, 3, 29, 1, 30, 0)
        .unwrap()
        .timestamp_millis();
    assert_eq!(
        db.usage_in(TimeRange {
            from: spring,
            to: spring + 1
        })
        .unwrap()
        .input,
        1
    );
    // 02:30 happens twice on 25 October: the first one (CEST) = 00:30 UTC.
    let autumn = Utc
        .with_ymd_and_hms(2026, 10, 25, 0, 30, 0)
        .unwrap()
        .timestamp_millis();
    assert_eq!(
        db.usage_in(TimeRange {
            from: autumn,
            to: autumn + 1
        })
        .unwrap()
        .input,
        2
    );
}

#[test]
fn other_files_are_refused() {
    let db = Db::open_in_memory().unwrap();
    let err = db
        .import_usage_csv("a;b;c\n1;2;3\n".as_bytes(), &Berlin)
        .unwrap_err();
    assert!(err.contains("column 'zeit' missing"), "{err}");
}

#[test]
fn usage_events_become_rows_and_the_summary_covers_all_windows() {
    let db = Db::open_in_memory().unwrap();
    let run = db.start_run(T0).unwrap();
    let line = r#"{"v":1,"ts":"2026-12-08T23:30:00+00:00","vod":"77","type":"usage","model":"sonnet","input":2,"cache_write":100,"cache_read":10,"output":50,"cost_usd":0.5,"duration_s":12.5}"#;
    let envelope: crate::protocol::Envelope = serde_json::from_str(line).unwrap();
    let row = UsageRow::from_event(&envelope, Some(run)).unwrap();
    assert_eq!(
        (row.vod_id.as_deref(), row.at, row.output),
        (
            Some("77"),
            Utc.with_ymd_and_hms(2026, 12, 8, 23, 30, 0)
                .unwrap()
                .timestamp_millis(),
            50
        )
    );
    db.insert_usage(&row).unwrap();
    // An older call from yesterday afternoon (Berlin), outside 5 h and today.
    db.insert_usage(&usage(
        Utc.with_ymd_and_hms(2026, 12, 8, 14, 0, 0)
            .unwrap()
            .timestamp_millis(),
        None,
        1000,
        1.0,
    ))
    .unwrap();

    // 00:45 in Berlin on 9 December = 23:45 UTC on the 8th: the event at 00:30 local is today.
    let now = Berlin.with_ymd_and_hms(2026, 12, 9, 0, 45, 0).unwrap();
    let s = db.usage_summary(&now, Some(run)).unwrap();
    assert_eq!(s.current_run.unwrap().calls, 1);
    assert_eq!(
        (s.last_5h.calls, s.today.calls, s.last_7_days.calls),
        (1, 1, 2)
    );
    assert_eq!(db.usage_summary(&now, None).unwrap().current_run, None);

    let progress: crate::protocol::Envelope = serde_json::from_str(
        r#"{"v":1,"ts":"2026-12-08T23:30:00Z","type":"log","level":"info","msg":"x"}"#,
    )
    .unwrap();
    assert_eq!(UsageRow::from_event(&progress, None), None);
}

fn clip(vod: &str, index: u32, at: i64) -> Clip {
    Clip {
        vod_id: vod.into(),
        index,
        title: format!("Clip {index}"),
        hook: "Hook".into(),
        caption: "Caption #tag".into(),
        start: 10.0,
        end: 40.5,
        clean_file: Some(format!("D:/out/{vod}/ohne_musik/0{index}_clip.mp4")),
        music_file: None,
        created_at: at,
    }
}

#[test]
fn clips_are_listed_newest_vod_first_and_replaced_by_index() {
    let db = Db::open_in_memory().unwrap();
    db.upsert_vod("1", "c", "old stream", Some(1_000), Some(60), 1)
        .unwrap();
    db.upsert_vod("2", "c", "new stream", Some(2_000), Some(60), 1)
        .unwrap();
    db.upsert_clip(&clip("1", 1, 10)).unwrap();
    db.upsert_clip(&clip("2", 2, 20)).unwrap();
    db.upsert_clip(&clip("2", 1, 20)).unwrap();
    let order: Vec<_> = db
        .clips()
        .unwrap()
        .into_iter()
        .map(|c| (c.vod_id, c.index))
        .collect();
    assert_eq!(order, [("2".into(), 1), ("2".into(), 2), ("1".into(), 1)]);

    let mut again = clip("2", 1, 30);
    again.title = "Rendered again".into();
    again.music_file = Some("D:/out/2/mit_musik/01_clip.mp4".into());
    db.upsert_clip(&again).unwrap();
    let clips = db.clips().unwrap();
    assert_eq!(clips.len(), 3);
    assert_eq!(clips[0], again);
}

#[test]
fn a_caption_edited_during_the_run_is_not_overwritten() {
    let db = Db::open_in_memory().unwrap();
    let caption = |n: usize| db.clips().unwrap()[n].caption.clone();
    db.upsert_clip(&clip("1", 1, 10)).unwrap();
    db.upsert_clip(&clip("1", 2, 10)).unwrap();
    let before = db.captions("1").unwrap();
    db.set_clip_caption("1", 1, "Edited").unwrap();

    // The run read the old caption at its start
    let mut done = clip("1", 1, 20);
    done.title = "Rendered again".into();
    db.save_finished_clip(&done, &before).unwrap();
    assert_eq!(caption(0), "Edited");
    assert_eq!(db.clips().unwrap()[0].title, "Rendered again");

    // Without an edit the run's caption counts, e.g. of a new AI edit
    let mut other = clip("1", 2, 20);
    other.caption = "By the AI".into();
    db.save_finished_clip(&other, &before).unwrap();
    assert_eq!(caption(1), "By the AI");

    // Another passage under the same number is another clip
    (done.start, done.end) = (100.0, 130.0);
    done.caption = "New passage".into();
    db.save_finished_clip(&done, &before).unwrap();
    assert_eq!(caption(0), "New passage");
}

#[test]
fn a_streams_title_is_recognised_in_its_channel() {
    let db = Db::open_in_memory().unwrap();
    db.upsert_vod("1", "Chan", "Day 5  | Ranked !drops", None, None, 1)
        .unwrap();
    assert!(
        db.is_stream_title("chan", "day 5 | ranked !drops ")
            .unwrap()
    );
    assert!(!db.is_stream_title("chan", "Day 5").unwrap());
    assert!(
        !db.is_stream_title("other", "Day 5 | Ranked !drops")
            .unwrap()
    );
    db.upsert_vod("2", "chan", "", None, None, 1).unwrap();
    assert!(!db.is_stream_title("chan", "").unwrap());
}

#[test]
fn a_deleted_clip_leaves_the_others() {
    let db = Db::open_in_memory().unwrap();
    db.upsert_clip(&clip("2", 1, 20)).unwrap();
    db.upsert_clip(&clip("2", 2, 20)).unwrap();
    db.delete_clip("2", 1).unwrap();
    db.delete_clip("2", 9).unwrap(); // not there: no error
    let left: Vec<_> = db.clips().unwrap().into_iter().map(|c| c.index).collect();
    assert_eq!(left, [2]);
}

#[test]
fn clip_files_are_told_apart_by_folder() {
    let files = [
        r"D:\out\2026-12-10_1\ohne_musik\01_a.mp4".to_owned(),
        r"D:\out\2026-12-10_1\mit_musik\01_a.mp4".to_owned(),
    ];
    let (clean, music) = Clip::split_files(&files);
    assert_eq!(clean.as_deref(), Some(files[0].as_str()));
    assert_eq!(music.as_deref(), Some(files[1].as_str()));
    assert_eq!(
        Clip::split_files(&files[1..]),
        (None, Some(files[1].clone()))
    );
}

#[test]
fn a_clip_done_event_becomes_a_clip() {
    let envelope: crate::protocol::Envelope = serde_json::from_value(serde_json::json!({
        "v": 1,
        "ts": "2026-12-10T12:00:00Z",
        "type": "clip_done",
        "index": 3,
        "title": "Big play",
        "hook": "No way",
        "caption": "gg #twitch",
        "start": 100.0,
        "end": 130.0,
        "files": ["D:/out/x/ohne_musik/03_big.mp4", "D:/out/x/mit_musik/03_big.mp4"]
    }))
    .unwrap();
    let clip = Clip::from_event(&envelope, "77", 5).unwrap();
    assert_eq!(
        (clip.vod_id.as_str(), clip.index, clip.created_at),
        ("77", 3, 5)
    );
    assert_eq!(
        clip.music_file.as_deref(),
        Some("D:/out/x/mit_musik/03_big.mp4")
    );
    let progress: crate::protocol::Envelope = serde_json::from_value(serde_json::json!({
        "v": 1, "ts": "2026-12-10T12:00:00Z", "type": "progress", "stage": "render", "pct": 5.0
    }))
    .unwrap();
    assert_eq!(Clip::from_event(&progress, "77", 5), None);
}

fn twitch_clip_info(slug: &str, created_at: i64) -> TwitchClipInfo {
    TwitchClipInfo {
        slug: slug.into(),
        title: format!("Clip {slug}"),
        created_at: Some(created_at),
        duration_s: Some(30.0),
        views: 3,
        thumbnail: None,
    }
}

#[test]
fn version_3_databases_get_the_twitch_clips_table() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.db");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..3] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 3).unwrap();
        conn.execute(
            "INSERT INTO vods (id, channel, updated_at) VALUES ('9', 'c', 0)",
            [],
        )
        .unwrap();
    }
    let db = Db::open(&path).unwrap();
    assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
    assert!(db.vod("9").unwrap().is_some());
    db.upsert_twitch_clip("c", &twitch_clip_info("Ab-1", 5), 1)
        .unwrap();
    assert_eq!(db.twitch_clips("c").unwrap().len(), 1);
}

#[test]
fn only_twitch_clips_the_user_has_are_moments_of_a_vod() {
    let db = Db::open_in_memory().unwrap();
    for (slug, status) in [
        ("done", VodStatus::Done),
        ("queued", VodStatus::Queued),
        ("open", VodStatus::Open),
        ("deleted", VodStatus::Done),
    ] {
        db.upsert_twitch_clip("c", &twitch_clip_info(slug, 10), 1)
            .unwrap();
        db.set_twitch_clip_status(slug, status, None, None, 1)
            .unwrap();
    }
    db.conn
        .execute(
            "INSERT INTO clips (vod_id, idx, start_s, end_s, created_at)
             VALUES ('clip:done', 1, 0, 30, 1)",
            [],
        )
        .unwrap();
    let mut unplaced = db.unplaced_twitch_clips("c", 10, 100).unwrap();
    unplaced.sort();
    assert_eq!(unplaced, ["done", "queued"]);
    assert_eq!(db.unplaced_twitch_clips("c", 11, 100).unwrap(), [""; 0]);
    assert_eq!(db.unplaced_twitch_clips("other", 0, 100).unwrap(), [""; 0]);

    for (slug, offset) in [("done", 100), ("queued", 0), ("open", 50), ("deleted", 60)] {
        db.place_twitch_clip(slug, "9", offset).unwrap();
    }
    db.upsert_twitch_clip("c", &twitch_clip_info("done", 10), 2)
        .unwrap(); // a new listing keeps the place
    assert_eq!(db.unplaced_twitch_clips("c", 0, 100).unwrap(), [""; 0]);
    let found: Vec<_> = db
        .twitch_moments("9")
        .unwrap()
        .into_iter()
        .map(|m| (m.title, m.start, m.end))
        .collect();
    assert_eq!(
        found,
        [
            ("Clip queued".to_owned(), 0.0, 30.0),
            ("Clip done".to_owned(), 100.0, 130.0)
        ]
    );
    assert_eq!(db.twitch_moments("8").unwrap(), []);

    // Rendered again, but stopped or failed: the first version is still there
    for status in [VodStatus::Open, VodStatus::Error] {
        db.set_twitch_clip_status("done", status, None, None, 3)
            .unwrap();
        assert_eq!(db.twitch_moments("9").unwrap().len(), 2);
    }
}

#[test]
fn twitch_clips_keep_their_status_and_reset_after_a_restart() {
    let db = Db::open_in_memory().unwrap();
    db.upsert_twitch_clip("c", &twitch_clip_info("old", 1), 1)
        .unwrap();
    db.upsert_twitch_clip("c", &twitch_clip_info("new", 2), 1)
        .unwrap();
    assert!(
        db.set_twitch_clip_status("new", VodStatus::Running, None, None, 2)
            .unwrap()
    );
    assert!(
        !db.set_twitch_clip_status("gone", VodStatus::Done, None, None, 2)
            .unwrap()
    );
    db.set_twitch_clip_status("old", VodStatus::Done, None, Some("D:/out/old"), 2)
        .unwrap();
    db.upsert_twitch_clip("c", &twitch_clip_info("old", 1), 3)
        .unwrap();
    let old = db.twitch_clip("old").unwrap().unwrap();
    assert_eq!(
        old.status,
        VodStatus::Done,
        "a new listing keeps the status"
    );
    assert_eq!(old.out_dir.as_deref(), Some("D:/out/old"));

    assert_eq!(db.reset_unfinished(4).unwrap(), 1);
    let slugs: Vec<_> = db
        .twitch_clips("c")
        .unwrap()
        .into_iter()
        .map(|c| (c.slug, c.status))
        .collect();
    assert_eq!(
        slugs,
        [
            ("new".to_owned(), VodStatus::Open),
            ("old".to_owned(), VodStatus::Done)
        ]
    );
}

#[test]
fn twitch_clip_results_are_sorted_in_by_their_date() {
    let db = Db::open_in_memory().unwrap();
    db.upsert_vod("1", "c", "old stream", Some(1_000), Some(60), 1)
        .unwrap();
    db.upsert_vod("2", "c", "new stream", Some(3_000), Some(60), 1)
        .unwrap();
    db.upsert_twitch_clip("c", &twitch_clip_info("Ab", 2_000), 1)
        .unwrap();
    for vod in ["1", "2", "clip:Ab"] {
        db.upsert_clip(&clip(vod, 1, 10)).unwrap();
    }
    let clips = db.clips().unwrap();
    let order: Vec<_> = clips.iter().map(|c| c.vod_id.as_str()).collect();
    assert_eq!(order, ["2", "clip:Ab", "1"]);
    let sources: Vec<_> = clips.iter().map(Clip::source).collect();
    assert_eq!(
        sources,
        [ClipSource::Vod, ClipSource::TwitchClip, ClipSource::Vod]
    );
}

#[test]
fn a_twitch_clip_event_becomes_a_clip_of_that_twitch_clip() {
    let envelope: crate::protocol::Envelope = serde_json::from_value(serde_json::json!({
        "v": 1,
        "ts": "2026-12-11T14:00:20Z",
        "clip": "FunnyClipSlug-_Ab1",
        "type": "clip_done",
        "index": 1,
        "title": "Clip title",
        "hook": "",
        "caption": "",
        "start": 0,
        "end": 31,
        "files": ["C:\\Clips\\2026-12-11_clip_FunnyClipSlug-_Ab1\\ohne_musik\\01_Clip_title.mp4"]
    }))
    .unwrap();
    let clip = Clip::from_event(&envelope, "clip:other", 5).unwrap();
    assert_eq!(clip.vod_id, "clip:FunnyClipSlug-_Ab1");
    assert_eq!(clip.source(), ClipSource::TwitchClip);
    assert!(clip.clean_file.is_some());
}

#[test]
fn an_own_video_is_sorted_in_by_when_it_got_its_subtitles() {
    let db = Db::open_in_memory().unwrap();
    db.upsert_vod("1", "c", "old stream", Some(1_000), Some(60), 1)
        .unwrap();
    db.upsert_vod("2", "c", "new stream", Some(3_000), Some(60), 1)
        .unwrap();
    for (vod, at) in [("1", 10), ("2", 10), ("file:0123456789abcdef", 2_000)] {
        db.upsert_clip(&clip(vod, 1, at)).unwrap();
    }
    let clips = db.clips().unwrap();
    let order: Vec<_> = clips.iter().map(|c| c.vod_id.as_str()).collect();
    assert_eq!(order, ["2", "file:0123456789abcdef", "1"]);
    assert_eq!(clips[1].source(), ClipSource::OwnVideo);
}

mod tiktok_drafts {
    use super::*;
    use crate::db::{DraftState, TikTokDraft, YouTubeUpload};

    #[test]
    fn a_clip_is_posted_on_tiktok_or_by_hand() {
        let db = Db::open_in_memory().unwrap();
        for i in 1..=3 {
            db.upsert_clip(&clip("1", i, 0)).unwrap();
        }
        let marks = || db.posted_marks(&db.clips().unwrap()).unwrap();
        let first = &db.clips().unwrap()[0];
        let file = first.files()[0].clone();
        db.tiktok_draft_sent(&file, "p", 1).unwrap();
        assert_eq!(marks(), [false, false, false]); // only a draft so far
        db.tiktok_draft_posts("p", DraftState::Posted, &["9".into()])
            .unwrap();
        db.set_clip_posted("1", 2, true).unwrap();
        assert_eq!(marks(), [true, true, false]);
        db.set_clip_posted("1", 1, false).unwrap(); // the user's word wins
        assert_eq!(marks(), [false, true, false]);

        let mut second = clip("1", 2, 0); // rendered again: still the posted clip
        db.upsert_clip(&second).unwrap();
        assert!(marks()[1]);
        (second.start, second.end) = (second.end + 100.0, second.end + 130.0);
        db.upsert_clip(&second).unwrap(); // selected again: another clip
        assert!(!marks()[1]);
    }

    #[test]
    fn a_public_youtube_upload_counts_as_posted() {
        let db = Db::open_in_memory().unwrap();
        db.upsert_clip(&clip("1", 1, 0)).unwrap();
        let clips = db.clips().unwrap();
        let mut upload = YouTubeUpload {
            file: clips[0].files()[0].clone(),
            video_id: "v1".into(),
            privacy: "unlisted".into(),
            sent_at: 1,
        };
        assert_eq!(db.youtube_upload(&upload.file).unwrap(), None);
        db.youtube_uploaded(&upload).unwrap();
        assert_eq!(db.posted_marks(&clips).unwrap(), [false]);
        (upload.video_id, upload.privacy) = ("v2".into(), "public".into());
        db.youtube_uploaded(&upload).unwrap(); // the latest upload wins
        assert_eq!(db.youtube_upload(&upload.file).unwrap(), Some(upload));
        assert_eq!(db.posted_marks(&clips).unwrap(), [true]);
    }

    #[test]
    fn only_old_enough_posts_of_chosen_clips_are_examples() {
        const DAY: i64 = 24 * 60 * 60 * 1000;
        let db = Db::open_in_memory().unwrap();
        let clip = |vod: &str, index: u32| Clip {
            vod_id: vod.into(),
            index,
            title: format!("{vod}-{index}"),
            hook: "H".into(),
            caption: String::new(),
            start: 10.0,
            end: 40.04,
            clean_file: Some(format!("out/{vod}/ohne_musik/{index}.mp4")),
            music_file: Some(format!("out/{vod}/mit_musik/{index}.mp4")),
            created_at: 0,
        };
        let ai = clip("1", 1).ai_file().unwrap();
        let post = |file: &str, posted_at: Option<i64>, views: i64| {
            let id = format!("id {file}");
            db.tiktok_draft_sent(file, &id, 1).unwrap();
            db.tiktok_draft_posts(&id, DraftState::Posted, std::slice::from_ref(&id))
                .unwrap();
            let stats = crate::tiktok::VideoStats {
                video_id: id.clone(),
                views,
                likes: 1,
                comments: 0,
                shares: 0,
                posted_at,
            };
            db.set_tiktok_stats(&[id], &[stats], 10 * DAY).unwrap();
        };
        for c in [clip("1", 1), clip("1", 2), clip("1", 3), clip("file:a", 1)] {
            db.upsert_clip(&c).unwrap();
        }
        post("out/1/mit_musik/1.mp4", Some(DAY), 50);
        post(&ai.to_string_lossy(), Some(7 * DAY), 900);
        post("out/1/mit_musik/2.mp4", Some(8 * DAY), 700); // too new
        post("out/1/mit_musik/3.mp4", None, 700); // age unknown
        post("out/file:a/mit_musik/1.mp4", Some(DAY), 700); // not chosen by the selection
        let found = db.posted_clips().unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].title.as_str(), found[0].views), ("1-1", 900));
        assert!((found[0].seconds - 30.0).abs() < 1e-9);
    }

    #[test]
    fn version_4_databases_get_the_drafts_table_and_keep_their_clips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            for sql in &MIGRATIONS[..4] {
                conn.execute_batch(sql).unwrap();
            }
            conn.pragma_update(None, "user_version", 4).unwrap();
            conn.execute(
                "INSERT INTO vods (id, channel, updated_at) VALUES ('9', 'c', 0)",
                [],
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
        assert!(db.vod("9").unwrap().is_some());
        db.tiktok_draft_sent("a.mp4", "p1", 1).unwrap();
    }

    #[test]
    fn a_sent_file_is_remembered_with_its_latest_draft_and_state() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.tiktok_draft("a.mp4").unwrap(), None);

        db.tiktok_draft_sent("a.mp4", "p1", 10).unwrap();
        db.set_tiktok_draft_state("p1", DraftState::InInbox)
            .unwrap();
        db.set_tiktok_draft_state("unknown", DraftState::Failed)
            .unwrap();
        assert_eq!(
            db.tiktok_draft("a.mp4").unwrap(),
            Some(TikTokDraft {
                file: "a.mp4".to_owned(),
                publish_id: "p1".to_owned(),
                state: DraftState::InInbox,
                sent_at: 10,
            })
        );

        db.tiktok_draft_sent("a.mp4", "p2", 20).unwrap();
        let again = db.tiktok_draft("a.mp4").unwrap().unwrap();
        assert_eq!(
            (again.publish_id.as_str(), again.state, again.sent_at),
            ("p2", DraftState::Processing, 20)
        );
        // The old draft's late answer does not touch the new one.
        db.set_tiktok_draft_state("p1", DraftState::Failed).unwrap();
        assert_eq!(
            db.tiktok_draft("a.mp4").unwrap().unwrap().state,
            DraftState::Processing
        );
    }
}
