//! The user's own Codex CLI (#130, ADR 0010): the same checks as for Claude Code. Only exit
//! codes, the version and the list of options are read, never an account or a credentials file.

use std::path::{Path, PathBuf};

use crate::claude::{self, Auth, ClaudeStatus};
use crate::platform::Platform;

#[cfg(windows)]
const NAMES: &[&str] = &["codex.exe", "codex.cmd"];
#[cfg(not(windows))]
const NAMES: &[&str] = &["codex"];

/// Options the core calls Codex with (`providers.codex_command`); older versions lack them.
const NEEDED: &[&str] = &["--ephemeral", "--ignore-user-config", "--ignore-rules"];

/// Where `codex` is, searched like Claude Code.
#[must_use]
pub fn find_installed() -> Option<PathBuf> {
    claude::find_on_system(NAMES)
}

/// Version, login state and location of the given `codex`.
pub async fn status(bin: Option<PathBuf>, platform: &dyn Platform) -> ClaudeStatus {
    let Some(path) = bin else {
        return ClaudeStatus::NotInstalled;
    };
    let text = |out: std::process::Output| String::from_utf8_lossy(&out.stdout).into_owned();
    let version = claude::run(&path, &["--version"], platform).await;
    let version = version
        .ok()
        .and_then(|out| claude::parse_version(&text(out)));
    let auth = match claude::run(&path, &["exec", "--help"], platform).await {
        Err(reason) => Auth::Unknown { reason },
        Ok(help) => {
            let help = text(help);
            if !NEEDED.iter().all(|option| help.contains(option)) {
                return ClaudeStatus::Outdated { path, version };
            }
            match claude::run(&path, &["login", "status"], platform).await {
                Ok(out) if out.status.success() => Auth::LoggedIn {
                    method: String::new(),
                    subscription: None,
                },
                Ok(_) => Auth::LoggedOut,
                Err(reason) => Auth::Unknown { reason },
            }
        }
    };
    ClaudeStatus::Installed {
        path,
        version,
        auth,
    }
}

/// Open a terminal running `codex login`.
///
/// # Errors
/// If the terminal cannot be opened.
pub fn open_login(bin: &Path, platform: &dyn Platform) -> std::io::Result<tokio::process::Child> {
    platform.open_terminal(bin, &["login"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform;

    fn fake(dir: &Path, options: &str, login_exit: i32) -> PathBuf {
        #[cfg(windows)]
        let (name, script) = (
            "codex.cmd",
            format!(
                "@echo off\r\nif \"%1\"==\"--version\" (echo codex-cli 0.177.3& exit /b 0)\r\n\
                 if \"%1\"==\"exec\" (echo {options}& exit /b 0)\r\n\
                 if \"%1\"==\"login\" exit /b {login_exit}\r\nexit /b 9\r\n"
            ),
        );
        #[cfg(not(windows))]
        let (name, script) = (
            "codex",
            format!(
                "#!/bin/sh\ncase \"$1\" in\n--version) echo 'codex-cli 0.177.3';;\n\
                 exec) echo '{options}';;\nlogin) exit {login_exit};;\n*) exit 9;;\nesac\n"
            ),
        );
        let path = dir.join(name);
        std::fs::write(&path, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    async fn check(options: &str, login_exit: i32) -> ClaudeStatus {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake(dir.path(), options, login_exit);
        status(Some(bin), platform::current().as_ref()).await
    }

    #[tokio::test]
    async fn login_comes_from_the_exit_code() {
        let options = NEEDED.join(" ");
        let ClaudeStatus::Installed { version, auth, .. } = check(&options, 0).await else {
            panic!("installed");
        };
        assert_eq!(version.as_deref(), Some("0.177.3"));
        assert!(matches!(auth, Auth::LoggedIn { .. }));
        let ClaudeStatus::Installed { auth, .. } = check(&options, 1).await else {
            panic!("installed");
        };
        assert_eq!(auth, Auth::LoggedOut);
    }

    #[tokio::test]
    async fn a_version_without_the_needed_options_is_outdated() {
        assert!(matches!(
            check("--json --sandbox", 0).await,
            ClaudeStatus::Outdated { .. }
        ));
        assert_eq!(
            status(None, platform::current().as_ref()).await,
            ClaudeStatus::NotInstalled
        );
    }
}
