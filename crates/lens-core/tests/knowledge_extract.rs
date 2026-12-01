use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

use lens_core::{
    clock::FakeClock,
    knowledge::KnowledgeKind,
    knowledge_extract::{
        filter_candidate, CandidateEvidence, ExtractionInput, KnowledgeCandidate,
        KnowledgeCoordinator, SourceCompleteness, KNOWLEDGE_REDACTION_REJECTED,
        KNOWLEDGE_SOURCE_PARTIAL,
    },
    redact::sanitize_knowledge_excerpt,
};

fn candidate() -> KnowledgeCandidate {
    KnowledgeCandidate {
        claim: "cargo test passed".into(),
        kind: KnowledgeKind::Fact,
        confidence: 0.70,
        evidence: vec![CandidateEvidence {
            session_uid: "codex-local:one".into(),
            source: "codex".into(),
            locator: "line:1".into(),
            excerpt: "cargo test exited 0".into(),
            observed_at: "2026-12-01T00:00:00Z".into(),
        }],
    }
}

#[test]
fn candidate_shape_requires_claim_kind_confidence_evidence() {
    let safe = filter_candidate(candidate(), true).unwrap();
    assert_eq!(safe.claim, "cargo test passed");
    assert_eq!(safe.kind, KnowledgeKind::Fact);
    assert_eq!(safe.confidence, 0.70);
    assert_eq!(safe.evidence.len(), 1);
}

#[test]
fn candidate_filter_rejects_unverified_and_low_confidence() {
    let mut low = candidate();
    low.confidence = 0.69;
    assert!(filter_candidate(low, true).is_err());
    assert!(filter_candidate(candidate(), false).is_err());
    for claim in [
        "How do I fix this?",
        "Maybe this works",
        "command failed with an error",
    ] {
        let mut rejected = candidate();
        rejected.claim = claim.into();
        assert!(filter_candidate(rejected, true).is_err());
    }
}

#[test]
fn redaction_drops_unsafe_excerpt_at_each_boundary() {
    for unsafe_excerpt in ["", " [REDACTED] ", concat!("OPENAI_API_KEY", "=", "knowledge-extract-fixture")] {
        assert!(sanitize_knowledge_excerpt(unsafe_excerpt).is_none());
        let mut unsafe_candidate = candidate();
        unsafe_candidate.evidence[0].excerpt = unsafe_excerpt.into();
        assert_eq!(
            filter_candidate(unsafe_candidate, true),
            Err(KNOWLEDGE_REDACTION_REJECTED)
        );
    }
}

#[test]
fn knowledge_extraction_waiting_roundtrip() {
    let initial = SystemTime::UNIX_EPOCH + Duration::from_secs(1_764_547_200);
    let clock = Arc::new(FakeClock::new(initial));
    let mut coordinator = KnowledgeCoordinator::new(clock.clone());
    let input = ExtractionInput {
        session_uid: "codex-local:one".into(),
        project_key: Some("c:/work/app".into()),
        last_activity_at: initial,
        ordinal: 1,
        completeness: SourceCompleteness::Complete,
        candidate: candidate(),
    };
    clock.advance(Duration::from_secs(14));
    let first = coordinator.process(input.clone());
    println!(
        "knowledge_waiting t+14 extracted={} watermark={} records={}",
        first.candidates.len(),
        coordinator.watermarks().len(),
        first.candidates.len()
    );
    assert!(!first.watermark_advanced);
    clock.advance(Duration::from_secs(1));
    let second = coordinator.process(input.clone());
    println!(
        "knowledge_waiting t+15 extracted={} watermark={} records={}",
        second.candidates.len(),
        coordinator.watermarks().len(),
        second.candidates.len()
    );
    assert!(second.watermark_advanced);
    assert_eq!(coordinator.watermarks().len(), 1);
    assert!(coordinator.process(input).candidates.is_empty());
    assert_eq!(coordinator.watermarks().len(), 1);
    let restored = KnowledgeCoordinator::new(clock);
    println!(
        "knowledge_waiting restored watermark={} records=0 bytes=initial",
        restored.watermarks().len()
    );
    assert!(restored.watermarks().is_empty());
}

#[test]
fn partial_source_does_not_advance_watermark() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_764_547_215);
    for completeness in [
        SourceCompleteness::Partial,
        SourceCompleteness::Unknown,
        SourceCompleteness::LogShrunk,
        SourceCompleteness::ForkBoundaryUnknown,
    ] {
        let clock = Arc::new(FakeClock::new(now));
        let mut coordinator = KnowledgeCoordinator::new(clock);
        let result = coordinator.process(ExtractionInput {
            session_uid: "codex-local:one".into(),
            project_key: Some("c:/work/app".into()),
            last_activity_at: now - Duration::from_secs(15),
            ordinal: 1,
            completeness,
            candidate: candidate(),
        });
        assert_eq!(result.diagnostics, vec![KNOWLEDGE_SOURCE_PARTIAL]);
        assert!(!result.watermark_advanced);
        assert!(coordinator.watermarks().is_empty());
    }
}
