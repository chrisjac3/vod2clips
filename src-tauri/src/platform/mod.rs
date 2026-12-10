//! Everything OS-specific lives behind [`Platform`] (ADR 0007). Windows is implemented first;
//! other targets compile with minimal fallbacks.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

// Built on every target so that Windows CI type-checks the fallback too.
#[cfg_attr(windows, allow(dead_code))]
mod other;
#[cfg(windows)]
mod windows;

/// Held while a job runs; dropping it ends the effect (e.g. the system may sleep again).
pub type Guard = Box<dyn Send>;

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
    #[cfg(not(windows))]
    return Arc::new(other::Other);
}
