//! `SecretStore` backed by the freedesktop Secret Service (GNOME Keyring, KWallet, KeePassXC)
//! through libsecret. Inside Flatpak, libsecret transparently uses the Secret portal.

use std::collections::HashMap;
use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use copiera_api::SecretStore;
use gtk::gio;
use libsecret::{Schema, SchemaAttributeType, SchemaFlags};

const SCHEMA_NAME: &str = "io.github.vovnit.Copiera";

pub struct SecretService {
    /// Used when no Secret Service is running (minimal WMs); secrets then last one session.
    fallback: Mutex<HashMap<String, Vec<u8>>>,
}

impl SecretService {
    pub fn new() -> Self {
        Self { fallback: Mutex::default() }
    }
}

/// libsecret schemas are not `Send`; they are cheap to build, so make one per call.
fn schema() -> Schema {
    Schema::new(SCHEMA_NAME, SchemaFlags::NONE, HashMap::from([("key", SchemaAttributeType::String)]))
}

impl SecretStore for SecretService {
    fn get(&self, key: String) -> Option<Vec<u8>> {
        match libsecret::password_lookup_sync(
            Some(&schema()),
            HashMap::from([("key", key.as_str())]),
            gio::Cancellable::NONE,
        ) {
            Ok(Some(v)) => B64.decode(v.as_str()).ok(),
            Ok(None) => None,
            Err(e) => {
                log::warn!("Secret Service lookup failed: {e}");
                self.fallback.lock().unwrap_or_else(|e| e.into_inner()).get(&key).cloned()
            }
        }
    }

    fn set(&self, key: String, value: Vec<u8>) -> bool {
        let label = format!("Copiera — {key}");
        let attrs = HashMap::from([("key", key.as_str())]);
        match libsecret::password_store_sync(
            Some(&schema()),
            attrs,
            None,
            &label,
            &B64.encode(&value),
            gio::Cancellable::NONE,
        ) {
            Ok(()) => true,
            Err(e) => {
                log::warn!("Secret Service unavailable, keeping secret in memory: {e}");
                self.fallback.lock().unwrap_or_else(|e| e.into_inner()).insert(key, value);
                true
            }
        }
    }

    fn delete(&self, key: String) {
        let _ = libsecret::password_clear_sync(
            Some(&schema()),
            HashMap::from([("key", key.as_str())]),
            gio::Cancellable::NONE,
        );
        self.fallback.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
    }
}
