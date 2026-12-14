//! The engine: the single entry point platform shells talk to (through `copiera-api`).
//!
//! Thread-safety: every method takes `&self`; the engine is shared as `Arc<Engine>` and may be
//! called from any thread. Internally one SQLite connection is guarded by a mutex — queries
//! take well under a millisecond, so contention is not a concern for a clipboard manager.
//! Slow work (Argon2, network) never runs while the database lock is held.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use uuid::Uuid;

use crate::blobs::BlobDir;
use crate::classify::{self, preview_text};
use crate::clock::{Clock, DAY, MINUTE, Millis};
use crate::crypto::{self, KdfParams};
use crate::error::{Error, Invalid, Result};
use crate::model::*;
use crate::secrets::SecretStore;
use crate::sensitive::{self, Detection};
use crate::settings::Settings;
use crate::snippet::{self, Expansion, ExpansionContext};
use crate::store::{Purged, Store};
use crate::sync::hlc::Hlc;
use crate::vault::{self, Lockout, Session, VaultHeader};

/// Largest text item accepted (bigger copies are usually logs or accidental selections).
pub const MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;
/// Tombstones are kept this long so deletions reach devices that sync rarely.
const TOMBSTONE_TTL: Millis = 90 * DAY;

pub(crate) mod meta_keys {
    pub const DEVICE_ID: &str = "device_id";
    pub const SETTINGS: &str = "settings";
    pub const VAULT_HEADER: &str = "vault.header";
    pub const VAULT_VERSION: &str = "vault.version";
    pub const VAULT_DIRTY: &str = "vault.dirty";
    pub const VAULT_DEVICE_WRAPPED: &str = "vault.device_wrapped";
    pub const VAULT_LOCKOUT: &str = "vault.lockout";
    pub const LAST_BLOB_SWEEP: &str = "maintenance.last_blob_sweep";
}
use meta_keys as mk;

#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Directory holding `copiera.sqlite` and `blobs/`. On iOS this is the App Group
    /// container so the share extension and App Intents can write to the same history.
    pub data_dir: PathBuf,
    pub kdf: KdfParams,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultState {
    NotSetUp,
    Locked,
    Unlocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultStatus {
    pub state: VaultState,
    pub device_unlock_enabled: bool,
    pub retry_after_secs: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnippetDraft {
    /// `None` creates a new snippet.
    pub id: Option<String>,
    pub title: String,
    pub body: String,
    pub keyword: Option<String>,
    pub folder: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MaintenanceReport {
    pub purged: u32,
    pub vault_auto_locked: bool,
}

pub struct Engine {
    pub(crate) store: Mutex<Store>,
    pub(crate) vault: Mutex<Option<Session>>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) secrets: Arc<dyn SecretStore>,
    pub(crate) blobs: BlobDir,
    pub(crate) device_id: String,
    pub(crate) hlc: Mutex<Hlc>,
    pub(crate) kdf: KdfParams,
    settings: RwLock<Settings>,
    pub(crate) sync_lock: Mutex<()>,
}

impl Engine {
    pub fn open(config: EngineConfig, clock: Arc<dyn Clock>, secrets: Arc<dyn SecretStore>) -> Result<Self> {
        std::fs::create_dir_all(&config.data_dir)?;
        let store = Store::open(&config.data_dir.join("copiera.sqlite"))?;
        let device_id = match store.meta_get(mk::DEVICE_ID)? {
            Some(id) => id,
            None => {
                let id = Uuid::new_v4().simple().to_string();
                store.meta_set(mk::DEVICE_ID, &id)?;
                id
            }
        };
        let settings = match store.meta_get(mk::SETTINGS)? {
            Some(json) => serde_json::from_str(&json).unwrap_or_default(),
            None => Settings::default(),
        };
        Ok(Self {
            store: Mutex::new(store),
            vault: Mutex::new(None),
            hlc: Mutex::new(Hlc::new(device_id.clone())),
            clock,
            secrets,
            blobs: BlobDir::new(config.data_dir.join("blobs"))?,
            device_id,
            kdf: config.kdf,
            settings: RwLock::new(settings),
            sync_lock: Mutex::new(()),
        })
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub(crate) fn db(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn session(&self) -> MutexGuard<'_, Option<Session>> {
        self.vault.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn next_version(&self) -> String {
        let now = self.clock.now();
        self.hlc.lock().unwrap_or_else(|e| e.into_inner()).tick(now)
    }

    // -----------------------------------------------------------------------
    // Settings
    // -----------------------------------------------------------------------

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn update_settings(&self, new: Settings) -> Result<()> {
        if !new.shortcut.has_modifier() || new.shortcut.key.is_empty() {
            return Err(Error::InvalidInput(Invalid::Shortcut));
        }
        self.db().meta_set(mk::SETTINGS, &serde_json::to_string(&new)?)?;
        *self.settings.write().unwrap_or_else(|e| e.into_inner()) = new;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Capture
    // -----------------------------------------------------------------------

    pub fn capture(&self, mut input: CaptureInput) -> Result<CaptureOutcome> {
        let settings = self.settings();
        if !settings.capture_enabled {
            return Ok(CaptureOutcome::Ignored(IgnoreReason::Paused));
        }
        if let Some(app) = &input.source_app_id {
            if settings.excluded_apps.iter().any(|a| a.eq_ignore_ascii_case(app)) {
                return Ok(CaptureOutcome::Ignored(IgnoreReason::ExcludedApp));
            }
        }
        if input.concealed && settings.ignore_concealed {
            return Ok(CaptureOutcome::Ignored(IgnoreReason::Concealed));
        }
        if input.transient && settings.ignore_transient {
            return Ok(CaptureOutcome::Ignored(IgnoreReason::Transient));
        }

        input.text = input.text.map(|t| t.trim_end_matches('\0').to_owned()).filter(|t| !t.trim().is_empty());
        input.files.retain(|f| !f.trim().is_empty());
        if input.text.is_some() {
            // Rich copies (spreadsheets, slides) often add a rendered bitmap; the text is what matters.
            input.image = None;
        }
        input.image = input.image.filter(|i| !i.png.is_empty());
        if input.text.is_none() && input.image.is_none() && input.files.is_empty() {
            return Ok(CaptureOutcome::Ignored(IgnoreReason::Empty));
        }
        if input.text.as_ref().is_some_and(|t| t.len() > MAX_TEXT_BYTES)
            || input.image.as_ref().is_some_and(|i| i.png.len() as u64 > u64::from(settings.max_image_mb) * 1024 * 1024)
        {
            return Ok(CaptureOutcome::Ignored(IgnoreReason::TooLarge));
        }

        let category = classify::classify(&input);
        let detection: Option<Detection> = if input.concealed {
            Some(Detection { kind: SensitiveKind::Concealed, hint: None })
        } else if settings.detect_sensitive {
            input.text.as_deref().and_then(sensitive::detect)
        } else {
            None
        };
        let image = input.image.as_ref().map(|img| ImageRef {
            hash: crypto::sha256_hex(&[&img.png]),
            width: img.width,
            height: img.height,
            byte_size: img.png.len() as u64,
        });
        let content_hash = detection.is_none().then(|| {
            let files = input.files.join("\n");
            let image_hash = image.as_ref().map(|i| i.hash.as_str()).unwrap_or_default();
            crypto::sha256_hex(&[
                input.text.as_deref().unwrap_or_default().as_bytes(),
                files.as_bytes(),
                image_hash.as_bytes(),
            ])
        });
        let now = self.clock.now();

        let store = self.db();
        if let Some(hash) = &content_hash {
            if let Some(mut existing) = store.find_live_by_hash(hash)? {
                existing.last_used_at = now;
                existing.use_count = existing.use_count.saturating_add(1);
                if input.html.is_some() {
                    existing.html = input.html;
                }
                if input.source_app_id.is_some() {
                    existing.source_app_id = input.source_app_id;
                    existing.source_app_name = input.source_app_name;
                }
                existing.version = self.next_version();
                store.upsert_clip(&existing, true)?;
                return Ok(CaptureOutcome::Bumped(existing));
            }
        }

        if let (Some(img_ref), Some(img)) = (&image, &input.image) {
            self.blobs.write(&img_ref.hash, &img.png, img.thumbnail_png.as_deref())?;
            store.register_blob(&img_ref.hash, img_ref.byte_size, false)?;
        }

        let id = Uuid::now_v7().to_string();
        let mut clip = Clip {
            id,
            category,
            created_at: now,
            last_used_at: now,
            use_count: 1,
            pinned: false,
            title: None,
            text: input.text,
            html: input.html,
            preview: String::new(),
            sensitive: None,
            sensitive_hint: None,
            sealed: None,
            image,
            files: input.files,
            source_app_id: input.source_app_id,
            source_app_name: input.source_app_name,
            content_hash,
            version: self.next_version(),
            deleted: false,
        };
        clip.preview = default_preview(&clip);
        if let Some(det) = detection {
            protect(&mut clip, det.kind, det.hint, vault_public_key(&store)?.as_ref())?;
        }
        store.upsert_clip(&clip, true)?;
        let purged =
            if settings.max_items > 0 { store.purge_beyond_count(settings.max_items)? } else { Purged::default() };
        self.cleanup_blobs(&store, &purged.image_hashes);
        Ok(CaptureOutcome::Saved(clip))
    }

    // -----------------------------------------------------------------------
    // Queries & item actions
    // -----------------------------------------------------------------------

    pub fn query(&self, q: &HistoryQuery) -> Result<Vec<Clip>> {
        self.db().query(q)
    }

    pub fn counts(&self) -> Result<CategoryCount> {
        self.db().counts()
    }

    pub fn get(&self, id: &str) -> Result<Clip> {
        self.db().get_clip(id)?.filter(|c| !c.deleted).ok_or_else(|| Error::NotFound(id.into()))
    }

    pub fn image_path(&self, hash: &str) -> PathBuf {
        self.blobs.image_path(hash)
    }

    pub fn thumbnail_path(&self, hash: &str) -> Option<PathBuf> {
        let p = self.blobs.thumbnail_path(hash);
        p.exists().then_some(p)
    }

    /// Full content for pasting/copying. Requires an unlocked vault for encrypted items.
    pub fn payload(&self, id: &str) -> Result<ClipPayload> {
        let clip = self.get(id)?;
        self.open_payload(&clip)
    }

    fn open_payload(&self, clip: &Clip) -> Result<ClipPayload> {
        let Some(sealed) = &clip.sealed else {
            return Ok(ClipPayload { text: clip.text.clone(), html: clip.html.clone() });
        };
        let mut session = self.session();
        let s = session.as_mut().ok_or(Error::VaultLocked)?;
        s.last_activity = self.clock.now();
        let plain = crypto::open_sealed(&s.secret, sealed, clip.id.as_bytes())?;
        Ok(serde_json::from_slice(&plain)?)
    }

    /// Moves an item to the top after the user pasted it from Copiera.
    pub fn mark_used(&self, id: &str) -> Result<()> {
        let store = self.db();
        let mut clip = store.get_clip(id)?.filter(|c| !c.deleted).ok_or_else(|| Error::NotFound(id.into()))?;
        clip.last_used_at = self.clock.now();
        clip.use_count = clip.use_count.saturating_add(1);
        clip.version = self.next_version();
        store.upsert_clip(&clip, true)
    }

    pub fn set_pinned(&self, id: &str, pinned: bool) -> Result<()> {
        self.modify(id, |c| {
            c.pinned = pinned;
            Ok(())
        })
    }

    pub fn set_title(&self, id: &str, title: Option<String>) -> Result<()> {
        let title = title.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
        self.modify(id, |c| {
            c.title = title;
            Ok(())
        })
    }

    fn modify(&self, id: &str, f: impl FnOnce(&mut Clip) -> Result<()>) -> Result<()> {
        let store = self.db();
        let mut clip = store.get_clip(id)?.filter(|c| !c.deleted).ok_or_else(|| Error::NotFound(id.into()))?;
        f(&mut clip)?;
        clip.version = self.next_version();
        store.upsert_clip(&clip, true)
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let store = self.db();
        let version = self.next_version();
        if let Some(hash) = store.tombstone_clip(id, &version, self.clock.now(), true)? {
            self.cleanup_blobs(&store, &[hash]);
        }
        Ok(())
    }

    /// Deletes all history (synced as deletions). Pinned items are kept unless asked.
    pub fn clear_history(&self, include_pinned: bool) -> Result<u32> {
        let mut store = self.db();
        let now = self.clock.now();
        let hashes = store.transaction(|s| {
            let mut hashes = Vec::new();
            let ids = s.live_clip_ids(include_pinned)?;
            for id in &ids {
                if let Some(h) = s.tombstone_clip(id, &self.next_version(), now, true)? {
                    hashes.push(h);
                }
            }
            Ok((ids.len() as u32, hashes))
        })?;
        self.cleanup_blobs(&store, &hashes.1);
        Ok(hashes.0)
    }

    /// Marks/unmarks an item as sensitive. Unmarking an encrypted item needs the vault unlocked.
    pub fn set_sensitive(&self, id: &str, sensitive: bool) -> Result<Clip> {
        let clip = self.get(id)?;
        if sensitive == clip.sensitive.is_some() {
            return Ok(clip);
        }
        if sensitive {
            if clip.text.is_none() {
                return Err(Error::InvalidInput(Invalid::NotText));
            }
            let store = self.db();
            let mut clip = clip;
            protect(&mut clip, SensitiveKind::UserMarked, None, vault_public_key(&store)?.as_ref())?;
            clip.version = self.next_version();
            store.upsert_clip(&clip, true)?;
            return Ok(clip);
        }
        let payload = self.open_payload(&clip)?;
        let store = self.db();
        let mut clip = clip;
        clip.text = payload.text;
        clip.html = payload.html;
        clip.sealed = None;
        clip.sensitive = None;
        clip.sensitive_hint = None;
        clip.category = clip.text.as_deref().map(classify::classify_text).unwrap_or(clip.category);
        clip.preview = default_preview(&clip);
        let hash = crypto::sha256_hex(&[
            clip.text.as_deref().unwrap_or_default().as_bytes(),
            clip.files.join("\n").as_bytes(),
            clip.image.as_ref().map(|i| i.hash.as_str()).unwrap_or_default().as_bytes(),
        ]);
        if let Some(dup) = store.find_live_by_hash(&hash)? {
            store.tombstone_clip(&dup.id, &self.next_version(), self.clock.now(), true)?;
        }
        clip.content_hash = Some(hash);
        clip.version = self.next_version();
        store.upsert_clip(&clip, true)?;
        Ok(clip)
    }

    fn cleanup_blobs(&self, store: &Store, hashes: &[String]) {
        for h in hashes {
            if !store.image_in_use(h).unwrap_or(true) {
                self.blobs.remove(h);
                let _ = store.forget_blob(h);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Vault
    // -----------------------------------------------------------------------

    pub fn vault_status(&self) -> Result<VaultStatus> {
        let store = self.db();
        let header = store.meta_get(mk::VAULT_HEADER)?;
        let lockout = load_lockout(&store)?;
        let device = store.meta_get(mk::VAULT_DEVICE_WRAPPED)?.is_some();
        drop(store);
        let state = match (header, self.session().is_some()) {
            (None, _) => VaultState::NotSetUp,
            (Some(_), true) => VaultState::Unlocked,
            (Some(_), false) => VaultState::Locked,
        };
        Ok(VaultStatus {
            state,
            device_unlock_enabled: device && state != VaultState::NotSetUp,
            retry_after_secs: lockout.retry_after_secs(self.clock.now()),
        })
    }

    /// Creates the vault and encrypts every sensitive item captured so far.
    pub fn vault_setup(&self, passcode: &str) -> Result<()> {
        if self.db().meta_get(mk::VAULT_HEADER)?.is_some() {
            return Err(Error::InvalidInput(Invalid::VaultAlreadySetUp));
        }
        let (header, secret) = vault::create(passcode, self.kdf)?; // slow: outside the DB lock
        let public = header.public_key()?;
        let mut store = self.db();
        store.transaction(|s| {
            self.save_vault_header(s, Some(&header), true)?;
            for mut clip in s.plain_sensitive_clips()? {
                let kind = clip.sensitive.unwrap_or(SensitiveKind::UserMarked);
                let hint = clip.sensitive_hint.take();
                protect(&mut clip, kind, hint, Some(&public))?;
                clip.version = self.next_version();
                s.upsert_clip(&clip, true)?;
            }
            Ok(())
        })?;
        drop(store);
        *self.session() = Some(Session { secret, last_activity: self.clock.now() });
        Ok(())
    }

    pub fn vault_unlock(&self, passcode: &str) -> Result<()> {
        let secret = self.verify_passcode(passcode)?;
        *self.session() = Some(Session { secret, last_activity: self.clock.now() });
        Ok(())
    }

    fn verify_passcode(&self, passcode: &str) -> Result<crypto::SecretKey> {
        let header = self.vault_header()?.ok_or(Error::VaultNotSetUp)?;
        let now = self.clock.now();
        let retry = load_lockout(&self.db())?.retry_after_secs(now);
        if retry > 0 {
            return Err(Error::RateLimited { retry_after_secs: retry });
        }
        match vault::unwrap(&header, passcode) {
            Ok(secret) => {
                self.db().meta_delete(mk::VAULT_LOCKOUT)?;
                Ok(secret)
            }
            Err(Error::Crypto) => {
                let store = self.db();
                let mut lockout = load_lockout(&store)?;
                lockout.failures += 1;
                lockout.last_failure_at = now;
                store.meta_set(mk::VAULT_LOCKOUT, &serde_json::to_string(&lockout)?)?;
                Err(Error::WrongPasscode { retry_after_secs: lockout.retry_after_secs(now) })
            }
            Err(e) => Err(e),
        }
    }

    pub fn vault_lock(&self) {
        *self.session() = None;
    }

    pub fn vault_change_passcode(&self, current: &str, new: &str) -> Result<()> {
        vault::validate_passcode(new)?;
        let secret = self.verify_passcode(current)?;
        let header = vault::wrap(&secret, new, self.kdf)?;
        self.save_vault_header(&self.db(), Some(&header), true)?;
        *self.session() = Some(Session { secret, last_activity: self.clock.now() });
        Ok(())
    }

    /// Forgotten passcode: removes the vault and every encrypted item (on all synced devices).
    pub fn vault_reset(&self) -> Result<u32> {
        self.vault_lock();
        let mut store = self.db();
        let now = self.clock.now();
        store.transaction(|s| {
            let sealed: Vec<String> = s
                .live_clip_ids(true)?
                .into_iter()
                .filter(|id| s.get_clip(id).ok().flatten().is_some_and(|c| c.sealed.is_some()))
                .collect();
            for id in &sealed {
                s.tombstone_clip(id, &self.next_version(), now, true)?;
            }
            s.delete_sealed_clips()?; // tombstones have no payload; this catches stragglers
            self.save_vault_header(s, None, true)?;
            s.meta_delete(mk::VAULT_DEVICE_WRAPPED)?;
            s.meta_delete(mk::VAULT_LOCKOUT)?;
            Ok(sealed.len() as u32)
        })
    }

    /// Returns a random device key the platform must store behind biometrics.
    pub fn vault_enable_device_unlock(&self) -> Result<Vec<u8>> {
        let session = self.session();
        let s = session.as_ref().ok_or(Error::VaultLocked)?;
        let device_key = crypto::random_key();
        let wrapped = vault::wrap_for_device(&s.secret, device_key.as_ref())?;
        drop(session);
        self.db().meta_set(mk::VAULT_DEVICE_WRAPPED, &B64.encode(wrapped))?;
        Ok(device_key.to_vec())
    }

    pub fn vault_disable_device_unlock(&self) -> Result<()> {
        self.db().meta_delete(mk::VAULT_DEVICE_WRAPPED)
    }

    pub fn vault_unlock_with_device_key(&self, device_key: &[u8]) -> Result<()> {
        let header = self.vault_header()?.ok_or(Error::VaultNotSetUp)?;
        let wrapped = self.db().meta_get(mk::VAULT_DEVICE_WRAPPED)?.ok_or(Error::VaultLocked)?;
        let wrapped = B64.decode(wrapped).map_err(|_| Error::Crypto)?;
        let secret = vault::unwrap_for_device(&wrapped, device_key)?;
        if crypto::KeyPair::public_from_secret(&secret) != header.public_key()? {
            // The passcode was reset on another device; this device key is stale.
            self.db().meta_delete(mk::VAULT_DEVICE_WRAPPED)?;
            return Err(Error::Crypto);
        }
        *self.session() = Some(Session { secret, last_activity: self.clock.now() });
        Ok(())
    }

    pub(crate) fn vault_header(&self) -> Result<Option<VaultHeader>> {
        load_vault_header(&self.db())
    }

    pub(crate) fn save_vault_header(&self, store: &Store, header: Option<&VaultHeader>, dirty: bool) -> Result<()> {
        match header {
            Some(h) => store.meta_set(mk::VAULT_HEADER, &serde_json::to_string(h)?)?,
            None => store.meta_delete(mk::VAULT_HEADER)?,
        }
        store.meta_set(mk::VAULT_VERSION, &self.next_version())?;
        if dirty {
            store.meta_set(mk::VAULT_DIRTY, "1")?;
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Snippets
    // -----------------------------------------------------------------------

    pub fn list_snippets(&self, search: Option<&str>) -> Result<Vec<Snippet>> {
        self.db().list_snippets(search)
    }

    pub fn get_snippet(&self, id: &str) -> Result<Snippet> {
        self.db().get_snippet(id)?.filter(|s| !s.deleted).ok_or_else(|| Error::NotFound(id.into()))
    }

    pub fn snippet_by_keyword(&self, keyword: &str) -> Result<Option<Snippet>> {
        self.db().find_snippet_by_keyword(keyword.trim())
    }

    pub fn save_snippet(&self, draft: SnippetDraft) -> Result<Snippet> {
        if draft.body.is_empty() {
            return Err(Error::InvalidInput(Invalid::EmptySnippet));
        }
        let keyword = draft.keyword.map(|k| k.trim().to_owned()).filter(|k| !k.is_empty());
        if keyword.as_ref().is_some_and(|k| k.chars().any(char::is_whitespace)) {
            return Err(Error::InvalidInput(Invalid::KeywordHasSpaces));
        }
        let title = match draft.title.trim() {
            "" => {
                draft.body.lines().find(|l| !l.trim().is_empty()).unwrap_or("Snippet").trim().chars().take(60).collect()
            }
            t => t.to_owned(),
        };
        let store = self.db();
        if let Some(k) = &keyword {
            if let Some(other) = store.find_snippet_by_keyword(k)? {
                if Some(&other.id) != draft.id.as_ref() {
                    return Err(Error::InvalidInput(Invalid::KeywordTaken {
                        keyword: k.clone(),
                        snippet: other.title,
                    }));
                }
            }
        }
        let now = self.clock.now();
        let existing = match &draft.id {
            Some(id) => Some(store.get_snippet(id)?.filter(|s| !s.deleted).ok_or_else(|| Error::NotFound(id.clone()))?),
            None => None,
        };
        let snippet = Snippet {
            id: existing.as_ref().map(|s| s.id.clone()).unwrap_or_else(|| Uuid::now_v7().to_string()),
            title,
            body: draft.body,
            keyword,
            folder: draft.folder.map(|f| f.trim().to_owned()).filter(|f| !f.is_empty()),
            created_at: existing.as_ref().map_or(now, |s| s.created_at),
            updated_at: now,
            use_count: existing.as_ref().map_or(0, |s| s.use_count),
            version: self.next_version(),
            deleted: false,
        };
        store.upsert_snippet(&snippet, true)?;
        Ok(snippet)
    }

    pub fn delete_snippet(&self, id: &str) -> Result<()> {
        let store = self.db();
        let mut s = store.get_snippet(id)?.ok_or_else(|| Error::NotFound(id.into()))?;
        s.deleted = true;
        s.body.clear();
        s.keyword = None;
        s.updated_at = self.clock.now();
        s.version = self.next_version();
        store.upsert_snippet(&s, true)
    }

    pub fn expand_snippet(&self, id: &str, ctx: &ExpansionContext) -> Result<Expansion> {
        let s = self.get_snippet(id)?;
        Ok(snippet::expand(&s.body, ctx))
    }

    /// "Save as snippet" from a history card.
    pub fn snippet_from_clip(&self, clip_id: &str) -> Result<Snippet> {
        let clip = self.get(clip_id)?;
        let text = self.open_payload(&clip)?.text.ok_or_else(|| Error::InvalidInput(Invalid::NotText))?;
        self.save_snippet(SnippetDraft {
            id: None,
            title: clip.title.unwrap_or_default(),
            body: text,
            keyword: None,
            folder: None,
        })
    }

    // -----------------------------------------------------------------------
    // Maintenance
    // -----------------------------------------------------------------------

    /// Applies retention, expires unprotected sensitive items and auto-locks the vault.
    /// Platforms call it on launch, when the panel opens and from a periodic timer/job.
    pub fn run_maintenance(&self) -> Result<MaintenanceReport> {
        let settings = self.settings();
        let now = self.clock.now();
        let mut report = MaintenanceReport::default();

        if settings.auto_lock_minutes > 0 {
            let mut session = self.session();
            if session.as_ref().is_some_and(|s| now - s.last_activity > i64::from(settings.auto_lock_minutes) * MINUTE)
            {
                *session = None;
                report.vault_auto_locked = true;
            }
        }

        let store = self.db();
        let mut hashes = Vec::new();
        let mut absorb = |p: Purged| {
            report.purged += p.count;
            hashes.extend(p.image_hashes);
        };
        if let Some(d) = settings.retention.duration() {
            absorb(store.purge_unpinned_before(now - d)?);
        }
        if store.meta_get(mk::VAULT_HEADER)?.is_none() {
            let ttl = i64::from(settings.unprotected_sensitive_ttl_minutes) * MINUTE;
            absorb(store.purge_plain_sensitive_before(now - ttl)?);
        }
        if settings.max_items > 0 {
            absorb(store.purge_beyond_count(settings.max_items)?);
        }
        store.forget_tombstones_before(now - TOMBSTONE_TTL)?;
        self.cleanup_blobs(&store, &hashes);

        let last_sweep: Millis = store.meta_get(mk::LAST_BLOB_SWEEP)?.and_then(|v| v.parse().ok()).unwrap_or(0);
        if now - last_sweep > DAY {
            for hash in self.blobs.list().unwrap_or_default() {
                if !store.image_in_use(&hash)? {
                    self.blobs.remove(&hash);
                    store.forget_blob(&hash)?;
                }
            }
            store.meta_set(mk::LAST_BLOB_SWEEP, &now.to_string())?;
        }
        Ok(report)
    }
}

pub(crate) fn load_vault_header(store: &Store) -> Result<Option<VaultHeader>> {
    match store.meta_get(mk::VAULT_HEADER)? {
        Some(json) => Ok(Some(serde_json::from_str(&json)?)),
        None => Ok(None),
    }
}

fn vault_public_key(store: &Store) -> Result<Option<[u8; crypto::KEY_LEN]>> {
    load_vault_header(store)?.map(|h| h.public_key()).transpose()
}

fn load_lockout(store: &Store) -> Result<Lockout> {
    Ok(store.meta_get(mk::VAULT_LOCKOUT)?.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
}

fn default_preview(clip: &Clip) -> String {
    if let Some(t) = &clip.text {
        return preview_text(t);
    }
    if !clip.files.is_empty() {
        return clip.files.iter().take(20).map(|f| file_display_name(f)).collect::<Vec<_>>().join("\n");
    }
    String::new()
}

/// `file:///Users/me/My%20Doc.pdf` → `My Doc.pdf`.
pub fn file_display_name(uri: &str) -> String {
    let path = url::Url::parse(uri)
        .ok()
        .and_then(|u| u.path_segments().and_then(|mut s| s.next_back().map(str::to_owned)))
        .unwrap_or_else(|| uri.rsplit(['/', '\\']).next().unwrap_or(uri).to_owned());
    percent_decode(&path)
}

pub(crate) fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(h << 4 | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Masks the clip and, when a vault exists, replaces plaintext by a sealed payload.
fn protect(
    clip: &mut Clip,
    kind: SensitiveKind,
    hint: Option<String>,
    public_key: Option<&[u8; crypto::KEY_LEN]>,
) -> Result<()> {
    let chars = clip.text.as_deref().map_or(0, |t| t.chars().count());
    clip.sensitive = Some(kind);
    clip.sensitive_hint = hint.or_else(|| (chars > 0).then(|| sensitive::length_hint(chars)));
    clip.preview = if chars > 0 { sensitive::masked_preview(chars) } else { clip.preview.clone() };
    clip.content_hash = None;
    if let Some(pk) = public_key {
        if clip.text.is_some() || clip.html.is_some() {
            let payload = ClipPayload { text: clip.text.take(), html: clip.html.take() };
            let plain = zeroize::Zeroizing::new(serde_json::to_vec(&payload)?);
            clip.sealed = Some(crypto::seal(pk, &plain, clip.id.as_bytes())?);
        }
    }
    Ok(())
}
