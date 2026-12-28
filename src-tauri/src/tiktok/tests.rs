use serde_json::json;
use wiremock::matchers::{body_string_contains, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::loopback::{Callback, parse};
use super::*;
use crate::keychain::MemorySlot;
use crate::test_util::logged;

const KEY: &str = "test-client-key";
const SECRET: &str = "secret-SSSS9999";
const ACCESS: &str = "act.AAAA1111";
const REFRESH: &str = "rft.RRRR2222";
const NEW_ACCESS: &str = "act.NEW-3333";
const NEW_REFRESH: &str = "rft.NEW-4444";
const CODE: &str = "code*with/odd+chars";

struct Fixture {
    auth: Arc<TikTokAuth>,
    keys: Arc<MemorySlot<AppKeys>>,
    tokens: Arc<MemorySlot<Tokens>>,
}

fn fixture(server: &MockServer) -> Fixture {
    let keys = Arc::new(MemorySlot::default());
    let tokens = Arc::new(MemorySlot::default());
    let dyn_keys: Arc<dyn Slot<AppKeys>> = keys.clone();
    let dyn_tokens: Arc<dyn Slot<Tokens>> = tokens.clone();
    let auth = TikTokAuth::new(
        server.uri(),
        "https://www.tiktok.com/v2/auth/authorize/",
        dyn_keys,
        dyn_tokens,
    );
    Fixture {
        auth: Arc::new(auth),
        keys,
        tokens,
    }
}

fn configured(server: &MockServer) -> Fixture {
    let f = fixture(server);
    f.auth.set_app(KEY, SECRET).unwrap();
    f
}

fn token_answer(access: &str, refresh: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "access_token": access, "refresh_token": refresh, "open_id": "open-1",
        "expires_in": 86_400, "refresh_expires_in": 31_536_000,
        "scope": "user.info.basic,video.upload", "token_type": "Bearer"
    }))
}

async fn mount_user(server: &MockServer, access: &str) {
    Mock::given(method("GET"))
        .and(path("/v2/user/info/"))
        .and(query_param("fields", "open_id,display_name"))
        .and(header("Authorization", format!("Bearer {access}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "user": { "open_id": "open-1", "display_name": "Example" } },
            "error": { "code": "ok", "message": "", "log_id": "x" }
        })))
        .mount(server)
        .await;
}

fn stored(access: &str, refresh: &str, expires_at: i64) -> Tokens {
    Tokens {
        access: Secret::new(access),
        refresh: Secret::new(refresh),
        open_id: "open-1".to_owned(),
        expires_at,
        scopes: SCOPES.to_owned(),
    }
}

/// What the browser does after the user agrees: follow the redirect.
async fn redirect(redirect_uri: &str, query: &str) {
    let url = format!("{redirect_uri}?{query}");
    let _ = reqwest::get(url).await.unwrap().text().await;
}

fn query_of(url: &str) -> std::collections::HashMap<String, String> {
    url::Url::parse(url)
        .unwrap()
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

#[test]
fn code_challenge_is_hex_sha256() {
    assert_eq!(
        code_challenge("abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn random_strings_use_the_pkce_alphabet() {
    let a = random_string(64);
    assert_eq!(a.len(), 64);
    assert!(a.bytes().all(|b| PKCE_CHARS.contains(&b)));
    assert_ne!(a, random_string(64));
}

#[test]
fn only_the_callback_with_our_state_counts() {
    let code = |q: &str| parse(&format!("GET /callback/?{q} HTTP/1.1"), "st8");
    assert_eq!(
        code("code=abc%2Bd&state=st8"),
        Callback::Code(Secret::new("abc+d"))
    );
    assert_eq!(code("code=abc&state=other"), Callback::Ignore);
    assert_eq!(code("code=abc"), Callback::Ignore);
    assert_eq!(
        code("error=access_denied&state=st8"),
        Callback::Error("access_denied".to_owned())
    );
    assert_eq!(parse("GET /favicon.ico HTTP/1.1", "st8"), Callback::Ignore);
    assert_eq!(
        parse("POST /callback/?code=a&state=st8 HTTP/1.1", "st8"),
        Callback::Ignore
    );
    assert_eq!(parse("garbage", "st8"), Callback::Ignore);
}

#[test]
fn app_keys_need_both_values_and_a_new_key_drops_the_login() {
    let server_uri = "http://127.0.0.1:9";
    let keys = Arc::new(MemorySlot::default());
    let tokens = Arc::new(MemorySlot::default());
    let auth = TikTokAuth::new(server_uri, AUTH_URL, keys.clone(), tokens.clone());
    assert!(matches!(
        auth.set_app(" ", SECRET),
        Err(AuthError::Rejected(_))
    ));
    auth.set_app(&format!(" {KEY} "), SECRET).unwrap();
    assert_eq!(auth.client_key().unwrap().as_deref(), Some(KEY));

    tokens.save(&stored(ACCESS, REFRESH, i64::MAX)).unwrap();
    auth.set_app(KEY, "new-secret").unwrap();
    assert!(tokens.load().unwrap().is_some(), "same app keeps the login");
    auth.set_app("other-key", SECRET).unwrap();
    assert!(
        tokens.load().unwrap().is_none(),
        "another app drops the login"
    );
}

#[tokio::test]
async fn login_without_app_keys_is_refused() {
    let server = MockServer::start().await;
    let f = fixture(&server);
    assert!(matches!(
        f.auth.start_login(false).await,
        Err(AuthError::NotConfigured)
    ));
    assert_eq!(f.auth.user().await.unwrap(), None);
}

#[tokio::test]
async fn login_exchanges_the_code_with_pkce_and_stores_the_tokens() {
    let server = MockServer::start().await;
    let f = configured(&server);
    let login = f.auth.start_login(false).await.unwrap();
    let q = query_of(&login.url);
    assert!(login.url.starts_with(AUTH_URL));
    assert_eq!(q["client_key"], KEY);
    assert_eq!(q["scope"], SCOPES);
    assert_eq!(q["response_type"], "code");
    assert_eq!(q["code_challenge_method"], "S256");
    assert_eq!(q["code_challenge"], code_challenge(login.verifier.expose()));
    assert!(!login.url.contains(SECRET));
    let redirect_uri = q["redirect_uri"].clone();
    assert!(redirect_uri.starts_with("http://127.0.0.1:") && redirect_uri.ends_with("/callback/"));

    Mock::given(method("POST"))
        .and(path("/v2/oauth/token/"))
        .and(body_string_contains("grant_type=authorization_code"))
        .and(body_string_contains(format!("client_key={KEY}").as_str()))
        .and(body_string_contains(
            format!("client_secret={SECRET}").as_str(),
        ))
        .and(body_string_contains("code=code*with%2Fodd%2Bchars"))
        .and(body_string_contains(
            format!(
                "code_verifier={}",
                // `~` is form-encoded as `%7E`
                url::form_urlencoded::byte_serialize(login.verifier.expose().as_bytes())
                    .collect::<String>()
            )
            .as_str(),
        ))
        .respond_with(token_answer(ACCESS, REFRESH))
        .expect(1)
        .mount(&server)
        .await;
    mount_user(&server, ACCESS).await;

    let state = q["state"].clone();
    let browser = tokio::spawn(async move {
        // A stray request first: it must not end the login.
        redirect(&redirect_uri, "code=forged&state=wrong").await;
        let code = url::form_urlencoded::byte_serialize(CODE.as_bytes()).collect::<String>();
        redirect(
            &redirect_uri,
            &format!("code={code}&state={state}&scopes=video.upload"),
        )
        .await;
    });
    let (user, log) = logged(f.auth.finish_login(login, Duration::from_secs(10))).await;
    browser.await.unwrap();
    assert_eq!(
        user.unwrap(),
        TikTokUser {
            open_id: "open-1".to_owned(),
            display_name: "Example".to_owned()
        }
    );
    let tokens = f.tokens.load().unwrap().unwrap();
    assert_eq!(tokens.access.expose(), ACCESS);
    assert_eq!(tokens.refresh.expose(), REFRESH);
    for secret in [SECRET, ACCESS, REFRESH, CODE] {
        assert!(!log.contains(secret), "log leaks {secret}: {log}");
    }
}

#[tokio::test]
async fn the_stats_scope_is_only_asked_for_on_request() {
    let server = MockServer::start().await;
    let f = configured(&server);
    let scope = |url: &str| query_of(url)["scope"].clone();
    let login = f.auth.start_login(false).await.unwrap();
    assert_eq!(scope(&login.url), "user.info.basic,video.upload");
    let login = f.auth.start_login(true).await.unwrap();
    assert_eq!(scope(&login.url), "user.info.basic,video.upload,video.list");

    assert_eq!(f.auth.may_read_stats().unwrap(), None);
    let mut tokens = stored(ACCESS, REFRESH, 0);
    f.tokens.save(&tokens).unwrap();
    assert_eq!(f.auth.may_read_stats().unwrap(), Some(false));

    // A refresh that names no scopes keeps the ones the user agreed to
    tokens.scopes = format!("{SCOPES},{STATS_SCOPE}");
    f.tokens.save(&tokens).unwrap();
    Mock::given(method("POST"))
        .and(path("/v2/oauth/token/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": NEW_ACCESS, "refresh_token": NEW_REFRESH, "open_id": "open-1",
            "expires_in": 86_400
        })))
        .mount(&server)
        .await;
    f.auth.access_token().await.unwrap();
    assert_eq!(f.auth.may_read_stats().unwrap(), Some(true));
}

#[test]
fn a_login_from_before_the_stats_can_still_be_read() {
    let old = json!({ "access": ACCESS, "refresh": REFRESH, "open_id": "o", "expires_at": 1 });
    let tokens: Tokens = serde_json::from_value(old).unwrap();
    assert_eq!(tokens.scopes, "");
}

#[tokio::test]
async fn a_declined_login_stores_nothing() {
    let server = MockServer::start().await;
    let f = configured(&server);
    let login = f.auth.start_login(false).await.unwrap();
    let q = query_of(&login.url);
    let (redirect_uri, state) = (q["redirect_uri"].clone(), q["state"].clone());
    let browser = tokio::spawn(async move {
        redirect(&redirect_uri, &format!("error=access_denied&state={state}")).await;
    });
    let result = f.auth.finish_login(login, Duration::from_secs(10)).await;
    browser.await.unwrap();
    assert_eq!(result.unwrap_err(), AuthError::Denied);
    assert!(f.tokens.load().unwrap().is_none());
}

#[tokio::test]
async fn a_login_without_redirect_times_out() {
    let server = MockServer::start().await;
    let f = configured(&server);
    let login = f.auth.start_login(false).await.unwrap();
    let result = f.auth.finish_login(login, Duration::from_millis(50)).await;
    assert_eq!(result.unwrap_err(), AuthError::TimedOut);
}

#[tokio::test]
async fn a_rejected_code_is_reported() {
    let server = MockServer::start().await;
    let f = configured(&server);
    Mock::given(method("POST"))
        .and(path("/v2/oauth/token/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "error": "invalid_grant", "error_description": "Authorization code is expired.",
            "log_id": "x"
        })))
        .mount(&server)
        .await;
    let login = f.auth.start_login(false).await.unwrap();
    let q = query_of(&login.url);
    let (redirect_uri, state) = (q["redirect_uri"].clone(), q["state"].clone());
    let browser = tokio::spawn(async move {
        redirect(&redirect_uri, &format!("code=abc&state={state}")).await;
    });
    let result = f.auth.finish_login(login, Duration::from_secs(10)).await;
    browser.await.unwrap();
    assert_eq!(
        result.unwrap_err(),
        AuthError::Rejected("invalid_grant: Authorization code is expired.".to_owned())
    );
    assert!(f.tokens.load().unwrap().is_none());
}

#[tokio::test]
async fn a_valid_token_is_used_without_a_request() {
    let server = MockServer::start().await;
    let f = configured(&server);
    f.tokens.save(&stored(ACCESS, REFRESH, i64::MAX)).unwrap();
    assert_eq!(f.auth.access_token().await.unwrap().expose(), ACCESS);
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn concurrent_calls_refresh_an_expired_token_once() {
    let server = MockServer::start().await;
    let f = configured(&server);
    f.tokens.save(&stored(ACCESS, REFRESH, 0)).unwrap();
    Mock::given(method("POST"))
        .and(path("/v2/oauth/token/"))
        .and(body_string_contains("grant_type=refresh_token"))
        .and(body_string_contains(
            format!("refresh_token={REFRESH}").as_str(),
        ))
        .and(body_string_contains(
            format!("client_secret={SECRET}").as_str(),
        ))
        .respond_with(token_answer(NEW_ACCESS, NEW_REFRESH))
        .expect(1)
        .mount(&server)
        .await;
    let (a, b) = tokio::join!(f.auth.access_token(), f.auth.access_token());
    assert_eq!(a.unwrap().expose(), NEW_ACCESS);
    assert_eq!(b.unwrap().expose(), NEW_ACCESS);
    assert_eq!(
        f.tokens.load().unwrap().unwrap().refresh.expose(),
        NEW_REFRESH
    );
}

#[tokio::test]
async fn a_refused_refresh_removes_the_login() {
    let server = MockServer::start().await;
    let f = configured(&server);
    f.tokens.save(&stored(ACCESS, REFRESH, 0)).unwrap();
    Mock::given(method("POST"))
        .and(path("/v2/oauth/token/"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": "invalid_grant", "error_description": "Refresh token is invalid.",
            "log_id": "x"
        })))
        .mount(&server)
        .await;
    assert_eq!(
        f.auth.access_token().await.unwrap_err(),
        AuthError::NotLoggedIn
    );
    assert!(f.tokens.load().unwrap().is_none());
    assert!(f.keys.load().unwrap().is_some(), "the app keys stay");
}

#[tokio::test]
async fn a_server_error_during_refresh_keeps_the_login() {
    let server = MockServer::start().await;
    let f = configured(&server);
    f.tokens.save(&stored(ACCESS, REFRESH, 0)).unwrap();
    Mock::given(method("POST"))
        .and(path("/v2/oauth/token/"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    assert!(matches!(
        f.auth.access_token().await,
        Err(AuthError::Network(_))
    ));
    assert!(f.tokens.load().unwrap().is_some());
}

async fn mount_invalid_user(server: &MockServer, access: &str) {
    Mock::given(method("GET"))
        .and(path("/v2/user/info/"))
        .and(header("Authorization", format!("Bearer {access}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "error": { "code": "access_token_invalid", "message": "", "log_id": "x" }
        })))
        .mount(server)
        .await;
}

#[tokio::test]
async fn a_revoked_token_is_refreshed_once() {
    let server = MockServer::start().await;
    let f = configured(&server);
    f.tokens.save(&stored(ACCESS, REFRESH, i64::MAX)).unwrap();
    mount_invalid_user(&server, ACCESS).await;
    mount_user(&server, NEW_ACCESS).await;
    Mock::given(method("POST"))
        .and(path("/v2/oauth/token/"))
        .and(body_string_contains("grant_type=refresh_token"))
        .respond_with(token_answer(NEW_ACCESS, NEW_REFRESH))
        .expect(1)
        .mount(&server)
        .await;
    assert_eq!(
        f.auth.user().await.unwrap().unwrap().display_name,
        "Example"
    );
    assert_eq!(
        f.tokens.load().unwrap().unwrap().access.expose(),
        NEW_ACCESS
    );
}

#[tokio::test]
async fn a_revoked_login_is_removed_when_the_refresh_is_refused() {
    let server = MockServer::start().await;
    let f = configured(&server);
    f.tokens.save(&stored(ACCESS, REFRESH, i64::MAX)).unwrap();
    mount_invalid_user(&server, ACCESS).await;
    Mock::given(method("POST"))
        .and(path("/v2/oauth/token/"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": "invalid_grant", "error_description": "Refresh token is invalid.",
            "log_id": "x"
        })))
        .mount(&server)
        .await;
    assert_eq!(f.auth.user().await.unwrap(), None);
    assert!(f.tokens.load().unwrap().is_none());
}

/// A slot whose stored value cannot be read, as after a format change.
struct Broken;

impl<T> Slot<T> for Broken {
    fn load(&self) -> Result<Option<T>, String> {
        Err("the stored TikTok login is unreadable".to_owned())
    }
    fn save(&self, _: &T) -> Result<(), String> {
        Ok(())
    }
    fn delete(&self) -> Result<(), String> {
        Ok(())
    }
}

#[tokio::test]
async fn unreadable_entries_can_still_be_removed_and_replaced() {
    let keys: Arc<dyn Slot<AppKeys>> = Arc::new(Broken);
    let tokens: Arc<dyn Slot<Tokens>> = Arc::new(Broken);
    let auth = TikTokAuth::new("http://127.0.0.1:9", AUTH_URL, keys, tokens);
    auth.logout().await.unwrap();
    auth.remove_app().await.unwrap();
    auth.set_app(KEY, SECRET).unwrap();
}

#[tokio::test]
async fn a_refresh_under_way_does_not_bring_the_login_back_after_a_logout() {
    let server = MockServer::start().await;
    let f = configured(&server);
    f.tokens.save(&stored(ACCESS, REFRESH, 0)).unwrap();
    Mock::given(method("POST"))
        .and(path("/v2/oauth/token/"))
        .respond_with(token_answer(NEW_ACCESS, NEW_REFRESH).set_delay(Duration::from_millis(200)))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v2/oauth/revoke/"))
        .and(body_string_contains(format!("token={NEW_ACCESS}").as_str()))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    let (refreshed, logged_out) = tokio::join!(f.auth.access_token(), f.auth.logout());
    refreshed.unwrap();
    logged_out.unwrap();
    assert!(f.tokens.load().unwrap().is_none());
}

#[tokio::test]
async fn logout_revokes_and_forgets_the_tokens_but_keeps_the_app() {
    let server = MockServer::start().await;
    let f = configured(&server);
    f.tokens.save(&stored(ACCESS, REFRESH, i64::MAX)).unwrap();
    Mock::given(method("POST"))
        .and(path("/v2/oauth/revoke/"))
        .and(body_string_contains(format!("token={ACCESS}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .expect(1)
        .mount(&server)
        .await;
    let (result, log) = logged(f.auth.logout()).await;
    result.unwrap();
    assert!(f.tokens.load().unwrap().is_none());
    assert!(f.keys.load().unwrap().is_some());
    assert!(!log.contains(ACCESS) && !log.contains(SECRET));
}

#[tokio::test]
async fn removing_the_app_forgets_keys_and_login() {
    let server = MockServer::start().await;
    let f = configured(&server);
    f.tokens.save(&stored(ACCESS, REFRESH, i64::MAX)).unwrap();
    Mock::given(method("POST"))
        .and(path("/v2/oauth/revoke/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&server)
        .await;
    f.auth.remove_app().await.unwrap();
    assert!(f.tokens.load().unwrap().is_none());
    assert!(f.keys.load().unwrap().is_none());
}

#[test]
fn debug_output_hides_the_secret() {
    let keys = AppKeys {
        client_key: KEY.to_owned(),
        client_secret: Secret::new(SECRET),
    };
    assert!(!format!("{keys:?}").contains(SECRET));
}

#[tokio::test]
async fn an_idle_connection_does_not_hold_up_the_redirect() {
    let server = MockServer::start().await;
    let f = configured(&server);
    let login = f.auth.start_login(false).await.unwrap();
    let q = query_of(&login.url);
    let (redirect_uri, state) = (q["redirect_uri"].clone(), q["state"].clone());
    let port = url::Url::parse(&redirect_uri).unwrap().port().unwrap();
    let browser = tokio::spawn(async move {
        // A spare connection that never sends a request, as browsers open ahead of time.
        let _idle = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        redirect(&redirect_uri, &format!("error=access_denied&state={state}")).await;
    });
    // Well below the 5 s read timeout of an idle connection.
    let result = f.auth.finish_login(login, Duration::from_secs(2)).await;
    browser.await.unwrap();
    assert_eq!(result.unwrap_err(), AuthError::Denied);
}

mod upload {
    use wiremock::matchers::body_partial_json;

    use super::*;

    fn logged_in(server: &MockServer) -> Fixture {
        let f = configured(server);
        f.tokens.save(&stored(ACCESS, REFRESH, i64::MAX)).unwrap();
        f
    }

    fn clip(bytes: usize) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), vec![7u8; bytes]).unwrap();
        file
    }

    async fn mount_init(server: &MockServer, size: u64, upload_url: &str) {
        Mock::given(method("POST"))
            .and(path("/v2/post/publish/inbox/video/init/"))
            .and(header("Authorization", format!("Bearer {ACCESS}").as_str()))
            .and(body_partial_json(json!({ "source_info": {
                "source": "FILE_UPLOAD", "video_size": size, "chunk_size": size, "total_chunk_count": 1
            }})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": { "publish_id": "v_inbox_file~v2.1", "upload_url": upload_url },
                "error": { "code": "ok", "message": "", "log_id": "x" }
            })))
            .expect(1)
            .mount(server)
            .await;
    }

    #[test]
    fn chunks_follow_tiktoks_rules() {
        assert_eq!(chunk_plan(1), (1, 1));
        assert_eq!(chunk_plan(64_000_000), (64_000_000, 1));
        let size = 64_000_001;
        let (chunk, count) = chunk_plan(size);
        assert_eq!((chunk, count), (10_000_000, 6));
        let ranges: Vec<_> = (0..count)
            .map(|i| crate::tiktok::upload::chunk_range_for_test(size, chunk, count, i))
            .collect();
        assert_eq!(ranges[0], (0, 9_999_999));
        assert_eq!(ranges[5], (50_000_000, 64_000_000));
        assert!(ranges[5].1 - ranges[5].0 < 128_000_000);
    }

    #[tokio::test]
    async fn a_clip_is_sent_whole_and_returns_the_publish_id() {
        let server = MockServer::start().await;
        let f = logged_in(&server);
        let file = clip(1000);
        mount_init(&server, 1000, &format!("{}/upload/?token=u1", server.uri())).await;
        Mock::given(method("PUT"))
            .and(path("/upload/"))
            .and(query_param("token", "u1"))
            .and(header("Content-Range", "bytes 0-999/1000"))
            .and(header("Content-Type", "video/mp4"))
            .respond_with(ResponseTemplate::new(201))
            .expect(1)
            .mount(&server)
            .await;
        let mut seen = Vec::new();
        let id = f
            .auth
            .upload_draft(file.path(), |sent, total| seen.push((sent, total)))
            .await
            .unwrap();
        assert_eq!(id, "v_inbox_file~v2.1");
        assert_eq!(seen, vec![(1000, 1000)]);
    }

    #[tokio::test]
    async fn an_upload_address_outside_tiktok_is_refused() {
        let server = MockServer::start().await;
        let f = logged_in(&server);
        let file = clip(10);
        mount_init(&server, 10, "https://upload.example.com/x").await;
        let err = f
            .auth
            .upload_draft(file.path(), |_, _| {})
            .await
            .unwrap_err();
        assert!(matches!(err, UploadError::Rejected(_)), "{err:?}");
        let puts = server.received_requests().await.unwrap();
        assert!(puts.iter().all(|r| r.method.as_str() != "PUT"));
    }

    #[tokio::test]
    async fn a_chunk_is_sent_again_after_a_server_error() {
        let server = MockServer::start().await;
        let f = logged_in(&server);
        let file = clip(10);
        mount_init(&server, 10, &format!("{}/upload/", server.uri())).await;
        Mock::given(method("PUT"))
            .respond_with(ResponseTemplate::new(503))
            .up_to_n_times(2)
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .respond_with(ResponseTemplate::new(201))
            .expect(1)
            .mount(&server)
            .await;
        let id = f.auth.upload_draft(file.path(), |_, _| {}).await;
        assert_eq!(id.unwrap(), "v_inbox_file~v2.1");
    }

    #[tokio::test]
    async fn an_expired_upload_address_says_so() {
        let server = MockServer::start().await;
        let f = logged_in(&server);
        let file = clip(10);
        mount_init(&server, 10, &format!("{}/upload/", server.uri())).await;
        Mock::given(method("PUT"))
            .respond_with(ResponseTemplate::new(403))
            .mount(&server)
            .await;
        let err = f
            .auth
            .upload_draft(file.path(), |_, _| {})
            .await
            .unwrap_err();
        assert_eq!(err, UploadError::Expired);
    }

    #[tokio::test]
    async fn too_many_open_drafts_are_explained() {
        let server = MockServer::start().await;
        let f = logged_in(&server);
        let file = clip(10);
        Mock::given(method("POST"))
            .and(path("/v2/post/publish/inbox/video/init/"))
            .respond_with(ResponseTemplate::new(403).set_body_json(json!({
                "data": {},
                "error": { "code": "spam_risk_too_many_pending_share", "message": "", "log_id": "x" }
            })))
            .mount(&server)
            .await;
        let err = f
            .auth
            .upload_draft(file.path(), |_, _| {})
            .await
            .unwrap_err();
        assert_eq!(err, UploadError::TooManyDrafts);
    }

    #[tokio::test]
    async fn an_empty_file_is_not_sent() {
        let server = MockServer::start().await;
        let f = logged_in(&server);
        let file = clip(0);
        let err = f
            .auth
            .upload_draft(file.path(), |_, _| {})
            .await
            .unwrap_err();
        assert!(matches!(err, UploadError::File(_)));
        assert!(server.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn without_login_nothing_is_sent() {
        let server = MockServer::start().await;
        let f = configured(&server);
        let file = clip(10);
        let err = f
            .auth
            .upload_draft(file.path(), |_, _| {})
            .await
            .unwrap_err();
        assert_eq!(err, UploadError::Auth(AuthError::NotLoggedIn));
        assert!(server.received_requests().await.unwrap().is_empty());
    }

    fn status(value: &str, reason: &str) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(json!({
            "data": { "status": value, "fail_reason": reason, "uploaded_bytes": 10 },
            "error": { "code": "ok", "message": "", "log_id": "x" }
        }))
    }

    #[tokio::test]
    async fn waiting_ends_when_the_draft_is_in_the_inbox() {
        let server = MockServer::start().await;
        let f = logged_in(&server);
        Mock::given(method("POST"))
            .and(path("/v2/post/publish/status/fetch/"))
            .and(body_partial_json(json!({ "publish_id": "p1" })))
            .respond_with(status("PROCESSING_UPLOAD", ""))
            .up_to_n_times(2)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v2/post/publish/status/fetch/"))
            .respond_with(status("SEND_TO_USER_INBOX", ""))
            .mount(&server)
            .await;
        let done = f.auth.wait_for_inbox("p1", Duration::from_millis(1)).await;
        assert_eq!(done.unwrap(), DraftStatus::InInbox);
        assert_eq!(server.received_requests().await.unwrap().len(), 3);
    }

    #[tokio::test]
    async fn a_posted_draft_names_its_public_videos() {
        let server = MockServer::start().await;
        let f = logged_in(&server);
        // Bigger than a double can hold exactly; as a number and as a string
        Mock::given(method("POST"))
            .and(path("/v2/post/publish/status/fetch/"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"data": {"status": "PUBLISH_COMPLETE",
                    "publicaly_available_post_id": [7512345678901234567, "7512345678901234568"]},
                    "error": {"code": "ok"}}"#,
            ))
            .mount(&server)
            .await;
        assert_eq!(
            f.auth.draft_posts("p1").await.unwrap(),
            (
                DraftStatus::Posted,
                vec![
                    "7512345678901234567".to_owned(),
                    "7512345678901234568".to_owned()
                ]
            )
        );
    }

    #[tokio::test]
    async fn video_numbers_come_from_the_own_videos() {
        let server = MockServer::start().await;
        let f = logged_in(&server);
        Mock::given(method("POST"))
            .and(path("/v2/video/query/"))
            .and(query_param(
                "fields",
                "id,view_count,like_count,comment_count,share_count,create_time",
            ))
            .and(header("Authorization", format!("Bearer {ACCESS}").as_str()))
            .and(body_partial_json(
                json!({ "filters": { "video_ids": ["1", "2"] } }),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": { "videos": [
                    { "id": "1", "view_count": 1200, "like_count": 30, "comment_count": 4,
                      "create_time": 1_700_000_000 }
                ]},
                "error": { "code": "ok", "message": "", "log_id": "x" }
            })))
            .expect(1)
            .mount(&server)
            .await;
        let found = f.auth.video_stats(&["1".into(), "2".into()]).await.unwrap();
        assert_eq!(
            found,
            [VideoStats {
                video_id: "1".into(),
                views: 1200,
                likes: 30,
                comments: 4,
                shares: 0,
                posted_at: Some(1_700_000_000_000),
            }]
        );
    }

    #[tokio::test]
    async fn null_instead_of_a_list_means_none() {
        let server = MockServer::start().await;
        let f = logged_in(&server);
        for (at, data) in [
            (
                "/v2/post/publish/status/fetch/",
                json!({ "status": "SEND_TO_USER_INBOX", "publicaly_available_post_id": null }),
            ),
            ("/v2/video/query/", json!({ "videos": null })),
        ] {
            Mock::given(method("POST"))
                .and(path(at))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "data": data, "error": { "code": "ok" }
                })))
                .mount(&server)
                .await;
        }
        let (status, posts) = f.auth.draft_posts("p1").await.unwrap();
        assert_eq!((status, posts.len()), (DraftStatus::InInbox, 0));
        assert_eq!(f.auth.video_stats(&["1".into()]).await.unwrap(), []);
    }

    #[tokio::test]
    async fn a_missing_scope_is_not_a_missing_login() {
        let server = MockServer::start().await;
        let f = logged_in(&server);
        Mock::given(method("POST"))
            .and(path("/v2/video/query/"))
            .respond_with(ResponseTemplate::new(401).set_body_json(json!({
                "data": {}, "error": { "code": "scope_not_authorized", "message": "no" }
            })))
            .mount(&server)
            .await;
        let err = f.auth.video_stats(&["1".into()]).await.unwrap_err();
        assert_eq!(err, UploadError::Auth(AuthError::MissingScope));
    }

    #[tokio::test]
    async fn a_failed_draft_reports_tiktoks_reason() {
        let server = MockServer::start().await;
        let f = logged_in(&server);
        Mock::given(method("POST"))
            .and(path("/v2/post/publish/status/fetch/"))
            .respond_with(status("FAILED", "duration_check_failed"))
            .mount(&server)
            .await;
        let err = f.auth.wait_for_inbox("p1", Duration::from_millis(1)).await;
        assert_eq!(
            err.unwrap_err(),
            UploadError::Failed("duration_check_failed".to_owned())
        );
        assert_eq!(
            f.auth.draft_status("p1").await.unwrap(),
            DraftStatus::Failed {
                reason: "duration_check_failed".to_owned()
            }
        );
    }
}
