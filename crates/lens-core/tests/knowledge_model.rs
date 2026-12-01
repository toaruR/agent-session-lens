use lens_core::{consts::*, knowledge::*};
use sha2::{Digest, Sha256};

fn evidence(locator: &str) -> KnowledgeEvidence {
    KnowledgeEvidence {
        session_uid: "codex-local:one".into(),
        source: "codex".into(),
        locator: locator.into(),
        excerpt: "tests passed after restart".into(),
        excerpt_sha256: "a".repeat(64),
        observed_at: "2026-12-01T00:00:00Z".into(),
    }
}
fn record(claim: &str, evidence: Vec<KnowledgeEvidence>) -> KnowledgeRecord {
    KnowledgeRecord {
        knowledge_id: "550e8400-e29b-41d4-a716-446655440000".into(),
        project_key: "c:/work/app".into(),
        claim: claim.into(),
        normalized_claim: String::new(),
        claim_key: claim_key("c:/work/app", claim),
        kind: KnowledgeKind::Fact,
        confidence: 0.7,
        state: KnowledgeState::Active,
        created_at: "2026-12-01T00:00:00Z".into(),
        updated_at: "2026-12-01T00:00:00Z".into(),
        verified_at: "2026-12-01T00:00:00Z".into(),
        revision: 1,
        evidence,
        supersedes: None,
        reason: None,
    }
}

#[test]
fn constants_are_single_source() {
    assert_eq!(KNOWLEDGE_SCHEMA_VERSION, 1);
    assert_eq!(KnowledgeKind::ALL, KNOWLEDGE_KINDS);
    assert_eq!(KnowledgeState::ALL, KNOWLEDGE_STATES);
    assert_eq!(KnowledgeSuppressed::ALL, KNOWLEDGE_SUPPRESSED_REASONS);
    assert_eq!(KNOWLEDGE_LOCATOR_PREFIXES, ["line", "step"]);
    assert_eq!(CLAIM_MAX_CHARS, 500);
    assert_eq!(EVIDENCE_MAX_CHARS, 240);
}
#[test]
fn claim_key_normalizes_then_hashes() {
    let normalized = "café ok";
    let mut hash = Sha256::new();
    hash.update(b"p\n");
    hash.update(normalized.as_bytes());
    assert_eq!(
        claim_key("p", "  cafe\u{301}\t\n ok "),
        format!("{:x}", hash.finalize())
    );
}
#[test]
fn claim_length_boundaries() {
    assert!(record(&"x".repeat(500), vec![evidence("line:1")])
        .validate()
        .is_ok());
    assert_eq!(
        record(&"x".repeat(501), vec![evidence("line:1")]).validate(),
        Err(KnowledgeValidationError::ClaimTooLong)
    );
}
#[test]
fn evidence_count_boundaries() {
    assert!(record("x", vec![evidence("line:1")]).validate().is_ok());
    assert!(record(
        "x",
        vec![evidence("line:1"), evidence("line:2"), evidence("line:3")]
    )
    .validate()
    .is_ok());
    assert_eq!(
        record("x", vec![]).validate(),
        Err(KnowledgeValidationError::InvalidEvidenceCount)
    );
    assert_eq!(
        record(
            "x",
            vec![
                evidence("line:1"),
                evidence("line:2"),
                evidence("line:3"),
                evidence("line:4")
            ]
        )
        .validate(),
        Err(KnowledgeValidationError::InvalidEvidenceCount)
    );
}
#[test]
fn locator_and_unsafe_excerpt_are_rejected() {
    assert!(Locator::parse("line:0").is_err());
    assert!(Locator::parse("step:0").is_err());
    let mut r = record("x", vec![evidence("future:1")]);
    assert_eq!(r.validate(), Err(KnowledgeValidationError::InvalidLocator));
    let mut secret = evidence("line:1");
    secret.excerpt = concat!("OPENAI_API_KEY", "=", "knowledge-model-fixture").into();
    assert_eq!(
        record("x", vec![secret]).validate(),
        Err(KnowledgeValidationError::UnsafeExcerpt)
    );
}

#[test]
fn unknown_enums_and_empty_excerpt_are_rejected() {
    assert!(serde_json::from_str::<KnowledgeKind>("\"unknown\"").is_err());
    assert!(serde_json::from_str::<KnowledgeState>("\"unknown\"").is_err());
    assert!(serde_json::from_str::<KnowledgeSuppressed>("\"unknown\"").is_err());

    let mut blank = evidence("line:1");
    blank.excerpt = " \t\n ".into();
    assert_eq!(
        record("x", vec![blank]).validate(),
        Err(KnowledgeValidationError::UnsafeExcerpt)
    );
}
#[test]
fn record_normalizes_duplicate_evidence_and_requires_timestamp() {
    let e = evidence("line:1");
    let mut r = record("x", vec![e.clone(), e]);
    assert!(r.validate().is_ok());
    assert_eq!(r.evidence.len(), 1);
    r.created_at = "not-a-time".into();
    assert_eq!(
        r.validate(),
        Err(KnowledgeValidationError::InvalidTimestamp)
    );
}

#[test]
fn four_duplicate_evidence_entries_are_rejected_before_normalization() {
    let e = evidence("line:1");
    assert_eq!(
        record("x", vec![e.clone(), e.clone(), e.clone(), e]).validate(),
        Err(KnowledgeValidationError::InvalidEvidenceCount)
    );
}
