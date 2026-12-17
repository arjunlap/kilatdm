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
use tokio::io::{AsyncReadExt, AsyncWriteExt};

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

/// Direktori data aplikasi per-pengguna — TIDAK boleh relatif terhadap CWD.
/// Dulu "storage" relatif: saat diluncurkan dari Start Menu (CWD = folder
/// Program Files) tulisan gagal karena butuh admin, dan antar peluncuran
/// CWD bisa berubah sehingga tasks.json/unduhan “hilang”.
/// Override manual via env `KILATDM_DATA` untuk kebutuhan pemindahan.
fn app_data_dir() -> std::path::PathBuf {
    if let Ok(base) = std::env::var("KILATDM_DATA") {
        if !base.trim().is_empty() {
            return std::path::PathBuf::from(base);
        }
    }
    let fallback = std::path::PathBuf::from("storage");
    if cfg!(windows) {
        std::env::var("APPDATA")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|b| std::path::PathBuf::from(b).join("KilatDM"))
            .unwrap_or(fallback)
    } else if cfg!(target_os = "macos") {
        std::env::var("HOME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|h| std::path::PathBuf::from(h).join("Library/Application Support/KilatDM"))
            .unwrap_or(fallback)
    } else {
        let base = std::env::var("XDG_DATA_HOME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var("HOME")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
                    .map(|h| std::path::PathBuf::from(h).join(".local/share"))
            });
        base.map(|b| b.join("kilatdm")).unwrap_or(fallback)
    }
}

/// Migrasi sekali jalan: bila folder data baru belum punya tasks.json tapi
/// folder lama "storage" di CWD punya, salin seluruh isinya (tasks.json +
/// unduhan) ke lokasi baru. Folder lama dibiarkan apa adanya (berkas lama
/// tetap valid untuk path yang tersimpan). Idempoten: hanya jalan bila
/// tasks.json belum ada di tujuan.
fn migrate_legacy_storage(target: &std::path::Path) {
    let legacy = std::path::Path::new("storage");
    let dst_tasks = target.join("tasks.json");
    let src_tasks = legacy.join("tasks.json");
    if dst_tasks.exists() || !src_tasks.exists() {
        return;
    }
    if copy_dir_recursive(legacy, target).is_err() {
        eprintln!("[kilatdm] migrasi folder data lama gagal — data tetap di ./storage");
    } else {
        eprintln!(
            "[kilatdm] data dipindahkan dari ./storage ke {}",
            target.display()
        );
    }
}

fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

fn main() {
    // Aktifkan yt-dlp bundel (bila ada) sebelum thread engine berjalan.
    activate_bundled_ytdlp();
    let data = app_data_dir();
    migrate_legacy_storage(&data);
    // Engine::new men-spawn dua interval tick (sampling kecepatan 1 dtk +
    // dinamika demo 250 ms) via tokio::spawn — WAJIB dipanggil di dalam
    // konteks runtime Tokio (kontrak di engine.rs). Dulu dipanggil telanjang
    // di sini: tokio::spawn panic "there is no reactor running" di thread
    // main sebelum jendela terbuka, di semua platform desktop (bug terbawa
    // sejak scaffold v2 pertama; laporan pertama: Mac Intel, v2.0.3). CI
    // tidak menangkapnya karena CLI memakai #[tokio::main] dan test unit
    // #[tokio::test] — keduanya menyediakan konteks runtime. block_on
    // memasuki runtime global Tauri; dua tick berjalan di runtime yang sama
    // dengan server API dan handler perintah shell.
    let eng = tauri::async_runtime::block_on(async { Engine::new(data, false) });
    tauri::async_runtime::spawn(async move {
        if let Err(e) = kilatdm::server::run(eng, PORT).await {
            eprintln!("[kilatdm] server API gagal: {e}");
            // Tanpa API lokal jendela hanya memuat halaman kosong (atau
            // konten proses lain yang kebetulan menempati port) — keluar
            // daripada menampilkan UI mati.
            std::process::exit(1);
        }
    });
    // Tunggu server siap; verifikasi identitas lewat GET /api/tasks agar
    // proses asing yang menempati port 3010 tidak dianggap engine.
    tauri::async_runtime::block_on(async {
        for _ in 0..150 {
            let ready = tokio::time::timeout(
                std::time::Duration::from_millis(1500),
                async {
                    // Kembalikan bool murni (bukan Result) agar cocok dengan
                    // unwrap_or bila timeout habis.
                    match tokio::net::TcpStream::connect(("127.0.0.1", PORT)).await {
                        Ok(mut stream) => {
                            let req = format!(
                                "GET /api/tasks HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nConnection: close\r\n\r\n"
                            );
                            if stream.write_all(req.as_bytes()).await.is_err() {
                                return false;
                            }
                            let mut buf = Vec::new();
                            if stream.read_to_end(&mut buf).await.is_err() {
                                return false;
                            }
                            String::from_utf8_lossy(&buf).contains("\"tasks\"")
                        }
                        Err(_) => false,
                    }
                },
            )
            .await
            .unwrap_or(false);
            if ready {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        eprintln!("[kilatdm] engine tidak siap di 127.0.0.1:{PORT} — keluar");
        std::process::exit(1);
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
