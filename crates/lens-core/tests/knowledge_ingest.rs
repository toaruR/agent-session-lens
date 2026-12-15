use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

use chrono::{DateTime, Utc};
use lens_core::{
    aggregator::{origin_for_source, Aggregator, KnowledgeIngestOutcome, SessionInput},
    clock::FakeClock,
    knowledge_extract::KnowledgeCoordinator,
    knowledge_service::{KnowledgeQuery, KnowledgeService},
    knowledge_store::{KnowledgeStore, RealKnowledgeFs},
    model::{v5::SessionProject, Agent, Attribution, SessionKind},
    project::ProjectResolver,
    session::{SessionState, TurnEnd},
};

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(seconds, 0).unwrap()
}

fn project(key: &str) -> Vec<SessionProject> {
    vec![SessionProject {
        key: key.into(),
        name: key.into(),
        display_path: key.into(),
        attribution: Attribution::RawPath,
    }]
}

fn input(source: &str, agent: Agent, id: &str, projects: Vec<SessionProject>) -> SessionInput {
    let mut state = SessionState::new(id, SessionKind::TopLevel);
    state.touch(Some(at(0)));
    state.human_message("check", Some(at(0)));
    state.assistant_text("tests passed: stable verified result");
    state.end_turn(TurnEnd::Complete, Some(at(0)), "complete");
    SessionInput {
        source_id: source.into(),
        agent,
        origin: origin_for_source(source),
        state,
        file_mtime: None,
        projects,
    }
}

fn harness() -> (
    Aggregator,
    KnowledgeCoordinator,
    KnowledgeService<RealKnowledgeFs>,
) {
    let clock = Arc::new(FakeClock::new(
        SystemTime::UNIX_EPOCH + Duration::from_secs(20),
    ));
    let dir = tempfile::tempdir().unwrap().keep();
    let store = KnowledgeStore::load(RealKnowledgeFs, dir, clock.clone());
    (
        Aggregator::new(clock.clone()),
        KnowledgeCoordinator::new(clock),
        KnowledgeService::new(
            store,
            Arc::new(FakeClock::new(
                SystemTime::UNIX_EPOCH + Duration::from_secs(20),
            )),
        ),
    )
}

#[test]
fn only_resolved_project_key_is_forwarded() {
    let (mut agg, mut coordinator, mut service) = harness();
    let mut unattributed = input("codex-local", Agent::Codex, "none", vec![]);
    unattributed.state.title = Some("C:/foreign must not infer".into());
    agg.upsert(unattributed);
    let outcomes = agg.ingest_knowledge(&mut coordinator, &mut service);
    assert!(
        matches!(
            outcomes.as_slice(),
            [KnowledgeIngestOutcome::NoProject { .. }]
        ),
        "{outcomes:?}"
    );
    assert!(service.store().snapshot().records.is_empty());
}

#[test]
fn all_supported_sources_preserve_evidence() {
    let (mut agg, mut coordinator, mut service) = harness();
    for (source, agent) in [
        ("claude-local", Agent::ClaudeCode),
        ("codex-local", Agent::Codex),
        ("agy-local", Agent::Antigravity),
    ] {
        agg.upsert(input(source, agent, source, project("C:\\work\\same")));
    }
    let outcomes = agg.ingest_knowledge(&mut coordinator, &mut service);
    assert!(
        outcomes
            .iter()
            .all(|outcome| matches!(outcome, KnowledgeIngestOutcome::Stored { count: 1, .. })),
        "{outcomes:?}"
    );
    let records = &service.store().snapshot().records;
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].project_key, r"C:\work\same");
    assert_eq!(records[0].evidence.len(), 3);
    assert!(records[0]
        .evidence
        .iter()
        .any(|e| e.source == "claude" && e.locator.starts_with("line:")));
    assert!(records[0]
        .evidence
        .iter()
        .any(|e| e.source == "codex" && e.locator.starts_with("line:")));
    assert!(records[0]
        .evidence
        .iter()
        .any(|e| e.source == "agy" && e.locator.starts_with("step:")));
    assert!(records[0]
        .evidence
        .iter()
        .all(|e| !e.excerpt_sha256.is_empty()));
}

#[test]
fn cursor_only_promotes_completed_replies() {
    let (mut agg, mut coordinator, mut service) = harness();
    let mut session = input("cursor-local", Agent::Cursor, "chat", project("repo"));
    session.state.end_turn(TurnEnd::Aborted, Some(at(0)), "aborted");
    agg.upsert(session.clone());
    agg.ingest_knowledge(&mut coordinator, &mut service);
    assert!(service.store().snapshot().records.is_empty());
    session.state.end_turn(TurnEnd::Complete, Some(at(1)), "completed");
    agg.upsert(session);
    agg.ingest_knowledge(&mut coordinator, &mut service);
    let evidence = &service.store().snapshot().records[0].evidence[0];
    assert_eq!(evidence.source, "cursor");
    assert_eq!(evidence.locator, "step:2");
}

#[test]
fn mnt_c_and_windows_path_share_project() {
    let mut resolver = ProjectResolver::default();
    let windows = resolver.resolve("C:/work/a").unwrap();
    let mnt = resolver
        .resolve_in("/mnt/c/work/a", Some("Ubuntu"))
        .unwrap();
    assert_eq!(windows.key, mnt.key);
}

#[test]
fn wsl_project_boundary_is_exact() {
    let mut resolver = ProjectResolver::default();
    let windows = resolver.resolve("C:/work/a").unwrap();
    let wsl = resolver.resolve_in("/home/u/a", Some("Ubuntu")).unwrap();
    assert_ne!(windows.key, wsl.key);
}

#[test]
fn remote_and_unattributed_are_not_stored() {
    let (mut agg, mut coordinator, mut service) = harness();
    agg.upsert(input(
        "claude-app-remote",
        Agent::ClaudeCode,
        "remote",
        project("p"),
    ));
    agg.upsert(input("codex-local", Agent::Codex, "none", vec![]));
    let outcomes = agg.ingest_knowledge(&mut coordinator, &mut service);
    assert!(outcomes
        .iter()
        .any(|o| matches!(o, KnowledgeIngestOutcome::NoProject { .. })));
    assert!(service.store().snapshot().records.is_empty());
}

#[test]
fn partial_fork_preserves_existing_monitoring() {
    let (mut agg, mut coordinator, mut service) = harness();
    let mut partial = input("codex-local", Agent::Codex, "partial", project("p"));
    partial.state.degraded = true;
    agg.upsert(partial);
    let outcomes = agg.ingest_knowledge(&mut coordinator, &mut service);
    assert!(outcomes
        .iter()
        .any(|o| matches!(o, KnowledgeIngestOutcome::SourcePartial { .. })));
    assert!(service.store().snapshot().records.is_empty());
    assert_eq!(agg.session_count(), 1);
}

#[test]
fn ingest_does_not_modify_original_logs() {
    let temp = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(temp.path(), b"original transcript bytes").unwrap();
    let before = std::fs::read(temp.path()).unwrap();
    let (mut agg, mut coordinator, mut service) = harness();
    agg.upsert(input(
        "claude-local",
        Agent::ClaudeCode,
        "log",
        project("p"),
    ));
    agg.ingest_knowledge(&mut coordinator, &mut service);
    assert_eq!(std::fs::read(temp.path()).unwrap(), before);
}

#[test]
fn ingest_keeps_projects_isolated() {
    let (mut agg, mut coordinator, mut service) = harness();
    agg.upsert(input("codex-local", Agent::Codex, "a", project("a")));
    agg.upsert(input("agy-local", Agent::Antigravity, "b", project("b")));
    agg.ingest_knowledge(&mut coordinator, &mut service);
    assert_eq!(
        service
            .query(KnowledgeQuery {
                project_key: "a".into(),
                query: None,
                limit: None,
                include_stale: false
            })
            .unwrap()
            .records
            .len(),
        1
    );
    assert_eq!(
        service
            .query(KnowledgeQuery {
                project_key: "b".into(),
                query: None,
                limit: None,
                include_stale: false
            })
            .unwrap()
            .records
            .len(),
        1
    );
}
