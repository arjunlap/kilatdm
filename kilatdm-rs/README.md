# KilatDM v2 — engine Rust murni (beta)

Fondasi **KilatDM v2**: inti download manager yang ditulis ulang dari
TypeScript ke **Rust murni** (tokio + reqwest/rustls + axum), tanpa runtime
Node — kini termasuk **UI dashboard tersemat** (v2.1), **grabber media**
(v2.2), **penyajian berkas hasil unduhan** (v2.3), **perilaku shell desktop**
(v2.4), dan **bundling installer otomatis 3 platform via CI** (Tauri).

Versi: `2.0.0-beta.3` · Lisensi: MIT · Rust stable ≥ 1.85

## yt-dlp — deteksi YouTube

Deteksi YouTube memakai biner [yt-dlp](https://github.com/yt-dlp/yt-dlp)
eksternal. Urutan resolusinya berlapis dan berhenti di yang pertama sah:

1. **Variabel lingkungan `KILATDM_YTDLP`** — jalur biner eksplisit.
2. **Bundel aplikasi desktop** — biner dipin ke `2026.12.12`, diunduh dan
   diverifikasi (SHA-256) oleh skrip build saat `cargo tauri build`
   (`beforeBuildCommand`), lalu dipasang berdampingan dengan aplikasi via
   Tauri `externalBin`; shell mengaktifkannya otomatis saat start
   (direktori bundel ditempel di awal `PATH` proses).
3. **Biner `yt-dlp` di `PATH` sistem**.

Bila tidak ada bundel — misalnya engine dijalankan dari source — pasang
sendiri: `pip install -U yt-dlp`, unduh dari laman rilis yt-dlp, atau
arahkan `KILATDM_YTDLP` ke lokasi biner. Versi desktop tidak butuh langkah
itu. Versi bundel sengaja dipin (bukan mengikuti `latest`) agar perilaku
deteksi stabil dan dapat diuji; pembaruan pin dilakukan lewat commit pada
`src-tauri/scripts/fetch-ytdlp.mjs`.

### Catatan build dari source

`tauri::generate_context!` memvalidasi keberadaan berkas
`bundle.externalBin` saat kompilasi, sehingga repo menyertakan **placeholder
0-byte** untuk ketiga target di `src-tauri/binaries/` — `cargo check` dan
`cargo build` selalu lulus tanpa unduhan apa pun. Saat `cargo tauri build`,
skrip `src-tauri/scripts/fetch-ytdlp.mjs` (dijalankan otomatis via
`beforeBuildCommand`, bekerja di ketiga platform CI) menimpa placeholder
dengan biner asli terverifikasi SHA-256 — jangan pernah memaketkan
placeholder. Build tanpa jaringan dapat dilewati dengan
`KILATDM_SKIP_YTDLP_FETCH=1` (hasilnya memuat placeholder — hanya untuk
pengujian tanpa deteksi YouTube).

### Kredit lisensi pihak ketiga

- [yt-dlp](https://github.com/yt-dlp/yt-dlp) — biner dibundel apa adanya
  (tanpa modifikasi) pada installer desktop KilatDM. Lisensi: **The
  Unlicense** (domain publik). Terima kasih kepada para pemelihara dan
  kontributor yt-dlp.
