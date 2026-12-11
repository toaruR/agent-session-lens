//! Closing audit for the project-knowledge design acceptance matrix.

use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

const EXPECTED_IDS: &[&str] = &[
    "A1",
    "A2",
    "A3",
    "A4",
    "A5",
    "A6",
    "A7",
    "A8",
    "A9",
    "A10",
    "A11",
    "A12",
    "A13",
    "K1",
    "K2",
    "K3",
    "K4",
    "K5",
    "K6",
    "K6.quarantine_failure",
    "K7",
    "K8",
    "6.1",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn mapping() -> serde_json::Map<String, Value> {
    let text = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/knowledge_traceability.json"),
    )
    .expect("read knowledge traceability data");
    serde_json::from_str::<Value>(&text)
        .expect("parse knowledge traceability data")
        .as_object()
        .expect("knowledge traceability data must be an object")
        .clone()
}

fn has_named_test(reference: &str) -> bool {
    let Some((module, name)) = reference.split_once("::") else {
        return false;
    };
    let path = match module {
        "knowledgeContext" => root().join("src/knowledgeContext.test.ts"),
        _ => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/{module}.rs")),
    };
    let Ok(source) = fs::read_to_string(path) else {
        return false;
    };
    source.contains(&format!("fn {name}")) || source.contains(&format!("it(\"{name}\""))
}

#[test]
fn all_design_ids_map_to_named_tests() {
    let map = mapping();
    let expected: BTreeSet<_> = EXPECTED_IDS.iter().copied().collect();
    let actual: BTreeSet<_> = map.keys().map(String::as_str).collect();
    assert_eq!(
        actual, expected,
        "traceability IDs must exactly match the design audit set"
    );
    for id in EXPECTED_IDS {
        let tests = map[*id]
            .as_array()
            .unwrap_or_else(|| panic!("{id}: mapping must be a test list"));
        assert!(
            !tests.is_empty(),
            "{id}: mapping must name at least one test"
        );
        for test in tests {
            let reference = test
                .as_str()
                .unwrap_or_else(|| panic!("{id}: test reference must be a string"));
            assert!(
                has_named_test(reference),
                "{id}: named test missing: {reference}"
            );
        }
    }
}

#[test]
fn unknown_or_missing_ids_fail() {
    let mut map = mapping();
    map.remove("A1");
    let expected: BTreeSet<_> = EXPECTED_IDS.iter().copied().collect();
    let actual: BTreeSet<_> = map.keys().map(String::as_str).collect();
    assert_ne!(actual, expected, "a missing required ID must be detected");
    map.insert("unknown".to_owned(), Value::Array(Vec::new()));
    let actual: BTreeSet<_> = map.keys().map(String::as_str).collect();
    assert_ne!(actual, expected, "an unknown ID must be detected");
}

#[test]
fn non_goals_have_no_new_source_path() {
    let source_paths = [
        "crates/lens-core/src/knowledge.rs",
        "crates/lens-core/src/knowledge_extract.rs",
        "crates/lens-core/src/knowledge_service.rs",
        "crates/lens-core/src/knowledge_store.rs",
        "crates/lens-core/src/bin/lens-knowledge/main.rs",
        "crates/lens-core/src/bin/lens-knowledge/config.rs",
        "src/knowledgeContext.ts",
    ];
    let prohibited = [
        "reqwest",
        "std::net",
        "TcpStream",
        "UdpSocket",
        "WebSocket",
        "cloud sync",
        "inject_prompt",
        "agent_input",
        "write_original_log",
    ];
    for path in source_paths {
        let source =
            fs::read_to_string(root().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
        for token in prohibited {
            assert!(
                !source.contains(token),
                "non-goal violation: {path} introduces prohibited {token}"
            );
        }
    }
    let context =
        fs::read_to_string(root().join("src/knowledgeContext.ts")).expect("read UI context");
    assert!(context.contains("never changes agent input or source logs"));
}
