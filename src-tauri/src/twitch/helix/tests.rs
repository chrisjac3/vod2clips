use serde_json::json;
use wiremock::matchers::{header, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

const TOKEN: &str = "access-AAAA1111";

fn token() -> Secret {
    Secret(TOKEN.to_owned())
}

fn ok(body: serde_json::Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

fn video(id: &str, stream_id: &str, duration: &str) -> serde_json::Value {
    json!({
        "id": id, "title": format!("Stream {id}"), "created_at": "2026-12-01T18:00:00Z",
        "duration": duration, "stream_id": stream_id, "type": "archive"
    })
}

async fn mount_user(server: &MockServer, live: Option<&str>) {
    Mock::given(method("GET"))
        .and(path("/users"))
        .and(query_param("login", "examplechannel"))
        .and(header("Client-Id", "test-client"))
        .and(header("Authorization", format!("Bearer {TOKEN}").as_str()))
        .respond_with(ok(
            json!({ "data": [{ "id": "42", "login": "examplechannel" }] }),
        ))
        .mount(server)
        .await;
    let streams = live.map_or_else(Vec::new, |id| vec![json!({ "id": id, "type": "live" })]);
    Mock::given(method("GET"))
        .and(path("/streams"))
        .and(query_param("user_id", "42"))
        .respond_with(ok(json!({ "data": streams })))
        .mount(server)
        .await;
}

#[tokio::test]
async fn lists_archives_newest_first_and_marks_the_live_one() {
    let server = MockServer::start().await;
    mount_user(&server, Some("s2")).await;
    Mock::given(method("GET"))
        .and(path("/videos"))
        .and(query_param("user_id", "42"))
        .and(query_param("type", "archive"))
        .and(query_param("first", "10"))
        .respond_with(ok(json!({
            "data": [video("2", "s2", "1h0m5s"), video("1", "s1", "3h2m1s")],
            "pagination": {}
        })))
        .mount(&server)
        .await;

    let helix = Helix::new(server.uri(), "test-client");
    let vods = helix.vods(&token(), "examplechannel", 10).await.unwrap();
    assert_eq!(
        vods,
        [
            VodInfo {
                id: "2".into(),
                title: "Stream 2".into(),
                created_at: Some(1_796_148_000_000),
                duration_s: Some(3605),
                live: true,
            },
            VodInfo {
                id: "1".into(),
                title: "Stream 1".into(),
                created_at: Some(1_796_148_000_000),
                duration_s: Some(10_921),
                live: false,
            },
        ]
    );
}

#[tokio::test]
async fn follows_pages_up_to_the_limit() {
    let server = MockServer::start().await;
    mount_user(&server, None).await;
    let page = |ids: std::ops::Range<u32>| {
        ids.map(|i| video(&i.to_string(), "s", "1m"))
            .collect::<Vec<_>>()
    };
    Mock::given(method("GET"))
        .and(path("/videos"))
        .and(query_param_is_missing("after"))
        .and(query_param("first", "100"))
        .respond_with(ok(
            json!({ "data": page(0..100), "pagination": { "cursor": "c1" } }),
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/videos"))
        .and(query_param("after", "c1"))
        .and(query_param("first", "20"))
        .respond_with(ok(
            json!({ "data": page(100..120), "pagination": { "cursor": "c2" } }),
        ))
        .mount(&server)
        .await;

    let helix = Helix::new(server.uri(), "test-client");
    let vods = helix.vods(&token(), "examplechannel", 120).await.unwrap();
    assert_eq!(vods.len(), 120);
    assert_eq!(vods[119].id, "119");
    assert!(vods.iter().all(|v| !v.live), "no stream is live");
}

#[tokio::test]
async fn unknown_channel_and_rejected_token_are_reported() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/users"))
        .and(query_param("login", "nobody"))
        .respond_with(ok(json!({ "data": [] })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/users"))
        .and(query_param("login", "examplechannel"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    let helix = Helix::new(server.uri(), "test-client");
    assert!(matches!(
        helix.vods(&token(), "nobody", 5).await,
        Err(HelixError::ChannelNotFound(c)) if c == "nobody"
    ));
    let err = helix.vods(&token(), "examplechannel", 5).await.unwrap_err();
    assert!(matches!(err, HelixError::Unauthorized));
    assert!(!format!("{err} {err:?}").contains(TOKEN));
}

#[test]
fn durations_are_parsed() {
    assert_eq!(parse_duration("3h2m1s"), Some(10_921));
    assert_eq!(parse_duration("47m10s"), Some(2830));
    assert_eq!(parse_duration("9s"), Some(9));
    assert_eq!(parse_duration(""), None);
    assert_eq!(parse_duration("12"), None);
    assert_eq!(parse_duration("1d"), None);
}
