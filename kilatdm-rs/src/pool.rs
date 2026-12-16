//! Pool koneksi per segmen — port `downloadWithPool`/`attemptStream` dari
//! lib/engine.ts: kumpulan koneksi adaptif (mengecil saat HTTP 429/5xx,
//! tumbuh kembali saat stabil), retry per segmen (maks 14, reset saat ada
//! kemajuan), redirect manual dengan cek SSRF per hop, rotasi mirror
//! round-robin (fitur MDM), dan pembatas kecepatan global.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use crate::engine::{now_ms, percent_decode, sanitize_filename, seg_len, Engine, TaskShared};
use crate::ssrf::assert_public_url_sync;

pub(crate) const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36 KilatDM/2.0";

pub(crate) const BASE_HEADERS: [(&str, &str); 3] = [
    ("User-Agent", UA),
    ("Accept", "*/*"),
    ("Accept-Language", "id,en;q=0.8"),
];

pub(crate) struct ProbeResult {
    pub size: i64,
    pub accept_ranges: bool,
    pub mime: Option<String>,
    pub filename: Option<String>,
}

pub(crate) enum AttemptOutcome {
    Done,
    /// Gagal permanen — hentikan task (bukan di-retry)
    HardFail(String),
    /// Server membatasi (429/408/5xx) — kecilkan pool, tunggu lebih lama
    Limited(String),
    /// Gagal sementara — retry biasa
    Retry(String),
}

struct PoolState {
    active: usize,
    max: usize,
    inflight: usize,
    last_limit_at: f64,
    last_grow_at: f64,
}

struct SegWorker {
    idx: usize,
    start: u64,
    end: i64,
    received: f64,
}

pub(crate) async fn download_with_pool(
    eng: &Arc<Engine>,
    t: &Arc<Mutex<TaskShared>>,
    token: Arc<CancellationToken>,
) -> Result<()> {
    let (max, path, urls, segs) = {
        let g = t.lock().unwrap();
        let mut urls = vec![g.url.clone()];
        urls.extend(g.mirrors.iter().cloned());
        (
            g.connections.max(1),
            g.file_path.clone().unwrap_or_default(),
            urls,
            g.segments.clone(),
        )
    };
    if path.is_empty() {
        bail!("Path berkas belum ditentukan");
    }
    let path = PathBuf::from(path);
    let pool = Arc::new(Mutex::new(PoolState {
        active: max,
        max,
        inflight: 0,
        last_limit_at: 0.0,
        last_grow_at: 0.0,
    }));
    let rr = Arc::new(AtomicUsize::new(0));
    // FuturesUnordered: join berurutan indeks menunda cancel — segmen awal
    // yang masih retry-loop menahan await sampai habis percobaan, sementara
    // segmen lain (sudah HardFail) terus menyedot bandwidth untuk task
    // yang sudah pasti gagal.
    let mut handles = futures_util::stream::FuturesUnordered::new();
    for (idx, seg0) in segs.iter().enumerate() {
        let w = SegWorker {
            idx,
            start: seg0.start,
            end: seg0.end,
            received: seg0.received,
        };
        let eng2 = eng.clone();
        let t2 = t.clone();
        let token2 = token.clone();
        let pool2 = pool.clone();
        let rr2 = rr.clone();
        let urls2 = urls.clone();
        let path2 = path.clone();
        handles.push(tokio::spawn(async move {
            seg_worker(eng2, t2, token2, pool2, rr2, urls2, path2, w).await
        }));
    }
    // segmen pertama yang gagal permanen membatalkan sisanya via token —
    // hasil join diproses begitu selesai (bukan urutan spawn)
    let mut first_err: Option<anyhow::Error> = None;
    while let Some(joined) = handles.next().await {
        match joined {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                if first_err.is_none() {
                    token.cancel();
                    first_err = Some(e);
                }
            }
            Err(e) => {
                if first_err.is_none() {
                    token.cancel();
                    first_err = Some(anyhow!("join worker: {e}"));
                }
            }
        }
    }
    match first_err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

#[allow(clippy::too_many_arguments)]
async fn seg_worker(
    eng: Arc<Engine>,
    t: Arc<Mutex<TaskShared>>,
    token: Arc<CancellationToken>,
    pool: Arc<Mutex<PoolState>>,
    rr: Arc<AtomicUsize>,
    urls: Vec<String>,
    path: PathBuf,
    mut w: SegWorker,
) -> Result<()> {
    let seg_len_v = seg_len(w.start, w.end);
    let is_complete = |w: &SegWorker| w.end >= 0 && w.received >= seg_len_v;
    if is_complete(&w) {
        return Ok(());
    }
    if w.idx > 0 {
        // stagger: jangan buka semua koneksi serentak
        let ms = ((w.idx as u64 * 120) as f64).min(900.0) as u64;
        tokio::time::sleep(Duration::from_millis(ms)).await;
        if token.is_cancelled() {
            return Ok(());
        }
    }
    let mut f = tokio::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .await
        .with_context(|| format!("Gagal membuka berkas unduhan: {}", path.display()))?;
    f.seek(std::io::SeekFrom::Start(w.start + w.received as u64))
        .await?;
    let mut attempts = 0u32;
    let mut last_err: Option<String> = None;
    let mut progress_before = w.received;
    loop {
        if token.is_cancelled() {
            return Ok(());
        }
        if is_complete(&w) {
            return Ok(());
        }
        attempts += 1;
        if attempts > 14 {
            bail!(
                "{} — segmen #{} gagal berulang kali",
                last_err
                    .clone()
                    .unwrap_or_else(|| "segmen gagal".to_string()),
                w.idx
            );
        }
        // tunggu slot pada kumpulan koneksi
        loop {
            if token.is_cancelled() {
                return Ok(());
            }
            {
                let mut p = pool.lock().unwrap();
                if p.inflight < p.active {
                    p.inflight += 1;
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(140)).await;
        }
        let outcome = attempt_stream(&eng, &t, &token, &urls, &rr, &mut w, &mut f).await;
        {
            let mut p = pool.lock().unwrap();
            p.inflight = p.inflight.saturating_sub(1);
        }
        if token.is_cancelled() {
            return Ok(());
        }
        let limited = matches!(&outcome, AttemptOutcome::Limited(_));
        match &outcome {
            AttemptOutcome::Done => return Ok(()),
            AttemptOutcome::HardFail(e) => bail!("segmen #{}: {}", w.idx, e),
            AttemptOutcome::Limited(e) => {
                last_err = Some(e.clone());
                let mut p = pool.lock().unwrap();
                p.active = (p.active - 1).max(1);
                p.last_limit_at = now_ms();
            }
            AttemptOutcome::Retry(e) => {
                last_err = Some(e.clone());
            }
        }
        // ada kemajuan -> reset penghitung percobaan
        if w.received > progress_before {
            attempts = 0;
            progress_before = w.received;
        }
        // tumbuhkan kembali jumlah koneksi bila server sudah stabil
        {
            let mut p = pool.lock().unwrap();
            if p.active < p.max
                && now_ms() - p.last_limit_at > 10_000.0
                && now_ms() - p.last_grow_at > 6_000.0
            {
                p.active += 1;
                p.last_grow_at = now_ms();
            }
        }
        let wait_ms = if limited {
            1500u64
        } else {
            600u64 * (attempts.min(4) as u64)
        };
        tokio::time::sleep(Duration::from_millis(wait_ms)).await;
    }
}

/// Satu percobaan koneksi untuk satu segmen (fetch + tulis ke disk).
#[allow(clippy::too_many_arguments)]
async fn attempt_stream(
    eng: &Arc<Engine>,
    t: &Arc<Mutex<TaskShared>>,
    token: &CancellationToken,
    urls: &[String],
    rr: &AtomicUsize,
    w: &mut SegWorker,
    f: &mut tokio::fs::File,
) -> AttemptOutcome {
    let supports_range = t.lock().unwrap().supports_range;
    let mut pos = w.start + w.received as u64;
    if w.end >= 0 && pos > w.end as u64 {
        return AttemptOutcome::Done;
    }
    // URL berotasi round-robin (utama + mirror) tiap percobaan
    let url = urls[rr.fetch_add(1, Ordering::Relaxed) % urls.len()].clone();
    let mut headers = eng.headers_for(&url);
    if supports_range && w.end >= 0 {
        if let Ok(v) = reqwest::header::HeaderValue::from_str(&format!("bytes={}-{}", pos, w.end)) {
            headers.insert(reqwest::header::RANGE, v);
        }
    } else if supports_range && pos > 0 {
        if let Ok(v) = reqwest::header::HeaderValue::from_str(&format!("bytes={}-", pos)) {
            headers.insert(reqwest::header::RANGE, v);
        }
    }
    // Validasi Range: body non-206 = file utuh dari byte 0.
    // Hanya segmen pertama yang masih kosong boleh menyerapnya — segmen
    // lain menulis di offset salah = korupsi diam-diam.
    let ranged = w.start > 0 || pos > w.start;
    let res = match send_following(eng, reqwest::Method::GET, &url, headers, Some(token)).await {
        Ok(r) => r,
        Err(e) => {
            return if token.is_cancelled() {
                AttemptOutcome::Done
            } else {
                AttemptOutcome::Retry(describe_err(&e))
            };
        }
    };
    let status = res.status().as_u16();
    if !(200..300).contains(&status) {
        if status == 416 {
            // "bytes */<ukuran>" — file di server berubah sejak probe?
            let cr = res
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            let real = cr
                .rsplit('/')
                .next()
                .and_then(|t| t.trim().parse::<i64>().ok())
                .unwrap_or(-1);
            let total = t.lock().unwrap().total_bytes;
            if real >= 0 && total > 0 && real != total {
                return AttemptOutcome::HardFail(format!(
                    "Ukuran file berubah di server ({total} → {real} byte). Hapus lalu unduh ulang."
                ));
            }
            // 416 padahal segmen belum lengkap: jangan tandai selesai
            // (menghindari berkas korup diam-diam) — coba lagi.
            if w.received < seg_len(w.start, w.end) - 0.5 {
                return AttemptOutcome::Retry(
                    "Server menolak rentang (HTTP 416) — coba lagi".to_string(),
                );
            }
            return AttemptOutcome::Done;
        }
        if status == 429 || status == 408 || status >= 500 {
            return AttemptOutcome::Limited(format!("Server sibuk (HTTP {status})"));
        }
        return AttemptOutcome::HardFail(format!("Server menolak permintaan (HTTP {status})"));
    }
    if status != 206 && ranged {
        // Server tanpa dukungan Range tidak pernah dikirim header Range:
        // satu-satunya kelanjutan yang benar adalah mengulang segmen ini
        // dari byte 0. Dulu selamanya Retry (selalu 200 ditolak) sehingga
        // satu guncangan jaringan = task gagal permanen tanpa progres.
        if !supports_range && w.start == 0 && pos > w.start {
            let discarded = w.received;
            w.received = 0.0;
            if f.seek(std::io::SeekFrom::Start(0)).await.is_err() {
                return AttemptOutcome::Retry("Gagal seek ke awal berkas".to_string());
            }
            {
                let mut g = t.lock().unwrap();
                if let Some(s) = g.segments.get_mut(w.idx) {
                    s.received = 0.0;
                }
                g.received_bytes = (g.received_bytes - discarded).max(0.0);
                g.last_sample_bytes = g.received_bytes;
                g.stall_since = now_ms();
            }
            return AttemptOutcome::Retry(
                "Server tidak mendukung Range — segmen diulang dari awal".to_string(),
            );
        }
        return AttemptOutcome::Retry("Server mengabaikan Range (HTTP 200)".to_string());
    }
    if status == 206 {
        // Verifikasi 206: badan harus benar dimulai dari pos. Server/proksi
        // yang menjawab 206 dengan rentang lain menulis di offset salah
        // berarti korupsi diam-diam.
        if let Some(cr) = res
            .headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok())
        {
            let bad = cr
                .strip_prefix("bytes ")
                .and_then(|r| r.split(['-', '/']).next())
                .and_then(|s| s.trim().parse::<u64>().ok())
                .map(|s| s != pos)
                .unwrap_or(false);
            if bad {
                return AttemptOutcome::Retry(format!(
                    "Server mengawali 206 di byte lain (Content-Range: {cr}) — rentang salah"
                ));
            }
        }
    }
    let seg_len_v = seg_len(w.start, w.end);
    let mut stream = res.bytes_stream();
    loop {
        let next = tokio::select! {
            _ = token.cancelled() => None,
            c = stream.next() => c,
        };
        let chunk = match next {
            Some(Ok(b)) => b,
            Some(Err(e)) => {
                return AttemptOutcome::Retry(e.to_string());
            }
            None => break,
        };
        // pembatas kecepatan global
        let allowance_now = *eng.allowance.lock().unwrap();
        if allowance_now.is_finite() {
            loop {
                if token.is_cancelled() {
                    return AttemptOutcome::Done;
                }
                {
                    let mut a = eng.allowance.lock().unwrap();
                    if *a > 0.0 {
                        *a -= chunk.len() as f64;
                        break;
                    }
                }
                // menunggu kuota limiter ≠ koneksi macet: segarkan stallSince
                {
                    let mut g = t.lock().unwrap();
                    g.stall_since = now_ms();
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        let room: u64 = if w.end < 0 {
            u64::MAX
        } else {
            (w.end as u64 + 1).saturating_sub(pos)
        };
        if room == 0 {
            break;
        }
        let n = (chunk.len() as u64).min(room) as usize;
        if let Err(e) = f.write_all(&chunk[..n]).await {
            return AttemptOutcome::HardFail(format!(
                "Gagal menulis berkas: {e} — periksa ruang disk/izin folder"
            ));
        }
        pos += n as u64;
        w.received += n as f64;
        {
            let mut g = t.lock().unwrap();
            if let Some(s) = g.segments.get_mut(w.idx) {
                s.received = w.received;
            }
            g.received_bytes += n as f64;
            g.stall_since = now_ms();
        }
        if n < chunk.len() {
            break; // segmen penuh
        }
    }
    if token.is_cancelled() {
        return AttemptOutcome::Done;
    }
    if w.end >= 0 && w.received < seg_len_v - 0.5 {
        return AttemptOutcome::Retry("Koneksi terputus di tengah segmen".to_string());
    }
    AttemptOutcome::Done
}

/// Wrapper request dengan redirect manual (maks 5 hop) + cek SSRF per hop.
pub(crate) async fn send_following(
    eng: &Engine,
    method: reqwest::Method,
    url: &str,
    headers: reqwest::header::HeaderMap,
    token: Option<&CancellationToken>,
) -> Result<reqwest::Response> {
    let mut current = url.to_string();
    for hop in 0..6u32 {
        // URL publik bisa me-redirect ke host internal — tolak tiap hop
        if !eng.allow_private {
            assert_public_url_sync(&current)?;
        }
        let req = eng
            .client
            .request(method.clone(), &current)
            .headers(headers.clone());
        let res = match token {
            Some(tk) => tokio::select! {
                _ = tk.cancelled() => bail!("Dibatalkan"),
                r = req.send() => r?,
            },
            None => req.send().await?,
        };
        let st = res.status();
        if [301, 302, 303, 307, 308].contains(&st.as_u16()) && hop < 5 {
            let loc = res
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            if let Some(loc) = loc {
                current = reqwest::Url::parse(&current)?.join(&loc)?.to_string();
                continue;
            }
            return Ok(res); // redirect tanpa Location
        }
        return Ok(res);
    }
    bail!("Terlalu banyak redirect");
}

pub(crate) async fn probe_url(eng: &Engine, url: &str) -> Result<ProbeResult> {
    // 1) coba HEAD
    let h = eng.headers_for(url);
    if let Ok(res) = send_following(eng, reqwest::Method::HEAD, url, h, None).await {
        if res.status().is_success() {
            return Ok(headers_to_probe(res.headers()));
        }
    }
    // 2) fallback: GET dengan Range 0-0
    let mut h = eng.headers_for(url);
    h.insert(
        reqwest::header::RANGE,
        reqwest::header::HeaderValue::from_static("bytes=0-0"),
    );
    let res = send_following(eng, reqwest::Method::GET, url, h, None)
        .await
        .map_err(|e| anyhow!("Tidak bisa mengakses URL: {}", e))?;
    let mut probe = headers_to_probe(res.headers());
    if res.status().as_u16() == 206 {
        probe.accept_ranges = true;
        // body hanya ±1 byte — terbuang saat response di-drop
    }
    Ok(probe)
}

fn headers_to_probe(h: &reqwest::header::HeaderMap) -> ProbeResult {
    let gv = |k: &reqwest::header::HeaderName| {
        h.get(k)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string())
    };
    let len = gv(&reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(-1);
    let cr = gv(&reqwest::header::CONTENT_RANGE).unwrap_or_default(); // "bytes 0-0/12345"
    let mut size = len;
    if cr.contains('/') {
        if let Some(total) = cr
            .rsplit('/')
            .next()
            .and_then(|t| t.trim().parse::<i64>().ok())
        {
            size = total;
        }
    }
    let accept_ranges = gv(&reqwest::header::ACCEPT_RANGES)
        .map(|v| v.to_lowercase().contains("bytes"))
        .unwrap_or(false);
    let cd = gv(&reqwest::header::CONTENT_DISPOSITION).unwrap_or_default();
    let filename = filename_from_disposition(&cd).map(|n| sanitize_filename(&n));
    ProbeResult {
        size,
        accept_ranges,
        mime: gv(&reqwest::header::CONTENT_TYPE).filter(|s| !s.is_empty()),
        filename,
    }
}

fn filename_from_disposition(cd: &str) -> Option<String> {
    // to_ascii_lowercase (bukan to_lowercase): panjang byte tetap sama,
    // sehingga indeks `find` di versi kecil valid untuk memotong `cd`
    // asli — to_lowercase bisa mengubah panjang byte (mis. 'İ') dan
    // memotong di tengah karakter UTF-8 → panic.
    let lower = cd.to_ascii_lowercase();
    if let Some(i) = lower.find("filename*=") {
        let rest = &cd[i + 10..];
        let rest = rest.split(';').next().unwrap_or(rest);
        let rest = rest
            .strip_prefix("UTF-8''")
            .or_else(|| rest.strip_prefix("utf-8''"))
            .unwrap_or(rest);
        return Some(percent_decode(rest));
    }
    if let Some(i) = lower.find("filename=") {
        let rest = &cd[i + 9..];
        let rest = rest.split(';').next().unwrap_or(rest).trim();
        return Some(rest.trim_matches('"').to_string());
    }
    None
}

pub(crate) fn describe_err(e: &anyhow::Error) -> String {
    if let Some(r) = e.downcast_ref::<reqwest::Error>() {
        if r.is_timeout() {
            return "Koneksi gagal (waktu tunggu habis)".to_string();
        }
        if r.is_connect() {
            return "Koneksi gagal — server tidak dapat dihubungi".to_string();
        }
        if let Some(st) = r.status() {
            return format!("Kesalahan HTTP {}", st.as_u16());
        }
        if r.is_body() || r.is_decode() {
            return "Aliran data terputus di tengah unduhan".to_string();
        }
        return format!("Koneksi gagal ({r})");
    }
    e.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Content-Disposition dengan karakter multi-byte sebelum filename*
    /// tidak boleh memotong `cd` di tengah karakter UTF-8 (dulu panic:
    /// to_lowercase() mengubah panjang byte, indeks `find` jadi salah).
    #[test]
    fn disposition_unicode_tidak_panik() {
        let cd = "attachment; filename=İğüdşçé\u{301}kümé.mp4; filename*=UTF-8''hasil%20bersih.mp4";
        let n = filename_from_disposition(cd);
        assert_eq!(n.as_deref(), Some("hasil bersih.mp4"));
        // pola umum tetap benar
        assert_eq!(
            filename_from_disposition("attachment; filename=\"laporan 2026.pdf\"").as_deref(),
            Some("laporan 2026.pdf")
        );
        assert_eq!(
            filename_from_disposition("ATTACHMENT; FILENAME*=UTF-8''A%20B.mkv").as_deref(),
            Some("A B.mkv")
        );
        assert!(filename_from_disposition("attachment").is_none());
    }
}
