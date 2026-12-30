//! YouTube login (#561, ADR 0014): Google's OAuth for desktop apps with PKCE and a loopback
//! redirect.
//!
//! Every user creates their own Google Cloud project and enters its desktop client id and secret,
//! as for TikTok (ADR 0011). Both live in the OS credential store ([`crate::keychain`]), like the
//! tokens. Secrets are wrapped in [`Secret`] and never logged, emitted or written to files.

mod upload;

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;

use crate::keychain::{KeyringSlot, Slot};
use crate::loopback::{self, LoginError, random_string};
pub use crate::twitch::Secret;
pub use upload::{Privacy, UploadError, VideoInfo, valid_id};

/// Upload videos.
const UPLOAD_SCOPE: &str = "https://www.googleapis.com/auth/youtube.upload";
/// Read the channel's name; [`UPLOAD_SCOPE`] does not allow that.
const READ_SCOPE: &str = "https://www.googleapis.com/auth/youtube.readonly";
/// How long the browser login may take.
pub const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
/// Refresh this long before the access token (valid for about an hour) expires.
const REFRESH_MARGIN_MS: i64 = 5 * 60_000;
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

/// Google's addresses; tests point them to a local server.
#[derive(Debug, Clone)]
pub struct Endpoints {
    /// The page the browser opens.
    pub authorize: String,
    /// Host of `/token` and `/revoke`.
    pub oauth: String,
    /// Host of the YouTube Data API and its uploads.
    pub api: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            authorize: "https://accounts.google.com/o/oauth2/v2/auth".to_owned(),
            oauth: "https://oauth2.googleapis.com".to_owned(),
            api: "https://www.googleapis.com".to_owned(),
        }
    }
}

/// The desktop client of the user's own Google Cloud project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppKeys {
    pub client_id: String,
    pub client_secret: Secret,
}

/// What is kept in the credential store after a login.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    pub access: Secret,
    pub refresh: Secret,
    /// Access token expiry, UTC milliseconds.
    pub expires_at: i64,
    /// Read once at the login, so that showing it costs no quota.
    pub channel: Channel,
}

/// The YouTube channel videos are uploaded to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthError {
    #[error("no Google project is set up; enter its client ID and secret first")]
    NotConfigured,
    #[error("not logged in to YouTube; connect it again in the settings")]
    NotLoggedIn,
    #[error("both permissions are needed: uploading videos and seeing your channel; log in again")]
    MissingScope,
    #[error("this Google account has no YouTube channel; create one on YouTube first")]
    NoChannel,
    #[error("the YouTube Data API v3 is not turned on in your Google project")]
    ApiDisabled,
    #[error("the upload limit of your Google project is used up for today")]
    QuotaExceeded,
    #[error("the YouTube login took too long; start it again")]
    TimedOut,
    #[error("the YouTube login was declined")]
    Denied,
    #[error("YouTube rejected the request: {0}")]
    Rejected(String),
    #[error("could not reach YouTube: {0}")]
    Network(String),
    #[error("{0}")]
    Store(String),
}

impl From<LoginError> for AuthError {
    fn from(e: LoginError) -> Self {
        match e {
            LoginError::Denied => Self::Denied,
            LoginError::Rejected(reason) => Self::Rejected(reason),
            LoginError::Network(reason) => Self::Network(reason),
        }
    }
}

/// A started login: open [`PendingLogin::url`] in the browser, then [`YouTubeAuth::finish_login`].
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
    /// Only in the answer to a login; a refresh keeps the old one.
    refresh_token: Option<Secret>,
    expires_in: Option<i64>,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    error: String,
    #[serde(default)]
    error_description: String,
}

impl TokenResponse {
    fn rejected(&self) -> AuthError {
        AuthError::Rejected(
            match (self.error.is_empty(), self.error_description.is_empty()) {
                (true, _) => "no token in the answer".to_owned(),
                (false, true) => self.error.clone(),
                (false, false) => format!("{}: {}", self.error, self.error_description),
            },
        )
    }
}

#[derive(Deserialize)]
struct ChannelList {
    #[serde(default)]
    items: Vec<ChannelItem>,
}

#[derive(Deserialize)]
struct ChannelItem {
    id: String,
    snippet: ChannelSnippet,
}

#[derive(Deserialize)]
struct ChannelSnippet {
    #[serde(default)]
    title: String,
}

pub struct YouTubeAuth {
    http: reqwest::Client,
    endpoints: Endpoints,
    keys: Arc<dyn Slot<AppKeys>>,
    tokens: Arc<dyn Slot<Tokens>>,
    /// One refresh at a time, and none while logging out.
    refresh_lock: tokio::sync::Mutex<()>,
}

impl YouTubeAuth {
    /// # Panics
    /// If the HTTP client cannot be built (no TLS backend), which is a build error.
    #[must_use]
    pub fn new(
        endpoints: Endpoints,
        keys: Arc<dyn Slot<AppKeys>>,
        tokens: Arc<dyn Slot<Tokens>>,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            // An upload answers 308 for "go on", which is no redirect; and no token may follow one.
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("VOD2Clips/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("HTTP client");
        Self {
            http,
            endpoints,
            keys,
            tokens,
            refresh_lock: tokio::sync::Mutex::new(()),
        }
    }

    /// The real endpoints with app and login in the OS credential store.
    #[must_use]
    pub fn from_keyring() -> Self {
        Self::new(
            Endpoints::default(),
            Arc::new(KeyringSlot::new("youtube-app", "Google project")),
            Arc::new(KeyringSlot::new("youtube", "YouTube login")),
        )
    }

    /// The client id of the stored project (not secret), or `None` without one.
    ///
    /// # Errors
    /// Store errors.
    pub fn client_id(&self) -> Result<Option<String>, AuthError> {
        Ok(self.load_keys()?.map(|k| k.client_id))
    }

    /// The channel of the stored login, or `None` without one. Makes no request.
    ///
    /// # Errors
    /// Store errors.
    pub fn channel(&self) -> Result<Option<Channel>, AuthError> {
        Ok(self.load_tokens()?.map(|t| t.channel))
    }

    /// Store the user's project. A different client id drops the login, which belongs to the old
    /// one.
    ///
    /// # Errors
    /// [`AuthError::Rejected`] for an empty id or secret; store errors.
    pub fn set_app(&self, client_id: &str, client_secret: &str) -> Result<(), AuthError> {
        let (client_id, client_secret) = (client_id.trim(), client_secret.trim());
        if client_id.is_empty() || client_secret.is_empty() {
            return Err(AuthError::Rejected(
                "client ID and client secret are both needed".to_owned(),
            ));
        }
        // Unreadable stored keys count as another project, so they can always be replaced.
        if self.client_id().ok().flatten().as_deref() != Some(client_id) {
            self.tokens.delete().map_err(AuthError::Store)?;
        }
        self.keys
            .save(&AppKeys {
                client_id: client_id.to_owned(),
                client_secret: Secret::new(client_secret),
            })
            .map_err(AuthError::Store)?;
        tracing::info!("youtube: app keys saved");
        Ok(())
    }

    /// Log out and forget the project.
    ///
    /// # Errors
    /// Store errors.
    pub async fn remove_app(&self) -> Result<(), AuthError> {
        self.logout().await?;
        self.keys.delete().map_err(AuthError::Store)?;
        tracing::info!("youtube: app keys removed");
        Ok(())
    }

    /// Listen on a free loopback port and build the authorize URL.
    ///
    /// # Errors
    /// [`AuthError::NotConfigured`] without a project; [`AuthError::Network`] if no port is free.
    pub async fn start_login(&self) -> Result<PendingLogin, AuthError> {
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
        let mut url = url::Url::parse(&self.endpoints.authorize)
            .map_err(|e| AuthError::Rejected(format!("bad authorize URL: {e}")))?;
        url.query_pairs_mut()
            .append_pair("client_id", &keys.client_id)
            .append_pair("response_type", "code")
            .append_pair("scope", &format!("{UPLOAD_SCOPE} {READ_SCOPE}"))
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("state", &state)
            .append_pair("code_challenge", &code_challenge(verifier.expose()))
            .append_pair("code_challenge_method", "S256")
            // A refresh token also when the user agreed before.
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent");
        tracing::info!(port, "youtube: login started");
        Ok(PendingLogin {
            url: url.into(),
            listener,
            redirect_uri,
            verifier,
            state,
            keys,
        })
    }

    /// Wait for the browser to come back, exchange the code, read the channel and store the login.
    ///
    /// # Errors
    /// [`AuthError::TimedOut`], [`AuthError::Denied`], [`AuthError::MissingScope`] when the user
    /// unticked a permission, [`AuthError::NoChannel`], a rejected code, network or store errors.
    pub async fn finish_login(
        &self,
        login: PendingLogin,
        timeout: Duration,
    ) -> Result<Channel, AuthError> {
        let code = tokio::time::timeout(
            timeout,
            loopback::wait(&login.listener, &login.state, "YouTube"),
        )
        .await
        .map_err(|_| AuthError::TimedOut)??;
        let answer = self
            .token_request(&[
                ("client_id", login.keys.client_id.as_str()),
                ("client_secret", login.keys.client_secret.expose()),
                ("code", code.expose()),
                ("grant_type", "authorization_code"),
                ("redirect_uri", login.redirect_uri.as_str()),
                ("code_verifier", login.verifier.expose()),
            ])
            .await?;
        let (Some(access), Some(refresh), Some(expires_in)) = (
            &answer.access_token,
            &answer.refresh_token,
            answer.expires_in,
        ) else {
            return Err(answer.rejected());
        };
        let granted = |scope| answer.scope.split_whitespace().any(|s| s == scope);
        if !granted(UPLOAD_SCOPE) || !granted(READ_SCOPE) {
            return Err(AuthError::MissingScope);
        }
        let channel = self.fetch_channel(access).await?;
        let _guard = self.refresh_lock.lock().await;
        // The project may have been changed or removed while the browser was open.
        if self.client_id()?.as_deref() != Some(login.keys.client_id.as_str()) {
            return Err(AuthError::Rejected(
                "the Google project was changed during the login; log in again".to_owned(),
            ));
        }
        self.tokens
            .save(&Tokens {
                access: access.clone(),
                refresh: refresh.clone(),
                expires_at: now_ms() + expires_in * 1000,
                channel: channel.clone(),
            })
            .map_err(AuthError::Store)?;
        tracing::info!("youtube: logged in");
        Ok(channel)
    }

    /// A valid access token, refreshed when it is about to expire.
    ///
    /// # Errors
    /// [`AuthError::NotLoggedIn`] without a login or once Google no longer accepts it (the login
    /// is then removed); other errors keep the stored login.
    pub async fn access_token(&self) -> Result<Secret, AuthError> {
        let _guard = self.refresh_lock.lock().await;
        let mut tokens = self.load_tokens()?.ok_or(AuthError::NotLoggedIn)?;
        if tokens.expires_at - REFRESH_MARGIN_MS > now_ms() {
            return Ok(tokens.access);
        }
        let keys = self.load_keys()?.ok_or(AuthError::NotConfigured)?;
        let answer = self
            .token_request(&[
                ("client_id", keys.client_id.as_str()),
                ("client_secret", keys.client_secret.expose()),
                ("grant_type", "refresh_token"),
                ("refresh_token", tokens.refresh.expose()),
            ])
            .await?;
        if answer.error == "invalid_grant" {
            tracing::info!("youtube: refresh refused, login required");
            self.tokens.delete().map_err(AuthError::Store)?;
            return Err(AuthError::NotLoggedIn);
        }
        let (Some(access), Some(expires_in)) = (&answer.access_token, answer.expires_in) else {
            return Err(answer.rejected());
        };
        tokens.access = access.clone();
        tokens.expires_at = now_ms() + expires_in * 1000;
        if let Some(refresh) = answer.refresh_token {
            tokens.refresh = refresh;
        }
        self.tokens.save(&tokens).map_err(AuthError::Store)?;
        tracing::debug!("youtube: token refreshed");
        Ok(tokens.access)
    }

    /// Revoke the login at Google (best effort) and remove it here. An unreadable stored entry is
    /// removed without the revoke, so the user is never stuck with it.
    ///
    /// # Errors
    /// If the credential store refuses the removal.
    pub async fn logout(&self) -> Result<(), AuthError> {
        let _guard = self.refresh_lock.lock().await; // a refresh would store the login again
        if let Some(tokens) = self.load_tokens().ok().flatten() {
            let revoked = self
                .http
                .post(format!("{}/revoke", self.endpoints.oauth))
                .form(&[("token", tokens.refresh.expose())])
                .send()
                .await;
            if let Err(e) = revoked {
                tracing::warn!(error = %e.without_url(), "youtube: revoke failed, removing the login anyway");
            }
        }
        self.tokens.delete().map_err(AuthError::Store)?;
        tracing::info!("youtube: logged out");
        Ok(())
    }

    /// Google reports a refused request in the body, next to a 4xx.
    async fn token_request(&self, form: &[(&str, &str)]) -> Result<TokenResponse, AuthError> {
        let resp = self
            .http
            .post(format!("{}/token", self.endpoints.oauth))
            .form(form)
            .send()
            .await
            .map_err(network)?;
        if resp.status().is_server_error() {
            return Err(AuthError::Network(format!(
                "the login server answered {}",
                resp.status()
            )));
        }
        resp.json().await.map_err(network)
    }

    async fn fetch_channel(&self, access: &Secret) -> Result<Channel, AuthError> {
        let resp = self
            .http
            .get(format!("{}/youtube/v3/channels", self.endpoints.api))
            .query(&[("part", "snippet"), ("mine", "true")])
            .bearer_auth(access.expose())
            .send()
            .await
            .map_err(network)?;
        if !resp.status().is_success() {
            return Err(match upload::api_error(resp).await {
                UploadError::Auth(e) => e,
                e => AuthError::Rejected(e.to_string()),
            });
        }
        let list: ChannelList = resp.json().await.map_err(network)?;
        let item = list.items.into_iter().next().ok_or(AuthError::NoChannel)?;
        Ok(Channel {
            id: item.id,
            title: item.snippet.title,
        })
    }

    fn load_keys(&self) -> Result<Option<AppKeys>, AuthError> {
        self.keys.load().map_err(AuthError::Store)
    }

    fn load_tokens(&self) -> Result<Option<Tokens>, AuthError> {
        self.tokens.load().map_err(AuthError::Store)
    }
}

/// PKCE challenge `S256`: base64url of SHA-256, without padding.
fn code_challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// reqwest errors without the URL: an upload address is as good as a password.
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
