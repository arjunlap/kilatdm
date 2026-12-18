# Changelog

## 2.0.5 — 2026-12-18 (jalur v2, `kilatdm-rs/`)

Tiga laporan pemilik pasca-rilis 2.0.4: dialog "Simpan file…" desktop gagal
dengan `Command save_file_as not allowed by ACL`, hasil unduhan YouTube
tanpa suara, dan tautan langsung zip/rar (MediaFire dkk.) ditolak dengan
"Berkas terlalu besar untuk diproses sebagai halaman". Engine unduhan tidak
berubah — perbaikan di shell Tauri dan lapisan grabber.

- **Dialog simpan native kini berfungsi di installer desktop.** Perintah
  shell Tauri buatan sendiri (`save_file_as`, `open_external`) tidak otomatis
  diizinkan untuk origin remote — UI dilayani engine di
  `http://127.0.0.1:3010`, dan capability `main` hanya memuat `core:default`.
  `build.rs` kini mendaftarkan kedua perintah via `AppManifest::commands`
  sehingga tauri-build men-generate permission `allow-save-file-as`/
  `allow-open-external`, dan capability `main` menyebut keduanya eksplisit.
- **Semua jenis berkas didukung di deteksi media.** Ekstensi URL tidak lagi
  dibatasi daftar media: zip, rar, 7z, tar, iso, exe, msi, dmg, apk, deb,
  rpm, AppImage, pdf, doc/x, dan kawan-kawannya kini dikenali sebagai
  unduhan langsung (kategori arsip/program/dokumen sudah lama ada di engine —
  grabber-nya yang menolak). Respons non-HTML (Content-Disposition
  attachment / URL ber-ekstensi / besar & bukan teks) tidak lagi ditolak
  "Berkas terlalu besar…", melainkan ditawarkan sebagai unduhan langsung.
- **Pemindaian halaman mengenali tautan berkas.** Halaman semacam MediaFire
  kini menyerahkan tautan langsung zip/rar/exe yang ditemukan di HTML —
  dulu hanya video/audio yang muncul.
- **YouTube: opsi bersuara ditonjolkan.** Urutan opsi kini video+audio →
  audio → "video saja"; label gabungan diberi tanda "(bersuara)"; catatan
  baru muncul bila video tidak menyediakan satu pun format gabungan
  (resolusi tinggi YouTube memang hanya "video saja" — penggabungan
  video+audio via ffmpeg menyusul).
- Versi diserempakkan `2.0.5` di engine + shell (`Cargo.toml` ×2,
  `tauri.conf.json`) dan footer UI; `Cargo.lock` diperbarui otomatis oleh
  cargo saat build CI (pola yang sama dengan beta.2/2.0.4).

## 2.0.4 — 2026-12-18 (jalur v2, `kilatdm-rs/`)

Perbaikan kritis shell desktop: aplikasi **panic dan langsung mati saat
startup di semua platform** — jendela tidak pernah muncul, proses berakhir
seketika. Laporan pertama dari Mac Intel (v2.0.3, peluncuran via Terminal):
`thread 'main' panicked … there is no reactor running, must be called from
the context of a Tokio 1.x runtime` pada `engine.rs:209`. Engine dan UI
tidak berubah — perbaikan shell murni.

- **`Engine::new` kini dipanggil di dalam konteks runtime Tokio** — sejak
  scaffold v2 pertama (alpha.1), `main()` shell desktop memanggil
  `Engine::new(...)` secara telanjang, padahal `Engine::new` men-spawn dua
  interval tick (sampling kecepatan 1 dtk + dinamika demo 250 ms) via
  `tokio::spawn`, yang wajib berjalan di dalam runtime Tokio (kontrak sudah
  tercatat di dokumen engine). Akibatnya seluruh installer desktop v2
  (beta.1 s.d. 2.0.3, semua platform) selalu panic sebelum jendela terbuka.
  CI tidak menangkapnya karena CLI engine memakai `#[tokio::main]` dan test
  unit `#[tokio::test]` — keduanya menyediakan konteks runtime, sementara
  `main()` Tauri tidak. Kini dibungkus
  `tauri::async_runtime::block_on(async { Engine::new(...) })`: dua tick
  berjalan di runtime global Tauri yang sama dengan server API dan handler
  perintah shell. v2.0.4 adalah versi desktop pertama yang benar-benar bisa
  dibuka.
- Versi diserempakkan `2.0.4` di engine + shell (`Cargo.toml` ×2,
  `tauri.conf.json`) dan footer UI; `Cargo.lock` diperbarui otomatis oleh
  cargo saat build CI (hanya baris versi paket — pola yang sama dengan
  beta.2).

## 2.0.3 — 2026-12-18 (jalur v2, `kilatdm-rs/`)

Paket **macOS Intel (x86_64)** — pelengkap arsitektur Mac. Engine dan shell
tidak berubah dari 2.0.2; rilis ini murni menambah target bundling baru.

- **Release kini menyertakan `KilatDM_…_x64.dmg`** untuk Mac Intel, di samping
  `…_aarch64.dmg` untuk Apple Silicon — dibangun di runner `macos-15-intel`
  (runner x86_64 gratis terakhir GitHub, tersedia s.d. Agustus 2027).
- Sidecar `yt-dlp-x86_64-apple-darwin` ditambahkan sebagai placeholder;
  `fetch-ytdlp.mjs` bersifat host-driven sehingga runner Intel otomatis
  mengunduh `yt-dlp_macos` (biner universal2) dan memverifikasi SHA-256
  terhadap `SHA2-256SUMS` sebelum bundling.
- `SHA256SUMS.txt` dan attestasi provenance Sigstore otomatis mencakup DMG
  Intel (glob `*.dmg` yang sudah ada).

## 2.0.2 — 2026-12-16 (jalur v2, `kilatdm-rs/`)

Rilis pertama dengan **paket kepercayaan gratis** — pengganti penandatanganan
berbayar yang tidak tersedia (keputusan pemilik, issue #3) — plus audit akhir
stabil. Engine tidak berubah dari 2.0.1; commit rilis ini hanya infrastruktur
CI + dokumen, sehingga installer 2.0.2 identik isi dengan 2.0.1.

- **Setiap release kini menyertakan `SHA256SUMS.txt`** — checksum SHA-256
  seluruh installer, verifikasi `sha256sum -c SHA256SUMS.txt`.
- **Attestasi provenance Sigstore** (`actions/attest-build-provenance@v2`,
  permission job `id-token: write` + `attestations: write`) — bukti
  kriptografis bahwa installer dibangun CI repo ini pada commit tertentu:
  `gh attestation verify <installer> --repo arjunlap/kilatdm`.
- **Body release otomatis** memuat instruksi verifikasi + penanda
  prerelease benar (tag berisi `beta`/`alpha` → prerelease).
- **Audit akhir stabil — semua lolos**:
  - Paritas fitur v1 vs v2: 14/14 simbol fitur v1 terverifikasi di engine
    (multi-koneksi Range, mirror, penjadwal, aturan per-situs, backup,
    kategori, demo, `/api/files`, adaptif 429/5xx, retry, watchdog stall,
    limiter, tasks.json, parser Range server).
  - `cargo test`: 24 unit + 9 integrasi hijau.
  - Smoke API 12/12: UI tersemat 200, siklus demo, **unduhan nyata**
    (LICENSE GitHub) → `/api/files` 200 + Range 206, settings, backup,
    pause/resume.
  - Installer v2.0.1: 5/5 dapat diunduh dengan `content-length` cocok.

## 2.0.1 — 2026-12-16 (jalur v2, `kilatdm-rs/`)

Hasil audit menyeluruh pasca-rilis 2.0.0 (engine, grabber, shell, UI):

- **Server API kini bind `127.0.0.1`** — sebelumnya `0.0.0.0`, seluruh API
  (tambah unduhan, baca berkas hasil unduhan, ubah setelan) terbuka ke
  LAN. CLI `serve` tetap bisa memilih `--host 0.0.0.0` bila memang
  sengaja dibagikan.
- **CORS dibatasi origin lokal** — sebelumnya permissive: situs mana pun
  di browser pengguna dapat memanggil `http://127.0.0.1:3010` (menambah
  unduhan, membaca daftar & isi berkas hasil unduhan).
- **Redirect grabber diperiksa per hop (SSRF lapis 1)** — sebelumnya URL
  publik yang me-redirect ke localhost/LAN di-fetch dulu baru dicek.
- **Direktori data desktop per-pengguna** — Windows `%APPDATA%\KilatDM`,
  macOS `~/Library/Application Support/KilatDM`, Linux
  `~/.local/share/kilatdm`; override via env `KILATDM_DATA`. Sebelumnya
  `storage` relatif CWD: diluncurkan dari Start Menu (CWD = folder
  Program Files) penulisan gagal butuh admin, dan CWD antar peluncuran
  bisa berubah sehingga tasks.json/unduhan "hilang". Migrasi otomatis
  sekali jalan dari `./storage` lama.
- **`/api/grab` YouTube dibatasi 90 detik** (`kill_on_drop`) — proses
  yt-dlp yang macet tidak lagi menggantung endpoint selamanya.
- **Halaman HTML grabber dibaca maksimal ±4 MB** — server tanpa
  Content-Length (chunked) tidak lagi bisa membebani memori.
- **`Content-Disposition` Unicode** — header dengan karakter multi-byte
  sebelum `filename*` tidak lagi berisiko panic byte boundary
  (`to_ascii_lowercase` — panjang byte konstan).
- **Nama berkas terlarang Windows** (CON, PRN, AUX, NUL, COM1-9, LPT1-9)
  diberi prefiks `_` dan titik di akhir dibuang — unduhan bernama
  `CON.txt` tidak lagi gagal dibuat.
- **416 dengan segmen belum lengkap** kini di-retry, bukan ditandai
  selesai — mencegah berkas korup diam-diam pada server janggal.
- **Kebocoran kecil peta token** (`tokens`) ditutup pada jalur mulai yang
  dibatalkan sebelum unduhan berjalan; `find_ytdlp` kini memakai
  resolusi berlapis yang sama dengan shell (env `KILATDM_YTDLP` →
  bundel → PATH).
- **`fail_task` kini membatalkan token worker** — hasil audit lanjutan:
  watchdog stall (tidak ada data >2 menit) menandai task Gagal, tetapi
  token hanya dihapus dari map tanpa `cancel()`, sehingga worker segmen
  lanjut berjalan sebagai "zombie" di latar belakang (menghabiskan
  percobaan & bandwidth meski task sudah Gagal).
- **Urutan daftar di dashboard diperbaiki** — formula sortir lama
  (diwarisi dari v1) menegasi urutan status sehingga hasilnya terbalik:
  antrian/jeda/gagal muncul sebelum yang sedang mengunduh, dan task
  "selesai" bercampur di tengah daftar aktif. Kini grup mengikuti
  STATUS_ORDER (aktif → antrian → jeda → gagal → batal → selesai paling
  bawah; grup selesai terbaru dulu).
- **Ekstensi nama berkas panjang dipertahankan** — batas 150 karakter
  kini memotong stem saja; dulu nama 150+ karakter bisa kehilangan
  `.zip`/`.pdf` di ujung sehingga berkas tanpa asosiasi tipe.
- **Server tanpa dukungan Range kini bisa lanjut setelah putus** — satu
  guncangan jaringan dulu membuat task gagal selamanya (retry selalu
  menolak 200 tanpa fallback); kini segmen diulang dari byte 0 dengan
  aman, progres tidak lagi buntu permanen.
- **206 diverifikasi terhadap `Content-Range`** — server/proksi yang
  menjawab 206 dengan rentang berbeda dulu menulis byte di offset salah
  = korupsi diam-diam berkas; kini ditolak dan di-retry.
- **Cancel antar segmen tanpa menunggu join berurutan** — segmen yang
  gagal permanen langsung menghentikan sisanya via token; dulu cancel
  menunggu segmen paling awal selesai retry-loop (bandwidth terbuang).
- **Galat eksekusi basi tidak lagi menggagalkan eksekusi baru** —
  pause→resume / cancel→retry cepat dulu bisa mati oleh galat run lama
  yang masih menyusul; kini token eksekusi dibandingkan (`Arc::ptr_eq`)
  sebelum gagal task.
- **Nama host IPv6 disanitasi** — URL `https://[2001:db8::1]/download`
  dulu menghasilkan nama berkas berisi `:` yang pasti gagal dibuat di
  Windows; kini melalui `sanitize_filename` (regresi unit test).
- **CLI `kilatdm list` tahan id non-ASCII** — pemenggalan id kini di
  batas karakter, bukan byte (dulu panic bila tasks.json berisi id
  hasil editan/alat lain).
- **Start Range melebihi u64 di `/api/files` → 416** — dulu diam-diam
  dianggap 0 dan menyajikan seluruh berkas sebagai 206 (regresi unit
  test).
- **Nama media tanpa ekstensi kini diberi ekstensi** — `rsplit('.')`
  pada nama tanpa titik dulu menganggap nama itu sendiri ekstensi
  (`/v/abc` tersimpan `abc`, bukan `abc.mp4`).
- **URL relatif di halaman redirect kini benar** — resolusi og:video /
  `<video src>` memakai URL dokumen akhir (pasca-redirect), bukan URL
  mintaan; halaman via shortener tidak lagi menawarkan tautan mati.
- **Jalur `.vmap` kartu tweet hidup kembali** — `card.binding_values`
  dari syndication berbentuk ARRAY `{key, value}` (sesuai normalisasi
  yt-dlp); pengindeksan ala object dulu selalu Null sehingga tweet
  video berkartu selalu jatuh ke fallback fxtwitter.
- **Shell desktop: readiness engine terverifikasi** — startup kini
  memverifikasi identitas via `GET /api/tasks` (bukan sekadar TCP
  connect): proses asing di port 3010 tidak lagi dianggap engine, dan
  engine yang gagal start membuat aplikasi keluar alih-alih menampilkan
  jendela kosong/konten asing.
- **Pill kecepatan topbar hidup** — `#speed-val`/`#speed-limit` dulu
  tidak pernah diperbarui (selalu "0 B/s", batas kecepatan tak tampil);
  kini mengikuti data poll.
- **Loop poll UI tahan pengecualian render** — satu error render dulu
  menghentikan pembaruan UI selamanya (rejection tanpa jejak); kini
  render dilindungi dan rescheduling dijamin (`finally`).
- **Antrean FIFO tertua dulu** — grup aktif/antrian dulu tampil terbaru
  di atas (sisa tanda negatif formula lama), bertentangan dengan
  komentar dan perilaku antrean; kini menaik sesuai komentar.
- **Grid segmen langsung tampil saat kartu diklik** — panel detail hasil
  klik dulu tanpa grid segmen sampai tick render berikutnya.
- Test: 24 unit + 9 integrasi — hijau di lokal; CI memverifikasi 3 OS.
  Regresi baru: fail_task membatalkan token worker, ekstensi nama
  panjang, CORS origin lokal, Content-Disposition Unicode, start Range
  overflow → 416, nama host IPv6.

## 2.0.0 — 2026-12-15 (jalur v2, `kilatdm-rs/`)

Rilis stabil pertama jalur v2 — gabungan seluruh langkah beta.1–beta.3:

- **Engine Rust murni** — unduhan multi-koneksi adaptif, rotasi mirror,
  penjadwal (`scheduledAt`), aturan per-situs (UA/Referer/header ekstra/
  maks koneksi per host), diagnosa kegagalan berbahasa Indonesia dengan
  saran konkret.
- **Grabber media** — X/Twitter (syndication CDN + cadangan fxtwitter),
  TikTok (API mobile + cadangan tikwm), HTML umum (og:*/JSON-LD/pemindaian
  tautan), URL langsung, dan YouTube via `yt-dlp` yang kini **dibundel di
  semua installer** (pin 2026.12.12, verifikasi SHA-256 terhadap checksum
  resmi) — YouTube langsung jalan tanpa instalasi manual.
- **Shell desktop Tauri v2** — tautan eksternal membuka browser sistem,
  dialog simpan native, window-state, aktivasi otomatis bundel yt-dlp via
  PATH; UI dashboard tersemat di `http://127.0.0.1:3010` (tema gelap/
  terang, responsif mobile), penyajian berkas hasil unduhan dengan HTTP
  Range, backup/import setelan.
- **Perbaikan build release** — path `beforeBuildCommand` relatif ke root
  frontend (`node src-tauri/scripts/fetch-ytdlp.mjs`) membetulkan kegagalan
  bundling linux pada beta.3; prerelease workflow kini kondisional — tag
  stabil `vX.Y.Z` memakai rilis biasa sehingga badge Latest berpindah ke
  v2.0.0.
- **Versi diserempakkan** `2.0.0` di engine (`Cargo.toml` + `Cargo.lock`)
  dan shell (`Cargo.toml` + `tauri.conf.json`). Installer tanpa tanda
  tangan (SmartScreen/Gatekeeper: More info → Run anyway); penandatanganan
  menyusul saat kredensial tersedia. Test: 20 unit + 8 integrasi, hijau di
  3 OS.

## 2.0.0-beta.3 — 2026-12-15 (jalur v2, `kilatdm-rs/`)

Langkah v2.5 — **bundling yt-dlp di shell desktop** (issue #2):

- **Resolusi yt-dlp berlapis di engine** — modul `ytdlp`: env
  `KILATDM_YTDLP` → biner bundel aplikasi → PATH (`yt-dlp` + `youtube-dl`
  warisan) → pesan cara memasang; self-heal chmod 755 pada bundel unix tanpa
  bit +x. 7 unit test headless (urutan kandidat, nama biner per platform,
  dedupe, fixture, self-heal) — tanpa mengunduh biner di CI.
- **Shell membundel yt-dlp via `bundle.externalBin`** — `tauri.conf.json`
  memuat `binaries/yt-dlp`; biner terpasang berdampingan dengan aplikasi
  (folder instalasi Windows, `/usr/bin` pada deb/rpm/AppImage,
  `Contents/MacOS` pada .app).
- **Aktivasi otomatis bundel** — `activate_bundled_ytdlp()` di awal `main()`:
  mencari biner bundel via resolusi berlapis engine, menempel direktorinya
  di awal PATH proses sebelum thread engine berjalan (aman: proses masih
  satu thread), dan mengisi `KILATDM_YTDLP`. Pemanggilan yt-dlp di grabber
  tak berubah — bundel ditemukan lewat PATH. YouTube kini langsung jalan di
  installer tanpa memasang yt-dlp manual.
- **Unduh & verifikasi otomatis saat build** — skrip
  `src-tauri/scripts/fetch-ytdlp.mjs` (dijalankan `beforeBuildCommand` pada
  `cargo tauri build`, bekerja di ketiga platform CI) mengganti placeholder
  0-byte dengan biner asli pin **2026.12.12** (yt-dlp.exe / yt-dlp_linux /
  yt-dlp_macos) yang diverifikasi SHA-256 terhadap `SHA2-256SUMS` resmi;
  biner lokal yang sudah cocok tak diunduh ulang; build offline dapat
  dilewati dengan `KILATDM_SKIP_YTDLP_FETCH=1`.
- **Placeholder sidecar di repo** — berkas 0-byte `binaries/yt-dlp-<target
  triple>` untuk tiga target (linux-gnu, apple-darwin, windows-msvc) agar
  `tauri::generate_context!` lolos saat `cargo check` tanpa unduhan.
- **Kredit lisensi** — biner yt-dlp domain publik (The Unlicense), dibundel
  tanpa modifikasi; dicatat di README kilatdm-rs.
- Test: pemisah PATH per-platform pada test kandidat ytdlp (hijau di
  Windows); versi diseragamkan 2.0.0-beta.3 — **20 unit + 8 integrasi**.

## 2.0.0-beta.2 — 2026-12-15 (jalur v2, `kilatdm-rs/`)

Langkah v2.4 — **perilaku shell desktop: tautan eksternal + dialog simpan
native** (issue #1):

- **Tautan eksternal kini membuka browser sistem** — URL di panel detail task
  menjadi tautan yang dapat diklik; di shell desktop, klik (termasuk klik
  tengah) dan panggilan `window.open` dialihkan ke perintah shell
  `open_external` yang membuka browser bawaan OS via plugin opener Tauri.
  Hanya skema http/https yang diizinkan; di browser biasa perilaku tidak
  berubah (tetap tab baru).
- **"Simpan file…" memakai dialog simpan native OS** — perintah shell baru
  `save_file_as`: membuka dialog simpan (plugin dialog Tauri), lalu menulis
  isi `GET /api/files/{id}` ke berkas tujuan secara streaming — potongan
  demi potongan, tidak memuat seluruh berkas ke memori. Dialog dibatalkan →
  tanpa aksi; gagal → toast diagnosa. Di browser biasa, tautan unduh ala
  browser tetap dipakai.
- **Modul `files` baru di engine** — `save_endpoint_to_path()`: mengunduh
  endpoint `/api/files/{id}` ke berkas lokal, menulis bertahap, menghapus
  berkas parsial bila gagal di tengah, dan mengangkat pesan diagnosa server
  (JSON `{"error": …}`, bahasa Indonesia). Shell tidak menambah
  dependensi jaringan sendiri.
- **Instansi tunggal** — peluncuran kedua tidak lagi membuat jendela baru;
  jendela yang sudah ada dihadirkan (unminimize + fokus) via plugin
  single-instance Tauri.
- **Mengingat ukuran/posisi jendela** — plugin window-state Tauri menyimpan
  ukuran, posisi, dan status maksimisasi jendela saat aplikasi keluar, lalu
  memulihkannya saat dibuka lagi (file `.window-state.json` di direktori
  konfigurasi aplikasi). Butir opsional issue #1 kini lengkap; seluruh
  siklusnya berjalan di sisi Rust sehingga tidak butuh permission IPC baru.
- **Akses IPC untuk UI engine** — capability `main` baru memberi izin IPC
  untuk origin `http://127.0.0.1:3010` (UI dilayani engine, bukan berkas
  bundel) dan `withGlobalTauri` diaktifkan, sehingga UI dapat memanggil
  perintah shell di atas.
- Test: +2 unit validasi ID tugas dan +1 integrasi end-to-end streaming
  simpan ke berkas (200 byte-identik, ID tak sah, 404, demo 400) —
  **13 unit + 8 integrasi**.

## 2.0.0-beta.1 — 2026-12-15 (jalur v2, `kilatdm-rs/`)

Langkah v2.3.1 — **perbaikan bug desain mobile** (10 perbaikan, diverifikasi
headless browser pada viewport 320/375/768 px — nol overflow horizontal):

- **Topbar tak meluber lagi** — `.search` dan input pencarian kini boleh
  menyusut (`min-width: 0`); sebelumnya input memegang lebar intrinsiknya
  sehingga topbar 375 px terdorong keluar layar.
- **Tombol "Unduhan Baru" ikon saja** pada ≤620 px (label disembunyikan,
  `aria-label` tetap) — mengembalikan ruang pencarian di ponsel.
- **Sidebar ponsel punya backdrop** — scrim menggelap di belakang menu dan
  **klik di luar menutupnya** (sebelumnya hanya tombol menu yang bisa tutup).
- **Toast tak keluar viewport** — `max-width: min(380px, calc(100vw - 40px))`
  + pada ≤480 px memenuhi lebar dengan margin 12 px.
- **Kartu statistik** ≤620 px kini 2 kolom `auto-fit` (sebelumnya 1 kolom
  panjang yang memaksa banyak gulir).
- **Anti auto-zoom iOS Safari** — input di ≤620 px memakai 16 px (font <16 px
  memicu zoom paksa saat fokus).
- **`100dvh`** pada `.app` dan dialog — tinggi akurat saat address bar mobile
  menyusut/muncul (fallback `100vh` dipertahankan).
- **Dialog** — footer tombol boleh melipat (`flex-wrap`) dan padding 16 px di
  ≤480 px; label detail 108→84 px di ponsel.
- **Umpan balik sentuh** — tanpa kilat biru `-webkit-tap-highlight-color`,
  kartu task bereaksi saat disentuh (`:active`).
- Task card lebih rapat di ≤480 px (padding & ikon menyusut).
- Footer sidebar kini menampilkan versi lengkap (`v2.0.0-beta.1`).

## 2.0.0-beta.0 — 2026-12-15 (jalur v2, `kilatdm-rs/`)

Langkah v2.3 — **simpan berkas hasil unduhan + bundling installer → beta pertama**:

- **`GET /api/files/{id}`** — port lengkap `app/api/files/[id]/route.ts` v1:
  pengiriman berkas hasil unduhan dengan dukungan **Range** (206 partial,
  416 dengan `Content-Range: bytes */size`, lanjut/putus-putus dari browser
  dan pemutaran media), header `Content-Disposition` (RFC 5987) +
  `Accept-Ranges` + `no-store`; kontrak status identik v1 (404 tak
  ditemukan/berkas hilang, 400 demo & path tak sah, 409 belum selesai).
  Streaming `tokio::fs` + `ReaderStream` (64 KB) — hemat memori untuk berkas besar.
- **UI v2** — baris "File" di panel detail task selesai kini punya tautan
  **"Simpan file…"** yang menyajikan berkas lewat endpoint tersebut.
- **"Selesai hari ini" pakai zona waktu lokal** — port perilaku engine TS v1
  (`setHours(0,0,0,0)`) via `chrono::Local`, menggantikan perhitungan UTC alpha.
- **Workflow Release Desktop v2 (Tauri)** — `cargo tauri build` di 3 platform
  (NSIS/.msi Windows, AppImage/.deb/.rpm Linux, .dmg macOS Apple Silicon);
  artifact selalu diunggah, dan **GitHub Release otomatis** saat push tag `v2*`.
- Audit paritas fitur v1→v2 (pemindaian kode): gap engine-level tinggal ini;
  sisa = perilaku shell desktop (tautan eksternal, dialog simpan native) dan
  bundling biner `yt-dlp` — masuk peta jalan pasca-beta.
- Test: +1 integrasi end-to-end `/api/files` (200 penuh byte-identik, 206
  rentang tengah + suffix, 416, 400 demo, 404) — **11 unit + 7 integrasi**.

## 2.0.0-alpha.3 — 2026-12-15 (jalur v2, `kilatdm-rs/`)

Langkah v2.2 — **grabber media** di engine Rust + tombol Deteksi:

- **`POST /api/grab`** — kontrak identik dengan v1
  (`{source, title?, pageUrl, items[], notes[]}`):
  - **X/Twitter** — syndication CDN (token ala react-tweet) + manifest
    `.vmap`, cadangan API fxtwitter; foto & video MP4, tanpa kredensial.
  - **TikTok** — API mobile `aweme/v1/feed` (rotasi 3 host) + cadangan tikwm;
    video, foto postingan, dan musik latar.
  - **Halaman HTML umum** — `og:video`, `twitter:player:stream`, tag
    `video/audio/source`, JSON-LD `contentUrl`, pemindaian tautan media,
    judul halaman; probe HEAD untuk ukuran.
  - **URL file langsung** — deteksi ekstensi/MIME + ukuran.
  - **YouTube** — via **yt-dlp eksternal** (`yt-dlp -J`): format progresif
    & adaptif dengan label kualitas; pesan jelas bila yt-dlp belum terpasang.
  - Semua pengambilan halaman melewati penahan SSRF dua lapis yang sama
    dengan engine (pola host/IP + resolusi DNS, termasuk URL akhir redirect).
- **UI v2** — tombol **Deteksi** di dialog Unduhan Baru (spin saat memuat),
  daftar hasil dengan label/ukuran, klik Unduh langsung menambah task;
  auto-detect saat menempel URL di kolom URL.
- **Ikon Tauri lengkap** — `icon.ico` (Windows), `icon.icns` (macOS),
  `32x32/128x128/128@2x.png` + konfigurasi `bundle.icon` siap bundling.
- Test: +6 unit grabber (klasifikasi URL, ekstensi/MIME, nama bersih, token
  tweet, vmap, pemindaian HTML) dan +1 integrasi end-to-end (grab direct +
  HTML → unduh opsi hasil deteksi sampai selesai) — **11 unit + 6 integrasi**.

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
