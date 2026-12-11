//! Everything OS-specific lives behind [`Platform`] (ADR 0007). Windows is implemented first,
//! macOS follows (#37); other targets compile with minimal fallbacks.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

// Built on every target so that Windows CI type-checks the fallback too.
#[cfg(target_os = "macos")]
mod launchd;
#[cfg(target_os = "macos")]
mod macos;
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
mod other;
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
    return Arc::new(other::Other);
}
