#![allow(unsafe_code)] // libc::kill to check processes

use std::time::Duration;

use tokio::io::{AsyncBufReadExt as _, BufReader};

use super::*;

fn alive(pid: libc::pid_t) -> bool {
    // SAFETY: signal 0 only checks whether the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

async fn gone(pid: libc::pid_t) -> bool {
    for _ in 0..40 {
        if !alive(pid) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

#[tokio::test]
async fn terminating_the_group_ends_grandchildren_too() {
    let mut cmd = tokio::process::Command::new("/bin/sh");
    cmd.args(["-c", "sleep 30 & echo $!; wait"])
        .stdout(Stdio::piped());
    MacOs.prepare(&mut cmd);
    let mut child = cmd.spawn().unwrap();
    let group = MacOs.contain(&child).unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .await
        .unwrap();
    let grandchild: libc::pid_t = line.trim().parse().unwrap();
    assert!(alive(grandchild));

    group.terminate().unwrap();
    assert!(!child.wait().await.unwrap().success());
    assert!(gone(grandchild).await, "the sleep in the group is gone");
    group.terminate().expect("an empty group is fine");
}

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

#[tokio::test]
async fn the_terminal_command_runs_the_program_and_signals_the_end() {
    let tmp = tempfile::tempdir().unwrap();
    let done = tmp.path().join("done");
    let out = tmp.path().join("it's \"out\".txt");
    let command = terminal_command(
        Path::new("/bin/sh"),
        &[
            "-c",
            "printf '%s' \"$1\" > \"$2\"",
            "sh",
            "a 'b' \"c\" $HOME",
            &out.to_string_lossy(),
        ],
        &done,
    );
    let status = tokio::process::Command::new("/bin/sh")
        .args(["-c", &command])
        .status()
        .await
        .unwrap();
    assert!(status.success());
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        "a 'b' \"c\" $HOME",
        "arguments arrive unchanged"
    );
    assert!(done.exists(), "the end is signalled");
}

#[test]
fn applescript_strings_are_escaped() {
    assert_eq!(
        applescript_string(r#"say "hi" \ bye"#),
        r#""say \"hi\" \\ bye""#
    );
    let script = waiter_script("echo 'x'", Path::new("/tmp/d one"));
    assert!(script.contains("do script \\\"echo 'x'\\\"") || script.contains("do script \"echo"));
    assert!(script.contains("'/tmp/d one'"));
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
