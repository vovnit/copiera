//! End-to-end behaviour of the engine as a platform shell sees it.

use std::sync::Arc;

use copiera_core::clock::{DAY, MINUTE, ManualClock};
use copiera_core::crypto::KdfParams;
use copiera_core::model::*;
use copiera_core::secrets::MemorySecretStore;
use copiera_core::settings::Retention;
use copiera_core::snippet::ExpansionContext;
use copiera_core::{Engine, EngineConfig, Error, SnippetDraft, VaultState};

const T0: i64 = 1_797_170_709_000;

struct Fixture {
    engine: Engine,
    clock: Arc<ManualClock>,
    _dir: tempfile::TempDir,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(T0));
    let engine = Engine::open(
        EngineConfig { data_dir: dir.path().to_path_buf(), kdf: KdfParams::insecure_for_tests() },
        clock.clone(),
        Arc::new(MemorySecretStore::default()),
    )
    .unwrap();
    Fixture { engine, clock, _dir: dir }
}

fn text(t: &str) -> CaptureInput {
    CaptureInput { text: Some(t.into()), source_app_id: Some("com.apple.Notes".into()), ..Default::default() }
}

fn saved(o: CaptureOutcome) -> Clip {
    match o {
        CaptureOutcome::Saved(c) | CaptureOutcome::Bumped(c) => c,
        other => panic!("expected a saved clip, got {other:?}"),
    }
}

fn all(e: &Engine) -> Vec<Clip> {
    e.query(&HistoryQuery { limit: 1000, ..Default::default() }).unwrap()
}

#[test]
fn capture_classifies_and_deduplicates() {
    let f = fixture();
    let a = saved(f.engine.capture(text("https://example.com/a")).unwrap());
    assert_eq!(a.category, Category::Link);
    f.clock.advance(1000);
    saved(f.engine.capture(text("hello")).unwrap());
    f.clock.advance(1000);
    let again = f.engine.capture(text("https://example.com/a")).unwrap();
    assert!(matches!(again, CaptureOutcome::Bumped(ref c) if c.id == a.id && c.use_count == 2));
    let items = all(&f.engine);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].id, a.id, "re-copied item moves to the top");
}

#[test]
fn ignores_concealed_excluded_empty_and_paused() {
    let f = fixture();
    let mut concealed = text("hunter2");
    concealed.concealed = true;
    assert_eq!(f.engine.capture(concealed).unwrap(), CaptureOutcome::Ignored(IgnoreReason::Concealed));
    let mut excluded = text("x");
    excluded.source_app_id = Some("com.1password.1password".into());
    assert_eq!(f.engine.capture(excluded).unwrap(), CaptureOutcome::Ignored(IgnoreReason::ExcludedApp));
    assert_eq!(f.engine.capture(text("   \n")).unwrap(), CaptureOutcome::Ignored(IgnoreReason::Empty));
    let mut s = f.engine.settings();
    s.capture_enabled = false;
    f.engine.update_settings(s).unwrap();
    assert_eq!(f.engine.capture(text("y")).unwrap(), CaptureOutcome::Ignored(IgnoreReason::Paused));
    assert!(all(&f.engine).is_empty());
}

#[test]
fn sensitive_items_are_masked_then_sealed_by_the_vault() {
    let f = fixture();
    let card = saved(f.engine.capture(text("4242 4242 4242 4242")).unwrap());
    assert_eq!(card.sensitive, Some(SensitiveKind::PaymentCard));
    assert!(card.preview.chars().all(|c| c == '•'));
    assert_eq!(card.sensitive_hint.as_deref(), Some("•••• 4242"));
    assert!(card.content_hash.is_none(), "no hash of secrets on disk");
    assert!(
        f.engine.query(&HistoryQuery { search: Some("4242".into()), limit: 10, ..Default::default() }).unwrap().len()
            == 1,
        "plaintext until the vault exists"
    );

    // Setting up the vault encrypts what was captured before.
    f.engine.vault_setup("correct horse").unwrap();
    let card = f.engine.get(&card.id).unwrap();
    assert!(card.text.is_none() && card.sealed.is_some());
    assert!(
        f.engine
            .query(&HistoryQuery { search: Some("4242".into()), limit: 10, ..Default::default() })
            .unwrap()
            .is_empty(),
        "encrypted items are not searchable"
    );
    assert_eq!(f.engine.payload(&card.id).unwrap().text.as_deref(), Some("4242 4242 4242 4242"));

    // New sensitive captures are sealed even while locked.
    f.engine.vault_lock();
    let key = saved(f.engine.capture(text("AKIAIOSFODNN7EXAMPLE")).unwrap());
    assert!(key.sealed.is_some() && key.text.is_none());
    assert!(matches!(f.engine.payload(&key.id), Err(Error::VaultLocked)));

    assert!(matches!(f.engine.vault_unlock("wrong pass"), Err(Error::WrongPasscode { retry_after_secs: 0 })));
    f.engine.vault_unlock("correct horse").unwrap();
    assert_eq!(f.engine.payload(&key.id).unwrap().text.as_deref(), Some("AKIAIOSFODNN7EXAMPLE"));
}

#[test]
fn vault_lockout_change_device_key_and_reset() {
    let f = fixture();
    f.engine.vault_setup("correct horse").unwrap();
    let secret = saved(f.engine.capture(text("Xk9#mP2$vL")).unwrap());
    f.engine.vault_lock();

    for _ in 0..4 {
        assert!(matches!(f.engine.vault_unlock("nope nope"), Err(Error::WrongPasscode { retry_after_secs: 0 })));
    }
    assert!(matches!(f.engine.vault_unlock("nope nope"), Err(Error::WrongPasscode { retry_after_secs: 30 })));
    assert!(matches!(f.engine.vault_unlock("correct horse"), Err(Error::RateLimited { .. })));
    f.clock.advance(31_000);
    f.engine.vault_unlock("correct horse").unwrap();
    assert_eq!(f.engine.vault_status().unwrap().retry_after_secs, 0, "success resets the counter");

    // Biometric/device unlock.
    let device_key = f.engine.vault_enable_device_unlock().unwrap();
    f.engine.vault_lock();
    assert!(f.engine.vault_status().unwrap().device_unlock_enabled);
    f.engine.vault_unlock_with_device_key(&device_key).unwrap();
    assert_eq!(f.engine.vault_status().unwrap().state, VaultState::Unlocked);

    // Passcode change keeps items readable and the device key valid.
    f.engine.vault_change_passcode("correct horse", "battery staple").unwrap();
    f.engine.vault_lock();
    assert!(f.engine.vault_unlock("correct horse").is_err());
    f.engine.vault_unlock("battery staple").unwrap();
    assert_eq!(f.engine.payload(&secret.id).unwrap().text.as_deref(), Some("Xk9#mP2$vL"));
    f.engine.vault_lock();
    f.engine.vault_unlock_with_device_key(&device_key).unwrap();

    // Forgotten passcode: reset removes encrypted items.
    assert_eq!(f.engine.vault_reset().unwrap(), 1);
    assert_eq!(f.engine.vault_status().unwrap().state, VaultState::NotSetUp);
    assert!(f.engine.get(&secret.id).is_err());
}

#[test]
fn auto_lock_after_inactivity() {
    let f = fixture();
    f.engine.vault_setup("correct horse").unwrap();
    f.clock.advance(4 * MINUTE);
    assert!(!f.engine.run_maintenance().unwrap().vault_auto_locked);
    f.clock.advance(2 * MINUTE);
    assert!(f.engine.run_maintenance().unwrap().vault_auto_locked);
    assert_eq!(f.engine.vault_status().unwrap().state, VaultState::Locked);
}

#[test]
fn manual_sensitive_marking_roundtrip() {
    let f = fixture();
    let c = saved(f.engine.capture(text("my secret note")).unwrap());
    f.engine.vault_setup("correct horse").unwrap();
    let marked = f.engine.set_sensitive(&c.id, true).unwrap();
    assert_eq!(marked.sensitive, Some(SensitiveKind::UserMarked));
    assert!(marked.sealed.is_some());
    f.engine.vault_lock();
    assert!(matches!(f.engine.set_sensitive(&c.id, false), Err(Error::VaultLocked)));
    f.engine.vault_unlock("correct horse").unwrap();
    let plain = f.engine.set_sensitive(&c.id, false).unwrap();
    assert_eq!(plain.text.as_deref(), Some("my secret note"));
    assert_eq!(plain.preview, "my secret note");
    assert!(plain.content_hash.is_some());
}

#[test]
fn retention_max_items_and_pins() {
    let f = fixture();
    let old = saved(f.engine.capture(text("old")).unwrap());
    let pinned = saved(f.engine.capture(text("pinned forever")).unwrap());
    f.engine.set_pinned(&pinned.id, true).unwrap();
    f.clock.advance(31 * DAY);
    saved(f.engine.capture(text("fresh")).unwrap());
    let report = f.engine.run_maintenance().unwrap();
    assert_eq!(report.purged, 1);
    assert!(f.engine.get(&old.id).is_err());
    assert!(f.engine.get(&pinned.id).is_ok(), "pinned items never expire");

    let mut s = f.engine.settings();
    s.retention = Retention::Forever;
    s.max_items = 3;
    f.engine.update_settings(s).unwrap();
    for i in 0..5 {
        f.clock.advance(1);
        saved(f.engine.capture(text(&format!("n{i}"))).unwrap());
    }
    let items = all(&f.engine);
    assert_eq!(items.iter().filter(|c| !c.pinned).count(), 3);
    assert!(items.iter().any(|c| c.id == pinned.id));
}

#[test]
fn unprotected_sensitive_items_expire_without_a_vault() {
    let f = fixture();
    let c = saved(f.engine.capture(text("4242 4242 4242 4242")).unwrap());
    f.clock.advance(61 * MINUTE);
    f.engine.run_maintenance().unwrap();
    assert!(f.engine.get(&c.id).is_err());
}

#[test]
fn images_and_files() {
    let f = fixture();
    let png = vec![0x89, b'P', b'N', b'G', 1, 2, 3];
    let img = saved(
        f.engine
            .capture(CaptureInput {
                image: Some(ImageInput { png: png.clone(), thumbnail_png: Some(vec![9]), width: 10, height: 20 }),
                ..Default::default()
            })
            .unwrap(),
    );
    assert_eq!(img.category, Category::Image);
    let hash = img.image.as_ref().unwrap().hash.clone();
    assert_eq!(std::fs::read(f.engine.image_path(&hash)).unwrap(), png);
    assert!(f.engine.thumbnail_path(&hash).is_some());
    f.engine.delete(&img.id).unwrap();
    assert!(!f.engine.image_path(&hash).exists(), "blob removed with its last item");

    let files = saved(
        f.engine
            .capture(CaptureInput { files: vec!["file:///Users/me/My%20Report.pdf".into()], ..Default::default() })
            .unwrap(),
    );
    assert_eq!(files.category, Category::File);
    assert_eq!(files.preview, "My Report.pdf");
}

#[test]
fn snippets_crud_keywords_and_expansion() {
    let f = fixture();
    let sig = f
        .engine
        .save_snippet(SnippetDraft {
            body: "Best,\nVova — {{date:%d/%m/%Y}}{{cursor}}".into(),
            keyword: Some(";sig".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(sig.title, "Best,");
    let dup =
        f.engine.save_snippet(SnippetDraft { body: "x".into(), keyword: Some(";sig".into()), ..Default::default() });
    assert!(matches!(dup, Err(Error::InvalidInput(copiera_core::Invalid::KeywordTaken { .. }))));
    let exp = f
        .engine
        .expand_snippet(&sig.id, &ExpansionContext { now: T0, utc_offset_minutes: 60, clipboard: None })
        .unwrap();
    assert_eq!(exp.text, "Best,\nVova — 13/12/2026");
    assert_eq!(f.engine.snippet_by_keyword(";sig").unwrap().unwrap().id, sig.id);
    assert_eq!(f.engine.list_snippets(Some("vova")).unwrap().len(), 1);

    let c = saved(f.engine.capture(text("Reusable answer")).unwrap());
    let from_clip = f.engine.snippet_from_clip(&c.id).unwrap();
    assert_eq!(from_clip.body, "Reusable answer");
    f.engine.delete_snippet(&sig.id).unwrap();
    assert_eq!(f.engine.list_snippets(None).unwrap().len(), 1);
    assert!(f.engine.snippet_by_keyword(";sig").unwrap().is_none(), "keyword freed");
}

#[test]
fn clear_history_keeps_pins_and_reopens_from_disk() {
    let dir = tempfile::tempdir().unwrap();
    let open = || {
        Engine::open(
            EngineConfig { data_dir: dir.path().to_path_buf(), kdf: KdfParams::insecure_for_tests() },
            Arc::new(ManualClock::new(T0)),
            Arc::new(MemorySecretStore::default()),
        )
        .unwrap()
    };
    let e = open();
    let device = e.device_id().to_owned();
    let p = saved(e.capture(text("keep")).unwrap());
    e.set_pinned(&p.id, true).unwrap();
    saved(e.capture(text("drop")).unwrap());
    assert_eq!(e.clear_history(false).unwrap(), 1);
    drop(e);
    let e = open();
    assert_eq!(e.device_id(), device, "device id is stable");
    assert_eq!(all(&e).len(), 1);
    assert_eq!(e.counts().unwrap().pinned, 1);
}
