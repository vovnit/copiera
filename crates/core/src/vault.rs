//! The vault protects sensitive items with a user passcode.
//!
//! Design (see docs/SECURITY.md):
//! * An X25519 key pair is generated once. The **public** key is stored in clear, so new
//!   sensitive captures are sealed without asking for the passcode.
//! * The **secret** key is wrapped with a key derived from the passcode (Argon2id). The
//!   passcode itself is never stored anywhere.
//! * Optionally the secret key is also wrapped with a random *device key* that the platform
//!   keeps in its hardware-backed keystore behind biometrics (Touch ID / Face ID /
//!   BiometricPrompt / Windows Hello). That wrapped copy is device-local and never synced.
//! * Failed attempts trigger an exponential back-off persisted in the database.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::clock::{Millis, SECOND};
use crate::crypto::{self, KEY_LEN, KdfParams, KeyPair, SecretKey};
use crate::error::{Error, Result};

const WRAP_AAD: &[u8] = b"copiera/vault/v1";
const DEVICE_WRAP_AAD: &[u8] = b"copiera/vault-device/v1";
pub const MIN_PASSCODE_CHARS: usize = 6;

/// Persisted (and synced) vault description. Contains nothing usable without the passcode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultHeader {
    pub format: u32,
    pub kdf: KdfParams,
    pub salt: String,
    pub public_key: String,
    pub wrapped_secret: String,
}

impl VaultHeader {
    pub fn public_key(&self) -> Result<[u8; KEY_LEN]> {
        let bytes = B64.decode(&self.public_key).map_err(|_| Error::Crypto)?;
        bytes.try_into().map_err(|_| Error::Crypto)
    }
}

pub fn validate_passcode(passcode: &str) -> Result<()> {
    if passcode.chars().count() < MIN_PASSCODE_CHARS {
        return Err(Error::WeakPasscode(format!("use at least {MIN_PASSCODE_CHARS} characters")));
    }
    Ok(())
}

/// Creates a new vault; returns the header to persist and the unlocked secret key.
pub fn create(passcode: &str, kdf: KdfParams) -> Result<(VaultHeader, SecretKey)> {
    validate_passcode(passcode)?;
    let kp = KeyPair::generate();
    let header = wrap(&kp.secret, passcode, kdf)?;
    Ok((header, kp.secret))
}

/// Wraps an existing secret key with a (new) passcode.
pub fn wrap(secret: &[u8; KEY_LEN], passcode: &str, kdf: KdfParams) -> Result<VaultHeader> {
    let salt = crypto::random_bytes::<16>();
    let kek = crypto::derive_key(passcode.as_bytes(), &salt, kdf)?;
    let wrapped = crypto::encrypt(&kek, secret, WRAP_AAD)?;
    Ok(VaultHeader {
        format: 1,
        kdf,
        salt: B64.encode(salt),
        public_key: B64.encode(KeyPair::public_from_secret(secret)),
        wrapped_secret: B64.encode(wrapped),
    })
}

/// Unwraps the secret key with the passcode. `Error::Crypto` means wrong passcode.
pub fn unwrap(header: &VaultHeader, passcode: &str) -> Result<SecretKey> {
    let salt = B64.decode(&header.salt).map_err(|_| Error::Crypto)?;
    let wrapped = B64.decode(&header.wrapped_secret).map_err(|_| Error::Crypto)?;
    let kek = crypto::derive_key(passcode.as_bytes(), &salt, header.kdf)?;
    let secret = crypto::decrypt(&kek, &wrapped, WRAP_AAD)?;
    let key = to_key(&secret)?;
    // Defends against a tampered header whose public key does not match the secret.
    if KeyPair::public_from_secret(&key) != header.public_key()? {
        return Err(Error::Crypto);
    }
    Ok(key)
}

pub fn wrap_for_device(secret: &[u8; KEY_LEN], device_key: &[u8]) -> Result<Vec<u8>> {
    let dk = to_key(device_key)?;
    crypto::encrypt(&dk, secret, DEVICE_WRAP_AAD)
}

pub fn unwrap_for_device(wrapped: &[u8], device_key: &[u8]) -> Result<SecretKey> {
    let dk = to_key(device_key)?;
    let secret = crypto::decrypt(&dk, wrapped, DEVICE_WRAP_AAD)?;
    to_key(&secret)
}

fn to_key(bytes: &[u8]) -> Result<SecretKey> {
    let arr: [u8; KEY_LEN] = bytes.try_into().map_err(|_| Error::Crypto)?;
    Ok(Zeroizing::new(arr))
}

/// Brute-force throttling state, persisted as JSON in `meta`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lockout {
    pub failures: u32,
    pub last_failure_at: Millis,
}

impl Lockout {
    /// Delay required after `failures` consecutive failures: 4 free tries, then 30 s,
    /// 1 min, 5 min, 15 min, and 1 h from the 9th failure on.
    pub fn delay(failures: u32) -> Millis {
        let secs = match failures {
            0..=4 => 0,
            5 => 30,
            6 => 60,
            7 => 300,
            8 => 900,
            _ => 3600,
        };
        secs * SECOND
    }

    /// Seconds left before another attempt is allowed.
    pub fn retry_after_secs(&self, now: Millis) -> u64 {
        let until = self.last_failure_at + Self::delay(self.failures);
        if now >= until { 0 } else { ((until - now) as u64).div_ceil(1000) }
    }
}

/// In-memory unlocked state. Dropping it zeroizes the key.
pub struct Session {
    pub secret: SecretKey,
    pub last_activity: Millis,
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: KdfParams = KdfParams::insecure_for_tests();

    #[test]
    fn create_unwrap_rewrap() {
        let (header, secret) = create("correct horse", P).unwrap();
        assert_eq!(*unwrap(&header, "correct horse").unwrap(), *secret);
        assert!(matches!(unwrap(&header, "wrong horse"), Err(Error::Crypto)));
        let header2 = wrap(&secret, "new passcode", P).unwrap();
        assert_eq!(header2.public_key, header.public_key, "public key is stable across passcode changes");
        assert!(unwrap(&header2, "correct horse").is_err());
        assert_eq!(*unwrap(&header2, "new passcode").unwrap(), *secret);
    }

    #[test]
    fn weak_passcodes_rejected() {
        assert!(matches!(create("12345", P), Err(Error::WeakPasscode(_))));
        assert!(create("123456", P).is_ok());
    }

    #[test]
    fn tampered_public_key_rejected() {
        let (mut header, _) = create("correct horse", P).unwrap();
        header.public_key = B64.encode(KeyPair::generate().public);
        assert!(unwrap(&header, "correct horse").is_err());
    }

    #[test]
    fn device_wrap() {
        let (_, secret) = create("correct horse", P).unwrap();
        let dk = crypto::random_key();
        let wrapped = wrap_for_device(&secret, dk.as_ref()).unwrap();
        assert_eq!(*unwrap_for_device(&wrapped, dk.as_ref()).unwrap(), *secret);
        assert!(unwrap_for_device(&wrapped, crypto::random_key().as_ref()).is_err());
        assert!(unwrap_for_device(&wrapped, b"short").is_err());
    }

    #[test]
    fn lockout_schedule() {
        let l = Lockout { failures: 4, last_failure_at: 1_000 };
        assert_eq!(l.retry_after_secs(1_000), 0);
        let l = Lockout { failures: 5, last_failure_at: 1_000 };
        assert_eq!(l.retry_after_secs(1_000), 30);
        assert_eq!(l.retry_after_secs(21_000), 10);
        assert_eq!(l.retry_after_secs(31_000), 0);
        let l = Lockout { failures: 20, last_failure_at: 0 };
        assert_eq!(l.retry_after_secs(0), 3600);
    }
}
