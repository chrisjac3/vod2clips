//! Where the Twitch tokens live: Windows Credential Manager or the macOS Keychain (service
//! `VOD2Clips`, account `twitch`), never a file. Errors carry our own text only: keyring errors can hold the stored bytes.

use std::sync::Mutex;

use super::Tokens;

const SERVICE: &str = "VOD2Clips";
const ACCOUNT: &str = "twitch";

pub trait TokenStore: Send + Sync {
    /// # Errors
    /// If the store cannot be read or holds something unreadable.
    fn load(&self) -> Result<Option<Tokens>, String>;
    /// # Errors
    /// If the store refuses the write.
    fn save(&self, tokens: &Tokens) -> Result<(), String>;
    /// Remove the tokens; nothing stored is not an error.
    ///
    /// # Errors
    /// If the store refuses.
    fn delete(&self) -> Result<(), String>;
}

/// The OS credential store.
pub struct KeyringStore {
    entry: Result<keyring_core::Entry, String>,
}

impl KeyringStore {
    #[must_use]
    pub fn new() -> Self {
        Self {
            entry: open_entry(ACCOUNT),
        }
    }

    /// Another account in the same service, so tests never touch the real login.
    #[cfg(test)]
    fn for_account(account: &str) -> Self {
        Self {
            entry: open_entry(account),
        }
    }

    fn entry(&self) -> Result<&keyring_core::Entry, String> {
        self.entry.as_ref().map_err(Clone::clone)
    }
}

impl Default for KeyringStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
fn open_entry(account: &str) -> Result<keyring_core::Entry, String> {
    let store: std::sync::Arc<keyring_core::CredentialStore> =
        windows_native_keyring_store::Store::new()
            .map_err(|_| "Windows Credential Manager is not available".to_owned())?;
    keyring_core::Entry::new_in_store(&store, SERVICE, account)
        .map_err(|_| "could not open the Twitch credential".to_owned())
}

#[cfg(target_os = "macos")]
fn open_entry(account: &str) -> Result<keyring_core::Entry, String> {
    let store: std::sync::Arc<keyring_core::CredentialStore> =
        apple_native_keyring_store::keychain::Store::new()
            .map_err(|_| "the macOS Keychain is not available".to_owned())?;
    keyring_core::Entry::new_in_store(&store, SERVICE, account)
        .map_err(|_| "could not open the Twitch credential".to_owned())
}

/// GNOME Keyring, `KWallet` or `KeePassXC` through the Secret Service.
#[cfg(target_os = "linux")]
fn open_entry(account: &str) -> Result<keyring_core::Entry, String> {
    let store: std::sync::Arc<keyring_core::CredentialStore> =
        dbus_secret_service_keyring_store::Store::new()
            .map_err(|_| "no keyring is running (Secret Service)".to_owned())?;
    keyring_core::Entry::new_in_store(&store, SERVICE, account)
        .map_err(|_| "could not open the Twitch credential".to_owned())
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn open_entry(account: &str) -> Result<keyring_core::Entry, String> {
    let _ = (SERVICE, account);
    Err("a credential store is not implemented on this OS yet".to_owned())
}

impl TokenStore for KeyringStore {
    fn load(&self) -> Result<Option<Tokens>, String> {
        match self.entry()?.get_password() {
            Ok(json) => serde_json::from_str(&json)
                .map(Some)
                .map_err(|_| "the stored Twitch login is unreadable".to_owned()),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(_) => Err("could not read the Twitch login from the credential store".to_owned()),
        }
    }

    fn save(&self, tokens: &Tokens) -> Result<(), String> {
        let json = serde_json::to_string(tokens).expect("tokens serialize");
        self.entry()?
            .set_password(&json)
            .map_err(|_| "could not save the Twitch login in the credential store".to_owned())
    }

    fn delete(&self) -> Result<(), String> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(_) => Err("could not remove the Twitch login from the credential store".to_owned()),
        }
    }
}

/// In-memory store for tests and previews.
#[derive(Default)]
pub struct MemoryStore(Mutex<Option<Tokens>>);

impl TokenStore for MemoryStore {
    fn load(&self) -> Result<Option<Tokens>, String> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn save(&self, tokens: &Tokens) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(tokens.clone());
        Ok(())
    }

    fn delete(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "writes to the real OS credential store"]
    fn tokens_round_trip_through_the_os_store() {
        let store = KeyringStore::for_account("test-round-trip");
        let _ = store.delete();
        assert_eq!(store.load().unwrap(), None);
        let tokens: Tokens = serde_json::from_str(
            r#"{"access":"access-token","refresh":"refresh-token","expires_at":1234}"#,
        )
        .unwrap();
        store.save(&tokens).unwrap();
        assert_eq!(store.load().unwrap(), Some(tokens));
        store.delete().unwrap();
        assert_eq!(store.load().unwrap(), None);
    }
}
