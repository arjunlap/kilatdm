# KilatDM v2 — engine Rust murni (alpha)

Fondasi **KilatDM v2**: inti download manager yang ditulis ulang dari
TypeScript ke **Rust murni** (tokio + reqwest/rustls + axum), tanpa runtime
Node. Ini adalah langkah pertama jalur yang disepakati: engine Rust sekarang,
shell **Tauri** berikutnya — UI React yang ada tetap dipakai.

Versi: `2.0.0-alpha.1` · Lisensi: MIT · Rust stable ≥ 1.85

## Status porting

| Kemampuan versi TS (v1) | v2 Rust |
| --- | --- |
| Multi-koneksi 8–32 per file (pecah Range) | ✅ |
| Kumpulan koneksi adaptif (mengecil saat 429/5xx, tumbuh saat stabil) | ✅ |
| Retry per segmen (maks 14, reset saat ada kemajuan) + keep-alive + timeout aliran 20 dtk | ✅ |
| Lanjut (resume) setelah restart + pre-alokasi berkas | ✅ |
| Pause / resume / cancel / retry / hapus | ✅ |
| Pembatas kecepatan global (KB/s) | ✅ |
| Watchdog koneksi macet (2 menit tanpa data) | ✅ |
| Sampling kecepatan 1 detik + grafik (history 180 titik) | ✅ |
| Mode demo untuk UI | ✅ |
| Penahan SSRF dua lapis (pola host/IP + resolusi DNS, cek tiap hop redirect) | ✅ |
| Kategori berkas (ekstensi + MIME) | ✅ |
| Persistensi tasks.json atomik | ✅ |
| **Fitur MDM:** mirror multi-sumber (rotasi round-robin) | ✅ |
| **Fitur MDM:** penjadwal mulai otomatis (`scheduledAt`) | ✅ |
| **Fitur MDM:** aturan per-situs (UA/Referer/header/maks koneksi) | ✅ |
| **Fitur MDM:** diagnosa kegagalan berbahasa Indonesia | ✅ |
| **Fitur MDM:** ekspor/impor setelan & daftar (`/api/backup`) | ✅ |
| **Fitur MDM:** unduh hasil via API (`/api/files/{id}`, dukungan Range) | ✅ |
| Grabber: X/Twitter (syndication CDN + fxtwitter), TikTok (aweme + tikwm), HTML generik, tautan langsung | ✅ |
| Grabber: YouTube | ⏳ v2.2 (pipeline player + decipher) |
| Shell desktop (Tauri menggantikan Electron) | ✅ UI Next.js tersemat, satu proses tanpa CORS |
| Build CI 3 platform + rilis otomatis saat tag `v2*` | ✅ |

## Bangun & jalankan

```bash
cargo build --release
# Server API + UI (menggantikan backend Next.js):
./target/release/kilatdm serve --port 3001 --data storage
# CLI:
./target/release/kilatdm add <url> [mirror2 ...] --name berkas --data storage
./target/release/kilatdm list --data storage
```

Uji: `cargo test` — 16 unit + 5 integrasi (loopback penuh, tanpa jaringan;
satu test live Twitter dijalankan manual: `cargo test -- --ignored`).

## Shell Tauri (`src-tauri/`)

UI Next.js dibangun sebagai export statis (`bash tools/build_tauri_ui.sh`,
dari root repo) dan **disematkan ke biner** via `include_dir` di `src-tauri/ui/`.
Server axum menyajikan UI dari origin yang sama dengan API (`127.0.0.1:3010`),
sehingga semua fetch relatif `/api/*` bekerja tanpa CORS.

## API (kontrak identik dengan v1 TS)

| Endpoint | Metode | Catatan |
| --- | --- | --- |
| `/api/tasks` | GET | `{tasks, settings, history, globalSpeedBps, totals, serverTime}` |
| `/api/tasks` | POST | `{url, filename?, mirrors?, scheduledAt?}` → `{task}`; upstream gagal → 502 |
| `/api/tasks/{id}` | PATCH | `{action: pause\|resume\|cancel\|retry\|remove}` |
| `/api/tasks/{id}` | DELETE | hapus task + berkas parsial |
| `/api/settings` | GET/PUT | field `speedLimitKBps` dipertahankan (kontrak lama) |
| `/api/demo` | POST | `{sizeMB, name?}` |
| `/api/backup` | GET/POST | ekspor/impor setelan + daftar (baru) |
| `/api/grab` | POST | `{url}` → deteksi video/audio (Twitter/TikTok/HTML/direct) |
| `/api/files/{id}` | GET | unduh hasil, `Range` → 206, file belum siap → 409 |
| `/` | GET | UI tersemat (bila dijalankan via shell Tauri) |

Field baru yang ditambahkan ke `task` (additive, UI lama mengabaikannya):
`mirrors[]`, `scheduledAt`, `diagnosis`.

## Arsitektur

```
src/
  main.rs       CLI (serve / add / list)
  server.rs     axum — kontrak API v1 + /api/backup, /api/grab, /api/files,
                penyaji UI statis tersemat, CORS longgar
  engine.rs     antrean, penjadwal, sampling/watchdog tick, persistensi,
                transisi status, nama berkas, backup
  pool.rs       pool koneksi adaptif per segmen, retry, redirect manual
                (SSRF per hop), rotasi mirror, limiter global
  grabber.rs    port lib/grabber.ts: Twitter (syndication+vmap+fxtwitter),
                TikTok (aweme+tikwm), HTML generik, tautan langsung, SSRF
  ssrf.rs       penahan SSRF dua lapis (pola host/IP + resolusi DNS)
  categories.rs kategori ekstensi/MIME (port lib/categories.ts)
  types.rs      tipe JSON camelCase (kontrak UI v1) + field baru
src-tauri/      shell desktop: UI Next.js tersemat (include_dir), satu proses
```

Konkurensi: registry `RwLock<HashMap<id, Arc<Mutex<TaskShared>>>>`; satu
`CancellationToken` per eksekusi (pengganti counter `gen` di TS); worker per
segmen memegang handle berkasnya sendiri (tanpa race pause→resume versi TS);
aturan kunci konsisten task→rng, tidak pernah sebaliknya.

## Benchmark (sandbox 2 vCPU, 113 MB, 8 koneksi)

| Implementasi | Waktu | Puncak RSS |
| --- | --- | --- |
| Node + undici (engine v1) | 2,45 s | 87,6 MiB |
| Spike Rust (CLI) | 0,80 s | 19,6 MiB |
| **Engine v2 (server ini)** | — | integritas md5 identik dengan keduanya |

Binari release: ±7,2 MB (installer Electron v1: ±85 MB).

## Peta jalan ke rilis v2.0.0

Selesai di v2.0.0-alpha.1:

1. **Shell Tauri** — UI Next.js tersemat (include_dir), engine + API + UI
   dalam satu proses, jendela memuat `127.0.0.1:3010` (origin sama, tanpa CORS).
2. **Jembatan UI** — mirror, penjadwal, diagnosa, aturan per-situs, `/api/backup`.
3. **Port grabber** — Twitter/X (syndication + fxtwitter), TikTok (aweme +
   tikwm), HTML generik, tautan langsung; semua lewat penahan SSRF.
4. **CI 3 platform** — test + build + artifact, cek shell Tauri (Linux),
   dan rilis otomatis engine per-platform saat tag `v2*` dipush.

Berikutnya (v2.2): pipeline YouTube (parser player + decipher, atau via
yt-dlp eksternal), bundle installer Tauri per platform, ikon & branding v2.
