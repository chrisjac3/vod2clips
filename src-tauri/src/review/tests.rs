use serde_json::json;

use super::*;

fn word(t: f64, w: &str) -> Value {
    json!({ "start": t, "end": t + 0.4, "word": w })
}

fn vod_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let transcript = json!({
        "full": true,
        "spans": [[0, 60]],
        "segments": [
            { "start": 1, "end": 12, "text": "x", "words": [word(1.0, " hi"), word(6.0, " there"), word(11.0, " later")] },
        ],
    });
    let selection = json!([
        {
            "start": 5.0, "end": 10.0, "title": "first", "overlay": "HOOK", "caption": "c",
            "reason": "funny", "music": "calm.mp3", "music_path": "C:/a/music/calm.mp3",
            "sfx_paths": [{ "file": "boom.wav", "at": 1.5, "path": "C:/a/sfx/boom.wav" }],
            "score": 7,
        },
        { "start": 20.0, "end": 30.0, "title": "second", "overlay": "", "caption": "", "music": "", "sfx_paths": [] },
    ]);
    std::fs::write(dir.path().join("transcript.json"), transcript.to_string()).unwrap();
    std::fs::write(dir.path().join("selection.json"), selection.to_string()).unwrap();
    dir
}

fn stored(dir: &Path) -> Vec<Value> {
    serde_json::from_str(&std::fs::read_to_string(dir.join("selection.json")).unwrap()).unwrap()
}

#[test]
fn clips_come_with_the_transcript_words_in_their_range() {
    let dir = vod_dir();
    let clips = load(dir.path()).unwrap();
    assert_eq!(clips.len(), 2);
    let first = &clips[0];
    assert_eq!((first.start, first.end), (5.0, 10.0));
    assert_eq!(
        (first.hook.as_str(), first.reason.as_str()),
        ("HOOK", "funny")
    );
    assert_eq!(first.music, "calm.mp3");
    assert_eq!(
        first.sfx,
        [Sfx {
            file: "boom.wav".into(),
            at: 1.5
        }]
    );
    let words: Vec<_> = first.words.iter().map(|w| w.word.as_str()).collect();
    assert_eq!(words, [" there"]);
    assert!(!first.words_edited);
    assert_eq!(clips[1].words, []);
}

#[test]
fn edits_are_written_back_and_unknown_fields_stay() {
    let dir = vod_dir();
    let mut clips = load(dir.path()).unwrap();
    clips[0].start = 0.5;
    clips[0].hook = "  NEW HOOK ".into();
    clips[0].music = String::new();
    clips[0].sfx.clear();
    save(dir.path(), &clips).unwrap();

    let raw = stored(dir.path());
    assert_eq!(raw[0]["start"], 0.5);
    assert_eq!(raw[0]["overlay"], "NEW HOOK");
    assert_eq!(raw[0]["music"], "");
    assert_eq!(raw[0]["sfx_paths"], json!([]));
    assert_eq!(raw[0]["score"], 7, "fields the app does not know survive");
    assert!(
        raw[0].get("words").is_none(),
        "transcript words are not copied"
    );
    assert_eq!(raw[1]["title"], "second");

    let again = load(dir.path()).unwrap();
    let words: Vec<_> = again[0].words.iter().map(|w| w.word.as_str()).collect();
    assert_eq!(words, [" hi", " there"], "the new range brings its words");
}

#[test]
fn edited_subtitles_are_stored_in_the_clip() {
    let dir = vod_dir();
    let mut clips = load(dir.path()).unwrap();
    clips[0].words[0].word = " THERE!".into();
    clips[0].words_edited = true;
    clips[0].words.push(Word {
        start: 40.0,
        end: 40.5,
        word: " outside".into(),
    });
    save(dir.path(), &clips).unwrap();

    let raw = stored(dir.path());
    assert_eq!(
        raw[0]["words"],
        json!([{ "start": 6.0, "end": 6.4, "word": " THERE!" }]),
        "only words inside the clip are kept"
    );
    let mut again = load(dir.path()).unwrap();
    assert!(again[0].words_edited);
    assert_eq!(again[0].words[0].word, " THERE!");

    again[0].words_edited = false; // "back to the transcript"
    save(dir.path(), &again).unwrap();
    assert!(stored(dir.path())[0].get("words").is_none());
}

#[test]
fn invalid_edits_are_refused_and_nothing_is_written() {
    let dir = vod_dir();
    let before = std::fs::read_to_string(dir.path().join("selection.json")).unwrap();
    let clips = load(dir.path()).unwrap();
    let bad = |f: &dyn Fn(&mut Vec<ReviewClip>)| {
        let mut c = clips.clone();
        f(&mut c);
        save(dir.path(), &c).unwrap_err()
    };
    assert!(bad(&|c| c[1].end = 19.0).starts_with("clip 2:"));
    assert!(bad(&|c| c[0].start = -1.0).contains("after the start"));
    assert!(bad(&|c| c[0].end = c[0].start + MAX_CLIP_SECONDS + 1.0).contains("longer"));
    assert!(bad(&|c| c[0].sfx[0].at = 9.0).contains("sound effect"));
    assert!(
        bad(&|c| {
            c.pop();
        })
        .contains("has 2 clips")
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("selection.json")).unwrap(),
        before
    );
}

#[test]
fn a_caption_from_the_gallery_changes_nothing_else() {
    let dir = vod_dir();
    let before = stored(dir.path());
    let time = |k: &str| before[0][k].as_f64().unwrap();
    let range = [time("start"), time("end")];
    set_caption(dir.path(), 1, range, "Neu #clip").unwrap();
    let mut expected = before.clone();
    expected[0]["caption"] = json!("Neu #clip");
    assert_eq!(stored(dir.path()), expected);
    // Selected again: another passage has this number now
    set_caption(dir.path(), 1, [range[1] + 1.0, range[1] + 9.0], "x").unwrap();
    set_caption(dir.path(), 99, range, "x").unwrap();
    assert_eq!(stored(dir.path()), expected);
    set_caption(&dir.path().join("none"), 1, range, "x").unwrap();
}

#[test]
fn a_caption_from_the_gallery_reaches_the_captions_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("captions.md");
    set_listed_caption(dir.path(), "01_a.mp4", "x").unwrap(); // no file
    assert!(!file.exists());

    let list = |first: &str, second: &str| {
        let clip = |name: &str, caption: &str| {
            format!(
                "## {name}\n- Zeit im VOD: 00:00:05 bis 00:00:09\n- Titel: HOOK\n\
                 - Caption: {caption}\n- Musik: -\n- Effekte: -\n- Warum: loud\n"
            )
        };
        format!(
            "# Clips aus VOD 1\n\n{}\n{}",
            clip("01_a.mp4", first),
            clip("02_b.mp4", second)
        )
    };
    for ends in ["\n", "\r\n"] {
        let on_disk = |text: String| text.replace('\n', ends);
        std::fs::write(&file, on_disk(list("one", "two\n#tag"))).unwrap();
        set_listed_caption(dir.path(), "02_b.mp4", "Neu ü\n\n#clip").unwrap();
        set_listed_caption(dir.path(), "02_c.mp4", "x").unwrap(); // not listed
        let expected = on_disk(list("one", "Neu ü\n\n#clip"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), expected);
        // Empty and back again
        set_listed_caption(dir.path(), "01_a.mp4", "").unwrap();
        set_listed_caption(dir.path(), "01_a.mp4", "one").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), expected);
    }
}

#[test]
fn a_vod_without_selection_or_transcript() {
    let dir = tempfile::tempdir().unwrap();
    assert!(load(dir.path()).unwrap_err().contains("selection.json"));
    std::fs::write(dir.path().join("selection.json"), "[]").unwrap();
    assert_eq!(load(dir.path()).unwrap(), []);
}

#[test]
fn only_twitch_ids_are_folder_names() {
    assert!(valid_vod_id("2952135421"));
    for bad in ["", "..", "12/34", "1\\2", "abc", "123456789012345678901"] {
        assert!(!valid_vod_id(bad), "{bad}");
    }
}

#[test]
fn the_length_after_cuts_is_read_and_dropped_when_the_range_changes() {
    let dir = vod_dir();
    let mut sel = stored(dir.path());
    sel[0]["cut_seconds"] = json!(3.8);
    sel[1]["cut_seconds"] = json!(7.2);
    std::fs::write(
        dir.path().join("selection.json"),
        Value::Array(sel).to_string(),
    )
    .unwrap();
    let mut clips = load(dir.path()).unwrap();
    assert_eq!(clips[0].cut_seconds, Some(3.8));
    clips[1].end = 32.0;
    save(dir.path(), &clips).unwrap();
    let again = stored(dir.path());
    assert_eq!(again[0]["cut_seconds"], json!(3.8));
    assert!(again[1].get("cut_seconds").is_none());
    // Times set by hand are marked, so the core keeps their length (#227)
    assert!(again[0].get("times_by_user").is_none());
    assert_eq!(again[1]["times_by_user"], json!(true));
}

#[test]
fn the_suggested_times_and_the_reason_are_kept_for_learning() {
    let dir = vod_dir();
    let before = stored(dir.path());
    let mut clips = load(dir.path()).unwrap();
    clips[0].discarded = true;
    clips[0].discard_reason = Some(DiscardReason::TooLong);
    let end = clips[1].end;
    for by in [2.0, 3.0] {
        clips[1].end = end + by; // the second change does not replace the suggestion
        save(dir.path(), &clips).unwrap();
        clips = load(dir.path()).unwrap();
    }
    assert_eq!(clips[0].discard_reason, Some(DiscardReason::TooLong));
    assert_eq!(clips[0].suggested, None);
    let suggested = stored(dir.path())[1]["suggested"].clone();
    assert_eq!(suggested, json!([before[1]["start"], before[1]["end"]]));
    assert_eq!(clips[1].suggested, Some([clips[1].start, end]));

    clips[0].discarded = false;
    save(dir.path(), &clips).unwrap();
    assert!(stored(dir.path())[0].get("discard_reason").is_none());
}

#[test]
fn a_discarded_clip_is_marked_and_can_be_taken_back() {
    let dir = vod_dir();
    let mut clips = load(dir.path()).unwrap();
    assert!(clips.iter().all(|c| !c.discarded));
    clips[1].discarded = true;
    save(dir.path(), &clips).unwrap();
    assert_eq!(stored(dir.path())[1]["discarded"], true);
    assert!(stored(dir.path())[0].get("discarded").is_none());
    let mut again = load(dir.path()).unwrap();
    assert!(again[1].discarded);

    again[1].discarded = false;
    save(dir.path(), &again).unwrap();
    assert!(
        stored(dir.path())[1].get("discarded").is_none(),
        "taken back"
    );
}

#[test]
fn a_duplicate_keeps_what_the_user_decided() {
    let dir = vod_dir();
    let mut clips = load(dir.path()).unwrap();
    assert_eq!(clips[1].duplicate, None);
    for decision in [Some(true), Some(false), None] {
        clips[1].duplicate = decision;
        save(dir.path(), &clips).unwrap();
        clips = load(dir.path()).unwrap();
        assert_eq!(clips[1].duplicate, decision);
    }
    assert!(stored(dir.path())[1].get("duplicate").is_none());
}

#[test]
fn a_preview_plays_the_local_vod_or_a_section_around_the_clip() {
    let dir = vod_dir();
    let p = preview(dir.path(), 2, 20.5, 30.0).unwrap();
    assert_eq!(
        p.file,
        dir.path().join("preview").join("02_17_33.mp4"),
        "3 s on both sides"
    );
    assert_eq!((p.start, p.end, p.fetch), (3.5, 13.0, Some((17, 33))));
    let early = preview(dir.path(), 1, 1.0, 5.0).unwrap();
    assert_ne!(
        section_temp(&p.file),
        section_temp(&early.file),
        "two downloads at a time do not share their parts"
    );
    assert_eq!((early.start, early.fetch), (1.0, Some((0, 8))));

    std::fs::create_dir_all(dir.path().join("preview")).unwrap();
    std::fs::write(&p.file, b"mp4").unwrap();
    assert_eq!(
        preview(dir.path(), 2, 20.5, 30.0).unwrap().fetch,
        None,
        "already fetched"
    );

    std::fs::write(dir.path().join("clip.mp4"), b"video").unwrap();
    assert_eq!(
        preview(dir.path(), 1, 2.0, 9.0).unwrap().file,
        dir.path().join("clip.mp4"),
        "a Twitch clip plays its own file (#292)"
    );
    std::fs::write(dir.path().join("vod.mp4"), b"video").unwrap();
    let local = preview(dir.path(), 2, 20.5, 30.0).unwrap();
    assert_eq!(local.file, dir.path().join("vod.mp4"));
    assert_eq!((local.start, local.end, local.fetch), (20.5, 30.0, None));

    for (start, end) in [(5.0, 5.0), (-1.0, 3.0), (0.0, f64::NAN), (0.0, 901.0)] {
        assert!(
            preview(dir.path(), 1, start, end).is_err(),
            "{start}..{end}"
        );
    }
}

#[test]
fn a_twitch_clip_keeps_its_source_length() {
    let dir = vod_dir();
    let mut sel = stored(dir.path());
    sel.truncate(1);
    sel[0]["source_seconds"] = json!(31.0);
    std::fs::write(
        dir.path().join("selection.json"),
        Value::Array(sel).to_string(),
    )
    .unwrap();
    let mut clips = load(dir.path()).unwrap();
    assert_eq!(clips[0].source_seconds, Some(31.0));
    clips[0].source_seconds = Some(99.0); // read only: the core owns it
    clips[0].end = 9.0;
    save(dir.path(), &clips).unwrap();
    let again = stored(dir.path());
    assert_eq!(again[0]["source_seconds"], json!(31.0));
    assert_eq!(again[0]["end"], json!(9.0));
    assert!(load(vod_dir().path()).unwrap()[0].source_seconds.is_none());
}

#[test]
fn a_clip_keeps_its_own_music_loudness() {
    let dir = vod_dir();
    let mut clips = load(dir.path()).unwrap();
    assert_eq!(clips[0].music_lufs, None);
    clips[0].music_lufs = Some(-22);
    save(dir.path(), &clips).unwrap();
    assert_eq!(stored(dir.path())[0]["music_lufs"], json!(-22));
    let mut clips = load(dir.path()).unwrap();
    assert_eq!(clips[0].music_lufs, Some(-22));
    clips[0].music_lufs = None; // back to the setting
    save(dir.path(), &clips).unwrap();
    assert!(stored(dir.path())[0].get("music_lufs").is_none());
    clips[0].music_lufs = Some(-3);
    assert!(save(dir.path(), &clips).unwrap_err().contains("loudness"));
}

#[test]
fn no_music_is_stored_only_without_a_track() {
    let dir = vod_dir();
    let mut clips = load(dir.path()).unwrap();
    assert!(!clips[0].no_music);
    clips[0].music = String::new();
    clips[0].no_music = true;
    clips[1].no_music = true;
    clips[1].music = "calm.mp3".into(); // a track wins
    save(dir.path(), &clips).unwrap();
    let again = stored(dir.path());
    assert_eq!(
        (&again[0]["music"], &again[0]["no_music"]),
        (&json!(""), &json!(true))
    );
    assert!(again[1].get("no_music").is_none());
    let loaded = load(dir.path()).unwrap();
    assert!(loaded[0].no_music && !loaded[1].no_music);

    let mut clips = loaded;
    clips[0].no_music = false; // back to automatic
    save(dir.path(), &clips).unwrap();
    assert!(stored(dir.path())[0].get("no_music").is_none());
}

#[test]
fn ranges_cut_by_hand_are_kept_inside_the_clip_and_joined() {
    let dir = vod_dir();
    let mut clips = load(dir.path()).unwrap();
    assert_eq!(clips[0].removed.len(), 0);
    let (s, e) = (clips[0].start, clips[0].end);
    // The clip runs from 5 to 10 s
    clips[0].removed = vec![
        [s + 1.5, s + 2.0],
        [s - 5.0, s + 0.5],  // starts before the clip: cut at its start
        [s + 1.8, s + 2.5],  // overlaps: joined
        [s + 3.0, s + 3.1],  // too short: dropped
        [e - 0.5, e + 10.0], // ends after the clip
    ];
    save(dir.path(), &clips).unwrap();
    let r = |x: f64| (x * 100.0).round() / 100.0;
    assert_eq!(
        stored(dir.path())[0]["removed"],
        json!([
            [r(s), r(s + 0.5)],
            [r(s + 1.5), r(s + 2.5)],
            [r(e - 0.5), r(e)]
        ])
    );
    assert_eq!(load(dir.path()).unwrap()[0].removed.len(), 3);
    clips[0].removed.clear();
    save(dir.path(), &clips).unwrap();
    assert!(stored(dir.path())[0].get("removed").is_none());
    clips[0].removed = vec![[s + 4.0, s + 3.0]];
    assert!(save(dir.path(), &clips).unwrap_err().contains("cut range"));
}

#[test]
fn heights_moved_by_hand_are_kept_and_reset() {
    let dir = vod_dir();
    let mut clips = load(dir.path()).unwrap();
    assert_eq!((clips[0].hook_y, clips[0].subtitle_y), (None, None));
    clips[0].hook_y = Some(300);
    clips[0].subtitle_y = Some(1500);
    save(dir.path(), &clips).unwrap();
    let again = stored(dir.path());
    assert_eq!(
        (&again[0]["hook_y"], &again[0]["subtitle_y"]),
        (&json!(300), &json!(1500))
    );
    let mut clips = load(dir.path()).unwrap();
    assert_eq!(
        (clips[0].hook_y, clips[0].subtitle_y),
        (Some(300), Some(1500))
    );
    clips[0].hook_y = None; // reset
    save(dir.path(), &clips).unwrap();
    assert!(stored(dir.path())[0].get("hook_y").is_none());
    clips[0].subtitle_y = Some(2000);
    assert!(save(dir.path(), &clips).unwrap_err().contains("height"));
}

#[test]
fn the_music_start_is_kept_only_with_a_track() {
    let dir = vod_dir();
    let mut clips = load(dir.path()).unwrap();
    clips[0].music = "calm.mp3".into();
    clips[0].music_offset = Some(20.0);
    save(dir.path(), &clips).unwrap();
    assert_eq!(stored(dir.path())[0]["music_offset"], json!(20.0));
    let mut clips = load(dir.path()).unwrap();
    assert_eq!(clips[0].music_offset, Some(20.0));
    clips[0].music_offset = Some(f64::NAN);
    assert!(save(dir.path(), &clips).unwrap_err().contains("music"));
    clips[0].music_offset = Some(20.0);
    clips[0].music = String::new();
    save(dir.path(), &clips).unwrap();
    assert!(stored(dir.path())[0].get("music_offset").is_none());
}

#[test]
fn hook_times_are_kept_reset_and_checked() {
    let dir = vod_dir();
    let mut clips = load(dir.path()).unwrap();
    assert_eq!((clips[0].hook_start, clips[0].hook_end), (None, None));
    save(dir.path(), &clips).unwrap();
    assert!(stored(dir.path())[0].get("hook_end").is_none());
    clips[0].hook_end = Some(3.004);
    save(dir.path(), &clips).unwrap();
    assert_eq!(stored(dir.path())[0]["hook_end"], json!(3.0));
    let mut clips = load(dir.path()).unwrap();
    assert_eq!((clips[0].hook_start, clips[0].hook_end), (None, Some(3.0)));
    clips[0].hook_start = Some(3.0);
    assert!(save(dir.path(), &clips).unwrap_err().contains("hook"));
    clips[0].hook_start = Some(-1.0);
    assert!(save(dir.path(), &clips).unwrap_err().contains("hook"));
    (clips[0].hook_start, clips[0].hook_end) = (None, None);
    save(dir.path(), &clips).unwrap();
    assert!(stored(dir.path())[0].get("hook_end").is_none());
}

#[test]
fn downloader_error_names_the_innermost_exception() {
    // TwitchDownloaderCLI 1.56.6 when it cannot start ffmpeg (#319), shortened.
    let crash = "[STATUS] - Fetching Video Info [1/4]\n\n\
        Unhandled exception. System.AggregateException: One or more errors occurred. (An error occurred trying to start process 'D:\\x\\ffmpeg' with working directory 'D:\\t'. The system cannot find the file specified.)\n \
        ---> System.ComponentModel.Win32Exception (2): An error occurred trying to start process 'D:\\x\\ffmpeg' with working directory 'D:\\t'. The system cannot find the file specified.\n   \
        at System.Diagnostics.Process.StartWithCreateProcess(ProcessStartInfo startInfo)\n   \
        --- End of inner exception stack trace ---\n   \
        at TwitchDownloaderCLI.Program.Main(String[] args) in /home/runner/Program.cs:line 31\n";
    assert_eq!(
        downloader_error(crash),
        "An error occurred trying to start process 'D:\\x\\ffmpeg' with working directory 'D:\\t'. The system cannot find the file specified."
    );
    let unwrapped = "Unhandled exception. System.Net.Http.HttpRequestException: Response status code does not indicate success: 403 (Forbidden).\n   at X.Y()\n";
    assert_eq!(
        downloader_error(unwrapped),
        "Response status code does not indicate success: 403 (Forbidden)."
    );
    assert_eq!(
        downloader_error("[STATUS] - x\n[ERROR] - Unable to find video\n[STATUS] - y\n"),
        "[ERROR] - Unable to find video"
    );
    assert_eq!(downloader_error("first\nlast\n\n"), "last");
    assert_eq!(downloader_error(""), "");
}

fn segment(start: f64, end: f64, layout: Option<Layout>) -> Segment {
    Segment {
        start,
        end,
        layout,
        crop: None,
    }
}

#[test]
fn segments_are_stored_and_give_the_times() {
    let dir = vod_dir();
    let mut clips = load(dir.path()).unwrap();
    assert_eq!(clips[1].segments, []);
    let mut first = segment(21.0, 24.0, Some(Layout::Split));
    first.crop = Some(Crop {
        facecam: Some(Rect {
            x: 0.75,
            y: 0.0,
            w: 0.25,
            h: 0.25,
        }),
        game: None,
    });
    // A gap of 0.1 s is closed, one of 1 s is a cut.
    clips[1].segments = vec![
        first,
        segment(24.1, 26.0, None),
        segment(27.0, 29.0, Some(Layout::Blur)),
    ];
    clips[1].cuts_decided = true;
    save(dir.path(), &clips).unwrap();

    let raw = &stored(dir.path())[1];
    assert_eq!((&raw["start"], &raw["end"]), (&json!(21.0), &json!(29.0)));
    assert_eq!(raw["removed"], json!([[26.0, 27.0]]));
    assert_eq!(raw["cuts_decided"], true);
    assert_eq!(raw["times_by_user"], true);
    assert_eq!(
        raw["segments"],
        json!([
            { "start": 21.0, "end": 24.1, "layout": "split",
              "crop": { "facecam": { "x": 0.75, "y": 0.0, "w": 0.25, "h": 0.25 } } },
            { "start": 24.1, "end": 26.0 },
            { "start": 27.0, "end": 29.0, "layout": "blur" },
        ])
    );
    // Saved again without an edit: nothing changes.
    let again = load(dir.path()).unwrap();
    save(dir.path(), &again).unwrap();
    assert_eq!(&stored(dir.path())[1], raw);
    assert!(stored(dir.path())[0].get("segments").is_none());
}

#[test]
fn the_shortest_gap_is_a_cut_in_segments_and_removed() {
    // In floating point the difference is just below 0.2.
    let (a, b) = (23.0, 23.2);
    assert!(b - a < 0.2);
    let dir = vod_dir();
    let mut clips = load(dir.path()).unwrap();
    clips[1].segments = vec![segment(20.0, a, Some(Layout::Blur)), segment(b, 30.0, None)];
    save(dir.path(), &clips).unwrap();
    let raw = &stored(dir.path())[1];
    assert_eq!(raw["removed"], json!([[a, b]]));
    assert_eq!(raw["segments"].as_array().unwrap().len(), 2);
}

#[test]
fn the_plan_of_the_core_is_read_only() {
    let dir = vod_dir();
    let mut raw = stored(dir.path());
    raw[1]["pause_cuts"] = json!([[22.0, 23.5]]);
    raw[1]["layout_plan"] = json!([
        { "start": 20.0, "end": 22.0, "layout": "fullcam", "params": { "x": 0.3, "w": 0.31667 } },
        { "start": 23.5, "end": 30.0, "layout": "blur", "params": {} },
    ]);
    std::fs::write(dir.path().join("selection.json"), json!(raw).to_string()).unwrap();

    let mut clips = load(dir.path()).unwrap();
    assert_eq!(clips[1].pause_cuts, [[22.0, 23.5]]);
    assert_eq!(clips[1].layout_plan[0].params.w, Some(0.31667));
    assert_eq!(clips[1].layout_plan[1].layout, Layout::Blur);
    clips[1].pause_cuts.clear();
    clips[1].layout_plan.clear();
    clips[1].title = "new".into();
    save(dir.path(), &clips).unwrap();
    let after = &stored(dir.path())[1];
    assert_eq!(after["title"], "new");
    assert_eq!(after["pause_cuts"], raw[1]["pause_cuts"]);
    assert_eq!(after["layout_plan"], raw[1]["layout_plan"]);

    // New times: the cuts were planned for the old ones
    clips[1].end = 32.0;
    save(dir.path(), &clips).unwrap();
    let after = &stored(dir.path())[1];
    assert!(after.get("pause_cuts").is_none());
    assert_eq!(after["layout_plan"], raw[1]["layout_plan"]);
}

#[test]
fn times_edited_without_the_segments_win() {
    let dir = vod_dir();
    let mut clips = load(dir.path()).unwrap();
    clips[1].segments = vec![
        segment(20.0, 25.0, Some(Layout::Blur)),
        segment(25.0, 30.0, None),
    ];
    clips[1].cuts_decided = true;
    save(dir.path(), &clips).unwrap();

    let mut clips = load(dir.path()).unwrap();
    clips[1].end = 28.0;
    save(dir.path(), &clips).unwrap();
    let raw = &stored(dir.path())[1];
    assert_eq!(raw["end"], 28.0);
    assert!(raw.get("segments").is_none() && raw.get("cuts_decided").is_none());
}

#[test]
fn invalid_segments_are_refused() {
    let dir = vod_dir();
    let clips = load(dir.path()).unwrap();
    let rect = |w: f64| Rect {
        x: 0.0,
        y: 0.0,
        w,
        h: 1.0,
    };
    let cropped = |layout, facecam| Segment {
        crop: Some(Crop {
            facecam,
            game: None,
        }),
        ..segment(20.0, 30.0, layout)
    };
    for segments in [
        vec![segment(20.0, 20.0, None)],
        vec![segment(20.0, 26.0, None), segment(25.0, 30.0, None)],
        vec![segment(25.0, 30.0, None), segment(20.0, 24.0, None)],
        vec![cropped(None, Some(rect(0.5)))],
        vec![cropped(Some(Layout::Split), Some(rect(480.0)))],
        vec![cropped(Some(Layout::Split), None)],
    ] {
        let mut edited = clips.clone();
        edited[1].segments = segments;
        assert!(save(dir.path(), &edited).is_err());
    }
}

#[test]
fn the_shared_examples_match_the_schema_and_survive_a_save() {
    let protocol = Path::new(env!("CARGO_MANIFEST_DIR")).join("../protocol/v1");
    let read = |name: &str| std::fs::read_to_string(protocol.join(name)).unwrap();
    let lines = |name: &str| -> Vec<Value> {
        read(name)
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    };
    let schema: Value = serde_json::from_str(&read("selection.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    for c in lines("examples/selection-invalid.ndjson") {
        assert!(!validator.is_valid(&c), "schema accepts {c}");
    }
    let valid = lines("examples/selection-valid.ndjson");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("selection.json");
    std::fs::write(&file, Value::Array(valid.clone()).to_string()).unwrap();
    let clips = load(dir.path()).unwrap();
    save(dir.path(), &clips).unwrap();
    for (before, after) in valid.iter().zip(stored(dir.path())) {
        assert!(validator.is_valid(before), "schema rejects {before}");
        assert!(validator.is_valid(&after), "schema rejects {after}");
        assert_eq!(clips.len(), valid.len());
        for key in ["start", "end", "removed", "cuts_decided"] {
            assert_eq!(before.get(key), after.get(key), "{key} of {before}");
        }
        assert_eq!(segments_of(before), segments_of(&after));
    }
}

/// Four clips of a VOD, one word every ten seconds.
fn combine_dir(clips: &Value) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let words: Vec<Value> = (0..200)
        .map(|i| word(f64::from(i) * 10.0 + 1.0, " w"))
        .collect();
    let transcript = json!({ "segments": [{ "words": words }] });
    std::fs::write(dir.path().join("transcript.json"), transcript.to_string()).unwrap();
    std::fs::write(dir.path().join("selection.json"), clips.to_string()).unwrap();
    dir
}

fn parts(c: &ReviewClip) -> Vec<(f64, f64)> {
    c.segments.iter().map(|s| (s.start, s.end)).collect()
}

#[test]
fn clips_are_combined_in_time_order_and_can_be_taken_apart() {
    let dir = combine_dir(&json!([
        { "start": 300.0, "end": 320.0, "title": "late", "overlay": "LATE", "music": "b.mp3",
          "sfx_paths": [{ "file": "boom.wav", "at": 5.0 }] },
        { "start": 200.0, "end": 210.0, "title": "other" },
        { "start": 100.0, "end": 130.0, "title": "early", "overlay": "EARLY", "caption": "cap",
          "music": "a.mp3", "removed": [[110.0, 115.0]],
          "sfx_paths": [{ "file": "ding.wav", "at": 2.0 }] },
    ]));
    let before = stored(dir.path());
    assert_eq!(combine::combine(dir.path(), &[1, 3]).unwrap(), 4);

    let clips = load(dir.path()).unwrap();
    let new = &clips[3];
    assert_eq!((new.start, new.end), (100.0, 320.0));
    assert_eq!(parts(new), [(100.0, 110.0), (115.0, 130.0), (300.0, 320.0)]);
    assert_eq!(new.removed, [[110.0, 115.0], [130.0, 300.0]]);
    assert_eq!(
        [&new.title, &new.hook, &new.caption, &new.music],
        ["early", "EARLY", "cap", "a.mp3"]
    );
    let effects: Vec<_> = new.sfx.iter().map(|s| (s.file.as_str(), s.at)).collect();
    assert_eq!(effects, [("ding.wav", 2.0), ("boom.wav", 205.0)]);
    assert_eq!(new.combined_from, [1, 3]);
    assert!(!new.words_edited && !new.cuts_decided && !new.discarded);
    let discarded: Vec<_> = clips.iter().map(|c| c.discarded).collect();
    assert_eq!(discarded, [true, false, true, false]);
    // The core must not shorten it to the longest clip length
    assert_eq!(stored(dir.path())[3]["times_by_user"], json!(true));

    // Saving it unchanged keeps it as it is
    save(dir.path(), &clips).unwrap();
    assert_eq!(load(dir.path()).unwrap(), clips);

    combine::split(dir.path(), 4).unwrap();
    let after = stored(dir.path());
    assert_eq!(after[3]["discarded"], json!(true));
    for i in [0, 2] {
        assert_eq!(after[i].get("discarded"), None);
        assert_eq!(after[i]["start"], before[i]["start"]);
    }
    assert!(combine::split(dir.path(), 1).is_err());
}

#[test]
fn overlapping_clips_show_nothing_twice() {
    let dir = combine_dir(&json!([
        { "start": 100.0, "end": 130.0, "title": "a",
          "segments": [{ "start": 100.0, "end": 130.0, "layout": "split" }] },
        { "start": 120.0, "end": 150.0, "title": "b" },
        { "start": 105.0, "end": 110.0, "title": "inside" },
    ]));
    combine::combine(dir.path(), &[1, 2, 3]).unwrap();
    let new = load(dir.path()).unwrap().remove(3);
    assert_eq!(parts(&new), [(100.0, 130.0), (130.0, 150.0)]);
    assert_eq!(new.segments[0].layout, Some(Layout::Split));
    assert_eq!(new.segments[1].layout, None);
    assert_eq!(new.removed, [] as [[f64; 2]; 0]);
}

#[test]
fn edited_words_and_decided_pauses_stay_as_they_are() {
    let dir = combine_dir(&json!([
        { "start": 100.0, "end": 120.0, "title": "a", "words": [word(101.0, " mine")],
          "segments": [{ "start": 100.0, "end": 120.0 }], "cuts_decided": true },
        { "start": 200.0, "end": 220.0, "title": "b", "pause_cuts": [[205.0, 208.0]] },
    ]));
    combine::combine(dir.path(), &[1, 2]).unwrap();
    let new = load(dir.path()).unwrap().remove(2);
    assert!(new.cuts_decided && new.words_edited);
    assert_eq!(
        parts(&new),
        [(100.0, 120.0), (200.0, 205.0), (208.0, 220.0)]
    );
    let in_first: Vec<_> = new.words.iter().filter(|w| w.start < 120.0).collect();
    assert_eq!(in_first.len(), 1);
    assert_eq!(in_first[0].word, " mine");
    // Also the words in between, for a part made longer later: 121 to 191, and 201 and 211
    assert_eq!(new.words.len(), 1 + 8 + 2);
}

#[test]
fn combining_has_limits() {
    let clip = |start: f64, end: f64| json!({ "start": start, "end": end, "title": "x" });
    let dir = combine_dir(&json!([
        clip(0.0, 30.0),
        clip(870.0, 900.0),
        clip(880.0, 910.0),
        clip(100.0, 700.0)
    ]));
    let before = stored(dir.path());
    let refused: [&[usize]; 5] = [&[1], &[1, 1], &[1, 9], &[1, 3], &[1, 4]];
    for numbers in refused {
        assert!(
            combine::combine(dir.path(), numbers).is_err(),
            "{numbers:?}"
        );
    }
    assert_eq!(stored(dir.path()), before);
    // 15 minutes from the first start to the last end are fine, also for the preview
    combine::combine(dir.path(), &[1, 2]).unwrap();
    assert!(preview(dir.path(), 5, 0.0, 900.0).is_ok());
}

#[test]
fn a_combined_clip_can_be_part_of_another() {
    let clip = |start: f64| json!({ "start": start, "end": start + 10.0, "title": "x" });
    let dir = combine_dir(&json!([clip(0.0), clip(20.0), clip(40.0)]));
    combine::combine(dir.path(), &[1, 2]).unwrap();
    combine::combine(dir.path(), &[3, 4]).unwrap();
    let clips = load(dir.path()).unwrap();
    assert_eq!(parts(&clips[4]), [(0.0, 10.0), (20.0, 30.0), (40.0, 50.0)]);
    assert_eq!(combine::used(&clips), [0, 1, 2, 3].into());
    combine::split(dir.path(), 5).unwrap();
    let clips = load(dir.path()).unwrap();
    assert_eq!(combine::used(&clips), [0, 1].into());
    assert!(!clips[2].discarded && !clips[3].discarded);
}
