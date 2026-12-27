//! How the app was started, and the daily check for new VODs (#30). `--check` (from the
//! scheduled task) checks, processes the new VODs without a window and quits. `--autostart`
//! (at login) starts into the tray and checks once a day. A second start hands its arguments
//! to the running app, so there is only ever one queue.

use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::db::{Vod, VodStatus};
use crate::jobs::Jobs;
use crate::queue::QueueState;
use crate::schedule::{AUTOSTART_ARG, CHECK_ARG};

const MAIN_WINDOW: &str = "main";
const AUTOSTART_INTERVAL: Duration = Duration::from_hours(24);
/// At login the network is often not there yet; waiting a day would skip the check.
const AUTOSTART_RETRY: Duration = Duration::from_mins(10);
/// A run caught up right after sleep starts before the network is back.
const TASK_TRIES: u32 = 5;
const TASK_RETRY: Duration = Duration::from_mins(1);
const IDLE_POLL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// Started by the user: show the window.
    Normal,
    /// Started by the scheduled task.
    Check,
    /// Started at login.
    Autostart,
}

impl Start {
    #[must_use]
    pub fn from_args<S: AsRef<str>>(args: impl IntoIterator<Item = S>) -> Self {
        let mut start = Self::Normal;
        for arg in args {
            match arg.as_ref() {
                CHECK_ARG => start = Self::Check,
                AUTOSTART_ARG if start == Self::Normal => start = Self::Autostart,
                _ => {}
            }
        }
        start
    }
}

/// Open and failed VODs, oldest first, without VODs of a running stream: the same choice as
/// "Process all open" in the VODs view.
#[must_use]
pub fn processable(vods: &[Vod], live: &[String]) -> Vec<String> {
    vods.iter()
        .rev()
        .filter(|v| matches!(v.status, VodStatus::Open | VodStatus::Error) && !live.contains(&v.id))
        .map(|v| v.id.clone())
        .collect()
}

/// Ask Twitch for new VODs and queue every processable one. Returns how many were queued.
///
/// # Errors
/// When the VOD list cannot be fetched.
pub async fn check(app: &AppHandle) -> Result<usize, String> {
    let list = crate::commands::refresh_vods(app).await?;
    let ids = processable(&list.vods, &list.live);
    let n = ids.len();
    if let Some(jobs) = app.try_state::<Arc<Jobs>>() {
        jobs.enqueue(crate::commands::jobs_for(app, ids, false));
    }
    tracing::info!("daily check: {n} VOD(s) queued");
    Ok(n)
}

/// The first success of `run`, or its last error after `tries` attempts with a `pause` in between.
async fn retried<T, F: Future<Output = Result<T, String>>>(
    tries: u32,
    pause: Duration,
    mut run: impl FnMut() -> F,
) -> Result<T, String> {
    for _ in 1..tries {
        match run().await {
            Ok(done) => return Ok(done),
            Err(e) => tracing::warn!("daily check failed, trying again soon: {e}"),
        }
        tokio::time::sleep(pause).await;
    }
    run().await
}

fn is_done(state: &QueueState, pending: usize) -> bool {
    match state {
        QueueState::Idle => pending == 0,
        // Claude is unavailable: nothing more happens until the user resumes.
        QueueState::Paused { .. } => true,
        QueueState::Running { .. } | QueueState::Stopping { .. } => false,
    }
}

async fn wait_until_done(app: &AppHandle) {
    let Some(jobs) = app.try_state::<Arc<Jobs>>() else {
        return;
    };
    loop {
        let snap = jobs.snapshot();
        if is_done(&snap.state, snap.pending.len()) {
            return;
        }
        tokio::time::sleep(IDLE_POLL).await;
    }
}

fn main_window_visible(app: &AppHandle) -> bool {
    app.get_webview_window(MAIN_WINDOW)
        .is_some_and(|w| w.is_visible().unwrap_or(false))
}

/// How long an autostarted app waits after a check that worked or failed.
const fn until_next(checked: bool) -> Duration {
    if checked {
        AUTOSTART_INTERVAL
    } else {
        AUTOSTART_RETRY
    }
}

/// Set the scheduled task up again if an earlier version left it with other settings (#435).
fn renew_task() {
    let (Some(settings), Ok(exe)) = (crate::commands::app_settings(), std::env::current_exe())
    else {
        return;
    };
    let platform = crate::platform::current();
    let (mode, time) = (settings.daily_check, &settings.daily_check_time);
    if let Err(e) = crate::schedule::renew(platform.as_ref(), mode, time, &exe) {
        tracing::warn!("the scheduled daily check could not be renewed: {e}");
    }
}

/// What to do right after start (the window starts hidden).
pub fn on_start(app: &AppHandle, start: Start) {
    match start {
        Start::Normal => {
            crate::tray::show_main(app);
            // Not from a development build: the task would start that one from then on
            if !cfg!(debug_assertions) {
                std::thread::spawn(renew_task);
            }
        }
        Start::Check => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = retried(TASK_TRIES, TASK_RETRY, || check(&app)).await {
                    tracing::warn!("daily check failed: {e}");
                }
                wait_until_done(&app).await;
                // The user may have opened the window from the tray in the meantime.
                if !main_window_visible(&app) {
                    tracing::info!("daily check finished; quitting");
                    app.exit(0);
                }
            });
        }
        Start::Autostart => {
            if app.tray_by_id(crate::tray::TRAY_ID).is_none() {
                crate::tray::show_main(app);
            }
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let checked = check(&app).await;
                    if let Err(e) = &checked {
                        tracing::warn!("daily check failed, trying again later: {e}");
                    }
                    tokio::time::sleep(until_next(checked.is_ok())).await;
                }
            });
        }
    }
}

/// The app was started again while running: check, or show the window.
pub fn on_second_start(app: &AppHandle, args: &[String]) {
    match Start::from_args(args) {
        Start::Normal => crate::tray::show_main(app),
        Start::Check => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = retried(TASK_TRIES, TASK_RETRY, || check(&app)).await {
                    tracing::warn!("daily check failed: {e}");
                }
            });
        }
        Start::Autostart => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vod(id: &str, status: VodStatus) -> Vod {
        Vod {
            id: id.into(),
            channel: "examplechannel".into(),
            title: String::new(),
            created_at: None,
            duration_s: None,
            status,
            error: None,
            out_dir: None,
            updated_at: 0,
        }
    }

    #[test]
    fn start_mode_comes_from_the_arguments() {
        assert_eq!(Start::from_args(["VOD2Clips.exe"]), Start::Normal);
        assert_eq!(Start::from_args(["VOD2Clips.exe", "--check"]), Start::Check);
        assert_eq!(
            Start::from_args(["VOD2Clips.exe", "--autostart"]),
            Start::Autostart
        );
        assert_eq!(
            Start::from_args(["x", "--autostart", "--check"]),
            Start::Check
        );
        assert_eq!(Start::from_args(["x", "--checks"]), Start::Normal);
    }

    #[test]
    fn a_failed_check_after_login_is_tried_again_the_same_day() {
        assert_eq!(until_next(true), Duration::from_hours(24));
        assert!(until_next(false) <= Duration::from_mins(30));
    }

    #[tokio::test]
    async fn a_scheduled_check_waits_for_the_network_but_not_forever() {
        for (works_at, expected) in [(1, Ok(1)), (3, Ok(3)), (9, Err("offline 5".to_owned()))] {
            let mut n = 0;
            let result = retried(5, Duration::ZERO, || {
                n += 1;
                let result = if n >= works_at {
                    Ok(n)
                } else {
                    Err(format!("offline {n}"))
                };
                std::future::ready(result)
            })
            .await;
            assert_eq!(result, expected);
        }
    }

    #[test]
    fn open_and_failed_vods_are_picked_oldest_first_without_live_ones() {
        // Newest first, like the database returns them.
        let vods = [
            vod("6", VodStatus::Open),
            vod("5", VodStatus::Open),
            vod("4", VodStatus::Done),
            vod("3", VodStatus::Error),
            vod("2", VodStatus::Running),
            vod("1", VodStatus::Open),
        ];
        assert_eq!(processable(&vods, &["6".into()]), ["1", "3", "5"]);
    }

    #[test]
    fn the_check_is_done_when_the_queue_is_empty_or_paused() {
        assert!(is_done(&QueueState::Idle, 0));
        assert!(!is_done(&QueueState::Idle, 1));
        assert!(!is_done(
            &QueueState::Running {
                vod_id: "1".into(),
                select_only: false
            },
            0
        ));
        assert!(is_done(
            &QueueState::Paused {
                reason: "claude".into()
            },
            2
        ));
    }
}
