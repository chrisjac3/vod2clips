//! Python runtime for the core (ADR 0003): a pinned `uv` (SHA-256 checked) installs Python 3.12 and
//! syncs the core's locked dependencies into `%LOCALAPPDATA%\VOD2Clips\runtime`. Nothing touches the
//! system Python or `PATH`. `manifest.json` records what is installed; a changed lock file or GPU
//! triggers a new sync.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::platform::Platform;

/// Pinned uv release.
pub const UV_VERSION: &str = "0.13.13";
/// Python version the core is locked against (`requires-python` in `core/pyproject.toml`).
pub const PYTHON_VERSION: &str = "3.12";

/// The uv download for this OS: URL and SHA-256 from the release's `.sha256` file.
#[derive(Debug, Clone)]
pub struct UvAsset {
    pub url: String,
    pub sha256: String,
}

impl UvAsset {
    /// The pinned release for the running OS, or `None` where there is no build yet.
    #[must_use]
    pub fn pinned() -> Option<Self> {
        // Release digests from GitHub; the archive is a zip on Windows, else a tar.gz.
        let (target, sha256) = if cfg!(all(windows, target_arch = "x86_64")) {
            (
                "x86_64-pc-windows-msvc.zip",
                "b656d0fee47bfac6d2656743c74131b248aaadcfa7359fa0b0c05b07d8ed576a",
            )
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            (
                "aarch64-apple-darwin.tar.gz",
                "9e859ab62a9ad9a37ad8f33bb6982fd1529f1d6cd166355b77eb30fec703a5e5",
            )
        } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
            (
                "x86_64-apple-darwin.tar.gz",
                "3d03adbdd9f943190a6cc21042396d084f5389a2f2fdeea947616ed8f39d90f5",
            )
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            (
                "x86_64-unknown-linux-gnu.tar.gz",
                "f5721ccf97321af0b405ca7d615a830a332848e3dfb293bcd93e95c829ab37a9",
            )
        } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
            (
                "aarch64-unknown-linux-gnu.tar.gz",
                "0fde2c32458c8679c6abfd391a99a3c313527d777859ac2331aa9882bff0aa9e",
            )
        } else {
            return None;
        };
        Some(Self {
            url: format!(
                "https://github.com/astral-sh/uv/releases/download/{UV_VERSION}/uv-{target}"
            ),
            sha256: sha256.into(),
        })
    }
}

const EXE: &str = if cfg!(windows) { ".exe" } else { "" };

/// Folder layout below the runtime root.
#[derive(Debug, Clone)]
pub struct Layout {
    pub root: PathBuf,
    /// The uv binary; a test may point this at a fake.
    pub uv: PathBuf,
}

impl Layout {
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        let uv = root.join("uv").join(format!("uv{EXE}"));
        Self { root, uv }
    }

    #[must_use]
    pub fn venv(&self) -> PathBuf {
        self.root.join("venv")
    }

    /// The core's entry point inside the venv.
    #[must_use]
    pub fn core_exe(&self) -> PathBuf {
        let bin = if cfg!(windows) { "Scripts" } else { "bin" };
        self.venv().join(bin).join(format!("vod2clips-core{EXE}"))
    }

    fn manifest_path(&self) -> PathBuf {
        self.root.join("manifest.json")
    }

    /// Environment for uv: everything inside the runtime folder, no user or system config.
    fn uv_env(&self) -> Vec<(OsString, OsString)> {
        let mut env = vec![
            (
                "UV_PYTHON_INSTALL_DIR".into(),
                self.root.join("python").into_os_string(),
            ),
            (
                "UV_CACHE_DIR".into(),
                self.root.join("cache").into_os_string(),
            ),
            (
                "UV_PROJECT_ENVIRONMENT".into(),
                self.venv().into_os_string(),
            ),
            // Executables uv would link for the user (default `~/.local/bin`) stay inside, too.
            (
                "UV_PYTHON_BIN_DIR".into(),
                self.root.join("python").join("bin").into_os_string(),
            ),
            ("UV_PYTHON_PREFERENCE".into(), "only-managed".into()),
            ("UV_NO_MODIFY_PATH".into(), "1".into()),
        ];
        env.extend(self.core_env());
        env
    }

    /// Environment for every core run (ADR 0003). Other programs set `PYTHONHOME` and `PYTHONPATH`
    /// for their own Python: with these the core's would not start. Empty counts as not set.
    #[must_use]
    pub fn core_env(&self) -> Vec<(OsString, OsString)> {
        [
            ("UV_NO_CONFIG", "1"),
            ("PYTHONNOUSERSITE", "1"),
            ("PYTHONUTF8", "1"),
            ("PYTHONIOENCODING", "utf-8"),
            ("PYTHONHOME", ""),
            ("PYTHONPATH", ""),
        ]
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect()
    }
}

/// What `manifest.json` records about the installed runtime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub uv_version: String,
    pub python_version: String,
    /// SHA-256 of the `uv.lock` the venv was synced from.
    pub lock_hash: String,
    pub cuda: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RuntimeState {
    /// Nothing usable installed: first start or after a failed install.
    Missing,
    /// Installed, but the lock file, the uv pin or the GPU changed: a sync brings it up to date.
    Outdated {
        reason: String,
    },
    Ready,
}

/// One phase of the installation, for the progress display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    DownloadUv,
    InstallPython,
    SyncPackages,
}

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    #[error("the Python runtime is not available for this OS yet")]
    Unsupported,
    #[error("could not download uv: {0}")]
    Download(String),
    #[error("the uv download is damaged (checksum mismatch)")]
    Checksum,
    #[error("{step:?} failed: {detail}")]
    Uv { step: Step, detail: String },
    #[error("runtime folder: {0}")]
    Io(#[from] std::io::Error),
}

/// SHA-256 over the core's lock file, `pyproject.toml` and every file below `src/`, as recorded in
/// the manifest. The core is installed as a copy (`--no-editable`), so a new app version with
/// changed core code but the same dependencies must still install it again.
///
/// # Errors
/// If the lock file or a source file cannot be read.
pub fn lock_hash(core_dir: &Path) -> std::io::Result<String> {
    let mut files = vec![core_dir.join("uv.lock")];
    let pyproject = core_dir.join("pyproject.toml");
    if pyproject.is_file() {
        files.push(pyproject);
    }
    collect_files(&core_dir.join("src"), &mut files)?;
    let mut hasher = Sha256::new();
    for file in &files {
        // The relative path too, so moving a file changes the hash
        let rel = file.strip_prefix(core_dir).unwrap_or(file);
        hasher.update(rel.to_string_lossy().replace('\\', "/").as_bytes());
        hasher.update([0]);
        hasher.update(std::fs::read(file)?);
        hasher.update([0]);
    }
    Ok(hex(&hasher.finalize()))
}

/// Files below `dir` in a stable order, without Python caches; nothing when `dir` is missing.
fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<_, _>>()?;
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name == "__pycache__" || name.ends_with(".pyc") {
            continue;
        }
        if path.is_dir() {
            collect_files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

/// Compare what is installed with what this app version needs.
#[must_use]
pub fn state(layout: &Layout, lock_hash: &str, cuda: bool) -> RuntimeState {
    let manifest = std::fs::read(layout.manifest_path())
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Manifest>(&bytes).ok());
    let Some(m) = manifest else {
        return RuntimeState::Missing;
    };
    if !layout.uv.is_file() || !layout.core_exe().is_file() {
        return RuntimeState::Missing;
    }
    let reason = if m.uv_version != UV_VERSION {
        "uv was updated"
    } else if m.lock_hash != lock_hash {
        "the core was updated"
    } else if m.cuda != cuda {
        if cuda {
            "an NVIDIA GPU was found"
        } else {
            "no NVIDIA GPU any more"
        }
    } else {
        return RuntimeState::Ready;
    };
    RuntimeState::Outdated {
        reason: reason.into(),
    }
}

/// Progress callback: the current step and, while downloading, a percentage.
pub type Progress<'a> = &'a (dyn Fn(Step, Option<f64>) + Send + Sync);

pub struct Installer<'a> {
    pub layout: Layout,
    pub asset: Option<UvAsset>,
    pub platform: &'a dyn Platform,
    http: reqwest::Client,
}

impl<'a> Installer<'a> {
    /// # Panics
    /// If the HTTP client cannot be built (no TLS backend), which is a build error.
    #[must_use]
    pub fn new(layout: Layout, asset: Option<UvAsset>, platform: &'a dyn Platform) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("VOD2Clips/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(crate::tools::CONNECT)
            .read_timeout(crate::tools::STALLED)
            .build()
            .expect("HTTP client");
        Self {
            layout,
            asset,
            platform,
            http,
        }
    }

    /// Bring the runtime up to date: download uv if needed, install Python, sync the core's locked
    /// dependencies (with the `cuda` extra if `cuda`), then write the manifest.
    ///
    /// # Errors
    /// Download, checksum, uv or file errors. The manifest is only written after a full success.
    ///
    /// # Panics
    /// Never: the manifest always serializes.
    pub async fn install(
        &self,
        core_dir: &Path,
        cuda: bool,
        progress: Progress<'_>,
    ) -> Result<Manifest, RuntimeError> {
        let lock_hash = lock_hash(core_dir)?;
        let old = std::fs::read(self.layout.manifest_path())
            .ok()
            .and_then(|b| serde_json::from_slice::<Manifest>(&b).ok());
        // Invalidate first: an interrupted install must not look ready.
        let _ = std::fs::remove_file(self.layout.manifest_path());
        let uv_outdated = old.as_ref().is_some_and(|m| m.uv_version != UV_VERSION);
        if !self.layout.uv.is_file() || uv_outdated {
            progress(Step::DownloadUv, Some(0.0));
            self.download_uv(progress).await?;
        }
        progress(Step::InstallPython, None);
        // No `python3.12.exe` in the user's bin folder and no PEP 514 registry entry: the runtime's
        // Python must stay invisible to the rest of the system.
        self.run_uv(
            Step::InstallPython,
            &[
                "python",
                "install",
                PYTHON_VERSION,
                "--no-bin",
                "--no-registry",
            ],
        )
        .await?;
        progress(Step::SyncPackages, None);
        let core = core_dir.as_os_str().to_owned();
        let mut sync: Vec<OsString> = [
            "sync",
            "--frozen",
            "--no-dev",
            "--no-editable",
            // The core keeps its version number between app versions; without this uv keeps
            // the copy built from older sources
            "--reinstall-package",
            "vod2clips-core",
            "--project",
        ]
        .map(OsString::from)
        .to_vec();
        sync.push(core);
        if cuda {
            sync.extend(["--extra", "cuda"].map(OsString::from));
        }
        self.run_uv(Step::SyncPackages, &sync).await?;
        let manifest = Manifest {
            uv_version: UV_VERSION.into(),
            python_version: PYTHON_VERSION.into(),
            lock_hash,
            cuda,
        };
        std::fs::write(
            self.layout.manifest_path(),
            serde_json::to_vec_pretty(&manifest).expect("manifest serializes"),
        )?;
        tracing::info!(cuda, "python runtime ready");
        Ok(manifest)
    }

    /// Delete the runtime folder and install from scratch.
    ///
    /// # Errors
    /// As [`Self::install`], or if the folder cannot be removed.
    pub async fn repair(
        &self,
        core_dir: &Path,
        cuda: bool,
        progress: Progress<'_>,
    ) -> Result<Manifest, RuntimeError> {
        match std::fs::remove_dir_all(&self.layout.root) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        self.install(core_dir, cuda, progress).await
    }

    async fn download_uv(&self, progress: Progress<'_>) -> Result<(), RuntimeError> {
        let asset = self.asset.as_ref().ok_or(RuntimeError::Unsupported)?;
        let mut resp = self
            .http
            .get(&asset.url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| RuntimeError::Download(e.to_string()))?;
        let total = resp.content_length();
        let mut bytes = Vec::with_capacity(usize::try_from(total.unwrap_or(0)).unwrap_or(0));
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| RuntimeError::Download(e.to_string()))?
        {
            bytes.extend_from_slice(&chunk);
            if let Some(total) = total.filter(|t| *t > 0) {
                #[allow(clippy::cast_precision_loss)] // a percentage
                progress(
                    Step::DownloadUv,
                    Some(bytes.len() as f64 * 100.0 / total as f64),
                );
            }
        }
        if !hex(&Sha256::digest(&bytes)).eq_ignore_ascii_case(&asset.sha256) {
            return Err(RuntimeError::Checksum);
        }
        let dir = self.layout.uv.parent().expect("uv lives in a folder");
        std::fs::create_dir_all(dir)?;
        extract_binaries(&bytes, dir)?;
        if !self.layout.uv.is_file() {
            return Err(RuntimeError::Download(
                "uv is missing from the archive".into(),
            ));
        }
        tracing::info!(version = UV_VERSION, "uv downloaded");
        Ok(())
    }

    async fn run_uv<S: AsRef<std::ffi::OsStr>>(
        &self,
        step: Step,
        args: &[S],
    ) -> Result<(), RuntimeError> {
        let mut cmd = tokio::process::Command::new(&self.layout.uv);
        cmd.args(args)
            .envs(self.layout.uv_env())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        self.platform.hide_console(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| RuntimeError::Uv {
            step,
            detail: e.to_string(),
        })?;
        // uv reports on stderr; keep the tail for the error message.
        let mut tail = std::collections::VecDeque::with_capacity(20);
        let mut lines = BufReader::new(child.stderr.take().expect("stderr is piped")).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            tracing::debug!(target: "uv", "{line}");
            if tail.len() == 20 {
                tail.pop_front();
            }
            tail.push_back(line);
        }
        let status = child.wait().await?;
        if status.success() {
            Ok(())
        } else {
            let detail = format!(
                "exit code {:?}: {}",
                status.code(),
                Vec::from(tail).join("\n")
            );
            Err(RuntimeError::Uv { step, detail })
        }
    }
}

/// Write the archive's executables into `dir`, flat. Entries with `..` or absolute paths are skipped.
fn extract_binaries(bytes: &[u8], dir: &Path) -> Result<(), RuntimeError> {
    #[cfg(unix)]
    if bytes.starts_with(&[0x1f, 0x8b]) {
        return extract_tar_gz(bytes, dir);
    }
    extract_zip(bytes, dir)
}

/// The uv release for macOS and Linux: `uv-<target>/uv` and `uvx` in a tar.gz, written flat and executable.
#[cfg(unix)]
fn extract_tar_gz(bytes: &[u8], dir: &Path) -> Result<(), RuntimeError> {
    let bad = |e: std::io::Error| RuntimeError::Download(format!("unreadable archive: {e}"));
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    for entry in archive.entries().map_err(bad)? {
        let mut entry = entry.map_err(bad)?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        // Only the bare file name is used, so `..` or absolute paths cannot leave `dir`.
        let Some(name) = entry
            .path()
            .map_err(bad)?
            .file_name()
            .map(ToOwned::to_owned)
        else {
            continue;
        };
        if Path::new(&name).extension().is_some() {
            continue; // README.md, LICENSE files with a suffix: not executables
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data).map_err(bad)?;
        write_executable(&dir.join(name), &data)?;
    }
    Ok(())
}

fn write_executable(path: &Path, data: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

fn extract_zip(zip_bytes: &[u8], dir: &Path) -> Result<(), RuntimeError> {
    let bad = |e: zip::result::ZipError| RuntimeError::Download(format!("unreadable archive: {e}"));
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).map_err(bad)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(bad)?;
        if entry.is_dir() {
            continue;
        }
        // enclosed_name() rejects absolute paths and `..`; only the bare file name is used.
        let Some(name) = entry
            .enclosed_name()
            .and_then(|p| p.file_name().map(ToOwned::to_owned))
        else {
            continue;
        };
        if !EXE.is_empty()
            && !Path::new(&name)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            continue;
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data)?;
        write_executable(&dir.join(name), &data)?;
    }
    Ok(())
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

#[cfg(test)]
mod tests;
