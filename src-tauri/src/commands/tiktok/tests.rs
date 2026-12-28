use std::sync::Arc;

use serde_json::json;
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::keychain::{MemorySlot, Slot};
use crate::tiktok::{AppKeys, SCOPES, STATS_SCOPE, Secret, TikTokAuth, Tokens};

const HOUR: i64 = STATS_MAX_AGE_MS;

fn auth(server: &MockServer, scopes: Option<&str>) -> TikTokAuth {
    let keys: Arc<MemorySlot<AppKeys>> = Arc::default();
    let tokens: Arc<MemorySlot<Tokens>> = Arc::default();
    if let Some(scopes) = scopes {
        let login = Tokens {
            access: Secret::new("a"),
            refresh: Secret::new("r"),
            open_id: "o".into(),
            expires_at: i64::MAX,
            scopes: scopes.into(),
        };
        tokens.save(&login).unwrap();
    }
    TikTokAuth::new(server.uri(), server.uri(), keys, tokens)
}

fn ok(data: &serde_json::Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "data": data, "error": { "code": "ok" } }))
}

async fn mount_draft(server: &MockServer, id: &str, answer: ResponseTemplate, times: u64) {
    Mock::given(method("POST"))
        .and(path("/v2/post/publish/status/fetch/"))
        .and(body_partial_json(json!({ "publish_id": id })))
        .respond_with(answer)
        .expect(times)
        .mount(server)
        .await;
}

#[tokio::test]
async fn posted_clips_get_their_numbers_at_most_once_an_hour() {
    let server = MockServer::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let (state, dir) = (DbState::default(), tmp.path().to_owned());
    let store = Store { db: &state, dir };
    let auth = auth(&server, Some(&format!("{SCOPES},{STATS_SCOPE}")));
    store
        .run(|db| {
            db.tiktok_draft_sent("a.mp4", "posted", 1)?;
            db.tiktok_draft_sent("b.mp4", "waiting", 2)?;
            db.tiktok_draft_sent("c.mp4", "forgotten", 3)
        })
        .unwrap();
    let posted = json!({ "status": "PUBLISH_COMPLETE", "publicaly_available_post_id": [11, 12] });
    mount_draft(&server, "posted", ok(&posted), 1).await; // its videos are known from then on
    let waiting = json!({ "status": "SEND_TO_USER_INBOX" });
    mount_draft(&server, "waiting", ok(&waiting), 2).await;
    let unknown = ResponseTemplate::new(400).set_body_json(json!({
        "data": {}, "error": { "code": "invalid_publish_id", "message": "" }
    }));
    mount_draft(&server, "forgotten", unknown, 2).await;
    Mock::given(method("POST"))
        .and(path("/v2/video/query/"))
        .respond_with(ok(&json!({ "videos": [
            { "id": "11", "view_count": 100, "like_count": 5, "comment_count": 1, "share_count": 0 },
            { "id": "12", "view_count": 20, "like_count": 1, "comment_count": 0, "share_count": 2 },
        ]})))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    // Later the first video is gone
    Mock::given(method("POST"))
        .and(path("/v2/video/query/"))
        .respond_with(ok(&json!({ "videos": [
            { "id": "12", "view_count": 30, "like_count": 1, "comment_count": 0, "share_count": 2 },
        ]})))
        .expect(1)
        .mount(&server)
        .await;

    let now = 10 * HOUR;
    let none = stats(&auth, &store, false, now).await.unwrap();
    assert_eq!(none, TikTokStats::default());
    let numbers = |views, likes, comments, shares| TikTokStats {
        stats: vec![FileStats {
            file: "a.mp4".into(),
            views,
            likes,
            comments,
            shares,
        }],
        reconnect: false,
    };
    let first = stats(&auth, &store, true, now).await.unwrap();
    assert_eq!(first, numbers(120, 6, 1, 2));
    let again = stats(&auth, &store, true, now + HOUR - 1).await.unwrap();
    assert_eq!(again, first); // no request
    let later = stats(&auth, &store, true, now + HOUR).await.unwrap();
    assert_eq!(later, numbers(30, 1, 0, 2));
}

#[tokio::test]
async fn without_the_permission_nothing_is_asked() {
    let server = MockServer::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let (state, dir) = (DbState::default(), tmp.path().to_owned());
    let store = Store { db: &state, dir };
    let old = auth(&server, Some(""));
    // Nothing was sent: no reason to bother the user
    let quiet = stats(&old, &store, true, HOUR).await.unwrap();
    assert_eq!(quiet, TikTokStats::default());
    store
        .run(|db| db.tiktok_draft_sent("a.mp4", "p", 1))
        .unwrap();
    assert!(stats(&old, &store, true, HOUR).await.unwrap().reconnect);
    let logged_out = auth(&server, None);
    let out = stats(&logged_out, &store, true, HOUR).await.unwrap();
    assert_eq!(out, TikTokStats::default());
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn an_unreachable_tiktok_keeps_the_stored_numbers() {
    let server = MockServer::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let (state, dir) = (DbState::default(), tmp.path().to_owned());
    let store = Store { db: &state, dir };
    let auth = auth(&server, Some(STATS_SCOPE));
    store
        .run(|db| {
            db.tiktok_draft_sent("a.mp4", "p", 1)?;
            db.tiktok_draft_posts("p", DraftState::Posted, &["1".into()])?;
            let known = tiktok::VideoStats {
                video_id: "1".into(),
                views: 7,
                likes: 0,
                comments: 0,
                shares: 0,
                posted_at: None,
            };
            db.set_tiktok_stats(&["1".into()], &[known], 0)
        })
        .unwrap();
    let kept = stats(&auth, &store, true, 5 * HOUR).await.unwrap(); // 404 without a body
    assert_eq!(kept.stats[0].views, 7);
}
