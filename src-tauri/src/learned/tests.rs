use serde_json::json;

use super::*;

fn clip(title: &str, start: f64, end: f64, discarded: bool) -> ReviewClip {
    serde_json::from_value(json!({
        "start": start, "end": end, "title": title, "hook": "HOOK", "caption": "",
        "music": "", "sfx": [], "words": [], "discarded": discarded,
    }))
    .unwrap()
}

#[test]
fn a_review_save_replaces_the_vods_decisions() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(load(dir.path()), []);
    record(
        dir.path(),
        "1",
        &[clip("a", 0.0, 30.0, false), clip("b", 40.0, 52.5, true)],
        10,
    )
    .unwrap();
    record(dir.path(), "2", &[clip("c", 0.0, 20.0, false)], 20).unwrap();
    // saved again: the old decisions of VOD 1 are replaced, not added
    record(
        dir.path(),
        "1",
        &[clip("a", 0.0, 30.0, true), clip("b", 40.0, 52.5, true)],
        30,
    )
    .unwrap();
    let all = load(dir.path());
    let seen: Vec<_> = all
        .iter()
        .map(|d| (d.title.as_str(), d.kept, d.at))
        .collect();
    assert_eq!(seen, [("c", true, 20), ("a", false, 30), ("b", false, 30)]);
    assert!((all[2].seconds - 12.5).abs() < 1e-9);
}

#[test]
fn a_duplicate_is_no_decision_until_the_user_takes_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut clips = [clip("a", 0.0, 30.0, true), clip("b", 40.0, 60.0, false)];
    clips[0].duplicate = Some(true);
    record(dir.path(), "1", &clips, 1).unwrap();
    let all = load(dir.path());
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].index, all[0].title.as_str()), (2, "b"));

    clips[0].duplicate = Some(false); // taken back, then discarded by hand
    record(dir.path(), "1", &clips, 2).unwrap();
    assert_eq!(load(dir.path()).len(), 2);
}

#[test]
fn only_the_newest_decisions_are_kept_and_forget_removes_them() {
    let dir = tempfile::tempdir().unwrap();
    for vod in 0..120 {
        let clips = [clip("x", 0.0, 10.0, false), clip("y", 20.0, 30.0, true)];
        record(dir.path(), &vod.to_string(), &clips, vod).unwrap();
    }
    let all = load(dir.path());
    assert_eq!(all.len(), MAX);
    assert_eq!(all[0].vod_id, "20");
    forget(dir.path()).unwrap();
    forget(dir.path()).unwrap(); // nothing left: no error
    assert_eq!(load(dir.path()), []);
}

#[test]
fn a_damaged_file_counts_as_no_decisions() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE), "not json").unwrap();
    assert_eq!(load(dir.path()), []);
}
