//! Multi-device sync scenarios over the in-memory and folder transports.

use std::sync::Arc;

use copiera_core::clock::{DAY, ManualClock};
use copiera_core::crypto::KdfParams;
use copiera_core::model::*;
use copiera_core::secrets::MemorySecretStore;
use copiera_core::sync::folder::FolderTransport;
use copiera_core::sync::memory::MemoryTransport;
use copiera_core::sync::{RemoteState, Transport};
use copiera_core::{Engine, EngineConfig, Error, SnippetDraft, VaultState};

const T0: i64 = 1_797_170_709_000;

struct Device {
    engine: Engine,
    clock: Arc<ManualClock>,
    _dir: tempfile::TempDir,
}

fn device(start: i64) -> Device {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(start));
    let engine = Engine::open(
        EngineConfig { data_dir: dir.path().to_path_buf(), kdf: KdfParams::insecure_for_tests() },
        clock.clone(),
        Arc::new(MemorySecretStore::default()),
    )
    .unwrap();
    Device { engine, clock, _dir: dir }
}

fn capture(d: &Device, t: &str) -> Clip {
    d.clock.advance(1000);
    match d.engine.capture(CaptureInput { text: Some(t.into()), ..Default::default() }).unwrap() {
        CaptureOutcome::Saved(c) | CaptureOutcome::Bumped(c) => c,
        o => panic!("{o:?}"),
    }
}

fn texts(d: &Device) -> Vec<String> {
    d.engine
        .query(&HistoryQuery { limit: 1000, ..Default::default() })
        .unwrap()
        .into_iter()
        .map(|c| c.text.unwrap_or(c.preview))
        .collect()
}

fn pair(remote: &dyn Transport) -> (Device, Device) {
    let a = device(T0);
    let b = device(T0 + 50); // slightly skewed clocks
    assert_eq!(a.engine.sync_remote_state(remote).unwrap(), RemoteState::Empty);
    a.engine.sync_set_passphrase(remote, "a long passphrase").unwrap();
    assert_eq!(b.engine.sync_remote_state(remote).unwrap(), RemoteState::Initialized);
    assert!(matches!(b.engine.sync(remote), Err(Error::SyncPassphraseRequired)));
    assert!(matches!(b.engine.sync_set_passphrase(remote, "wrong passphrase"), Err(Error::WrongSyncPassphrase)));
    b.engine.sync_set_passphrase(remote, "a long passphrase").unwrap();
    (a, b)
}

#[test]
fn two_devices_converge() {
    let remote = MemoryTransport::default();
    let (a, b) = pair(&remote);

    capture(&a, "from A 1");
    capture(&a, "from A 2");
    capture(&b, "from B");
    a.engine.sync(&remote).unwrap();
    let report = b.engine.sync(&remote).unwrap();
    assert_eq!(report.pulled, 2);
    a.engine.sync(&remote).unwrap();
    assert_eq!(texts(&a), texts(&b));
    assert_eq!(texts(&a).len(), 3);

    // Nothing on the server is readable.
    for path in remote.paths().into_iter().filter(|p| p.ends_with(".seg")) {
        let bytes = remote.read(&path).unwrap().unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("from A"), "{path} leaks plaintext");
    }
}

#[test]
fn edits_deletes_and_pins_propagate_last_writer_wins() {
    let remote = MemoryTransport::default();
    let (a, b) = pair(&remote);
    let x = capture(&a, "shared item");
    let y = capture(&a, "to delete");
    a.engine.sync(&remote).unwrap();
    b.engine.sync(&remote).unwrap();

    // Concurrent edits: B pins later than A renames → both fields are whole-record LWW,
    // so the later write (B) wins entirely.
    a.clock.advance(10);
    a.engine.set_title(&x.id, Some("A title".into())).unwrap();
    b.clock.advance(5_000);
    b.engine.set_pinned(&x.id, true).unwrap();
    b.engine.delete(&y.id).unwrap();
    a.engine.sync(&remote).unwrap();
    b.engine.sync(&remote).unwrap();
    a.engine.sync(&remote).unwrap();

    let xa = a.engine.get(&x.id).unwrap();
    let xb = b.engine.get(&x.id).unwrap();
    assert_eq!(xa, xb);
    assert!(xa.pinned);
    assert!(a.engine.get(&y.id).is_err(), "deletion propagated");
}

#[test]
fn same_content_on_two_devices_is_merged() {
    let remote = MemoryTransport::default();
    let (a, b) = pair(&remote);
    capture(&a, "npm install");
    capture(&b, "npm install");
    a.engine.sync(&remote).unwrap();
    b.engine.sync(&remote).unwrap();
    a.engine.sync(&remote).unwrap();
    assert_eq!(texts(&a), vec!["npm install"]);
    assert_eq!(texts(&b), vec!["npm install"]);
    let ia = a.engine.query(&HistoryQuery { limit: 10, ..Default::default() }).unwrap();
    let ib = b.engine.query(&HistoryQuery { limit: 10, ..Default::default() }).unwrap();
    assert_eq!(ia[0].id, ib[0].id, "both devices keep the same survivor");
}

#[test]
fn vault_and_sensitive_items_sync_sealed() {
    let remote = MemoryTransport::default();
    let (a, b) = pair(&remote);
    a.engine.vault_setup("correct horse").unwrap();
    let card = capture(&a, "4242 4242 4242 4242");
    a.engine.sync(&remote).unwrap();
    b.engine.sync(&remote).unwrap();

    assert_eq!(b.engine.vault_status().unwrap().state, VaultState::Locked);
    let on_b = b.engine.get(&card.id).unwrap();
    assert!(on_b.sealed.is_some() && on_b.text.is_none());
    assert!(matches!(b.engine.payload(&card.id), Err(Error::VaultLocked)));
    b.engine.vault_unlock("correct horse").unwrap();
    assert_eq!(b.engine.payload(&card.id).unwrap().text.as_deref(), Some("4242 4242 4242 4242"));

    // B captures while locked; A can open it.
    b.engine.vault_lock();
    let token = capture(&b, "ghp_abcdefghijklmnopqrstuvwxyz0123456789");
    b.engine.sync(&remote).unwrap();
    a.engine.sync(&remote).unwrap();
    assert_eq!(a.engine.payload(&token.id).unwrap().text.as_deref(), Some("ghp_abcdefghijklmnopqrstuvwxyz0123456789"));
}

#[test]
fn snippets_sync() {
    let remote = MemoryTransport::default();
    let (a, b) = pair(&remote);
    let s = a
        .engine
        .save_snippet(SnippetDraft {
            title: "Address".into(),
            body: "1 rue X, Balma".into(),
            keyword: Some(";addr".into()),
            ..Default::default()
        })
        .unwrap();
    a.engine.sync(&remote).unwrap();
    b.engine.sync(&remote).unwrap();
    assert_eq!(b.engine.snippet_by_keyword(";addr").unwrap().unwrap().id, s.id);
    b.clock.advance(10_000);
    b.engine.delete_snippet(&s.id).unwrap();
    b.engine.sync(&remote).unwrap();
    a.engine.sync(&remote).unwrap();
    assert!(a.engine.list_snippets(None).unwrap().is_empty());
}

#[test]
fn images_sync_through_encrypted_blobs() {
    let remote = MemoryTransport::default();
    let (a, b) = pair(&remote);
    let png = b"\x89PNG fake image bytes".to_vec();
    let clip = match a
        .engine
        .capture(CaptureInput {
            image: Some(ImageInput { png: png.clone(), thumbnail_png: None, width: 1, height: 1 }),
            ..Default::default()
        })
        .unwrap()
    {
        CaptureOutcome::Saved(c) => c,
        o => panic!("{o:?}"),
    };
    a.engine.sync(&remote).unwrap();
    b.engine.sync(&remote).unwrap();
    let hash = clip.image.unwrap().hash;
    assert_eq!(std::fs::read(b.engine.image_path(&hash)).unwrap(), png);
    let blob = remote.read(&format!("blobs/{hash}")).unwrap().unwrap();
    assert!(!blob.windows(4).any(|w| w == b"fake"), "blob encrypted at rest");
}

#[test]
fn compaction_bounds_remote_segments() {
    let remote = MemoryTransport::default();
    let (a, b) = pair(&remote);
    for i in 0..80 {
        capture(&a, &format!("item {i}"));
        a.engine.sync(&remote).unwrap();
    }
    let segs = remote.list(&format!("devices/{}", a.engine.device_id())).unwrap();
    assert!(segs.len() <= 65, "compacted: {}", segs.len());
    b.engine.sync(&remote).unwrap();
    assert_eq!(texts(&b).len(), 80, "a new device still gets everything");
}

#[test]
fn retention_is_local_and_not_synced_as_deletion() {
    let remote = MemoryTransport::default();
    let (a, b) = pair(&remote);
    let mut s = b.engine.settings();
    s.retention = copiera_core::settings::Retention::Forever;
    b.engine.update_settings(s).unwrap();
    capture(&a, "old item");
    a.engine.sync(&remote).unwrap();
    b.engine.sync(&remote).unwrap();
    a.clock.advance(40 * DAY);
    b.clock.advance(40 * DAY);
    a.engine.run_maintenance().unwrap();
    assert!(texts(&a).is_empty());
    a.engine.sync(&remote).unwrap();
    b.engine.sync(&remote).unwrap();
    assert_eq!(texts(&b), vec!["old item"], "B keeps history forever");
}

#[test]
fn folder_transport_roundtrip() {
    let shared = tempfile::tempdir().unwrap();
    let remote = FolderTransport::new(shared.path().to_path_buf());
    let (a, b) = pair(&remote);
    capture(&a, "via folder");
    a.engine.sync(&remote).unwrap();
    b.engine.sync(&remote).unwrap();
    assert_eq!(texts(&b), vec!["via folder"]);
    assert!(shared.path().join("Copiera/manifest.json").exists());
    assert!(remote.read("../escape").is_err());
}

#[test]
fn disconnect_and_rejoin_reuploads() {
    let remote = MemoryTransport::default();
    let (a, b) = pair(&remote);
    capture(&a, "one");
    a.engine.sync(&remote).unwrap();
    a.engine.sync_disconnect().unwrap();
    assert!(matches!(a.engine.sync(&remote), Err(Error::SyncPassphraseRequired)));
    a.engine.sync_set_passphrase(&remote, "a long passphrase").unwrap();
    a.engine.sync(&remote).unwrap();
    b.engine.sync(&remote).unwrap();
    assert_eq!(texts(&b), vec!["one"]);
}
