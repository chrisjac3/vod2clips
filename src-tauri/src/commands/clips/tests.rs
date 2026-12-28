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
    let first = thumbnail(&ffmpeg, &video, &cache, THUMB_WIDTH).unwrap();
    assert!(first.is_file());
    let bytes = std::fs::read(&first).unwrap();
    assert_eq!(&bytes[..2], [0xFF, 0xD8], "a JPEG");
    // Cached: the same file, not rendered again.
    std::fs::write(&first, b"cached").unwrap();
    assert_eq!(
        thumbnail(&ffmpeg, &video, &cache, THUMB_WIDTH).unwrap(),
        first
    );
    assert_eq!(std::fs::read(&first).unwrap(), b"cached");

    // A larger one for the settings previews (#165) is its own file.
    let large = thumbnail(&ffmpeg, &video, &cache, 432).unwrap();
    assert_ne!(large, first);
    assert_eq!(jpeg_width(&std::fs::read(&large).unwrap()), Some(432));
    std::fs::remove_file(&large).unwrap();

    let broken = tmp.path().join("broken.mp4");
    std::fs::write(&broken, b"not a video").unwrap();
    let err = thumbnail(&ffmpeg, &broken, &cache, THUMB_WIDTH).unwrap_err();
    assert!(err.contains("thumbnail"), "{err}");
    assert_eq!(
        std::fs::read_dir(&cache).unwrap().count(),
        1,
        "no half files left"
    );
}

/// Width in a baseline JPEG's start-of-frame header.
fn jpeg_width(bytes: &[u8]) -> Option<u16> {
    let at = bytes.windows(2).position(|w| w == [0xFF, 0xC0])?;
    Some(u16::from_be_bytes([
        *bytes.get(at + 7)?,
        *bytes.get(at + 8)?,
    ]))
}

#[test]
fn resolve_is_offered_only_the_chosen_clip() {
    let tmp = tempfile::tempdir().unwrap();
    let package = tmp.path().join("vod/resolve/01_a ]==] b");
    std::fs::create_dir_all(&package).unwrap();
    offer_to_resolve(tmp.path(), &package, "clip:Funny-Ab1").unwrap();
    let path = |p: &Path| p.to_string_lossy().into_owned();
    assert_eq!(
        std::fs::read_to_string(package.join("index.lua")).unwrap(),
        format!(
            "return {{\n  [\"vod\"] = [==[clip_Funny-Ab1]==],\n  [\"clips\"] = {{ [===[{}]===] }}\n}}\n",
            path(&package)
        )
    );
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("resolve_latest.lua")).unwrap(),
        format!("return [===[{}]===]\n", path(&package.join("index.lua")))
    );
}

#[test]
fn the_import_script_gets_the_output_folder_and_the_clip() {
    let tmp = tempfile::tempdir().unwrap();
    let script = tmp.path().join(RESOLVE_SCRIPT);
    let package = tmp.path().join("01_a");
    std::fs::create_dir_all(&package).unwrap();
    assert!(ready_clip(&package, "1").is_err(), "no clip.lua");
    std::fs::write(package.join("clip.lua"), "return {\r\n  1\r\n}\r\n").unwrap();
    let ready = ready_clip(&package, "clip:A").unwrap();
    assert!(!fill_script(&script, Path::new(r"D:\new"), &ready).unwrap());

    std::fs::write(
        &script,
        "-- header\r\nlocal OUTPUT_ROOT = [==[D:\\old]==]\r\nlocal TEMPLATE_BIN = [==[x]==]\r\n\
         -- READY BEGIN\r\nold\r\nolder\r\n-- READY END\r\nlog()\r\n",
    )
    .unwrap();
    assert!(fill_script(&script, Path::new(r"D:\new]]"), &ready).unwrap());
    assert_eq!(
        std::fs::read_to_string(&script).unwrap(),
        "-- header\r\nlocal OUTPUT_ROOT = [==[D:\\new]]]==]\r\nlocal TEMPLATE_BIN = [==[x]==]\r\n\
         -- READY BEGIN\r\nREADY = { [\"vod\"] = [==[clip_A]==], [\"clips\"] = {\n(function()\n\
         return {\n  1\n}\nend)(),\n} }\n-- READY END\r\nlog()\r\n"
    );
    assert!(!fill_script(&script, Path::new(r"D:\new]]"), &ready).unwrap());
}

#[test]
fn the_script_name_and_its_output_line_match_the_core_template() {
    let template = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../core/src/vod2clips_core/resolve")
        .join(RESOLVE_SCRIPT);
    let text = std::fs::read_to_string(template).unwrap();
    assert_eq!(
        text.lines()
            .filter(|l| l.starts_with(OUTPUT_ROOT_LINE))
            .count(),
        1
    );
    for marker in [READY_BEGIN, READY_END] {
        assert_eq!(text.lines().filter(|l| *l == marker).count(), 1, "{marker}");
    }
}

fn clip_with(clean: Option<PathBuf>, music: Option<PathBuf>) -> Clip {
    Clip {
        vod_id: "1".into(),
        index: 1,
        title: "t".into(),
        hook: String::new(),
        caption: String::new(),
        start: 0.0,
        end: 1.0,
        clean_file: clean.map(|p| p.to_string_lossy().into_owned()),
        music_file: music.map(|p| p.to_string_lossy().into_owned()),
        created_at: 0,
    }
}

#[test]
fn deleting_a_clip_removes_its_videos_and_package_only_inside_the_output() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    let vod = out.join("2026-12-10_1");
    for dir in ["ohne_musik", "mit_musik", "ki_schnitt", "resolve/01_a"] {
        std::fs::create_dir_all(vod.join(dir)).unwrap();
    }
    let clean = vod.join("ohne_musik/01_a.mp4");
    let music = vod.join("mit_musik/01_a.mp4");
    let other = vod.join("mit_musik/02_b.mp4");
    let edit = vod.join("ki_schnitt/01_a.mp4");
    let plan = vod.join("ki_schnitt/01_a.json");
    for f in [&clean, &music, &other, &edit, &plan] {
        std::fs::write(f, b"x").unwrap();
    }
    std::fs::write(vod.join("resolve/01_a/clip.xml"), b"x").unwrap();

    let clip = clip_with(Some(clean.clone()), Some(music.clone()));
    assert_eq!(ai_file(&clip), Some(edit.clone()));
    assert_eq!(ai_file(&clip_with(None, Some(other.clone()))), None);
    assert!(delete_files(&clip, &out).unwrap());
    assert!(!edit.exists(), "the AI's edit goes with the clip");
    assert!(!plan.exists(), "and so does its plan (#474)");
    assert!(!clean.exists() && !music.exists());
    assert!(!vod.join("resolve/01_a").exists());
    assert!(other.exists(), "other clips stay");
    // already gone: nothing to do
    assert!(delete_files(&clip_with(Some(clean), None), &out).unwrap());

    let outside = tmp.path().join("elsewhere.mp4");
    std::fs::write(&outside, b"x").unwrap();
    assert!(!delete_files(&clip_with(Some(outside.clone()), None), &out).unwrap());
    assert!(outside.exists(), "never deletes outside the output folder");

    // The drive with the output folder is not connected: the files are not gone, only out of reach
    let away = tmp.path().join("unplugged");
    let lost = clip_with(Some(away.join("vod/ohne_musik/01_a.mp4")), None);
    assert!(delete_files(&lost, &away).is_err());
}

#[test]
fn an_edited_caption_goes_into_the_kept_ai_edit() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("ki_schnitt/a.json");
    let clip = Clip {
        vod_id: "file:1".into(),
        index: 1,
        title: "a".into(),
        hook: "HOOK".into(),
        caption: "Edited\n#tag".into(),
        start: 0.0,
        end: 9.0,
        clean_file: Some(
            tmp.path()
                .join("ohne_musik/a.mp4")
                .to_string_lossy()
                .into_owned(),
        ),
        music_file: None,
        created_at: 0,
    };
    caption_into_plan(&clip).unwrap(); // no kept edit
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        &file,
        r#"{"source": "v.mp4", "words": [], "plan": {"hook": "H", "caption": "By the AI"}}"#,
    )
    .unwrap();
    caption_into_plan(&clip).unwrap();
    let kept: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(kept["plan"]["caption"], "Edited\n#tag");
    assert_eq!(
        (&kept["plan"]["hook"], &kept["source"]),
        (&"H".into(), &"v.mp4".into())
    );
}
