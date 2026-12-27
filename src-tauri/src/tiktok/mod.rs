//! TikTok login (#127): Login Kit for Desktop with PKCE and a loopback redirect.
//!
//! TikTok's token endpoint needs the app's client secret on every call, and that secret must not
//! ship inside an installer. So every user registers their own TikTok developer app and enters its
//! client key and secret; both live in the OS credential store ([`crate::keychain`]), like the
//! tokens. Secrets are wrapped in [`Secret`] and never logged, emitted or written to files.
//!
//! Login: the app listens on `127.0.0.1:<free port>`, opens TikTok's authorize page in the browser
//! with a hex SHA-256 code challenge, and exchanges the code that comes back to
//! `http://127.0.0.1:<port>/callback/` (registered as `http://127.0.0.1:*/callback/`).

mod loopback;
mod stats;
mod upload;

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;

use crate::keychain::{KeyringSlot, Slot};
pub use crate::twitch::Secret;
pub use stats::{VIDEOS_PER_REQUEST, VideoStats};
pub use upload::{DraftStatus, STATUS_INTERVAL, UploadError, chunk_plan};

/// TikTok's authorize page.
pub const AUTH_URL: &str = "https://www.tiktok.com/v2/auth/authorize/";
/// TikTok's API host (OAuth and Content Posting).
pub const API_BASE: &str = "https://open.tiktokapis.com";
/// Profile basics for the account name, and drafts in the user's inbox.
pub const SCOPES: &str = "user.info.basic,video.upload";
/// Also the numbers of the user's posted videos (#325). Only asked for on request: TikTok refuses
/// the whole login when the user's app does not have this scope.
pub const STATS_SCOPE: &str = "video.list";
/// How long the browser login may take.
pub const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
/// Refresh this long before the access token (valid for hours) expires.
const REFRESH_MARGIN_MS: i64 = 5 * 60_000;
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);
const PKCE_CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";

/// The user's own TikTok app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppKeys {
    pub client_key: String,
    pub client_secret: Secret,
}

/// What is kept in the credential store after a login.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    pub access: Secret,
    pub refresh: Secret,
    pub open_id: String,
    /// Access token expiry, UTC milliseconds.
    pub expires_at: i64,
    /// What the user agreed to, comma-separated; empty for logins from before #325.
    #[serde(default)]
    pub scopes: String,
}

/// The logged-in TikTok account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TikTokUser {
    pub open_id: String,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthError {
    #[error("no TikTok app is set up; enter its client key and secret first")]
    NotConfigured,
    #[error("not logged in to TikTok")]
    NotLoggedIn,
    #[error("the TikTok login does not allow this; connect TikTok again in the settings")]
    MissingScope,
    #[error("the TikTok login took too long; start it again")]
    TimedOut,
    #[error("the TikTok login was declined")]
    Denied,
    #[error("TikTok rejected the request: {0}")]
    Rejected(String),
    #[error("could not reach TikTok: {0}")]
    Network(String),
    #[error("{0}")]
    Store(String),
}

/// A started login: open [`PendingLogin::url`] in the browser, then [`TikTokAuth::finish_login`].
pub struct PendingLogin {
    pub url: String,
    listener: TcpListener,
    redirect_uri: String,
    verifier: Secret,
    state: String,
    keys: AppKeys,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: Option<Secret>,
    refresh_token: Option<Secret>,
    open_id: Option<String>,
    expires_in: Option<i64>,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    error: String,
    #[serde(default)]
    error_description: String,
}

#[derive(Deserialize)]
struct UserInfoResponse {
    data: Option<UserInfoData>,
    error: Option<ApiError>,
}

#[derive(Deserialize)]
struct UserInfoData {
    user: UserInfo,
}

#[derive(Deserialize)]
struct UserInfo {
    open_id: String,
    #[serde(default)]
    display_name: String,
}

#[derive(Deserialize)]
struct ApiError {
    code: String,
    #[serde(default)]
    message: String,
}

pub struct TikTokAuth {
    http: reqwest::Client,
    api: String,
    auth_url: String,
    keys: Arc<dyn Slot<AppKeys>>,
    tokens: Arc<dyn Slot<Tokens>>,
    /// Refresh tokens rotate: two refreshes at once would invalidate each other.
    refresh_lock: tokio::sync::Mutex<()>,
}

impl TikTokAuth {
    /// # Panics
    /// If the HTTP client cannot be built (no TLS backend), which is a build error.
    #[must_use]
    pub fn new(
        api: impl Into<String>,
        auth_url: impl Into<String>,
        keys: Arc<dyn Slot<AppKeys>>,
        tokens: Arc<dyn Slot<Tokens>>,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            .user_agent(concat!("VOD2Clips/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("HTTP client");
        Self {
            http,
            api: api.into(),
            auth_url: auth_url.into(),
            keys,
            tokens,
            refresh_lock: tokio::sync::Mutex::new(()),
        }
    }

    /// The real endpoints with app and login in the OS credential store.
    #[must_use]
    pub fn from_keyring() -> Self {
        Self::new(
            API_BASE,
            AUTH_URL,
            Arc::new(KeyringSlot::new("tiktok-app", "TikTok app")),
            Arc::new(KeyringSlot::new("tiktok", "TikTok login")),
        )
    }

    /// The client key of the stored app (not secret), or `None` without one.
    ///
    /// # Errors
    /// Store errors.
    pub fn client_key(&self) -> Result<Option<String>, AuthError> {
        Ok(self.load_keys()?.map(|k| k.client_key))
    }

    /// Store the user's app. A different client key drops the login, which belongs to the old app.
    ///
    /// # Errors
    /// [`AuthError::Rejected`] for an empty key or secret; store errors.
    pub fn set_app(&self, client_key: &str, client_secret: &str) -> Result<(), AuthError> {
        let (client_key, client_secret) = (client_key.trim(), client_secret.trim());
        if client_key.is_empty() || client_secret.is_empty() {
            return Err(AuthError::Rejected(
                "client key and client secret are both needed".to_owned(),
            ));
        }
        // Unreadable stored keys count as another app, so they can always be replaced.
        if self.client_key().ok().flatten().as_deref() != Some(client_key) {
            self.tokens.delete().map_err(AuthError::Store)?;
        }
        self.keys
            .save(&AppKeys {
                client_key: client_key.to_owned(),
                client_secret: Secret::new(client_secret),
            })
            .map_err(AuthError::Store)?;
        tracing::info!("tiktok: app keys saved");
        Ok(())
    }

    /// Log out and forget the app.
    ///
    /// # Errors
    /// Store errors.
    pub async fn remove_app(&self) -> Result<(), AuthError> {
        self.logout().await?;
        self.keys.delete().map_err(AuthError::Store)?;
        tracing::info!("tiktok: app keys removed");
        Ok(())
    }

    /// Listen on a free loopback port and build the authorize URL; `with_stats` also asks for
    /// [`STATS_SCOPE`].
    ///
    /// # Errors
    /// [`AuthError::NotConfigured`] without app keys; [`AuthError::Network`] if no port is free.
    pub async fn start_login(&self, with_stats: bool) -> Result<PendingLogin, AuthError> {
        let keys = self.load_keys()?.ok_or(AuthError::NotConfigured)?;
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|e| AuthError::Network(format!("no local port for the login: {e}")))?;
        let port = listener
            .local_addr()
            .map_err(|e| AuthError::Network(e.to_string()))?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{port}/callback/");
        let verifier = Secret::new(random_string(64));
        let state = random_string(32);
        let scopes = if with_stats {
            format!("{SCOPES},{STATS_SCOPE}")
        } else {
            SCOPES.to_owned()
        };
        let mut url = url::Url::parse(&self.auth_url)
            .map_err(|e| AuthError::Rejected(format!("bad authorize URL: {e}")))?;
        url.query_pairs_mut()
            .append_pair("client_key", &keys.client_key)
            .append_pair("response_type", "code")
            .append_pair("scope", &scopes)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("state", &state)
            .append_pair("code_challenge", &code_challenge(verifier.expose()))
            .append_pair("code_challenge_method", "S256");
        tracing::info!(port, "tiktok: login started");
        Ok(PendingLogin {
            url: url.into(),
            listener,
            redirect_uri,
            verifier,
            state,
            keys,
        })
    }

    /// Wait for the browser to come back, exchange the code and store the tokens.
    ///
    /// # Errors
    /// [`AuthError::TimedOut`], [`AuthError::Denied`], a rejected code, network or store errors.
    pub async fn finish_login(
        &self,
        login: PendingLogin,
        timeout: Duration,
    ) -> Result<TikTokUser, AuthError> {
        let code = tokio::time::timeout(timeout, loopback::wait(&login.listener, &login.state))
            .await
            .map_err(|_| AuthError::TimedOut)??;
        let resp = self
            .http
            .post(format!("{}/v2/oauth/token/", self.api))
            .form(&[
                ("client_key", login.keys.client_key.as_str()),
                ("client_secret", login.keys.client_secret.expose()),
                ("code", code.expose()),
                ("grant_type", "authorization_code"),
                ("redirect_uri", login.redirect_uri.as_str()),
                ("code_verifier", login.verifier.expose()),
            ])
            .send()
            .await
            .map_err(network)?;
        let tokens = self.store_tokens(resp.json().await.map_err(network)?, "")?;
        let user = self
            .user_info(&tokens.access)
            .await?
            .ok_or(AuthError::NotLoggedIn)?;
        tracing::info!("tiktok: logged in");
        Ok(user)
    }

    /// A valid access token, refreshed (and the rotated pair stored) when it is about to expire.
    ///
    /// # Errors
    /// [`AuthError::NotLoggedIn`] without a login or after a refused refresh (the login is then
    /// removed); network errors keep the stored login.
    pub async fn access_token(&self) -> Result<Secret, AuthError> {
        let _guard = self.refresh_lock.lock().await;
        let tokens = self.load_tokens()?.ok_or(AuthError::NotLoggedIn)?;
        if tokens.expires_at - REFRESH_MARGIN_MS > now_ms() {
            return Ok(tokens.access);
        }
        Ok(self.refresh(&tokens).await?.access)
    }

    /// Whether the login may read the numbers of posted videos (#325); `None` without a login.
    ///
    /// # Errors
    /// Store errors.
    pub fn may_read_stats(&self) -> Result<Option<bool>, AuthError> {
        let tokens = self.load_tokens()?;
        Ok(tokens.map(|t| t.scopes.split(',').any(|s| s.trim() == STATS_SCOPE)))
    }

    /// The logged-in account, or `None` without a login. No request is made without a login.
    ///
    /// # Errors
    /// Network or store errors.
    pub async fn user(&self) -> Result<Option<TikTokUser>, AuthError> {
        if self.load_keys()?.is_none() {
            return Ok(None);
        }
        let access = match self.access_token().await {
            Ok(access) => access,
            Err(AuthError::NotLoggedIn) => return Ok(None),
            Err(e) => return Err(e),
        };
        if let Some(user) = self.user_info(&access).await? {
            return Ok(Some(user));
        }
        // Revoked early: one refresh, which drops the login if TikTok refuses it too.
        let fresh = {
            let _guard = self.refresh_lock.lock().await;
            let Some(tokens) = self.load_tokens()? else {
                return Ok(None);
            };
            match self.refresh(&tokens).await {
                Ok(fresh) => fresh,
                Err(AuthError::NotLoggedIn) => return Ok(None),
                Err(e) => return Err(e),
            }
        };
        self.user_info(&fresh.access).await
    }

    /// Revoke the token at TikTok (best effort) and remove the stored login. An unreadable stored
    /// entry is removed without the revoke, so the user is never stuck with it.
    ///
    /// # Errors
    /// If the credential store refuses the removal.
    pub async fn logout(&self) -> Result<(), AuthError> {
        let _guard = self.refresh_lock.lock().await; // a refresh would store the login again
        let keys = self.load_keys().ok().flatten();
        let tokens = self.load_tokens().ok().flatten();
        if let (Some(keys), Some(tokens)) = (keys, tokens) {
            let revoked = self
                .http
                .post(format!("{}/v2/oauth/revoke/", self.api))
                .form(&[
                    ("client_key", keys.client_key.as_str()),
                    ("client_secret", keys.client_secret.expose()),
                    ("token", tokens.access.expose()),
                ])
                .send()
                .await;
            if let Err(e) = revoked {
                tracing::warn!(error = %e.without_url(), "tiktok: revoke failed, removing the login anyway");
            }
        }
        self.tokens.delete().map_err(AuthError::Store)?;
        tracing::info!("tiktok: logged out");
        Ok(())
    }

    async fn refresh(&self, tokens: &Tokens) -> Result<Tokens, AuthError> {
        let keys = self.load_keys()?.ok_or(AuthError::NotConfigured)?;
        let resp = self
            .http
            .post(format!("{}/v2/oauth/token/", self.api))
            .form(&[
                ("client_key", keys.client_key.as_str()),
                ("client_secret", keys.client_secret.expose()),
                ("grant_type", "refresh_token"),
                ("refresh_token", tokens.refresh.expose()),
            ])
            .send()
            .await
            .map_err(network)?;
        if resp.status().is_server_error() {
            return Err(AuthError::Network(format!(
                "token endpoint answered {}",
                resp.status()
            )));
        }
        match self.store_tokens(resp.json().await.map_err(network)?, &tokens.scopes) {
            Ok(fresh) => {
                tracing::debug!("tiktok: token refreshed");
                Ok(fresh)
            }
            Err(AuthError::Rejected(reason)) => {
                tracing::info!(%reason, "tiktok: refresh refused, login required");
                self.tokens.delete().map_err(AuthError::Store)?;
                Err(AuthError::NotLoggedIn)
            }
            Err(e) => Err(e),
        }
    }

    /// Store the tokens of a successful answer; TikTok reports errors in the body. `scopes` stay
    /// when the answer names none.
    fn store_tokens(&self, t: TokenResponse, scopes: &str) -> Result<Tokens, AuthError> {
        let (Some(access), Some(refresh), Some(open_id), Some(expires_in)) =
            (t.access_token, t.refresh_token, t.open_id, t.expires_in)
        else {
            let reason = match (t.error.is_empty(), t.error_description.is_empty()) {
                (true, _) => "no token in the answer".to_owned(),
                (false, true) => t.error,
                (false, false) => format!("{}: {}", t.error, t.error_description),
            };
            return Err(AuthError::Rejected(reason));
        };
        let tokens = Tokens {
            access,
            refresh,
            open_id,
            expires_at: now_ms() + expires_in * 1000,
            scopes: if t.scope.is_empty() {
                scopes.to_owned()
            } else {
                t.scope
            },
        };
        self.tokens.save(&tokens).map_err(AuthError::Store)?;
        Ok(tokens)
    }

    /// `None` if TikTok says the token is not valid.
    async fn user_info(&self, access: &Secret) -> Result<Option<TikTokUser>, AuthError> {
        let resp = self
            .http
            .get(format!("{}/v2/user/info/", self.api))
            .query(&[("fields", "open_id,display_name")])
            .bearer_auth(access.expose())
            .send()
            .await
            .map_err(network)?;
        if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Ok(None);
        }
        let body: UserInfoResponse = resp.json().await.map_err(network)?;
        match (body.data, body.error) {
            (_, Some(e)) if e.code == "access_token_invalid" => Ok(None),
            (_, Some(e)) if e.code != "ok" => Err(AuthError::Rejected(if e.message.is_empty() {
                e.code
            } else {
                e.message
            })),
            (Some(d), _) => Ok(Some(TikTokUser {
                open_id: d.user.open_id,
                display_name: d.user.display_name,
            })),
            (None, _) => Err(AuthError::Rejected("no user in the answer".to_owned())),
        }
    }

    fn load_keys(&self) -> Result<Option<AppKeys>, AuthError> {
        self.keys.load().map_err(AuthError::Store)
    }

    fn load_tokens(&self) -> Result<Option<Tokens>, AuthError> {
        self.tokens.load().map_err(AuthError::Store)
    }
}

/// PKCE challenge as TikTok wants it for desktop apps: hex (not base64url) of SHA-256.
fn code_challenge(verifier: &str) -> String {
    use std::fmt::Write;
    Sha256::digest(verifier.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut hex, b| {
            let _ = write!(hex, "{b:02x}");
            hex
        })
}

/// `len` characters from the PKCE alphabet, from the OS random source without modulo bias.
fn random_string(len: usize) -> String {
    // 198 = 3 * 66: bytes from 198 up would favour the first characters.
    const LIMIT: u8 = 198;
    let mut out = String::with_capacity(len);
    let mut buf = [0u8; 64];
    while out.len() < len {
        getrandom::fill(&mut buf).expect("OS random source");
        for &b in buf.iter().filter(|&&b| b < LIMIT) {
            if out.len() == len {
                break;
            }
            out.push(PKCE_CHARS[usize::from(b) % PKCE_CHARS.len()] as char);
        }
    }
    out
}

/// reqwest errors without the URL; our URLs never carry secrets, but this keeps it that way.
#[allow(clippy::needless_pass_by_value)] // used as `map_err(network)`
fn network(e: reqwest::Error) -> AuthError {
    AuthError::Network(e.without_url().to_string())
}

fn now_ms() -> i64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests;
