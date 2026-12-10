//! Commands for the job queue (#23), and the runner that processes one VOD with the core.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tauri::{Emitter, Manager};
use tokio::sync::watch;

use super::DbState;
use super::setup::{self, Settings};
use crate::config::{self, CorePaths};
use crate::db::UsageRow;
use crate::jobs::{BoxFuture, Jobs, Runner, Snapshot, Store};
use crate::platform;
use crate::queue::{self, Change, Job, Outcome, OutcomeTracker};
use crate::sidecar::{self, CoreCommand};
use crate::{claude, tools};

/// Set up the queue at start: VODs left `queued`/`running` by a crash become `open` again.
pub fn init_jobs(app: &tauri::AppHandle) {
    let reset = app
        .state::<DbState>()
        .with_app(|db| db.reset_unfinished(now()).map_err(|e| e.to_string()));
    match reset {
        Ok(0) => {}
        Ok(n) => tracing::info!("queue: {n} unfinished VOD(s) are open again"),
        Err(e) => tracing::warn!("queue: could not reset unfinished VODs: {e}"),
    }
    app.manage(Jobs::new(CoreRunner(app.clone()), AppStore(app.clone())));
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The queue and what is waiting.
#[tauri::command]
pub async fn jobs_state(jobs: tauri::State<'_, Arc<Jobs>>) -> Result<Snapshot, String> {
    Ok(jobs.snapshot())
}

/// Process these VODs (in this order) after the ones already waiting.
#[tauri::command]
pub async fn jobs_enqueue(
    jobs: tauri::State<'_, Arc<Jobs>>,
    vod_ids: Vec<String>,
    reselect: bool,
) -> Result<Snapshot, String> {
    jobs.enqueue(vod_ids.into_iter().map(|vod_id| Job { vod_id, reselect }));
    Ok(jobs.snapshot())
}

/// Process every open VOD of the channel, oldest first (like `--all`). Returns how many.
#[tauri::command]
pub async fn jobs_enqueue_open(
    jobs: tauri::State<'_, Arc<Jobs>>,
    db: tauri::State<'_, DbState>,
) -> Result<usize, String> {
    let platform = platform::current();
    let settings = setup::load(&setup::store(platform.as_ref())?)?;
    let channel = settings.config.pipeline.channel;
    let open = db.with_app(|db| db.pending_vods(&channel).map_err(|e| e.to_string()))?;
    let count = open.len();
    jobs.enqueue(open.into_iter().map(|v| Job {
        vod_id: v.id,
        reselect: false,
    }));
    Ok(count)
}

/// Stop after the core's current step; the VOD can be resumed later.
#[tauri::command]
pub async fn jobs_stop(jobs: tauri::State<'_, Arc<Jobs>>) -> Result<Snapshot, String> {
    jobs.stop();
    Ok(jobs.snapshot())
}

/// Continue after Claude was unavailable.
#[tauri::command]
pub async fn jobs_resume(jobs: tauri::State<'_, Arc<Jobs>>) -> Result<Snapshot, String> {
    jobs.resume();
    Ok(jobs.snapshot())
}

/// Writes status changes to the state database and tells the UI.
struct AppStore(tauri::AppHandle);

impl Store for AppStore {
    fn changed(&self, changes: &[Change]) {
        let written = self
            .0
            .state::<DbState>()
            .with_app(|db| queue::apply(db, changes, now()).map_err(|e| e.to_string()));
        if let Err(e) = written {
            tracing::error!("queue: could not save VOD status: {e}");
        }
        let _ = self.0.emit("jobs://vods", changes);
    }

    fn published(&self, snapshot: &Snapshot) {
        let _ = self.0.emit("jobs://state", snapshot);
    }
}

/// Processes one VOD with the core (`vod2clips-core run --vod <id>`).
struct CoreRunner(tauri::AppHandle);

impl Runner for CoreRunner {
    fn run(&self, job: Job, stop: watch::Receiver<bool>) -> BoxFuture<Outcome> {
        let app = self.0.clone();
        Box::pin(async move {
            run_core(&app, &job, stop)
                .await
                .unwrap_or_else(|message| Outcome::Failed { message })
        })
    }
}

async fn run_core(
    app: &tauri::AppHandle,
    job: &Job,
    mut stop: watch::Receiver<bool>,
) -> Result<Outcome, String> {
    let platform = platform::current();
    let local = platform
        .local_data_dir()
        .ok_or("no folder for local app data on this system")?;
    let (layout, _) = super::runtime_paths(app, platform.as_ref())?;
    let settings = setup::load(&setup::store(platform.as_ref())?)?;
    let dirs = RunDirs {
        local,
        core_exe: layout.core_exe(),
        env: layout.core_env(),
    };
    let cmd = prepare_run(&dirs, &settings, job, claude::find_installed())?;

    let db = app.state::<DbState>();
    let run_id = db.with_app(|db| db.start_run(now()).map_err(|e| e.to_string()))?;
    let tracker = Arc::new(Mutex::new(OutcomeTracker::default()));
    let sink = {
        let (app, tracker) = (app.clone(), Arc::clone(&tracker));
        Box::new(move |batch: Vec<crate::protocol::Envelope>| {
            let mut tracker = tracker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for envelope in &batch {
                tracker.observe(envelope);
                if let Some(row) = UsageRow::from_event(envelope, Some(run_id)) {
                    let saved = app
                        .state::<DbState>()
                        .with_app(|db| db.insert_usage(&row).map_err(|e| e.to_string()));
                    if let Err(e) = saved {
                        tracing::error!("could not record Claude usage: {e}");
                    }
                }
            }
            let _ = app.emit("jobs://events", &batch);
        })
    };
    let mut running = sidecar::start(&cmd, &platform, sink)
        .map_err(|e| format!("could not start the core: {e}"))?;
    let exited = tokio::select! {
        code = running.wait() => Some(code),
        Ok(_) = stop.wait_for(|stop| *stop) => None,
    };
    let code = match exited {
        Some(code) => code,
        None => running.stop(sidecar::STOP_GRACE).await,
    };
    let outcome = std::mem::take(
        &mut *tracker
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    )
    .finish(code);
    let summary = format!("{}: {outcome:?}", job.vod_id);
    let finished = db.with_app(|db| {
        db.finish_run(run_id, now(), code, &summary)
            .map_err(|e| e.to_string())
    });
    if let Err(e) = finished {
        tracing::error!("could not save the run: {e}");
    }
    Ok(outcome)
}

/// Where a run reads and writes.
struct RunDirs {
    /// `%LOCALAPPDATA%\VOD2Clips`
    local: PathBuf,
    core_exe: PathBuf,
    env: Vec<(OsString, OsString)>,
}

/// Check that a run can start, write its settings snapshot and build the core command.
fn prepare_run(
    dirs: &RunDirs,
    settings: &Settings,
    job: &Job,
    claude: Option<PathBuf>,
) -> Result<CoreCommand, String> {
    if let Some(problem) = settings.problems.first() {
        return Err(format!("the settings need attention first: {problem}"));
    }
    if settings.config.pipeline.channel.trim().is_empty() {
        return Err("no Twitch channel is set".into());
    }
    if !dirs.core_exe.is_file() {
        return Err("the Python environment is not installed; run the setup again".into());
    }
    let output = settings
        .output_dir
        .clone()
        .ok_or("no output folder is set")?;
    let tools = dirs.local.join("tools");
    // A tool that was not downloaded is looked up on PATH by the core (system ffmpeg).
    let existing = |p: PathBuf| p.is_file().then_some(p);
    let paths = CorePaths {
        data: dirs.local.join("data"),
        output,
        logs: dirs.local.join("logs"),
        assets: dirs.local.join("assets"),
        models: tools.clone(),
        prompt: existing(dirs.local.join("prompts").join("highlights.md")),
        ffmpeg: existing(tools::binary(&tools, "ffmpeg")),
        ffprobe: existing(tools::binary(&tools, "ffprobe")),
        twitch_downloader: existing(tools::binary(&tools, "TwitchDownloaderCLI")),
        claude,
    };
    let config_file = dirs.local.join("run").join("config.json");
    config::write_core_config(&settings.config.pipeline, &paths, &config_file)
        .map_err(|e| e.to_string())?;

    let mut args: Vec<OsString> = ["run", "--json", "--config"].map(OsString::from).to_vec();
    args.push(config_file.into_os_string());
    args.extend(["--vod", &job.vod_id].map(OsString::from));
    if job.reselect {
        args.push("--reselect".into());
    }
    Ok(CoreCommand {
        program: dirs.core_exe.clone(),
        args,
        cwd: Some(dirs.local.clone()),
        env: dirs.env.clone(),
    })
}

#[cfg(test)]
mod tests;
