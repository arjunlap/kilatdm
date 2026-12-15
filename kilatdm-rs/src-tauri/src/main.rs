// KilatDM v2 — shell desktop Tauri.
// Engine + server API berjalan dalam proses yang sama; jendela memuat UI
// dashboard yang dilayani server lokal 127.0.0.1:3010 (UI tersemat di binary
// engine — kilatdm-rs/ui/, dilayani axum).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use kilatdm::engine::Engine;

const PORT: u16 = 3010;

fn main() {
    let eng = Engine::new(std::path::PathBuf::from("storage"), false);
    tauri::async_runtime::spawn(async move {
        if let Err(e) = kilatdm::server::run(eng, PORT).await {
            eprintln!("[kilatdm] server API gagal: {e}");
        }
    });
    // Tunggu server siap agar jendela tidak memuat halaman kosong saat startup.
    tauri::async_runtime::block_on(async {
        for _ in 0..150 {
            if tokio::net::TcpStream::connect(("127.0.0.1", PORT)).await.is_ok() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    });
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("gagal menjalankan KilatDM v2");
}
