//! Commands for the job queue (#23), and the runner that processes one VOD with the core.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tauri::{Emitter, Manager};
use tokio::sync::watch;

use super::references::{VIDEO_EXTENSIONS, is_local_video};
use super::setup::{self, Settings};
use super::{DbState, TwitchState};
use crate::config::{self, CorePaths, SelectionHints};
use crate::db::{Clip, Db, PostedClip, TwitchClip, UsageRow, VodStatus};
use crate::jobs::{BoxFuture, Jobs, Runner, Snapshot, Store};
use crate::platform;
use crate::queue::{self, AiChange, Change, Job, Outcome, OutcomeTracker};
use crate::sidecar::{self, CoreCommand};
use crate::twitch::{self, ViewerClip};
use crate::{assets, claude, codex, references, tools};

/// Set up the queue at start: VODs left `queued`/`running` by a crash become `open` again.
pub fn init_jobs(app: &tauri::AppHandle) {
    let reset = app.state::<DbState>().with_app(|db| {
        db.close_unfinished_runs(now()).map_err(|e| e.to_string())?;
        db.reset_unfinished(now()).map_err(|e| e.to_string())
    });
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
    app: tauri::AppHandle,
    jobs: tauri::State<'_, Arc<Jobs>>,
    vod_ids: Vec<String>,
    reselect: bool,
) -> Result<Snapshot, String> {
    jobs.enqueue(jobs_for(&app, vod_ids, reselect));
    Ok(jobs.snapshot())
}

/// Render only these clips of a VOD (1-based), e.g. again after editing them in the review.
#[tauri::command]
pub async fn jobs_render_clips(
    db: tauri::State<'_, DbState>,
    jobs: tauri::State<'_, Arc<Jobs>>,
    vod_id: String,
    clips: Vec<u32>,
) -> Result<Snapshot, String> {
    if clips.is_empty() || clips.contains(&0) {
        return Err("no clips to render".into());
    }
    if let Some(slug) = crate::db::twitch_clip_slug(&vod_id) {
        // A Twitch clip is one clip; its edited selection is rendered again (#237).
        if !super::valid_slug(slug) {
            return Err(format!("not a Twitch clip: {slug}"));
        }
        jobs.enqueue([Job::new(vod_id)]);
        return Ok(jobs.snapshot());
    }
    if vod_id.starts_with(crate::db::OWN_VIDEO_PREFIX) {
        let kept = super::clips::saved_plan(&db, &vod_id, 1).ok();
        let data = setup::data_dir(platform::current().as_ref())?.join("data");
        jobs.enqueue([own_video_again(vod_id, kept, &data)?]);
        return Ok(jobs.snapshot());
    }
    jobs.enqueue([Job {
        clips,
        ..Job::new(vod_id)
    }]);
    Ok(jobs.snapshot())
}

/// Render the clip of an own video again (#498): the AI's clip from its `kept` edit, which needs no
/// AI; else the subtitles, from the source that the core noted with the transcript in `data`.
fn own_video_again(
    vod_id: String,
    kept: Option<serde_json::Value>,
    data: &Path,
) -> Result<Job, String> {
    if let Some(mut kept) = kept {
        let plan = AiChange::Plan(kept["plan"].take());
        return ai_change_job(vod_id, 1, plan, &kept);
    }
    let id = vod_id
        .strip_prefix(crate::db::OWN_VIDEO_PREFIX)
        .filter(|id| super::valid_slug(id))
        .ok_or_else(|| format!("not an own video: {vod_id}"))?;
    let source = std::fs::read_to_string(data.join("files").join(id).join("transcript.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|t| t["source"]["path"].as_str().map(PathBuf::from))
        .ok_or("the source of this video is not known any more; add the video again")?;
    if !source.is_file() {
        return Err(format!("the source video is gone: {}", source.display()));
    }
    if Job::own_cut(source.clone()).vod_id == vod_id {
        return Err("the AI edit of this clip was not kept; add the video again".into());
    }
    Ok(Job {
        source_file: Some(source),
        ..Job::new(vod_id)
    })
}

/// Let the AI edit these clips (1-based) as an extra version next to the rendered ones (ADR 0013).
#[tauri::command]
pub async fn jobs_ai_cut(
    jobs: tauri::State<'_, Arc<Jobs>>,
    vod_id: String,
    clips: Vec<u32>,
) -> Result<Snapshot, String> {
    jobs.enqueue([ai_cut_job(vod_id, clips)?]);
    Ok(jobs.snapshot())
}

fn ai_cut_job(vod_id: String, clips: Vec<u32>) -> Result<Job, String> {
    if clips.is_empty() || clips.contains(&0) {
        return Err("no clips to edit".into());
    }
    super::review::vod_dir(&vod_id)?; // only a VOD or a Twitch clip has a selection
    let twitch_clip = crate::db::twitch_clip_slug(&vod_id).is_some();
    Ok(Job {
        clips: if twitch_clip { Vec::new() } else { clips },
        ai_cut: true,
        ..Job::new(vod_id)
    })
}

/// Change the last AI edit of a clip (#474): after a `wish` to the AI, or to the edited `plan`.
#[tauri::command]
pub async fn jobs_ai_change(
    db: tauri::State<'_, DbState>,
    jobs: tauri::State<'_, Arc<Jobs>>,
    vod_id: String,
    index: u32,
    wish: Option<String>,
    plan: Option<serde_json::Value>,
) -> Result<Snapshot, String> {
    let change = match (wish.map(|w| w.trim().to_owned()), plan) {
        (Some(wish), None) if !wish.is_empty() => AiChange::Wish(wish),
        (None, Some(plan)) if plan.is_object() => AiChange::Plan(plan),
        _ => return Err("say what to change".into()),
    };
    let kept = super::clips::saved_plan(&db, &vod_id, index)?;
    jobs.enqueue([ai_change_job(vod_id, index, change, &kept)?]);
    Ok(jobs.snapshot())
}

/// `kept` is the file the core saved with the edit; it names the source of an own video.
fn ai_change_job(
    vod_id: String,
    index: u32,
    change: AiChange,
    kept: &serde_json::Value,
) -> Result<Job, String> {
    let mut job = if vod_id.starts_with(crate::db::OWN_VIDEO_PREFIX) {
        let source = kept["source"]
            .as_str()
            .ok_or("the plan names no source video")?;
        if !Path::new(source).is_file() {
            return Err(format!("the source video is gone: {source}"));
        }
        Job {
            ai_cut: true,
            source_file: Some(source.into()),
            ..Job::new(vod_id)
        }
    } else {
        ai_cut_job(vod_id, vec![index])?
    };
    job.ai_change = Some(change);
    Ok(job)
}

/// The jobs for these VODs. With the review before rendering on, a VOD first only gets its
/// selection; a VOD that waits for its review is rendered, unless it gets a new selection.
pub fn jobs_for(app: &tauri::AppHandle, vod_ids: Vec<String>, reselect: bool) -> Vec<Job> {
    let review = super::app_settings().is_some_and(|a| a.review_before_render);
    let status = |id: &str| {
        app.state::<DbState>()
            .with_app(|db| db.vod(id).map_err(|e| e.to_string()))
            .ok()
            .flatten()
            .map(|v| v.status)
    };
    vod_ids
        .into_iter()
        .map(|vod_id| {
            let status = if review { status(&vod_id) } else { None };
            job_for(vod_id, reselect, review, status)
        })
        .collect()
}

fn job_for(vod_id: String, reselect: bool, review: bool, status: Option<VodStatus>) -> Job {
    Job {
        reselect,
        select_only: review && (reselect || status != Some(VodStatus::Review)),
        ..Job::new(vod_id)
    }
}

/// Render these Twitch clips (#136) after the jobs already waiting. Their titles come from the
/// list, so the clips must have been listed with `twitch_clips_list` first.
#[tauri::command]
pub async fn jobs_enqueue_twitch_clips(
    db: tauri::State<'_, DbState>,
    jobs: tauri::State<'_, Arc<Jobs>>,
    slugs: Vec<String>,
) -> Result<Snapshot, String> {
    if let Some(bad) = slugs.iter().find(|s| !super::valid_slug(s)) {
        return Err(format!("not a Twitch clip: {bad}"));
    }
    let found = db.with_app(|db| {
        slugs
            .iter()
            .map(|slug| clip_to_render(db, slug).map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()
    })?;
    let mut batch = Vec::with_capacity(found.len());
    for (slug, clip) in slugs.iter().zip(found) {
        let clip = clip.ok_or_else(|| format!("unknown Twitch clip: {slug}"))?;
        batch.push(twitch_clip_job(&clip));
    }
    jobs.enqueue(batch);
    Ok(jobs.snapshot())
}

/// Ask for the user's own videos; empty when cancelled.
#[tauri::command]
pub async fn own_videos_pick(app: tauri::AppHandle) -> Vec<PathBuf> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("Video", VIDEO_EXTENSIONS)
        .pick_files(move |files| {
            let paths: Vec<PathBuf> = files
                .unwrap_or_default()
                .into_iter()
                .filter_map(|f| f.into_path().ok())
                .collect();
            let _ = tx.send(paths);
        });
    rx.await.unwrap_or_default()
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct CheckedVideos {
    videos: Vec<PathBuf>,
    /// Names of files that are no videos.
    rejected: Vec<String>,
}

/// Tell picked or dropped files (#514) that are videos from others.
#[tauri::command]
pub async fn own_videos_check(files: Vec<PathBuf>) -> CheckedVideos {
    check_videos(files)
}

fn check_videos(files: Vec<PathBuf>) -> CheckedVideos {
    let (videos, others): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| is_local_video(f));
    let name = |f: PathBuf| f.file_name().unwrap_or(f.as_os_str()).display().to_string();
    CheckedVideos {
        videos,
        rejected: others.into_iter().map(name).collect(),
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct OwnVideo {
    file: PathBuf,
    /// What the AI should make of this video, besides the prompt for all (#513).
    #[serde(default)]
    prompt: String,
}

/// Add subtitles to these videos (#230), or with `cut` let the AI make one clip from each (#473),
/// after the jobs already waiting. `prompt` tells the AI what to make of all of them.
/// Returns the queue and the jobs added, so the UI can name them.
#[tauri::command]
pub async fn jobs_add_own_videos(
    jobs: tauri::State<'_, Arc<Jobs>>,
    videos: Vec<OwnVideo>,
    cut: bool,
    prompt: String,
) -> Result<OwnVideos, String> {
    let added = own_video_jobs(videos, cut, &prompt)?;
    jobs.enqueue(added.clone());
    Ok(OwnVideos {
        snapshot: jobs.snapshot(),
        added,
    })
}

fn own_video_jobs(videos: Vec<OwnVideo>, cut: bool, prompt: &str) -> Result<Vec<Job>, String> {
    let job = |video: OwnVideo| {
        if !is_local_video(&video.file) {
            return Err(format!("not a video file: {}", video.file.display()));
        }
        if !cut {
            return Ok(Job::own_video(video.file));
        }
        let prompts = [prompt, &video.prompt].map(str::trim);
        Ok(Job {
            ai_prompts: prompts
                .into_iter()
                .filter(|p| !p.is_empty())
                .map(str::to_owned)
                .collect(),
            ..Job::own_cut(video.file)
        })
    };
    videos.into_iter().map(job).collect()
}

#[derive(serde::Serialize)]
pub struct OwnVideos {
    snapshot: Snapshot,
    added: Vec<Job>,
}

/// A listed Twitch clip. When nobody named it, Twitch gives it the title of the stream: that is no
/// hook, so the clip counts as one without a title and the AI writes one (#501).
fn clip_to_render(db: &Db, slug: &str) -> crate::db::Result<Option<TwitchClip>> {
    let mut clip = db.twitch_clip(slug)?;
    if let Some(clip) = &mut clip
        && db.is_stream_title(&clip.channel, &clip.title)?
    {
        clip.title.clear();
    }
    Ok(clip)
}

fn twitch_clip_job(clip: &TwitchClip) -> Job {
    let title = Some(clip.title.trim().to_owned()).filter(|t| !t.is_empty());
    Job::twitch_clip(&clip.slug, title)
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
    super::ensure_runtime(app).await?;
    let platform = platform::current();
    let local = setup::data_dir(platform.as_ref())?;
    let (layout, _) = super::runtime_paths(app, platform.as_ref())?;
    let settings = setup::load(&setup::store(platform.as_ref())?)?;
    let dirs = RunDirs {
        local,
        core_exe: layout.core_exe(),
        env: layout.core_env(),
    };
    let hints = SelectionHints {
        viewer_clips: viewer_clips(app, &dirs.local, &settings, job).await,
        posted: posted_clips(app, &settings),
    };
    let cmd = prepare_run(&dirs, &settings, job, claude::find_installed(), &hints)?;

    let db = app.state::<DbState>();
    if job.own_video_id().is_some() && job.ai_change.is_some() {
        let clips = db.with_app(|db| db.clips().map_err(|e| e.to_string()))?;
        if let Some(clip) = clips.iter().find(|c| c.vod_id == job.vod_id) {
            super::clips::caption_into_plan(clip)?;
        }
    }
    let captions = db.with_app(|db| db.captions(&job.vod_id).map_err(|e| e.to_string()))?;
    let run_id = db.with_app(|db| db.start_run(now()).map_err(|e| e.to_string()))?;
    let tracker = Arc::new(Mutex::new(OutcomeTracker::default()));
    let sink = {
        let (app, tracker, captions) = (app.clone(), Arc::clone(&tracker), captions.clone());
        let vod_id = job.vod_id.clone();
        Box::new(move |batch: Vec<crate::protocol::Envelope>| {
            let mut tracker = tracker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for envelope in &batch {
                tracker.observe(envelope);
                if let Some(clip) = Clip::from_event(envelope, &vod_id, now()) {
                    let saved = app.state::<DbState>().with_app(|db| {
                        db.save_finished_clip(&clip, &captions)
                            .map_err(|e| e.to_string())
                    });
                    if let Err(e) = saved {
                        tracing::error!("could not record the clip: {e}");
                    }
                }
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
    // The core wrote the captions it read at its start: put back those edited since then (#492)
    match db.with_app(|db| db.clips().map_err(|e| e.to_string())) {
        Ok(clips) => clips
            .iter()
            .filter(|c| c.vod_id == job.vod_id)
            .filter(|c| captions.get(&c.index).is_some_and(|old| *old != c.caption))
            .for_each(|c| super::clips::caption_into_list(c, &c.caption)),
        Err(e) => tracing::error!("could not read the captions: {e}"),
    }
    Ok(outcome)
}

/// Asking Twitch for the viewers' clips must not hold up a run for longer.
const VIEWER_CLIPS_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

/// Whether the core will select clips of a VOD in this run, so that viewers' clips matter (#370).
fn selects(local: &Path, settings: &Settings, job: &Job) -> bool {
    settings.config.pipeline.prompt.viewer_clips
        && job.own_video_id().is_none()
        && job.twitch_clip_slug().is_none()
        && (job.reselect
            || !local
                .join("data")
                .join(&job.vod_id)
                .join("selection.json")
                .is_file())
}

/// The Twitch clips viewers made of the VOD (#370). Only a hint for the selection: without a
/// login, or when Twitch does not answer, there are none and the run goes on. The token stays here.
async fn viewer_clips(
    app: &tauri::AppHandle,
    local: &Path,
    settings: &Settings,
    job: &Job,
) -> Vec<ViewerClip> {
    if !selects(local, settings, job) {
        return Vec::new();
    }
    let vod = app
        .state::<DbState>()
        .with_app(|db| db.vod(&job.vod_id).map_err(|e| e.to_string()));
    let Ok(Some(vod)) = vod else {
        return Vec::new();
    };
    let Some(created_at) = vod.created_at else {
        return Vec::new();
    };
    // Not under the timeout below: a refresh that is dropped half way would lose the login
    let token = match app.state::<TwitchState>().auth.access_token().await {
        Ok(token) => token,
        Err(twitch::AuthError::NotLoggedIn) => return Vec::new(),
        Err(e) => {
            tracing::warn!("selecting without the viewers' clips: {e}");
            return Vec::new();
        }
    };
    let helix = twitch::Helix::new(twitch::HELIX_BASE, twitch::client_id());
    let fetch = helix.viewer_clips(&token, &vod.channel, &vod.id, created_at, vod.duration_s);
    match tokio::time::timeout(VIEWER_CLIPS_TIMEOUT, fetch).await {
        Ok(Ok(clips)) => clips,
        Ok(Err(e)) => {
            tracing::warn!("selecting without the viewers' clips: {e}");
            Vec::new()
        }
        Err(_) => {
            tracing::warn!("selecting without the viewers' clips: Twitch took too long");
            Vec::new()
        }
    }
}

/// How earlier clips did on TikTok (#476), from the numbers the gallery fetched; nothing is asked
/// for here. Under the same setting as the review decisions.
fn posted_clips(app: &tauri::AppHandle, settings: &Settings) -> Vec<PostedClip> {
    if !settings.config.pipeline.prompt.learn_from_review {
        return Vec::new();
    }
    app.state::<DbState>()
        .with_app(|db| db.posted_clips().map_err(|e| e.to_string()))
        .unwrap_or_else(|e| {
            tracing::warn!("selecting without the TikTok numbers: {e}");
            Vec::new()
        })
}

/// Where a run reads and writes.
struct RunDirs {
    /// `%LOCALAPPDATA%\VOD2Clips`
    local: PathBuf,
    core_exe: PathBuf,
    env: Vec<(OsString, OsString)>,
}

fn core_paths(local: &Path, output: PathBuf, claude: Option<PathBuf>) -> CorePaths {
    let tools = local.join("tools");
    // A tool that was not downloaded is looked up on PATH by the core (system ffmpeg).
    let existing = |p: PathBuf| p.is_file().then_some(p);
    CorePaths {
        data: local.join("data"),
        output,
        logs: local.join("logs"),
        assets: local.join("assets"),
        models: tools.clone(),
        prompt: existing(local.join("prompts").join("highlights.md")),
        ffmpeg: existing(tools::binary(&tools, "ffmpeg")),
        ffprobe: existing(tools::binary(&tools, "ffprobe")),
        twitch_downloader: existing(tools::binary(&tools, "TwitchDownloaderCLI")),
        claude,
        codex: codex::find_installed(),
    }
}

/// The settings snapshot for analysing a style reference (#167), next to the one of the runs.
pub(super) fn reference_config(platform: &dyn platform::Platform) -> Result<PathBuf, String> {
    let local = setup::data_dir(platform)?;
    let settings = setup::load(&setup::store(platform)?)?;
    let paths = core_paths(&local, local.join("data"), None);
    let file = local.join("run").join("reference.json");
    config::write_core_config(
        &settings.config.pipeline,
        &paths,
        &[],
        &[],
        &SelectionHints::default(),
        &file,
    )
    .map_err(|e| e.to_string())?;
    Ok(file)
}

/// Check that a run can start, write its settings snapshot and build the core command.
fn prepare_run(
    dirs: &RunDirs,
    settings: &Settings,
    job: &Job,
    claude: Option<PathBuf>,
    hints: &SelectionHints,
) -> Result<CoreCommand, String> {
    if let Some(problem) = settings.problems.first() {
        return Err(format!("the settings need attention first: {problem}"));
    }
    let own_video = job.own_video_id().zip(job.source_file.as_deref());
    if own_video.is_none() && settings.config.pipeline.channel.trim().is_empty() {
        return Err("no Twitch channel is set".into());
    }
    if !dirs.core_exe.is_file() {
        return Err("the Python environment is not installed; run the setup again".into());
    }
    let output = settings
        .output_dir
        .clone()
        .ok_or("no output folder is set")?;
    // References only shape the style: a damaged list must not stop the run.
    let references = references::load(&dirs.local).unwrap_or_else(|e| {
        tracing::warn!("running without style references: {e}");
        Vec::new()
    });
    let paths = core_paths(&dirs.local, output, claude);
    let config_file = dirs.local.join("run").join("config.json");
    let mut pipeline = settings.config.pipeline.clone();
    if let Some(file) = assets::active_overlay(&paths.assets, &pipeline.overlay.file) {
        pipeline.overlay.file = file;
    }
    let learned = if pipeline.prompt.learn_from_review {
        crate::learned::load(&dirs.local)
    } else {
        Vec::new()
    };
    config::write_core_config(
        &pipeline,
        &paths,
        &references,
        &learned,
        hints,
        &config_file,
    )
    .map_err(|e| e.to_string())?;

    let mut args: Vec<OsString> = ["run", "--json", "--config"].map(OsString::from).to_vec();
    args.push(config_file.into_os_string());
    if let Some((id, file)) = own_video {
        let option = if job.ai_cut {
            "--cut-file"
        } else {
            "--subtitle-file"
        };
        args.extend([OsString::from(option), file.as_os_str().to_owned()]);
        args.extend(["--file-id", id].map(OsString::from));
    } else if let Some(slug) = job.twitch_clip_slug() {
        args.extend(["--twitch-clip", slug].map(OsString::from));
        if let Some(title) = job.title.as_deref().filter(|t| !t.trim().is_empty()) {
            // One argument: a title like `-_-` would be taken for an option
            args.push(format!("--title={title}").into());
        }
    } else {
        args.extend(["--vod", &job.vod_id].map(OsString::from));
    }
    if job.reselect {
        args.push("--reselect".into());
    }
    if job.select_only {
        args.push("--select-only".into());
    }
    if !job.clips.is_empty() {
        let clips: Vec<String> = job.clips.iter().map(u32::to_string).collect();
        args.extend(["--clips".into(), clips.join(",").into()]);
    }
    if job.ai_cut && own_video.is_none() {
        args.push("--ai-cut".into());
    }
    for prompt in &job.ai_prompts {
        args.push(format!("--ai-prompt={prompt}").into());
    }
    match &job.ai_change {
        // One argument: a wish that starts with `-` would be taken for an option
        Some(AiChange::Wish(wish)) => args.push(format!("--ai-wish={wish}").into()),
        Some(AiChange::Plan(plan)) => {
            let file = dirs.local.join("run").join("ai_plan.json");
            std::fs::write(&file, plan.to_string())
                .map_err(|e| format!("could not save the edited plan: {e}"))?;
            args.extend(["--ai-plan".into(), file.into_os_string()]);
        }
        None => {}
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
