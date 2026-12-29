//! End-to-end run (#11): the real core renders clips from a synthetic lavfi video, driven through
//! the sidecar manager. No network, no Whisper, no claude: download, transcript and selection are
//! pre-seeded in the data folder, so the core skips those stages exactly as on a resumed run.
//!
//! Needs ffmpeg/ffprobe on PATH and a synced core (`uv sync --frozen` in `core/`), so it is ignored
//! by default: `cargo test --test e2e -- --ignored`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use vod2clips_lib::platform;
use vod2clips_lib::protocol::{Envelope, Event, StageName, StageState};
use vod2clips_lib::sidecar::{self, CoreCommand};

const VOD: &str = "1234567890";
// Short clips keep the run well under the CI budget; length rules only apply to fresh selections.
const CLIPS: [(f64, f64, &str); 2] = [(5.0, 9.0, "first moment"), (30.0, 34.0, "second moment")];

fn ffmpeg(args: &[&str]) {
    let status = Command::new("ffmpeg")
        .args(["-y", "-v", "error"])
        .args(args)
        .status()
        .expect("ffmpeg on PATH");
    assert!(status.success(), "ffmpeg {args:?}");
}

fn duration(file: &Path) -> f64 {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(file)
        .output()
        .expect("ffprobe on PATH");
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .expect("duration")
}

fn size(file: &Path) -> String {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=s=x:p=0",
        ])
        .arg(file)
        .output()
        .expect("ffprobe on PATH");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write_json(path: &Path, value: &serde_json::Value) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
}

/// Data folder as a previous run would have left it, plus assets and a config file.
fn seed(root: &Path) -> PathBuf {
    let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core");
    let vod_dir = root.join("data").join(VOD);
    std::fs::create_dir_all(&vod_dir).unwrap();
    std::fs::create_dir_all(root.join("assets/music")).unwrap();
    let video = vod_dir.join("vod.mp4");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=1920x1080:rate=30:duration=60",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=60",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-c:a",
        "aac",
        "-shortest",
        video.to_str().unwrap(),
    ]);
    // > 1 MB, so the pipeline picks it as background music for both clips.
    let music = root.join("assets/music/test-tone.wav");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=220:duration=60",
        "-ac",
        "2",
        music.to_str().unwrap(),
    ]);

    write_json(&vod_dir.join("chat.json"), &json!({ "comments": [] }));
    let words: Vec<_> = (1..59)
        .map(|t| json!({ "start": f64::from(t), "end": f64::from(t) + 0.4, "word": format!(" wort{t}") }))
        .collect();
    write_json(
        &vod_dir.join("transcript.json"),
        &json!({ "full": true, "spans": [[0, 60]], "segments": [{ "start": 1.0, "end": 59.0, "text": "test", "words": words }] }),
    );
    let selection: Vec<_> = CLIPS
        .iter()
        .map(|(start, end, title)| {
            json!({ "start": start, "end": end, "title": title, "overlay": title.to_uppercase(),
                    "caption": format!("{title} #test"), "reason": "e2e", "sfx_paths": [] })
        })
        .collect();
    write_json(&vod_dir.join("selection.json"), &json!(selection));

    let mut cfg: serde_json::Value = serde_json::from_slice(
        &std::fs::read(core.join("tests/fixtures/pipeline_config.json")).unwrap(),
    )
    .unwrap();
    cfg["layout"] = json!("blur"); // no face detection on a test pattern
    cfg["encoder"] = json!("libx264"); // no GPU in CI
    cfg["overlay"]["enabled"] = json!(false);
    cfg["keep_vod"] = json!(true);
    cfg["resolve_export"]["enabled"] = json!(true);
    cfg["paths"] = json!({
        "data": "data", "output": "output", "logs": "logs", "assets": "assets", "models": "models",
        "resolve_scripts": "resolve-scripts",
    });
    let config = root.join("config.json");
    write_json(&config, &cfg);
    config
}

fn core_command(root: &Path, config: PathBuf) -> CoreCommand {
    let core_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core");
    CoreCommand {
        program: "uv".into(),
        args: ["run", "--frozen", "--project"]
            .into_iter()
            .map(OsString::from)
            .chain([core_dir.into_os_string()])
            .chain(["vod2clips-core", "run", "--json", "--config"].map(OsString::from))
            .chain([config.into_os_string()])
            .chain(["--vod", VOD].map(OsString::from))
            .collect(),
        cwd: Some(root.to_path_buf()),
        env: Vec::new(),
    }
}

/// Run the core through the sidecar manager; returns its exit code and every event it sent.
async fn run_core(cmd: &CoreCommand) -> (Option<i32>, Vec<Envelope>) {
    let events: Arc<Mutex<Vec<Envelope>>> = Arc::default();
    let sink_events = Arc::clone(&events);
    let mut job = sidecar::start(
        cmd,
        &platform::current(),
        Box::new(move |batch| sink_events.lock().unwrap().extend(batch)),
    )
    .expect("start core");
    let Ok(exit_code) = tokio::time::timeout(Duration::from_secs(240), job.wait()).await else {
        let seen = events.lock().unwrap();
        let tail: Vec<_> = seen
            .iter()
            .rev()
            .take(15)
            .map(|e| format!("{:?}", e.event))
            .collect();
        panic!("core did not finish in 240 s; last events (newest first): {tail:#?}");
    };
    tokio::time::sleep(sidecar::UI_INTERVAL * 3).await; // last batch
    let events = events.lock().unwrap().clone();
    (exit_code, events)
}

/// hello → stages … → `clip_done` ×N → `vod_done` → done
fn assert_event_order(events: &[Envelope]) {
    let kinds: Vec<String> = events
        .iter()
        .filter_map(|e| match &e.event {
            Event::Hello { .. } => Some("hello".into()),
            Event::Stage { name, state } => Some(format!("{name:?}:{state:?}")),
            Event::ClipDone { .. } => Some("clip_done".into()),
            Event::VodDone { .. } => Some("vod_done".into()),
            Event::Done { .. } => Some("done".into()),
            Event::Error { .. } => Some("error".into()),
            _ => None,
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "hello",
            "Download:Start",
            "Download:End",
            "Audio:Start",
            "Audio:End",
            "Transcribe:Skip",
            "Select:Skip",
            "Render:Start",
            "clip_done",
            "clip_done",
            "Render:End",
            "Resolve:Start",
            "Resolve:End",
            "Cleanup:Start",
            "Cleanup:End",
            "vod_done",
            "done",
        ],
    );
    assert!(events.iter().any(|e| matches!(
        e.event,
        Event::Progress { stage: StageName::Render, pct, .. } if pct >= 99.0
    )));
    assert!(events.iter().any(|e| matches!(
        e.event,
        Event::Stage {
            name: StageName::Render,
            state: StageState::End
        }
    )));
}

/// Both versions per clip with the clip's length (±0.2 s), captions and the Resolve package.
fn assert_outputs(events: &[Envelope], root: &Path) {
    let clips: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.event {
            Event::ClipDone {
                start, end, files, ..
            } => Some((*start, *end, files.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(clips.len(), CLIPS.len());
    for (start, end, files) in &clips {
        assert_eq!(files.len(), 2, "clean and music version: {files:?}");
        for file in files {
            let got = duration(Path::new(file));
            assert!(
                (got - (end - start)).abs() <= 0.2,
                "{file}: {got:.2} s, expected {:.2} s",
                end - start
            );
            assert_eq!(
                size(Path::new(file)),
                "1080x1920",
                "{file}: vertical full HD"
            );
        }
    }
    let out_dir = events
        .iter()
        .find_map(|e| match &e.event {
            Event::VodDone { out_dir, clips } => {
                assert_eq!(*clips as usize, CLIPS.len());
                Some(PathBuf::from(out_dir))
            }
            _ => None,
        })
        .expect("vod_done");
    let captions = || std::fs::read_to_string(out_dir.join("captions.md")).unwrap();
    assert!(captions().contains("FIRST MOMENT"));
    // The app finds a clip in the core's list (#492)
    let name = Path::new(&clips[0].2[0]).file_name().unwrap();
    vod2clips_lib::review::set_listed_caption(&out_dir, &name.to_string_lossy(), "Edited #clip")
        .unwrap();
    assert!(captions().contains("- Caption: Edited #clip"));
    assert!(out_dir.join("resolve/index.lua").exists());
    // Every package also has the timeline for Premiere Pro (#129)
    let packages: Vec<_> = std::fs::read_dir(out_dir.join("resolve"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .collect();
    assert_ne!(packages.len(), 0);
    for package in &packages {
        let xml = std::fs::read_to_string(package.join("clip.xml")).unwrap();
        assert!(
            xml.contains("<xmeml version=\"4\">"),
            "{}",
            package.display()
        );
    }
    assert!(root.join("resolve-scripts/VOD2Clips Import.lua").exists());
    assert!(root.join("data/state.json").exists());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs ffmpeg and a synced core; run with --ignored (CI job E2E)"]
async fn core_renders_clips_from_a_synthetic_vod() {
    let _ = tracing_subscriber::fmt().with_test_writer().try_init(); // core stderr in the test output
    let tmp = tempfile::tempdir().unwrap();
    let config = seed(tmp.path());
    let (exit_code, events) = run_core(&core_command(tmp.path(), config)).await;
    let errors: Vec<_> = events
        .iter()
        .filter(|e| matches!(e.event, Event::Error { .. }))
        .collect();
    assert_eq!(exit_code, Some(0), "exit code; errors: {errors:?}");
    assert_event_order(&events);
    assert_outputs(&events, tmp.path());
}
