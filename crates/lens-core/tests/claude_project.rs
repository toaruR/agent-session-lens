//! Claude desktop app project threads (architecture-v5 section 5). Synthetic fixtures only.

use chrono::{DateTime, Duration, Utc};
use lens_core::engine::{Engine, SourceConfig};
use lens_core::model::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

struct Env {
    _tmp: tempfile::TempDir,
    projects: PathBuf,
    app: PathBuf,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let projects = tmp.path().join("projects");
    let app = tmp.path().join("Claude");
    fs::create_dir_all(projects.join("enc")).unwrap();
    fs::create_dir_all(app.join("local-agent-mode-sessions")).unwrap();
    fs::create_dir_all(app.join("claude-code-sessions").join("org").join("acct")).unwrap();
    Env { projects, app, _tmp: tmp }
}

fn engine(e: &Env) -> Engine {
    Engine::new(vec![
        SourceConfig { id: "claude-local".into(), agent: Agent::ClaudeCode, root: e.projects.clone() },
        SourceConfig { id: "claude-app-remote".into(), agent: Agent::ClaudeCode, root: e.app.join("local-agent-mode-sessions") },
    ])
}

fn write_log(e: &Env, lines: &[Value]) {
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    fs::write(e.projects.join("enc").join("s.jsonl"), text).unwrap();
}

fn write_app(e: &Env, text: &str) {
    fs::write(e.app.join("claude-code-sessions").join("org").join("acct").join("local_1.json"), text).unwrap();
}

fn app_json(title: &str) -> String {
    json!({"cliSessionId":"s","title":title,"remoteControlSpawn":{"projectThreadChild":true}}).to_string()
}

fn session(eng: &mut Engine) -> UnifiedSession {
    eng.rescan();
    eng.process_all();
    eng.snapshot(Utc::now()).sessions.into_iter().find(|s| s.native_id == "s").unwrap()
}

fn at(sec: i64) -> DateTime<Utc> {
    Utc::now() - Duration::seconds(100 - sec)
}

fn user(sec: i64, text: &str) -> Value {
    json!({"type":"user","sessionId":"s","timestamp":at(sec).to_rfc3339(),"cwd":"/w/repo","message":{"role":"user","content":text}})
}

fn wake(sec: i64, text: &str) -> Value {
    user(sec, &format!("<wake reason=\"mention\"><project id=\"c\"><message trigger=\"true\" from=\"human\" id=\"m\">{text}</message></project></wake>"))
}

fn assistant(sec: i64, block: Value, stop: &str) -> Value {
    json!({"type":"assistant","sessionId":"s","timestamp":at(sec).to_rfc3339(),"message":{"role":"assistant","content":[block],"stop_reason":stop}})
}

fn post(sec: i64, text: &str) -> Value {
    assistant(sec, json!({"type":"tool_use","id":format!("t{sec}"),"name":"mcp__hearthbot__post_message","input":{"text":text}}), "tool_use")
}

fn text(sec: i64, text: &str) -> Value {
    assistant(sec, json!({"type":"text","text":text}), "end_turn")
}

#[test]
fn request_and_posted_reply_are_shown() {
    let e = env();
    write_log(&e, &[wake(1, "版を上げて"), post(2, "上げました"), text(3, "Nothing left to do.")]);
    let s = session(&mut engine(&e));
    let t = &s.current_task;
    assert_eq!(t.last_user_message.as_deref(), Some("版を上げて"));
    assert_eq!(t.last_assistant_message.as_deref(), Some("上げました"));
    assert_eq!(t.title.as_deref(), Some("版を上げて"));
    assert_eq!(s.status.value, StatusValue::WaitingInput);
}

#[test]
fn next_turn_without_a_post_shows_its_final_text() {
    let e = env();
    let relay = "<relay from=\"coordinator\" session=\"x\"><note>続けて</note></relay>";
    write_log(&e, &[wake(1, "a"), post(2, "一回目"), text(3, "memo"), user(4, relay), text(5, "二回目")]);
    let t = session(&mut engine(&e)).current_task;
    assert_eq!(t.last_user_message.as_deref(), Some("続けて"));
    assert_eq!(t.last_assistant_message.as_deref(), Some("二回目"));
}

#[test]
fn compaction_summary_is_not_a_request() {
    let e = env();
    let mut summary = user(2, "This session is being continued from a previous conversation.");
    summary["isCompactSummary"] = json!(true);
    write_log(&e, &[wake(1, "依頼"), summary]);
    assert_eq!(session(&mut engine(&e)).current_task.last_user_message.as_deref(), Some("依頼"));
}

#[test]
fn thread_name_comes_from_the_app_and_follows_changes() {
    let e = env();
    write_log(&e, &[wake(1, "依頼"), json!({"type":"ai-title","sessionId":"s","aiTitle":"Local session (from a project)"})]);
    let mut eng = engine(&e);
    // The placeholder name never hides the request.
    write_app(&e, &app_json("Local session (from a project)"));
    assert_eq!(session(&mut eng).current_task.title.as_deref(), Some("依頼"));
    write_app(&e, &app_json("スレッド名"));
    assert_eq!(session(&mut eng).current_task.title.as_deref(), Some("スレッド名"));
    // A file caught mid-write keeps the last good name.
    write_app(&e, "{\"cliSessionId\":");
    assert_eq!(session(&mut eng).current_task.title.as_deref(), Some("スレッド名"));
}

#[test]
fn rename_in_the_thread_wins_over_the_app_name() {
    let e = env();
    write_app(&e, &app_json("古い名前"));
    let rename = json!({"type":"tool_use","id":"r","name":"mcp__hearthbot__rename_thread","input":{"title":"新しい名前"}});
    write_log(&e, &[wake(1, "依頼"), assistant(2, rename, "tool_use")]);
    assert_eq!(session(&mut engine(&e)).current_task.title.as_deref(), Some("新しい名前"));
}

#[test]
fn meta_relay_that_starts_a_thread_beats_the_older_wake_message() {
    let e = env();
    let mut relay = user(1, "<relay from=\"coordinator\" reason=\"spawn\"><cited id=\"2\" author=\"user\" at=\"2026-12-27T03:45:28Z\">リリースして</cited></relay>");
    relay["isMeta"] = json!(true);
    let old = user(2, "<wake reason=\"mention\"><message from=\"human\" id=\"1\" sent-at=\"2026-12-20T05:18:02Z\">付けたい</message></wake>");
    write_log(&e, &[relay, old]);
    let t = session(&mut engine(&e)).current_task;
    assert_eq!(t.last_user_message.as_deref(), Some("リリースして"));
    assert_eq!(t.title.as_deref(), Some("リリースして"));
}

#[test]
fn user_message_replaces_a_title_taken_from_a_note() {
    let e = env();
    let mut note = user(1, "<relay from=\"coordinator\"><note>Investigate first</note></relay>");
    note["isMeta"] = json!(true);
    write_log(&e, &[note.clone()]);
    let mut eng = engine(&e);
    assert_eq!(session(&mut eng).current_task.title.as_deref(), Some("Investigate first"));
    write_log(&e, &[note, wake(2, "調べて")]);
    assert_eq!(session(&mut eng).current_task.title.as_deref(), Some("調べて"));
}
