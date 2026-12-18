//! macOS (#37): process groups with `killpg`, keep-awake with `caffeinate`, data in
//! `~/Library/Application Support/VOD2Clips`, the Claude login in a Terminal.app window, the
//! daily check as a launchd agent.
#![allow(unsafe_code)] // set_var at startup; documented below.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

use super::launchd::{self, When};
use super::{
    Editor, Guard, Launch, Platform, ProcessGroup, ensure_not_legacy, newest_premiere, unix,
};

pub struct MacOs;

fn app_support() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(
        home.join("Library")
            .join("Application Support")
            .join(crate::APP_NAME),
    )
}

/// `text` as an `AppleScript` string literal.
fn applescript_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', r"\\").replace('"', "\\\""))
}

/// The shell line that opens a Terminal window with `script`.
fn terminal_line(script: &str) -> String {
    let command = format!("/bin/bash -c {}; exit", unix::shell_quote(script));
    let apple = format!(
        "tell application \"Terminal\"\nactivate\ndo script {}\nend tell",
        applescript_string(&command)
    );
    format!("/usr/bin/osascript -e {}", unix::shell_quote(&apple))
}

impl Platform for MacOs {
    fn prepare(&self, cmd: &mut tokio::process::Command) {
        cmd.process_group(0);
    }

    fn contain(&self, child: &tokio::process::Child) -> io::Result<Box<dyn ProcessGroup>> {
        unix::contain(child)
    }

    fn keep_awake(&self) -> Guard {
        let pid = std::process::id().to_string();
        unix::awake_with("/usr/bin/caffeinate", &["-i", "-w", &pid])
    }

    fn hide_console(&self, _cmd: &mut tokio::process::Command) {}

    fn open_terminal(&self, program: &Path, args: &[&str]) -> io::Result<tokio::process::Child> {
        let done = unix::done_file();
        let script = unix::terminal_script(program, args, &done);
        unix::spawn_waiter(&unix::waiter_script(&terminal_line(&script), &done))
    }

    fn local_data_dir(&self) -> Option<PathBuf> {
        app_support()
    }

    fn config_dir(&self) -> Option<PathBuf> {
        app_support()
    }

    fn free_space(&self, path: &Path) -> Option<u64> {
        unix::free_space(path)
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

    fn resolve_scripts_dir(&self) -> Option<PathBuf> {
        std::env::home_dir().map(|h| {
            h.join("Library/Application Support/Blackmagic Design/DaVinci Resolve/Fusion/Scripts/Utility")
        })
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
