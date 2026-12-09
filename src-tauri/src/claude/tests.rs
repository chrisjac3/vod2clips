use std::io::Write;
use std::sync::{Arc, Mutex};

use super::*;
use crate::platform;

/// Account details a real `auth status` prints; they must never leave `parse_auth`.
const EMAIL: &str = "streamer@example.com";
const ORG: &str = "Example Org";

/// A fake `claude` in `dir` that answers `--version` and `auth status --json` with `auth_json`
/// and `auth_exit`.
fn fake_claude(dir: &Path, version: &str, auth_json: &str, auth_exit: i32) -> PathBuf {
    std::fs::write(dir.join("auth.json"), auth_json).unwrap();
    #[cfg(windows)]
    let (name, script) = (
        "claude.cmd",
        format!(
            "@echo off\r\nif \"%1\"==\"--version\" (echo {version}& exit /b 0)\r\n\
             if \"%1\"==\"auth\" (type \"%~dp0auth.json\"& exit /b {auth_exit})\r\nexit /b 9\r\n"
        ),
    );
    #[cfg(not(windows))]
    let (name, script) = (
        "claude",
        format!(
            "#!/bin/sh\n[ \"$1\" = --version ] && {{ echo '{version}'; exit 0; }}\n\
             [ \"$1\" = auth ] && {{ cat \"$(dirname \"$0\")/auth.json\"; exit {auth_exit}; }}\nexit 9\n"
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

/// Collects everything logged while `f` runs, at every level.
async fn logged<F: std::future::Future<Output = ClaudeStatus>>(f: F) -> (ClaudeStatus, String) {
    #[derive(Clone, Default)]
    struct Buf(Arc<Mutex<Vec<u8>>>);
    impl Write for Buf {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(data);
            Ok(data.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let buf = Buf::default();
    let writer = buf.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writer.clone())
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    let status = f.await;
    drop(guard);
    let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    (status, text)
}

fn assert_no_account_details(status: &ClaudeStatus, log: &str) {
    let shown = format!("{status:?} {}", serde_json::to_string(status).unwrap());
    for secret in [EMAIL, ORG] {
        assert!(!shown.contains(secret), "status leaks {secret}: {shown}");
        assert!(!log.contains(secret), "log leaks {secret}: {log}");
    }
}

#[test]
fn finds_claude_on_path_then_in_local_bin() {
    let dir = tempfile::tempdir().unwrap();
    let (on_path, home) = (dir.path().join("bin"), dir.path().join("home"));
    let local_bin = home.join(".local").join("bin");
    std::fs::create_dir_all(&on_path).unwrap();
    std::fs::create_dir_all(&local_bin).unwrap();
    let path_var = std::env::join_paths([dir.path().join("missing"), on_path.clone()]).unwrap();

    assert_eq!(find(Some(&path_var), Some(&home)), None);
    let fallback = fake_claude(&local_bin, "1", "{}", 0);
    assert_eq!(find(Some(&path_var), Some(&home)), Some(fallback.clone()));
    let first = fake_claude(&on_path, "1", "{}", 0);
    assert_eq!(find(Some(&path_var), Some(&home)), Some(first));
    assert_eq!(find(None, Some(&home)), Some(fallback));
    assert_eq!(find(None, None), None);
}

#[tokio::test]
async fn not_installed() {
    assert_eq!(
        status(None, platform::current().as_ref()).await,
        ClaudeStatus::NotInstalled
    );
}

#[tokio::test]
async fn logged_in_keeps_only_three_fields() {
    let dir = tempfile::tempdir().unwrap();
    let json = format!(
        r#"{{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","email":"{EMAIL}","orgId":"0000","orgName":"{ORG}","subscriptionType":"max"}}"#
    );
    let bin = fake_claude(dir.path(), "2.1.340 (Claude Code)", &json, 0);
    let (got, log) = logged(status(Some(bin.clone()), platform::current().as_ref())).await;
    assert_eq!(
        got,
        ClaudeStatus::Installed {
            path: bin,
            version: Some("2.1.340".into()),
            auth: Auth::LoggedIn {
                method: "claude.ai".into(),
                subscription: Some("max".into())
            },
        }
    );
    assert!(log.contains("logged in"), "{log}");
    assert_no_account_details(&got, &log);
}

#[tokio::test]
async fn logged_out_even_with_a_failing_exit_code() {
    let dir = tempfile::tempdir().unwrap();
    let bin = fake_claude(
        dir.path(),
        "2.1.340 (Claude Code)",
        r#"{"loggedIn":false,"authMethod":"none"}"#,
        1,
    );
    let got = status(Some(bin), platform::current().as_ref()).await;
    assert!(
        matches!(
            got,
            ClaudeStatus::Installed {
                auth: Auth::LoggedOut,
                ..
            }
        ),
        "{got:?}"
    );
}

#[tokio::test]
async fn malformed_output_is_unknown_without_quoting_it() {
    let dir = tempfile::tempdir().unwrap();
    let garbage = format!("Logged in as {EMAIL} ({ORG})");
    let bin = fake_claude(dir.path(), "weird", &garbage, 0);
    let (got, log) = logged(status(Some(bin), platform::current().as_ref())).await;
    let ClaudeStatus::Installed {
        version,
        auth: Auth::Unknown { reason },
        ..
    } = &got
    else {
        panic!("{got:?}")
    };
    assert_eq!(version, &None);
    assert!(
        reason.starts_with("unexpected auth status output"),
        "{reason}"
    );
    assert_no_account_details(&got, &log);
}

#[tokio::test]
async fn a_missing_binary_is_reported_not_fatal() {
    let dir = tempfile::tempdir().unwrap();
    let got = status(
        Some(dir.path().join(NAMES[0])),
        platform::current().as_ref(),
    )
    .await;
    let ClaudeStatus::Installed {
        version: None,
        auth: Auth::Unknown { reason },
        ..
    } = got
    else {
        panic!("{got:?}")
    };
    assert!(reason.starts_with("could not run claude"), "{reason}");
}

#[test]
fn version_and_auth_parsing() {
    assert_eq!(
        parse_version("2.1.340 (Claude Code)\n").as_deref(),
        Some("2.1.340")
    );
    assert_eq!(parse_version("claude 3.0.1").as_deref(), Some("3.0.1"));
    assert_eq!(parse_version(""), None);
    assert_eq!(
        parse_auth(br#"{"loggedIn":true}"#),
        Auth::LoggedIn {
            method: String::new(),
            subscription: None
        }
    );
    assert!(matches!(parse_auth(b""), Auth::Unknown { .. }));
    assert!(matches!(
        parse_auth(br#"{"loggedIn":"yes"}"#),
        Auth::Unknown { .. }
    ));
}

#[test]
fn status_serializes_for_the_ui() {
    let s = ClaudeStatus::Installed {
        path: "C:/bin/claude.exe".into(),
        version: Some("2.1.340".into()),
        auth: Auth::LoggedIn {
            method: "claude.ai".into(),
            subscription: Some("pro".into()),
        },
    };
    assert_eq!(
        serde_json::to_value(&s).unwrap(),
        serde_json::json!({
            "state": "installed", "path": "C:/bin/claude.exe", "version": "2.1.340",
            "auth": { "state": "logged_in", "method": "claude.ai", "subscription": "pro" }
        })
    );
    assert_eq!(
        serde_json::to_value(ClaudeStatus::NotInstalled).unwrap(),
        serde_json::json!({"state": "not_installed"})
    );
}

/// Against the developer's real installation (read-only: `--version`, `auth status`). Prints only
/// the filtered status. Run with `cargo test real_claude -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "needs a local Claude Code installation"]
async fn real_claude_status() {
    let got = status(find_installed(), platform::current().as_ref()).await;
    println!("{}", serde_json::to_string_pretty(&got).unwrap());
    assert!(
        matches!(
            got,
            ClaudeStatus::Installed {
                version: Some(_),
                ..
            }
        ),
        "{got:?}"
    );
}
