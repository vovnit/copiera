//! End-to-end encrypted sync over "dumb" storage (WebDAV, iCloud, a shared folder).
//!
//! Layout under the provider root (everything except the manifest is encrypted):
//!
//! ```text
//! manifest.json                    KDF salt + key check (no secrets)
//! devices/<device-id>/<seq>.seg    append-only change log of one device
//! blobs/<sha256>                   image payloads, content addressed
//! ```
//!
//! * **No write conflicts on the server**: a device only ever writes inside its own folder.
//! * **Merging**: each segment carries full record states with HLC versions; applying them
//!   is idempotent last-writer-wins, so order and duplicates do not matter.
//! * **Compaction**: a device periodically rewrites the records it authored into fresh
//!   segments and deletes its older ones, keeping the remote size bounded.
//! * **Privacy**: segments and blobs are XChaCha20-Poly1305 encrypted with a key derived from
//!   the sync passphrase; the server sees only opaque files. Sensitive items are additionally
//!   sealed by the vault, so a sync passphrase alone does not reveal them.

pub mod folder;
pub mod hlc;
pub mod memory;
#[cfg(feature = "webdav")]
pub mod webdav;

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::clock::Millis;
use crate::crypto::{self, KEY_LEN, KdfParams, SecretKey};
use crate::engine::{Engine, load_vault_header, meta_keys as mk};
use crate::error::{Error, Result};
use crate::model::{Clip, Snippet};
use crate::secrets::keys;
use crate::settings::SyncProvider;
use crate::store::Store;
use crate::vault::VaultHeader;

const MANIFEST: &str = "manifest.json";
const MANIFEST_AAD: &[u8] = b"copiera/manifest/v1";
const CHECK_PLAINTEXT: &[u8] = b"copiera-sync-check";
const SEGMENT_FORMAT: u32 = 1;
const BATCH: u32 = 500;
const COMPACT_AFTER_SEGMENTS: usize = 64;
pub const MIN_SYNC_PASSPHRASE_CHARS: usize = 8;

const META_SEQ: &str = "sync.seq";
const META_MANIFEST_ID: &str = "sync.manifest_id";
const META_LAST_SUCCESS: &str = "sync.last_success";

/// Minimal file-store contract a sync provider must implement. Paths use `/` separators and
/// are relative to the provider's Copiera root. Implemented in Rust for WebDAV and folders, and
/// natively (Swift) for iCloud.
pub trait Transport: Send + Sync {
    /// Names of the entries (files or folders) directly inside `dir`. Missing dir → empty.
    fn list(&self, dir: &str) -> Result<Vec<String>>;
    /// File contents, or `None` if it does not exist.
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>>;
    /// Creates or replaces a file, creating parent folders as needed.
    fn write(&self, path: &str, data: &[u8]) -> Result<()>;
    /// Deletes a file; deleting a missing file is not an error.
    fn delete(&self, path: &str) -> Result<()>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Manifest {
    format: u32,
    id: String,
    created_at: Millis,
    kdf: KdfParams,
    salt: String,
    check: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Segment {
    format: u32,
    device: String,
    seq: u64,
    records: Vec<Record>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Record {
    Clip(Clip),
    Snippet(Snippet),
    Vault { version: String, header: Option<VaultHeader> },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub pulled: u32,
    pub pushed: u32,
    /// Another sync was already running; nothing was done.
    pub skipped: bool,
    /// Segments that could not be decrypted or parsed (corrupted or foreign files).
    pub unreadable: u32,
    pub finished_at: Millis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteState {
    /// Nothing there yet: this device will create the sync space (asks for a new passphrase).
    Empty,
    /// Another device already set up sync (asks for the existing passphrase).
    Initialized,
}

fn is_device_id(s: &str) -> bool {
    (16..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn segment_path(device: &str, seq: u64) -> String {
    format!("devices/{device}/{seq:012}.seg")
}

fn parse_seq(name: &str) -> Option<u64> {
    name.strip_suffix(".seg")?.parse().ok()
}

impl Engine {
    /// Builds the transport for the configured provider. `platform` is the natively
    /// implemented transport (iCloud), if the shell has one.
    pub fn sync_transport(&self, platform: Option<Arc<dyn Transport>>) -> Result<Arc<dyn Transport>> {
        let sync = self.settings().sync;
        match sync.provider {
            SyncProvider::None => Err(Error::SyncNotConfigured),
            SyncProvider::ICloud => platform.ok_or(Error::SyncNotConfigured),
            SyncProvider::Folder => {
                let path = sync.folder_path.ok_or(Error::SyncNotConfigured)?;
                Ok(Arc::new(folder::FolderTransport::new(path.into())))
            }
            #[cfg(feature = "webdav")]
            SyncProvider::WebDav => {
                let url = sync.webdav_url.ok_or(Error::SyncNotConfigured)?;
                let user = sync.webdav_username.unwrap_or_default();
                let password = self
                    .secrets
                    .get(keys::WEBDAV_PASSWORD)?
                    .map(|p| String::from_utf8_lossy(&p).into_owned())
                    .unwrap_or_default();
                Ok(Arc::new(webdav::WebDavTransport::new(&url, &user, &password)?))
            }
            #[cfg(not(feature = "webdav"))]
            SyncProvider::WebDav => Err(Error::SyncNotConfigured),
        }
    }

    pub fn sync_remote_state(&self, t: &dyn Transport) -> Result<RemoteState> {
        Ok(if t.read(MANIFEST)?.is_some() { RemoteState::Initialized } else { RemoteState::Empty })
    }

    /// Stores the WebDAV password in the platform secret store.
    pub fn sync_set_webdav_password(&self, password: &str) -> Result<()> {
        self.secrets.set(keys::WEBDAV_PASSWORD, password.as_bytes())
    }

    pub fn sync_has_key(&self) -> Result<bool> {
        Ok(self.secrets.get(keys::SYNC_KEY)?.is_some())
    }

    /// Creates the sync space (first device) or joins it (other devices).
    pub fn sync_set_passphrase(&self, t: &dyn Transport, passphrase: &str) -> Result<()> {
        let manifest = match t.read(MANIFEST)? {
            Some(bytes) => serde_json::from_slice::<Manifest>(&bytes)?,
            None => {
                if passphrase.chars().count() < MIN_SYNC_PASSPHRASE_CHARS {
                    return Err(Error::WeakPasscode(format!("use at least {MIN_SYNC_PASSPHRASE_CHARS} characters")));
                }
                let salt = crypto::random_bytes::<16>();
                let key = crypto::derive_key(passphrase.as_bytes(), &salt, self.kdf)?;
                let m = Manifest {
                    format: 1,
                    id: uuid::Uuid::new_v4().simple().to_string(),
                    created_at: self.clock.now(),
                    kdf: self.kdf,
                    salt: B64.encode(salt),
                    check: B64.encode(crypto::encrypt(&key, CHECK_PLAINTEXT, MANIFEST_AAD)?),
                };
                t.write(MANIFEST, &serde_json::to_vec_pretty(&m)?)?;
                m
            }
        };
        let salt = B64.decode(&manifest.salt).map_err(|_| Error::Crypto)?;
        let key = crypto::derive_key(passphrase.as_bytes(), &salt, manifest.kdf)?;
        if !check_key(&manifest, &key) {
            return Err(Error::WrongSyncPassphrase);
        }
        self.secrets.set(keys::SYNC_KEY, key.as_ref())?;
        let store = self.db();
        if store.meta_get(META_MANIFEST_ID)?.as_deref() != Some(&manifest.id) {
            // New or different sync space: upload everything again, download everything.
            store.reset_sync_state()?;
            if store.meta_get(mk::VAULT_VERSION)?.is_some() {
                store.meta_set(mk::VAULT_DIRTY, "1")?;
            }
            store.meta_set(META_MANIFEST_ID, &manifest.id)?;
        }
        Ok(())
    }

    /// Forgets the sync key on this device. Remote data is left untouched.
    pub fn sync_disconnect(&self) -> Result<()> {
        self.secrets.delete(keys::SYNC_KEY)?;
        self.secrets.delete(keys::WEBDAV_PASSWORD)?;
        let store = self.db();
        store.reset_sync_state()?;
        store.meta_delete(META_MANIFEST_ID)?;
        Ok(())
    }

    pub fn sync_last_success(&self) -> Result<Option<Millis>> {
        Ok(self.db().meta_get(META_LAST_SUCCESS)?.and_then(|v| v.parse().ok()))
    }

    /// One full sync round: pull other devices' segments, push local changes, compact.
    pub fn sync(&self, t: &dyn Transport) -> Result<SyncReport> {
        let Ok(_guard) = self.sync_lock.try_lock() else {
            return Ok(SyncReport { skipped: true, ..Default::default() });
        };
        let key = self.sync_key(t)?;
        let mut report = SyncReport::default();
        self.pull(t, &key, &mut report)?;
        self.push(t, &key, &mut report)?;
        self.compact(t, &key)?;
        report.finished_at = self.clock.now();
        self.db().meta_set(META_LAST_SUCCESS, &report.finished_at.to_string())?;
        Ok(report)
    }

    fn sync_key(&self, t: &dyn Transport) -> Result<SecretKey> {
        let manifest: Manifest = match t.read(MANIFEST)? {
            Some(bytes) => serde_json::from_slice(&bytes)?,
            None => return Err(Error::SyncPassphraseRequired),
        };
        let stored = self.secrets.get(keys::SYNC_KEY)?.ok_or(Error::SyncPassphraseRequired)?;
        let key: [u8; KEY_LEN] = stored.as_slice().try_into().map_err(|_| Error::SyncPassphraseRequired)?;
        let key = Zeroizing::new(key);
        if !check_key(&manifest, &key) {
            // Remote space was recreated with another passphrase.
            self.secrets.delete(keys::SYNC_KEY)?;
            return Err(Error::SyncPassphraseRequired);
        }
        let store = self.db();
        if store.meta_get(META_MANIFEST_ID)?.as_deref() != Some(&manifest.id) {
            store.reset_sync_state()?;
            store.meta_set(META_MANIFEST_ID, &manifest.id)?;
        }
        Ok(key)
    }

    // -----------------------------------------------------------------------
    // Pull
    // -----------------------------------------------------------------------

    fn pull(&self, t: &dyn Transport, key: &SecretKey, report: &mut SyncReport) -> Result<()> {
        for device in t.list("devices")? {
            let device = device.trim_end_matches('/').to_owned();
            if device == self.device_id || !is_device_id(&device) {
                continue;
            }
            let cursor = self.db().sync_cursor(&device)?;
            let mut seqs: Vec<u64> = t
                .list(&format!("devices/{device}"))?
                .iter()
                .filter_map(|n| parse_seq(n))
                .filter(|&s| s > cursor)
                .collect();
            seqs.sort_unstable();
            for seq in seqs {
                let path = segment_path(&device, seq);
                let Some(bytes) = t.read(&path)? else { continue }; // compacted away meanwhile
                let segment = crypto::decrypt(key, &bytes, path.as_bytes())
                    .ok()
                    .and_then(|plain| serde_json::from_slice::<Segment>(&plain).ok())
                    .filter(|s| s.format <= SEGMENT_FORMAT);
                match segment {
                    Some(segment) => {
                        self.download_blobs(t, key, &segment)?;
                        report.pulled += self.apply_segment(segment)?;
                    }
                    None => report.unreadable += 1,
                }
                self.db().set_sync_cursor(&device, seq)?;
            }
        }
        Ok(())
    }

    fn download_blobs(&self, t: &dyn Transport, key: &SecretKey, segment: &Segment) -> Result<()> {
        for record in &segment.records {
            let Record::Clip(clip) = record else { continue };
            let Some(img) = clip.image.as_ref().filter(|_| !clip.deleted) else { continue };
            if !is_hash(&img.hash) || self.blobs.exists(&img.hash) {
                continue;
            }
            let path = format!("blobs/{}", img.hash);
            let Some(enc) = t.read(&path)? else { continue };
            let Ok(png) = crypto::decrypt(key, &enc, img.hash.as_bytes()) else { continue };
            if crypto::sha256_hex(&[&png]) == img.hash {
                self.blobs.write(&img.hash, &png, None)?;
                self.db().register_blob(&img.hash, png.len() as u64, true)?;
            }
        }
        Ok(())
    }

    fn apply_segment(&self, segment: Segment) -> Result<u32> {
        let retention_cutoff = self.settings().retention.duration().map(|d| self.clock.now() - d);
        let mut store = self.db();
        store.transaction(|s| {
            let mut applied = 0;
            for record in segment.records {
                let changed = match record {
                    Record::Clip(c) => self.merge_clip(s, c, retention_cutoff)?,
                    Record::Snippet(sn) => self.merge_snippet(s, sn)?,
                    Record::Vault { version, header } => self.merge_vault(s, version, header)?,
                };
                applied += u32::from(changed);
            }
            Ok(applied)
        })
    }

    fn observe(&self, version: &str) {
        self.hlc.lock().unwrap_or_else(|e| e.into_inner()).observe(version);
    }

    fn merge_clip(&self, s: &Store, mut remote: Clip, retention_cutoff: Option<Millis>) -> Result<bool> {
        self.observe(&remote.version);
        let local = s.get_clip(&remote.id)?;
        if local.as_ref().is_some_and(|l| l.version >= remote.version) {
            return Ok(false);
        }
        if remote.deleted {
            if local.is_some() {
                if let Some(h) = s.tombstone_clip(&remote.id, &remote.version, remote.last_used_at, false)? {
                    if !s.image_in_use(&h)? {
                        self.blobs.remove(&h);
                    }
                }
            } else {
                s.upsert_clip(&remote, false)?; // remember the deletion
            }
            return Ok(true);
        }
        if local.is_none() && !remote.pinned && retention_cutoff.is_some_and(|c| remote.last_used_at < c) {
            return Ok(false); // older than this device keeps
        }
        // The same content captured on two devices: keep the smaller id everywhere.
        if let Some(hash) = remote.content_hash.clone() {
            if let Some(mut dup) = s.find_live_by_hash(&hash)?.filter(|d| d.id != remote.id) {
                let now = self.clock.now();
                if remote.id < dup.id {
                    remote.last_used_at = remote.last_used_at.max(dup.last_used_at);
                    remote.use_count = remote.use_count.max(dup.use_count);
                    remote.pinned |= dup.pinned;
                    s.tombstone_clip(&dup.id, &self.next_version(), now, true)?;
                } else {
                    dup.last_used_at = dup.last_used_at.max(remote.last_used_at);
                    dup.use_count = dup.use_count.max(remote.use_count);
                    dup.pinned |= remote.pinned;
                    dup.version = self.next_version();
                    s.upsert_clip(&dup, true)?;
                    let tomb = Clip {
                        deleted: true,
                        content_hash: None,
                        text: None,
                        html: None,
                        sealed: None,
                        image: None,
                        ..remote
                    };
                    s.upsert_clip(&tomb, false)?;
                    return Ok(true);
                }
            }
        }
        s.upsert_clip(&remote, false)?;
        if let Some(img) = &remote.image {
            s.register_blob(&img.hash, img.byte_size, true)?;
        }
        Ok(true)
    }

    fn merge_snippet(&self, s: &Store, mut remote: Snippet) -> Result<bool> {
        self.observe(&remote.version);
        if s.get_snippet(&remote.id)?.is_some_and(|l| l.version >= remote.version) {
            return Ok(false);
        }
        if let Some(k) = &remote.keyword {
            if s.find_snippet_by_keyword(k)?.is_some_and(|o| o.id != remote.id) {
                remote.keyword = None; // keyword taken locally; keep the snippet, drop the alias
            }
        }
        s.upsert_snippet(&remote, false)?;
        Ok(true)
    }

    fn merge_vault(&self, s: &Store, version: String, header: Option<VaultHeader>) -> Result<bool> {
        self.observe(&version);
        if s.meta_get(mk::VAULT_VERSION)?.is_some_and(|local| local >= version) {
            return Ok(false);
        }
        let local = load_vault_header(s)?;
        let key_changed = local.as_ref().map(|h| &h.public_key) != header.as_ref().map(|h| &h.public_key);
        match &header {
            Some(h) => s.meta_set(mk::VAULT_HEADER, &serde_json::to_string(h)?)?,
            None => s.meta_delete(mk::VAULT_HEADER)?,
        }
        s.meta_set(mk::VAULT_VERSION, &version)?;
        s.meta_delete(mk::VAULT_DIRTY)?;
        if key_changed {
            s.meta_delete(mk::VAULT_DEVICE_WRAPPED)?;
            *self.vault.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        Ok(true)
    }

    // -----------------------------------------------------------------------
    // Push
    // -----------------------------------------------------------------------

    fn push(&self, t: &dyn Transport, key: &SecretKey, report: &mut SyncReport) -> Result<()> {
        let mut first = true;
        loop {
            let (clips, snippets, vault) = {
                let s = self.db();
                let clips = s.dirty_clips(BATCH)?;
                let snippets = if first { s.dirty_snippets()? } else { Vec::new() };
                let vault = match s.meta_get(mk::VAULT_VERSION)? {
                    Some(v) if first && s.meta_get(mk::VAULT_DIRTY)?.is_some() => Some((v, load_vault_header(&s)?)),
                    _ => None,
                };
                (clips, snippets, vault)
            };
            first = false;
            let full_batch = clips.len() as u32 == BATCH;
            let (upload, skip): (Vec<Clip>, Vec<Clip>) = clips.into_iter().partition(|c| self.should_sync(c));
            for c in &upload {
                self.upload_blob(t, key, c)?;
            }
            let mut records: Vec<Record> = Vec::with_capacity(upload.len() + snippets.len() + 1);
            if let Some((version, header)) = vault.clone() {
                records.push(Record::Vault { version, header });
            }
            let clip_marks: Vec<(String, String)> =
                upload.iter().chain(skip.iter()).map(|c| (c.id.clone(), c.version.clone())).collect();
            let snippet_marks: Vec<(String, String)> =
                snippets.iter().map(|s| (s.id.clone(), s.version.clone())).collect();
            records.extend(upload.into_iter().map(Record::Clip));
            records.extend(snippets.into_iter().map(Record::Snippet));
            if !records.is_empty() {
                report.pushed += records.len() as u32;
                self.write_segment(t, key, records)?;
            }
            let s = self.db();
            for (id, v) in clip_marks {
                s.mark_clip_clean(&id, &v)?;
            }
            for (id, v) in snippet_marks {
                s.mark_snippet_clean(&id, &v)?;
            }
            if let Some((version, _)) = vault {
                if s.meta_get(mk::VAULT_VERSION)?.unwrap_or_default() == version {
                    s.meta_delete(mk::VAULT_DIRTY)?;
                }
            }
            if !full_batch {
                return Ok(());
            }
        }
    }

    fn should_sync(&self, c: &Clip) -> bool {
        let settings = self.settings().sync;
        (settings.sync_images || c.image.is_none()) && (settings.sync_sensitive || c.sensitive.is_none())
    }

    fn upload_blob(&self, t: &dyn Transport, key: &SecretKey, c: &Clip) -> Result<()> {
        let Some(img) = c.image.as_ref().filter(|_| !c.deleted) else { return Ok(()) };
        if self.db().blob_uploaded(&img.hash)? || !self.blobs.exists(&img.hash) {
            return Ok(());
        }
        let png = self.blobs.read(&img.hash)?;
        t.write(&format!("blobs/{}", img.hash), &crypto::encrypt(key, &png, img.hash.as_bytes())?)?;
        self.db().register_blob(&img.hash, img.byte_size, true)
    }

    fn write_segment(&self, t: &dyn Transport, key: &SecretKey, records: Vec<Record>) -> Result<u64> {
        let seq = self.db().meta_get(META_SEQ)?.and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) + 1;
        let path = segment_path(&self.device_id, seq);
        let segment = Segment { format: SEGMENT_FORMAT, device: self.device_id.clone(), seq, records };
        let plain = Zeroizing::new(serde_json::to_vec(&segment)?);
        t.write(&path, &crypto::encrypt(key, &plain, path.as_bytes())?)?;
        self.db().meta_set(META_SEQ, &seq.to_string())?;
        Ok(seq)
    }

    // -----------------------------------------------------------------------
    // Compaction
    // -----------------------------------------------------------------------

    fn compact(&self, t: &dyn Transport, key: &SecretKey) -> Result<()> {
        let dir = format!("devices/{}", self.device_id);
        let mut existing: Vec<u64> = t.list(&dir)?.iter().filter_map(|n| parse_seq(n)).collect();
        if existing.len() <= COMPACT_AFTER_SEGMENTS {
            return Ok(());
        }
        existing.sort_unstable();
        let (clips, snippets, vault) = {
            let s = self.db();
            let vault_version = s.meta_get(mk::VAULT_VERSION)?;
            let vault = match vault_version {
                Some(v) if hlc::node_of(&v) == Some(&self.device_id) => Some((v, load_vault_header(&s)?)),
                _ => None,
            };
            (s.clips_authored_by(&self.device_id)?, s.snippets_authored_by(&self.device_id)?, vault)
        };
        let mut records: Vec<Record> = Vec::new();
        if let Some((version, header)) = vault {
            records.push(Record::Vault { version, header });
        }
        records.extend(clips.into_iter().filter(|c| self.should_sync(c)).map(Record::Clip));
        records.extend(snippets.into_iter().map(Record::Snippet));
        while !records.is_empty() {
            let rest = records.split_off(records.len().min(2 * BATCH as usize));
            let chunk = std::mem::replace(&mut records, rest);
            self.write_segment(t, key, chunk)?;
        }
        for seq in existing {
            t.delete(&segment_path(&self.device_id, seq))?;
        }
        Ok(())
    }
}

fn check_key(m: &Manifest, key: &[u8; KEY_LEN]) -> bool {
    B64.decode(&m.check)
        .ok()
        .and_then(|c| crypto::decrypt(key, &c, MANIFEST_AAD).ok())
        .is_some_and(|p| p.as_slice() == CHECK_PLAINTEXT)
}
