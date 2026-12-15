// KilatDM v2 — shell desktop Tauri.
// Engine + server API berjalan dalam proses yang sama; jendela memuat UI
// dari server lokal 127.0.0.1:3010 (untuk sekarang: halaman stub + API;
// penyematan UI Next.js penuh disiapkan di v2.1).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use kilatdm::engine::Engine;

fn main() {
    let eng = Engine::new(std::path::PathBuf::from("storage"), false);
    tauri::async_runtime::spawn(async move {
        if let Err(e) = kilatdm::server::run(eng, 3010).await {
            eprintln!("[kilatdm] server API gagal: {e}");
        }
    });
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("gagal menjalankan KilatDM v2");
}
