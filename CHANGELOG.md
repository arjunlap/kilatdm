# Changelog

## 2.0.0-alpha.1 — cabang v2 (2026-12-15)

Jalur v2: engine Rust murni + shell Tauri menggantikan Electron.

- **Shell Tauri 2** (`kilatdm-rs/src-tauri/`) — UI Next.js dibangun sebagai
  export statis (`tools/build_tauri_ui.sh`) dan disematkan ke biner via
  `include_dir`; engine + API + UI berjalan dalam satu proses, jendela memuat
  `127.0.0.1:3010` (origin sama, tanpa CORS).
- **Grabber port ke Rust** (`kilatdm-rs/src/grabber.rs`) — X/Twitter via
  syndication CDN (token react-tweet, manifest .vmap, cadangan fxtwitter),
  TikTok via API mobile aweme (rotasi host, cadangan tikwm.com), halaman HTML
  generik (og:video, tag video/audio/source, JSON-LD, pemindaian tautan),
  tautan media langsung; semua lewat penahan SSRF dua lapis.
  *Belum didukung:* pipeline YouTube (roadmap v2.2) — pesan error yang jelas.
- **Endpoint baru di server Rust** — `POST /api/grab` (deteksi media, 502 untuk
  kegagalan upstream) dan `GET /api/files/{id}` (unduh hasil dengan dukungan
  Range → 206, penahanan path, Content-Disposition UTF-8).
- **CI & rilis** — workflow `v2-rust.yml`: test + build di Linux/Windows/macOS,
  `cargo check` + `cargo build` shell Tauri (webkit2gtk), dan saat tag `v2*`
  dipush: rilis GitHub dibuat otomatis + binari engine per-platform dilampirkan.
- **Uji** — 16 unit + 5 integrasi hijau (termasuk uji end-to-end UI+API satu
  origin), plus satu test live Twitter (manual, `cargo test -- --ignored`).

## 1.1.0 — 2026-12-15

Port fitur MDM ke web/desktop (selaras dengan engine v2 Rust):

- **Mirror multi-sumber** — tambahkan URL cadangan di *Opsi lanjutan*;
  dirotasi round-robin per percobaan segmen, probe otomatis memilih
  mirror yang hidup, deteksi perubahan ukuran via HTTP 416.
- **Penjadwal** — pilih waktu mulai otomatis (`scheduledAt`); task
  menunggu di antrian hingga waktunya tiba.
- **Aturan per-situs** — User-Agent / Referer / header ekstra / maks
  koneksi per host di Pengaturan; dipakai juga saat probe & redirect.
- **Diagnosa gagal** — pesan error kini disertai saran konkret
  (DNS, timeout, 403, 429, 5xx, TLS, disk penuh).
- **`/api/backup`** — GET ekspor setelan + daftar tugas, POST pulihkan
  setelan dari cadangan.
- API `POST /api/tasks` kini menerima `mirrors[]` dan `scheduledAt`
  (field additive — klien lama tetap aman).

## 1.0.0

Rilis awal: engine multi-koneksi adaptif, mode demo, grabber video
(YouTube/X/TikTok), desktop Electron 3 platform.
