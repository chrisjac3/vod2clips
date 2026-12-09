use std::collections::BTreeMap;
use std::io;

use tokio::process::{Child, Command};

use super::*;
use crate::platform::{self, Guard, ProcessGroup};

/// The real platform, with a fixed answer for the scheduled task.
struct Task(bool);

impl Platform for Task {
    fn prepare(&self, cmd: &mut Command) {
        platform::current().prepare(cmd);
    }
    fn contain(&self, child: &Child) -> io::Result<Box<dyn ProcessGroup>> {
        platform::current().contain(child)
    }
    fn keep_awake(&self) -> Guard {
        platform::current().keep_awake()
    }
    fn hide_console(&self, cmd: &mut Command) {
        platform::current().hide_console(cmd);
    }
    fn open_terminal(&self, program: &Path, args: &[&str]) -> io::Result<Child> {
        platform::current().open_terminal(program, args)
    }
    fn has_nvidia_gpu(&self) -> bool {
        false
    }
    fn local_data_dir(&self) -> Option<PathBuf> {
        platform::current().local_data_dir()
    }
    fn config_dir(&self) -> Option<PathBuf> {
        platform::current().config_dir()
    }
    fn free_space(&self, path: &Path) -> Option<u64> {
        platform::current().free_space(path)
    }
    fn scheduled_task_exists(&self, name: &str) -> bool {
        assert_eq!(name, SCHEDULED_TASK);
        self.0
    }
}

fn write(path: &Path, data: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, data).unwrap();
}

/// A made-up installation in the original layout.
fn installation(root: &Path, elsewhere: &Path) {
    let config = serde_json::json!({
        "channel": "examplechannel",
        "clips_per_vod": 3,
        "overlay": { "enabled": true, "file": "assets/overlay/Overlay.png" },
        "endcard": elsewhere.join("end.mp4"),
        "unknown_key": 1,
    });
    write(&root.join("config.json"), config.to_string().as_bytes());
    write(&root.join("assets/musik/calm.mp3"), b"music");
    write(&root.join("assets/musik/.youtube_archiv.txt"), b"ids");
    write(&root.join("assets/sfx/boom.wav"), b"boom");
    write(&root.join("assets/fonts/Anton-Regular.ttf"), b"font");
    write(&root.join("assets/overlay/Overlay.png"), b"png");
    write(&root.join("assets/endcard.mp4"), b"endcard");
    write(&root.join("prompts/highlights.md"), b"Kanal {channel}");
    write(
        &root.join("data/state.json"),
        br#"{"done": ["111", "222"]}"#,
    );
    write(&root.join("data/111/transcript.json"), b"{}");
    std::fs::create_dir_all(root.join("output/2026-12-05_333")).unwrap();
    std::fs::create_dir_all(root.join("output/2026-12-06_222")).unwrap();
    std::fs::create_dir_all(root.join("output/misc_notes")).unwrap();
    write(&root.join("output/readme.txt"), b"x");
    write(&elsewhere.join("end.mp4"), b"outside");
}

/// Relative path → SHA-256 of every file below `root`.
fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path.clone());
                out.insert(rel(&path, root) + "/", Vec::new());
            } else {
                out.insert(rel(&path, root), hash(&path).unwrap());
            }
        }
    }
    out
}

struct Setup {
    _tmp: tempfile::TempDir,
    src: PathBuf,
    targets: Targets,
}

fn setup() -> Setup {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("TikTok");
    installation(&src, &tmp.path().join("elsewhere"));
    let app = tmp.path().join("app");
    let targets = Targets {
        assets: app.join("assets"),
        prompts: app.join("prompts"),
    };
    Setup {
        _tmp: tmp,
        src,
        targets,
    }
}

#[test]
fn import_copies_assets_marks_done_vods_and_leaves_the_source_untouched() {
    let s = setup();
    let before = snapshot(&s.src);
    let db = Db::open_in_memory().unwrap();
    let (config, report) = import(&s.src, &s.targets, &db, 1000, &Task(true)).unwrap();
    assert_eq!(snapshot(&s.src), before, "source tree changed");

    let a = &s.targets.assets;
    assert_eq!(
        std::fs::read(a.join("music/calm.mp3")).unwrap(),
        b"music",
        "musik becomes music"
    );
    assert_eq!(std::fs::read(a.join("sfx/boom.wav")).unwrap(), b"boom");
    assert_eq!(std::fs::read(a.join("endcard.mp4")).unwrap(), b"endcard");
    assert_eq!(
        std::fs::read(a.join("imported/end.mp4")).unwrap(),
        b"outside"
    );
    assert!(!a.join("music/.youtube_archiv.txt").exists());
    let outside = rel(&s.src.parent().unwrap().join("elsewhere/end.mp4"), &s.src);
    assert_eq!(
        report.copied,
        [
            "assets/endcard.mp4",
            "assets/sfx/boom.wav",
            "assets/overlay/Overlay.png",
            "assets/musik/calm.mp3",
            "assets/fonts/Anton-Regular.ttf",
            &outside,
            "prompts/highlights.md",
        ]
    );
    assert_eq!(
        report.skipped,
        [Skipped {
            path: "assets/musik/.youtube_archiv.txt".into(),
            reason: "hidden file".into()
        }]
    );

    assert_eq!(config.pipeline.channel, "examplechannel");
    assert_eq!(config.pipeline.clips_per_vod, 3);
    assert_eq!(config.pipeline.overlay.file, "overlay/Overlay.png");
    assert_eq!(config.pipeline.endcard, "imported/end.mp4");
    assert!(
        config.pipeline.extra.contains_key("unknown_key"),
        "unknown keys survive"
    );
    assert_eq!(report.prompt, Some(s.targets.prompts.join("highlights.md")));

    assert_eq!(report.done_vods, ["111", "222", "333"]);
    for id in ["111", "222", "333"] {
        let vod = db.vod(id).unwrap().unwrap();
        assert_eq!(
            (vod.status, vod.channel.as_str()),
            (VodStatus::Done, "examplechannel")
        );
    }
    assert!(db.vod("misc").unwrap().is_none());
    assert!(report.scheduled_task);
}

#[test]
fn importing_again_copies_nothing_and_keeps_changed_targets() {
    let s = setup();
    let db = Db::open_in_memory().unwrap();
    db.upsert_vod("111", "examplechannel", "Known title", Some(5), Some(60), 1)
        .unwrap();
    import(&s.src, &s.targets, &db, 1000, &Task(false)).unwrap();
    assert_eq!(
        db.vod("111").unwrap().unwrap().title,
        "Known title",
        "existing VOD data is kept"
    );

    std::fs::write(s.targets.assets.join("sfx/boom.wav"), b"edited in the app").unwrap();
    let (_, again) = import(&s.src, &s.targets, &db, 2000, &Task(false)).unwrap();
    assert_eq!(again.copied, Vec::<String>::new());
    assert_eq!(again.conflicts, ["assets/sfx/boom.wav"]);
    assert_eq!(again.unchanged.len(), 6);
    assert_eq!(
        std::fs::read(s.targets.assets.join("sfx/boom.wav")).unwrap(),
        b"edited in the app"
    );
    assert!(!again.scheduled_task);
}

#[test]
fn a_folder_without_config_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();
    let targets = Targets {
        assets: tmp.path().join("a"),
        prompts: tmp.path().join("p"),
    };
    let err = import(tmp.path(), &targets, &db, 0, &Task(false)).unwrap_err();
    assert!(matches!(err, ImportError::NotAnInstallation(_)), "{err}");
    assert!(!targets.assets.exists());
}

#[test]
fn missing_referenced_files_are_reported() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("TikTok");
    write(
        &src.join("config.json"),
        br#"{"overlay": {"file": "pics/missing.png"}, "endcard": ""}"#,
    );
    let db = Db::open_in_memory().unwrap();
    let targets = Targets {
        assets: tmp.path().join("a"),
        prompts: tmp.path().join("p"),
    };
    let (config, report) = import(&src, &targets, &db, 0, &Task(false)).unwrap();
    assert_eq!(config.pipeline.overlay.file, "pics/missing.png");
    assert_eq!(config.pipeline.endcard, "");
    assert_eq!(
        report.skipped,
        [Skipped {
            path: "pics/missing.png".into(),
            reason: "referenced in config.json but not found".into()
        }]
    );
    assert_eq!(report.prompt, None);
    assert_eq!(report.done_vods, Vec::<String>::new());
}

/// Size and modification time of every file below `root`, plus the content hash of the files the
/// import reads.
fn metadata_snapshot(root: &Path) -> BTreeMap<String, (u64, std::time::SystemTime, Vec<u8>)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let meta = entry.metadata().unwrap();
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            let name = rel(&path, root);
            let read = ["config.json", "data/state.json"].contains(&name.as_str())
                || name.starts_with("assets/")
                || name.starts_with("prompts/");
            let digest = if read {
                hash(&path).unwrap()
            } else {
                Vec::new()
            };
            out.insert(name, (meta.len(), meta.modified().unwrap(), digest));
        }
    }
    out
}

/// Import a real installation into a temp folder. Only reads the source:
/// `$env:VOD2CLIPS_IMPORT_SRC='I:\…\TikTok'; cargo test real_import -- --ignored --nocapture`
#[test]
#[ignore = "needs VOD2CLIPS_IMPORT_SRC"]
fn real_import() {
    let src =
        PathBuf::from(std::env::var_os("VOD2CLIPS_IMPORT_SRC").expect("VOD2CLIPS_IMPORT_SRC"));
    let before = metadata_snapshot(&src);
    let tmp = tempfile::tempdir().unwrap();
    let targets = Targets {
        assets: tmp.path().join("assets"),
        prompts: tmp.path().join("prompts"),
    };
    let db = Db::open_in_memory().unwrap();
    let start = std::time::Instant::now();
    let (config, report) = import(&src, &targets, &db, 0, platform::current().as_ref()).unwrap();
    println!(
        "{:?}: copied {}, skipped {}, done VODs {}, prompt {}, problems {:?}, scheduled task {}",
        start.elapsed(),
        report.copied.len(),
        report.skipped.len(),
        report.done_vods.len(),
        report.prompt.is_some(),
        report.config_problems,
        report.scheduled_task
    );
    println!(
        "overlay {:?}, endcard {:?}",
        config.pipeline.overlay.file, config.pipeline.endcard
    );
    for s in &report.skipped {
        println!("skipped {}: {}", s.path, s.reason);
    }
    assert_eq!(metadata_snapshot(&src), before, "the source changed");
    println!("{} source files unchanged", before.len());
}
