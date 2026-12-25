use serde_json::json;
use wiremock::matchers::{body_string_contains, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::test_util::logged;

const ACCESS: &str = "access-AAAA1111";
const REFRESH: &str = "refresh-RRRR2222";
const NEW_ACCESS: &str = "access-NEW-3333";
const NEW_REFRESH: &str = "refresh-NEW-4444";
const DEVICE: &str = "device-DDDD5555";

fn auth(server: &MockServer) -> (TwitchAuth, Arc<MemoryStore>) {
    let store = Arc::new(MemoryStore::default());
    let dyn_store: Arc<dyn TokenStore> = store.clone();
    (
        TwitchAuth::new(server.uri(), "test-client", dyn_store),
        store,
    )
}

fn error(message: &str) -> ResponseTemplate {
    ResponseTemplate::new(400).set_body_json(json!({ "status": 400, "message": message }))
}

fn tokens(access: &str, refresh: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "access_token": access, "refresh_token": refresh, "expires_in": 14_400,
        "scope": [], "token_type": "bearer"
    }))
}

async fn mount_device(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/device"))
        .and(body_string_contains("client_id=test-client"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "device_code": DEVICE, "user_code": "ABCD-EFGH", "expires_in": 1800, "interval": 0,
            "verification_uri": "https://www.twitch.tv/activate?public=true&device-code=ABCD-EFGH"
        })))
        .expect(1)
        .mount(server)
        .await;
}

async fn mount_validate(server: &MockServer, access: &str) {
    Mock::given(method("GET"))
        .and(path("/validate"))
        .and(header("Authorization", format!("OAuth {access}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "client_id": "test-client", "login": "examplechannel", "user_id": "42",
            "scopes": [], "expires_in": 14_000
        })))
        .mount(server)
        .await;
}

fn stored(access: &str, refresh: &str, expires_at: i64) -> Tokens {
    Tokens {
        access: Secret(access.into()),
        refresh: Secret(refresh.into()),
        expires_at,
    }
}

fn assert_no_secrets(text: &str) {
    for secret in [ACCESS, REFRESH, NEW_ACCESS, NEW_REFRESH, DEVICE] {
        assert!(!text.contains(secret), "leaked {secret} in: {text}");
    }
}

#[tokio::test]
async fn device_flow_waits_while_pending_then_stores_tokens() {
    let server = MockServer::start().await;
    mount_device(&server).await;
    let device_poll = || {
        Mock::given(method("POST"))
            .and(path("/token"))
            .and(body_string_contains(
                format!("device_code={DEVICE}").as_str(),
            ))
            .and(body_string_contains("grant-type%3Adevice_code"))
    };
    device_poll()
        .respond_with(error("authorization_pending"))
        .up_to_n_times(2)
        .expect(2)
        .mount(&server)
        .await;
    device_poll()
        .respond_with(tokens(ACCESS, REFRESH))
        .expect(1)
        .mount(&server)
        .await;
    mount_validate(&server, ACCESS).await;
    let (auth, store) = auth(&server);

    let (result, log) = logged(async {
        let login = auth.start_login().await.unwrap();
        assert_eq!(login.user_code, "ABCD-EFGH");
        assert!(
            login
                .verification_uri
                .starts_with("https://www.twitch.tv/activate")
        );
        let user = auth.wait_for_login(&login).await;
        (format!("{login:?}"), user)
    })
    .await;
    let (login_debug, user) = result;
    assert_eq!(
        user.unwrap(),
        TwitchUser {
            login: "examplechannel".into(),
            user_id: "42".into()
        }
    );
    let saved = store.load().unwrap().unwrap();
    assert_eq!(
        (saved.access.expose(), saved.refresh.expose()),
        (ACCESS, REFRESH)
    );
    assert!(saved.expires_at > now_ms() + 14_000_000);
    assert!(log.contains("logged in"), "{log}");
    assert_no_secrets(&format!("{log} {login_debug} {saved:?}"));
    // Public client: no secret is ever sent.
    let requests = server.received_requests().await.unwrap();
    assert!(
        requests
            .iter()
            .all(|r| !String::from_utf8_lossy(&r.body).contains("client_secret"))
    );
}

#[tokio::test]
async fn expired_device_code_stops_the_login() {
    let server = MockServer::start().await;
    mount_device(&server).await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(error("invalid device code"))
        .mount(&server)
        .await;
    let (auth, store) = auth(&server);
    let login = auth.start_login().await.unwrap();
    assert_eq!(auth.wait_for_login(&login).await, Err(AuthError::Expired));
    assert_eq!(store.load().unwrap(), None);

    // Locally expired codes are not even sent.
    let old = DeviceLogin {
        expires_at: Instant::now(),
        ..login
    };
    assert_eq!(auth.poll_login(&old).await, Err(AuthError::Expired));
}

#[tokio::test]
async fn poll_reports_slow_down_and_denial() {
    let server = MockServer::start().await;
    mount_device(&server).await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(error("slow_down"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(error("authorization_declined"))
        .mount(&server)
        .await;
    let (auth, _) = auth(&server);
    let login = auth.start_login().await.unwrap();
    assert_eq!(auth.poll_login(&login).await, Ok(Poll::SlowDown));
    assert_eq!(auth.poll_login(&login).await, Err(AuthError::Denied));
}

#[tokio::test]
async fn refresh_rotates_and_stores_the_new_pair() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .and(body_string_contains("grant_type=refresh_token"))
        .and(body_string_contains(
            format!("refresh_token={REFRESH}").as_str(),
        ))
        .respond_with(tokens(NEW_ACCESS, NEW_REFRESH))
        .expect(1)
        .mount(&server)
        .await;
    let (auth, store) = auth(&server);
    store
        .save(&stored(ACCESS, REFRESH, now_ms() + 30_000))
        .unwrap(); // inside the refresh margin

    let (access, log) = logged(auth.access_token()).await;
    assert_eq!(access.unwrap().expose(), NEW_ACCESS);
    let saved = store.load().unwrap().unwrap();
    assert_eq!(
        (saved.access.expose(), saved.refresh.expose()),
        (NEW_ACCESS, NEW_REFRESH)
    );
    // Fresh token: no second refresh (the mock expects exactly one call).
    assert_eq!(auth.access_token().await.unwrap().expose(), NEW_ACCESS);
    assert_no_secrets(&log);
}

/// Twitch takes a refresh token once; the slow answer lets a second request overlap.
async fn mount_single_use_refresh(server: &MockServer) {
    let refresh = || {
        Mock::given(method("POST"))
            .and(path("/token"))
            .and(body_string_contains(
                format!("refresh_token={REFRESH}").as_str(),
            ))
    };
    refresh()
        .respond_with(tokens(NEW_ACCESS, NEW_REFRESH).set_delay(Duration::from_millis(100)))
        .up_to_n_times(1)
        .mount(server)
        .await;
    refresh()
        .respond_with(error("Invalid refresh token"))
        .mount(server)
        .await;
}

#[tokio::test]
async fn two_requests_with_an_expired_token_keep_the_login() {
    let server = MockServer::start().await;
    mount_single_use_refresh(&server).await;
    let (auth, store) = auth(&server);
    store
        .save(&stored(ACCESS, REFRESH, now_ms() - 1000))
        .unwrap();
    let (a, b) = tokio::join!(auth.access_token(), auth.access_token());
    assert_eq!(a.unwrap().expose(), NEW_ACCESS);
    assert_eq!(b.unwrap().expose(), NEW_ACCESS);
    let kept = store.load().unwrap().expect("still logged in");
    assert_eq!(kept.refresh.expose(), NEW_REFRESH);
}

#[tokio::test]
async fn a_token_rejected_twice_at_once_is_refreshed_once() {
    let server = MockServer::start().await;
    mount_single_use_refresh(&server).await;
    mount_validate(&server, NEW_ACCESS).await;
    Mock::given(path("/validate"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    let (auth, store) = auth(&server);
    store
        .save(&stored(ACCESS, REFRESH, now_ms() + 14_000_000))
        .unwrap();
    let (a, b) = tokio::join!(auth.user(), auth.user());
    assert_eq!(a.unwrap().unwrap().login, "examplechannel");
    assert_eq!(b.unwrap().unwrap().login, "examplechannel");
    assert!(store.load().unwrap().is_some());
}

#[tokio::test]
async fn failed_refresh_removes_the_login() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(error("Invalid refresh token"))
        .expect(1)
        .mount(&server)
        .await;
    let (auth, store) = auth(&server);
    store.save(&stored(ACCESS, REFRESH, 0)).unwrap();
    let (result, log) = logged(auth.access_token()).await;
    assert_eq!(result, Err(AuthError::NotLoggedIn));
    assert_eq!(store.load().unwrap(), None);
    assert_no_secrets(&format!("{log} {result:?}"));
}

#[tokio::test]
async fn network_errors_keep_the_login() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    let (auth, store) = auth(&server);
    store.save(&stored(ACCESS, REFRESH, 0)).unwrap();
    assert!(matches!(
        auth.access_token().await,
        Err(AuthError::Network(_))
    ));
    assert!(store.load().unwrap().is_some());
}

#[tokio::test]
async fn without_login_nothing_is_requested() {
    let server = MockServer::start().await;
    let (auth, _) = auth(&server);
    assert_eq!(auth.user().await, Ok(None));
    assert_eq!(auth.access_token().await, Err(AuthError::NotLoggedIn));
    assert!(server.received_requests().await.unwrap().is_empty());
    // The channel name still works on its own: it is a plain setting.
    let mut config = crate::config::Config::default();
    config.pipeline.channel = "examplechannel".into();
    assert_eq!(crate::config::validate(&config), Vec::new());
}

#[tokio::test]
async fn user_refreshes_once_when_twitch_rejects_the_token() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/validate"))
        .and(header("Authorization", format!("OAuth {ACCESS}").as_str()))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    mount_validate(&server, NEW_ACCESS).await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(tokens(NEW_ACCESS, NEW_REFRESH))
        .expect(1)
        .mount(&server)
        .await;
    let (auth, store) = auth(&server);
    store
        .save(&stored(ACCESS, REFRESH, now_ms() + 3_600_000))
        .unwrap();
    assert_eq!(auth.user().await.unwrap().unwrap().login, "examplechannel");
    assert_eq!(store.load().unwrap().unwrap().refresh.expose(), NEW_REFRESH);
}

#[tokio::test]
async fn logout_revokes_and_forgets() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/revoke"))
        .and(body_string_contains(format!("token={ACCESS}").as_str()))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    let (auth, store) = auth(&server);
    store
        .save(&stored(ACCESS, REFRESH, now_ms() + 3_600_000))
        .unwrap();
    let (result, log) = logged(auth.logout()).await;
    result.unwrap();
    assert_eq!(store.load().unwrap(), None);
    assert_no_secrets(&log);
    auth.logout().await.unwrap(); // logging out twice is fine
}

#[test]
fn secrets_never_show_in_debug_output() {
    let t = stored(ACCESS, REFRESH, 1);
    let shown = format!("{t:?} {:?}", Secret(DEVICE.into()));
    assert_no_secrets(&shown);
    assert!(shown.contains("***"));
    // Stored as JSON in the credential store, so it must round-trip.
    let json = serde_json::to_string(&t).unwrap();
    assert_eq!(serde_json::from_str::<Tokens>(&json).unwrap(), t);
}
