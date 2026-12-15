use std::{cell::Cell, io, path::Path, rc::Rc, sync::Arc, time::SystemTime};

use lens_core::{
    clock::FakeClock,
    ipc::{
        correct_knowledge, get_project_knowledge, get_session_knowledge_context,
        CorrectionEvidenceInput, IpcRead, KnowledgeIpcErrorCode, Phase,
    },
    knowledge::{KnowledgeEvidence, KnowledgeKind},
    knowledge_extract::SafeKnowledgeCandidate,
    knowledge_service::KnowledgeService,
    knowledge_store::{KnowledgeFs, KnowledgeStore, RealKnowledgeFs},
    model::{Agent, Attribution, Completeness, Confidence, SessionKind, StatusValue, TimeSource},
    model::v5::{
        CurrentTask, Detail, Health, Hierarchy, Origin, OriginKind, ProjectActivity,
        SessionProject, SourceHealth, Status, UnifiedSession,
    },
};
use sha2::{Digest, Sha256};

struct Read {
    sessions: Vec<UnifiedSession>,
}

#[derive(Clone)]
struct ToggleFs(Rc<Cell<bool>>);
impl KnowledgeFs for ToggleFs {
    fn read(&self, _path: &Path) -> io::Result<Option<Vec<u8>>> { Ok(None) }
    fn create_dir_all(&self, _path: &Path) -> io::Result<()> { Ok(()) }
    fn write(&self, _path: &Path, _data: &[u8]) -> io::Result<()> { Ok(()) }
    fn set_private(&self, _path: &Path) -> io::Result<()> { Ok(()) }
    fn rename(&self, _from: &Path, _to: &Path) -> io::Result<()> {
        if self.0.get() { Err(io::Error::other("injected")) } else { Ok(()) }
    }
    fn remove_file(&self, _path: &Path) -> io::Result<()> { Ok(()) }
}

impl IpcRead for Read {
    fn phase(&self) -> Phase { Phase::Ready }
    fn projects(&self) -> Vec<ProjectActivity> {
        vec![project("p"), project("other")]
    }
    fn detail(&self, key: &str) -> Option<Detail> {
        Some(Detail { project: project(key), sessions: self.sessions.clone() })
    }
    fn health(&self) -> Vec<SourceHealth> { Vec::new() }
    fn session(&self, uid: &str) -> Option<UnifiedSession> {
        self.sessions.iter().find(|session| session.session_uid == uid).cloned()
    }
}

fn project(key: &str) -> ProjectActivity {
    ProjectActivity {
        key: key.into(), name: key.into(), origin: Origin { kind: OriginKind::Windows, distro: None },
        last_updated_at: None, last_updated_source: TimeSource::Event, updating: false,
        last_user_message: None, last_assistant_message: None,
        updating_confidence: None, origin_available: true, agents: vec![Agent::Codex], session_uids: vec![],
    }
}

fn session(uid: &str, key: &str) -> UnifiedSession {
    UnifiedSession {
        session_uid: uid.into(), native_id: uid.into(), agent: Agent::Codex, source_id: "codex-local".into(),
        origin: Origin { kind: OriginKind::Windows, distro: None }, last_activity_at: None,
        last_activity_source: TimeSource::Event,
        projects: vec![SessionProject { key: key.into(), name: key.into(), display_path: key.into(), attribution: Attribution::GitRoot }],
        status: Status { value: StatusValue::Idle, reason: String::new(), confidence: Confidence::High, stale: false, auto_review: false },
        current_task: CurrentTask::default(), hierarchy: Hierarchy { parent_uid: None, child_uids: vec![], kind: SessionKind::TopLevel },
        health: Health { completeness: Completeness::Complete, diagnostics: vec![] },
    }
}

fn service() -> KnowledgeService<RealKnowledgeFs> {
    let clock = Arc::new(FakeClock::new(SystemTime::UNIX_EPOCH));
    KnowledgeService::new(KnowledgeStore::load(RealKnowledgeFs, tempfile::tempdir().unwrap().keep(), clock.clone()), clock)
}

fn candidate(claim: &str, uid: &str, locator: &str) -> SafeKnowledgeCandidate {
    let excerpt = "verified cargo test".to_owned();
    SafeKnowledgeCandidate {
        claim: claim.into(), kind: KnowledgeKind::Fact, confidence: 0.9,
        evidence: vec![KnowledgeEvidence {
            session_uid: uid.into(), source: "codex".into(), locator: locator.into(),
            excerpt_sha256: format!("{:x}", Sha256::digest(excerpt.as_bytes())), excerpt,
            observed_at: "2026-12-01T00:00:00Z".into(),
        }],
    }
}

fn correction(uid: &str, locator: &str) -> CorrectionEvidenceInput {
    CorrectionEvidenceInput { session_uid: uid.into(), source: "codex".into(), locator: locator.into(), excerpt: "verified replacement".into(), observed_at: "2026-12-01T00:00:00Z".into() }
}

#[test]
fn commands_use_camel_case_schema() {
    let read = Read { sessions: vec![session("s:p", "p")] };
    let mut service = service();
    let record = service.upsert("p", candidate("build uses a lock", "s:p", "line:1")).unwrap();
    let query = get_project_knowledge(&read, &service, "p", None, None, false).unwrap();
    let query_json = serde_json::to_value(query).unwrap();
    assert!(query_json.get("items").is_some());
    assert!(query_json["items"][0].get("knowledgeId").is_some());
    assert!(query_json["items"][0]["evidence"][0].get("observedAt").is_some());
    let context = serde_json::to_value(get_session_knowledge_context(&read, &service, "s:p").unwrap()).unwrap();
    assert!(context.get("projectKey").is_some());
    let correction_input = serde_json::to_value(correction("s:p", "line:2")).unwrap();
    assert!(correction_input.get("sessionUid").is_some());
    assert!(correction_input.get("observedAt").is_some());
    let corrected = serde_json::to_value(correct_knowledge(&read, &mut service, &record.knowledge_id, "build uses the lock file", KnowledgeKind::Procedure, vec![correction("s:p", "line:2")]).unwrap()).unwrap();
    assert!(corrected.get("knowledgeId").is_some());
}

#[test]
fn command_error_codes_match_contract_and_messages_are_fixed() {
    let read = Read { sessions: vec![session("s:p", "p")] };
    let service = service();
    let errors = [
        get_project_knowledge(&read, &service, "", None, None, false).unwrap_err(),
        get_project_knowledge(&read, &service, "missing-secret-value", None, None, false).unwrap_err(),
        get_session_knowledge_context(&read, &service, "missing-secret-value").unwrap_err(),
    ];
    assert_eq!(errors[0].code, KnowledgeIpcErrorCode::InvalidArgument);
    assert_eq!(errors[1].code, KnowledgeIpcErrorCode::ProjectNotFound);
    assert_eq!(errors[2].code, KnowledgeIpcErrorCode::SessionNotFound);
    for error in errors { assert!(!error.message.contains("secret") && !error.message.contains("missing")); }

    let fail = Rc::new(Cell::new(false));
    let clock = Arc::new(FakeClock::new(SystemTime::UNIX_EPOCH));
    let mut save_failed = KnowledgeService::new(KnowledgeStore::load(ToggleFs(fail.clone()), "unused", clock.clone()), clock);
    let record = save_failed.upsert("p", candidate("old", "s:p", "line:1")).unwrap();
    fail.set(true);
    assert_eq!(
        correct_knowledge(&read, &mut save_failed, &record.knowledge_id, "new", KnowledgeKind::Fact, vec![correction("s:p", "line:2")]).unwrap_err().code,
        KnowledgeIpcErrorCode::KnowledgeSaveFailed,
    );
}

#[test]
fn read_unavailable_and_empty_success() {
    let read = Read { sessions: vec![session("s:p", "p")] };
    let service = service();
    assert!(get_project_knowledge(&read, &service, "p", None, None, false).unwrap().items.is_empty());
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("knowledge-v1.json"), b"not json").unwrap();
    let clock = Arc::new(FakeClock::new(SystemTime::UNIX_EPOCH));
    let disabled = KnowledgeService::new(KnowledgeStore::load(RealKnowledgeFs, dir.path(), clock), Arc::new(FakeClock::new(SystemTime::UNIX_EPOCH)));
    assert_eq!(get_project_knowledge(&read, &disabled, "p", None, None, false).unwrap_err().code, KnowledgeIpcErrorCode::KnowledgeStoreUnavailable);
}

#[test]
fn correction_requires_same_project_known_evidence_and_conflict_preserves_store() {
    let read = Read { sessions: vec![session("s:p", "p"), session("s:other", "other")] };
    let mut service = service();
    let old = service.upsert("p", candidate("old procedure", "s:p", "line:1")).unwrap();
    let before = std::fs::read(service.store().path()).unwrap();
    let before_snapshot = service.store().snapshot().clone();
    let failed = correct_knowledge(&read, &mut service, &old.knowledge_id, "new procedure", KnowledgeKind::Fact, vec![correction("s:other", "line:2")]).unwrap_err();
    assert_eq!(failed.code, KnowledgeIpcErrorCode::InvalidArgument);
    assert_eq!(std::fs::read(service.store().path()).unwrap(), before);
    assert_eq!(service.store().snapshot(), &before_snapshot);
    let canonical_before = get_project_knowledge(&read, &service, "p", None, None, false).unwrap();
    let successor = correct_knowledge(&read, &mut service, &old.knowledge_id, "new procedure", KnowledgeKind::Fact, vec![correction("s:p", "line:2")]).unwrap();
    let before_conflict = std::fs::read(service.store().path()).unwrap();
    let conflict = correct_knowledge(&read, &mut service, &old.knowledge_id, "another procedure", KnowledgeKind::Fact, vec![correction("s:p", "line:3")]).unwrap_err();
    assert_eq!(conflict.code, KnowledgeIpcErrorCode::InvalidArgument);
    assert_eq!(std::fs::read(service.store().path()).unwrap(), before_conflict);
    assert_eq!(get_project_knowledge(&read, &service, "p", None, None, false).unwrap().items, vec![successor.clone()]);
    assert_eq!(canonical_before.items.len(), 1);
    assert_eq!(successor.project_key, "p");
}

#[test]
fn secret_never_enters_ipc_payload() {
    let read = Read { sessions: vec![session("s:p", "p")] };
    let mut service = service();
    let secret = "knowledge-ipc-fixture";
    let record = service.upsert("p", candidate(&format!("{}={secret}", "API_KEY"), "s:p", "line:77")).unwrap();
    let payload = serde_json::to_string(&get_project_knowledge(&read, &service, "p", None, None, false).unwrap()).unwrap();
    assert!(!payload.contains(secret));
    assert!(!payload.contains(&record.evidence[0].excerpt_sha256));
    assert!(!payload.contains("line:77"));
    assert!(!payload.contains("s:p"));
}
