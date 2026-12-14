//! Platform secret storage abstraction.
//!
//! Implemented natively by every shell: Keychain (Apple), Android Keystore,
//! DPAPI / Credential Locker (Windows), Secret Service via libsecret/oo7 (Linux).
//! The core never writes secrets (sync key, WebDAV password) to its own database.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::error::Result;

/// Well-known secret names.
pub mod keys {
    /// 32-byte end-to-end sync key derived from the sync passphrase. On Apple platforms the
    /// shell stores it as a *synchronizable* Keychain item so other Apple devices get it
    /// through iCloud Keychain without typing the passphrase again.
    pub const SYNC_KEY: &str = "sync.key";
    pub const WEBDAV_PASSWORD: &str = "sync.webdav.password";
}

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>>;
    fn set(&self, key: &str, value: &[u8]) -> Result<()>;
    fn delete(&self, key: &str) -> Result<()>;
}

/// Process-memory secret store for tests and for platforms that have none (secrets are
/// then lost on restart, which only means re-entering the sync passphrase).
#[derive(Default)]
pub struct MemorySecretStore(Mutex<HashMap<String, Vec<u8>>>);

impl SecretStore for MemorySecretStore {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }
    fn set(&self, key: &str, value: &[u8]) -> Result<()> {
        self.0.lock().unwrap().insert(key.to_owned(), value.to_vec());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<()> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }
}
