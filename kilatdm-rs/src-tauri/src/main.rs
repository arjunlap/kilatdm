// KilatDM v2 — shell desktop Tauri.
// Engine + server API berjalan dalam proses yang sama; jendela memuat UI
// dashboard yang dilayani server lokal 127.0.0.1:3010 (UI tersemat di binary
// engine — kilatdm-rs/ui/, dilayani axum).
//
// Perilaku shell (beta.2):
// - tautan eksternal dibuka di browser sistem, bukan webview baru
//   (perintah `open_external`, plugin opener);
// - "Simpan file…" memakai dialog simpan native OS lalu menulis berkas
//   secara streaming dari endpoint engine (perintah `save_file_as`,
//   plugin dialog + modul `files` engine);
// - instansi tunggal: peluncuran kedua menghadirkan jendela yang sudah ada;
// - ukuran/posisi/status maksimisasi jendela diingat antar sesi
//   (plugin window-state).
//
// Perilaku shell (beta.3):
// - yt-dlp yang dibundel berdampingan dengan aplikasi (Tauri externalBin)
//   diaktifkan otomatis saat start — deteksi YouTube bekerja tanpa
//   memasang Python/yt-dlp.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use kilatdm::engine::Engine;
use kilatdm::ytdlp::{resolve_yt_dlp_from, ytdlp_candidates, YTDLP_ENV};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

const PORT: u16 = 3010;

/// Buka tautan eksternal di browser sistem — jangan pernah webview baru.
/// Hanya skema http/https yang diizinkan; skema lain (file:, javascript:, ...)
/// ditolak agar tidak menjadi celah.
#[tauri::command]
fn open_external(app: tauri::AppHandle, url: String) -> Result<(), String> {
    let url = url.trim().to_string();
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err("Tautan eksternal hanya boleh http/https".into());
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| format!("Gagal membuka browser: {e}"))
}

/// Simpan berkas hasil unduhan lewat dialog simpan native OS, lalu tulis
/// isi endpoint `GET /api/files/{id}` ke berkas tujuan secara streaming
/// (tanpa memuat seluruh berkas ke memori).
///
/// Mengembalikan `{"saved":true,"path":...,"bytes":...}` saat tersimpan,
/// atau `{"saved":false,"cancelled":true}` bila dialog dibatalkan —
/// UI menangani keduanya; di browser biasa jalur ini tidak dipakai.
#[tauri::command]
async fn save_file_as(
    app: tauri::AppHandle,
    id: String,
    filename: String,
) -> Result<serde_json::Value, String> {
    // Sanitasi nama berkas: ambil komponen terakhir dan buang pemisah jalur.
    let base = std::path::Path::new(&filename)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name: String = base
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | ':' | '\0'))
        .collect();
    let name = if name.trim().is_empty() {
        "unduhan".to_string()
    } else {
        name
    };

    // Dialog native memblokir thread pemanggil — jalankan di thread terpisah.
    let picked = {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            app.dialog()
                .file()
                .set_file_name(&name)
                .blocking_save_file()
        })
        .await
        .map_err(|e| format!("Dialog simpan gagal: {e}"))?
    };

    let Some(picked) = picked else {
        return Ok(serde_json::json!({ "saved": false, "cancelled": true }));
    };
    let dest = picked
        .into_path()
        .map_err(|e| format!("Jalur simpan tidak sah: {e}"))?;

    let api_base = format!("http://127.0.0.1:{PORT}");
    match kilatdm::files::save_endpoint_to_path(&api_base, &id, &dest).await {
        Ok(bytes) => Ok(serde_json::json!({
            "saved": true,
            "path": dest.display().to_string(),
            "bytes": bytes,
        })),
        Err(e) => Err(format!("Gagal menyimpan berkas: {e}")),
    }
}

/// Beta.3 — bundling yt-dlp: bila biner yt-dlp terbundel berdampingan dengan
/// aplikasi (Tauri `externalBin`: folder instalasi Windows, `/usr/bin` pada
/// deb/rpm/AppImage, `Contents/MacOS` pada .app), direktorinya ditempel di
/// awal `PATH` proses ini sehingga pemanggilan `yt-dlp` di grabber otomatis
/// memakai bundel — tanpa Python/pip dan tanpa konfigurasi. Variabel
/// `KILATDM_YTDLP` ikut diisi agar resolusi berlapis engine memakai jalur
/// yang sama. Bila tidak ada bundel (engine dari source), `PATH` dibiarkan.
///
/// Harus dipanggil di awal `main()`, sebelum thread engine dimulai — saat
/// proses masih satu thread, mengubah lingkungan proses adalah aman.
fn activate_bundled_ytdlp() {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()));
    // Kandidat bundel saja (tanpa custom & PATH) — resolusi berlapis engine;
    // bundel unix yang kehilangan bit eksekusi ikut dipulihkan.
    let cands = ytdlp_candidates(None, "", exe_dir.as_deref());
    let Some(bin) = resolve_yt_dlp_from(&cands) else {
        return;
    };
    let Some(dir) = bin.parent() else { return };
    let sep = if cfg!(windows) { ';' } else { ':' };
    let old = std::env::var("PATH").unwrap_or_default();
    let sudah_ada = old.split(sep).any(|p| std::path::Path::new(p) == dir);
    if !sudah_ada {
        std::env::set_var("PATH", format!("{}{sep}{}", dir.display(), old));
    }
    std::env::set_var(YTDLP_ENV, &bin);
    eprintln!("[kilatdm] yt-dlp bundel aktif: {}", bin.display());
}

fn main() {
    // Aktifkan yt-dlp bundel (bila ada) sebelum thread engine berjalan.
    activate_bundled_ytdlp();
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
        // Harus pertama: proses kedua keluar dan callback ini berjalan
        // pada instansi pertama.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        }))
        // Ukuran/posisi/status maksimisasi jendela tersimpan saat aplikasi
        // keluar dan dipulihkan saat dibuka lagi (file .window-state.json
        // di direktori konfigurasi aplikasi); tidak butuh permission IPC
        // karena seluruh siklusnya berjalan di sisi Rust.
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![open_external, save_file_as])
        .run(tauri::generate_context!())
        .expect("gagal menjalankan KilatDM v2");
}
