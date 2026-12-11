use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, SystemTime},
};

use lens_core::{
    clock::{FakeClock, SystemClock},
    knowledge::{KnowledgeEvidence, KnowledgeKind, KnowledgeState},
    knowledge_extract::SafeKnowledgeCandidate,
    knowledge_service::KnowledgeService,
    knowledge_store::{KnowledgeStore, RealKnowledgeFs, KNOWLEDGE_FILE},
    project::ProjectResolver,
};
use serde_json::{json, Value};

const HELPER: &str = env!("CARGO_BIN_EXE_lens-knowledge");
const CLIENTS: [(&str, &str, &str); 3] = [
    (
        "codex",
        ".codex/hooks.json",
        "/hooks/SessionStart/0/hooks/0",
    ),
    (
        "claude",
        ".claude/settings.local.json",
        "/hooks/SessionStart/0/hooks/0",
    ),
    (
        "agy",
        ".agents/hooks.json",
        "/agent-session-lens/SessionStart/0",
    ),
];

fn configure(action: &str, client: &str, root: &Path) -> std::process::Output {
    Command::new(HELPER)
        .args([action, client])
        .arg(root)
        .output()
        .unwrap()
}

fn setup(action: &str, client: &str, root: &Path) {
    let output = configure(action, client, root);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn project(parent: &Path, name: &str) -> PathBuf {
    let root = parent.join(name);
    fs::create_dir_all(root.join(".git")).unwrap();
    root
}

fn project_key(root: &Path) -> String {
    ProjectResolver::default()
        .resolve(root.to_str().unwrap())
        .unwrap()
        .key
}

fn hook(path: &Path, pointer: &str) -> Value {
    let config: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    config.pointer(pointer).unwrap().clone()
}

fn startup(client: &str, cwd: &Path, root: &Path) -> Value {
    if client == "agy" {
        json!({"hookEventName": "SessionStart", "cwd": cwd, "workspacePaths": [root]})
    } else {
        json!({"hook_event_name": "SessionStart", "source": "startup", "cwd": cwd})
    }
}

fn launch(hook: &Value, appdata: &Path, input: &Value) -> Value {
    let command = hook["command"].as_str().unwrap();
    let mut command = if let Some(args) = hook["args"].as_array() {
        let mut direct = Command::new(command);
        direct.args(args.iter().map(|arg| arg.as_str().unwrap()));
        direct
    } else {
        shell(command)
    };
    let mut child = command
        .env("APPDATA", appdata)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|err| panic!("{err}: {}", String::from_utf8_lossy(&output.stdout)))
}

fn shell(command: &str) -> Command {
    #[cfg(windows)]
    let (program, arguments) = ("cmd.exe", &["/D", "/C"][..]);
    #[cfg(not(windows))]
    let (program, arguments) = ("sh", &["-c"][..]);
    let mut child = Command::new(program);
    child.args(arguments).arg(command);
    child
}

fn candidate(claim: &str) -> SafeKnowledgeCandidate {
    SafeKnowledgeCandidate {
        claim: claim.to_owned(),
        kind: KnowledgeKind::Fact,
        confidence: 0.95,
        evidence: vec![KnowledgeEvidence {
            session_uid: "fixture:private-session-id".to_owned(),
            source: "codex".to_owned(),
            locator: "line:1".to_owned(),
            excerpt: "private evidence excerpt".to_owned(),
            excerpt_sha256: "a".repeat(64),
            observed_at: "2026-01-01T00:00:00Z".to_owned(),
        }],
    }
}

#[test]
fn installed_hooks_read_latest_active_knowledge_only_for_the_bound_project() {
    let tmp = tempfile::tempdir().unwrap();
    let appdata = tmp.path().join("appdata");
    let store_dir = appdata.join("agent-session-lens");
    let a = project(tmp.path(), "A 日本語 & 'project");
    let b = project(tmp.path(), "B clone");
    let nested = project(&a, "nested");
    let subdir = a.join("src");
    fs::create_dir_all(&subdir).unwrap();
    let a_key = project_key(&a);
    let b_key = project_key(&b);

    let clock = Arc::new(FakeClock::new(
        SystemTime::now() - Duration::from_secs(181 * 86400),
    ));
    let mut old = KnowledgeService::new(
        KnowledgeStore::load(RealKnowledgeFs, &store_dir, clock.clone()),
        clock,
    );
    old.upsert(&a_key, candidate("aged test claim")).unwrap();
    let clock = Arc::new(SystemClock);
    let mut store = KnowledgeService::new(
        KnowledgeStore::load(RealKnowledgeFs, &store_dir, clock.clone()),
        clock,
    );
    let stale = store
        .upsert(&a_key, candidate("explicitly stale test claim"))
        .unwrap();
    let expired = store
        .upsert(&a_key, candidate("expired test claim"))
        .unwrap();
    let obsolete = store
        .upsert(&a_key, candidate("retracted test claim"))
        .unwrap();
    store
        .upsert(&b_key, candidate("B only test claim"))
        .unwrap();
    let latest = "A only 最新の検証結果";

    for (client, _, _) in CLIENTS {
        setup("install", client, &a);
    }
    // Save corrections after setup, with no running Lens process.
    store
        .correct(&obsolete.knowledge_id, candidate(latest))
        .unwrap();
    let mut snapshot = store.store().snapshot().clone();
    for record in &mut snapshot.records {
        if record.knowledge_id == stale.knowledge_id {
            record.state = KnowledgeState::Stale;
        } else if record.knowledge_id == expired.knowledge_id {
            record.state = KnowledgeState::Expired;
        }
    }
    let bytes = serde_json::to_vec(&snapshot).unwrap();
    let store_path = store_dir.join(KNOWLEDGE_FILE);
    fs::write(&store_path, &bytes).unwrap();

    let delivery_path = store_dir.join("knowledge-delivery.json");
    assert!(!delivery_path.exists());
    for (client, relative, pointer) in CLIENTS {
        let command = hook(&a.join(relative), pointer);
        assert_eq!(
            launch(&command, &appdata, &startup(client, &a, &a)),
            json!({})
        );
    }

    let allow_a = json!({"enabledProjects": [&a]}).to_string();
    // Windows PowerShell can prepend a UTF-8 BOM when writing JSON.
    fs::write(&delivery_path, format!("\u{feff}{allow_a}")).unwrap();
    for (client, relative, pointer) in CLIENTS {
        let command = hook(&a.join(relative), pointer);
        let same = launch(&command, &appdata, &startup(client, &subdir, &a));
        let context = same
            .pointer(if client == "agy" {
                "/injectSteps/0/systemMessage/systemMessage"
            } else {
                "/hookSpecificOutput/additionalContext"
            })
            .unwrap()
            .as_str()
            .unwrap();
        assert!(context.contains("historical reference data"));
        let claims: Value = serde_json::from_str(context.lines().last().unwrap()).unwrap();
        assert_eq!(claims, json!([latest]));

        fs::create_dir_all(b.join(relative).parent().unwrap()).unwrap();
        fs::copy(a.join(relative), b.join(relative)).unwrap();
        let cloned = hook(&b.join(relative), pointer);
        assert_eq!(
            launch(&cloned, &appdata, &startup(client, &b, &b)),
            json!({})
        );
        assert_eq!(
            launch(&command, &appdata, &startup(client, &nested, &nested)),
            json!({})
        );

        let mut wrong_event = startup(client, &a, &a);
        if client == "agy" {
            wrong_event["workspacePaths"] = json!([a, b]);
        } else {
            wrong_event["source"] = json!("resume");
        }
        assert_eq!(launch(&command, &appdata, &wrong_event), json!({}));
    }
    assert_eq!(fs::read(&store_path).unwrap(), bytes);

    let cmd = hook(&a.join(CLIENTS[0].1), CLIENTS[0].2);
    for disabled in [
        json!({"enabledProjects": [b]}).to_string(),
        "invalid delivery settings".to_owned(),
    ] {
        fs::write(&delivery_path, disabled).unwrap();
        assert_eq!(launch(&cmd, &appdata, &startup("codex", &a, &a)), json!({}));
    }

    fs::write(&delivery_path, allow_a).unwrap();
    let mut invalid = fs::File::create(&store_path).unwrap();
    invalid.write_all(b"invalid test store").unwrap();
    drop(invalid);
    assert_eq!(launch(&cmd, &appdata, &startup("codex", &a, &a)), json!({}));
    assert_eq!(fs::read(&store_path).unwrap(), b"invalid test store");
}

#[test]
fn setup_preserves_existing_client_settings_and_is_idempotent() {
    let tmp = tempfile::tempdir().unwrap();
    let root = project(tmp.path(), "project");
    for (client, relative, _) in CLIENTS {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = if client == "agy" {
            json!({"user-hooks":{"enabled":false,"SessionStart":[{"command":"user-command"}]}})
        } else {
            json!({"permissions":{"deny":["Read(.env)"]},
                   "hooks":{"SessionStart":[{"matcher":"startup","hooks":[{"command":"user-command"}]}]}})
        };
        fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
        setup("install", client, &root);
        let installed = fs::read(&path).unwrap();
        setup("install", client, &root);
        assert_eq!(fs::read(&path).unwrap(), installed);
        setup("uninstall", client, &root);
        let mut after: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        if client == "agy" {
            after.as_object_mut().unwrap().remove("agent-session-lens");
        }
        assert_eq!(after, original);
        let uninstalled = fs::read(&path).unwrap();
        setup("uninstall", client, &root);
        assert_eq!(fs::read(&path).unwrap(), uninstalled);

        fs::write(&path, b"broken config").unwrap();
        assert!(!configure("install", client, &root).status.success());
        assert_eq!(fs::read(&path).unwrap(), b"broken config");
    }
}
