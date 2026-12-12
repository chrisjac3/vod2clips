//! macOS (#37): process groups with `killpg`, keep-awake with `caffeinate`, data in
//! `~/Library/Application Support/VOD2Clips`, the Claude login in a Terminal.app window, the
//! daily check as a launchd agent.
#![allow(unsafe_code)] // libc calls (killpg, statvfs); each is documented below.

use std::ffi::{CString, OsStr, OsString};
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use super::launchd::{self, When};
use super::{Editor, Guard, Launch, Platform, ProcessGroup, ensure_not_legacy, newest_premiere};

pub struct MacOs;

/// How long the login terminal is waited for at most.
const TERMINAL_WAIT_SECONDS: u32 = 30 * 60;

/// The core and everything it starts run in their own process group (its id is the core's pid).
struct Group(libc::pid_t);

impl ProcessGroup for Group {
    fn terminate(&self) -> io::Result<()> {
        // SAFETY: plain syscall with a group id we created.
        if unsafe { libc::killpg(self.0, libc::SIGKILL) } == 0 {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        // ESRCH: the whole group has exited already.
        if err.raw_os_error() == Some(libc::ESRCH) {
            Ok(())
        } else {
            Err(err)
        }
    }
}

/// Stops `caffeinate` when dropped.
struct Awake(std::process::Child);

impl Drop for Awake {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn app_support() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(
        home.join("Library")
            .join("Application Support")
            .join(crate::APP_NAME),
    )
}

/// `text` as one argument for `sh`.
fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// `text` as an `AppleScript` string literal.
fn applescript_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', r"\\").replace('"', "\\\""))
}

/// The shell line for the Terminal window: runs the program and creates `done` when the shell
/// ends, also when the window is closed early.
fn terminal_command(program: &Path, args: &[&str], done: &Path) -> String {
    let mut line = shell_quote(&program.to_string_lossy());
    for arg in args {
        line.push(' ');
        line.push_str(&shell_quote(arg));
    }
    let trap = format!("touch {}", shell_quote(&done.to_string_lossy()));
    let script = format!("trap {} EXIT; {line}", shell_quote(&trap));
    format!("/bin/bash -c {}; exit", shell_quote(&script))
}

/// Runs in the background: opens the window, then waits for `done` (or gives up).
fn waiter_script(command: &str, done: &Path) -> String {
    let apple = format!(
        "tell application \"Terminal\"\nactivate\ndo script {}\nend tell",
        applescript_string(command)
    );
    let done = shell_quote(&done.to_string_lossy());
    format!(
        "/usr/bin/osascript -e {} >/dev/null || exit 1\n\
         i=0\n\
         while [ ! -e {done} ] && [ $i -lt {TERMINAL_WAIT_SECONDS} ]; do sleep 1; i=$((i+1)); done\n\
         rm -f {done}",
        shell_quote(&apple)
    )
}

impl Platform for MacOs {
    fn prepare(&self, cmd: &mut tokio::process::Command) {
        cmd.process_group(0);
    }

    fn contain(&self, child: &tokio::process::Child) -> io::Result<Box<dyn ProcessGroup>> {
        let pid = child
            .id()
            .ok_or_else(|| io::Error::other("child already exited"))?;
        let pid = libc::pid_t::try_from(pid).map_err(io::Error::other)?;
        Ok(Box::new(Group(pid)))
    }

    fn keep_awake(&self) -> Guard {
        let pid = std::process::id().to_string();
        match std::process::Command::new("/usr/bin/caffeinate")
            .args(["-i", "-w", &pid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => Box::new(Awake(child)),
            Err(e) => {
                tracing::warn!("could not keep the Mac awake: {e}");
                Box::new(())
            }
        }
    }

    fn hide_console(&self, _cmd: &mut tokio::process::Command) {}

    fn open_terminal(&self, program: &Path, args: &[&str]) -> io::Result<tokio::process::Child> {
        let done = std::env::temp_dir().join(format!(
            "vod2clips-terminal-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let command = terminal_command(program, args, &done);
        tokio::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(waiter_script(&command, &done))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    }

    fn local_data_dir(&self) -> Option<PathBuf> {
        app_support()
    }

    fn config_dir(&self) -> Option<PathBuf> {
        app_support()
    }

    fn free_space(&self, path: &Path) -> Option<u64> {
        let existing = path.ancestors().find(|p| p.exists())?;
        let c_path = CString::new(existing.as_os_str().as_bytes()).ok()?;
        // SAFETY: zeroed statvfs is a valid out-parameter; the path is NUL-terminated.
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c_path.as_ptr(), &raw mut stat) } != 0 {
            return None;
        }
        Some(u64::from(stat.f_bavail).saturating_mul(stat.f_frsize))
    }

    fn has_nvidia_gpu(&self) -> bool {
        false
    }

    fn font_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = vec![
            PathBuf::from("/System/Library/Fonts"),
            PathBuf::from("/Library/Fonts"),
        ];
        if let Some(home) = std::env::home_dir() {
            dirs.push(home.join("Library/Fonts"));
        }
        dirs
    }

    fn editor(&self, editor: Editor) -> Option<PathBuf> {
        let apps = Path::new("/Applications");
        match editor {
            // Blackmagic's installer makes a folder, the App Store does not.
            Editor::Resolve => ["DaVinci Resolve/DaVinci Resolve.app", "DaVinci Resolve.app"]
                .iter()
                .map(|p| apps.join(p))
                .find(|p| p.is_dir()),
            Editor::Premiere => newest_premiere(apps, |name| vec![format!("{name}.app")]),
        }
    }

    fn videos_dir(&self) -> Option<PathBuf> {
        std::env::home_dir().map(|h| h.join("Movies"))
    }

    fn prepare_environment(&self) {
        let current = std::env::var_os("PATH").unwrap_or_default();
        let path = tool_path(&current, Path::is_dir);
        if path != current {
            // SAFETY: called first in `run`, before any other thread exists.
            unsafe { std::env::set_var("PATH", &path) };
        }
    }

    fn scheduled_task_exists(&self, name: &str) -> bool {
        launchd::agents_dir().is_some_and(|dir| launchd::read(&dir, name, false).is_some())
    }

    fn create_daily_task(
        &self,
        name: &str,
        launch: &Launch,
        hour: u8,
        minute: u8,
    ) -> io::Result<()> {
        ensure_not_legacy(name)?;
        launchd::install(&agents()?, name, launch, When::Daily { hour, minute })
    }

    fn delete_task(&self, name: &str) -> io::Result<()> {
        ensure_not_legacy(name)?;
        launchd::remove(&agents()?, name)
    }

    fn autostart(&self, name: &str) -> Option<String> {
        launchd::read(&launchd::agents_dir()?, name, true).and_then(|t| launchd::command_line(&t))
    }

    fn set_autostart(&self, name: &str, launch: Option<&Launch>) -> io::Result<()> {
        let dir = agents()?;
        match launch {
            Some(launch) => launchd::install(&dir, name, launch, When::AtLogin),
            None => launchd::remove(&dir, name),
        }
    }
}

fn agents() -> io::Result<PathBuf> {
    launchd::agents_dir().ok_or_else(|| io::Error::other("HOME is not set"))
}

#[cfg(test)]
mod tests;

/// `PATH` for the app and the core. Apps started from the Finder or by launchd get only
/// `/usr/bin:/bin:/usr/sbin:/sbin`, so Homebrew's folders are added when they exist. Homebrew's
/// `ffmpeg-full` (keg-only, with libass for the subtitles) goes first; its plain `ffmpeg` lacks
/// the `ass` filter.
fn tool_path(current: &OsStr, exists: impl Fn(&Path) -> bool) -> OsString {
    const FIRST: [&str; 2] = [
        "/opt/homebrew/opt/ffmpeg-full/bin",
        "/usr/local/opt/ffmpeg-full/bin",
    ];
    const LAST: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];
    let mut dirs: Vec<PathBuf> = std::env::split_paths(current)
        .filter(|d| !d.as_os_str().is_empty())
        .collect();
    let first: Vec<PathBuf> = FIRST
        .iter()
        .map(PathBuf::from)
        .filter(|d| exists(d) && !dirs.contains(d))
        .collect();
    for dir in LAST.iter().map(PathBuf::from) {
        if exists(&dir) && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    std::env::join_paths(first.into_iter().chain(dirs)).unwrap_or_else(|_| current.to_owned())
}
