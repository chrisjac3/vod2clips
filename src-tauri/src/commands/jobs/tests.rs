use super::*;
use crate::config::ConfigStore;

fn dirs(root: &std::path::Path) -> RunDirs {
    let core_exe = root.join("runtime/venv/Scripts/vod2clips-core.exe");
    std::fs::create_dir_all(core_exe.parent().unwrap()).unwrap();
    std::fs::write(&core_exe, b"").unwrap();
    RunDirs {
        local: root.join("local"),
        core_exe,
        env: vec![("PYTHONUTF8".into(), "1".into())],
    }
}

fn settings(root: &std::path::Path, channel: &str) -> Settings {
    let store = ConfigStore::new(root.join("cfg/config.json"));
    let mut config = store.load().unwrap();
    config.pipeline.channel = channel.into();
    config.app.output_dir = root.join("clips").to_string_lossy().into_owned();
    store.save(&config).unwrap();
    setup::load(&store).unwrap()
}

fn job(reselect: bool) -> Job {
    Job {
        reselect,
        ..Job::new("123")
    }
}

#[test]
fn a_run_gets_a_settings_snapshot_with_the_app_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = dirs(tmp.path());
    let tools = dirs.local.join("tools");
    std::fs::create_dir_all(&tools).unwrap();
    std::fs::write(tools::binary(&tools, "TwitchDownloaderCLI"), b"").unwrap();
    let profile = references::Profile {
        duration_s: 24.0,
        cuts_per_minute: 10.0,
        words_per_minute: 150,
        hook: "Warte mal".into(),
        text: "Warte mal".into(),
    };
    references::add(&dirs.local, "a.mp4".into(), profile).unwrap();

    let cmd = prepare_run(
        &dirs,
        &settings(tmp.path(), "examplechannel"),
        &job(true),
        Some("C:/claude.exe".into()),
        &SelectionHints::default(),
    )
    .unwrap();
    let config_file = dirs.local.join("run").join("config.json");
    let args: Vec<_> = cmd
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        [
            "run",
            "--json",
            "--config",
            &config_file.to_string_lossy(),
            "--vod",
            "123",
            "--reselect"
        ]
    );
    assert_eq!(cmd.program, dirs.core_exe);
    assert_eq!(cmd.cwd.as_deref(), Some(dirs.local.as_path()));
    assert_eq!(cmd.env, dirs.env);

    let snap: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&config_file).unwrap()).unwrap();
    assert_eq!(snap["channel"], "examplechannel");
    assert_eq!(snap["references"][0]["profile"]["hook"], "Warte mal");
    let path = |key: &str| snap["paths"][key].as_str().map(PathBuf::from);
    assert_eq!(path("output"), Some(tmp.path().join("clips")));
    assert_eq!(path("data"), Some(dirs.local.join("data")));
    assert_eq!(path("models"), Some(tools.clone()));
    assert_eq!(
        path("twitch_downloader"),
        Some(tools::binary(&tools, "TwitchDownloaderCLI"))
    );
    assert_eq!(path("claude"), Some(PathBuf::from("C:/claude.exe")));
    // Not downloaded: the core looks these up on PATH.
    assert_eq!(path("ffmpeg"), None);
    assert_eq!(path("prompt"), None);
}

#[test]
fn a_run_gets_the_overlay_that_was_added_in_a_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = dirs(tmp.path());
    let folder = dirs.local.join("assets/overlay/overlay");
    std::fs::create_dir_all(&folder).unwrap();
    // PNG signature and IHDR: 1080x1920, RGBA
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend(1080u32.to_be_bytes());
    png.extend(1920u32.to_be_bytes());
    png.extend([8, 6, 0, 0, 0]);
    std::fs::write(folder.join("Overlay.png"), png).unwrap();

    prepare_run(
        &dirs,
        &settings(tmp.path(), "c"),
        &job(false),
        None,
        &SelectionHints::default(),
    )
    .unwrap();
    let file = dirs.local.join("run").join("config.json");
    let snap: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(snap["overlay"]["file"], "overlay/overlay/Overlay.png");
}

#[test]
fn a_run_without_reselect_has_no_flag() {
    let tmp = tempfile::tempdir().unwrap();
    let cmd = prepare_run(
        &dirs(tmp.path()),
        &settings(tmp.path(), "examplechannel"),
        &job(false),
        None,
        &SelectionHints::default(),
    )
    .unwrap();
    assert!(!cmd.args.iter().any(|a| a == "--reselect"));
    assert!(
        !cmd.args
            .iter()
            .any(|a| a == "--select-only" || a == "--clips")
    );
}

#[test]
fn review_runs_pass_select_only_or_the_clips() {
    let tmp = tempfile::tempdir().unwrap();
    let args = |job: Job| -> Vec<String> {
        let cmd = prepare_run(
            &dirs(tmp.path()),
            &settings(tmp.path(), "examplechannel"),
            &job,
            None,
            &SelectionHints::default(),
        )
        .unwrap();
        cmd.args
            .iter()
            .skip(5)
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    };
    let select = Job {
        select_only: true,
        ..Job::new("123")
    };
    assert_eq!(args(select), ["123", "--select-only"]);
    let clips = Job {
        clips: vec![2, 4],
        ..Job::new("123")
    };
    assert_eq!(args(clips), ["123", "--clips", "2,4"]);
    let edit = ai_cut_job("123".into(), vec![2]).unwrap();
    assert_eq!(args(edit), ["123", "--clips", "2", "--ai-cut"]);
    let edit = ai_cut_job("clip:FunnySlug".into(), vec![1]).unwrap();
    assert_eq!(args(edit), ["FunnySlug", "--ai-cut"]);
    for (vod, clips) in [("123", vec![]), ("file:0123", vec![1]), ("../x", vec![1])] {
        assert!(ai_cut_job(vod.into(), clips).is_err(), "{vod}");
    }
}

#[test]
fn with_the_review_a_vod_is_selected_first_and_rendered_from_the_review() {
    let open = Some(VodStatus::Open);
    let review = Some(VodStatus::Review);
    assert!(!job_for("1".into(), false, false, open).select_only);
    assert!(!job_for("1".into(), true, false, review).select_only);
    assert!(job_for("1".into(), false, true, open).select_only);
    assert!(job_for("1".into(), false, true, None).select_only);
    assert!(!job_for("1".into(), false, true, review).select_only);
    let again = job_for("1".into(), true, true, review);
    assert!(
        again.select_only && again.reselect,
        "a new selection is reviewed again"
    );
}

#[test]
fn a_run_needs_a_channel_and_the_runtime() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = dirs(tmp.path());
    let err = prepare_run(
        &dirs,
        &settings(tmp.path(), ""),
        &job(false),
        None,
        &SelectionHints::default(),
    )
    .unwrap_err();
    assert!(err.contains("channel"), "{err}");

    std::fs::remove_file(&dirs.core_exe).unwrap();
    let err = prepare_run(
        &dirs,
        &settings(tmp.path(), "examplechannel"),
        &job(false),
        None,
        &SelectionHints::default(),
    )
    .unwrap_err();
    assert!(err.contains("Python environment"), "{err}");
}

#[test]
fn a_twitch_clip_run_passes_its_slug_and_title() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = dirs(tmp.path());
    let settings = settings(tmp.path(), "examplechannel");
    let args = |job: &Job| -> Vec<String> {
        prepare_run(&dirs, &settings, job, None, &SelectionHints::default())
            .unwrap()
            .args
            .iter()
            .skip(4)
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(
        args(&Job::twitch_clip("Ab-1", Some("Big play".into()))),
        ["--twitch-clip", "Ab-1", "--title=Big play"]
    );
    assert_eq!(
        args(&Job::twitch_clip("Ab-1", Some("  ".into()))),
        ["--twitch-clip", "Ab-1"]
    );
}

#[test]
fn a_twitch_clip_job_takes_its_title_from_the_list() {
    let clip = |title: &str| crate::db::TwitchClip {
        slug: "Ab".into(),
        channel: "c".into(),
        title: title.into(),
        created_at: None,
        duration_s: None,
        views: 0,
        thumbnail: None,
        status: VodStatus::Open,
        error: None,
        out_dir: None,
        updated_at: 0,
    };
    let job = twitch_clip_job(&clip(" Big play "));
    assert_eq!(job.vod_id, "clip:Ab");
    assert_eq!(job.title.as_deref(), Some("Big play"));
    assert!(!job.select_only && !job.reselect);
    assert_eq!(twitch_clip_job(&clip("")).title, None);
}

#[test]
fn a_clip_with_the_streams_title_is_rendered_as_one_without_a_title() {
    let db = Db::open_in_memory().unwrap();
    db.upsert_vod("1", "chan", "Day 5 | Ranked", None, None, 1)
        .unwrap();
    for (slug, title) in [("Ab", "Day 5 | Ranked"), ("Cd", "Big play")] {
        let info = serde_json::from_value(serde_json::json!({"slug": slug, "title": title}));
        db.upsert_twitch_clip("chan", &info.unwrap(), 1).unwrap();
    }
    let title = |slug| twitch_clip_job(&clip_to_render(&db, slug).unwrap().unwrap()).title;
    assert_eq!(title("Ab"), None);
    assert_eq!(title("Cd").as_deref(), Some("Big play"));
    assert!(clip_to_render(&db, "Ef").unwrap().is_none());
    assert_eq!(
        db.twitch_clip("Ab").unwrap().unwrap().title,
        "Day 5 | Ranked"
    );
}

#[test]
fn an_own_video_run_passes_its_file_and_needs_no_channel() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = dirs(tmp.path());
    let job = Job::own_video(PathBuf::from("D:/Videos/my clip.mp4"));
    let cmd = prepare_run(
        &dirs,
        &settings(tmp.path(), ""),
        &job,
        None,
        &SelectionHints::default(),
    )
    .unwrap();
    let args: Vec<String> = cmd
        .args
        .iter()
        .skip(4)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let id = job.own_video_id().unwrap();
    assert_eq!(
        args,
        ["--subtitle-file", "D:/Videos/my clip.mp4", "--file-id", id]
    );

    let cut = Job::own_cut(PathBuf::from("D:/Videos/my clip.mp4"));
    let cmd = prepare_run(
        &dirs,
        &settings(tmp.path(), ""),
        &cut,
        None,
        &SelectionHints::default(),
    )
    .unwrap();
    let args: Vec<_> = cmd.args.iter().skip(4).collect();
    let cut_id = cut.own_video_id().unwrap();
    assert_ne!(cut_id, id, "the subtitled video and the clip are both kept");
    assert_eq!(
        args,
        ["--cut-file", "D:/Videos/my clip.mp4", "--file-id", cut_id]
    );
}

#[test]
fn viewers_clips_reach_the_core_only_when_it_selects() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = dirs(tmp.path());
    let mut settings = settings(tmp.path(), "c");
    let clip = ViewerClip {
        offset: 90,
        seconds: 28.5,
        title: "wow".into(),
        views: 7,
    };
    let hints = SelectionHints {
        viewer_clips: vec![clip],
        posted: vec![PostedClip {
            title: "Fail".into(),
            hook: "PROFI".into(),
            seconds: 30.0,
            views: 900,
            likes: 5,
        }],
    };
    prepare_run(&dirs, &settings, &job(false), None, &hints).unwrap();
    let file = dirs.local.join("run").join("config.json");
    let snap: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(
        snap["viewer_clips"],
        serde_json::json!([{ "offset": 90, "seconds": 28.5, "title": "wow", "views": 7 }])
    );
    assert_eq!(snap["posted"][0]["views"], 900);

    assert!(selects(&dirs.local, &settings, &job(false)));
    let data = dirs.local.join("data/123");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("selection.json"), b"[]").unwrap();
    assert!(
        !selects(&dirs.local, &settings, &job(false)),
        "selected before"
    );
    assert!(selects(&dirs.local, &settings, &job(true)));
    settings.config.pipeline.prompt.viewer_clips = false;
    assert!(!selects(&dirs.local, &settings, &job(true)), "switched off");
}

#[test]
fn a_changed_ai_edit_passes_the_wish_or_the_plan() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = dirs(tmp.path());
    let settings = settings(tmp.path(), "examplechannel");
    let args = |job: &Job| -> Vec<String> {
        let cmd = prepare_run(&dirs, &settings, job, None, &SelectionHints::default()).unwrap();
        let args = cmd.args.iter().skip(4);
        args.map(|a| a.to_string_lossy().into_owned()).collect()
    };
    let none = serde_json::json!({});
    let wish = AiChange::Wish("-no zoom".into());
    let job = ai_change_job("123".into(), 2, wish, &none).unwrap();
    assert_eq!(
        args(&job),
        [
            "--vod",
            "123",
            "--clips",
            "2",
            "--ai-cut",
            "--ai-wish=-no zoom"
        ]
    );

    let video = tmp.path().join("raid.mp4");
    let kept = serde_json::json!({ "source": video });
    let plan = AiChange::Plan(serde_json::json!({ "hook": "A", "segments": [] }));
    assert!(ai_change_job("file:ab".into(), 1, plan.clone(), &kept).is_err());
    std::fs::write(&video, b"x").unwrap();
    let job = ai_change_job("file:ab".into(), 1, plan, &kept).unwrap();
    let args = args(&job);
    assert_eq!(
        args[..5],
        [
            "--cut-file",
            &video.to_string_lossy(),
            "--file-id",
            "ab",
            "--ai-plan"
        ]
    );
    let written = std::fs::read_to_string(&args[5]).unwrap();
    assert_eq!(written, r#"{"hook":"A","segments":[]}"#);
}

#[test]
fn an_own_video_is_rendered_again_from_its_source() {
    let tmp = tempfile::tempdir().unwrap();
    let video = tmp.path().join("raid.mp4");
    let subtitled = Job::own_video(video.clone());
    let cut = Job::own_cut(video.clone());
    let again = |job: &Job, kept| own_video_again(job.vod_id.clone(), kept, tmp.path());
    assert!(
        again(&subtitled, None).unwrap_err().contains("not known"),
        "no transcript"
    );
    for job in [&subtitled, &cut] {
        let dir = tmp.path().join("files").join(job.own_video_id().unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        let transcript = serde_json::json!({ "source": { "path": video }, "segments": [] });
        std::fs::write(dir.join("transcript.json"), transcript.to_string()).unwrap();
    }
    assert!(again(&subtitled, None).unwrap_err().contains("gone"));
    std::fs::write(&video, b"x").unwrap();
    assert_eq!(again(&subtitled, None).unwrap(), subtitled);

    // The AI's clip comes from its kept plan; without one it must not ask the AI again
    let kept = serde_json::json!({ "source": video, "plan": { "hook": "A" } });
    let job = again(&cut, Some(kept)).unwrap();
    assert_eq!(
        job,
        Job {
            ai_change: Some(AiChange::Plan(serde_json::json!({ "hook": "A" }))),
            ..cut.clone()
        }
    );
    assert!(again(&cut, None).unwrap_err().contains("not kept"));

    let outside = Job::new("file:../x");
    assert!(again(&outside, None).unwrap_err().contains("not an own"));
}

#[test]
fn dropped_files_that_are_no_videos_are_named_and_not_queued() {
    let tmp = tempfile::tempdir().unwrap();
    let [video, text] = ["raid.MP4", "notes.txt"].map(|n| tmp.path().join(n));
    std::fs::write(&video, b"x").unwrap();
    std::fs::write(&text, b"x").unwrap();
    let folder = tmp.path().join("folder.mp4");
    std::fs::create_dir(&folder).unwrap();
    let link = PathBuf::from("https://example.com/a.mp4");
    let checked = check_videos(vec![text.clone(), video.clone(), folder, link]);
    assert_eq!(checked.videos, std::slice::from_ref(&video));
    assert_eq!(checked.rejected, ["notes.txt", "folder.mp4", "a.mp4"]);

    let add = |file: &PathBuf, cut| {
        let video = OwnVideo {
            file: file.clone(),
            prompt: "no zoom ".into(),
        };
        own_video_jobs(vec![video], cut, "-the boss fight")
    };
    assert!(add(&text, true).is_err());
    assert_eq!(add(&video, false).unwrap(), [Job::own_video(video.clone())]);
    let cut = add(&video, true).unwrap().remove(0);
    assert_eq!(cut.ai_prompts, ["-the boss fight", "no zoom"]);
    let cmd = prepare_run(
        &dirs(tmp.path()),
        &settings(tmp.path(), ""),
        &cut,
        None,
        &SelectionHints::default(),
    )
    .unwrap();
    assert_eq!(
        cmd.args[cmd.args.len() - 2..],
        ["--ai-prompt=-the boss fight", "--ai-prompt=no zoom"]
    );
}
