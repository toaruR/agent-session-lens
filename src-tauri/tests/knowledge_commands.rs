//! Shell wiring regression checks.  These deliberately inspect the binary entry points: Tauri
//! commands live in the binary crate, while the command semantics are covered by lens-core IPC
//! tests using a temporary `KnowledgeStore`.

use std::{fs, path::PathBuf};

fn source(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src").join(name);
    fs::read_to_string(path).unwrap()
}

#[test]
fn startup_uses_settings_config_directory() {
    let main = source("main.rs");
    assert!(main.contains("let config_dir = settings_dir();"));
    assert!(main.contains("KnowledgeStore::load(RealKnowledgeFs, config_dir,"));
}

#[test]
fn all_knowledge_commands_are_registered() {
    let main = source("main.rs");
    for command in [
        "get_project_knowledge",
        "get_session_knowledge_context",
        "correct_knowledge",
    ] {
        assert!(main.contains(command), "missing {command}");
    }
}

#[test]
fn disabled_store_isolates_existing_runtime_features() {
    let ingest = source("ingest.rs");
    assert!(ingest.contains("let _ = agg.ingest_knowledge"));
    assert!(ingest.contains("agg.tick();"));
    let state = source("state.rs");
    assert!(state.contains("knowledge: Mutex<KnowledgeService<RealKnowledgeFs>>"));
}

#[test]
fn runtime_test_uses_temp_store() {
    // The core command tests construct a tempfile-backed store and exercise command failures
    // without accessing the user's configured knowledge file.
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../crates/lens-core/tests/knowledge_ipc.rs");
    let core = fs::read_to_string(path).unwrap();
    assert!(core.contains("tempfile::tempdir()"));
    assert!(core.contains("KnowledgeStore::load"));
}
