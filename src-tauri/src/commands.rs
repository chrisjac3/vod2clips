//! Tauri commands called by the frontend. Errors are user-facing text; none of them carries a token.

use std::sync::Arc;

use serde::Serialize;
use tokio::sync::Mutex;

use crate::{claude, codex, db, local_ai, platform, runtime, twitch};

mod assets;
mod clips;
mod models;
mod tools;
pub use assets::*;
pub use clips::*;
pub use models::*;
pub use tools::*;
mod jobs;
mod logs;
mod references;
mod setup;
mod support;
mod tiktok;
mod update;
mod wizard;
mod youtube;
pub use jobs::*;
pub use logs::*;
pub use references::*;
pub use setup::*;
pub use support::*;
pub use tiktok::*;
pub use update::*;
pub use wizard::*;
pub use youtube::*;

/// The app settings as saved, or `None` when they cannot be read.
#[must_use]
pub fn app_settings() -> Option<crate::config::App> {
    setup::store(platform::current().as_ref())
        .and_then(|s| s.load().map_err(|e| e.to_string()))
        .ok()
        .map(|c| c.app)
}
mod review;
mod twitch_clips;
mod vods;
pub use review::*;
pub use twitch_clips::*;
pub use vods::*;

/// Claude Code location, version and login state for the settings card and the setup wizard.
#[tauri::command]
pub async fn claude_status() -> claude::ClaudeStatus {
    claude::status(claude::find_installed(), platform::current().as_ref()).await
}

/// Open a terminal with `claude auth login`; resolves with the new status once it is closed.
#[tauri::command]
pub async fn claude_login() -> Result<claude::ClaudeStatus, String> {
    let platform = platform::current();
    let bin = claude::find_installed().ok_or("Claude Code is not installed")?;
    let mut terminal = claude::open_login(&bin, platform.as_ref())
        .map_err(|e| format!("could not open a terminal: {e}"))?;
    let _ = terminal.wait().await;
    Ok(claude::status(Some(bin), platform.as_ref()).await)
}

/// Codex CLI location, version and login state (#130).
#[tauri::command]
pub async fn codex_status() -> claude::ClaudeStatus {
    codex::status(codex::find_installed(), platform::current().as_ref()).await
}

/// Open a terminal with `codex login`; resolves with the new status once it is closed.
#[tauri::command]
pub async fn codex_login() -> Result<claude::ClaudeStatus, String> {
    let platform = platform::current();
    let bin = codex::find_installed().ok_or("Codex is not installed")?;
    let mut terminal = codex::open_login(&bin, platform.as_ref())
        .map_err(|e| format!("could not open a terminal: {e}"))?;
    let _ = terminal.wait().await;
    Ok(codex::status(Some(bin), platform.as_ref()).await)
}

/// The models of the server at `url` on this computer (#130).
#[tauri::command]
pub async fn local_models(url: String) -> Result<Vec<String>, String> {
    local_ai::models(&url).await
}

/// Twitch login state shared by the commands.
pub struct TwitchState {
    pub(super) auth: twitch::TwitchAuth,
    pending: Mutex<Option<twitch::DeviceLogin>>,
}

impl TwitchState {
    #[must_use]
    pub fn new() -> Self {
        let store: Arc<dyn twitch::TokenStore> = Arc::new(twitch::KeyringStore::new());
        Self {
            auth: twitch::TwitchAuth::new(twitch::ID_BASE, twitch::client_id(), store),
            pending: Mutex::new(None),
        }
    }
}

impl Default for TwitchState {
    fn default() -> Self {
        Self::new()
    }
}

/// What the login dialog shows: the code to enter and where.
#[derive(Serialize)]
pub struct TwitchLoginPrompt {
    user_code: String,
    verification_uri: String,
    expires_in_s: u64,
}

/// Start a Twitch login; then call `twitch_login_wait`.
#[tauri::command]
pub async fn twitch_login_start(
    state: tauri::State<'_, TwitchState>,
) -> Result<TwitchLoginPrompt, String> {
    let login = state.auth.start_login().await.map_err(|e| e.to_string())?;
    let prompt = TwitchLoginPrompt {
        user_code: login.user_code.clone(),
        verification_uri: login.verification_uri.clone(),
        expires_in_s: login
            .expires_at
            .saturating_duration_since(std::time::Instant::now())
            .as_secs(),
    };
    *state.pending.lock().await = Some(login);
    Ok(prompt)
}

/// Wait until the user has entered the code (or it expired).
#[tauri::command]
pub async fn twitch_login_wait(
    state: tauri::State<'_, TwitchState>,
) -> Result<twitch::TwitchUser, String> {
    let login = state
        .pending
        .lock()
        .await
        .clone()
        .ok_or("no Twitch login in progress")?;
    let result = state.auth.wait_for_login(&login).await;
    state.pending.lock().await.take();
    result.map_err(|e| e.to_string())
}

/// The logged-in Twitch account, or `null`.
#[tauri::command]
pub async fn twitch_status(
    state: tauri::State<'_, TwitchState>,
) -> Result<Option<twitch::TwitchUser>, String> {
    state.auth.user().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn twitch_logout(state: tauri::State<'_, TwitchState>) -> Result<(), String> {
    state.auth.logout().await.map_err(|e| e.to_string())
}

/// Serializes runtime installs: a second request while one runs is refused.
#[derive(Default)]
pub struct RuntimeLock(Mutex<()>);

/// Runtime state for the wizard and settings.
#[derive(Serialize)]
pub struct RuntimeInfo {
    #[serde(flatten)]
    state: runtime::RuntimeState,
    /// Whether the CUDA packages are (to be) installed.
    cuda: bool,
    root: std::path::PathBuf,
}

/// One progress update, emitted as `runtime://progress`.
#[derive(Clone, Serialize)]
pub struct RuntimeProgress {
    step: runtime::Step,
    /// Whole percent while downloading, otherwise `null`.
    pct: Option<u8>,
}

fn runtime_paths(
    app: &tauri::AppHandle,
    platform: &dyn platform::Platform,
) -> Result<(runtime::Layout, std::path::PathBuf), String> {
    use tauri::Manager;
    let root = setup::data_dir(platform)?.join("runtime");
    let core = app
        .path()
        .resolve("core", tauri::path::BaseDirectory::Resource)
        .map_err(|e| format!("bundled core not found: {e}"))?;
    if !core.join("uv.lock").is_file() {
        return Err(format!("bundled core is incomplete: {}", core.display()));
    }
    Ok((runtime::Layout::new(root), core))
}

fn runtime_info(
    layout: &runtime::Layout,
    core: &std::path::Path,
    cuda: bool,
) -> Result<RuntimeInfo, String> {
    let hash = runtime::lock_hash(core).map_err(|e| format!("bundled core: {e}"))?;
    Ok(RuntimeInfo {
        state: runtime::state(layout, &hash, cuda),
        cuda,
        root: layout.root.clone(),
    })
}

/// Whether the Python runtime is installed and current.
#[tauri::command]
pub async fn runtime_status(app: tauri::AppHandle) -> Result<RuntimeInfo, String> {
    let platform = platform::current();
    let (layout, core) = runtime_paths(&app, platform.as_ref())?;
    runtime_info(&layout, &core, platform.has_nvidia_gpu())
}

/// Install or update the runtime (`repair`: from an empty folder). Emits `runtime://progress`.
#[tauri::command]
pub async fn runtime_install(
    app: tauri::AppHandle,
    lock: tauri::State<'_, RuntimeLock>,
    repair: bool,
) -> Result<RuntimeInfo, String> {
    let _guard = lock
        .0
        .try_lock()
        .map_err(|_| "the runtime is already being installed")?;
    sync_runtime(&app, repair).await
}

/// Install or update the runtime; the caller holds the [`RuntimeLock`].
async fn sync_runtime(app: &tauri::AppHandle, repair: bool) -> Result<RuntimeInfo, String> {
    use tauri::{Emitter, Manager};
    let platform = platform::current();
    let (layout, core) = runtime_paths(app, platform.as_ref())?;
    app.state::<ModelDownload>().stop().await;
    let cuda = platform.has_nvidia_gpu();
    let installer = runtime::Installer::new(
        layout.clone(),
        runtime::UvAsset::pinned(),
        platform.as_ref(),
    );
    let throttle = ProgressThrottle::default();
    let emit = |step, pct: Option<f64>| {
        if let Some(update) = throttle.next(step, pct) {
            let _ = app.emit("runtime://progress", update);
        }
    };
    let result = if repair {
        installer.repair(&core, cuda, &emit).await
    } else {
        installer.install(&core, cuda, &emit).await
    };
    result.map_err(|e| e.to_string())?;
    runtime_info(&layout, &core, cuda)
}

/// What a job does about the runtime before it starts (#148).
#[derive(Debug, PartialEq, Eq)]
enum BeforeJob {
    Run,
    /// Outdated, e.g. after an app update with a new core: a sync brings it up to date.
    Update,
    /// Nothing installed: only the wizard can set it up (it may download several GB).
    Fail,
}

fn before_job(state: &runtime::RuntimeState) -> BeforeJob {
    match state {
        runtime::RuntimeState::Ready => BeforeJob::Run,
        runtime::RuntimeState::Outdated { .. } => BeforeJob::Update,
        runtime::RuntimeState::Missing => BeforeJob::Fail,
    }
}

/// Bring an outdated runtime up to date before a job, so that no job runs an old core (#148).
///
/// # Errors
/// The runtime is missing, or the update failed.
pub(crate) async fn ensure_runtime(app: &tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager;
    let platform = platform::current();
    let (layout, core) = runtime_paths(app, platform.as_ref())?;
    let cuda = platform.has_nvidia_gpu();
    match before_job(&runtime_info(&layout, &core, cuda)?.state) {
        BeforeJob::Run => return Ok(()),
        BeforeJob::Fail => {
            return Err(
                "the Python environment is not installed: set it up in Settings, Run setup again"
                    .into(),
            );
        }
        BeforeJob::Update => {}
    }
    let lock = app.state::<RuntimeLock>();
    let _guard = lock.0.lock().await;
    // An install from the wizard may have finished while this job waited for the lock.
    let state = runtime_info(&layout, &core, cuda)?.state;
    if let runtime::RuntimeState::Outdated { reason } = &state {
        tracing::info!(%reason, "runtime outdated, updating it before the job");
        sync_runtime(app, false).await?;
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn only_an_outdated_runtime_is_updated_before_a_job() {
    use runtime::RuntimeState as S;
    assert_eq!(before_job(&S::Ready), BeforeJob::Run);
    let outdated = S::Outdated {
        reason: "the core was updated".into(),
    };
    assert_eq!(before_job(&outdated), BeforeJob::Update);
    assert_eq!(before_job(&S::Missing), BeforeJob::Fail);
}

/// Lets an update through when the step changes or the whole percent does.
#[derive(Default)]
struct ProgressThrottle(std::sync::Mutex<Option<(runtime::Step, Option<u8>)>>);

impl ProgressThrottle {
    fn next(&self, step: runtime::Step, pct: Option<f64>) -> Option<RuntimeProgress> {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped to 0..=100
        let pct = pct.map(|p| p.clamp(0.0, 100.0).floor() as u8);
        let mut last = self.0.lock().unwrap();
        if *last == Some((step, pct)) {
            return None;
        }
        *last = Some((step, pct));
        Some(RuntimeProgress { step, pct })
    }
}

/// The state database at `<data folder>\state.db`, opened on first use and again when the data
/// folder changed.
#[derive(Default)]
pub struct DbState(std::sync::Mutex<Option<(std::path::PathBuf, db::Db)>>);

impl DbState {
    fn with<T>(
        &self,
        dir: Result<std::path::PathBuf, String>,
        f: impl FnOnce(&db::Db) -> Result<T, String>,
    ) -> Result<T, String> {
        let dir = dir?;
        let mut guard = self.0.lock().map_err(|_| "database lock poisoned")?;
        if guard.as_ref().is_none_or(|(open, _)| *open != dir) {
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            let db = db::Db::open(&dir.join("state.db")).map_err(|e| format!("database: {e}"))?;
            *guard = Some((dir, db));
        }
        f(&guard.as_ref().expect("opened above").1)
    }

    fn with_app<T>(&self, f: impl FnOnce(&db::Db) -> Result<T, String>) -> Result<T, String> {
        self.with(setup::data_dir(platform::current().as_ref()), f)
    }
}

/// Claude usage of a run (`run_id`, or else the run in progress), the last 5 hours, today and
/// the last 7 days.
#[tauri::command]
pub async fn usage_summary(
    state: tauri::State<'_, DbState>,
    run_id: Option<i64>,
) -> Result<db::UsageSummary, String> {
    state.with_app(|db| {
        let run_id = match run_id {
            Some(id) => Some(id),
            None => db.active_run().map_err(|e| format!("database: {e}"))?,
        };
        db.usage_summary(&chrono::Local::now(), run_id)
            .map_err(|e| format!("database: {e}"))
    })
}

/// Import `logs\claude_usage.csv` of the original pipeline; times are read as local time.
#[tauri::command]
pub async fn usage_import_csv(
    state: tauri::State<'_, DbState>,
    path: std::path::PathBuf,
) -> Result<db::ImportReport, String> {
    state.with_app(|db| import_usage_file(db, &path))
}

fn import_usage_file(db: &db::Db, path: &std::path::Path) -> Result<db::ImportReport, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    db.import_usage_csv(std::io::BufReader::new(file), &chrono::Local)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_database_opens_once_and_imports_usage_files() {
        let tmp = tempfile::tempdir().unwrap();
        let state = DbState::default();
        let dir = tmp.path().join("data");
        let csv = tmp.path().join("claude_usage.csv");
        std::fs::write(
            &csv,
            "zeit;vod;modell;input;cache_write;cache_read;output;kosten_usd;dauer_s
             2026-12-08 17:35:08;1;sonnet;2;3;4;5;0.5;6.0
",
        )
        .unwrap();
        let report = state
            .with(Ok(dir.clone()), |db| import_usage_file(db, &csv))
            .unwrap();
        assert_eq!(report.imported, 1);
        assert!(dir.join("state.db").is_file());
        // The same folder reuses the open database: the row is already there.
        let again = state
            .with(Ok(dir.clone()), |db| import_usage_file(db, &csv))
            .unwrap();
        assert_eq!(again.duplicates, 1);
        let missing = state
            .with(Ok(dir.clone()), |db| {
                import_usage_file(db, &tmp.path().join("nope.csv"))
            })
            .unwrap_err();
        assert!(missing.contains("nope.csv"), "{missing}");

        // Another data folder opens its own database there.
        let moved = tmp.path().join("elsewhere");
        let fresh = state
            .with(Ok(moved.clone()), |db| import_usage_file(db, &csv))
            .unwrap();
        assert_eq!(fresh.imported, 1);
        assert!(moved.join("state.db").is_file());
    }

    #[test]
    fn without_a_data_folder_the_database_reports_it() {
        let err = DbState::default()
            .with(Err("no folder for local app data".into()), |_| Ok(()))
            .unwrap_err();
        assert!(err.contains("no folder"), "{err}");
    }

    #[test]
    fn progress_is_sent_per_step_and_whole_percent() {
        let t = ProgressThrottle::default();
        let sent: Vec<_> = [
            (runtime::Step::DownloadUv, Some(0.0)),
            (runtime::Step::DownloadUv, Some(0.4)),
            (runtime::Step::DownloadUv, Some(1.2)),
            (runtime::Step::DownloadUv, Some(1.9)),
            (runtime::Step::DownloadUv, Some(100.0)),
            (runtime::Step::InstallPython, None),
            (runtime::Step::InstallPython, None),
            (runtime::Step::SyncPackages, None),
        ]
        .into_iter()
        .filter_map(|(s, p)| t.next(s, p))
        .map(|u| (u.step, u.pct))
        .collect();
        assert_eq!(
            sent,
            [
                (runtime::Step::DownloadUv, Some(0)),
                (runtime::Step::DownloadUv, Some(1)),
                (runtime::Step::DownloadUv, Some(100)),
                (runtime::Step::InstallPython, None),
                (runtime::Step::SyncPackages, None),
            ]
        );
    }

    /// Every file of the core package must be shipped, or the bundled runtime install breaks.
    #[test]
    fn bundle_resources_cover_the_core_package() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let conf: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("tauri.conf.json")).unwrap())
                .unwrap();
        let resources = conf["bundle"]["resources"]
            .as_object()
            .expect("resources map");
        let covered = |rel: &str| {
            resources.iter().any(|(src, dst)| {
                let src = src.trim_start_matches("../");
                let dst = dst.as_str().unwrap();
                if let Some(dir) = src.strip_suffix("/*").or_else(|| {
                    src.strip_suffix("/*.py").filter(|_| {
                        std::path::Path::new(rel)
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("py"))
                    })
                }) {
                    let rest = rel.strip_prefix(dir).and_then(|r| r.strip_prefix('/'));
                    rest.is_some_and(|r| !r.contains('/')) && dst == format!("{dir}/")
                } else {
                    src == rel && dst == rel
                }
            })
        };
        let core = root.join("../core");
        let mut files = vec![
            "core/pyproject.toml".to_owned(),
            "core/uv.lock".to_owned(),
            "core/README.md".to_owned(),
        ];
        let mut stack = vec![core.join("src")];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.file_name().is_some_and(|n| n == "__pycache__") {
                    continue;
                }
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_none_or(|e| e != "pyc") {
                    let rel = path
                        .strip_prefix(&core)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    files.push(format!("core/{rel}"));
                }
            }
        }
        let missing: Vec<_> = files.iter().filter(|f| !covered(f)).collect();
        assert!(missing.is_empty(), "not in bundle.resources: {missing:?}");
    }
}
