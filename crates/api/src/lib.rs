//! # Copiera application API
//!
//! The one interface every platform shell uses:
//! * Swift (iOS, macOS), Kotlin (Android) and C# (Windows) through UniFFI-generated bindings;
//! * Rust (Linux GTK app) as a normal crate dependency.
//!
//! Calls are synchronous and fast (local SQLite). Shells run them off the UI thread when they
//! may block: `vault_*` (Argon2, ~0.5 s) and `sync_*` (network).

mod types;

use std::sync::{Arc, Mutex, RwLock};

use copiera_core::clock::{Clock, SystemClock};
use copiera_core::crypto::KdfParams;
use copiera_core::model as m;
use copiera_core::{Engine, Error as CoreError, Invalid, classify, settings as cs, snippet, sync};

pub use types::*;

uniffi::setup_scaffolding!();

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum CopieraError {
    #[error("not found")]
    NotFound,
    #[error("invalid input: {problem:?}")]
    InvalidInput { problem: InputProblem },
    #[error("the vault is not set up")]
    VaultNotSetUp,
    #[error("the vault is locked")]
    VaultLocked,
    #[error("wrong passcode")]
    WrongPasscode { retry_after_secs: u64 },
    #[error("too many attempts")]
    RateLimited { retry_after_secs: u64 },
    #[error("{reason}")]
    WeakPasscode { reason: String },
    #[error("sync is not configured")]
    SyncNotConfigured,
    #[error("the sync passphrase is required")]
    SyncPassphraseRequired,
    #[error("wrong sync passphrase")]
    WrongSyncPassphrase,
    #[error("{reason}")]
    Network { reason: String },
    #[error("biometric unlock is no longer valid")]
    DeviceKeyInvalid,
    #[error("{reason}")]
    Internal { reason: String },
}

/// Why an input was refused. Each app shows its own translated message.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum InputProblem {
    /// The shortcut needs a key and a modifier.
    Shortcut,
    /// Only text items can be marked sensitive or saved as snippets.
    NotText,
    VaultAlreadySetUp,
    EmptySnippet,
    KeywordHasSpaces,
    /// Another snippet, titled `snippet`, already uses this keyword.
    KeywordTaken {
        keyword: String,
        snippet: String,
    },
    /// Not an http(s) URL.
    WebDavUrl,
    /// Sync data tried to leave the sync folder.
    UnsafePath,
    /// The platform's secret store refused to save a secret.
    SecretStore,
}

impl From<Invalid> for InputProblem {
    fn from(problem: Invalid) -> Self {
        match problem {
            Invalid::Shortcut => Self::Shortcut,
            Invalid::NotText => Self::NotText,
            Invalid::VaultAlreadySetUp => Self::VaultAlreadySetUp,
            Invalid::EmptySnippet => Self::EmptySnippet,
            Invalid::KeywordHasSpaces => Self::KeywordHasSpaces,
            Invalid::KeywordTaken { keyword, snippet } => Self::KeywordTaken { keyword, snippet },
            Invalid::WebDavUrl => Self::WebDavUrl,
            Invalid::UnsafePath => Self::UnsafePath,
            Invalid::SecretStore => Self::SecretStore,
        }
    }
}

impl From<CoreError> for CopieraError {
    fn from(e: CoreError) -> Self {
        match e {
            CoreError::NotFound(_) => Self::NotFound,
            CoreError::InvalidInput(problem) => Self::InvalidInput { problem: problem.into() },
            CoreError::VaultNotSetUp => Self::VaultNotSetUp,
            CoreError::VaultLocked => Self::VaultLocked,
            CoreError::WrongPasscode { retry_after_secs } => Self::WrongPasscode { retry_after_secs },
            CoreError::RateLimited { retry_after_secs } => Self::RateLimited { retry_after_secs },
            CoreError::WeakPasscode(message) => Self::WeakPasscode { reason: message },
            CoreError::SyncNotConfigured => Self::SyncNotConfigured,
            CoreError::SyncPassphraseRequired => Self::SyncPassphraseRequired,
            CoreError::WrongSyncPassphrase => Self::WrongSyncPassphrase,
            CoreError::Transport(message) => Self::Network { reason: message },
            CoreError::Crypto => Self::Internal { reason: "decryption failed".into() },
            other => Self::Internal { reason: other.to_string() },
        }
    }
}

type Result<T, E = CopieraError> = std::result::Result<T, E>;

// ---------------------------------------------------------------------------
// Callbacks implemented by the platform
// ---------------------------------------------------------------------------

/// OS secure storage (Keychain, Android Keystore, DPAPI/Credential Locker, Secret Service).
#[uniffi::export(with_foreign)]
pub trait SecretStore: Send + Sync {
    fn get(&self, key: String) -> Option<Vec<u8>>;
    /// Returns `false` if the value could not be stored.
    fn set(&self, key: String, value: Vec<u8>) -> bool;
    fn delete(&self, key: String);
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum TransportError {
    #[error("{reason}")]
    Failed { reason: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for TransportError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed { reason: e.reason }
    }
}

/// A sync file store implemented natively (iCloud on Apple platforms).
/// Paths are relative, `/`-separated; see the core's `sync::Transport` for the contract.
#[uniffi::export(with_foreign)]
pub trait SyncTransport: Send + Sync {
    fn list(&self, dir: String) -> Result<Vec<String>, TransportError>;
    fn read(&self, path: String) -> Result<Option<Vec<u8>>, TransportError>;
    fn write(&self, path: String, data: Vec<u8>) -> Result<(), TransportError>;
    fn delete(&self, path: String) -> Result<(), TransportError>;
}

/// UI refresh notifications. Called on the thread that caused the change; marshal to the
/// main thread before touching UI.
#[uniffi::export(with_foreign)]
pub trait EngineObserver: Send + Sync {
    fn history_changed(&self);
    fn vault_changed(&self, status: VaultStatus);
    fn sync_changed(&self, status: SyncStatus);
}

struct SecretStoreAdapter(Arc<dyn SecretStore>);

impl copiera_core::secrets::SecretStore for SecretStoreAdapter {
    fn get(&self, key: &str) -> copiera_core::Result<Option<Vec<u8>>> {
        Ok(self.0.get(key.to_owned()))
    }
    fn set(&self, key: &str, value: &[u8]) -> copiera_core::Result<()> {
        if self.0.set(key.to_owned(), value.to_vec()) {
            Ok(())
        } else {
            Err(CoreError::InvalidInput(Invalid::SecretStore))
        }
    }
    fn delete(&self, key: &str) -> copiera_core::Result<()> {
        self.0.delete(key.to_owned());
        Ok(())
    }
}

struct TransportAdapter(Arc<dyn SyncTransport>);

fn transport_err(e: TransportError) -> CoreError {
    match e {
        TransportError::Failed { reason } => CoreError::Transport(reason),
    }
}

impl sync::Transport for TransportAdapter {
    fn list(&self, dir: &str) -> copiera_core::Result<Vec<String>> {
        self.0.list(dir.to_owned()).map_err(transport_err)
    }
    fn read(&self, path: &str) -> copiera_core::Result<Option<Vec<u8>>> {
        self.0.read(path.to_owned()).map_err(transport_err)
    }
    fn write(&self, path: &str, data: &[u8]) -> copiera_core::Result<()> {
        self.0.write(path.to_owned(), data.to_vec()).map_err(transport_err)
    }
    fn delete(&self, path: &str) -> copiera_core::Result<()> {
        self.0.delete(path.to_owned()).map_err(transport_err)
    }
}

// ---------------------------------------------------------------------------
// Engine
// ---------------------------------------------------------------------------

#[derive(uniffi::Object)]
pub struct CopieraEngine {
    core: Engine,
    platform: Platform,
    observer: RwLock<Option<Arc<dyn EngineObserver>>>,
    platform_transport: RwLock<Option<Arc<dyn SyncTransport>>>,
    sync_state: Mutex<(SyncPhase, Option<String>)>,
}

impl CopieraEngine {
    /// Rust-side constructor with an injectable clock and KDF cost (tests, previews).
    pub fn with_clock(
        config: EngineConfig,
        secrets: Arc<dyn SecretStore>,
        clock: Arc<dyn Clock>,
        kdf: KdfParams,
    ) -> Result<Arc<Self>> {
        let core = Engine::open(
            copiera_core::EngineConfig { data_dir: config.data_dir.into(), kdf },
            clock,
            Arc::new(SecretStoreAdapter(secrets)),
        )?;
        Ok(Arc::new(Self {
            core,
            platform: config.platform,
            observer: RwLock::new(None),
            platform_transport: RwLock::new(None),
            sync_state: Mutex::new((SyncPhase::Idle, None)),
        }))
    }

    fn notify_history(&self) {
        if let Some(o) = self.observer.read().unwrap_or_else(|e| e.into_inner()).clone() {
            o.history_changed();
        }
    }

    fn notify_vault(&self) {
        let observer = self.observer.read().unwrap_or_else(|e| e.into_inner()).clone();
        if let (Some(o), Ok(status)) = (observer, self.core.vault_status()) {
            o.vault_changed(status.into());
        }
    }

    fn notify_sync(&self) {
        if let Some(o) = self.observer.read().unwrap_or_else(|e| e.into_inner()).clone() {
            o.sync_changed(self.sync_status());
        }
    }

    fn set_sync_state(&self, phase: SyncPhase, error: Option<String>) {
        *self.sync_state.lock().unwrap_or_else(|e| e.into_inner()) = (phase, error);
        self.notify_sync();
    }

    fn card(&self, c: m::Clip) -> ClipCard {
        let image = c.image.as_ref();
        ClipCard {
            color_hex: (c.category == m::Category::Color)
                .then(|| c.text.as_deref().and_then(classify::parse_color))
                .flatten(),
            link_host: (c.category == m::Category::Link)
                .then(|| c.text.as_deref().and_then(classify::link_host))
                .flatten(),
            image_path: image.map(|i| self.core.image_path(&i.hash).to_string_lossy().into_owned()),
            thumbnail_path: image
                .and_then(|i| self.core.thumbnail_path(&i.hash))
                .map(|p| p.to_string_lossy().into_owned()),
            image_width: image.map_or(0, |i| i.width),
            image_height: image.map_or(0, |i| i.height),
            file_names: c.files.iter().map(|f| copiera_core::file_display_name(f)).collect(),
            text_length: c.text.as_deref().map_or(0, |t| t.chars().count() as u32),
            locked: c.sealed.is_some(),
            id: c.id,
            category: c.category.into(),
            preview: c.preview,
            title: c.title,
            created_at: c.created_at,
            last_used_at: c.last_used_at,
            use_count: c.use_count,
            pinned: c.pinned,
            sensitive: c.sensitive.map(Into::into),
            sensitive_hint: c.sensitive_hint,
            source_app_id: c.source_app_id,
            source_app_name: c.source_app_name,
        }
    }

    fn transport(&self) -> Result<Arc<dyn sync::Transport>> {
        let platform = self
            .platform_transport
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .map(|t| Arc::new(TransportAdapter(t)) as Arc<dyn sync::Transport>);
        Ok(self.core.sync_transport(platform)?)
    }
}

#[uniffi::export]
impl CopieraEngine {
    #[uniffi::constructor]
    pub fn new(config: EngineConfig, secrets: Arc<dyn SecretStore>) -> Result<Arc<Self>> {
        Self::with_clock(config, secrets, Arc::new(SystemClock), KdfParams::default())
    }

    pub fn set_observer(&self, observer: Option<Arc<dyn EngineObserver>>) {
        *self.observer.write().unwrap_or_else(|e| e.into_inner()) = observer;
    }

    /// Registers the native iCloud transport (Apple platforms).
    pub fn set_platform_transport(&self, transport: Option<Arc<dyn SyncTransport>>) {
        *self.platform_transport.write().unwrap_or_else(|e| e.into_inner()) = transport;
    }

    // ----- History ---------------------------------------------------------

    pub fn capture(&self, request: CaptureRequest) -> Result<CaptureResult> {
        let image = request.image_png.map(|png| m::ImageInput {
            png,
            thumbnail_png: request.image_thumbnail_png,
            width: request.image_width,
            height: request.image_height,
        });
        let outcome = self.core.capture(m::CaptureInput {
            text: request.text,
            html: request.html,
            image,
            files: request.files,
            source_app_id: request.source_app_id,
            source_app_name: request.source_app_name,
            concealed: request.concealed,
            transient: request.transient,
        })?;
        let result = match outcome {
            m::CaptureOutcome::Saved(c) => CaptureResult::Saved { card: self.card(c) },
            m::CaptureOutcome::Bumped(c) => CaptureResult::Bumped { card: self.card(c) },
            m::CaptureOutcome::Ignored(r) => return Ok(CaptureResult::Ignored { reason: r.into() }),
        };
        self.notify_history();
        Ok(result)
    }

    pub fn history(&self, query: HistoryQuery) -> Result<HistoryPage> {
        let limit = if query.limit == 0 { 100 } else { query.limit.min(1000) };
        let clips = self.core.query(&m::HistoryQuery {
            search: query.search,
            categories: query.categories.into_iter().map(Into::into).collect(),
            pinned_only: query.pinned_only,
            sensitive_only: query.sensitive_only,
            limit,
            after: query.after.map(|c| m::ClipCursor { last_used_at: c.last_used_at, id: c.id }),
        })?;
        let next = (clips.len() as u32 == limit)
            .then(|| clips.last().map(|c| PageCursor { last_used_at: c.last_used_at, id: c.id.clone() }))
            .flatten();
        Ok(HistoryPage { cards: clips.into_iter().map(|c| self.card(c)).collect(), next })
    }

    pub fn filter_counts(&self) -> Result<FilterCounts> {
        let c = self.core.counts()?;
        Ok(FilterCounts {
            total: c.total,
            pinned: c.pinned,
            sensitive: c.sensitive,
            categories: c
                .per_category
                .into_iter()
                .map(|(category, count)| CategoryCount { category: category.into(), count })
                .collect(),
        })
    }

    pub fn get_card(&self, id: String) -> Result<ClipCard> {
        Ok(self.card(self.core.get(&id)?))
    }

    /// Full content for copying/pasting. Fails with `VaultLocked` for encrypted items.
    pub fn content(&self, id: String) -> Result<ClipContent> {
        let clip = self.core.get(&id)?;
        let payload = self.core.payload(&id)?;
        Ok(ClipContent {
            text: payload.text,
            html: payload.html,
            image_path: clip.image.as_ref().map(|i| self.core.image_path(&i.hash).to_string_lossy().into_owned()),
            files: clip.files,
            sensitive: clip.sensitive.is_some(),
        })
    }

    pub fn mark_used(&self, id: String) -> Result<()> {
        self.core.mark_used(&id)?;
        self.notify_history();
        Ok(())
    }

    pub fn set_pinned(&self, id: String, pinned: bool) -> Result<()> {
        self.core.set_pinned(&id, pinned)?;
        self.notify_history();
        Ok(())
    }

    pub fn rename(&self, id: String, title: Option<String>) -> Result<()> {
        self.core.set_title(&id, title)?;
        self.notify_history();
        Ok(())
    }

    pub fn delete(&self, id: String) -> Result<()> {
        self.core.delete(&id)?;
        self.notify_history();
        Ok(())
    }

    pub fn clear_history(&self, include_pinned: bool) -> Result<u32> {
        let n = self.core.clear_history(include_pinned)?;
        self.notify_history();
        Ok(n)
    }

    pub fn set_sensitive(&self, id: String, sensitive: bool) -> Result<ClipCard> {
        let clip = self.core.set_sensitive(&id, sensitive)?;
        self.notify_history();
        Ok(self.card(clip))
    }

    // ----- Vault -----------------------------------------------------------

    pub fn vault_status(&self) -> Result<VaultStatus> {
        Ok(self.core.vault_status()?.into())
    }

    pub fn vault_setup(&self, passcode: String) -> Result<()> {
        self.core.vault_setup(&passcode)?;
        self.notify_vault();
        self.notify_history();
        Ok(())
    }

    pub fn vault_unlock(&self, passcode: String) -> Result<()> {
        let result = self.core.vault_unlock(&passcode);
        self.notify_vault();
        Ok(result?)
    }

    pub fn vault_unlock_with_device_key(&self, device_key: Vec<u8>) -> Result<()> {
        match self.core.vault_unlock_with_device_key(&device_key) {
            Ok(()) => {
                self.notify_vault();
                Ok(())
            }
            Err(CoreError::Crypto) => Err(CopieraError::DeviceKeyInvalid),
            Err(e) => Err(e.into()),
        }
    }

    pub fn vault_lock(&self) {
        self.core.vault_lock();
        self.notify_vault();
    }

    pub fn vault_change_passcode(&self, current: String, new_passcode: String) -> Result<()> {
        self.core.vault_change_passcode(&current, &new_passcode)?;
        self.notify_vault();
        Ok(())
    }

    /// Forgotten passcode: deletes encrypted items everywhere and removes the vault.
    pub fn vault_reset(&self) -> Result<u32> {
        let n = self.core.vault_reset()?;
        self.notify_vault();
        self.notify_history();
        Ok(n)
    }

    /// Returns a 32-byte key to store behind biometrics in the platform keystore.
    pub fn vault_enable_device_unlock(&self) -> Result<Vec<u8>> {
        let key = self.core.vault_enable_device_unlock()?;
        self.notify_vault();
        Ok(key)
    }

    pub fn vault_disable_device_unlock(&self) -> Result<()> {
        self.core.vault_disable_device_unlock()?;
        self.notify_vault();
        Ok(())
    }

    // ----- Snippets --------------------------------------------------------

    pub fn snippets(&self, search: Option<String>) -> Result<Vec<Snippet>> {
        Ok(self.core.list_snippets(search.as_deref())?.into_iter().map(Into::into).collect())
    }

    pub fn save_snippet(&self, draft: SnippetDraft) -> Result<Snippet> {
        Ok(self
            .core
            .save_snippet(copiera_core::SnippetDraft {
                id: draft.id,
                title: draft.title,
                body: draft.body,
                keyword: draft.keyword,
                folder: draft.folder,
            })?
            .into())
    }

    pub fn delete_snippet(&self, id: String) -> Result<()> {
        Ok(self.core.delete_snippet(&id)?)
    }

    pub fn snippet_for_keyword(&self, keyword: String) -> Result<Option<Snippet>> {
        Ok(self.core.snippet_by_keyword(&keyword)?.map(Into::into))
    }

    pub fn snippet_from_clip(&self, clip_id: String) -> Result<Snippet> {
        Ok(self.core.snippet_from_clip(&clip_id)?.into())
    }

    /// Expands placeholders. `now_ms`/`utc_offset_minutes` come from the platform calendar.
    pub fn expand_snippet(
        &self,
        id: String,
        clipboard_text: Option<String>,
        now_ms: i64,
        utc_offset_minutes: i32,
    ) -> Result<Expansion> {
        let e = self.core.expand_snippet(
            &id,
            &snippet::ExpansionContext { now: now_ms, utc_offset_minutes, clipboard: clipboard_text },
        )?;
        Ok(Expansion { text: e.text, cursor_utf16: e.cursor_utf16 })
    }

    // ----- Settings & maintenance -----------------------------------------

    pub fn settings(&self) -> Settings {
        self.core.settings().into()
    }

    pub fn update_settings(&self, settings: Settings) -> Result<()> {
        self.core.update_settings(settings.into())?;
        Ok(())
    }

    /// Platform-conventional label, e.g. `⇧⌘V` or `Ctrl+Shift+V`.
    pub fn shortcut_label(&self, shortcut: Shortcut) -> String {
        cs::Shortcut::from(shortcut).display(self.platform.into())
    }

    pub fn run_maintenance(&self) -> Result<MaintenanceReport> {
        let r = self.core.run_maintenance()?;
        if r.vault_auto_locked {
            self.notify_vault();
        }
        if r.purged > 0 {
            self.notify_history();
        }
        Ok(MaintenanceReport { purged: r.purged, vault_auto_locked: r.vault_auto_locked })
    }

    // ----- Sync ------------------------------------------------------------

    pub fn sync_status(&self) -> SyncStatus {
        let (phase, error) = self.sync_state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let phase =
            if self.core.settings().sync.provider == cs::SyncProvider::None { SyncPhase::Disabled } else { phase };
        SyncStatus { phase, last_success_at: self.core.sync_last_success().ok().flatten(), last_error: error }
    }

    /// Stores the WebDAV password in the platform secret store (never in the database).
    pub fn sync_set_webdav_password(&self, password: String) -> Result<()> {
        Ok(self.core.sync_set_webdav_password(&password)?)
    }

    /// Connects to the configured provider; tells whether to *create* or *enter* a passphrase.
    pub fn sync_remote_state(&self) -> Result<RemoteState> {
        let t = self.transport()?;
        Ok(match self.core.sync_remote_state(t.as_ref())? {
            sync::RemoteState::Empty => RemoteState::Empty,
            sync::RemoteState::Initialized => RemoteState::Initialized,
        })
    }

    pub fn sync_has_passphrase(&self) -> Result<bool> {
        Ok(self.core.sync_has_key()?)
    }

    pub fn sync_set_passphrase(&self, passphrase: String) -> Result<()> {
        let t = self.transport()?;
        self.core.sync_set_passphrase(t.as_ref(), &passphrase)?;
        self.set_sync_state(SyncPhase::Idle, None);
        Ok(())
    }

    pub fn sync_now(&self) -> Result<SyncReport> {
        let t = match self.transport() {
            Ok(t) => t,
            Err(e) => {
                self.set_sync_state(SyncPhase::Disabled, None);
                return Err(e);
            }
        };
        self.set_sync_state(SyncPhase::Syncing, None);
        match self.core.sync(t.as_ref()) {
            Ok(r) => {
                self.set_sync_state(SyncPhase::Idle, None);
                if r.pulled > 0 {
                    self.notify_history();
                    self.notify_vault();
                }
                Ok(SyncReport { pulled: r.pulled, pushed: r.pushed, skipped: r.skipped, unreadable: r.unreadable })
            }
            Err(CoreError::SyncPassphraseRequired) => {
                self.set_sync_state(SyncPhase::NeedsPassphrase, None);
                Err(CopieraError::SyncPassphraseRequired)
            }
            Err(e) => {
                let e: CopieraError = e.into();
                self.set_sync_state(SyncPhase::Error, Some(e.to_string()));
                Err(e)
            }
        }
    }

    /// Forgets sync credentials on this device and turns sync off. Remote data is kept.
    pub fn sync_disconnect(&self) -> Result<()> {
        self.core.sync_disconnect()?;
        let mut s = self.core.settings();
        s.sync.provider = cs::SyncProvider::None;
        self.core.update_settings(s)?;
        self.set_sync_state(SyncPhase::Disabled, None);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Free functions
// ---------------------------------------------------------------------------

#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

#[uniffi::export]
pub fn default_settings() -> Settings {
    cs::Settings::default().into()
}

/// Parses `Primary+Shift+V`-style accelerators (also accepts Cmd/Ctrl/Option/Super).
#[uniffi::export]
pub fn parse_shortcut(accelerator: String) -> Option<Shortcut> {
    cs::Shortcut::parse(&accelerator).map(Into::into)
}

#[uniffi::export]
pub fn shortcut_accelerator(shortcut: Shortcut) -> String {
    cs::Shortcut::from(shortcut).accelerator()
}
