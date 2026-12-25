//! External tools and models (ADR 0008): pinned downloads with resume and SHA-256 checks into
//! `%LOCALAPPDATA%\VOD2Clips\tools`, and detection of a usable system ffmpeg.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::runtime::hex;

#[cfg(test)]
mod tests;

/// What a download unpacks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unpack {
    /// The file itself, saved under this name.
    File(&'static str),
    /// These file names from anywhere in the zip, written flat.
    Zip(&'static [&'static str]),
}

/// A pinned download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub id: &'static str,
    pub version: &'static str,
    pub url: String,
    pub sha256: &'static str,
    pub size: u64,
    pub unpack: Unpack,
    /// For the update check: GitHub `owner/repo` whose latest release tag is compared to `version`.
    pub repo: Option<&'static str>,
}

const EXE: &str = if cfg!(windows) { ".exe" } else { "" };

/// Everything the pipeline needs, in download order. Hashes are the publishers' release digests
/// (ffmpeg, `TwitchDownloaderCLI`) or pinned here after comparing with the original installation.
#[must_use]
pub fn pinned() -> Vec<Asset> {
    let file = |id, version, url: &str, sha256, size, name| Asset {
        id,
        version,
        url: url.to_owned(),
        sha256,
        size,
        unpack: Unpack::File(name),
        repo: None,
    };
    let mut assets = Vec::new();
    // Only Windows has a pinned ffmpeg build; elsewhere ffmpeg comes from PATH (#37).
    #[cfg(windows)]
    assets.push(Asset {
        id: "ffmpeg",
        version: "9.1",
        url: "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip".into(),
        sha256: "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd",
        size: 119_467_219,
        unpack: Unpack::Zip(&["ffmpeg.exe", "ffprobe.exe", "LICENSE"]),
        repo: Some("GyanD/codexffmpeg"),
    });
    if let Some((build, sha256, size)) = twitch_downloader_build() {
        assets.push(Asset {
            id: "twitch-downloader",
            version: "1.56.6",
            url: format!("https://github.com/lay295/TwitchDownloader/releases/download/1.56.6/TwitchDownloaderCLI-1.56.6-{build}.zip"),
            sha256,
            size,
            unpack: Unpack::Zip(if cfg!(windows) {
                &["TwitchDownloaderCLI.exe", "COPYRIGHT.txt", "THIRD-PARTY-LICENSES.txt"]
            } else {
                // The macOS and Linux builds hold only the binary.
                &["TwitchDownloaderCLI"]
            }),
            repo: Some("lay295/TwitchDownloader"),
        });
    }
    assets.extend([
        file(
            "yunet",
            "2023mar",
            "https://media.githubusercontent.com/media/opencv/opencv_zoo/48b10fa505aeb51fbd127fc60a5c660040e823b7/models/face_detection_yunet/face_detection_yunet_2023mar.onnx",
            "8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4",
            232_589,
            "face_detection_yunet_2023mar.onnx",
        ),
        file(
            "rnnoise",
            "cb-2018-08-28",
            "https://raw.githubusercontent.com/GregorR/rnnoise-models/3eee541a283fd3b8f81b85b1748e3b9ccbefa04d/conjoined-burgers-2018-08-28/cb.rnnn",
            "f1357c4e5be9dee8467bead486dfced2d75b640c26ad0b594fa7f102322371d9",
            299_741,
            "rnnoise-cb.rnnn",
        ),
    ]);
    assets
}

/// The `TwitchDownloaderCLI` release build for this OS: name suffix, sha256 (GitHub release
/// digest) and size.
fn twitch_downloader_build() -> Option<(&'static str, &'static str, u64)> {
    if cfg!(all(windows, target_arch = "x86_64")) {
        Some((
            "Windows-x64",
            "5372e234b986989f62063bc5eea9c5875ec55ddced0d01336347371a86722971",
            39_881_905,
        ))
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some((
            "MacOSArm64",
            "63d9ec29d3c0a432e56d129892d362e9659c94acf03a0a928521a4e5a5cd9a93",
            36_780_208,
        ))
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some((
            "MacOS-x64",
            "48e0b3a8d9c6321d46c85b045ec4b6c58b9f344a6955ed18b87d38ac699e1d83",
            37_602_263,
        ))
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some((
            "Linux-x64",
            "14f1e0ae471262da855ca89485100ad7d23a7bf2801c4ed7db4cb35a1921e7d7",
            34_390_095,
        ))
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some((
            "LinuxArm64",
            "b14ced2f89c37ad05b6a30b678075068f7b04177b8a80f2307105803583f42b5",
            33_763_028,
        ))
    } else {
        None
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("could not download {id}: {detail}")]
    Download { id: String, detail: String },
    #[error("the {0} download is damaged (checksum mismatch); it was deleted")]
    Checksum(String),
    #[error("{id}: {detail}")]
    Unpack { id: String, detail: String },
    #[error("tools folder: {0}")]
    Io(#[from] std::io::Error),
}

/// `tools.json`: which version of each asset is in place.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installed(pub std::collections::BTreeMap<String, String>);

pub(crate) const CONNECT: std::time::Duration = std::time::Duration::from_secs(20);
/// A download without any data for this long has lost its connection; the next try resumes it.
pub(crate) const STALLED: std::time::Duration = std::time::Duration::from_mins(1);

pub struct Tools {
    pub dir: PathBuf,
    http: reqwest::Client,
}

impl Tools {
    /// # Panics
    /// If the TLS backend cannot be initialised.
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        Self::with_read_timeout(dir, STALLED)
    }

    fn with_read_timeout(dir: PathBuf, stalled: std::time::Duration) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("VOD2Clips/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(CONNECT)
            .read_timeout(stalled)
            .build()
            .expect("HTTP client");
        Self { dir, http }
    }

    fn manifest(&self) -> PathBuf {
        self.dir.join("tools.json")
    }

    #[must_use]
    pub fn installed(&self) -> Installed {
        std::fs::read(self.manifest())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// The assets not yet present in the pinned version.
    #[must_use]
    pub fn missing<'a>(&self, assets: &'a [Asset]) -> Vec<&'a Asset> {
        let installed = self.installed();
        assets
            .iter()
            .filter(|a| {
                installed.0.get(a.id).map(String::as_str) != Some(a.version) || !self.unpacked(a)
            })
            .collect()
    }

    fn unpacked(&self, asset: &Asset) -> bool {
        match asset.unpack {
            Unpack::File(name) => self.dir.join(name).is_file(),
            Unpack::Zip(names) => names.iter().all(|n| self.dir.join(n).is_file()),
        }
    }

    /// Download, verify and unpack one asset. A `.part` file from an interrupted download is
    /// resumed with an HTTP range request; if the server ignores the range it starts over.
    /// `progress` gets bytes done and the total.
    ///
    /// # Errors
    /// Network errors, a checksum mismatch (the file is deleted) or an unreadable archive.
    pub async fn install(
        &self,
        asset: &Asset,
        progress: &(dyn Fn(u64, u64) + Sync),
    ) -> Result<(), ToolError> {
        tokio::fs::create_dir_all(&self.dir).await?;
        let part = self.dir.join(format!("{}.part", asset.id));
        self.download(asset, &part, progress).await?;
        let digest = hash_file(&part).await?;
        if !digest.eq_ignore_ascii_case(asset.sha256) {
            tokio::fs::remove_file(&part).await?;
            return Err(ToolError::Checksum(asset.id.into()));
        }
        let unpack_err = |detail: String| ToolError::Unpack {
            id: asset.id.into(),
            detail,
        };
        match asset.unpack {
            Unpack::File(name) => tokio::fs::rename(&part, self.dir.join(name)).await?,
            Unpack::Zip(names) => {
                let (part2, dir) = (part.clone(), self.dir.clone());
                tokio::task::spawn_blocking(move || extract(&part2, &dir, names))
                    .await
                    .map_err(|e| unpack_err(e.to_string()))?
                    .map_err(unpack_err)?;
                tokio::fs::remove_file(&part).await?;
            }
        }
        let mut installed = self.installed();
        installed.0.insert(asset.id.into(), asset.version.into());
        write_atomic(
            &self.manifest(),
            &serde_json::to_vec_pretty(&installed).map_err(std::io::Error::other)?,
        )?;
        tracing::info!(id = asset.id, version = asset.version, "tool installed");
        Ok(())
    }

    async fn download(
        &self,
        asset: &Asset,
        part: &Path,
        progress: &(dyn Fn(u64, u64) + Sync),
    ) -> Result<(), ToolError> {
        let err = |e: &dyn std::fmt::Display| ToolError::Download {
            id: asset.id.into(),
            detail: e.to_string(),
        };
        let have = tokio::fs::metadata(part).await.map_or(0, |m| m.len());
        if have == asset.size {
            return Ok(()); // complete; the checksum decides
        }
        let mut req = self.http.get(&asset.url);
        if have > 0 && have < asset.size {
            req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
        }
        let mut resp = req
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| err(&e))?;
        let resume = have > 0 && resp.status() == reqwest::StatusCode::PARTIAL_CONTENT;
        if have > 0 && !resume {
            tracing::info!(
                id = asset.id,
                "server ignored the range request; starting over"
            );
        }
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(resume)
            .truncate(!resume)
            .open(part)
            .await?;
        let mut done = if resume { have } else { 0 };
        while let Some(chunk) = resp.chunk().await.map_err(|e| {
            if e.is_timeout() {
                err(&"the connection was lost; try again to continue")
            } else {
                err(&e)
            }
        })? {
            file.write_all(&chunk).await?;
            done += chunk.len() as u64;
            if done > asset.size {
                drop(file);
                tokio::fs::remove_file(part).await?;
                return Err(ToolError::Checksum(asset.id.into()));
            }
            progress(done, asset.size);
        }
        file.flush().await?;
        Ok(())
    }
}

async fn hash_file(path: &Path) -> std::io::Result<String> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut hasher = Sha256::new();
        let mut file = std::fs::File::open(path)?;
        let mut buf = vec![0; 1 << 20];
        loop {
            let n = std::io::Read::read(&mut file, &mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        Ok(hex(&hasher.finalize()))
    })
    .await
    .map_err(std::io::Error::other)?
}

/// Write the zip entries whose file name is in `names` flat into `dir`; all of them must exist.
fn extract(zip: &Path, dir: &Path, names: &[&str]) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(zip).map_err(|e| e.to_string())?)
        .map_err(|e| format!("unreadable archive: {e}"))?;
    let mut found = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        // enclosed_name() rejects absolute paths and `..`; only the bare file name is used.
        let Some(name) = entry
            .enclosed_name()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        else {
            continue;
        };
        if entry.is_dir() || !names.contains(&name.as_str()) || found.contains(&name) {
            continue;
        }
        let tmp = dir.join(format!("{name}.tmp"));
        std::io::copy(
            &mut entry,
            &mut std::fs::File::create(&tmp).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if Path::new(&name).extension().is_none() {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
        }
        std::fs::rename(&tmp, dir.join(&name)).map_err(|e| e.to_string())?;
        found.push(name);
    }
    match names.iter().find(|n| !found.iter().any(|f| f == *n)) {
        Some(missing) => Err(format!("{missing} is missing from the archive")),
        None => Ok(()),
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)
}

/// Why a system ffmpeg cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum FfmpegProblem {
    NotFound,
    TooOld { version: String },
    MissingFilters { filters: Vec<String> },
}

/// Filters the pipeline uses that not every build has: libass subtitles, `RNNoise`, ducking.
pub const REQUIRED_FILTERS: [&str; 3] = ["ass", "arnndn", "sidechaincompress"];

/// Judge an ffmpeg from the output of `ffmpeg -version` and `ffmpeg -filters`. Release builds
/// need major version 6 or newer; git builds (`N-…`) are newer than any release.
///
/// # Errors
/// What makes it unusable.
pub fn check_ffmpeg(version_out: &str, filters_out: &str) -> Result<String, FfmpegProblem> {
    let version = version_out
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("ffmpeg version "))
        .and_then(|rest| rest.split_whitespace().next())
        .ok_or(FfmpegProblem::NotFound)?
        .to_owned();
    let major = version
        .trim_start_matches(|c: char| !c.is_ascii_digit())
        .split(['.', '-'])
        .next()
        .and_then(|m| m.parse::<u32>().ok());
    if !version.starts_with("N-") && major.is_none_or(|m| m < 6) {
        return Err(FfmpegProblem::TooOld { version });
    }
    let present: Vec<&str> = filters_out
        .lines()
        .filter_map(|l| l.split_whitespace().nth(1))
        .collect();
    let missing: Vec<String> = REQUIRED_FILTERS
        .iter()
        .filter(|f| !present.contains(f))
        .map(|f| (*f).to_owned())
        .collect();
    if missing.is_empty() {
        Ok(version)
    } else {
        Err(FfmpegProblem::MissingFilters { filters: missing })
    }
}

/// Run `ffmpeg` (a path or a name on `PATH`) and judge it with [`check_ffmpeg`].
///
/// # Errors
/// See [`check_ffmpeg`]; a binary that does not start is `NotFound`.
pub async fn probe_ffmpeg(
    ffmpeg: &Path,
    platform: &dyn crate::platform::Platform,
) -> Result<String, FfmpegProblem> {
    let run = |arg: &'static str| {
        let mut cmd = tokio::process::Command::new(ffmpeg);
        cmd.args(["-hide_banner", arg])
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true);
        platform.hide_console(&mut cmd);
        async move { cmd.output().await.ok().filter(|o| o.status.success()) }
    };
    let (Some(v), Some(f)) = (run("-version").await, run("-filters").await) else {
        return Err(FfmpegProblem::NotFound);
    };
    check_ffmpeg(
        &String::from_utf8_lossy(&v.stdout),
        &String::from_utf8_lossy(&f.stdout),
    )
}

/// The path of a bundled tool binary, e.g. `ffmpeg` → `<dir>\ffmpeg.exe`.
#[must_use]
pub fn binary(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}{EXE}"))
}

/// The latest release tag of `repo` when it differs from `current`; `None` when up to date.
/// `api` is `https://api.github.com` (a mock server in tests).
///
/// # Errors
/// Network or API errors.
pub async fn newer_release(
    http: &reqwest::Client,
    api: &str,
    repo: &str,
    current: &str,
) -> Result<Option<String>, String> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
    }
    let release: Release = http
        .get(format!("{api}/repos/{repo}/releases/latest"))
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let tag = release.tag_name.trim_start_matches('v');
    Ok((tag != current).then(|| tag.to_owned()))
}

impl Tools {
    /// The HTTP client, for [`newer_release`].
    #[must_use]
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }
}
