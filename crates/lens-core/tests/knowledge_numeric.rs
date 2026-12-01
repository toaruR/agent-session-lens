//! Real persistence/service regression coverage for the numeric contract.

use std::{sync::Arc, time::{Duration, SystemTime}};

use lens_core::{
    clock::FakeClock,
    consts::*,
    knowledge::{KnowledgeEvidence, KnowledgeKind},
    knowledge_extract::{filter_candidate, CandidateEvidence, KnowledgeCandidate, SafeKnowledgeCandidate},
    knowledge_service::{KnowledgeQuery, KnowledgeService},
    knowledge_store::{KnowledgeStore, RealKnowledgeFs},
};
use sha2::{Digest, Sha256};

fn candidate(claim: String, confidence: f64, index: usize, excerpt_length: usize) -> SafeKnowledgeCandidate {
    let excerpt = "e".repeat(excerpt_length);
    SafeKnowledgeCandidate {
        claim,
        kind: KnowledgeKind::Fact,
        confidence,
        evidence: vec![KnowledgeEvidence {
            session_uid: format!("codex:{index}"),
            source: "codex".into(),
            locator: format!("line:{}", index + 1),
            excerpt_sha256: format!("{:x}", Sha256::digest(excerpt.as_bytes())),
            excerpt,
            observed_at: "2026-12-01T00:00:00Z".into(),
        }],
    }
}

fn service() -> (KnowledgeService<RealKnowledgeFs>, Arc<FakeClock>) {
    let clock = Arc::new(FakeClock::new(SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_225_600)));
    let dir = tempfile::tempdir().unwrap().keep();
    let store = KnowledgeStore::load(RealKnowledgeFs, dir, clock.clone());
    (KnowledgeService::new(store, clock.clone()), clock)
}

#[test]
fn real_roundtrip_boundaries() {
    assert_eq!(KNOWLEDGE_SCHEMA_VERSION, 1);
    assert_eq!(EXTRACT_MIN_CONFIDENCE, 0.70);
    assert_eq!(AUTO_PROVIDE_LIMIT, 5);
    assert_eq!(SEARCH_LIMIT_DEFAULT, 20);
    assert_eq!(SEARCH_LIMIT_MAX, 50);
    assert_eq!(CLAIM_MAX_CHARS, 500);
    assert_eq!(EVIDENCE_MAX_CHARS, 240);
    assert_eq!(STALE_AFTER_DAYS, 180);
    assert_eq!(PURGE_AFTER_DAYS, 30);
    assert_eq!(EXTRACTION_DEBOUNCE_SECS, 15);

    let input = |confidence| KnowledgeCandidate {
        claim: "verified build succeeded".into(),
        kind: KnowledgeKind::Fact,
        confidence,
        evidence: vec![CandidateEvidence { session_uid: "codex:1".into(), source: "codex".into(), locator: "line:1".into(), excerpt: "verified command exit 0".into(), observed_at: "2026-12-01T00:00:00Z".into() }],
    };
    assert!(filter_candidate(input(0.69), true).is_err());
    assert!(filter_candidate(input(0.70), true).is_ok());
    assert!(filter_candidate(input(1.00), true).is_ok());
    assert!(filter_candidate(input(1.01), true).is_err());
    assert!(filter_candidate(input(0.70), true).unwrap().evidence[0].excerpt.len() <= EVIDENCE_MAX_CHARS);

    let (mut service, clock) = service();
    for index in 0..6 {
        service.upsert("project", candidate(format!("claim {index}"), 0.70, index, 240)).unwrap();
    }
    assert_eq!(service.context("project").unwrap().records.len(), 5);
    assert!(service.context("project").unwrap().truncated);
    assert_eq!(service.query(KnowledgeQuery { project_key: "project".into(), query: None, limit: None, include_stale: false }).unwrap().limit, 20);
    assert_eq!(service.query(KnowledgeQuery { project_key: "project".into(), query: None, limit: Some(1), include_stale: false }).unwrap().records.len(), 1);
    assert_eq!(service.query(KnowledgeQuery { project_key: "project".into(), query: None, limit: Some(50), include_stale: false }).unwrap().records.len(), 6);
    assert!(service.query(KnowledgeQuery { project_key: "project".into(), query: None, limit: Some(51), include_stale: false }).is_err());
    assert!(filter_candidate(KnowledgeCandidate { claim: "x".repeat(500), ..input(0.70) }, true).is_ok());
    assert!(filter_candidate(KnowledgeCandidate { claim: "x".repeat(501), ..input(0.70) }, true).is_err());

    let before = service.store().snapshot().clone();
    let updated = service.upsert("project", candidate("claim 0".into(), 0.80, 99, 240)).unwrap();
    assert_eq!(updated.revision, 2);
    clock.advance(Duration::from_secs(180 * 24 * 60 * 60));
    service.apply_lifecycle().unwrap();
    assert!(service.store().snapshot().records.iter().all(|record| record.state != lens_core::knowledge::KnowledgeState::Active));
    // Rebuild a real store from the original snapshot to prove the recorded input survives
    // serialize/reload without relying on the synthetic PowerShell probe.
    let restore_dir = tempfile::tempdir().unwrap().keep();
    let bytes = serde_json::to_vec(&before).unwrap();
    std::fs::write(restore_dir.join("knowledge-v1.json"), bytes).unwrap();
    let restored = KnowledgeStore::load(RealKnowledgeFs, restore_dir, clock);
    assert_eq!(restored.snapshot(), &before);
}

#[test]
fn probe_does_not_replace_regression() {
    // This deliberately uses the real store/service APIs. The independent probe only checks
    // arithmetic, so this test remains the regression guard for persisted behavior.
    let (mut service, _) = service();
    let saved = service.upsert("project", candidate("persisted".into(), 0.70, 1, 240)).unwrap();
    assert_eq!(saved.revision, 1);
    assert_eq!(service.query(KnowledgeQuery { project_key: "project".into(), query: None, limit: None, include_stale: false }).unwrap().records, vec![saved]);
}
