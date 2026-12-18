//! The OS credential store: Windows Credential Manager, the macOS Keychain or the Secret Service
//! on Linux, all under the service `VOD2Clips`. Errors carry our own text only, because keyring
//! errors can hold the stored bytes.

use std::sync::Mutex;

use serde::Serialize;
use serde::de::DeserializeOwned;

const SERVICE: &str = "VOD2Clips";

/// One entry of the credential store, opened for `account`.
///
/// # Errors
/// If the OS store is not available.
#[cfg(windows)]
pub fn open_entry(account: &str) -> Result<keyring_core::Entry, String> {
    let store: std::sync::Arc<keyring_core::CredentialStore> =
        windows_native_keyring_store::Store::new()
            .map_err(|_| "Windows Credential Manager is not available".to_owned())?;
    keyring_core::Entry::new_in_store(&store, SERVICE, account)
        .map_err(|_| "could not open the credential store entry".to_owned())
}

/// One entry of the credential store, opened for `account`.
///
/// # Errors
/// If the OS store is not available.
#[cfg(target_os = "macos")]
pub fn open_entry(account: &str) -> Result<keyring_core::Entry, String> {
    let store: std::sync::Arc<keyring_core::CredentialStore> =
        apple_native_keyring_store::keychain::Store::new()
            .map_err(|_| "the macOS Keychain is not available".to_owned())?;
    keyring_core::Entry::new_in_store(&store, SERVICE, account)
        .map_err(|_| "could not open the credential store entry".to_owned())
}

/// One entry of the credential store (GNOME Keyring, `KWallet` or `KeePassXC` through the Secret
/// Service), opened for `account`.
///
/// # Errors
/// If no Secret Service is running.
#[cfg(target_os = "linux")]
pub fn open_entry(account: &str) -> Result<keyring_core::Entry, String> {
    let store: std::sync::Arc<keyring_core::CredentialStore> =
        dbus_secret_service_keyring_store::Store::new()
            .map_err(|_| "no keyring is running (Secret Service)".to_owned())?;
    keyring_core::Entry::new_in_store(&store, SERVICE, account)
        .map_err(|_| "could not open the credential store entry".to_owned())
}

/// No credential store on other systems.
///
/// # Errors
/// Always.
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn open_entry(account: &str) -> Result<keyring_core::Entry, String> {
    let _ = (SERVICE, account);
    Err("a credential store is not implemented on this OS yet".to_owned())
}

/// A value kept as JSON in one place: the OS store in the app, memory in tests.
pub trait Slot<T>: Send + Sync {
    /// # Errors
    /// If the store cannot be read or holds something unreadable.
    fn load(&self) -> Result<Option<T>, String>;
    /// # Errors
    /// If the store refuses the write.
    fn save(&self, value: &T) -> Result<(), String>;
    /// Remove the value; nothing stored is not an error.
    ///
    /// # Errors
    /// If the store refuses.
    fn delete(&self) -> Result<(), String>;
}

/// A [`Slot`] in the OS credential store. `what` names it in error messages ("TikTok login").
pub struct KeyringSlot {
    entry: Result<keyring_core::Entry, String>,
    what: &'static str,
}

impl KeyringSlot {
    #[must_use]
    pub fn new(account: &str, what: &'static str) -> Self {
        Self {
            entry: open_entry(account),
            what,
        }
    }

    fn entry(&self) -> Result<&keyring_core::Entry, String> {
        self.entry.as_ref().map_err(Clone::clone)
    }
}

impl<T: Serialize + DeserializeOwned> Slot<T> for KeyringSlot {
    fn load(&self) -> Result<Option<T>, String> {
        match self.entry()?.get_password() {
            Ok(json) => serde_json::from_str(&json)
                .map(Some)
                .map_err(|_| format!("the stored {} is unreadable", self.what)),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(_) => Err(format!(
                "could not read the {} from the credential store",
                self.what
            )),
        }
    }

    fn save(&self, value: &T) -> Result<(), String> {
        let json = serde_json::to_string(value)
            .map_err(|_| format!("the {} cannot be stored", self.what))?;
        self.entry()?
            .set_password(&json)
            .map_err(|_| format!("could not save the {} in the credential store", self.what))
    }

    fn delete(&self) -> Result<(), String> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(_) => Err(format!(
                "could not remove the {} from the credential store",
                self.what
            )),
        }
    }
}

/// In-memory [`Slot`] for tests and previews.
pub struct MemorySlot<T>(Mutex<Option<T>>);

impl<T> Default for MemorySlot<T> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<T: Clone + Send> Slot<T> for MemorySlot<T> {
    fn load(&self) -> Result<Option<T>, String> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn save(&self, value: &T) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(value.clone());
        Ok(())
    }

    fn delete(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}
