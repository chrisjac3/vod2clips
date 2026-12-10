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

    let cmd = prepare_run(
        &dirs,
        &settings(tmp.path(), "examplechannel"),
        &job(true),
        Some("C:/claude.exe".into()),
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
fn a_run_without_reselect_has_no_flag() {
    let tmp = tempfile::tempdir().unwrap();
    let cmd = prepare_run(
        &dirs(tmp.path()),
        &settings(tmp.path(), "examplechannel"),
        &job(false),
        None,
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
    let err = prepare_run(&dirs, &settings(tmp.path(), ""), &job(false), None).unwrap_err();
    assert!(err.contains("channel"), "{err}");

    std::fs::remove_file(&dirs.core_exe).unwrap();
    let err = prepare_run(
        &dirs,
        &settings(tmp.path(), "examplechannel"),
        &job(false),
        None,
    )
    .unwrap_err();
    assert!(err.contains("Python environment"), "{err}");
}
