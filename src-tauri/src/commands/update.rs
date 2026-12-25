//! App updates (#34): finds the newest published release on GitHub and installs it when the user
//! asks. The updater plugin refuses anything not signed with the maintainer's key.

use std::sync::Arc;

use serde::Deserialize;
use tauri::Url;
use tauri_plugin_updater::{Error, Update, UpdaterExt as _};

use crate::jobs::Jobs;
use crate::queue::QueueState;

const API: &str = "https://api.github.com";
const REPO: &str = "chrisjac3/vod2clips";
/// Written by the release workflow: version, download URL and signature.
const MANIFEST: &str = "latest.json";

/// The version of an available update, or `null`.
#[tauri::command]
pub async fn update_check(app: tauri::AppHandle) -> Result<Option<String>, String> {
    Ok(find(&app).await?.map(|u| u.version))
}

/// Download, verify and install the update, then restart. Refused while a job is running.
#[tauri::command]
pub async fn update_install(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, Arc<Jobs>>,
) -> Result<(), String> {
    ensure_no_job(&jobs.snapshot().state)?;
    let update = find(&app).await?.ok_or("there is no update")?;
    let installer = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|e| e.to_string())?;
    // A job may have started during the download.
    ensure_no_job(&jobs.snapshot().state)?;
    tracing::info!(version = %update.version, "installing the update");
    // On Windows this ends the app; the installer starts the new version.
    update.install(installer).map_err(|e| e.to_string())?;
    app.restart()
}

pub(super) fn ensure_no_job(state: &QueueState) -> Result<(), String> {
    match state {
        QueueState::Idle | QueueState::Paused { .. } => Ok(()),
        QueueState::Running { .. } | QueueState::Stopping { .. } => {
            Err("a job is still running".into())
        }
    }
}

async fn find(app: &tauri::AppHandle) -> Result<Option<Update>, String> {
    let http = reqwest::Client::builder()
        .user_agent(concat!("VOD2Clips/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(crate::tools::CONNECT)
        .read_timeout(crate::tools::STALLED)
        .build()
        .map_err(|e| e.to_string())?;
    let beta = !app.package_info().version.pre.is_empty();
    let Some(manifest) = manifest_url(&http, API, beta).await? else {
        return Ok(None);
    };
    let updater = app
        .updater_builder()
        .endpoints(vec![manifest])
        .and_then(tauri_plugin_updater::UpdaterBuilder::build)
        .map_err(|e| e.to_string())?;
    match updater.check().await {
        // Releases only have a Windows installer so far (#37).
        Err(Error::TargetNotFound(_) | Error::TargetsNotFound(_)) => Ok(None),
        result => result.map_err(|e| e.to_string()),
    }
}

/// The manifest of the newest release. GitHub's "latest" link skips pre-releases, so the list is
/// read instead; only a beta version of the app is offered pre-releases.
async fn manifest_url(
    http: &reqwest::Client,
    api: &str,
    beta: bool,
) -> Result<Option<Url>, String> {
    #[derive(Deserialize)]
    struct Release {
        prerelease: bool,
        assets: Vec<Asset>,
    }
    #[derive(Deserialize)]
    struct Asset {
        name: String,
        browser_download_url: Url,
    }
    let releases: Vec<Release> = http
        .get(format!("{api}/repos/{REPO}/releases"))
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    Ok(releases
        .into_iter()
        .filter(|r| beta || !r.prerelease)
        .flat_map(|r| r.assets)
        .find(|a| a.name == MANIFEST)
        .map(|a| a.browser_download_url))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn only_a_beta_app_is_offered_pre_releases() {
        let asset = |name: &str, tag: &str| serde_json::json!({"name": name, "browser_download_url": format!("https://example.com/{tag}/{name}")});
        let server = MockServer::start().await;
        Mock::given(path(format!("/repos/{REPO}/releases")))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                {"prerelease": true, "assets": [asset("setup.exe", "v3-beta"), asset(MANIFEST, "v3-beta")]},
                {"prerelease": false, "assets": [asset(MANIFEST, "v2")]},
                {"prerelease": true, "assets": [asset("setup.exe", "v1-beta")]},
            ])))
            .mount(&server)
            .await;
        let http = reqwest::Client::new();
        let url = async |beta| {
            manifest_url(&http, &server.uri(), beta)
                .await
                .unwrap()
                .unwrap()
                .to_string()
        };
        assert_eq!(url(true).await, "https://example.com/v3-beta/latest.json");
        assert_eq!(url(false).await, "https://example.com/v2/latest.json");
    }

    #[test]
    fn a_running_job_blocks_the_update() {
        let (vod_id, select_only) = (String::new(), false);
        assert!(ensure_no_job(&QueueState::Idle).is_ok());
        assert!(
            ensure_no_job(&QueueState::Paused {
                reason: String::new()
            })
            .is_ok()
        );
        assert!(
            ensure_no_job(&QueueState::Running {
                vod_id,
                select_only
            })
            .is_err()
        );
    }
}
