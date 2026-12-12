use super::*;

#[tokio::test]
async fn keep_awake_runs_caffeinate_until_dropped() {
    let pattern = format!("caffeinate -i -w {}", std::process::id());
    let running = || {
        std::process::Command::new("/usr/bin/pgrep")
            .args(["-f", &pattern])
            .output()
            .unwrap()
            .status
            .success()
    };
    let guard = MacOs.keep_awake();
    assert!(running());
    drop(guard);
    assert!(!running());
}

#[test]
fn data_lives_in_application_support_and_has_free_space() {
    let dir = MacOs.local_data_dir().unwrap();
    assert!(dir.ends_with("Library/Application Support/VOD2Clips"));
    assert_eq!(MacOs.config_dir(), Some(dir));
    let tmp = tempfile::tempdir().unwrap();
    let free = MacOs.free_space(&tmp.path().join("not/yet/there")).unwrap();
    assert!(free > 0);
}

#[test]
fn applescript_strings_are_escaped() {
    assert_eq!(
        applescript_string(r#"say "hi" \ bye"#),
        r#""say \"hi\" \\ bye""#
    );
    assert!(terminal_line("echo").contains("do script \"/bin/bash -c "));
}

#[test]
fn the_tool_path_adds_homebrew_with_ffmpeg_full_first() {
    let exists = |d: &Path| {
        ["/opt/homebrew/opt/ffmpeg-full/bin", "/opt/homebrew/bin"].contains(&d.to_str().unwrap())
    };
    let path = super::tool_path(OsStr::new("/usr/bin:/bin:/usr/sbin:/sbin"), exists);
    assert_eq!(
        path,
        "/opt/homebrew/opt/ffmpeg-full/bin:/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin"
    );
    // Nothing is added twice, and an existing order is kept.
    assert_eq!(super::tool_path(&path, exists), path);
    let shell = OsStr::new("/opt/homebrew/bin:/usr/bin:/opt/homebrew/opt/ffmpeg-full/bin");
    assert_eq!(super::tool_path(shell, exists), shell);
    // Without Homebrew nothing changes.
    assert_eq!(
        super::tool_path(OsStr::new("/usr/bin"), |_| false),
        "/usr/bin"
    );
}

#[test]
fn clips_go_to_the_movies_folder() {
    let videos = MacOs.videos_dir().unwrap();
    assert_eq!(videos.file_name().unwrap(), "Movies");
}
