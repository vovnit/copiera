//! Domain model: what a clipboard item and a snippet are.

use serde::{Deserialize, Serialize};

use crate::clock::Millis;

/// Card category, derived from content at capture time. Drives icons, previews and filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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

impl Category {
    pub const ALL: [Category; 8] = [
        Category::Text,
        Category::Link,
        Category::Code,
        Category::Color,
        Category::Email,
        Category::Phone,
        Category::Image,
        Category::File,
    ];

    /// Stable integer stored in the database. Never renumber.
    pub fn to_db(self) -> i64 {
        match self {
            Category::Text => 0,
            Category::Link => 1,
            Category::Code => 2,
            Category::Color => 3,
            Category::Email => 4,
            Category::Phone => 5,
            Category::Image => 6,
            Category::File => 7,
        }
    }

    pub fn from_db(v: i64) -> Category {
        match v {
            1 => Category::Link,
            2 => Category::Code,
            3 => Category::Color,
            4 => Category::Email,
            5 => Category::Phone,
            6 => Category::Image,
            7 => Category::File,
            _ => Category::Text,
        }
    }
}

/// Why an item is considered sensitive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SensitiveKind {
    /// The source app flagged the content (password managers, private browsing...).
    Concealed,
    /// Looks like a generated password.
    Password,
    PaymentCard,
    Iban,
    PrivateKey,
    ApiToken,
    Jwt,
    /// Credentials embedded in a URL or a `KEY=secret` assignment.
    Credentials,
    /// The user explicitly marked the item as sensitive.
    UserMarked,
}

impl SensitiveKind {
    pub fn to_db(self) -> i64 {
        match self {
            SensitiveKind::Concealed => 0,
            SensitiveKind::Password => 1,
            SensitiveKind::PaymentCard => 2,
            SensitiveKind::Iban => 3,
            SensitiveKind::PrivateKey => 4,
            SensitiveKind::ApiToken => 5,
            SensitiveKind::Jwt => 6,
            SensitiveKind::Credentials => 7,
            SensitiveKind::UserMarked => 8,
        }
    }

    pub fn from_db(v: i64) -> SensitiveKind {
        match v {
            0 => SensitiveKind::Concealed,
            1 => SensitiveKind::Password,
            2 => SensitiveKind::PaymentCard,
            3 => SensitiveKind::Iban,
            4 => SensitiveKind::PrivateKey,
            5 => SensitiveKind::ApiToken,
            6 => SensitiveKind::Jwt,
            7 => SensitiveKind::Credentials,
            _ => SensitiveKind::UserMarked,
        }
    }
}

/// Raw clipboard snapshot handed over by a platform shell.
#[derive(Debug, Clone, Default)]
pub struct CaptureInput {
    pub text: Option<String>,
    pub html: Option<String>,
    pub image: Option<ImageInput>,
    /// `file://` URIs (or content URIs on Android).
    pub files: Vec<String>,
    /// Bundle id / package name / executable name of the app that owned the clipboard.
    pub source_app_id: Option<String>,
    pub source_app_name: Option<String>,
    /// Source marked the content as secret (nspasteboard.org ConcealedType,
    /// Android EXTRA_IS_SENSITIVE, Windows ExcludeClipboardContentFromMonitorProcessing,
    /// KDE x-kde-passwordManagerHint).
    pub concealed: bool,
    /// Source marked the content as transient / auto-generated (nspasteboard.org).
    pub transient: bool,
}

#[derive(Debug, Clone)]
pub struct ImageInput {
    /// PNG-encoded image.
    pub png: Vec<u8>,
    /// Optional small PNG thumbnail produced natively by the platform.
    pub thumbnail_png: Option<Vec<u8>>,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageRef {
    /// SHA-256 (hex) of the PNG bytes; the blob file name.
    pub hash: String,
    pub width: u32,
    pub height: u32,
    pub byte_size: u64,
}

/// A stored history item. Also the sync wire format (serde), so a field added here is
/// synced automatically; keep new fields `#[serde(default)]` for older peers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: String,
    pub category: Category,
    pub created_at: Millis,
    pub last_used_at: Millis,
    pub use_count: u32,
    pub pinned: bool,
    pub title: Option<String>,
    /// Plain text. `None` for images/files and for encrypted items.
    pub text: Option<String>,
    pub html: Option<String>,
    /// Short display text; masked for sensitive items.
    pub preview: String,
    pub sensitive: Option<SensitiveKind>,
    /// Masking hint shown on the card, e.g. "•••• 4242" or "16 characters".
    pub sensitive_hint: Option<String>,
    /// Sealed payload (text + html) when the item is encrypted by the vault.
    #[serde(default, with = "b64_opt")]
    pub sealed: Option<Vec<u8>>,
    #[serde(default)]
    pub image: Option<ImageRef>,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub source_app_id: Option<String>,
    #[serde(default)]
    pub source_app_name: Option<String>,
    /// Content hash used for de-duplication; `None` for sensitive items (no hash leak).
    pub content_hash: Option<String>,
    /// Hybrid-logical-clock version for sync conflict resolution.
    pub version: String,
    pub deleted: bool,
}

impl Clip {
    pub fn is_encrypted(&self) -> bool {
        self.sealed.is_some()
    }
}

/// Plain content of an item, as needed for pasting.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ClipPayload {
    pub text: Option<String>,
    pub html: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    pub id: String,
    pub title: String,
    pub body: String,
    /// Optional abbreviation such as `;sig`, unique among snippets.
    pub keyword: Option<String>,
    pub folder: Option<String>,
    pub created_at: Millis,
    pub updated_at: Millis,
    pub use_count: u32,
    pub version: String,
    pub deleted: bool,
}

/// History query used by every view (panel, grid, search).
#[derive(Debug, Clone, Default)]
pub struct HistoryQuery {
    pub search: Option<String>,
    /// Empty = all categories.
    pub categories: Vec<Category>,
    pub pinned_only: bool,
    pub sensitive_only: bool,
    pub limit: u32,
    /// Keyset cursor from the previous page (`ClipCursor`), `None` for the first page.
    pub after: Option<ClipCursor>,
}

/// Keyset pagination cursor: (last_used_at, id) of the last item of the previous page.
/// History is always ordered by recency; "pinned" is a filter, not a sort key, so the
/// most recent item (the one users paste 80% of the time) is always first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipCursor {
    pub last_used_at: Millis,
    pub id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CategoryCount {
    pub total: u32,
    pub pinned: u32,
    pub sensitive: u32,
    pub per_category: Vec<(Category, u32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CaptureOutcome {
    Saved(Clip),
    /// Same content already existed; it was moved to the top.
    Bumped(Clip),
    Ignored(IgnoreReason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreReason {
    Empty,
    Paused,
    Concealed,
    Transient,
    ExcludedApp,
    TooLarge,
}

mod b64_opt {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(bytes) => s.serialize_some(&STANDARD.encode(bytes)),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        Option::<String>::deserialize(d)?.map(|s| STANDARD.decode(s).map_err(serde::de::Error::custom)).transpose()
    }
}
