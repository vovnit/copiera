//! Exercises the exact surface the Swift/Kotlin/C# bindings expose.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use copiera_api::*;
use copiera_core::clock::ManualClock;
use copiera_core::crypto::KdfParams;

#[derive(Default)]
struct Keychain(Mutex<HashMap<String, Vec<u8>>>);

impl SecretStore for Keychain {
    fn get(&self, key: String) -> Option<Vec<u8>> {
        self.0.lock().unwrap().get(&key).cloned()
    }
    fn set(&self, key: String, value: Vec<u8>) -> bool {
        self.0.lock().unwrap().insert(key, value);
        true
    }
    fn delete(&self, key: String) {
        self.0.lock().unwrap().remove(&key);
    }
}

#[derive(Default)]
struct Observer {
    history: AtomicU32,
    vault: AtomicU32,
}

impl EngineObserver for Observer {
    fn history_changed(&self) {
        self.history.fetch_add(1, Ordering::SeqCst);
    }
    fn vault_changed(&self, _status: VaultStatus) {
        self.vault.fetch_add(1, Ordering::SeqCst);
    }
    fn sync_changed(&self, _status: SyncStatus) {}
}

/// In-memory stand-in for the Swift iCloud transport.
#[derive(Default)]
struct FakeICloud(Mutex<HashMap<String, Vec<u8>>>);

impl SyncTransport for FakeICloud {
    fn list(&self, dir: String) -> Result<Vec<String>, TransportError> {
        let prefix = format!("{dir}/");
        let mut names: Vec<String> = self
            .0
            .lock()
            .unwrap()
            .keys()
            .filter_map(|k| k.strip_prefix(&prefix).map(|r| r.split('/').next().unwrap().to_owned()))
            .collect();
        names.sort();
        names.dedup();
        Ok(names)
    }
    fn read(&self, path: String) -> Result<Option<Vec<u8>>, TransportError> {
        Ok(self.0.lock().unwrap().get(&path).cloned())
    }
    fn write(&self, path: String, data: Vec<u8>) -> Result<(), TransportError> {
        self.0.lock().unwrap().insert(path, data);
        Ok(())
    }
    fn delete(&self, path: String) -> Result<(), TransportError> {
        self.0.lock().unwrap().remove(&path);
        Ok(())
    }
}

fn engine(dir: &tempfile::TempDir, keychain: Arc<Keychain>) -> Arc<CopieraEngine> {
    CopieraEngine::with_clock(
        EngineConfig { data_dir: dir.path().to_string_lossy().into_owned(), platform: Platform::Apple },
        keychain,
        Arc::new(ManualClock::new(1_797_170_709_000)),
        KdfParams::insecure_for_tests(),
    )
    .unwrap()
}

fn text(t: &str) -> CaptureRequest {
    CaptureRequest { text: Some(t.into()), source_app_name: Some("Safari".into()), ..Default::default() }
}

#[test]
fn cards_pages_and_filters() {
    let dir = tempfile::tempdir().unwrap();
    let e = engine(&dir, Arc::default());
    let observer = Arc::new(Observer::default());
    e.set_observer(Some(observer.clone()));

    for i in 0..7 {
        e.capture(text(&format!("note {i}"))).unwrap();
    }
    let CaptureResult::Saved { card } = e.capture(text("#ff8800")).unwrap() else { panic!() };
    assert_eq!(card.category, Category::Color);
    assert_eq!(card.color_hex.as_deref(), Some("#FF8800"));
    let CaptureResult::Saved { card } = e.capture(text("https://www.github.com/x")).unwrap() else { panic!() };
    assert_eq!(card.link_host.as_deref(), Some("github.com"));
    assert_eq!(observer.history.load(Ordering::SeqCst), 9);

    let first = e.history(HistoryQuery { limit: 5, ..Default::default() }).unwrap();
    assert_eq!(first.cards.len(), 5);
    let second = e.history(HistoryQuery { limit: 5, after: first.next.clone(), ..Default::default() }).unwrap();
    assert_eq!(second.cards.len(), 4);
    assert!(second.next.is_none());

    let colors = e.history(HistoryQuery { categories: vec![Category::Color], ..Default::default() }).unwrap();
    assert_eq!(colors.cards.len(), 1);
    let counts = e.filter_counts().unwrap();
    assert_eq!(counts.total, 9);
    assert!(counts.categories.contains(&CategoryCount { category: Category::Text, count: 7 }));
}

#[test]
fn locked_content_and_vault_flow() {
    let dir = tempfile::tempdir().unwrap();
    let e = engine(&dir, Arc::default());
    e.vault_setup("correct horse".into()).unwrap();
    let CaptureResult::Saved { card } = e.capture(text("5555 5555 5555 4444")).unwrap() else { panic!() };
    assert!(card.locked);
    assert_eq!(card.sensitive, Some(SensitiveKind::PaymentCard));
    assert_eq!(card.sensitive_hint.as_deref(), Some("•••• 4444"));
    e.vault_lock();
    assert_eq!(e.content(card.id.clone()), Err(CopieraError::VaultLocked));
    assert!(matches!(e.vault_unlock("nope nope".into()), Err(CopieraError::WrongPasscode { .. })));
    let key = {
        e.vault_unlock("correct horse".into()).unwrap();
        e.vault_enable_device_unlock().unwrap()
    };
    e.vault_lock();
    e.vault_unlock_with_device_key(key).unwrap();
    let content = e.content(card.id).unwrap();
    assert_eq!(content.text.as_deref(), Some("5555 5555 5555 4444"));
    assert!(content.sensitive);
    assert_eq!(e.vault_unlock_with_device_key(vec![0; 32]), Err(CopieraError::DeviceKeyInvalid));
}

#[test]
fn settings_and_shortcuts() {
    let dir = tempfile::tempdir().unwrap();
    let e = engine(&dir, Arc::default());
    let mut s = e.settings();
    assert_eq!(s, default_settings());
    assert_eq!(e.shortcut_label(s.shortcut.clone()), "⇧⌘V");
    s.retention = Retention::Week;
    s.shortcut = parse_shortcut("Alt+Primary+V".into()).unwrap();
    e.update_settings(s.clone()).unwrap();
    assert_eq!(e.settings(), s);
    assert_eq!(e.shortcut_label(s.shortcut.clone()), "⌥⌘V");
    assert_eq!(shortcut_accelerator(s.shortcut.clone()), "Primary+Alt+V");
    s.shortcut.primary = false;
    s.shortcut.alt = false;
    assert!(matches!(e.update_settings(s), Err(CopieraError::InvalidInput { problem: InputProblem::Shortcut })));
}

#[test]
fn icloud_style_platform_transport_syncs_two_devices() {
    let cloud = Arc::new(FakeICloud::default());
    let keychain = Arc::new(Keychain::default()); // shared, like iCloud Keychain
    let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = engine(&da, keychain.clone());
    let b = engine(&db, keychain);
    for e in [&a, &b] {
        let mut s = e.settings();
        s.sync.provider = SyncProvider::ICloud;
        e.update_settings(s).unwrap();
        e.set_platform_transport(Some(cloud.clone()));
    }
    assert_eq!(a.sync_now(), Err(CopieraError::SyncPassphraseRequired));
    assert_eq!(a.sync_status().phase, SyncPhase::NeedsPassphrase);
    assert_eq!(a.sync_remote_state().unwrap(), RemoteState::Empty);
    a.sync_set_passphrase("icloud keychain passphrase".into()).unwrap();
    a.capture(text("from the Mac")).unwrap();
    a.sync_now().unwrap();
    // B already has the key through the shared (iCloud) keychain: no passphrase prompt.
    assert!(b.sync_has_passphrase().unwrap());
    let report = b.sync_now().unwrap();
    assert_eq!(report.pulled, 1);
    assert_eq!(b.history(HistoryQuery::default()).unwrap().cards[0].preview, "from the Mac");
    assert!(b.sync_status().last_success_at.is_some());
}

#[test]
fn snippets_through_api() {
    let dir = tempfile::tempdir().unwrap();
    let e = engine(&dir, Arc::default());
    let s = e
        .save_snippet(SnippetDraft {
            title: "Greeting".into(),
            body: "Bonjour {{clipboard}}!".into(),
            ..Default::default()
        })
        .unwrap();
    let x = e.expand_snippet(s.id, Some("Vova".into()), 0, 0).unwrap();
    assert_eq!(x.text, "Bonjour Vova!");
}
