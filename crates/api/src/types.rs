//! FFI-facing records and enums.
//!
//! These are deliberately *view models*, not the core domain types: they are shaped for the UI
//! (a card has a ready-to-render preview, swatch color, link host, thumbnail path…), they never
//! expose ciphertext, and they can stay stable while the core evolves.

use copiera_core::{model, settings};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Platform {
    Apple,
    Windows,
    Linux,
    Android,
}

impl From<Platform> for settings::Platform {
    fn from(p: Platform) -> Self {
        match p {
            Platform::Apple => settings::Platform::Apple,
            Platform::Windows => settings::Platform::Windows,
            Platform::Linux => settings::Platform::Linux,
            Platform::Android => settings::Platform::Android,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct EngineConfig {
    /// Directory for the database and image blobs (App Group container on iOS).
    pub data_dir: String,
    pub platform: Platform,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Category {
    Text,
    Link,
    Code,
    Color,
    Email,
    Phone,
    Image,
    File,
}

impl From<model::Category> for Category {
    fn from(c: model::Category) -> Self {
        match c {
            model::Category::Text => Category::Text,
            model::Category::Link => Category::Link,
            model::Category::Code => Category::Code,
            model::Category::Color => Category::Color,
            model::Category::Email => Category::Email,
            model::Category::Phone => Category::Phone,
            model::Category::Image => Category::Image,
            model::Category::File => Category::File,
        }
    }
}

impl From<Category> for model::Category {
    fn from(c: Category) -> Self {
        match c {
            Category::Text => model::Category::Text,
            Category::Link => model::Category::Link,
            Category::Code => model::Category::Code,
            Category::Color => model::Category::Color,
            Category::Email => model::Category::Email,
            Category::Phone => model::Category::Phone,
            Category::Image => model::Category::Image,
            Category::File => model::Category::File,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SensitiveKind {
    Concealed,
    Password,
    PaymentCard,
    Iban,
    PrivateKey,
    ApiToken,
    Jwt,
    Credentials,
    UserMarked,
}

impl From<model::SensitiveKind> for SensitiveKind {
    fn from(k: model::SensitiveKind) -> Self {
        use model::SensitiveKind as K;
        match k {
            K::Concealed => SensitiveKind::Concealed,
            K::Password => SensitiveKind::Password,
            K::PaymentCard => SensitiveKind::PaymentCard,
            K::Iban => SensitiveKind::Iban,
            K::PrivateKey => SensitiveKind::PrivateKey,
            K::ApiToken => SensitiveKind::ApiToken,
            K::Jwt => SensitiveKind::Jwt,
            K::Credentials => SensitiveKind::Credentials,
            K::UserMarked => SensitiveKind::UserMarked,
        }
    }
}

/// Everything a card needs to render, without decrypting anything.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ClipCard {
    pub id: String,
    pub category: Category,
    /// Ready-to-display text (masked with • for sensitive items, empty for images).
    pub preview: String,
    pub title: Option<String>,
    pub created_at: i64,
    pub last_used_at: i64,
    pub use_count: u32,
    pub pinned: bool,
    pub sensitive: Option<SensitiveKind>,
    /// e.g. "•••• 4242" or "16 characters".
    pub sensitive_hint: Option<String>,
    /// Encrypted by the vault: revealing/pasting needs the passcode or biometrics.
    pub locked: bool,
    pub source_app_id: Option<String>,
    pub source_app_name: Option<String>,
    /// Normalized `#RRGGBB[AA]` for color cards.
    pub color_hex: Option<String>,
    /// Host for link cards (`github.com`).
    pub link_host: Option<String>,
    pub image_path: Option<String>,
    pub thumbnail_path: Option<String>,
    pub image_width: u32,
    pub image_height: u32,
    pub file_names: Vec<String>,
    /// Character count of the full text (0 for non-text items).
    pub text_length: u32,
}

/// Full content, used to put an item back on the clipboard.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ClipContent {
    pub text: Option<String>,
    pub html: Option<String>,
    pub image_path: Option<String>,
    pub files: Vec<String>,
    /// The platform should mark the clipboard write as concealed/excluded from history.
    pub sensitive: bool,
}

#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct CaptureRequest {
    #[uniffi(default)]
    pub text: Option<String>,
    #[uniffi(default)]
    pub html: Option<String>,
    #[uniffi(default)]
    pub image_png: Option<Vec<u8>>,
    #[uniffi(default)]
    pub image_thumbnail_png: Option<Vec<u8>>,
    #[uniffi(default)]
    pub image_width: u32,
    #[uniffi(default)]
    pub image_height: u32,
    #[uniffi(default)]
    pub files: Vec<String>,
    #[uniffi(default)]
    pub source_app_id: Option<String>,
    #[uniffi(default)]
    pub source_app_name: Option<String>,
    #[uniffi(default)]
    pub concealed: bool,
    #[uniffi(default)]
    pub transient: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum IgnoreReason {
    Empty,
    Paused,
    Concealed,
    Transient,
    ExcludedApp,
    TooLarge,
}

impl From<model::IgnoreReason> for IgnoreReason {
    fn from(r: model::IgnoreReason) -> Self {
        use model::IgnoreReason as R;
        match r {
            R::Empty => IgnoreReason::Empty,
            R::Paused => IgnoreReason::Paused,
            R::Concealed => IgnoreReason::Concealed,
            R::Transient => IgnoreReason::Transient,
            R::ExcludedApp => IgnoreReason::ExcludedApp,
            R::TooLarge => IgnoreReason::TooLarge,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum CaptureResult {
    Saved {
        card: ClipCard,
    },
    /// Already in history; moved to the top.
    Bumped {
        card: ClipCard,
    },
    Ignored {
        reason: IgnoreReason,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PageCursor {
    pub last_used_at: i64,
    pub id: String,
}

#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct HistoryQuery {
    #[uniffi(default)]
    pub search: Option<String>,
    /// Empty = every category.
    #[uniffi(default)]
    pub categories: Vec<Category>,
    #[uniffi(default)]
    pub pinned_only: bool,
    #[uniffi(default)]
    pub sensitive_only: bool,
    /// Page size; 0 → 100.
    #[uniffi(default)]
    pub limit: u32,
    #[uniffi(default)]
    pub after: Option<PageCursor>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct HistoryPage {
    pub cards: Vec<ClipCard>,
    /// Cursor for the next page, `None` when this was the last one.
    pub next: Option<PageCursor>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CategoryCount {
    pub category: Category,
    pub count: u32,
}

/// Counts for the filter chips.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FilterCounts {
    pub total: u32,
    pub pinned: u32,
    pub sensitive: u32,
    pub categories: Vec<CategoryCount>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum VaultState {
    NotSetUp,
    Locked,
    Unlocked,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct VaultStatus {
    pub state: VaultState,
    pub device_unlock_enabled: bool,
    pub retry_after_secs: u64,
}

impl From<copiera_core::VaultStatus> for VaultStatus {
    fn from(s: copiera_core::VaultStatus) -> Self {
        Self {
            state: match s.state {
                copiera_core::VaultState::NotSetUp => VaultState::NotSetUp,
                copiera_core::VaultState::Locked => VaultState::Locked,
                copiera_core::VaultState::Unlocked => VaultState::Unlocked,
            },
            device_unlock_enabled: s.device_unlock_enabled,
            retry_after_secs: s.retry_after_secs,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Snippet {
    pub id: String,
    pub title: String,
    pub body: String,
    pub keyword: Option<String>,
    pub folder: Option<String>,
    pub use_count: u32,
    pub updated_at: i64,
}

impl From<model::Snippet> for Snippet {
    fn from(s: model::Snippet) -> Self {
        Self {
            id: s.id,
            title: s.title,
            body: s.body,
            keyword: s.keyword,
            folder: s.folder,
            use_count: s.use_count,
            updated_at: s.updated_at,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct SnippetDraft {
    #[uniffi(default)]
    pub id: Option<String>,
    pub title: String,
    pub body: String,
    #[uniffi(default)]
    pub keyword: Option<String>,
    #[uniffi(default)]
    pub folder: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Expansion {
    pub text: String,
    /// Caret position after pasting, in UTF-16 code units.
    pub cursor_utf16: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MaintenanceReport {
    pub purged: u32,
    pub vault_auto_locked: bool,
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Retention {
    Day,
    Week,
    Month,
    ThreeMonths,
    Year,
    Forever,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Shortcut {
    pub key: String,
    /// ⌘ on Apple platforms, Ctrl elsewhere.
    pub primary: bool,
    pub shift: bool,
    pub alt: bool,
    /// Physical ⌃ on macOS.
    pub control: bool,
    /// Win / Super.
    pub meta: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SyncProvider {
    None,
    ICloud,
    WebDav,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncSettings {
    pub provider: SyncProvider,
    pub webdav_url: Option<String>,
    pub webdav_username: Option<String>,
    pub folder_path: Option<String>,
    pub sync_images: bool,
    pub sync_sensitive: bool,
    pub interval_minutes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Settings {
    pub capture_enabled: bool,
    pub retention: Retention,
    pub max_items: u32,
    pub ignore_concealed: bool,
    pub ignore_transient: bool,
    pub detect_sensitive: bool,
    pub unprotected_sensitive_ttl_minutes: u32,
    pub auto_lock_minutes: u32,
    pub excluded_apps: Vec<String>,
    pub max_image_mb: u32,
    pub shortcut: Shortcut,
    pub paste_directly: bool,
    pub paste_plain_text: bool,
    pub launch_at_login: bool,
    pub sync: SyncSettings,
}

impl From<settings::Settings> for Settings {
    fn from(s: settings::Settings) -> Self {
        Self {
            capture_enabled: s.capture_enabled,
            retention: match s.retention {
                settings::Retention::Day => Retention::Day,
                settings::Retention::Week => Retention::Week,
                settings::Retention::Month => Retention::Month,
                settings::Retention::ThreeMonths => Retention::ThreeMonths,
                settings::Retention::Year => Retention::Year,
                settings::Retention::Forever => Retention::Forever,
            },
            max_items: s.max_items,
            ignore_concealed: s.ignore_concealed,
            ignore_transient: s.ignore_transient,
            detect_sensitive: s.detect_sensitive,
            unprotected_sensitive_ttl_minutes: s.unprotected_sensitive_ttl_minutes,
            auto_lock_minutes: s.auto_lock_minutes,
            excluded_apps: s.excluded_apps,
            max_image_mb: s.max_image_mb,
            shortcut: s.shortcut.into(),
            paste_directly: s.paste_directly,
            paste_plain_text: s.paste_plain_text,
            launch_at_login: s.launch_at_login,
            sync: SyncSettings {
                provider: match s.sync.provider {
                    settings::SyncProvider::None => SyncProvider::None,
                    settings::SyncProvider::ICloud => SyncProvider::ICloud,
                    settings::SyncProvider::WebDav => SyncProvider::WebDav,
                    settings::SyncProvider::Folder => SyncProvider::Folder,
                },
                webdav_url: s.sync.webdav_url,
                webdav_username: s.sync.webdav_username,
                folder_path: s.sync.folder_path,
                sync_images: s.sync.sync_images,
                sync_sensitive: s.sync.sync_sensitive,
                interval_minutes: s.sync.interval_minutes,
            },
        }
    }
}

impl From<Settings> for settings::Settings {
    fn from(s: Settings) -> Self {
        Self {
            capture_enabled: s.capture_enabled,
            retention: match s.retention {
                Retention::Day => settings::Retention::Day,
                Retention::Week => settings::Retention::Week,
                Retention::Month => settings::Retention::Month,
                Retention::ThreeMonths => settings::Retention::ThreeMonths,
                Retention::Year => settings::Retention::Year,
                Retention::Forever => settings::Retention::Forever,
            },
            max_items: s.max_items,
            ignore_concealed: s.ignore_concealed,
            ignore_transient: s.ignore_transient,
            detect_sensitive: s.detect_sensitive,
            unprotected_sensitive_ttl_minutes: s.unprotected_sensitive_ttl_minutes,
            auto_lock_minutes: s.auto_lock_minutes,
            excluded_apps: s.excluded_apps,
            max_image_mb: s.max_image_mb,
            shortcut: s.shortcut.into(),
            paste_directly: s.paste_directly,
            paste_plain_text: s.paste_plain_text,
            launch_at_login: s.launch_at_login,
            sync: settings::SyncSettings {
                provider: match s.sync.provider {
                    SyncProvider::None => settings::SyncProvider::None,
                    SyncProvider::ICloud => settings::SyncProvider::ICloud,
                    SyncProvider::WebDav => settings::SyncProvider::WebDav,
                    SyncProvider::Folder => settings::SyncProvider::Folder,
                },
                webdav_url: s.sync.webdav_url.map(|u| u.trim().to_owned()).filter(|u| !u.is_empty()),
                webdav_username: s.sync.webdav_username.map(|u| u.trim().to_owned()).filter(|u| !u.is_empty()),
                folder_path: s.sync.folder_path.filter(|p| !p.trim().is_empty()),
                sync_images: s.sync.sync_images,
                sync_sensitive: s.sync.sync_sensitive,
                interval_minutes: s.sync.interval_minutes.max(1),
            },
        }
    }
}

impl From<settings::Shortcut> for Shortcut {
    fn from(s: settings::Shortcut) -> Self {
        Self { key: s.key, primary: s.primary, shift: s.shift, alt: s.alt, control: s.control, meta: s.meta }
    }
}

impl From<Shortcut> for settings::Shortcut {
    fn from(s: Shortcut) -> Self {
        Self { key: s.key, primary: s.primary, shift: s.shift, alt: s.alt, control: s.control, meta: s.meta }
    }
}

// ---------------------------------------------------------------------------
// Sync
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RemoteState {
    /// Nothing synced yet: ask the user to *create* a sync passphrase.
    Empty,
    /// Another device set up sync: ask for the *existing* passphrase.
    Initialized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SyncPhase {
    Disabled,
    Idle,
    Syncing,
    NeedsPassphrase,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncStatus {
    pub phase: SyncPhase,
    pub last_success_at: Option<i64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncReport {
    pub pulled: u32,
    pub pushed: u32,
    pub skipped: bool,
    pub unreadable: u32,
}
