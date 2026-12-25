//! Twitch login with the Device Code Grant Flow as a public client (ADR 0006): no client secret,
//! refresh tokens rotate on every refresh, tokens live only in the OS credential store.
//!
//! Tokens are wrapped in [`Secret`], whose `Debug` prints `***`, and are never logged, emitted as
//! events or written to files. Without a login the app keeps working with a typed channel name.

mod helix;
mod store;

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub use helix::{ClipPlace, HELIX_BASE, Helix, HelixError, ViewerClip, VodInfo};
pub use store::{KeyringStore, MemoryStore, TokenStore};

/// Client ID of the "VOD2Clips Desktop" app (public client; the ID is not secret).
pub const CLIENT_ID: &str = "ena0hle2973yi1bucbbbtbooqdyjw2";
/// Twitch's OAuth endpoints.
pub const ID_BASE: &str = "https://id.twitch.tv/oauth2";
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
/// Refresh this long before the access token expires.
const REFRESH_MARGIN_MS: i64 = 60_000;
const HTTP_TIMEOUT: Duration = Duration::from_secs(20);

/// Client ID, overridable with `VOD2CLIPS_TWITCH_CLIENT_ID` for development.
#[must_use]
pub fn client_id() -> String {
    std::env::var("VOD2CLIPS_TWITCH_CLIENT_ID").unwrap_or_else(|_| CLIENT_ID.to_owned())
}

/// A token or device code. `Debug` never shows it; use [`Secret::expose`] only to send it to Twitch.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

/// What is kept in the credential store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    pub access: Secret,
    pub refresh: Secret,
    /// Access token expiry, UTC milliseconds.
    pub expires_at: i64,
}

/// A started login: show `user_code`, open `verification_uri`, then [`TwitchAuth::wait_for_login`].
#[derive(Debug, Clone)]
pub struct DeviceLogin {
    device_code: Secret,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_at: Instant,
    pub interval: Duration,
}

/// The logged-in Twitch account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TwitchUser {
    pub login: String,
    pub user_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthError {
    #[error("not logged in to Twitch")]
    NotLoggedIn,
    #[error("the Twitch login code expired; start the login again")]
    Expired,
    #[error("the Twitch login was declined")]
    Denied,
    #[error("Twitch rejected the request: {0}")]
    Rejected(String),
    #[error("could not reach Twitch: {0}")]
    Network(String),
    #[error("{0}")]
    Store(String),
}

/// Result of one poll of the token endpoint.
#[derive(Debug, PartialEq, Eq)]
pub enum Poll {
    Pending,
    SlowDown,
    Done(TwitchUser),
}

#[derive(Deserialize)]
struct DeviceResponse {
    device_code: Secret,
    user_code: String,
    verification_uri: String,
    expires_in: u64,
    interval: u64,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: Secret,
    refresh_token: Secret,
    expires_in: i64,
}

/// Twitch's error body, e.g. `{"status":400,"message":"authorization_pending"}`.
#[derive(Deserialize, Default)]
struct ErrorBody {
    #[serde(default)]
    message: String,
}

#[derive(Deserialize)]
struct ValidateResponse {
    login: String,
    user_id: String,
}

pub struct TwitchAuth {
    http: reqwest::Client,
    base: String,
    client_id: String,
    store: Arc<dyn TokenStore>,
    /// Refresh tokens are single-use: of two refreshes at once, the second one is refused, which
    /// would remove the login the first one just renewed.
    refresh_lock: tokio::sync::Mutex<()>,
}

impl TwitchAuth {
    /// # Panics
    /// If the HTTP client cannot be built (no TLS backend), which is a build error.
    #[must_use]
    pub fn new(
        base: impl Into<String>,
        client_id: impl Into<String>,
        store: Arc<dyn TokenStore>,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            .user_agent(concat!("VOD2Clips/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("HTTP client");
        Self {
            http,
            base: base.into(),
            client_id: client_id.into(),
            store,
            refresh_lock: tokio::sync::Mutex::new(()),
        }
    }

    /// Request a device code; the user enters `user_code` at `verification_uri`.
    ///
    /// # Errors
    /// Network errors or a rejected client ID.
    pub async fn start_login(&self) -> Result<DeviceLogin, AuthError> {
        let resp = self
            .http
            .post(format!("{}/device", self.base))
            .form(&[("client_id", self.client_id.as_str()), ("scopes", "")])
            .send()
            .await
            .map_err(network)?;
        if !resp.status().is_success() {
            return Err(AuthError::Rejected(error_message(resp).await));
        }
        let d: DeviceResponse = resp.json().await.map_err(network)?;
        tracing::info!(expires_in = d.expires_in, "twitch: login started");
        Ok(DeviceLogin {
            device_code: d.device_code,
            user_code: d.user_code,
            verification_uri: d.verification_uri,
            expires_at: Instant::now() + Duration::from_secs(d.expires_in),
            interval: Duration::from_secs(d.interval),
        })
    }

    /// Ask once whether the user has authorized the device; on success the tokens are stored.
    ///
    /// # Errors
    /// [`AuthError::Expired`], [`AuthError::Denied`], network or store errors.
    pub async fn poll_login(&self, login: &DeviceLogin) -> Result<Poll, AuthError> {
        if Instant::now() >= login.expires_at {
            return Err(AuthError::Expired);
        }
        let resp = self
            .http
            .post(format!("{}/token", self.base))
            .form(&[
                ("client_id", self.client_id.as_str()),
                ("scopes", ""),
                ("device_code", login.device_code.expose()),
                ("grant_type", DEVICE_GRANT),
            ])
            .send()
            .await
            .map_err(network)?;
        if !resp.status().is_success() {
            let message = error_message(resp).await;
            return match message.as_str() {
                "authorization_pending" => Ok(Poll::Pending),
                "slow_down" => Ok(Poll::SlowDown),
                "invalid device code" | "expired_token" => Err(AuthError::Expired),
                "access_denied" | "authorization_declined" => Err(AuthError::Denied),
                _ => Err(AuthError::Rejected(message)),
            };
        }
        let tokens = self.store_tokens(resp.json().await.map_err(network)?)?;
        let user = self
            .validate(&tokens.access)
            .await?
            .ok_or(AuthError::NotLoggedIn)?;
        tracing::info!(login = %user.login, "twitch: logged in");
        Ok(Poll::Done(user))
    }

    /// Poll at the interval Twitch asked for until the user has authorized or the code expires.
    ///
    /// # Errors
    /// As [`Self::poll_login`].
    pub async fn wait_for_login(&self, login: &DeviceLogin) -> Result<TwitchUser, AuthError> {
        let mut interval = login.interval;
        loop {
            match self.poll_login(login).await? {
                Poll::Done(user) => return Ok(user),
                Poll::SlowDown => interval += Duration::from_secs(5),
                Poll::Pending => {}
            }
            tokio::time::sleep(interval).await;
        }
    }

    /// A valid access token, refreshed (and the rotated pair stored) when it is about to expire.
    ///
    /// # Errors
    /// [`AuthError::NotLoggedIn`] without a login or after a failed refresh (the login is then
    /// removed); network errors keep the stored login.
    pub async fn access_token(&self) -> Result<Secret, AuthError> {
        let _guard = self.refresh_lock.lock().await;
        let tokens = self
            .store
            .load()
            .map_err(AuthError::Store)?
            .ok_or(AuthError::NotLoggedIn)?;
        if tokens.expires_at - REFRESH_MARGIN_MS > now_ms() {
            return Ok(tokens.access);
        }
        Ok(self.refresh(&tokens).await?.access)
    }

    /// The logged-in account, or `None` without a login. No request is made without a login.
    ///
    /// # Errors
    /// Network or store errors.
    pub async fn user(&self) -> Result<Option<TwitchUser>, AuthError> {
        let access = match self.access_token().await {
            Ok(access) => access,
            Err(AuthError::NotLoggedIn) => return Ok(None),
            Err(e) => return Err(e),
        };
        if let Some(user) = self.validate(&access).await? {
            return Ok(Some(user));
        }
        // Revoked or expired early: one refresh, then give up.
        let fresh = {
            let _guard = self.refresh_lock.lock().await;
            let Some(tokens) = self.store.load().map_err(AuthError::Store)? else {
                return Ok(None);
            };
            if tokens.access.expose() == access.expose() {
                match self.refresh(&tokens).await {
                    Ok(fresh) => fresh,
                    Err(AuthError::NotLoggedIn) => return Ok(None),
                    Err(e) => return Err(e),
                }
            } else {
                tokens // refreshed by another request in the meantime
            }
        };
        self.validate(&fresh.access).await
    }

    /// Revoke the access token at Twitch (best effort) and remove the stored login.
    ///
    /// # Errors
    /// If the credential store refuses.
    pub async fn logout(&self) -> Result<(), AuthError> {
        let _guard = self.refresh_lock.lock().await; // a refresh would store the login again
        if let Some(tokens) = self.store.load().map_err(AuthError::Store)? {
            let revoked = self
                .http
                .post(format!("{}/revoke", self.base))
                .form(&[
                    ("client_id", self.client_id.as_str()),
                    ("token", tokens.access.expose()),
                ])
                .send()
                .await;
            if let Err(e) = revoked {
                tracing::warn!(error = %e.without_url(), "twitch: revoke failed, removing the login anyway");
            }
        }
        self.store.delete().map_err(AuthError::Store)?;
        tracing::info!("twitch: logged out");
        Ok(())
    }

    /// The caller holds `refresh_lock`.
    async fn refresh(&self, tokens: &Tokens) -> Result<Tokens, AuthError> {
        let resp = self
            .http
            .post(format!("{}/token", self.base))
            .form(&[
                ("client_id", self.client_id.as_str()),
                ("grant_type", "refresh_token"),
                ("refresh_token", tokens.refresh.expose()),
            ])
            .send()
            .await
            .map_err(network)?;
        if resp.status().is_client_error() {
            // Refresh tokens are single-use and expire after 30 days for public clients.
            tracing::info!(
                status = resp.status().as_u16(),
                "twitch: refresh refused, login required"
            );
            self.store.delete().map_err(AuthError::Store)?;
            return Err(AuthError::NotLoggedIn);
        }
        if !resp.status().is_success() {
            return Err(AuthError::Network(format!(
                "token endpoint answered {}",
                resp.status()
            )));
        }
        let fresh = self.store_tokens(resp.json().await.map_err(network)?)?;
        tracing::debug!("twitch: token refreshed");
        Ok(fresh)
    }

    fn store_tokens(&self, t: TokenResponse) -> Result<Tokens, AuthError> {
        let tokens = Tokens {
            access: t.access_token,
            refresh: t.refresh_token,
            expires_at: now_ms() + t.expires_in * 1000,
        };
        self.store.save(&tokens).map_err(AuthError::Store)?;
        Ok(tokens)
    }

    /// `None` if Twitch says the token is invalid.
    async fn validate(&self, access: &Secret) -> Result<Option<TwitchUser>, AuthError> {
        let resp = self
            .http
            .get(format!("{}/validate", self.base))
            .header("Authorization", format!("OAuth {}", access.expose()))
            .send()
            .await
            .map_err(network)?;
        if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(AuthError::Rejected(error_message(resp).await));
        }
        let v: ValidateResponse = resp.json().await.map_err(network)?;
        Ok(Some(TwitchUser {
            login: v.login,
            user_id: v.user_id,
        }))
    }
}

/// reqwest errors without the URL; our URLs never carry tokens, but this keeps it that way.
#[allow(clippy::needless_pass_by_value)] // used as `map_err(network)`
fn network(e: reqwest::Error) -> AuthError {
    AuthError::Network(e.without_url().to_string())
}

async fn error_message(resp: reqwest::Response) -> String {
    let status = resp.status();
    let body: ErrorBody = resp.json().await.unwrap_or_default();
    if body.message.is_empty() {
        status.to_string()
    } else {
        body.message
    }
}

fn now_ms() -> i64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests;
