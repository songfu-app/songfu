//! Where a worker's token is kept: the system's credential store, never a file of ours (as the FeedForge access
//! key is). `MemoryTokens` is for tests.

use std::collections::HashMap;
use std::sync::Mutex;

pub trait TokenStore {
    /// The token for a worker's address, when one is stored.
    fn get(&self, address: &str) -> Option<String>;
    fn set(&self, address: &str, token: &str) -> Result<(), String>;
    /// Forget it (no error when there was none).
    fn clear(&self, address: &str) -> Result<(), String>;
}

#[derive(Default)]
pub struct MemoryTokens(Mutex<HashMap<String, String>>);

impl TokenStore for MemoryTokens {
    fn get(&self, address: &str) -> Option<String> {
        self.0.lock().ok()?.get(address).cloned()
    }
    fn set(&self, address: &str, token: &str) -> Result<(), String> {
        self.0
            .lock()
            .map_err(|e| e.to_string())?
            .insert(address.to_string(), token.to_string());
        Ok(())
    }
    fn clear(&self, address: &str) -> Result<(), String> {
        self.0.lock().map_err(|e| e.to_string())?.remove(address);
        Ok(())
    }
}

/// The system's credential store (macOS Keychain, Windows Credential Manager, the Secret Service on Linux): one
/// entry for each worker, under the service "quickRS song engine".
#[cfg(feature = "keychain")]
#[derive(Default)]
pub struct Keychain;

#[cfg(feature = "keychain")]
impl Keychain {
    fn entry(address: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new("quickRS song engine", address).map_err(|e| e.to_string())
    }
}

#[cfg(feature = "keychain")]
impl TokenStore for Keychain {
    fn get(&self, address: &str) -> Option<String> {
        Keychain::entry(address)
            .ok()?
            .get_password()
            .ok()
            .filter(|t| !t.is_empty())
    }
    fn set(&self, address: &str, token: &str) -> Result<(), String> {
        Keychain::entry(address)?
            .set_password(token)
            .map_err(|e| e.to_string())
    }
    fn clear(&self, address: &str) -> Result<(), String> {
        match Keychain::entry(address)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_kept_for_each_worker_and_forgotten() {
        let s = MemoryTokens::default();
        assert_eq!(s.get("http://spark:47616"), None);
        s.set("http://spark:47616", "abc").unwrap();
        s.set("http://other:47616", "def").unwrap();
        assert_eq!(s.get("http://spark:47616").as_deref(), Some("abc"));
        s.clear("http://spark:47616").unwrap();
        s.clear("http://spark:47616").unwrap();
        assert_eq!(s.get("http://spark:47616"), None);
        assert_eq!(s.get("http://other:47616").as_deref(), Some("def"));
    }
}
