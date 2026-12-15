//! Penyimpanan berkas hasil unduhan ke jalur lokal — dipakai shell desktop
//! (dialog simpan native Tauri, perintah `save_file_as`) dan dapat diuji
//! headless.
//!
//! Aliran: `GET {api_base}/api/files/{id}` pada engine lokal → tulis
//! bertahap ke berkas tujuan. Setiap potongan langsung ditulis ke disk
//! sehingga memori tetap kecil walau berkasnya besar.

use std::path::Path;

use anyhow::{bail, Context, Result};
use futures_util::StreamExt;
use tokio::io::AsyncWriteExt;

/// ID tugas yang sah: huruf/angka ASCII, tanda hubung, garis bawah.
/// Benteng tambahan bagi pemanggil luar (shell) sebelum menyusun URL —
/// endpoint server pun sudah memvalidasi ulang.
pub fn valid_task_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Unduh berkas hasil unduhan dari endpoint `GET {api_base}/api/files/{id}`
/// dan tulis ke `dest` secara streaming (tanpa memuat seluruh isi ke memori).
/// Mengembalikan jumlah byte yang tersimpan.
///
/// Bila gagal di tengah pengiriman, berkas parsial dihapus agar tidak
/// tersisa berkas rusak. Pesan kegagalan diangkat dari diagnosa server
/// (JSON `{"error": ...}`, berbahasa Indonesia) bila tersedia.
pub async fn save_endpoint_to_path(api_base: &str, id: &str, dest: &Path) -> Result<u64> {
    if !valid_task_id(id) {
        bail!("ID tugas tidak sah");
    }
    let url = format!("{}/api/files/{}", api_base.trim_end_matches('/'), id);
    let res = reqwest::get(&url)
        .await
        .with_context(|| format!("tidak dapat menghubungi {url}"))?;

    if !res.status().is_success() {
        let status = res.status();
        // Endpoint melaporkan kegagalan sebagai {"error": "..."} — angkat
        // pesan diagnosa bahasa Indonesia dari server bila ada.
        let pesan = res
            .text()
            .await
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_owned))
            .unwrap_or_else(|| format!("server menjawab HTTP {status}"));
        bail!("{pesan}");
    }

    // Loop penulisan dipisah agar pegangan berkas sudah tertutup saat
    // berkas parsial perlu dihapus (penting di Windows).
    let hasil = async {
        let mut file = tokio::fs::File::create(dest)
            .await
            .with_context(|| format!("tidak dapat membuat berkas {}", dest.display()))?;
        let mut stream = res.bytes_stream();
        let mut total: u64 = 0;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.context("koneksi terputus saat mengirim berkas")?;
            file.write_all(&chunk).await?;
            total += chunk.len() as u64;
        }
        file.flush().await?;
        // Sinkronisasi ke disk bersifat terbaik; sebagian filesystem menolak.
        if let Err(e) = file.sync_all().await {
            eprintln!("[kilatdm] sync_all gagal (diabaikan): {e}");
        }
        Ok::<u64, anyhow::Error>(total)
    }
    .await;

    match hasil {
        Ok(n) => Ok(n),
        Err(e) => {
            let _ = tokio::fs::remove_file(dest).await; // buang berkas parsial
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::valid_task_id;

    #[test]
    fn task_id_valid_accepts() {
        assert!(valid_task_id("t-1"));
        assert!(valid_task_id("A1_b2-c3"));
        assert!(valid_task_id(&"x".repeat(128)));
    }

    #[test]
    fn task_id_valid_rejects() {
        assert!(!valid_task_id(""));
        assert!(!valid_task_id("../escape"));
        assert!(!valid_task_id("a/b"));
        assert!(!valid_task_id("a b"));
        assert!(!valid_task_id("%2e%2e"));
        assert!(!valid_task_id("a:colon"));
        assert!(!valid_task_id(&"x".repeat(129)));
    }
}
