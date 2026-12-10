use super::*;

fn ffmpeg() -> Option<PathBuf> {
    let ok = std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success());
    ok.then(|| PathBuf::from("ffmpeg"))
}

#[test]
fn only_paths_inside_the_folder_count() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    std::fs::create_dir_all(out.join("vod/ohne_musik")).unwrap();
    let clip = out.join("vod/ohne_musik/01_a.mp4");
    std::fs::write(&clip, b"x").unwrap();
    let outside = tmp.path().join("secret.txt");
    std::fs::write(&outside, b"x").unwrap();
    assert!(inside(&out, &clip));
    assert!(!inside(&out, &outside));
    assert!(!inside(&out, &out.join("vod/../../secret.txt")));
    assert!(!inside(&out, &out.join("missing.mp4")));
}

#[test]
fn the_resolve_package_sits_next_to_the_clip_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let vod = tmp.path().join("2026-12-10_1");
    std::fs::create_dir_all(vod.join("resolve/01_a")).unwrap();
    let clip = Clip {
        vod_id: "1".into(),
        index: 1,
        title: String::new(),
        hook: String::new(),
        caption: String::new(),
        start: 0.0,
        end: 1.0,
        clean_file: Some(
            vod.join("ohne_musik/01_a.mp4")
                .to_string_lossy()
                .into_owned(),
        ),
        music_file: None,
        created_at: 0,
    };
    assert_eq!(resolve_dir(&clip), Some(vod.join("resolve/01_a")));
    let mut other = clip;
    other.clean_file = Some(
        vod.join("ohne_musik/02_b.mp4")
            .to_string_lossy()
            .into_owned(),
    );
    assert_eq!(resolve_dir(&other), None);
}

#[test]
fn a_thumbnail_is_made_once_and_remade_when_the_video_changes() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not on PATH, skipped");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let video = tmp.path().join("clip.mp4");
    let made = std::process::Command::new(&ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=1080x1920:rate=30:duration=2",
        ])
        .args(["-pix_fmt", "yuv420p"])
        .arg(&video)
        .status()
        .unwrap();
    assert!(made.success());
    let cache = tmp.path().join("thumbs");
    let first = thumbnail(&ffmpeg, &video, &cache).unwrap();
    assert!(first.is_file());
    let bytes = std::fs::read(&first).unwrap();
    assert_eq!(&bytes[..2], [0xFF, 0xD8], "a JPEG");
    // Cached: the same file, not rendered again.
    std::fs::write(&first, b"cached").unwrap();
    assert_eq!(thumbnail(&ffmpeg, &video, &cache).unwrap(), first);
    assert_eq!(std::fs::read(&first).unwrap(), b"cached");

    let broken = tmp.path().join("broken.mp4");
    std::fs::write(&broken, b"not a video").unwrap();
    let err = thumbnail(&ffmpeg, &broken, &cache).unwrap_err();
    assert!(err.contains("thumbnail"), "{err}");
    assert_eq!(
        std::fs::read_dir(&cache).unwrap().count(),
        1,
        "no half files left"
    );
}
