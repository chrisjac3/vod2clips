//! The user's local Claude Code CLI (ADR 0005): find it, read its version and login state, and open
//! a terminal for `claude auth login`.
//!
//! Of `claude auth status --json` only `loggedIn`, `authMethod` and `subscriptionType` are read.
//! The raw output also holds the account e-mail and organisation: it is parsed straight into
//! [`RawAuth`], never stored, never logged, and never part of an error message.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::platform::Platform;

/// How long `--version` and `auth status` may take.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);

/// File names tried in every `PATH` folder: the native installer's `claude.exe` and npm's `claude.cmd`.
#[cfg(windows)]
const NAMES: &[&str] = &["claude.exe", "claude.cmd"];
#[cfg(not(windows))]
const NAMES: &[&str] = &["claude"];

/// What the settings card and the setup wizard show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ClaudeStatus {
    NotInstalled,
    /// Lacks options the app needs (only reported for Codex, #130).
    Outdated {
        path: PathBuf,
        version: Option<String>,
    },
    Installed {
        path: PathBuf,
        /// e.g. `2.1.340`; `None` if `--version` gave nothing usable.
        version: Option<String>,
        auth: Auth,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Auth {
    LoggedIn {
        /// e.g. `claude.ai`; empty if not reported.
        method: String,
        /// e.g. `pro`, `max`; `None` for API-key logins.
        subscription: Option<String>,
    },
    LoggedOut,
    /// The status could not be read; `reason` never contains the CLI's output.
    Unknown {
        reason: String,
    },
}

/// The only fields read from `claude auth status --json`; everything else is ignored by serde.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAuth {
    logged_in: bool,
    #[serde(default)]
    auth_method: Option<String>,
    #[serde(default)]
    subscription_type: Option<String>,
}

/// Where `claude` is: the first match in `path` (the `PATH` value), then `~/.local/bin`.
#[must_use]
pub fn find(path: Option<&OsString>, home: Option<&Path>) -> Option<PathBuf> {
    find_named(NAMES, path, home)
}

fn find_named(names: &[&str], path: Option<&OsString>, home: Option<&Path>) -> Option<PathBuf> {
    let dirs = path.map(std::env::split_paths).into_iter().flatten();
    let fallback = home.map(|h| h.join(".local").join("bin"));
    dirs.chain(fallback)
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|candidate| candidate.is_file())
}

/// [`find`] with this process's `PATH` and home folder.
#[must_use]
pub fn find_installed() -> Option<PathBuf> {
    find_on_system(NAMES)
}

/// The first of these programs in this process's `PATH` or `~/.local/bin`.
pub(crate) fn find_on_system(names: &[&str]) -> Option<PathBuf> {
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    find_named(names, std::env::var_os("PATH").as_ref(), home.as_deref())
}

/// Version, login state and location of the given `claude` (or [`ClaudeStatus::NotInstalled`]).
pub async fn status(bin: Option<PathBuf>, platform: &dyn Platform) -> ClaudeStatus {
    let Some(path) = bin else {
        return ClaudeStatus::NotInstalled;
    };
    let version = match run(&path, &["--version"], platform).await {
        Ok(out) => parse_version(&String::from_utf8_lossy(&out.stdout)),
        Err(reason) => {
            tracing::warn!(%reason, "claude --version failed");
            None
        }
    };
    let auth = match run(&path, &["auth", "status", "--json"], platform).await {
        Ok(out) => parse_auth(&out.stdout),
        Err(reason) => Auth::Unknown { reason },
    };
    match &auth {
        Auth::LoggedIn {
            method,
            subscription,
        } => {
            tracing::info!(?version, %method, ?subscription, "claude: logged in");
        }
        Auth::LoggedOut => tracing::info!(?version, "claude: logged out"),
        Auth::Unknown { reason } => {
            tracing::warn!(?version, %reason, "claude: login state unknown");
        }
    }
    ClaudeStatus::Installed {
        path,
        version,
        auth,
    }
}

/// Open a terminal running `claude auth login`; the child exits when the user closes the window.
///
/// # Errors
/// If the terminal cannot be opened.
pub fn open_login(bin: &Path, platform: &dyn Platform) -> std::io::Result<tokio::process::Child> {
    platform.open_terminal(bin, &["auth", "login"])
}

/// Run a short check. The error text is ours only: stdout/stderr never go into it.
pub(crate) async fn run(
    bin: &Path,
    args: &[&str],
    platform: &dyn Platform,
) -> Result<std::process::Output, String> {
    let mut cmd = tokio::process::Command::new(bin);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    platform.hide_console(&mut cmd);
    let name = bin.file_stem().unwrap_or_default().to_string_lossy();
    match tokio::time::timeout(CHECK_TIMEOUT, cmd.output()).await {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(e)) => Err(format!("could not run {name}: {}", e.kind())),
        Err(_) => Err(format!(
            "{name} did not answer within {} s",
            CHECK_TIMEOUT.as_secs()
        )),
    }
}

/// `2.1.340 (Claude Code)` → `2.1.340`.
pub(crate) fn parse_version(stdout: &str) -> Option<String> {
    stdout
        .split_whitespace()
        .find(|token| token.starts_with(|c: char| c.is_ascii_digit()) && token.contains('.'))
        .map(str::to_owned)
}

/// The JSON is read regardless of the exit code: a logged-out CLI may exit non-zero.
fn parse_auth(stdout: &[u8]) -> Auth {
    match serde_json::from_slice::<RawAuth>(stdout) {
        Ok(raw) if raw.logged_in => Auth::LoggedIn {
            method: raw.auth_method.unwrap_or_default(),
            subscription: raw.subscription_type.filter(|s| !s.is_empty()),
        },
        Ok(_) => Auth::LoggedOut,
        // serde_json's message may quote input; only the category is kept.
        Err(e) => Auth::Unknown {
            reason: format!("unexpected auth status output ({:?})", e.classify()),
        },
    }
}

#[cfg(test)]
mod tests;
