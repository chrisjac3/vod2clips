//! The channel's VODs for the VODs view (#25): fetched from Twitch, kept in the state database.

use std::time::Duration;

use serde::Serialize;

use super::{DbState, TwitchState, setup};
use crate::db::{Db, Vod};
use crate::platform;
use crate::twitch::{self, HelixError, VodInfo};

/// How many past broadcasts the list shows (the core's `--all` looks at up to 500).
const LIMIT: usize = 100;
const CORE_LIST_TIMEOUT: Duration = Duration::from_secs(120);

/// The VODs of the configured channel, newest first.
#[derive(Debug, Serialize)]
pub struct VodList {
    pub channel: String,
    pub vods: Vec<Vod>,
    /// VODs of a stream that is still running; they cannot be processed yet.
    pub live: Vec<String>,
    /// Where the list came from: `helix` (logged in) or `core` (channel name only).
    pub source: &'static str,
}

/// The VODs known so far, without asking Twitch.
#[tauri::command]
pub async fn vods_list(db: tauri::State<'_, DbState>) -> Result<VodList, String> {
    let channel = channel()?;
    let vods = db.with_app(|db| db.vods(&channel).map_err(|e| e.to_string()))?;
    Ok(VodList {
        channel,
        vods,
        live: Vec::new(),
        source: "db",
    })
}

/// Ask Twitch for the channel's past broadcasts and save them; status and output stay as they
/// are. Uses Helix when logged in, otherwise the core's `list` (yt-dlp).
#[tauri::command]
pub async fn vods_refresh(app: tauri::AppHandle) -> Result<VodList, String> {
    refresh_vods(&app).await
}

/// What `vods_refresh` does, also for the daily check.
///
/// # Errors
/// No channel set, or neither Twitch nor the core could list the VODs.
pub async fn refresh_vods(app: &tauri::AppHandle) -> Result<VodList, String> {
    use tauri::Manager as _;
    let twitch = app.state::<TwitchState>();
    let db = app.state::<DbState>();
    let channel = channel()?;
    let (found, source) = match twitch.auth.access_token().await {
        Ok(token) => {
            let helix = twitch::Helix::new(twitch::HELIX_BASE, twitch::client_id());
            match helix.vods(&token, &channel, LIMIT).await {
                Ok(vods) => (vods, "helix"),
                // An expired or revoked login should not hide the list.
                Err(HelixError::Unauthorized) => (core_list(app, &channel).await?, "core"),
                Err(e) => return Err(e.to_string()),
            }
        }
        Err(_) => (core_list(app, &channel).await?, "core"),
    };
    let now = chrono::Utc::now().timestamp_millis();
    let vods = db.with_app(|db| save(db, &channel, &found, now).map_err(|e| e.to_string()))?;
    Ok(VodList {
        channel,
        vods,
        live: found.into_iter().filter(|v| v.live).map(|v| v.id).collect(),
        source,
    })
}

pub(super) fn channel() -> Result<String, String> {
    let platform = platform::current();
    let channel = setup::load(&setup::store(platform.as_ref())?)?
        .config
        .pipeline
        .channel;
    if channel.trim().is_empty() {
        return Err("no Twitch channel is set".into());
    }
    Ok(channel)
}

/// Save what Twitch reported and return all VODs of the channel.
fn save(db: &Db, channel: &str, found: &[VodInfo], now: i64) -> crate::db::Result<Vec<Vod>> {
    for v in found {
        db.upsert_vod(&v.id, channel, &v.title, v.created_at, v.duration_s, now)?;
    }
    db.vods(channel)
}

/// `vod2clips-core list --channel <channel>` in the app's runtime.
async fn core_list(app: &tauri::AppHandle, channel: &str) -> Result<Vec<VodInfo>, String> {
    let platform = platform::current();
    let (layout, _) = super::runtime_paths(app, platform.as_ref())?;
    let exe = layout.core_exe();
    if !exe.is_file() {
        return Err("log in to Twitch, or install the Python environment, to list the VODs".into());
    }
    let mut cmd = tokio::process::Command::new(exe);
    cmd.args(["list", "--channel", channel, "--limit", &LIMIT.to_string()])
        .envs(layout.core_env())
        .kill_on_drop(true);
    platform.hide_console(&mut cmd);
    let out = tokio::time::timeout(CORE_LIST_TIMEOUT, cmd.output())
        .await
        .map_err(|_| "listing the VODs took too long".to_owned())?
        .map_err(|e| format!("could not start the core: {e}"))?;
    parse_core_list(out.status.success(), &out.stdout, &out.stderr)
}

fn parse_core_list(success: bool, stdout: &[u8], stderr: &[u8]) -> Result<Vec<VodInfo>, String> {
    if !success {
        let err = String::from_utf8_lossy(stderr);
        let last = err
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("");
        return Err(format!("could not list the VODs: {last}"));
    }
    serde_json::from_slice(stdout).map_err(|e| format!("unexpected output of the core: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::VodStatus;

    #[test]
    fn saving_keeps_status_and_returns_newest_first() {
        let db = Db::open_in_memory().unwrap();
        db.upsert_vod("1", "examplechannel", "old title", Some(1), None, 0)
            .unwrap();
        db.set_vod_status("1", VodStatus::Done, None, Some("D:/out/1"), 0)
            .unwrap();
        let found = [
            VodInfo {
                id: "2".into(),
                title: "new".into(),
                created_at: Some(2),
                duration_s: Some(60),
                live: true,
            },
            VodInfo {
                id: "1".into(),
                title: "renamed".into(),
                created_at: Some(1),
                duration_s: Some(30),
                live: false,
            },
        ];
        let vods = save(&db, "examplechannel", &found, 5).unwrap();
        let ids: Vec<_> = vods.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids, ["2", "1"]);
        assert_eq!(vods[1].title, "renamed");
        assert_eq!(vods[1].status, VodStatus::Done, "status is kept");
        assert_eq!(vods[1].out_dir.as_deref(), Some("D:/out/1"));
        assert_eq!(vods[0].status, VodStatus::Open);
    }

    #[test]
    fn core_list_output_is_parsed() {
        let out = br#"[{"id": "5", "title": "\u00c4", "created_at": 1729103477000, "duration_s": 60, "live": false}]"#;
        let vods = parse_core_list(true, out, b"").unwrap();
        assert_eq!(vods[0].title, "Ä");
        assert_eq!(vods[0].created_at, Some(1_729_103_477_000));

        let err = parse_core_list(
            false,
            b"",
            b"warning\ncould not list the VODs of 'x': gone\n\n",
        )
        .unwrap_err();
        assert_eq!(
            err,
            "could not list the VODs: could not list the VODs of 'x': gone"
        );
        assert!(parse_core_list(true, b"not json", b"").is_err());
    }
}
