// KilatDM v2 — shell desktop Tauri.
// Engine + server API + UI Next.js (export statis) berjalan dalam satu proses:
// UI disematkan ke biner via include_dir dan disajikan server lokal
// 127.0.0.1:3010 dari origin yang sama dengan API — fetch relatif /api/*
// bekerja tanpa CORS. Terhubung dengan engine unduhan multi-segmen Rust.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use include_dir::{include_dir, Dir};
use kilatdm::engine::Engine;

/// UI statis (hasil `next build` mode export) — disematkan ke biner.
static UI_DIR: Dir<'_> = include_dir!("ui");

fn main() {
    let eng = Engine::new(std::path::PathBuf::from("storage"), false);
    tauri::async_runtime::spawn(async move {
        if let Err(e) = kilatdm::server::run_with_ui(eng, 3010, Some(&UI_DIR)).await {
            eprintln!("[kilatdm] server API gagal: {e}");
        }
    });
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("gagal menjalankan KilatDM v2");
}
