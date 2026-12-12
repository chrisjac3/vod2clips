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
    cmd.process_group(0);
    let mut child = cmd.spawn().unwrap();
    let group = contain(&child).unwrap();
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
async fn the_terminal_command_runs_the_program_and_signals_the_end() {
    let tmp = tempfile::tempdir().unwrap();
    let done = tmp.path().join("done");
    let out = tmp.path().join("it's \"out\".txt");
    let script = terminal_script(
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
    let status = tokio::process::Command::new("/bin/bash")
        .args(["-c", &script])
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

#[tokio::test]
async fn the_waiter_ends_with_the_window_or_when_none_opens() {
    let tmp = tempfile::tempdir().unwrap();
    let done = tmp.path().join("it's done");
    // Like gnome-terminal: the command returns at once, the window closes later.
    let open = format!(
        "(sleep 1; touch {}) &",
        shell_quote(&done.to_string_lossy())
    );
    let open = format!("/bin/sh -c {}", shell_quote(&open));
    let mut waiter = spawn_waiter(&waiter_script(&open, &done)).unwrap();
    assert!(waiter.wait().await.unwrap().success());
    assert!(!done.exists(), "cleaned up");
    let mut waiter = spawn_waiter(&waiter_script("false", &done)).unwrap();
    assert_eq!(waiter.wait().await.unwrap().code(), Some(1));
}
