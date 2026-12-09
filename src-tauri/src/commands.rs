//! Tauri commands called by the frontend. Errors are user-facing text; none of them carries a token.

use std::sync::Arc;

use serde::Serialize;
use tokio::sync::Mutex;

use crate::{claude, platform, runtime, twitch};

mod tools;
pub use tools::*;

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

/// Twitch login state shared by the commands.
pub struct TwitchState {
    auth: twitch::TwitchAuth,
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
    let root = platform
        .local_data_dir()
        .ok_or("no folder for local app data on this system")?
        .join("runtime");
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
    use tauri::Emitter;
    let _guard = lock
        .0
        .try_lock()
        .map_err(|_| "the runtime is already being installed")?;
    let platform = platform::current();
    let (layout, core) = runtime_paths(&app, platform.as_ref())?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
