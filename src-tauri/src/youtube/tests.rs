use std::sync::Mutex;

use serde_json::json;
use wiremock::matchers::{body_partial_json, body_string_contains, header, method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::upload::{CHUNK, received_for_test};
use super::*;
use crate::keychain::MemorySlot;
use crate::test_util::logged;

const ID: &str = "test-id.apps.example";
const SECRET: &str = "secret-SSSS9999";
const ACCESS: &str = "ya29.AAAA1111";
const REFRESH: &str = "1//RRRR2222";
const NEW_ACCESS: &str = "ya29.NEW-3333";

struct Fixture {
    auth: Arc<YouTubeAuth>,
    tokens: Arc<MemorySlot<Tokens>>,
}

fn configured(server: &MockServer) -> Fixture {
    let tokens = Arc::new(MemorySlot::default());
    let auth = YouTubeAuth::new(
        Endpoints {
            oauth: server.uri(),
            api: server.uri(),
            ..Endpoints::default()
        },
        Arc::new(MemorySlot::default()),
        tokens.clone(),
    );
    auth.set_app(ID, SECRET).unwrap();
    Fixture {
        auth: Arc::new(auth),
        tokens,
    }
}

fn stored(expires_at: i64) -> Tokens {
    Tokens {
        access: Secret::new(ACCESS),
        refresh: Secret::new(REFRESH),
        expires_at,
        channel: Channel {
            id: "UC1".to_owned(),
            title: "Example".to_owned(),
        },
    }
}

fn logged_in(server: &MockServer) -> Fixture {
    let f = configured(server);
    f.tokens.save(&stored(i64::MAX)).unwrap();
    f
}

async fn mount_token(server: &MockServer, scope: &str) {
    Mock::given(method("POST"))
        .and(path("/token"))
        .and(body_string_contains("grant_type=authorization_code"))
        .and(body_string_contains("code_verifier="))
        .and(body_string_contains("client_secret="))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": ACCESS, "refresh_token": REFRESH, "expires_in": 3599,
            "scope": scope, "token_type": "Bearer"
        })))
        .mount(server)
        .await;
}

async fn mount_channels(server: &MockServer, items: serde_json::Value) {
    Mock::given(method("GET"))
        .and(path("/youtube/v3/channels"))
        .and(header("Authorization", format!("Bearer {ACCESS}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "items": items })))
        .mount(server)
        .await;
}

/// Log in with the browser played by the test; `query` is what Google appends besides `state`.
async fn log_in(f: &Fixture, query: &str) -> Result<Channel, AuthError> {
    let login = f.auth.start_login().await.unwrap();
    let url = url::Url::parse(&login.url).unwrap();
    let get = |key: &str| {
        url.query_pairs()
            .find(|(k, _)| k == key)
            .unwrap()
            .1
            .into_owned()
    };
    assert_eq!(url.host_str(), Some("accounts.google.com"));
    assert_eq!(get("client_id"), ID);
    assert_eq!(get("code_challenge_method"), "S256");
    assert!(!login.url.contains(SECRET));
    let back = format!("{}?{query}&state={}", get("redirect_uri"), get("state"));
    let (result, page) = tokio::join!(f.auth.finish_login(login, Duration::from_secs(5)), async {
        reqwest::get(back).await.unwrap().text().await.unwrap()
    });
    assert!(page.contains("YouTube"));
    result
}

#[test]
fn code_challenge_is_the_example_of_the_rfc() {
    // RFC 7636, appendix B
    assert_eq!(
        code_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
}

#[tokio::test]
async fn a_login_stores_the_channel_and_logs_no_secret() {
    let server = MockServer::start().await;
    mount_token(&server, &format!("{UPLOAD_SCOPE} {READ_SCOPE}")).await;
    mount_channels(
        &server,
        json!([{ "id": "UC1", "snippet": { "title": "Example" } }]),
    )
    .await;
    let f = configured(&server);
    let (channel, log) = logged(log_in(&f, "code=CODE7777")).await;
    assert_eq!(channel.unwrap().title, "Example");
    assert_eq!(f.auth.channel().unwrap().unwrap().id, "UC1");
    assert_eq!(f.auth.access_token().await.unwrap(), Secret::new(ACCESS));
    for secret in [SECRET, ACCESS, REFRESH, "CODE7777"] {
        assert!(!log.contains(secret), "{secret} in the log");
    }
}

#[tokio::test]
async fn a_login_without_every_permission_or_a_channel_is_not_kept() {
    let server = MockServer::start().await;
    mount_token(&server, UPLOAD_SCOPE).await;
    let f = configured(&server);
    assert_eq!(log_in(&f, "code=c").await, Err(AuthError::MissingScope));
    assert_eq!(
        log_in(&f, "error=access_denied").await,
        Err(AuthError::Denied)
    );

    let server = MockServer::start().await;
    mount_token(&server, &format!("{UPLOAD_SCOPE} {READ_SCOPE}")).await;
    mount_channels(&server, json!([])).await;
    let g = configured(&server);
    assert_eq!(log_in(&g, "code=c").await, Err(AuthError::NoChannel));
    assert_eq!(f.auth.channel().unwrap(), None);
    assert_eq!(g.auth.channel().unwrap(), None);
}

#[tokio::test]
async fn a_login_of_another_project_is_not_kept() {
    let server = MockServer::start().await;
    mount_token(&server, &format!("{UPLOAD_SCOPE} {READ_SCOPE}")).await;
    mount_channels(
        &server,
        json!([{ "id": "UC1", "snippet": { "title": "Example" } }]),
    )
    .await;
    let f = configured(&server);
    let login = f.auth.start_login().await.unwrap();
    f.auth.set_app("other", SECRET).unwrap();
    let back = format!("{}?code=c&state={}", login.redirect_uri, login.state);
    let (result, _) = tokio::join!(
        f.auth.finish_login(login, Duration::from_secs(5)),
        reqwest::get(back)
    );
    assert!(matches!(result, Err(AuthError::Rejected(_))));
    assert_eq!(f.auth.channel().unwrap(), None);
}

#[tokio::test]
async fn a_refresh_keeps_the_refresh_token_and_only_a_dead_login_is_dropped() {
    let answer = |status: u16, body: serde_json::Value| {
        Mock::given(method("POST"))
            .and(path("/token"))
            .and(body_string_contains("grant_type=refresh_token"))
            .respond_with(ResponseTemplate::new(status).set_body_json(body))
    };
    let server = MockServer::start().await;
    let f = configured(&server);
    f.tokens.save(&stored(0)).unwrap();

    let wrong_secret = answer(401, json!({ "error": "invalid_client" }));
    let guard = wrong_secret.mount_as_scoped(&server).await;
    assert!(matches!(
        f.auth.access_token().await,
        Err(AuthError::Rejected(_))
    ));
    assert!(f.auth.channel().unwrap().is_some());
    drop(guard);

    let fresh = answer(
        200,
        json!({ "access_token": NEW_ACCESS, "expires_in": 3599 }),
    );
    let guard = fresh.mount_as_scoped(&server).await;
    assert_eq!(
        f.auth.access_token().await.unwrap(),
        Secret::new(NEW_ACCESS)
    );
    let tokens = f.tokens.load().unwrap().unwrap();
    assert!(tokens.refresh == Secret::new(REFRESH) && tokens.expires_at > now_ms());
    drop(guard);

    f.tokens.save(&stored(0)).unwrap();
    answer(400, json!({ "error": "invalid_grant" }))
        .mount(&server)
        .await;
    assert_eq!(f.auth.access_token().await, Err(AuthError::NotLoggedIn));
    assert_eq!(f.auth.channel().unwrap(), None);
}

#[tokio::test]
async fn logout_revokes_and_another_project_drops_the_login() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/revoke"))
        .and(body_string_contains("token=1%2F%2FRRRR2222"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    let f = logged_in(&server);
    f.auth.logout().await.unwrap();
    assert_eq!(f.auth.channel().unwrap(), None);

    f.tokens.save(&stored(i64::MAX)).unwrap();
    f.auth.set_app(ID, "new-secret").unwrap();
    assert!(f.auth.channel().unwrap().is_some());
    f.auth.set_app("other", SECRET).unwrap();
    assert!(f.auth.channel().unwrap().is_none());
    assert!(f.auth.set_app("x", " ").is_err());
}

fn info() -> VideoInfo {
    VideoInfo {
        title: "Title".to_owned(),
        description: "Text #tag".to_owned(),
        privacy: Privacy::Unlisted,
        made_for_kids: false,
    }
}

/// Plays YouTube's upload address: keeps what arrives and answers as `script` says, first entry
/// first, then normally.
struct Session {
    data: Arc<Mutex<Vec<u8>>>,
    script: Mutex<Vec<Step>>,
}

#[derive(Clone, Copy)]
enum Step {
    /// Keep only this many bytes of the chunk, then answer 503.
    Break(usize),
    /// Answer with this status and keep nothing.
    Status(u16),
}

impl Respond for Session {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let range = req.headers["content-range"].to_str().unwrap().to_owned();
        let (part, total) = range
            .strip_prefix("bytes ")
            .unwrap()
            .split_once('/')
            .unwrap();
        let total: usize = total.parse().unwrap();
        let mut data = self.data.lock().unwrap();
        if part != "*" {
            let first: usize = part.split_once('-').unwrap().0.parse().unwrap();
            assert_eq!(first, data.len(), "continues where YouTube is");
            let step = {
                let mut script = self.script.lock().unwrap();
                (!script.is_empty()).then(|| script.remove(0))
            };
            match step {
                Some(Step::Break(n)) => {
                    data.extend_from_slice(&req.body[..n]);
                    return ResponseTemplate::new(503);
                }
                Some(Step::Status(s)) => return ResponseTemplate::new(s),
                None => data.extend_from_slice(&req.body),
            }
        }
        if data.len() == total {
            ResponseTemplate::new(201).set_body_json(json!({ "id": "vid-1_A" }))
        } else if data.is_empty() {
            ResponseTemplate::new(308)
        } else {
            ResponseTemplate::new(308)
                .insert_header("Range", format!("bytes=0-{}", data.len() - 1).as_str())
        }
    }
}

async fn mount_upload(server: &MockServer, script: Vec<Step>) -> Arc<Mutex<Vec<u8>>> {
    Mock::given(method("POST"))
        .and(path("/upload/youtube/v3/videos"))
        .and(body_partial_json(json!({
            "snippet": { "title": "Title", "description": "Text #tag" },
            "status": { "privacyStatus": "unlisted", "selfDeclaredMadeForKids": false }
        })))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Location", format!("{}/session", server.uri()).as_str()),
        )
        .mount(server)
        .await;
    let data = Arc::new(Mutex::new(Vec::new()));
    Mock::given(method("PUT"))
        .and(path("/session"))
        .respond_with(Session {
            data: data.clone(),
            script: Mutex::new(script),
        })
        .mount(server)
        .await;
    data
}

fn clip(dir: &tempfile::TempDir, len: usize) -> (std::path::PathBuf, Vec<u8>) {
    let bytes: Vec<u8> = (0..len).map(|i| u8::try_from(i % 251).unwrap()).collect();
    let file = dir.path().join("clip.mp4");
    std::fs::write(&file, &bytes).unwrap();
    (file, bytes)
}

#[tokio::test]
async fn an_upload_goes_on_where_it_broke_off() {
    let server = MockServer::start().await;
    let data = mount_upload(
        &server,
        vec![Step::Break(1000), Step::Status(500), Step::Break(0)],
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let (file, bytes) = clip(&dir, usize::try_from(CHUNK).unwrap() * 2 + 5);
    let mut steps = Vec::new();
    let id = logged_in(&server)
        .auth
        .upload(&file, &info(), |sent, total| steps.push((sent, total)))
        .await
        .unwrap();
    assert_eq!(id, "vid-1_A");
    assert!(*data.lock().unwrap() == bytes);
    let size = bytes.len() as u64;
    assert!(steps.is_sorted());
    assert_eq!(steps.last(), Some(&(size, size)));
}

#[tokio::test]
async fn a_failed_token_refresh_does_not_end_the_upload() {
    let server = MockServer::start().await;
    let refresh = |answer: ResponseTemplate| {
        Mock::given(method("POST"))
            .and(path("/token"))
            .respond_with(answer)
    };
    let fresh = json!({ "access_token": NEW_ACCESS, "expires_in": 0 }); // refreshed every time
    refresh(ResponseTemplate::new(200).set_body_json(&fresh))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    refresh(ResponseTemplate::new(503))
        .up_to_n_times(2)
        .mount(&server)
        .await;
    refresh(ResponseTemplate::new(200).set_body_json(&fresh))
        .mount(&server)
        .await;
    let data = mount_upload(&server, Vec::new()).await;
    let dir = tempfile::tempdir().unwrap();
    let (file, bytes) = clip(&dir, 10);
    let f = configured(&server);
    f.tokens.save(&stored(0)).unwrap();
    f.auth.upload(&file, &info(), |_, _| {}).await.unwrap();
    assert!(*data.lock().unwrap() == bytes);
}

#[tokio::test]
async fn an_upload_gives_up_after_failures_in_a_row() {
    let server = MockServer::start().await;
    mount_upload(&server, vec![Step::Status(503); 50]).await;
    let dir = tempfile::tempdir().unwrap();
    let (file, _) = clip(&dir, 10);
    let f = logged_in(&server);
    assert!(matches!(
        f.auth.upload(&file, &info(), |_, _| {}).await,
        Err(UploadError::Auth(AuthError::Network(_)))
    ));

    let server = MockServer::start().await;
    mount_upload(&server, vec![Step::Status(404)]).await;
    let f = logged_in(&server);
    assert_eq!(
        f.auth.upload(&file, &info(), |_, _| {}).await,
        Err(UploadError::Expired)
    );
}

#[tokio::test]
async fn what_youtube_does_not_take_is_refused_before_the_upload() {
    let server = MockServer::start().await; // any request would answer 404
    let f = logged_in(&server);
    let dir = tempfile::tempdir().unwrap();
    let (file, _) = clip(&dir, 10);
    let with = |change: fn(&mut VideoInfo)| {
        let mut i = info();
        change(&mut i);
        i
    };
    for (i, expected) in [
        (with(|i| i.title = " ".into()), UploadError::Title),
        (with(|i| i.title = "ä".repeat(101)), UploadError::Title),
        (
            with(|i| i.description = "ä".repeat(2501)),
            UploadError::Description,
        ),
        (with(|i| i.title = "a <3 b".into()), UploadError::Brackets),
    ] {
        assert_eq!(f.auth.upload(&file, &i, |_, _| {}).await, Err(expected));
    }
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn the_clip_only_goes_to_google_and_refusals_are_explained() {
    let dir = tempfile::tempdir().unwrap();
    let (file, _) = clip(&dir, 10);
    for address in [
        "https://example.com/x",
        "https://googleapis.com.example.com/x",
        "http://www.googleapis.com/x",
        "",
    ] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).insert_header("Location", address))
            .mount(&server)
            .await;
        let f = logged_in(&server);
        assert_eq!(
            f.auth.upload(&file, &info(), |_, _| {}).await,
            Err(UploadError::Rejected(
                "unexpected upload address".to_owned()
            ))
        );
    }
    for (status, reason, expected) in [
        (400, "uploadLimitExceeded", UploadError::ChannelLimit),
        (403, "quotaExceeded", AuthError::QuotaExceeded.into()),
        (403, "accessNotConfigured", AuthError::ApiDisabled.into()),
        (401, "youtubeSignupRequired", AuthError::NoChannel.into()),
        (401, "authError", AuthError::NotLoggedIn.into()),
        (400, "other", UploadError::Rejected("why".to_owned())),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(status).set_body_json(json!({
                "error": { "code": status, "message": "why", "errors": [{ "reason": reason }] }
            })))
            .mount(&server)
            .await;
        let f = logged_in(&server);
        assert_eq!(
            f.auth.upload(&file, &info(), |_, _| {}).await,
            Err(expected),
            "{reason}"
        );
    }
}

#[test]
fn received_bytes_come_from_the_range() {
    assert_eq!(received_for_test(Some("bytes=0-999999")), 1_000_000);
    assert_eq!(received_for_test(Some("0-0")), 1);
    assert_eq!(received_for_test(None), 0);
    assert_eq!(received_for_test(Some("nonsense")), 0);
}
