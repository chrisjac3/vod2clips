//! What macOS and Linux share: process groups with `killpg`, free space with `statvfs`, helper
//! processes that end with their guard, and waiting for a terminal window to close.
#![allow(unsafe_code)] // libc calls (killpg, statvfs); each is documented below.

use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use super::{Guard, ProcessGroup};

/// How long the login terminal is waited for at most.
const TERMINAL_WAIT_SECONDS: u32 = 30 * 60;

/// A process and everything it starts, in their own process group (its id is the first pid).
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

/// The group of a child that was started with `process_group(0)`.
pub fn contain(child: &tokio::process::Child) -> io::Result<Box<dyn ProcessGroup>> {
    let pid = child
        .id()
        .ok_or_else(|| io::Error::other("child already exited"))?;
    let pid = libc::pid_t::try_from(pid).map_err(io::Error::other)?;
    Ok(Box::new(Group(pid)))
}

/// Stops a helper and what it started when dropped.
struct Helper(std::process::Child);

impl Drop for Helper {
    fn drop(&mut self) {
        if let Ok(pid) = libc::pid_t::try_from(self.0.id()) {
            let _ = Group(pid).terminate();
        }
        let _ = self.0.wait();
    }
}

/// Run a keep-awake helper until the guard is dropped.
pub fn awake_with(program: &str, args: &[&str]) -> Guard {
    match std::process::Command::new(program)
        .args(args)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => Box::new(Helper(child)),
        Err(e) => {
            tracing::warn!("could not keep the computer awake: {e}");
            Box::new(())
        }
    }
}

pub fn free_space(path: &Path) -> Option<u64> {
    let existing = path.ancestors().find(|p| p.exists())?;
    let c_path = CString::new(existing.as_os_str().as_bytes()).ok()?;
    // SAFETY: zeroed statvfs is a valid out-parameter; the path is NUL-terminated.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c_path.as_ptr(), &raw mut stat) } != 0 {
        return None;
    }
    // The field types differ between the systems.
    #[allow(clippy::useless_conversion)]
    Some(u64::from(stat.f_bavail).saturating_mul(u64::from(stat.f_frsize)))
}

/// `text` as one argument for `sh`.
pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// A file that does not exist yet and tells when the terminal window was closed.
pub fn done_file() -> PathBuf {
    std::env::temp_dir().join(format!(
        "vod2clips-terminal-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ))
}

/// The script for `bash -c` in the terminal window: runs the program and creates `done` when the
/// shell ends, also when the window is closed early.
pub fn terminal_script(program: &Path, args: &[&str], done: &Path) -> String {
    let mut line = shell_quote(&program.to_string_lossy());
    for arg in args {
        line.push(' ');
        line.push_str(&shell_quote(arg));
    }
    let trap = format!("touch {}", shell_quote(&done.to_string_lossy()));
    format!("trap {} EXIT; {line}", shell_quote(&trap))
}

/// Runs in the background: `open` opens the window, then waits for `done` (or gives up).
pub fn waiter_script(open: &str, done: &Path) -> String {
    let done = shell_quote(&done.to_string_lossy());
    format!(
        "{open} >/dev/null || exit 1\n\
         i=0\n\
         while [ ! -e {done} ] && [ $i -lt {TERMINAL_WAIT_SECONDS} ]; do sleep 1; i=$((i+1)); done\n\
         rm -f {done}"
    )
}

/// Start a [`waiter_script`]; the child exits when the window is closed.
pub fn spawn_waiter(script: &str) -> io::Result<tokio::process::Child> {
    tokio::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

#[cfg(test)]
mod tests;
