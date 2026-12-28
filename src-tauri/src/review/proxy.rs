//! The editor's proxy (#298, ADR 0012): a part of the source re-encoded so the monitor can seek
//! quickly. H.264 main, 480 px high, 30 fps, a keyframe every half second, AAC, `+faststart`;
//! both `WebView2` and `WKWebView` play it. One proxy per clip in `proxy/`, named
//! `<clip>_<from>_<to>.mp4` with whole VOD seconds.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Height of the proxy's picture.
pub const HEIGHT: u32 = 480;
/// Frames per second; a keyframe every [`KEYFRAME_EVERY`] frames.
pub const FPS: u32 = 30;
pub const KEYFRAME_EVERY: u32 = 15;

/// The whole VOD seconds a proxy for `start`..`end` covers.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the caller checked the times: finite and not negative"
)]
pub fn range(start: f64, end: f64) -> (u64, u64) {
    (start.max(0.0).floor() as u64, end.max(0.0).ceil() as u64)
}

/// The file of clip `number`'s proxy for `from`..`to`.
#[must_use]
pub fn file(folder: &Path, number: usize, from: u64, to: u64) -> PathBuf {
    folder.join(format!("{number:02}_{from}_{to}.mp4"))
}

/// The seconds a proxy file of clip `number` covers, from its name.
fn covered(path: &Path, number: usize) -> Option<(u64, u64)> {
    let name = path.file_name()?.to_str()?.strip_suffix(".mp4")?;
    let mut parts = name.split('_');
    let (n, from, to) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || n.parse::<usize>().ok()? != number {
        return None;
    }
    let (from, to) = (from.parse().ok()?, to.parse().ok()?);
    (from < to).then_some((from, to))
}

/// An existing proxy of clip `number` in `folder` that covers `start`..`end`, with the VOD second
/// at its time 0.
#[must_use]
#[expect(clippy::cast_precision_loss, reason = "seconds of a VOD")]
pub fn find(folder: &Path, number: usize, start: f64, end: f64) -> Option<(PathBuf, u64)> {
    let entries = std::fs::read_dir(folder).ok()?;
    entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| std::fs::metadata(p).is_ok_and(|m| m.len() > 0))
        .find_map(|p| {
            let (from, to) = covered(&p, number)?;
            (from as f64 <= start && to as f64 >= end).then_some((p, from))
        })
}

/// Removes the other proxies of clip `number` in `folder`, and unfinished ones.
pub fn remove_others(folder: &Path, number: usize, keep: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for path in entries.filter_map(Result::ok).map(|e| e.path()) {
        let unfinished = path.to_string_lossy().ends_with(".part.mp4");
        if path != keep && (unfinished || covered(&path, number).is_some()) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Removes every proxy of clip `number` in `folder` (the clip was deleted, #299).
pub fn remove_clip(folder: &Path, number: usize) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for path in entries.filter_map(Result::ok).map(|e| e.path()) {
        if covered(&path, number).is_some() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// The `proxy/` folders below the app's `data` folder: one per VOD, and one per Twitch clip in
/// `clips/`.
#[must_use]
pub fn folders(data: &Path) -> Vec<PathBuf> {
    let subdirs = |dir: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                    .map(|e| e.path())
                    .collect()
            })
            .unwrap_or_default()
    };
    subdirs(data)
        .into_iter()
        .chain(subdirs(&data.join("clips")))
        .map(|d| d.join("proxy"))
        .filter(|p| p.is_dir())
        .collect()
}

/// Bytes the proxies below `data` take.
#[must_use]
pub fn usage(data: &Path) -> u64 {
    folders(data)
        .iter()
        .filter_map(|f| std::fs::read_dir(f).ok())
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|e| e.metadata().ok())
        .filter(std::fs::Metadata::is_file)
        .map(|m| m.len())
        .sum()
}

/// Deletes every proxy below `data`; returns the bytes freed. The editor makes them again when a
/// clip is opened.
///
/// # Errors
/// A proxy folder that cannot be removed.
pub fn delete_all(data: &Path) -> std::io::Result<u64> {
    let freed = usage(data);
    for folder in folders(data) {
        std::fs::remove_dir_all(folder)?;
    }
    Ok(freed)
}

/// ffmpeg's arguments for `length` seconds of `source` from `seek` seconds into `out`.
///
/// The picture of a downloaded section can start later than its sound (measured: 1 s). The gap is filled with the
/// first picture and silence: a file that does not start at 0 is read at other times by ffmpeg's
/// `-ss` and the webview's audio decoder than by its player.
#[must_use]
pub fn ffmpeg_args(source: &Path, seek: f64, length: f64, out: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["-v", "error", "-y", "-ss", &format!("{seek:.3}"), "-i"]
        .iter()
        .map(OsString::from)
        .collect();
    args.push(source.into());
    let keyframes = KEYFRAME_EVERY.to_string();
    args.extend(
        [
            "-t",
            &format!("{length:.3}"),
            "-map",
            "0:v:0",
            "-map",
            "0:a:0?",
            "-vf",
            &format!("scale=-2:{HEIGHT},fps={FPS}:start_time=0,format=yuv420p"),
            "-af",
            "aresample=async=1:first_pts=0",
            "-c:v",
            "libx264",
            "-profile:v",
            "main",
            "-preset",
            "veryfast",
            "-crf",
            "26",
            "-g",
            &keyframes,
            "-keyint_min",
            &keyframes,
            "-sc_threshold",
            "0",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-ac",
            "2",
            "-movflags",
            "+faststart",
            "-map_chapters",
            "-1",
        ]
        .iter()
        .map(OsString::from),
    );
    args.push(out.into());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_range_is_widened_to_whole_seconds() {
        assert_eq!(range(3694.6, 3785.2), (3694, 3786));
        assert_eq!(range(-1.0, 12.0), (0, 12));
    }

    #[test]
    fn a_proxy_is_found_only_for_its_clip_and_when_it_covers_the_range() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path();
        let proxy = file(folder, 1, 3690, 3790);
        std::fs::write(&proxy, b"video").unwrap();
        std::fs::write(file(folder, 2, 0, 9999), b"video").unwrap();
        std::fs::write(file(folder, 3, 3690, 3790), b"").unwrap(); // empty: unfinished
        std::fs::write(folder.join("01_3690_3790.part.mp4"), b"part").unwrap();

        assert_eq!(find(folder, 1, 3695.0, 3785.0), Some((proxy.clone(), 3690)));
        assert_eq!(find(folder, 1, 3689.5, 3785.0), None);
        assert_eq!(find(folder, 1, 3695.0, 3790.5), None);
        assert_eq!(find(folder, 3, 3695.0, 3785.0), None);
        assert_eq!(find(&folder.join("missing"), 1, 0.0, 1.0), None);

        let newer = file(folder, 1, 3680, 3800);
        std::fs::write(&newer, b"video").unwrap();
        remove_others(folder, 1, &newer);
        assert!(newer.is_file());
        assert!(!proxy.exists());
        assert!(!folder.join("01_3690_3790.part.mp4").exists());
        assert!(file(folder, 2, 0, 9999).is_file(), "other clips stay");
    }

    #[test]
    fn names_of_other_files_are_not_proxies() {
        for name in [
            "01_5.mp4",
            "01_9_5.mp4",
            "1_2_3_4.mp4",
            "x_1_2.mp4",
            "01_1_2.mkv",
        ] {
            assert_eq!(covered(Path::new(name), 1), None, "{name}");
        }
        assert_eq!(covered(Path::new("1_1_2.mp4"), 1), Some((1, 2)));
    }

    #[test]
    fn ffmpeg_makes_a_proxy_with_short_keyframe_intervals() {
        let ok = std::process::Command::new("ffmpeg")
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success());
        if !ok {
            eprintln!("ffmpeg not on PATH, skipped");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("section.mp4");
        let made = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .arg("testsrc=size=1280x720:rate=60:duration=4")
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=4"])
            .args(["-g", "240", "-pix_fmt", "yuv420p", "-shortest"])
            .arg(&source)
            .status()
            .unwrap();
        assert!(made.success());
        let out = file(tmp.path(), 1, 1, 3);
        let status = std::process::Command::new("ffmpeg")
            .args(ffmpeg_args(&source, 1.0, 2.0, &out))
            .status()
            .unwrap();
        assert!(status.success());

        let probe = std::process::Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-skip_frame",
                "nokey",
            ])
            .args(["-show_entries", "frame=pts_time:stream=height,codec_name"])
            .args(["-of", "csv=p=0"])
            .arg(&out)
            .output();
        let Ok(probe) = probe else {
            eprintln!("ffprobe not on PATH, keyframes not checked");
            return;
        };
        let text = String::from_utf8_lossy(&probe.stdout);
        assert!(text.contains("h264,480"), "{text}");
        let keyframes = text.lines().filter(|l| !l.contains("h264")).count();
        assert!(keyframes >= 4, "a keyframe every half second: {text}");
    }

    #[test]
    fn a_proxy_starts_at_zero_even_if_the_picture_of_its_section_starts_late() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("section.mp4");
        let made = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-itsoffset", "1", "-f", "lavfi", "-i"])
            .arg("testsrc=size=320x180:rate=30:duration=3")
            .args(["-f", "lavfi", "-i", "sine=duration=4"])
            .arg(&source)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            eprintln!("ffmpeg not on PATH, skipped");
            return;
        }
        let out = file(tmp.path(), 1, 0, 4);
        let status = std::process::Command::new("ffmpeg")
            .args(ffmpeg_args(&source, 0.0, 4.0, &out))
            .status()
            .unwrap();
        assert!(status.success());
        let probe = std::process::Command::new("ffprobe")
            .args(["-v", "error", "-show_entries", "stream=start_time"])
            .args(["-of", "csv=p=0"])
            .arg(&out)
            .output();
        let Ok(probe) = probe else {
            eprintln!("ffprobe not on PATH, start not checked");
            return;
        };
        let starts: Vec<f64> = String::from_utf8_lossy(&probe.stdout)
            .lines()
            .filter_map(|l| l.trim().parse().ok())
            .collect();
        assert_eq!(starts, [0.0, 0.0]);
    }

    #[test]
    fn previews_are_counted_and_deleted_per_folder() {
        let data = tempfile::tempdir().unwrap();
        let data = data.path();
        for (dir, name, size) in [
            ("123/proxy", "01_0_60.mp4", 5),
            ("123/proxy", "02_0_60.mp4", 7),
            ("clips/slug/proxy", "01_0_20.mp4", 3),
        ] {
            std::fs::create_dir_all(data.join(dir)).unwrap();
            std::fs::write(data.join(dir).join(name), vec![0; size]).unwrap();
        }
        std::fs::write(data.join("123/vod.mp4"), vec![0; 100]).unwrap();
        assert_eq!(usage(data), 15);

        remove_clip(&data.join("123/proxy"), 1);
        assert!(!data.join("123/proxy/01_0_60.mp4").exists());
        assert!(data.join("123/proxy/02_0_60.mp4").exists());

        assert_eq!(delete_all(data).unwrap(), 10);
        assert_eq!(usage(data), 0);
        assert!(data.join("123/vod.mp4").exists(), "only proxies go");
    }
}
