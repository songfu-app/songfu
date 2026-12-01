//! Where the FeedForge access key is kept.
//!
//! The key grants access to an account, so it never goes in config.json, a log or any file of ours. With the
//! `keychain` feature it lives in the system's credential store: macOS Keychain or Windows Credential Manager.
//! `MemoryStore` is for tests and for a session that should forget the key when the app closes.

use std::sync::Mutex;

pub trait KeyStore {
    /// The key, when one is stored.
    fn get(&self) -> Option<String>;
    fn set(&self, key: &str) -> Result<(), String>;
    /// Forget the key (no error when there was none).
    fn clear(&self) -> Result<(), String>;
}

#[derive(Default)]
pub struct MemoryStore(Mutex<Option<String>>);

impl KeyStore for MemoryStore {
    fn get(&self) -> Option<String> {
        self.0.lock().ok()?.clone()
    }
    fn set(&self, key: &str) -> Result<(), String> {
        *self.0.lock().map_err(|e| e.to_string())? = Some(key.trim().to_string());
        Ok(())
    }
    fn clear(&self) -> Result<(), String> {
        *self.0.lock().map_err(|e| e.to_string())? = None;
        Ok(())
    }
}

/// The system's credential store, under one entry of ours.
#[cfg(feature = "keychain")]
pub struct Keychain {
    service: String,
    account: String,
}

#[cfg(feature = "keychain")]
impl Keychain {
    /// The app's entry: service "quickRS FeedForge", account "access key".
    pub fn new() -> Keychain {
        Keychain::named("quickRS FeedForge", "access key")
    }

    pub fn named(service: &str, account: &str) -> Keychain {
        Keychain {
            service: service.to_string(),
            account: account.to_string(),
        }
    }

    fn entry(&self) -> Result<keyring::Entry, String> {
        keyring::Entry::new(&self.service, &self.account).map_err(|e| e.to_string())
    }
}

#[cfg(feature = "keychain")]
impl Default for Keychain {
    fn default() -> Keychain {
        Keychain::new()
    }
}

#[cfg(feature = "keychain")]
impl KeyStore for Keychain {
    fn get(&self) -> Option<String> {
        self.entry().ok()?.get_password().ok().filter(|k| !k.is_empty())
    }
    /// A locked or missing credential store is an error the player sees: the key is never written anywhere else
    /// instead.
    fn set(&self, key: &str) -> Result<(), String> {
        self.entry()?.set_password(key.trim()).map_err(|e| e.to_string())
    }
    fn clear(&self) -> Result<(), String> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_memory_store_keeps_trims_and_forgets() {
        let s = MemoryStore::default();
        assert_eq!(s.get(), None);
        s.set("  ffp_x \n").unwrap();
        assert_eq!(s.get().as_deref(), Some("ffp_x"));
        s.clear().unwrap();
        s.clear().unwrap();
        assert_eq!(s.get(), None);
    }

    /// Touches the real credential store, so it only runs when asked for:
    /// `cargo test -p qrs-feedforge --features keychain -- --ignored`
    #[cfg(feature = "keychain")]
    #[test]
    #[ignore]
    fn the_keychain_keeps_and_forgets_a_key() {
        let s = Keychain::named("quickRS FeedForge test", "delete me");
        s.clear().unwrap();
        assert_eq!(s.get(), None);
        s.set("ffp_keychain_test_value").unwrap();
        assert_eq!(s.get().as_deref(), Some("ffp_keychain_test_value"));
        s.clear().unwrap();
        assert_eq!(s.get(), None);
    }
}
