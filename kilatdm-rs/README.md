# KilatDM v2 — engine Rust murni (beta)

Fondasi **KilatDM v2**: inti download manager yang ditulis ulang dari
TypeScript ke **Rust murni** (tokio + reqwest/rustls + axum), tanpa runtime
Node — kini termasuk **UI dashboard tersemat** (v2.1), **grabber media**
(v2.2), **penyajian berkas hasil unduhan** (v2.3), dan **bundling installer
otomatis 3 platform via CI** (Tauri).

Versi: `2.0.0-beta.1` · Lisensi: MIT · Rust stable ≥ 1.85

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
| **v2.1:** UI dashboard tersemat (statistik, grafik kecepatan, dialog add/settings, tema) | ✅ |
| **v2.1:** UI dilayani engine (`/`, `/styles.css`, `/app.js` — `include_str!`) + shell Tauri menunggu server siap | ✅ |
| **v2.2:** Grabber media — X/Twitter (syndication + vmap + fxtwitter), TikTok (API mobile + tikwm), HTML umum (og:video, tag media, JSON-LD), URL langsung | ✅ |
| **v2.2:** YouTube via **yt-dlp eksternal** (format progresif/adaptif, ukuran & kualitas) | ✅ |
| **v2.3:** Penyajian berkas hasil unduhan (`/api/files/{id}` — Range 206/416, lanjut & preview media) + tombol "Simpan file" di UI | ✅ |
| **v2.3:** "Selesai hari ini" pakai zona waktu lokal (chrono::Local) | ✅ |
| **v2.3.1:** UI responsif ponsel & tablet (topbar, sidebar + scrim, dialog, toast, anti-zoom iOS — terverifikasi 320/375/768 px tanpa overflow) | ✅ |
| Shell desktop (Tauri menggantikan Electron) | 🧩 UI berjalan di jendela Tauri; installer 3 platform dibangun otomatis CI — penandatanganan menyusul |
| Build CI 3 platform | ✅ |

## Bangun & jalankan

```bash
cargo build --release
# Server + UI dashboard (menggantikan backend & UI Next.js):
./target/release/kilatdm serve --port 3001 --data storage
# lalu buka http://127.0.0.1:3001
# CLI:
./target/release/kilatdm add <url> [mirror2 ...] --name berkas --data storage
./target/release/kilatdm list --data storage
```

Uji: `cargo test` — 11 unit + 7 integrasi (loopback penuh, tanpa jaringan;
termasuk serving UI tersemat, siklus API demo → pause → hapus, grabber
(direct + HTML → unduh opsi hasil deteksi), dan `/api/files/{id}` — 200/206/
416/400/404 dengan isi byte-identik).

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
| `/api/grab` | POST | `{url}` → `{source, title?, pageUrl, items[], notes[]}`; upstream gagal → 502 |
| `/api/files/{id}` | GET | berkas hasil unduhan (streaming, Range → 206/416); demo → 400 |
| `/`, `/styles.css`, `/app.js` | GET | UI dashboard tersemat (vanilla JS) |

Field baru yang ditambahkan ke `task` (additive, UI lama mengabaikannya):
`mirrors[]`, `scheduledAt`, `diagnosis`.

## Arsitektur

```
src/
  main.rs       CLI (serve / add / list)
  server.rs     axum — kontrak API v1 + /api/backup + /api/grab + /api/files,
                CORS longgar
  engine.rs     antrean, penjadwal, sampling/watchdog tick, persistensi,
                transisi status, nama berkas, backup
  pool.rs       pool koneksi adaptif per segmen, retry, redirect manual
                (SSRF per hop), rotasi mirror, limiter global
  ssrf.rs       penahan SSRF dua lapis (pola host/IP + resolusi DNS)
  grabber.rs    deteksi media: X/Twitter, TikTok, HTML, langsung, YouTube
                (via yt-dlp eksternal) — kontrak /api/grab identik v1
  categories.rs kategori ekstensi/MIME (port lib/categories.ts)
  types.rs      tipe JSON camelCase (kontrak UI v1) + field baru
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

1. ✅ **Engine Rust** — multi-koneksi adaptif, mirror, penjadwal, aturan
   per-situs, diagnosa, backup.
2. ✅ **UI tersemat (v2.1)** — dashboard vanilla JS di `ui/` dilayani engine
   (statistik, grafik, dialog add/settings lengkap dengan field baru),
   shell Tauri memuatnya dari server lokal.
3. ✅ **Grabber media (v2.2)** — X/Twitter, TikTok, HTML umum, URL langsung
   di Rust murni; YouTube via yt-dlp eksternal; tombol Deteksi + auto-detect
   saat menempel URL di dialog Unduhan Baru.
4. ✅ **Penyajian berkas + bundling (v2.3, beta pertama)** —
   `/api/files/{id}` (Range 206/416) + tombol "Simpan file"; workflow
   **Release Desktop v2 (Tauri)** menghasilkan installer .exe/.msi,
   AppImage/.deb/.rpm, dan .dmg otomatis + GitHub Release saat push tag.
5. **Pasca-beta** — perilaku shell desktop (buka tautan eksternal di browser,
   dialog simpan native Tauri), bundling biner `yt-dlp` ke installer, dan
   penandatanganan paket.
