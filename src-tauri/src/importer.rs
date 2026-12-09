//! Import an existing installation of the original pipeline (a folder with `config.json`,
//! `assets/`, `data/` and `output/`). The source is only read: files are copied, never moved,
//! and nothing in the source folder is written.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::config::{self, Config, FieldError};
use crate::db::{Db, VodStatus};
use crate::platform::Platform;

#[cfg(test)]
mod tests;

/// The scheduled task the original pipeline's setup creates.
pub const SCHEDULED_TASK: &str = "TwitchTikTokClips";

/// Asset folders renamed on import (original name → app name).
const RENAMED: [(&str, &str); 1] = [("musik", "music")];

/// Where imported files go.
#[derive(Debug, Clone)]
pub struct Targets {
    pub assets: PathBuf,
    pub prompts: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Skipped {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ImportReport {
    /// Paths relative to the source folder.
    pub copied: Vec<String>,
    /// Already present with the same content.
    pub unchanged: Vec<String>,
    /// A different file already exists at the target; the existing one was kept.
    pub conflicts: Vec<String>,
    pub skipped: Vec<Skipped>,
    /// VOD ids marked as done.
    pub done_vods: Vec<String>,
    /// The original's own highlight prompt, copied to the prompts folder.
    pub prompt: Option<PathBuf>,
    /// Settings that need attention before the first run.
    pub config_problems: Vec<FieldError>,
    /// The original's scheduled task exists, so both may process the same VOD.
    pub scheduled_task: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("no config.json in {0}: not a pipeline folder")]
    NotAnInstallation(PathBuf),
    #[error("config.json: {0}")]
    Config(String),
    #[error("database: {0}")]
    Db(#[from] crate::db::DbError),
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> ImportError + '_ {
    move |source| ImportError::Io {
        path: path.to_owned(),
        source,
    }
}

/// Import `src` into the app. Returns the settings to save and what happened.
///
/// # Errors
/// A missing or unreadable `config.json`, database errors, or files that cannot be copied.
pub fn import(
    src: &Path,
    targets: &Targets,
    db: &Db,
    now: i64,
    platform: &dyn Platform,
) -> Result<(Config, ImportReport), ImportError> {
    let config_file = src.join("config.json");
    if !config_file.is_file() {
        return Err(ImportError::NotAnInstallation(src.to_owned()));
    }
    let raw: Value =
        serde_json::from_slice(&std::fs::read(&config_file).map_err(io(&config_file))?)
            .map_err(|e| ImportError::Config(e.to_string()))?;
    let (value, _) = config::migrate(raw).map_err(|e| ImportError::Config(e.to_string()))?;
    let mut config = config::parse(value).map_err(|e| ImportError::Config(e.to_string()))?;

    let mut report = ImportReport::default();
    copy_tree(&src.join("assets"), &targets.assets, src, &mut report, true)?;
    rewrite_asset_paths(&mut config, src, targets, &mut report)?;
    let prompts = src.join("prompts");
    if prompts.is_dir() {
        copy_tree(&prompts, &targets.prompts, src, &mut report, false)?;
        let own = targets.prompts.join("highlights.md");
        report.prompt = own.is_file().then_some(own);
    }
    mark_done_vods(src, &config.pipeline.channel, db, now, &mut report)?;
    report.config_problems = config::validate(&config);
    report.scheduled_task = platform.scheduled_task_exists(SCHEDULED_TASK);
    tracing::info!(
        copied = report.copied.len(),
        unchanged = report.unchanged.len(),
        conflicts = report.conflicts.len(),
        skipped = report.skipped.len(),
        done_vods = report.done_vods.len(),
        "installation imported"
    );
    Ok((config, report))
}

fn rel(path: &Path, base: &Path) -> String {
    path.strip_prefix(base)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Copy every file below `from` into `to`, keeping the structure. Hidden files are skipped;
/// with `rename`, top-level folders in [`RENAMED`] get their app name.
fn copy_tree(
    from: &Path,
    to: &Path,
    src: &Path,
    report: &mut ImportReport,
    rename: bool,
) -> Result<(), ImportError> {
    if !from.is_dir() {
        return Ok(());
    }
    let mut stack = vec![(from.to_owned(), to.to_owned())];
    while let Some((dir, target)) = stack.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&dir)
            .map_err(io(&dir))?
            .collect::<Result<_, _>>()
            .map_err(io(&dir))?;
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let file_type = entry.file_type().map_err(io(&path))?;
            if name.starts_with('.') {
                report.skipped.push(Skipped {
                    path: rel(&path, src),
                    reason: "hidden file".into(),
                });
            } else if file_type.is_dir() {
                let target_name = RENAMED
                    .iter()
                    .find(|(old, _)| rename && dir == from && *old == name)
                    .map_or(name.as_str(), |(_, new)| new);
                stack.push((path, target.join(target_name)));
            } else if file_type.is_file() {
                copy_file(&path, &target.join(&name), src, report)?;
            } else {
                report.skipped.push(Skipped {
                    path: rel(&path, src),
                    reason: "not a regular file".into(),
                });
            }
        }
    }
    Ok(())
}

/// Copy one file unless the target exists; an existing target is never overwritten.
fn copy_file(
    from: &Path,
    to: &Path,
    src: &Path,
    report: &mut ImportReport,
) -> Result<(), ImportError> {
    let name = rel(from, src);
    if to.exists() {
        if hash(from)? == hash(to)? {
            report.unchanged.push(name);
        } else {
            report.conflicts.push(name);
        }
        return Ok(());
    }
    let parent = to.parent().expect("target has a folder");
    std::fs::create_dir_all(parent).map_err(io(parent))?;
    // Copy to a temporary name first, so an interrupted import leaves no half file.
    let tmp = to.with_file_name(format!(
        ".{}.import",
        to.file_name().unwrap_or_default().to_string_lossy()
    ));
    std::fs::copy(from, &tmp).map_err(io(from))?;
    std::fs::rename(&tmp, to).map_err(io(to))?;
    report.copied.push(name);
    Ok(())
}

fn hash(path: &Path) -> Result<Vec<u8>, ImportError> {
    let mut file = std::fs::File::open(path).map_err(io(path))?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut HashWriter(&mut hasher)).map_err(io(path))?;
    Ok(hasher.finalize().to_vec())
}

struct HashWriter<'a>(&'a mut Sha256);

impl std::io::Write for HashWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The original resolves `overlay.file` and `endcard` against its own folder (`assets/...`); the
/// app resolves them against its assets folder. Files outside `assets/` are copied in.
fn rewrite_asset_paths(
    config: &mut Config,
    src: &Path,
    targets: &Targets,
    report: &mut ImportReport,
) -> Result<(), ImportError> {
    let pipeline = &mut config.pipeline;
    for value in [&mut pipeline.overlay.file, &mut pipeline.endcard] {
        if value.trim().is_empty() {
            continue;
        }
        let original = Path::new(value.as_str());
        let resolved = if original.is_absolute() {
            original.to_owned()
        } else {
            src.join(original)
        };
        if let Ok(inside) = resolved.strip_prefix(src.join("assets")) {
            let mut parts: Vec<String> = inside
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            if let Some(first) = parts.first_mut()
                && let Some((_, new)) = RENAMED.iter().find(|(old, _)| first == old)
            {
                *first = (*new).to_owned();
            }
            *value = parts.join("/");
        } else if resolved.is_file() {
            let name = resolved
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            copy_file(
                &resolved,
                &targets.assets.join("imported").join(&name),
                src,
                report,
            )?;
            *value = format!("imported/{name}");
        } else {
            report.skipped.push(Skipped {
                path: value.clone(),
                reason: "referenced in config.json but not found".into(),
            });
        }
    }
    Ok(())
}

/// VODs the original finished: `data/state.json` (`done`) and `output/<date>_<vod id>` folders.
fn mark_done_vods(
    src: &Path,
    channel: &str,
    db: &Db,
    now: i64,
    report: &mut ImportReport,
) -> Result<(), ImportError> {
    let mut ids = std::collections::BTreeSet::new();
    let state = src.join("data").join("state.json");
    if let Ok(bytes) = std::fs::read(&state) {
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(v) => ids.extend(
                v.get("done")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|id| {
                        id.as_str()
                            .map(str::to_owned)
                            .or_else(|| id.as_u64().map(|n| n.to_string()))
                    }),
            ),
            Err(e) => report.skipped.push(Skipped {
                path: "data/state.json".into(),
                reason: e.to_string(),
            }),
        }
    }
    let output = src.join("output");
    if let Ok(entries) = std::fs::read_dir(&output) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some((_, id)) = name.split_once('_')
                && !id.is_empty()
                && id.bytes().all(|b| b.is_ascii_digit())
                && entry.path().is_dir()
            {
                ids.insert(id.to_owned());
            }
        }
    }
    for id in ids {
        if !id.bytes().all(|b| b.is_ascii_digit()) || id.is_empty() {
            report.skipped.push(Skipped {
                path: format!("VOD {id}"),
                reason: "not a VOD id".into(),
            });
            continue;
        }
        if db.vod(&id)?.is_none() {
            db.upsert_vod(&id, channel, "", None, None, now)?;
        }
        db.set_vod_status(&id, VodStatus::Done, None, None, now)?;
        report.done_vods.push(id);
    }
    Ok(())
}
