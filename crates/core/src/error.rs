//! Error type shared by every core module.

use thiserror::Error;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("item not found: {0}")]
    NotFound(String),

    #[error("invalid input: {0}")]
    InvalidInput(Invalid),

    /// The vault has never been set up, so sensitive items cannot be encrypted or revealed.
    #[error("the vault is not set up")]
    VaultNotSetUp,

    /// The item is encrypted and the vault must be unlocked first.
    #[error("the vault is locked")]
    VaultLocked,

    #[error("wrong passcode")]
    WrongPasscode {
        /// Seconds the user must wait before the next attempt (0 = may retry now).
        retry_after_secs: u64,
    },

    #[error("too many attempts, retry in {retry_after_secs}s")]
    RateLimited { retry_after_secs: u64 },

    #[error("passcode is too weak: {0}")]
    WeakPasscode(String),

    #[error("sync is not configured")]
    SyncNotConfigured,

    /// The sync passphrase is unknown on this device (first sync on a new device).
    #[error("the sync passphrase is required")]
    SyncPassphraseRequired,

    #[error("wrong sync passphrase")]
    WrongSyncPassphrase,

    #[error("transport error: {0}")]
    Transport(String),

    #[error("crypto error")]
    Crypto,

    #[error("storage error: {0}")]
    Storage(#[from] rusqlite::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

/// Why an input was refused. Apps show their own translated message for each case, so these
/// are reasons, not sentences.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Invalid {
    #[error("the shortcut needs a key and a modifier")]
    Shortcut,
    /// Marking as sensitive and saving as a snippet work on text items only.
    #[error("only text items can do this")]
    NotText,
    #[error("the vault is already set up")]
    VaultAlreadySetUp,
    #[error("a snippet needs content")]
    EmptySnippet,
    #[error("keywords cannot contain spaces")]
    KeywordHasSpaces,
    #[error("keyword “{keyword}” is already used by “{snippet}”")]
    KeywordTaken { keyword: String, snippet: String },
    /// Not an http(s) URL.
    #[error("not a valid WebDAV URL")]
    WebDavUrl,
    /// A sync path tried to leave the sync folder (corrupt or hostile remote data).
    #[error("unsafe sync path")]
    UnsafePath,
    /// The platform's secret store refused to save a secret.
    #[error("the system keychain refused to store a secret")]
    SecretStore,
}
