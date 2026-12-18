# AGENTS.md — KilatDM

Panduan untuk agent AI (Codex, Jules, Copilot coding agent, Cursor, Claude Code, Cline, dll.).
Baca seluruh file ini sebelum mengubah apa pun. Bahasa tugas/issue di repo ini: Indonesia.

## Apa repo ini

KilatDM — download manager sumber terbuka ala IDM, antarmuka bahasa Indonesia.
Ada dua jalur paralel:

| Jalur | Lokasi | Stack | Status |
|---|---|---|---|
| **v2 (aktif)** | `kilatdm-rs/` | Engine Rust murni (axum, tokio, reqwest) + dashboard vanilla JS tersemat di binary + shell desktop Tauri | `2.0.5` **stable** siap tag (ACL dialog simpan desktop, dukungan semua jenis berkas di grabber, opsi YouTube bersuara ditonjolkan; macOS Intel `…_x64.dmg` + paket kepercayaan gratis: `SHA256SUMS.txt` + attestasi Sigstore tiap release). Semua pekerjaan baru di sini |
| v1 (legacy) | root (`app/`, `components/`, `lib/`) + `desktop/` (Electron) | Next.js 16 + React 19 + Electron 33 | Beku di `1.1.0`; hanya referensi/paritas — jangan tambah fitur |

Engine v2 melayani UI dan HTTP API di `http://127.0.0.1:3010`; shell Tauri menunggu port itu
lalu membuka jendela.

## Perintah (jalankan di dalam `kilatdm-rs/`)

```bash
cargo test --all-targets                # test unit + integrasi — HARUS hijau sebelum setiap commit
cargo build --release                   # binary engine
cargo install tauri-cli --version "^2" --locked   # sekali, hanya untuk kerja shell/installer
cd src-tauri && cargo tauri build       # installer (.exe/.AppImage/.deb/.rpm/.dmg)
                                        # otomatis mengunduh yt-dlp pin 2026.12.12 via
                                        # beforeBuildCommand (KILATDM_SKIP_YTDLP_FETCH=1 utk lewati)
```

Build Linux butuh: `libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev patchelf`.

Aplikasi web v1 (legacy): `npm install`, `npm run dev`, `npm run build`, `npm run lint`.

Test berjalan offline tanpa secret (CI membuktikannya di 3 OS).

## Peta arsitektur v2

- `kilatdm-rs/src/` — engine + HTTP API: unduhan multi-koneksi adaptif, rotasi mirror,
  penjadwal (`scheduledAt`), aturan per-situs (UA/Referer/header ekstra/maks koneksi per host),
  diagnosa kegagalan bahasa Indonesia dengan saran konkret, grabber media (`POST /api/grab`:
  X/Twitter via syndication CDN + cadangan fxtwitter, TikTok API mobile + cadangan tikwm,
  HTML umum og:*/JSON-LD/pemindaian tautan, URL langsung, YouTube via `yt-dlp -J` eksternal),
  modul `ytdlp` (resolusi biner berlapis: env `KILATDM_YTDLP` → bundel aplikasi → PATH),
  penyajian berkas `GET /api/files/{id}` dengan HTTP Range, backup `GET|POST /api/backup`.
  Semua fetch keluar melewati penahan SSRF bersama (pola host/IP + resolusi DNS, termasuk
  URL akhir redirect).
- `kilatdm-rs/ui/` — dashboard (index.html, styles.css, app.js) dilayani dari binary via
  `include_str!`; tema gelap/terang, toast, responsif mobile (terverifikasi 320/375/768 px).
- `kilatdm-rs/src-tauri/` — shell Tauri v2; ikon di `src-tauri/icons/`; konfigurasi bundle +
  versi di `src-tauri/tauri.conf.json`. yt-dlp dibundel via `bundle.externalBin`
  (`binaries/yt-dlp`): repo menyimpan **placeholder 0-byte per target-triple**, ditimpa biner
  asli pin `2026.12.12` (verifikasi SHA-256) oleh skrip `src-tauri/scripts/fetch-ytdlp.mjs`
  saat `cargo tauri build` (via `build.beforeBuildCommand` — tanpa langkah khusus di workflow).
  Shell mengaktifkan bundel otomatis saat start lewat `activate_bundled_ytdlp()` (direktori
  bundel ditempel di awal `PATH` proses). **Kontrak runtime: `Engine::new` wajib dipanggil di
  dalam konteks runtime Tokio** — di shell dibungkus `tauri::async_runtime::block_on`
  (lihat `src-tauri/src/main.rs`); CLI dan test unit mendapat konteks dari `#[tokio::main]`/
  `#[tokio::test]`.
- Test: `cargo test --all-targets` (unit + integrasi; integrasi menjalankan engine lokal).

## Konvensi

- **Bahasa**: string UI, diagnosa error, entri CHANGELOG, issue = bahasa Indonesia.
  Identifier/komentar kode = Inggris atau Indonesia, ikuti gaya kode sekitar.
- **Stabilitas API**: perubahan bersifat aditif saja kecuali task menyatakan lain.
- **Versi**: setiap langkah rilis, naikkan versi serempak di `kilatdm-rs/Cargo.toml` **dan**
  berkas versi `src-tauri/` (`Cargo.toml` + `tauri.conf.json`). Root `package.json` adalah
  jalur v1 — jangan sentuh untuk kerja v2.
- **CHANGELOG.md**: entri baru di paling atas, format `## X.Y.Z — tanggal (jalur v2, kilatdm-rs/)`
  + butir-butir konkret; ikuti gaya entri yang sudah ada.
- Setiap perilaku engine baru dapat test; test integrasi yang ada adalah polanya.

## Alur rilis (v2)

1. Kerjakan di branch (atau `main` untuk perbaikan kecil bila punya akses); CI (`v2-rust.yml`)
   menjalankan `cargo test --all-targets` + build release di ubuntu/windows/macos — wajib hijau.
2. Naikkan versi + `CHANGELOG.md` dalam perubahan yang sama.
3. Pemilik push tag `v2.x.y` → `release-tauri.yml` membangun 4 platform (win/linux/mac/
   mac-intel) dan otomatis membuat GitHub Release (prerelease bila tag mengandung `beta`/
   `alpha`) berisi semua installer. **Agent tidak boleh push tag tanpa persetujuan eksplisit
   pemilik.** Unduhan yt-dlp bundel terjadi otomatis saat build via `beforeBuildCommand` —
   tidak ada langkah khusus di workflow release.

## Peta jalan / antrean tugas

Ambil tugas dari atas ke bawah di issue terbuka; tiap issue ditulis self-contained
(lingkup, kriteria selesai, cara verifikasi):

- #1 — **beta.2**: perilaku shell desktop (tautan eksternal → browser sistem, dialog simpan
  native) — ✅ selesai di `main` (9470305b..02ac6534; + window-state; masuk rilis beta.3)
- #2 — **beta.3**: bundling `yt-dlp` di installer — ✅ selesai & dirilis (tag `v2.0.0-beta.3`, release tayang dengan 5 installer; perbaikan path `beforeBuildCommand` di `7933a0f`)
  CI hijau; resolusi berlapis + `externalBin` + `beforeBuildCommand`) — **tinggal push tag
  `v2.0.0-beta.3` oleh pemilik** (tag `beta.2` tidak diperlukan — isinya ikut beta.3)
- #3 — **2.0.0-stable**: ✅ dirilis tanpa tanda tangan (tag `v2.0.0`, badge Latest berpindah ke v2.0.0). Penandatanganan paket menyusul sebagai lanjutan (kredensial milik pemilik; agent siapkan plumbing)
- Audit bug pasca-stable (dua putaran, CHANGELOG 2.0.1): keamanan API lokal, data dir desktop, grabber/SSRF, `fail_task` zombie worker, urutan daftar UI, ekstensi nama panjang + 15 perbaikan putaran kedua (fallback server tanpa Range, verifikasi Content-Range 206, jalur vmap syndication, readiness shell, dsb.) — ✅ dirilis sebagai **`2.0.1`** (tag `v2.0.1`, badge Latest pindah ke v2.0.1), test hijau (24 unit + 9 integrasi)
- **2.0.3** — paket macOS Intel: ✅ dirilis (tag `v2.0.3`, 7 installer — `…_x64.dmg` masuk
  SHA256SUMS + attestasi; commit `fd3e871`)
- **2.0.4** — perbaikan kritis startup shell desktop: panic `"there is no reactor running"`
  di thread main sejak scaffold pertama — `Engine::new` dipanggil di luar runtime Tokio oleh
  `main()` (laporan pertama: Mac Intel 2.0.3, `engine.rs:209`; semua installer desktop 2.x
  terdampak). Kini dibungkus `tauri::async_runtime::block_on` (commit `f9eb2f06`); versi
  diserempakkan 2.0.4 di 7 titik + CHANGELOG — ✅ dirilis (tag `v2.0.4` oleh pemilik)
- **2.0.5** — tiga laporan pemilik: (1) dialog simpan native gagal `Command save_file_as
  not allowed by ACL` — perintah shell di-generate `AppManifest::commands` (build.rs) dan
  `allow-save-file-as`/`allow-open-external` disebut di capability `main`; (2) grabber
  menolak zip/rar — `ext_from_url` kini menerima SEMUA ekstensi (kecuali halaman web),
  respons non-HTML ditawarkan sebagai unduhan langsung (bukan "Berkas terlalu besar…"),
  pemindaian HTML mengenali tautan arsip/program/dokumen; (3) opsi YouTube tanpa suara —
  urutan video+audio → audio → video saja + label "(bersuara)" + catatan format gabungan
  kosong. Penggabungan video+audio via bundel ffmpeg menyusul — ✅ kode di `main`;
  **tinggal tag `v2.0.5` oleh pemilik**

## Batasan

- Jangan pernah commit secret, token, atau kredensial. Jangan tempel token di issue/PR.
- Jangan edit `.github/workflows/*` kecuali task memintanya eksplisit. Catatan teknis: token
  agent (GitHub App) **tidak berizin** menyunting file workflow (HTTP 403 `workflows`
  permission) — perubahan workflow selalu lewat web pemilik; jika butuh perilaku build baru,
  utamakan mekanisme di `tauri.conf.json` (mis. `beforeBuildCommand`) yang bisa dipush agent.
- Jangan ubah jalur v1 untuk kerja v2.
- Pertahankan nada diagnosa user-facing berbahasa Indonesia (saran konkret, seperti yang ada).
