# Sync

Copiera syncs history, snippets and the vault header between devices through storage the user
already has: **iCloud Drive** (Apple devices), **WebDAV** (Nextcloud, ownCloud, Synology, Koofr,
Fastmail Files, a self-hosted server…) or a **local/shared folder** (desktop only; works with
Syncthing, Dropbox, OneDrive or a network share). There is no Copiera server and no account.

Settings are per device and never synced.

## Goals

* **End-to-end encrypted** — the storage provider sees only opaque files.
* **Works on "dumb" storage** — needs only list, read, write and delete of whole files; no
  locking, no rename, no server logic. That is what lets one implementation cover WebDAV, iCloud
  Drive and folders.
* **No conflicts by construction** — devices never write the same file.
* **Cheap when idle** — a sync with nothing new is a couple of directory listings.

## Remote layout

```
<root>/
  manifest.json                    format, space id, KDF params + salt, key check value
  devices/<device-id>/<seq>.seg    encrypted, append-only change log of one device
  blobs/<sha256>                   encrypted image payloads, content addressed
```

`manifest.json` holds no secret: the salt and an encrypted known plaintext used to tell a wrong
passphrase from a corrupted file.

## Keys

```
sync passphrase ──Argon2id(manifest salt, 64 MiB, t=3)──▶ sync key (32 bytes)
```

* The **first device** creates the manifest and asks for a new passphrase (≥ 8 characters,
  entered twice). Other devices find the manifest and ask for the existing passphrase.
* The derived **sync key** is kept in the OS secret store, never the passphrase. On Apple
  platforms it is a synchronizable Keychain item, so further Apple devices join silently.
* Every segment and blob is encrypted with XChaCha20-Poly1305 under the sync key, with its remote
  path as associated data — a file moved or renamed on the server fails to decrypt instead of
  being misread.
* Sensitive items travel **already sealed by the vault**. Someone with the sync passphrase but
  not the passcode sees their masks, not their content. Users can also keep sensitive items or
  images off sync altogether.

## Records and versions

A segment is a batch of full record states:

* `Clip` — one history item (text/HTML inline, image by blob hash, or a tombstone);
* `Snippet`;
* `Vault` — the vault header (or its removal), so one passcode works everywhere.

Each record carries a version from a **hybrid logical clock** (`<ms>-<counter>-<device>`): wall
time that never goes backwards and is bumped past any version seen from other devices. Comparing
versions as strings orders them; the device id breaks ties. Merging is **last-writer-wins per
record**, which makes applying a segment idempotent and order-independent: re-reading a segment,
or reading two devices' segments in any order, converges to the same state.

Clock skew between devices only affects which of two *concurrent* edits of the same item wins;
it can't lose unrelated changes or make a device ignore newer data.

### Deletions

Deleting an item writes a tombstone (no content) with a new version. Tombstones are synced like
any record and forgotten locally after 90 days; a device that was offline longer re-sends what it
still has, which is the accepted trade-off for not keeping deletions forever.

### Duplicates

Copying the same text on two devices creates two items with the same content hash. When a device
sees this, it keeps the item with the smaller id, merges `last_used_at`, use count and pin into it,
and tombstones the other. Every device makes the same choice, so they converge without talking
to each other.

### Retention

Each device applies its own retention when receiving: an unpinned item older than what this
device keeps is not imported. Items expired locally are not deleted remotely — a phone keeping a
week doesn't wipe the desktop's year of history.

## A sync run

1. **Pull** — for each other device folder, list its segments newer than the cursor stored for
   that device, download, decrypt and merge them in sequence order, fetching any referenced image
   blobs. Unreadable segments are counted and skipped, never fatal.
2. **Push** — collect records changed locally since the last push, upload new image blobs, then
   write them as one or more segments (`seq + 1`, at most 500 records each).
3. **Compact** — once a device has more than 64 segments, it rewrites every record it authored
   into a few fresh segments and deletes the old ones. Remote size stays proportional to the data,
   not to the edit history. Readers that are mid-way simply find a segment gone and move on: the
   compacted copy has a higher sequence number and will be read next time.

Only one run happens at a time per device (`skipped` otherwise).

## When it runs

| Platform | Triggers |
|---|---|
| macOS | after captures (debounced), every *interval* minutes, on wake, on demand |
| iOS | on launch/foreground, `BGAppRefreshTask`, on demand |
| Android | WorkManager every 30 minutes with a network, on launch, on demand |
| Windows / Linux | after captures (debounced), every *interval* minutes, on resume, on demand |

## Transports

```rust
trait Transport {                       // crates/core/src/sync/mod.rs
    fn list(&self, dir: &str) -> Result<Vec<String>>;
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>>;
    fn write(&self, path: &str, data: &[u8]) -> Result<()>;
    fn delete(&self, path: &str) -> Result<()>;
}
```

| Transport | Where | Notes |
|---|---|---|
| WebDAV | core (`sync/webdav.rs`) | `PROPFIND` depth 1, `GET`, `PUT`, `DELETE`, `MKCOL` for missing folders; HTTPS via rustls with the platform's root certificates; basic auth (use an app password). |
| Folder | core (`sync/folder.rs`) | Writes to a temporary file and renames, so a syncing tool never uploads half a file. |
| iCloud Drive | Swift (`ICloudDriveTransport`) | The app's ubiquity container through `NSFileCoordinator`; triggers downloads of `.icloud` placeholders. |
| Memory | core, tests | Used by the multi-device integration tests. |

Adding a provider (S3, Dropbox API, Google Drive…) means implementing these four calls — in Rust
for all platforms, or natively behind the `SyncTransport` callback.

## Failure handling

* Network and server errors surface as `SyncStatus { phase: Error, last_error }`; nothing local
  changes, and the next run retries.
* A wrong passphrase is detected from the manifest's check value before anything is read.
* If the manifest is replaced (someone deleted the remote folder and another device started
  over), devices notice the new space id, reset their cursors and push everything again.
* Disconnecting removes the sync key from this device; local and remote data stay.

## Testing

`crates/core/tests/sync.rs` runs several engines with independent clocks against shared in-memory
and folder transports: two-way convergence; edits, deletions and pins resolved last-writer-wins;
the same content captured on two devices; the vault and sealed items crossing devices; snippets;
images through encrypted blobs; compaction bounding the remote size; local retention not
propagating as deletion; and disconnecting then rejoining. Unit tests in `sync/` cover the hybrid
logical clock and WebDAV response parsing.
