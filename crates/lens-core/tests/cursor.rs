use chrono::{DateTime, Utc};
use lens_core::{
    change_detector::ChangeDetector,
    clock::FakeClock,
    model::{Agent, Completeness, SourceState, StatusValue},
    tokens::TokenCache,
    Engine, SourceConfig,
};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

const NOW: i64 = 1_800_000_000_000;

fn now() -> DateTime<Utc> {
    DateTime::from_timestamp_millis(NOW).unwrap()
}

fn setup() -> (tempfile::TempDir, SourceConfig, Connection) {
    let tmp = tempfile::tempdir().unwrap();
    let src = SourceConfig {
        id: "cursor-local".into(),
        agent: Agent::Cursor,
        root: tmp.path().to_path_buf(),
    };
    let db = Connection::open(src.root.join("state.vscdb")).unwrap();
    db.execute_batch(
        "CREATE TABLE composerHeaders (composerId TEXT PRIMARY KEY, value TEXT, createdAt INTEGER,
         lastUpdatedAt INTEGER, isArchived INTEGER DEFAULT 0, isSubagent INTEGER DEFAULT 0);
         CREATE TABLE cursorDiskKV (key TEXT PRIMARY KEY, value TEXT);",
    )
    .unwrap();
    (tmp, src, db)
}

fn header(db: &Connection, id: &str, at: i64, data: Value) {
    db.execute(
        "INSERT OR REPLACE INTO composerHeaders(composerId,value,createdAt,lastUpdatedAt)
        VALUES(?1,?2,?3,?3)",
        params![id, data.to_string(), at],
    )
    .unwrap();
}

fn put(db: &Connection, key: &str, data: Value) {
    db.execute(
        "INSERT OR REPLACE INTO cursorDiskKV VALUES(?1,?2)",
        params![key, data.to_string()],
    )
    .unwrap();
}

#[test]
fn follows_live_wal_then_completed_turn_in_same_project() {
    let (_tmp, src, db) = setup();
    let clock = Arc::new(FakeClock::new(now().into()));
    let mut detector = ChangeDetector::for_source(&src, clock.clone());
    let path = src.root.join("state.vscdb");
    let mut engine = Engine::new(vec![src.clone()]).with_clock(clock.clone());
    engine.rescan();
    engine.process_all();
    let mut agg = engine.new_aggregator();
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;")
        .unwrap();
    let mut h = json!({"name":"Session","unfinishedRunAt":NOW-3000,"agentLocation":{"type":"local"},
        "workspaceIdentifier":{"uri":{"scheme":"file","fsPath":"D:\\work\\my-project"}}});
    header(&db, "a", NOW - 3000, h.clone());
    put(
        &db,
        "composerData:a",
        json!({"status":"aborted","headerLog":{"chunkCount":1,"count":2}}),
    );
    put(
        &db,
        "composerConvHeaders:a:000000",
        json!([
            {"type":1,"bubbleId":"q","grouping":{"hasText":true}},
            {"type":2,"bubbleId":"t","grouping":{"toolFormerStatus":"loading"},"startedAtMs":NOW}
        ]),
    );
    put(&db, "bubbleId:a:q", json!({"text":"check TOKEN=private"}));
    put(
        &db,
        "bubbleId:a:t",
        json!({"toolFormerData":{"name":"shell","rawArgs":"{\"command\":\"cargo test\"}"}}),
    );
    put(&db, "bubbleId:a:deleted", json!({"text":"pruned branch"}));
    clock.advance(Duration::from_secs(2));
    let changed = detector.tick().hot_changed;
    assert_eq!(changed, std::slice::from_ref(&path));
    engine.mark_dirty(&changed[0]);
    engine.process_all();
    engine.sync_aggregator(&mut agg);
    let row = &agg.list_projects()[0];
    assert!(row.updating);
    assert_eq!(row.agents, [Agent::Cursor]);
    assert_eq!(row.key, r"d:\work\my-project");
    let session = &agg.project_detail(&row.key).unwrap().sessions[0];
    assert_eq!(session.status.value, StatusValue::Running);
    assert_eq!(session.current_task.title.as_deref(), Some("Session"));
    assert_eq!(
        session.current_task.last_user_message.as_deref(),
        Some("check TOKEN=[REDACTED]")
    );
    assert_eq!(
        session.current_task.active_tool.as_ref().unwrap().input,
        "cargo test"
    );
    assert!(session.current_task.last_assistant_message.is_none());
    assert_eq!(engine.snapshot(now()).sessions[0].metrics.tool_calls, 1);

    h.as_object_mut().unwrap().remove("unfinishedRunAt");
    header(&db, "a", NOW - 3000, h);
    put(
        &db,
        "composerData:a",
        json!({"status":"completed","fullConversationHeadersOnly":[],
        "headerLog":{"chunkCount":2,"count":3}}),
    );
    put(
        &db,
        "composerConvHeaders:a:000001",
        json!([{"type":2,"bubbleId":"reply",
        "createdAt":now().to_rfc3339(),"grouping":{"hasText":true}}]),
    );
    put(
        &db,
        "bubbleId:a:reply",
        json!({"text":"Tests passed", "tokenCount":{"inputTokens":0,"outputTokens":0}}),
    );
    clock.advance(Duration::from_secs(2));
    assert_eq!(detector.tick().hot_changed, std::slice::from_ref(&path));
    let before: i64 = db
        .query_row("PRAGMA data_version", [], |row| row.get(0))
        .unwrap();
    engine.mark_dirty(&src.root.join("state.vscdb-wal"));
    engine.process_all();
    engine.sync_aggregator(&mut agg);
    assert_eq!(agg.session_count(), 1);
    let session = agg.session("cursor-local:a").unwrap();
    assert_eq!(session.status.value, StatusValue::WaitingInput);
    assert_eq!(session.last_activity_at, Some(now().to_rfc3339()));
    assert_eq!(
        session.current_task.last_assistant_message.as_deref(),
        Some("Tests passed")
    );
    assert!(session.current_task.active_tool.is_none());
    assert_eq!(session.health.completeness, Completeness::Complete);
    let mut cache = TokenCache::load(src.root.join("cache.json"));
    assert!(cache
        .get("cursor-local:a", "a", Agent::Cursor, &path)
        .unwrap()
        .is_none());
    let after: i64 = db
        .query_row("PRAGMA data_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(before, after);
    db.execute("DELETE FROM composerHeaders", []).unwrap();
    engine.rescan();
    engine.process_all();
    engine.sync_aggregator(&mut agg);
    assert_eq!(agg.session_count(), 0);
}

#[test]
fn older_inline_index_ignores_drafts_cloud_archives_and_old_sessions() {
    let (_tmp, src, db) = setup();
    let mut engine =
        Engine::new(vec![src.clone()]).with_clock(Arc::new(FakeClock::new(now().into())));
    for (id, h) in [
        (
            "chat",
            json!({"workspaceIdentifier":{"uri":{"external":"file:///c%3A/work/sample%20folder"}}}),
        ),
        ("draft", json!({"isDraft":true})),
        ("cloud", json!({"agentLocation":{"type":"cloud"}})),
        ("old", json!({})),
        ("archive", json!({})),
        ("empty", json!({"isEphemeral":true})),
    ] {
        header(
            &db,
            id,
            if id == "old" { NOW - 864_000_000 } else { NOW },
            h,
        );
        put(
            &db,
            &format!("composerData:{id}"),
            json!({"status":"error","fullConversationHeadersOnly":[{"type":1,"bubbleId":"q"}]}),
        );
        put(&db, &format!("bubbleId:{id}:q"), json!({"text":"question"}));
    }
    db.execute(
        "UPDATE composerHeaders SET isArchived=1 WHERE composerId='archive'",
        [],
    )
    .unwrap();
    std::fs::create_dir(src.root.join("extension")).unwrap();
    std::fs::write(src.root.join("extension/state.vscdb"), "irrelevant").unwrap();
    engine.rescan();
    engine.process_all();
    let snap = engine.snapshot(now());
    assert_eq!(snap.sources[0].files_tracked, 1);
    assert_eq!(snap.sessions.len(), 1);
    let s = &snap.sessions[0];
    assert_eq!(s.native_id, "chat");
    assert_eq!(s.projects[0].key, r"c:\work\sample folder");
    assert_eq!(s.current_task.title.as_deref(), Some("question"));
    assert_eq!(s.status.value, StatusValue::Error);
}

#[test]
fn missing_chunks_are_partial_and_unsupported_schema_is_visible() {
    let (_tmp, src, db) = setup();
    header(&db, "chat", NOW, json!({}));
    put(
        &db,
        "composerData:chat",
        json!({"status":"completed","headerLog":{"chunkCount":1,"count":1}}),
    );
    let mut engine = Engine::new(vec![src]).with_clock(Arc::new(FakeClock::new(now().into())));
    engine.rescan();
    engine.process_all();
    let s = &engine.snapshot(now()).sessions[0];
    assert_eq!(s.health.completeness, Completeness::Partial);
    assert_eq!(s.status.value, StatusValue::Unknown);
    db.execute_batch("DROP TABLE cursorDiskKV").unwrap();
    engine.rescan();
    engine.process_all();
    assert_eq!(
        engine.snapshot(now()).sources[0].state,
        SourceState::UnsupportedSchema
    );
}

#[test]
#[ignore = "requires a local Cursor desktop session and LENS_CURSOR_SESSION_ID"]
fn real_cursor_session() {
    let id = std::env::var("LENS_CURSOR_SESSION_ID").unwrap();
    let sources = lens_core::default_sources()
        .into_iter()
        .filter(|s| s.agent == Agent::Cursor)
        .collect();
    let mut engine = Engine::new(sources);
    engine.rescan();
    engine.process_all();
    let snap = engine.snapshot(Utc::now());
    assert_eq!(snap.sources[0].state, SourceState::Ok);
    let matches: Vec<_> = snap.sessions.iter().filter(|s| s.native_id == id).collect();
    assert_eq!(matches.len(), 1);
    let mut agg = engine.new_aggregator();
    engine.sync_aggregator(&mut agg);
    let s = agg.session(&matches[0].session_uid).unwrap();
    assert_eq!(s.projects.len(), 1);
    assert!(s.current_task.title.is_some());
    assert!(s.current_task.last_user_message.is_some());
    assert!(s.current_task.last_assistant_message.is_some());
    assert_eq!(s.health.completeness, Completeness::Complete);
    if let Ok(expected) = std::env::var("LENS_CURSOR_TITLE") {
        assert!(s.current_task.title.as_deref() == Some(expected.as_str()));
    }
    if let Ok(expected) = std::env::var("LENS_CURSOR_PROJECT") {
        assert!(s.projects[0].key == lens_core::project::normalize(&expected, None).unwrap().key);
        assert!(agg
            .project_detail(&s.projects[0].key)
            .unwrap()
            .sessions
            .iter()
            .any(|row| row.session_uid == s.session_uid));
    }
    println!(
        "matched=1 tools={} status={:?} last_activity={:?}",
        matches[0].metrics.tool_calls, s.status.value, s.last_activity_at
    );
}
