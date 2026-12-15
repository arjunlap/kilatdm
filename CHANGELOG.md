# Changelog

## 2.0.0-alpha.2 — 2026-12-15 (jalur v2, `kilatdm-rs/`)

Langkah v2.1 — **UI dashboard tersemat** ke shell desktop:

- **UI dashboard vanilla JS** (`kilatdm-rs/ui/`) — port 1:1 UI React v1:
  statistik langsung, grafik kecepatan real-time, progress bar multi-segmen,
  dialog Unduhan Baru (mirror + jadwal + demo) dan Pengaturan (slider koneksi,
  batas kecepatan, aturan per-situs), tema gelap/terang, toasts.
- **Dilayani langsung dari engine** — `/`, `/styles.css`, `/app.js` disematkan
  ke binary via `include_str!`; tanpa Node, satu executable.
- **Shell Tauri siap pakai** — jendela menunggu server siap sebelum dibuka;
  `frontendDist` menunjuk UI tersemat (`../ui`).
- Test integrasi baru: serving UI + siklus API (demo → pause → hapus).
- Kontrak API & payload tidak berubah.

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
