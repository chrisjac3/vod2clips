//! Everything OS-specific lives behind [`Platform`] (ADR 0007). macOS and Linux (#37) share
//! their Unix parts; every other Unix is treated like Linux.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[cfg(target_os = "macos")]
mod launchd;
// Built for the tests on macOS too, so that they run there.
#[cfg(all(unix, any(test, not(target_os = "macos"))))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

/// Held while a job runs; dropping it ends the effect (e.g. the system may sleep again).
pub type Guard = Box<dyn Send>;

/// The scheduled task of the original pipeline. VOD2Clips may look for it but never creates,
/// changes or deletes it (hard rule 1).
pub const LEGACY_TASK: &str = "TwitchTikTokClips";

/// A program with arguments, as the scheduler or autostart starts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
}

impl Launch {
    /// One command line: the program quoted, then the arguments (which must not need quoting).
    #[must_use]
    pub fn command_line(&self) -> String {
        let mut line = format!("\"{}\"", self.program.display());
        for arg in &self.args {
            line.push(' ');
            line.push_str(arg);
        }
        line
    }
}

/// Text for an XML file: a task on Windows, an agent on macOS.
#[cfg(any(windows, target_os = "macos"))]
fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Refuse any scheduler change to the original pipeline's task.
///
/// # Errors
/// When `name` is [`LEGACY_TASK`] (in any case).
pub fn ensure_not_legacy(name: &str) -> io::Result<()> {
    if name.trim().eq_ignore_ascii_case(LEGACY_TASK) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("the task {LEGACY_TASK} belongs to the original pipeline and is never changed"),
        ));
    }
    Ok(())
}

/// A video editor a clip can be opened in (#129).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Editor {
    Resolve,
    Premiere,
}

/// The newest Premiere in `apps` (`Program Files\Adobe`, `/Applications`): its folders are called
/// `Adobe Premiere Pro 2026` or `Adobe Premiere 2026`, `programs` names the program inside one.
/// Premiere Elements and Rush cannot import the timeline.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn newest_premiere(apps: &Path, programs: impl Fn(&str) -> Vec<String>) -> Option<PathBuf> {
    let mut names: Vec<String> = std::fs::read_dir(apps)
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| {
            n.starts_with("Adobe Premiere") && !n.contains("Elements") && !n.contains("Rush")
        })
        .collect();
    // By year; a beta has none and comes last.
    names.sort_by_key(|n| {
        let year: String = n.chars().filter(char::is_ascii_digit).collect();
        std::cmp::Reverse(year.parse::<u32>().unwrap_or(0))
    });
    names
        .iter()
        .flat_map(|n| programs(n).into_iter().map(move |p| apps.join(n).join(p)))
        .find(|p| p.exists())
}

fn unsupported(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        format!("{what} is not implemented on this OS"),
    )
}

pub trait Platform: Send + Sync {
    /// Configure a command before spawning (e.g. start suspended, no console window).
    fn prepare(&self, cmd: &mut tokio::process::Command);

    /// Put a freshly spawned child into a group that contains all its descendants, then let it run.
    ///
    /// # Errors
    /// If the OS refuses to create or assign the group.
    fn contain(&self, child: &tokio::process::Child) -> io::Result<Box<dyn ProcessGroup>>;

    /// Keep the system awake (the display may still turn off) until the guard is dropped.
    fn keep_awake(&self) -> Guard;

    /// Configure a short helper command (version or status checks) so no console window flashes up.
    fn hide_console(&self, cmd: &mut tokio::process::Command);

    /// Run `program args…` in a new, visible terminal window for the user to interact with. The
    /// returned child exits when the user closes the window.
    ///
    /// # Errors
    /// If no terminal can be opened (or the OS has no implementation yet).
    fn open_terminal(&self, program: &Path, args: &[&str]) -> io::Result<tokio::process::Child>;

    /// Per-user folder for large local data (runtime, VOD working data, models), e.g.
    /// `%LOCALAPPDATA%\VOD2Clips` (ADR 0004). `None` if the OS does not say where.
    fn local_data_dir(&self) -> Option<PathBuf>;

    /// Per-user folder for settings that roam with the profile, e.g. `%APPDATA%\VOD2Clips`
    /// (ADR 0004). `None` if the OS does not say where.
    fn config_dir(&self) -> Option<PathBuf>;

    /// Free bytes for the current user on the drive of `path` (or of its nearest existing parent).
    fn free_space(&self, path: &Path) -> Option<u64>;

    /// Whether an NVIDIA GPU is present (decides the CUDA extra of the Python runtime, ADR 0003).
    fn has_nvidia_gpu(&self) -> bool;

    /// Folders with the fonts installed on this computer (#162), for subtitles and the hook.
    fn font_dirs(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    /// The program of a video editor, if it is installed.
    fn editor(&self, _editor: Editor) -> Option<PathBuf> {
        None
    }

    /// The folder of `DaVinci Resolve` for utility scripts (Workspace → Scripts), where the core installs
    /// the import script; like `vod2clips_core.platform.resolve_scripts_dir`.
    fn resolve_scripts_dir(&self) -> Option<PathBuf> {
        None
    }

    /// How many levels of subfolders in [`Platform::font_dirs`] hold fonts.
    fn font_depth(&self) -> u8 {
        1
    }

    /// The user's videos folder (`Videos` in the home folder; `Movies` on macOS).
    fn videos_dir(&self) -> Option<PathBuf> {
        std::env::home_dir().map(|h| h.join("Videos"))
    }

    /// Adjust this process's environment so tools the user installed are found, for the app and
    /// the processes it starts. Called once, first thing at startup, while no other thread runs.
    fn prepare_environment(&self) {}

    /// Whether a scheduled task with this name exists. Only queries; never changes the task.
    fn scheduled_task_exists(&self, _name: &str) -> bool {
        false
    }

    /// Whether an earlier version of the app created this task with settings that are wrong now.
    fn daily_task_outdated(&self, _name: &str) -> bool {
        false
    }

    /// Create or replace a task that runs `launch` every day at `hour:minute`, only while the
    /// user is logged in.
    ///
    /// # Errors
    /// For [`LEGACY_TASK`], or when the scheduler refuses.
    fn create_daily_task(
        &self,
        _name: &str,
        _launch: &Launch,
        _hour: u8,
        _minute: u8,
    ) -> io::Result<()> {
        Err(unsupported("the task scheduler"))
    }

    /// Delete the task; a missing task is not an error.
    ///
    /// # Errors
    /// For [`LEGACY_TASK`], or when the scheduler refuses.
    fn delete_task(&self, _name: &str) -> io::Result<()> {
        Err(unsupported("the task scheduler"))
    }

    /// The command line registered to start at login under `name`, if any.
    fn autostart(&self, _name: &str) -> Option<String> {
        None
    }

    /// Register `launch` to start at login under `name`, or remove the entry with `None`.
    ///
    /// # Errors
    /// When the OS refuses.
    fn set_autostart(&self, _name: &str, _launch: Option<&Launch>) -> io::Result<()> {
        Err(unsupported("autostart"))
    }

    /// Show a desktop notification; `on_click` runs when the user clicks it while the app runs.
    /// `app_id` is the installed app's identity (the bundle identifier). Returns whether it was
    /// shown; without an implementation it is not.
    fn notify(
        &self,
        _app_id: &str,
        _title: &str,
        _body: &str,
        _on_click: Box<dyn Fn() + Send>,
    ) -> bool {
        false
    }
}

/// A process and all of its descendants. Dropping it terminates whatever is still running.
pub trait ProcessGroup: Send + Sync {
    /// Terminate every process in the group.
    ///
    /// # Errors
    /// If the OS refuses; already exited processes are not an error.
    fn terminate(&self) -> io::Result<()>;
}

/// The implementation for the running OS.
#[must_use]
pub fn current() -> Arc<dyn Platform> {
    #[cfg(windows)]
    return Arc::new(windows::Windows);
    #[cfg(target_os = "macos")]
    return Arc::new(macos::MacOs);
    #[cfg(not(any(windows, target_os = "macos")))]
    return Arc::new(linux::Linux);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_premiere_with_a_program_is_found() {
        let apps = tempfile::tempdir().unwrap();
        let program = |_: &str| vec!["Premiere Pro.exe".to_owned(), "Premiere.exe".to_owned()];
        let install = |name: &str, file: &str| {
            let dir = apps.path().join(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(file), b"x").unwrap();
            dir.join(file)
        };
        assert_eq!(newest_premiere(apps.path(), program), None);
        install("Adobe Premiere Elements 2027", "Premiere.exe");
        install("Adobe Premiere Rush 2.0", "Premiere.exe");
        assert_eq!(newest_premiere(apps.path(), program), None);
        let beta = install("Adobe Premiere Pro (Beta)", "Premiere Pro.exe");
        assert_eq!(newest_premiere(apps.path(), program), Some(beta));
        install("Adobe Premiere Pro CC 2019", "Premiere Pro.exe");
        let new = install("Adobe Premiere 2026", "Premiere.exe");
        // What is left of an uninstalled version does not count.
        std::fs::create_dir_all(apps.path().join("Adobe Premiere Pro 2027")).unwrap();
        assert_eq!(newest_premiere(apps.path(), program), Some(new));
        assert_eq!(newest_premiere(&apps.path().join("missing"), program), None);
    }
}
