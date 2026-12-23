//! The channel's Twitch clips for the Twitch clips view (#136): listed by the core (yt-dlp, no
//! login needed), kept in the state database with the status of rendering them.

use std::time::Duration;

use serde::Serialize;

use super::{DbState, TwitchState};
use crate::db::{Db, TwitchClip, TwitchClipInfo, TwitchMoment};
use crate::{platform, twitch};

/// How many Twitch clips the list shows.
const LIMIT: usize = 50;
/// How many clips Twitch is asked about at once, its limit per request.
const PLACES: u32 = 100;
const PLACES_TIMEOUT: Duration = Duration::from_secs(20);
const CORE_CLIPS_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Serialize)]
pub struct TwitchClipList {
    pub channel: String,
    /// Most viewed first, as Twitch lists them.
    pub clips: Vec<TwitchClip>,
}

/// Ask Twitch for the channel's clips of the last `days` (1, 7, 30, or more for all time) and save
/// them; the status of clips rendered before is kept.
#[tauri::command]
pub async fn twitch_clips_list(
    app: tauri::AppHandle,
    db: tauri::State<'_, DbState>,
    days: u32,
) -> Result<TwitchClipList, String> {
    let channel = super::vods::channel()?;
    let found = core_clips(&app, &channel, days.max(1)).await?;
    let now = chrono::Utc::now().timestamp_millis();
    let clips = db.with_app(|db| save(db, &channel, &found, now).map_err(|e| e.to_string()))?;
    Ok(TwitchClipList { channel, clips })
}

/// The moments of a VOD the user already made from Twitch clips (#328), for the review. Without a
/// login, or when Twitch does not answer, only those whose place in the VOD is already known.
#[tauri::command]
pub async fn review_twitch_moments(
    db: tauri::State<'_, DbState>,
    login: tauri::State<'_, TwitchState>,
    vod_id: String,
) -> Result<Vec<TwitchMoment>, String> {
    let unplaced = db.with_app(|db| {
        // Own videos and Twitch clips are not in this table
        let Some(vod) = db.vod(&vod_id).map_err(|e| e.to_string())? else {
            return Ok(Vec::new());
        };
        db.unplaced_twitch_clips(&vod.channel, vod.created_at.unwrap_or(0), PLACES)
            .map_err(|e| e.to_string())
    })?;
    if !unplaced.is_empty() {
        match places(&login, &unplaced).await {
            Ok(places) => db.with_app(|db| {
                places
                    .iter()
                    .try_for_each(|p| db.place_twitch_clip(&p.slug, &p.vod_id, p.offset))
                    .map_err(|e| e.to_string())
            })?,
            Err(e) => tracing::warn!("no places for the Twitch clips: {e}"),
        }
    }
    db.with_app(|db| db.twitch_moments(&vod_id).map_err(|e| e.to_string()))
}

async fn places(login: &TwitchState, slugs: &[String]) -> Result<Vec<twitch::ClipPlace>, String> {
    // Not under the timeout below: a refresh that is dropped half way would lose the login
    let token = match login.auth.access_token().await {
        Ok(token) => token,
        Err(twitch::AuthError::NotLoggedIn) => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let helix = twitch::Helix::new(twitch::HELIX_BASE, twitch::client_id());
    tokio::time::timeout(PLACES_TIMEOUT, helix.clip_places(&token, slugs))
        .await
        .map_err(|_| "Twitch took too long".to_owned())?
        .map_err(|e| e.to_string())
}

/// Save what Twitch reported and return those clips in the same order.
fn save(
    db: &Db,
    channel: &str,
    found: &[TwitchClipInfo],
    now: i64,
) -> crate::db::Result<Vec<TwitchClip>> {
    let mut clips = Vec::with_capacity(found.len());
    for info in found {
        db.upsert_twitch_clip(channel, info, now)?;
        clips.extend(db.twitch_clip(&info.slug)?);
    }
    Ok(clips)
}

/// `vod2clips-core clips --channel <channel> --days <days>` in the app's runtime.
async fn core_clips(
    app: &tauri::AppHandle,
    channel: &str,
    days: u32,
) -> Result<Vec<TwitchClipInfo>, String> {
    let platform = platform::current();
    let (layout, _) = super::runtime_paths(app, platform.as_ref())?;
    let exe = layout.core_exe();
    if !exe.is_file() {
        return Err("install the Python environment to list the Twitch clips".into());
    }
    let mut cmd = tokio::process::Command::new(exe);
    cmd.args(["clips", "--channel", channel])
        .args(["--days", &days.to_string(), "--limit", &LIMIT.to_string()])
        .envs(layout.core_env())
        .kill_on_drop(true);
    platform.hide_console(&mut cmd);
    let out = tokio::time::timeout(CORE_CLIPS_TIMEOUT, cmd.output())
        .await
        .map_err(|_| "listing the Twitch clips took too long".to_owned())?
        .map_err(|e| format!("could not start the core: {e}"))?;
    parse_core_clips(out.status.success(), &out.stdout, &out.stderr)
}

fn parse_core_clips(
    success: bool,
    stdout: &[u8],
    stderr: &[u8],
) -> Result<Vec<TwitchClipInfo>, String> {
    if !success {
        let err = String::from_utf8_lossy(stderr);
        let last = err
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("");
        return Err(format!("could not list the Twitch clips: {last}"));
    }
    let clips: Vec<TwitchClipInfo> = serde_json::from_slice(stdout)
        .map_err(|e| format!("unexpected output of the core: {e}"))?;
    // The slug becomes a command-line argument and a folder name: keep only plain slugs.
    Ok(clips.into_iter().filter(|c| valid_slug(&c.slug)).collect())
}

/// A Twitch clip slug: letters, digits, `-` and `_`.
#[must_use]
pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 100
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::VodStatus;

    fn info(slug: &str, views: i64) -> TwitchClipInfo {
        TwitchClipInfo {
            slug: slug.into(),
            title: format!("title {slug}"),
            created_at: Some(1_765_000_000_000),
            duration_s: Some(31.5),
            views,
            thumbnail: None,
        }
    }

    #[test]
    fn core_output_is_parsed_and_odd_slugs_are_dropped() {
        let out = br#"[
            {"slug": "Funny-_Ab1", "title": "\u00c4", "created_at": 1765000000000,
             "duration_s": 31.0, "views": 42, "thumbnail": "https://example.invalid/t.jpg"},
            {"slug": "../evil", "title": "x", "created_at": null, "duration_s": null, "views": 0,
             "thumbnail": null}
        ]"#;
        let clips = parse_core_clips(true, out, b"").unwrap();
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0].slug, "Funny-_Ab1");
        assert_eq!(clips[0].title, "Ä");
        assert_eq!(clips[0].views, 42);

        let err = parse_core_clips(false, b"", b"Traceback\nyt-dlp failed\n").unwrap_err();
        assert_eq!(err, "could not list the Twitch clips: yt-dlp failed");
        assert!(parse_core_clips(true, b"not json", b"").is_err());
    }

    #[test]
    fn saving_keeps_the_order_and_the_status() {
        let db = Db::open_in_memory().unwrap();
        db.upsert_twitch_clip("chan", &info("b", 1), 0).unwrap();
        db.set_twitch_clip_status("b", VodStatus::Done, None, Some("D:/out/b"), 0)
            .unwrap();
        let clips = save(&db, "chan", &[info("a", 9), info("b", 5)], 7).unwrap();
        let slugs: Vec<_> = clips.iter().map(|c| c.slug.as_str()).collect();
        assert_eq!(slugs, ["a", "b"]);
        assert_eq!(clips[1].views, 5, "metadata is updated");
        assert_eq!(clips[1].status, VodStatus::Done, "status is kept");
        assert_eq!(clips[1].out_dir.as_deref(), Some("D:/out/b"));
        assert_eq!(clips[0].status, VodStatus::Open);
    }

    #[test]
    fn slugs_are_checked() {
        assert!(valid_slug("AbC-12_x"));
        assert!(!valid_slug(""));
        assert!(!valid_slug("a b"));
        assert!(!valid_slug("a/b"));
        assert!(!valid_slug("..\\x"));
    }
}
