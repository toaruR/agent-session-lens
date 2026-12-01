use std::{
    fs, io,
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};

use lens_core::{
    clock::FakeClock,
    knowledge::{claim_key, KnowledgeEvidence, KnowledgeKind, KnowledgeRecord, KnowledgeState},
    knowledge_store::{
        KnowledgeFs, KnowledgeSnapshot, KnowledgeStore, RealKnowledgeFs, KNOWLEDGE_BAD_FILE,
        KNOWLEDGE_FILE, KNOWLEDGE_QUARANTINE_FAILED, KNOWLEDGE_SAVE_FAILED,
        KNOWLEDGE_STORE_CORRUPT, KNOWLEDGE_STORE_UNAVAILABLE,
    },
};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy)]
enum FailAt {
    Write,
    Private,
    Rename,
}

#[derive(Clone, Copy)]
struct FaultFs(FailAt);

impl KnowledgeFs for FaultFs {
    fn read(&self, path: &Path) -> io::Result<Option<Vec<u8>>> {
        RealKnowledgeFs.read(path)
    }
    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        RealKnowledgeFs.create_dir_all(path)
    }
    fn write(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        if matches!(self.0, FailAt::Write) {
            Err(io::Error::other("injected write"))
        } else {
            RealKnowledgeFs.write(path, data)
        }
    }
    fn set_private(&self, path: &Path) -> io::Result<()> {
        if matches!(self.0, FailAt::Private) {
            Err(io::Error::other("injected acl"))
        } else {
            RealKnowledgeFs.set_private(path)
        }
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        if matches!(self.0, FailAt::Rename) {
            Err(io::Error::other("injected rename"))
        } else {
            RealKnowledgeFs.rename(from, to)
        }
    }
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        RealKnowledgeFs.remove_file(path)
    }
}

#[derive(Clone, Copy)]
struct QuarantineRenameFails;

impl KnowledgeFs for QuarantineRenameFails {
    fn read(&self, path: &Path) -> io::Result<Option<Vec<u8>>> {
        RealKnowledgeFs.read(path)
    }
    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        RealKnowledgeFs.create_dir_all(path)
    }
    fn write(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        RealKnowledgeFs.write(path, data)
    }
    fn set_private(&self, path: &Path) -> io::Result<()> {
        RealKnowledgeFs.set_private(path)
    }
    fn rename(&self, _from: &Path, _to: &Path) -> io::Result<()> {
        Err(io::Error::other("injected quarantine"))
    }
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        RealKnowledgeFs.remove_file(path)
    }
}

fn record(state: KnowledgeState) -> KnowledgeRecord {
    let excerpt = "test succeeded".to_owned();
    KnowledgeRecord {
        knowledge_id: "550e8400-e29b-41d4-a716-446655440000".into(),
        project_key: "c:/work/app".into(),
        claim: "The test command succeeds".into(),
        normalized_claim: String::new(),
        claim_key: claim_key("c:/work/app", "The test command succeeds"),
        kind: KnowledgeKind::Fact,
        confidence: 0.9,
        state,
        created_at: "2026-01-01T00:00:00Z".into(),
        updated_at: "2026-01-01T00:00:00Z".into(),
        verified_at: "2026-01-01T00:00:00Z".into(),
        revision: 1,
        evidence: vec![KnowledgeEvidence {
            session_uid: "codex-local:one".into(),
            source: "codex".into(),
            locator: "line:1".into(),
            excerpt_sha256: format!("{:x}", Sha256::digest(excerpt.as_bytes())),
            excerpt,
            observed_at: "2026-01-01T00:00:00Z".into(),
        }],
        supersedes: None,
        reason: None,
    }
}

fn snapshot(records: Vec<KnowledgeRecord>) -> KnowledgeSnapshot {
    KnowledgeSnapshot {
        version: 1,
        records,
        watermarks: Default::default(),
    }
}

fn setup() -> (tempfile::TempDir, Arc<FakeClock>) {
    (
        tempfile::tempdir().unwrap(),
        Arc::new(FakeClock::new(
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_225_600),
        )),
    )
}

fn seed(dir: &Path, clock: Arc<FakeClock>) -> Vec<u8> {
    let mut store = KnowledgeStore::load(RealKnowledgeFs, dir, clock);
    store
        .replace_snapshot(snapshot(vec![record(KnowledgeState::Active)]))
        .unwrap();
    fs::read(dir.join(KNOWLEDGE_FILE)).unwrap()
}

#[test]
fn atomic_save_replaces_snapshot_only_after_rename() {
    let (tmp, clock) = setup();
    let mut store = KnowledgeStore::load(RealKnowledgeFs, tmp.path(), clock);
    let mut next = snapshot(vec![record(KnowledgeState::Active)]);
    next.records[0].validate().unwrap();
    store.replace_snapshot(next.clone()).unwrap();
    assert_eq!(store.snapshot(), &next);
    assert_eq!(
        fs::read(tmp.path().join(KNOWLEDGE_FILE)).unwrap(),
        serde_json::to_vec(&next).unwrap()
    );
    assert!(!tmp.path().join("knowledge-v1.json.tmp").exists());
}

#[test]
fn save_failures_preserve_bytes_and_snapshot() {
    for failure in [FailAt::Write, FailAt::Rename, FailAt::Private] {
        let (tmp, clock) = setup();
        let bytes = seed(tmp.path(), clock.clone());
        let mut store = KnowledgeStore::load(FaultFs(failure), tmp.path(), clock);
        let before = store.snapshot().clone();
        let error = store
            .replace_snapshot(snapshot(vec![record(KnowledgeState::Stale)]))
            .unwrap_err();
        assert_eq!(error.code, KNOWLEDGE_SAVE_FAILED);
        assert!(store.is_disabled());
        assert_eq!(store.snapshot(), &before);
        assert_eq!(fs::read(tmp.path().join(KNOWLEDGE_FILE)).unwrap(), bytes);
        assert_eq!(store.diagnostics()[0].code, KNOWLEDGE_SAVE_FAILED);
        assert_eq!(store.save().unwrap_err().code, KNOWLEDGE_STORE_UNAVAILABLE);
    }
}

#[test]
fn corrupt_inputs_disable_without_mutation() {
    let (tmp, clock) = setup();
    let invalid_locator = serde_json::to_string(&snapshot(vec![record(KnowledgeState::Active)]))
        .unwrap()
        .replace("line:1", "path:1");
    for corrupt in [
        "{not json}".to_owned(),
        "{\"version\":2,\"records\":[]}".to_owned(),
        invalid_locator,
    ] {
        fs::write(tmp.path().join(KNOWLEDGE_FILE), corrupt.as_bytes()).unwrap();
        let store = KnowledgeStore::load(RealKnowledgeFs, tmp.path(), clock.clone());
        assert!(store.is_disabled());
        assert_eq!(store.snapshot().records.len(), 0);
        assert_eq!(store.diagnostics()[0].code, KNOWLEDGE_STORE_CORRUPT);
        assert_eq!(store.diagnostics().len(), 1);
        assert_eq!(
            fs::read(tmp.path().join(KNOWLEDGE_BAD_FILE)).unwrap(),
            corrupt.as_bytes()
        );
        assert!(!tmp.path().join(KNOWLEDGE_FILE).exists());
    }
}

#[test]
fn successful_quarantine_keeps_single_identical_bad_copy() {
    let (tmp, clock) = setup();
    let bytes = b"broken knowledge";
    fs::write(tmp.path().join(KNOWLEDGE_FILE), bytes).unwrap();
    fs::write(tmp.path().join(KNOWLEDGE_BAD_FILE), b"old bad").unwrap();
    let store = KnowledgeStore::load(RealKnowledgeFs, tmp.path(), clock);
    assert!(store.is_disabled());
    assert_eq!(
        fs::read(tmp.path().join(KNOWLEDGE_BAD_FILE)).unwrap(),
        bytes
    );
    assert_eq!(
        tmp.path()
            .read_dir()
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name() == KNOWLEDGE_BAD_FILE)
            .count(),
        1
    );
}

#[test]
fn quarantine_failure_emits_once() {
    let (tmp, clock) = setup();
    fs::write(tmp.path().join(KNOWLEDGE_FILE), b"broken knowledge").unwrap();
    let store = KnowledgeStore::load(QuarantineRenameFails, tmp.path(), clock);
    assert!(store.is_disabled());
    assert_eq!(
        store
            .diagnostics()
            .iter()
            .filter(|d| d.code == KNOWLEDGE_STORE_CORRUPT)
            .count(),
        1
    );
    assert_eq!(
        store
            .diagnostics()
            .iter()
            .filter(|d| d.code == KNOWLEDGE_QUARANTINE_FAILED)
            .count(),
        1
    );
}

#[test]
fn lifecycle_gc_roundtrips() {
    let (tmp, clock) = setup();
    let mut retracted = record(KnowledgeState::Retracted);
    retracted.knowledge_id = "550e8400-e29b-41d4-a716-446655440001".into();
    retracted.updated_at = "2026-06-30T00:00:00Z".into();
    let mut store = KnowledgeStore::load(RealKnowledgeFs, tmp.path(), clock.clone());
    store
        .replace_snapshot(snapshot(vec![record(KnowledgeState::Active), retracted]))
        .unwrap();
    clock.advance(Duration::from_secs(180 * 24 * 60 * 60));
    assert_eq!(store.apply_lifecycle(), 0);
    assert_eq!(store.snapshot().records[0].state, KnowledgeState::Stale);
    store.save().unwrap();
    let restored = KnowledgeStore::load(RealKnowledgeFs, tmp.path(), clock.clone());
    assert_eq!(restored.snapshot().records[0].state, KnowledgeState::Stale);
    let mut store = restored;
    clock.advance(Duration::from_secs(30 * 24 * 60 * 60));
    assert_eq!(store.apply_lifecycle(), 1);
    store.save().unwrap();
    let restored = KnowledgeStore::load(RealKnowledgeFs, tmp.path(), clock);
    assert_eq!(restored.snapshot().records.len(), 1);
    assert_eq!(restored.snapshot().records[0].state, KnowledgeState::Stale);
}
