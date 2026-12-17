# KilatDM — Download Manager Modern

Kloning **Internet Download Manager (IDM)** yang dibangun ulang dari nol: **lebih cepat dalam teknik akselerasi, lebih segar dalam tampilan**, dan berbasis web agar bisa dijalankan di mana saja — plus dibungkus Electron menjadi aplikasi desktop **Windows (.exe)**, **Linux (AppImage/.deb)**, dan **macOS (.dmg)** secara otomatis lewat GitHub Actions.

![teknologi](https://img.shields.io/badge/Next.js-16-black) ![react](https://img.shields.io/badge/React-19-blue) ![electron](https://img.shields.io/badge/Electron-33-purple)

> **v2 (beta) di repo ini** — engine **Rust murni** + **UI dashboard tersemat** + **grabber media** + **simpan berkas** (`kilatdm-rs/`: API-kompatibel dengan v1, UI vanilla JS dilayani engine di `/` dan responsif di ponsel/tablet, tombol Deteksi YouTube/X/TikTok/HTML, `/api/files/{id}` dengan dukungan Range, shell Tauri dengan set ikon lengkap, 33 test hijau (24 unit + 9 integrasi), CI 3 platform + workflow installer Tauri otomatis). Lihat [kilatdm-rs/README.md](https://github.com/arjunlap/kilatdm/blob/main/kilatdm-rs/README.md).

![Tampilan utama KilatDM](https://kilatdm-0v7j.zai-ai.site/screenshots/dashboard.png)

> Dashboard KilatDM: statistik langsung, grafik kecepatan real-time, dan progress bar multi-koneksi per berkas.

## Keunggulan dibanding IDM klasik

| Aspek | IDM (klasik) | KilatDM |
| --- | --- | --- |
| Akselerasi | Multi-koneksi 8–32 | Multi-koneksi 8–32 **+ kumpulan koneksi adaptif**: jumlah koneksi menyesuaikan batas server otomatis (mengecil saat HTTP 429/5xx, tumbuh saat stabil) |
| Ketahanan | Retry dasar | Retry per segmen (maks 14, reset saat ada kemajuan) + keep-alive socket reuse + timeout aliran 20 dtk |
| Tampilan | UI 2010-an | Tema gelap/terang modern, grafik kecepatan real-time, progress bar multi-segmen per koneksi |
| Transparansi | Tidak ada | Grid detail per segmen (berkas berapa persen tiap koneksi), log error berbahasa Indonesia |
| Kontrol kecepatan | Ada | Ada (batas global KB/s, dipatuhi engine & demo) |
| Instalasi | Installer berat + driver | Web (tanpa install) atau .exe portabel hasil CI |

## Tampilan

**Detail per segmen** — setiap koneksi menampilkan progres byte-nya sendiri, lengkap dengan durasi, tipe MIME, dan posisi file.

![Detail segmen](https://kilatdm-0v7j.zai-ai.site/screenshots/detail-segmen.png)

**Tema terang** dan **dialog unduhan baru** dengan pintasan URL publik (Cloudflare, OVH, GitHub RAW) serta unduhan demo:

| Tema terang | Dialog unduhan baru |
| --- | --- |
| ![Tema terang](https://kilatdm-0v7j.zai-ai.site/screenshots/tema-terang.png) | ![Dialog unduhan baru](https://kilatdm-0v7j.zai-ai.site/screenshots/dialog-tambah.png) |

## Fitur

- **Unduhan multi-koneksi** dengan pemecahan Range: 1 file dibagi hingga 32 segmen paralel.
- **Mirror multi-sumber** *(baru di 1.1.0)* — URL cadangan dirotasi otomatis saat segmen gagal; probe memilih mirror yang hidup.
- **Penjadwal unduhan** *(baru di 1.1.0)* — mulai otomatis pada waktu yang ditentukan.
- **Aturan per-situs** *(baru di 1.1.0)* — User-Agent/Referer/maks koneksi khusus untuk situs tertentu.
- **Diagnosa gagal** *(baru di 1.1.0)* — setiap kegagalan disertai saran perbaikan berbahasa Indonesia.
- **Ekspor/impor pengaturan** *(baru di 1.1.0)* — `/api/backup` untuk cadangan & pemulihan.
- **Deteksi video otomatis (grabber)** — tempel URL di dialog unduhan baru, media terdeteksi langsung:
  - **X/Twitter**: varian MP4 semua resolusi + foto dari tweet (via syndication CDN),
  - **TikTok**: MP4 video+audio + musik latar + foto (via API mobile),
  - **YouTube**: semua format & kualitas (berfungsi penuh di versi desktop; server/datacenter IP ditolak verifikasi bot oleh YouTube),
  - **Halaman web umum**: og:video, tag `<video>/<source>`, JSON-LD, dan tautan .mp4/.mp3 langsung.
- **Kumpulan koneksi adaptif** — otomatis menghindari rate-limit server (mis. OVH membatasi ~5 koneksi/IP).
- **Jeda / lanjut / batal / coba lagi** — posisi byte per segmen disimpan, resume tidak mengulang dari nol.
- **Grafik kecepatan real-time** (2 menit terakhir) + statistik (aktif, selesai hari ini, total data).
- **Kategori otomatis**: Video, Musik, Gambar, Dokumen, Arsip, Program — dari ekstensi/MIME.
- **Batasi kecepatan global** dan jumlah unduhan serentak (antrian otomatis).
- **Mode demo** untuk melihat seluruh animasi tanpa internet.
- **File bisa diambil langsung** dari aplikasi (tombol Simpan → `GET /api/files/:id`).
- **Riwayat tersimpan** di `storage/tasks.json` — bertahan setelah restart server.

## Menjalankan di lokal

```bash
npm install
npm run dev      # buka http://localhost:3000
```

File hasil unduhan disimpan di `storage/downloads/`.

## Mendapatkan versi desktop (Windows, Linux, macOS)

**Cara termudah** — unduh installer terbaru dari [Releases](https://github.com/arjunlap/kilatdm/releases/latest). Jalur v2 (engine Rust + bundel `yt-dlp`, detail di [kilatdm-rs/README.md](kilatdm-rs/README.md)) tersedia sebagai:

- **Windows**: `KilatDM_…_x64-setup.exe` (NSIS)
- **Linux**: `.AppImage` / `.deb` / `.rpm`
- **macOS (Apple Silicon)**: `.dmg`
- **macOS (Intel)**: `.dmg …_x64.dmg`

Semua dibangun otomatis oleh CI dari tag `v2*` (workflow `release-tauri.yml`) dan dilampirkan ke Release. Jalur v1 (Electron) tetap bisa dibangun lewat workflow **Build Desktop** (`.github/workflows/build-desktop.yml`) di setiap push ke `main` — paket per-platform juga tersedia di tab **Actions → artifact**.

### Installer belum ditandatangani — tampilan pertama

KilatDM dibangun dengan CI gratis **tanpa sertifikat tanda tangan berbayar**, jadi OS menampilkan peringatan sekali di awal — hal normal untuk aplikasi open source:

- **Windows (SmartScreen)**: klik **More info → Run anyway**.
- **macOS (Gatekeeper)**: klik kanan aplikasi → **Open** (pembukaan pertama saja); alternatif terminal: `xattr -cr /Applications/KilatDM.app`.
- **Linux**: `.AppImage` → `chmod +x KilatDM_*.AppImage` lalu jalankan; `.deb` → `sudo dpkg -i KilatDM_*.deb`; `.rpm` → `sudo rpm -i KilatDM_*.rpm`.

### Verifikasi integritas

Setiap release (dibangun setelah workflow terbaru) menyertakan `SHA256SUMS.txt` dan **attestasi provenance** Sigstore — keduanya gratis, tanpa sertifikat berbayar:

```bash
sha256sum -c SHA256SUMS.txt                                                # cocokkan checksum installer
gh attestation verify KilatDM_2.0.4_x64-setup.exe --repo arjunlap/kilatdm  # provenance (butuh gh CLI)
```

> Praktik yang benar: paket hasil build (`.exe`, `.AppImage`, `.deb`, `.dmg`) **tidak di-commit** ke repo (bisa puluhan MB dan membuat kloning lambat). Semuanya selalu dibangun dari source lewat CI dan dilampirkan ke Releases/artifact.

> Ikon aplikasi juga tidak di-commit: `desktop/assets/generate_icons.py` menggambarnya secara deterministik (Pillow) — di CI otomatis; untuk build lokal jalankan sekali: `pip install pillow && python desktop/assets/generate_icons.py`, lalu di folder `desktop/` gunakan `npm run dist:win`, `dist:linux`, atau `dist:mac`.

## Struktur proyek

```
├── app/                    # Next.js App Router
│   ├── api/                # REST: tasks, settings, demo, files, grab
│   ├── globals.css         # design system (tema gelap/terang)
│   ├── layout.tsx
│   └── page.tsx            # UI utama (client)
├── components/             # SpeedChart, TaskItem, AddDialog, SettingsDialog, icons
├── lib/
│   ├── engine.ts           # download engine: multi-koneksi adaptif, retry, limiter
│   ├── grabber.ts          # deteksi video: YouTube, X/Twitter, TikTok, HTML umum
│   ├── categories.ts       # deteksi kategori file
│   ├── format.ts           # formatter bytes/kecepatan/ETA
│   └── types.ts
├── desktop/                # shell Electron (main.js + electron-builder.yml)
│   └── assets/             # generator ikon → icon.ico / icon.icns / icons/*.png
└── storage/                # riwayat + file terunduh (tidak di-commit)
```

Tangkapan layar aplikasi disaji langsung dari situs demo: [kilatdm-0v7j.zai-ai.site/screenshots](https://kilatdm-0v7j.zai-ai.site/screenshots/dashboard.png).

## Cara kerja akselerasi

1. **Probe**: permintaan `HEAD` (fallback `GET Range 0-0`) membaca `Content-Length`, `Accept-Ranges`, dan nama file dari `Content-Disposition`.
2. **Pemecahan segmen**: bila server mendukung Range, file dibagi rata sebanyak `maxConnectionsPerFile` (maks 32) dan setiap segmen membuka koneksi sendiri dengan header `Range: bytes=a-b`.
3. **Kumpulan koneksi dinamis**: semua segmen memperebutkan slot koneksi aktif; slot mengecil saat server membalas 429/5xx dan tumbuh kembali setelah 10 detik stabil.
4. **Tulisan posisi**: setiap chunk ditulis langsung ke offset segmen (`fs.write` dengan `position`) — resume cukup melanjutkan dari `start + received`.
5. **Sampel kecepatan**: agregat 1 detik dengan rata-rata bergerak EWMA; watchdog stall 120 detik mencegah hang selamanya.

## Lisensi

MIT — lihat [LICENSE](LICENSE).
