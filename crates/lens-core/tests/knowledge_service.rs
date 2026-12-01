use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

use lens_core::{
    clock::FakeClock,
    knowledge::{KnowledgeEvidence, KnowledgeKind, KnowledgeState},
    knowledge_extract::SafeKnowledgeCandidate,
    knowledge_service::{KnowledgeQuery, KnowledgeService},
    knowledge_store::{KnowledgeStore, RealKnowledgeFs},
};
use sha2::{Digest, Sha256};
use uuid::{Uuid, Variant};

fn service() -> (KnowledgeService<RealKnowledgeFs>, Arc<FakeClock>) {
    let clock = Arc::new(FakeClock::new(
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_225_600),
    ));
    let dir = tempfile::tempdir().unwrap().keep();
    let store = KnowledgeStore::load(RealKnowledgeFs, dir, clock.clone());
    (KnowledgeService::new(store, clock.clone()), clock)
}
fn candidate(claim: &str, confidence: f64, locator: u64) -> SafeKnowledgeCandidate {
    let excerpt = format!("evidence {locator}");
    SafeKnowledgeCandidate {
        claim: claim.to_owned(),
        kind: KnowledgeKind::Fact,
        confidence,
        evidence: vec![KnowledgeEvidence {
            session_uid: format!("codex:{locator}"),
            source: "codex".into(),
            locator: format!("line:{locator}"),
            excerpt_sha256: format!("{:x}", Sha256::digest(excerpt.as_bytes())),
            excerpt,
            observed_at: "2026-01-01T00:00:00Z".into(),
        }],
    }
}
#[test]
fn dedup_unions_evidence_and_increments_revision() {
    let (mut service, _) = service();
    let first = service.upsert("p", candidate("A claim", 0.7, 1)).unwrap();
    let same = service
        .upsert("p", candidate(" A   claim ", 0.8, 2))
        .unwrap();
    assert_eq!(first.knowledge_id, same.knowledge_id);
    assert_eq!(same.revision, 2);
    assert_eq!(same.evidence.len(), 2);
    assert_eq!(same.confidence, 0.8);
}
#[test]
fn correction_retracts_predecessor_and_query_is_canonical() {
    let (mut service, _) = service();
    let old = service.upsert("p", candidate("old fact", 0.8, 1)).unwrap();
    let successor = service
        .correct(&old.knowledge_id, candidate("new fact", 0.9, 2))
        .unwrap();
    assert_eq!(
        successor.supersedes.as_deref(),
        Some(old.knowledge_id.as_str())
    );
    let snapshot = service.store().snapshot();
    let predecessor = snapshot
        .records
        .iter()
        .find(|r| r.knowledge_id == old.knowledge_id)
        .unwrap();
    assert_eq!(predecessor.state, KnowledgeState::Retracted);
    assert_eq!(predecessor.reason.as_deref(), Some("corrected"));
    assert_eq!(predecessor.revision, 2);
    assert_eq!(
        service
            .query(KnowledgeQuery {
                project_key: "p".into(),
                query: None,
                limit: None,
                include_stale: true
            })
            .unwrap()
            .records
            .len(),
        1
    );
}
#[test]
fn ids_are_random_v4_while_lifecycle_times_use_the_injected_clock() {
    let (mut service, _) = service();
    let first = service.upsert("p", candidate("first", 0.8, 1)).unwrap();
    let second = service.upsert("p", candidate("second", 0.8, 2)).unwrap();
    let correction = service
        .correct(&first.knowledge_id, candidate("corrected", 0.9, 3))
        .unwrap();

    for record in [&first, &correction] {
        let id = Uuid::parse_str(&record.knowledge_id).unwrap();
        assert_eq!(id.get_version_num(), 4);
        assert_eq!(id.get_variant(), Variant::RFC4122);
    }
    assert_ne!(first.knowledge_id, second.knowledge_id);
    assert_ne!(first.knowledge_id, correction.knowledge_id);
    assert_ne!(second.knowledge_id, correction.knowledge_id);
    assert_eq!(first.created_at, "2026-01-01T00:00:00Z");
    assert_eq!(correction.created_at, "2026-01-01T00:00:00Z");
    assert_eq!(correction.updated_at, "2026-01-01T00:00:00Z");
    assert_eq!(correction.verified_at, "2026-01-01T00:00:00Z");
}
#[test]
fn query_normalizes_and_context_caps_active_records() {
    let (mut service, _) = service();
    for index in 0..6 {
        service
            .upsert(
                "p",
                candidate(
                    &format!("Unicode\u{301} build item {index}"),
                    0.7 + index as f64 / 100.0,
                    index + 1,
                ),
            )
            .unwrap();
    }
    let result = service
        .query(KnowledgeQuery {
            project_key: "p".into(),
            query: Some("Unicode\u{301} build".into()),
            limit: Some(50),
            include_stale: false,
        })
        .unwrap();
    assert_eq!(result.records.len(), 6);
    assert!(result
        .records
        .windows(2)
        .all(|records| records[0].confidence >= records[1].confidence));
    let context = service.context("p").unwrap();
    assert_eq!(context.records.len(), 5);
    assert!(context.truncated);
}
#[test]
fn stale_boundary_is_excluded_unless_requested_and_retracted_is_collected() {
    let (mut service, clock) = service();
    let stale = service.upsert("p", candidate("stale", 0.8, 1)).unwrap();
    let old = service.upsert("p", candidate("old", 0.8, 2)).unwrap();
    service
        .correct(&old.knowledge_id, candidate("replacement", 0.8, 3))
        .unwrap();
    clock.advance(Duration::from_secs(180 * 24 * 60 * 60));
    service.apply_lifecycle().unwrap();
    assert_eq!(
        service
            .store()
            .snapshot()
            .records
            .iter()
            .find(|r| r.knowledge_id == stale.knowledge_id)
            .unwrap()
            .state,
        KnowledgeState::Stale
    );
    assert!(service
        .query(KnowledgeQuery {
            project_key: "p".into(),
            query: Some("stale".into()),
            limit: None,
            include_stale: false
        })
        .unwrap()
        .records
        .is_empty());
    assert_eq!(
        service
            .query(KnowledgeQuery {
                project_key: "p".into(),
                query: Some("stale".into()),
                limit: None,
                include_stale: true
            })
            .unwrap()
            .records
            .len(),
        1
    );
    clock.advance(Duration::from_secs(30 * 24 * 60 * 60));
    service.apply_lifecycle().unwrap();
    assert!(service
        .store()
        .snapshot()
        .records
        .iter()
        .all(|r| r.knowledge_id != old.knowledge_id));
}
