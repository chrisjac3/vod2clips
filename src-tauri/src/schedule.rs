//! The daily check for new VODs (#30): a scheduled task that starts the app with `--check`, or
//! an autostart entry that starts it into the tray with `--autostart`. Only VOD2Clips' own
//! entries are created or removed; the original pipeline's task is only looked at.

use std::io;
use std::path::Path;

use serde::Serialize;

use crate::config::{self, DailyCheck};
use crate::platform::{LEGACY_TASK, Launch, Platform};

/// Name of VOD2Clips' scheduled task.
pub const TASK_NAME: &str = "VOD2Clips daily check";
/// Name of VOD2Clips' autostart entry.
pub const AUTOSTART_NAME: &str = "VOD2Clips";
/// Start argument: check for new VODs, process them, then quit.
pub const CHECK_ARG: &str = "--check";
/// Start argument: start into the tray and check once a day.
pub const AUTOSTART_ARG: &str = "--autostart";

/// What is set up in the OS right now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    /// The original pipeline's task exists; both could process the same VOD.
    pub legacy_task: bool,
    pub task: bool,
    pub autostart: bool,
}

#[must_use]
pub fn status(platform: &dyn Platform) -> Status {
    Status {
        legacy_task: platform.scheduled_task_exists(LEGACY_TASK),
        task: platform.scheduled_task_exists(TASK_NAME),
        autostart: platform.autostart(AUTOSTART_NAME).is_some(),
    }
}

/// Make the OS match the setting: set up the chosen way and remove the other one.
///
/// # Errors
/// An invalid time, or when the OS refuses.
pub fn apply(platform: &dyn Platform, mode: DailyCheck, time: &str, exe: &Path) -> io::Result<()> {
    let launch = |arg: &str| Launch {
        program: exe.to_owned(),
        args: vec![arg.to_owned()],
    };
    match mode {
        DailyCheck::Off => {
            platform.delete_task(TASK_NAME)?;
            platform.set_autostart(AUTOSTART_NAME, None)
        }
        DailyCheck::Task => {
            let (hour, minute) = config::parse_time(time).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, format!("not a time: {time}"))
            })?;
            platform.set_autostart(AUTOSTART_NAME, None)?;
            platform.create_daily_task(TASK_NAME, &launch(CHECK_ARG), hour, minute)
        }
        DailyCheck::Autostart => {
            platform.delete_task(TASK_NAME)?;
            platform.set_autostart(AUTOSTART_NAME, Some(&launch(AUTOSTART_ARG)))
        }
    }
}

/// Create the task again if an earlier version of the app did it with other settings.
///
/// # Errors
/// As [`apply`].
pub fn renew(platform: &dyn Platform, mode: DailyCheck, time: &str, exe: &Path) -> io::Result<()> {
    if mode == DailyCheck::Task && platform.daily_task_outdated(TASK_NAME) {
        apply(platform, mode, time, exe)?;
        tracing::info!("the scheduled daily check was set up again");
    }
    Ok(())
}

#[cfg(test)]
mod tests;
