//! Cryptographic primitives. Small, boring, and built only on audited RustCrypto/dalek crates.
//!
//! * Password hashing: Argon2id.
//! * Symmetric encryption: XChaCha20-Poly1305 (192-bit random nonces, safe to generate randomly).
//! * Public-key sealing: X25519 + HKDF-SHA256 + XChaCha20-Poly1305 (an ECIES "sealed box").
//!   Lets the app encrypt new sensitive items while the vault is locked; only the passcode
//!   (or a biometric-protected device key) can open them.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

use crate::error::{Error, Result};

pub const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
const SEAL_VERSION: u8 = 1;

pub type SecretKey = Zeroizing<[u8; KEY_LEN]>;

/// Argon2id cost parameters, stored next to every salt so they can be raised later
/// without breaking existing data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

impl Default for KdfParams {
    /// 64 MiB, 3 passes: above the OWASP minimum and ~0.3–0.6 s on current phones.
    fn default() -> Self {
        Self { memory_kib: 64 * 1024, iterations: 3, parallelism: 1 }
    }
}

impl KdfParams {
    /// Cheap parameters for unit tests only.
    pub const fn insecure_for_tests() -> Self {
        Self { memory_kib: 64, iterations: 1, parallelism: 1 }
    }
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).expect("OS random number generator unavailable");
    buf
}

pub fn random_key() -> SecretKey {
    Zeroizing::new(random_bytes::<KEY_LEN>())
}

pub fn derive_key(secret: &[u8], salt: &[u8], params: KdfParams) -> Result<SecretKey> {
    let params = Params::new(params.memory_kib, params.iterations, params.parallelism, Some(KEY_LEN))
        .map_err(|_| Error::Crypto)?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; KEY_LEN]);
    argon.hash_password_into(secret, salt, out.as_mut()).map_err(|_| Error::Crypto)?;
    Ok(out)
}

/// Encrypts with a random nonce. Output: `nonce || ciphertext+tag`.
pub fn encrypt(key: &[u8; KEY_LEN], plaintext: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    let cipher = XChaCha20Poly1305::new_from_slice(key).map_err(|_| Error::Crypto)?;
    let nonce_bytes = random_bytes::<NONCE_LEN>();
    let nonce = XNonce::try_from(&nonce_bytes[..]).map_err(|_| Error::Crypto)?;
    let ct = cipher.encrypt(&nonce, Payload { msg: plaintext, aad }).map_err(|_| Error::Crypto)?;
    let mut out = Vec::with_capacity(NONCE_LEN + ct.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    Ok(out)
}

pub fn decrypt(key: &[u8; KEY_LEN], data: &[u8], aad: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    if data.len() < NONCE_LEN + 16 {
        return Err(Error::Crypto);
    }
    let cipher = XChaCha20Poly1305::new_from_slice(key).map_err(|_| Error::Crypto)?;
    let nonce = XNonce::try_from(&data[..NONCE_LEN]).map_err(|_| Error::Crypto)?;
    cipher.decrypt(&nonce, Payload { msg: &data[NONCE_LEN..], aad }).map(Zeroizing::new).map_err(|_| Error::Crypto)
}

/// X25519 key pair used by the vault.
pub struct KeyPair {
    pub secret: SecretKey,
    pub public: [u8; KEY_LEN],
}

impl KeyPair {
    pub fn generate() -> Self {
        let secret = random_key();
        let public = PublicKey::from(&StaticSecret::from(*secret)).to_bytes();
        Self { secret, public }
    }

    pub fn public_from_secret(secret: &[u8; KEY_LEN]) -> [u8; KEY_LEN] {
        PublicKey::from(&StaticSecret::from(*secret)).to_bytes()
    }
}

fn seal_key(shared: &[u8], ephemeral_pk: &[u8], recipient_pk: &[u8]) -> Result<SecretKey> {
    let mut salt = Vec::with_capacity(64);
    salt.extend_from_slice(ephemeral_pk);
    salt.extend_from_slice(recipient_pk);
    let hk = Hkdf::<Sha256>::new(Some(&salt), shared);
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    hk.expand(b"copiera/seal/v1", key.as_mut()).map_err(|_| Error::Crypto)?;
    Ok(key)
}

/// Encrypts `plaintext` to `recipient_pk`. Output: `ver || epk || nonce || ct`.
pub fn seal(recipient_pk: &[u8; KEY_LEN], plaintext: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    let eph = StaticSecret::from(random_bytes::<KEY_LEN>());
    let epk = PublicKey::from(&eph).to_bytes();
    let shared = eph.diffie_hellman(&PublicKey::from(*recipient_pk));
    if !shared.was_contributory() {
        return Err(Error::Crypto);
    }
    let key = seal_key(shared.as_bytes(), &epk, recipient_pk)?;
    let body = encrypt(&key, plaintext, aad)?;
    let mut out = Vec::with_capacity(1 + KEY_LEN + body.len());
    out.push(SEAL_VERSION);
    out.extend_from_slice(&epk);
    out.extend_from_slice(&body);
    Ok(out)
}

pub fn open_sealed(secret: &[u8; KEY_LEN], data: &[u8], aad: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    if data.len() < 1 + KEY_LEN || data[0] != SEAL_VERSION {
        return Err(Error::Crypto);
    }
    let mut epk = [0u8; KEY_LEN];
    epk.copy_from_slice(&data[1..=KEY_LEN]);
    let sk = StaticSecret::from(*secret);
    let recipient_pk = PublicKey::from(&sk).to_bytes();
    let shared = sk.diffie_hellman(&PublicKey::from(epk));
    let key = seal_key(shared.as_bytes(), &epk, &recipient_pk)?;
    decrypt(&key, &data[1 + KEY_LEN..], aad)
}

pub fn sha256_hex(parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update((p.len() as u64).to_le_bytes());
        h.update(p);
    }
    hex::encode(h.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symmetric_roundtrip_and_tamper() {
        let key = random_key();
        let ct = encrypt(&key, b"hello", b"id-1").unwrap();
        assert_eq!(&**decrypt(&key, &ct, b"id-1").unwrap(), b"hello");
        assert!(decrypt(&key, &ct, b"id-2").is_err(), "AAD binds ciphertext to the record");
        let mut bad = ct.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(decrypt(&key, &bad, b"id-1").is_err());
    }

    #[test]
    fn sealed_box_roundtrip() {
        let kp = KeyPair::generate();
        assert_eq!(KeyPair::public_from_secret(&kp.secret), kp.public);
        let sealed = seal(&kp.public, b"4242 4242 4242 4242", b"clip").unwrap();
        assert_eq!(&**open_sealed(&kp.secret, &sealed, b"clip").unwrap(), b"4242 4242 4242 4242");
        let other = KeyPair::generate();
        assert!(open_sealed(&other.secret, &sealed, b"clip").is_err());
    }

    #[test]
    fn kdf_is_deterministic_per_salt() {
        let p = KdfParams::insecure_for_tests();
        let a = derive_key(b"1234", b"saltsaltsaltsalt", p).unwrap();
        let b = derive_key(b"1234", b"saltsaltsaltsalt", p).unwrap();
        let c = derive_key(b"1234", b"othersaltothersa", p).unwrap();
        assert_eq!(*a, *b);
        assert_ne!(*a, *c);
    }

    #[test]
    fn hash_is_length_prefixed() {
        assert_ne!(sha256_hex(&[b"ab", b"c"]), sha256_hex(&[b"a", b"bc"]));
    }
}
