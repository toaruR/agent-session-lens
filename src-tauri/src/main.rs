#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod commands;
mod ingest;
mod open;
mod state;
mod title_settings;
mod wsl;

use commands::{
    correct_knowledge, editors_without_title_path, focus_project, get_health, get_project_detail,
    get_project_knowledge, get_session_knowledge_context, get_session_tokens, install_title_path,
    list_projects, project_action, reveal_project, set_distro_enabled, set_source_root,
};
use lens_core::aggregator::Aggregator;
use lens_core::clock::SystemClock;
use lens_core::ipc::Phase;
use lens_core::knowledge_extract::KnowledgeCoordinator;
use lens_core::knowledge_service::KnowledgeService;
use lens_core::knowledge_store::{KnowledgeStore, RealKnowledgeFs};
use lens_core::settings::{RealFs, SettingsStore};
use state::{lock, settings_dir, Shared, Worker};
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use tauri::{Manager, RunEvent};

fn main() {
    let clock = Arc::new(SystemClock);
    let config_dir = settings_dir();
    let shared = Shared {
        agg: Mutex::new(Aggregator::new(clock.clone())),
        phase: Mutex::new(Phase::NotStarted),
        health: Mutex::new(Vec::new()),
        store: Mutex::new(SettingsStore::load(RealFs, config_dir.clone())),
        known_distros: Mutex::new(Vec::new()),
        known_sources: Mutex::new(Vec::new()),
        session_paths: Mutex::new(Default::default()),
        tokens: Mutex::new(lens_core::tokens::TokenCache::load(
            config_dir.join("session-tokens.json"),
        )),
        knowledge: Mutex::new(KnowledgeService::new(
            KnowledgeStore::load(RealKnowledgeFs, config_dir, clock.clone()),
            clock.clone(),
        )),
        knowledge_coordinator: Mutex::new(KnowledgeCoordinator::new(clock)),
    };
    let stop = Arc::new(AtomicBool::new(false));

    let worker_stop = stop.clone();
    let app = tauri::Builder::default()
        // 必ず最初に登録する。2 個目の起動は既存ウィンドウを前面化して即終了する。
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .manage(shared)
        .manage(Worker {
            stop: stop.clone(),
            handle: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![
            list_projects,
            get_project_detail,
            get_health,
            get_session_tokens,
            set_distro_enabled,
            set_source_root,
            reveal_project,
            project_action,
            focus_project,
            editors_without_title_path,
            install_title_path,
            get_project_knowledge,
            get_session_knowledge_context,
            correct_knowledge
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let h = std::thread::Builder::new()
                .name("asl-ingest".into())
                .spawn(move || ingest::ingest(handle, worker_stop))?;
            *lock(&app.state::<Worker>().handle) = Some(h);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build tauri app");

    app.run(|app, event| match event {
        RunEvent::ExitRequested { .. } => {
            app.state::<Worker>().stop.store(true, Ordering::Relaxed);
        }
        RunEvent::Exit => {
            let w = app.state::<Worker>();
            w.stop.store(true, Ordering::Relaxed);
            let h = lock(&w.handle).take();
            if let Some(h) = h {
                let _ = h.join();
            }
        }
        _ => {}
    });
}
