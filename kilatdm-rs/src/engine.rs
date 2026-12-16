//! Inti engine unduhan — port `lib/engine.ts` ke Rust murni.
//!
//! Konkurensi: registry `RwLock<HashMap<id, Arc<Mutex<TaskShared>>>>`,
//! satu `CancellationToken` per eksekusi (pengganti counter `gen` di TS).
//! Aturan kunci: task lock TIDAK dipegang bersama lock lain kecuali rng
//! (urutan task→rng konsisten di semua jalur; tidak ada jalur rng→task).
//!
//! Fitur yang diport di sini: antrean dengan batas unduhan paralel,
//! penjadwal mulai otomatis (scheduledAt), mirror multi-sumber, watchdog
//! stall 2 menit, sampling kecepatan 1 detik, mode demo untuk UI,
//! persistensi tasks.json atomik, dan ekspor/impor (backup).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use tokio_util::sync::CancellationToken;

use crate::categories::{categorize_file, ensure_extension};
use crate::pool::{self, BASE_HEADERS, ProbeResult, UA};
use crate::ssrf::assert_public_url;
use crate::types::{PublicTask, Segment, Settings, SettingsPatch, TaskStatus, Totals};

pub const MAX_CONNECTIONS: usize = 32;
pub const MIN_SEGMENT_BYTES: u64 = 512 * 1024;
const STALL_TIMEOUT_MS: f64 = 120_000.0;
const HISTORY_MAX: usize = 180;
const MAX_MIRRORS: usize = 4;

pub fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as f64
}

/// PRNG ringan (LCG) untuk dinamika demo & id — tanpa crate tambahan.
struct Rng(u64);
impl Rng {
    fn f32(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f32) / (u32::MAX as f32)
    }
}

/// Panjang segmen dalam byte (end=-1 berarti tak diketahui → INFINITY).
pub(crate) fn seg_len(start: u64, end: i64) -> f64 {
    if end < 0 {
        f64::INFINITY
    } else {
        end as f64 - start as f64 + 1.0
    }
}

/// Seluruh state task yang dibagi antar tick/worker (dilindungi Mutex).
#[derive(Debug, Clone)]
pub struct TaskShared {
    pub id: String,
    pub url: String,
    pub mirrors: Vec<String>,
    pub filename: String,
    pub category: String,
    pub status: TaskStatus,
    pub total_bytes: i64,
    pub received_bytes: f64,
    pub speed_bps: f64,
    pub segments: Vec<Segment>,
    pub connections: usize,
    pub supports_range: bool,
    pub mime: Option<String>,
    pub error: Option<String>,
    pub diagnosis: Option<String>,
    pub demo: bool,
    pub demo_speed_bps: f64,
    pub created_at: f64,
    pub started_at: Option<f64>,
    pub completed_at: Option<f64>,
    pub scheduled_at: Option<f64>,
    pub file_path: Option<String>,
    // runtime saja (tidak dipersist)
    pub last_sample_bytes: f64,
    pub stall_since: f64,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PersistedTask {
    id: String,
    url: String,
    #[serde(default)]
    mirrors: Vec<String>,
    filename: String,
    category: String,
    status: TaskStatus,
    total_bytes: i64,
    received_bytes: f64,
    segments: Vec<Segment>,
    connections: usize,
    supports_range: bool,
    #[serde(default)]
    mime: Option<String>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    diagnosis: Option<String>,
    demo: bool,
    #[serde(default)]
    demo_speed_bps: f64,
    created_at: f64,
    #[serde(default)]
    started_at: Option<f64>,
    #[serde(default)]
    completed_at: Option<f64>,
    #[serde(default)]
    scheduled_at: Option<f64>,
    #[serde(default)]
    file_path: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PersistShape {
    settings: Option<Settings>,
    tasks: Vec<PersistedTask>,
}

pub fn downloads_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("downloads")
}

fn clamp_settings(s: &mut Settings) {
    s.max_connections_per_file = s.max_connections_per_file.clamp(1, MAX_CONNECTIONS);
    s.max_concurrent_downloads = s.max_concurrent_downloads.clamp(1, 10);
    s.speed_limit_kbps = s.speed_limit_kbps.clamp(0.0, 10_000_000.0);
    s.site_rules.retain(|r| !r.host.trim().is_empty());
}

/// Diagnosa kegagalan berbahasa Indonesia — port fitur MDM ("kenapa tidak
/// bisa konek"). Memetakan pola pesan error menjadi saran konkret.
pub fn diagnose(message: &str) -> String {
    let m = message.to_lowercase();
    if m.contains("getaddrinfo") || m.contains("enotfound") || m.contains("dns") {
        "DNS gagal — periksa koneksi internet atau pengaturan DNS; bila situs diblokir ISP, coba VPN atau mirror.".into()
    } else if m.contains("waktu tunggu habis") || m.contains("etimedout") || m.contains("timeout") {
        "Koneksi timeout — jaringan lambat/tidak stabil atau server sibuk; kurangi jumlah koneksi atau coba lagi nanti.".into()
    } else if m.contains("econnrefused") {
        "Server menolak koneksi — port tertutup atau firewall; periksa juga antivirus lokal.".into()
    } else if m.contains("econnreset") || m.contains("terputus") || m.contains("aliran") {
        "Koneksi direset di tengah jalan — jaringan tidak stabil; kurangi koneksi, gunakan kabel, atau mirror alternatif.".into()
    } else if m.contains("cert") || m.contains("tls") || m.contains("ssl") {
        "Sertifikat TLS bermasalah — periksa tanggal/jam sistem, proxy, atau antivirus yang menyisipkan sertifikat.".into()
    } else if m.contains("http 403") {
        "Server menolak (403) — biasanya butuh User-Agent/Referer khusus; atur di Aturan Situs atau gunakan mirror.".into()
    } else if m.contains("http 429") {
        "Dibatasi server (429) — terlalu banyak permintaan; kurangi koneksi per file dan coba lagi.".into()
    } else if m.contains("http 5") || m.contains("server sibuk") {
        "Server sibuk/gagal (5xx) — coba lagi nanti atau gunakan mirror.".into()
    } else if m.contains("gagal menulis") || m.contains("permission") || m.contains("akses ditolak") {
        "Gagal menulis berkas — periksa izin folder unduhan dan sisa ruang disk.".into()
    } else if m.contains("ssrf") {
        "URL menuju jaringan internal — engine menolak demi keamanan; gunakan URL publik.".into()
    } else {
        "Lihat pesan kesalahan di atas; coba ulangi, gunakan mirror, atau periksa jaringan.".into()
    }
}

pub struct Engine {
    pub tasks: RwLock<HashMap<String, Arc<Mutex<TaskShared>>>>,
    tokens: Mutex<HashMap<String, Arc<CancellationToken>>>,
    pub settings: RwLock<Settings>,
    pub history: Mutex<Vec<f64>>,
    pub(crate) allowance: Mutex<f64>,
    rng: Mutex<Rng>,
    pub data_dir: PathBuf,
    pub allow_private: bool,
    pub(crate) client: reqwest::Client,
}

impl Engine {
    /// Buat engine. `allow_private` hanya untuk pengujian loopback.
    /// Harus dipanggil di dalam runtime tokio (tick di-spawn di sini).
    pub fn new(data_dir: PathBuf, allow_private: bool) -> Arc<Self> {
        std::fs::create_dir_all(downloads_dir(&data_dir)).ok();
        let seed = now_ms() as u64 ^ (std::process::id() as u64) << 17;
        let eng = Arc::new(Self {
            tasks: RwLock::new(HashMap::new()),
            tokens: Mutex::new(HashMap::new()),
            settings: RwLock::new(Settings::default()),
            history: Mutex::new(Vec::new()),
            allowance: Mutex::new(f64::INFINITY),
            rng: Mutex::new(Rng(seed)),
            data_dir,
            allow_private,
            client: reqwest::Client::builder()
                .pool_max_idle_per_host(64)
                .tcp_nodelay(true)
                .user_agent(UA)
                .connect_timeout(Duration::from_secs(15))
                .read_timeout(Duration::from_secs(20)) // aliran diam >20 dtk diputus → segmen di-retry
                .redirect(reqwest::redirect::Policy::none()) // redirect manual: cek SSRF tiap hop
                .build()
                .expect("gagal membangun HTTP client"),
        });
        eng.load_persisted();
        let e1 = eng.clone();
        tokio::spawn(async move {
            let mut iv = tokio::time::interval(Duration::from_secs(1));
            loop {
                iv.tick().await;
                e1.sample_tick();
            }
        });
        let e2 = eng.clone();
        tokio::spawn(async move {
            let mut iv = tokio::time::interval(Duration::from_millis(250));
            loop {
                iv.tick().await;
                e2.demo_tick();
            }
        });
        eng
    }

    fn new_id(&self) -> String {
        let mut r = self.rng.lock().unwrap();
        format!("k{:x}-{:08x}", now_ms() as u64, (r.f32() * u32::MAX as f32) as u32)
    }

    pub fn task_arc(&self, id: &str) -> Option<Arc<Mutex<TaskShared>>> {
        self.tasks.read().unwrap().get(id).cloned()
    }

    /// Berkas hasil unduhan untuk penyajian `/api/files/{id}` (port
    /// `app/api/files/[id]/route.ts` v1): 404 tak ditemukan/berkas hilang,
    /// 400 demo atau path tak sah, 409 belum selesai.
    pub fn file_entry(&self, id: &str) -> Result<(PathBuf, String), (u16, String)> {
        let Some(arc) = self.task_arc(id) else {
            return Err((404, "Unduhan tidak ditemukan".into()));
        };
        let (path, fname) = {
            let g = arc.lock().unwrap();
            if g.demo {
                return Err((400, "Unduhan demo tidak memiliki file asli".into()));
            }
            if g.status != TaskStatus::Completed {
                return Err((409, "File belum selesai diunduh".into()));
            }
            let p = g
                .file_path
                .clone()
                .map(PathBuf::from)
                .unwrap_or_else(|| downloads_dir(&self.data_dir).join(&g.filename));
            (p, g.filename.clone())
        };
        // penahanan path: berkas harus tetap di dalam folder downloads
        let base = downloads_dir(&self.data_dir);
        if !path.starts_with(&base) {
            return Err((400, "Path file tidak sah".into()));
        }
        match std::fs::metadata(&path) {
            Ok(m) if m.is_file() => Ok((path, fname)),
            _ => Err((404, "File tidak ditemukan di penyimpanan".into())),
        }
    }

    // ---------- persistensi ----------

    fn load_persisted(&self) {
        let file = self.data_dir.join("tasks.json");
        let Ok(raw) = std::fs::read_to_string(&file) else {
            return;
        };
        let Ok(shape) = serde_json::from_str::<PersistShape>(&raw) else {
            eprintln!("[engine] tasks.json tidak valid — diabaikan");
            return;
        };
        if let Some(mut s) = shape.settings {
            clamp_settings(&mut s);
            *self.settings.write().unwrap() = s;
        }
        let now = now_ms();
        for t in shape.tasks {
            if t.id.is_empty() || t.url.is_empty() {
                continue;
            }
            let mut status = t.status;
            if matches!(
                status,
                TaskStatus::Downloading | TaskStatus::Connecting | TaskStatus::Queued
            ) {
                status = TaskStatus::Paused; // server baru nyala, lanjutkan manual
            }
            let demo_speed_bps = if t.demo && t.demo_speed_bps <= 0.0 {
                let mut r = self.rng.lock().unwrap();
                (4.0 + r.f32() as f64 * 8.0) * 1024.0 * 1024.0
            } else {
                t.demo_speed_bps
            };
            let received = t.received_bytes;
            let id = t.id.clone();
            let arc = Arc::new(Mutex::new(TaskShared {
                id,
                url: t.url,
                mirrors: t.mirrors,
                filename: t.filename,
                category: t.category,
                status,
                total_bytes: t.total_bytes,
                received_bytes: received,
                speed_bps: 0.0,
                segments: t.segments,
                connections: t.connections,
                supports_range: t.supports_range,
                mime: t.mime,
                error: t.error,
                diagnosis: t.diagnosis,
                demo: t.demo,
                demo_speed_bps,
                created_at: t.created_at,
                started_at: t.started_at,
                completed_at: t.completed_at,
                scheduled_at: t.scheduled_at,
                file_path: t.file_path,
                last_sample_bytes: received,
                stall_since: now,
            }));
            let tid = arc.lock().unwrap().id.clone();
            self.tasks.write().unwrap().insert(tid, arc);
        }
    }

    pub fn persist(&self) {
        let settings = Some(self.settings.read().unwrap().clone());
        let mut tasks = Vec::new();
        for t in self.tasks.read().unwrap().values() {
            let g = t.lock().unwrap();
            tasks.push(PersistedTask {
                id: g.id.clone(),
                url: g.url.clone(),
                mirrors: g.mirrors.clone(),
                filename: g.filename.clone(),
                category: g.category.clone(),
                status: g.status,
                total_bytes: g.total_bytes,
                received_bytes: g.received_bytes,
                segments: g.segments.clone(),
                connections: g.connections,
                supports_range: g.supports_range,
                mime: g.mime.clone(),
                error: g.error.clone(),
                diagnosis: g.diagnosis.clone(),
                demo: g.demo,
                demo_speed_bps: g.demo_speed_bps,
                created_at: g.created_at,
                started_at: g.started_at,
                completed_at: g.completed_at,
                scheduled_at: g.scheduled_at,
                file_path: g.file_path.clone(),
            });
        }
        let shape = PersistShape { settings, tasks };
        let tmp = self.data_dir.join("tasks.json.tmp");
        let dst = self.data_dir.join("tasks.json");
        if let Ok(json) = serde_json::to_string(&shape) {
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &dst); // atomik
            }
        }
    }

    // ---------- sampling kecepatan / watchdog ----------

    fn sample_tick(self: &Arc<Self>) {
        // isi ulang kuota pembatas kecepatan
        let limit = self.settings.read().unwrap().speed_limit_kbps;
        *self.allowance.lock().unwrap() = if limit > 0.0 {
            limit * 1024.0
        } else {
            f64::INFINITY
        };

        let now = now_ms();
        let snap: Vec<Arc<Mutex<TaskShared>>> =
            self.tasks.read().unwrap().values().cloned().collect();
        let mut global = 0.0;
        let mut to_fail: Vec<(Arc<Mutex<TaskShared>>, String)> = Vec::new();
        for t in &snap {
            let mut g = t.lock().unwrap();
            if g.status != TaskStatus::Downloading {
                if !matches!(
                    g.status,
                    TaskStatus::Paused | TaskStatus::Queued | TaskStatus::Connecting
                ) {
                    g.speed_bps = 0.0;
                }
                continue;
            }
            if g.demo {
                global += g.speed_bps;
                continue;
            }
            let delta = (g.received_bytes - g.last_sample_bytes).max(0.0);
            g.last_sample_bytes = g.received_bytes;
            g.speed_bps = if g.speed_bps > 0.0 {
                g.speed_bps * 0.4 + delta * 0.6
            } else {
                delta
            };
            global += g.speed_bps;
            if delta > 0.0 {
                g.stall_since = now;
            } else if now - g.stall_since > STALL_TIMEOUT_MS {
                to_fail.push((
                    t.clone(),
                    "Koneksi macet (tidak ada data >2 mnt)".to_string(),
                ));
            }
        }
        for (t, msg) in to_fail {
            self.fail_task(&t, &msg);
        }
        let mut hist = self.history.lock().unwrap();
        hist.push(global);
        if hist.len() > HISTORY_MAX {
            hist.remove(0);
        }
        drop(hist);
        self.ensure_queue();
    }

    fn demo_tick(self: &Arc<Self>) {
        let now = now_ms();
        let limit = self.settings.read().unwrap().speed_limit_kbps;
        let snap: Vec<Arc<Mutex<TaskShared>>> =
            self.tasks.read().unwrap().values().cloned().collect();
        let mut demo_aktif = 0usize;
        for t in &snap {
            let g = t.lock().unwrap();
            if g.demo && g.status == TaskStatus::Downloading {
                demo_aktif += 1;
            }
        }
        for t in snap {
            let mut g = t.lock().unwrap();
            if !g.demo || g.status != TaskStatus::Downloading {
                continue;
            }
            let (r1, r2) = {
                let mut r = self.rng.lock().unwrap();
                (r.f32() as f64, r.f32() as f64)
            };
            if g.demo_speed_bps <= 0.0 {
                g.demo_speed_bps = (3.0 + r1 * 9.0) * 1024.0 * 1024.0;
            }
            let mut inc = (g.demo_speed_bps / 4.0) * (0.75 + r2 * 0.5);
            if limit > 0.0 {
                // kuota limiter dibagi rata antar semua task demo aktif (bukan per task)
                inc = inc.min(limit * 1024.0 / 4.0 / demo_aktif.max(1) as f64);
            }
            let remaining = g.total_bytes as f64 - g.received_bytes;
            inc = inc.min(remaining.max(0.0));
            let open: Vec<usize> = g
                .segments
                .iter()
                .enumerate()
                .filter(|(_, s)| s.received < seg_len(s.start, s.end))
                .map(|(i, _)| i)
                .collect();
            if open.is_empty() && remaining <= 0.0 {
                drop(g);
                self.complete_task(&t);
                continue;
            }
            let weights: Vec<f64> = {
                let mut r = self.rng.lock().unwrap();
                (0..open.len()).map(|_| 0.5 + r.f32() as f64).collect()
            };
            let w_sum: f64 = weights.iter().sum();
            let mut left = inc;
            for (k, &si) in open.iter().enumerate() {
                let s = &mut g.segments[si];
                let len = seg_len(s.start, s.end);
                let cap = (len - s.received).max(0.0);
                let mut piece = if w_sum > 0.0 {
                    inc * weights[k] / w_sum
                } else {
                    0.0
                };
                piece = piece.min(cap).min(left);
                if !piece.is_finite() || piece < 0.0 {
                    piece = 0.0;
                }
                s.received += piece;
                left -= piece;
                g.received_bytes += piece;
            }
            g.stall_since = now;
            g.speed_bps = if g.speed_bps > 0.0 {
                g.speed_bps * 0.5 + inc * 4.0 * 0.5
            } else {
                inc * 4.0
            };
            // snap: hindari sisa floating-point yang tak pernah mencapai total
            if g.total_bytes > 0
                && (g.total_bytes as f64 - g.received_bytes < 1024.0
                    || g.received_bytes >= g.total_bytes as f64)
            {
                g.received_bytes = g.total_bytes as f64;
                for s in g.segments.iter_mut() {
                    let len = seg_len(s.start, s.end);
                    if len.is_finite() {
                        s.received = len;
                    }
                }
                drop(g);
                self.complete_task(&t);
            }
        }
    }

    // ---------- API publik engine ----------

    pub async fn add_real(
        self: &Arc<Self>,
        url: &str,
        filename: Option<&str>,
        mirrors: Vec<String>,
        scheduled_at: Option<f64>,
    ) -> Result<PublicTask> {
        let clean = url.trim().to_string();
        if !clean.starts_with("http://") && !clean.starts_with("https://") {
            bail!("URL harus diawali http:// atau https://");
        }
        if clean.len() > 2048 {
            bail!("URL terlalu panjang (maks 2048 karakter)");
        }
        let mut urls = vec![clean];
        for m in mirrors.into_iter().take(MAX_MIRRORS) {
            let m = m.trim().to_string();
            if (m.starts_with("http://") || m.starts_with("https://"))
                && m.len() <= 2048
                && !urls.contains(&m)
            {
                urls.push(m);
            }
        }
        // SSRF: localhost/LAN/metadata cloud tidak boleh dijangkau engine
        for u in &urls {
            assert_public_url(u, self.allow_private).await?;
        }
        // probe: coba URL utama, lalu mirror (yang pertama bisa dijangkau)
        let mut probe: Option<ProbeResult> = None;
        let mut last_err: Option<anyhow::Error> = None;
        for u in &urls {
            match pool::probe_url(self, u).await {
                Ok(p) => {
                    probe = Some(p);
                    break;
                }
                Err(e) => last_err = Some(e),
            }
        }
        let probe = probe.ok_or_else(|| {
            last_err.unwrap_or_else(|| anyhow!("Tidak bisa mengakses URL"))
        })?;

        // Nama file: dari opsi, dari Content-Disposition server, atau dari URL.
        let raw_name = filename
            .map(sanitize_filename)
            .filter(|s| !s.is_empty())
            .or(probe.filename.clone())
            .unwrap_or_else(|| filename_from_url(&urls[0]));
        let fname = ensure_extension(raw_name, probe.mime.as_deref());
        let category = categorize_file(&fname, probe.mime.as_deref());
        let unique = self.unique_filename(&fname);

        let task = TaskShared {
            id: self.new_id(),
            url: urls[0].clone(),
            mirrors: urls[1..].to_vec(),
            filename: unique.clone(),
            category,
            status: TaskStatus::Queued,
            total_bytes: probe.size,
            received_bytes: 0.0,
            speed_bps: 0.0,
            segments: Vec::new(),
            connections: 1,
            supports_range: probe.accept_ranges && probe.size > 0,
            mime: probe.mime,
            error: None,
            diagnosis: None,
            demo: false,
            demo_speed_bps: 0.0,
            created_at: now_ms(),
            started_at: None,
            completed_at: None,
            scheduled_at,
            file_path: Some(
                downloads_dir(&self.data_dir)
                    .join(&unique)
                    .to_string_lossy()
                    .into_owned(),
            ),
            last_sample_bytes: 0.0,
            stall_since: now_ms(),
        };
        let id = task.id.clone();
        let arc = Arc::new(Mutex::new(task));
        self.tasks.write().unwrap().insert(id, arc.clone());
        self.persist();
        self.ensure_queue();
        Ok(self.to_public(&arc))
    }

    pub fn add_demo(self: &Arc<Self>, size_mb: f64, name: Option<&str>) -> Result<PublicTask> {
        let mb = size_mb.clamp(1.0, 4096.0).round() as u64;
        let total = mb * 1024 * 1024;
        let base = sanitize_filename(
            &name
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("contoh-{}mb.dat", mb)),
        );
        let filename = ensure_extension(base, Some("application/octet-stream"));
        let category = categorize_file(&filename, None);
        let n = {
            let max_c = self.settings.read().unwrap().max_connections_per_file;
            ((total / (1024 * 1024)).max(1) as usize)
                .min(max_c)
                .clamp(1, MAX_CONNECTIONS)
        };
        let segments = split_segments(total as i64, n);
        let demo_speed_bps = {
            let mut r = self.rng.lock().unwrap();
            (3.0 + r.f32() as f64 * 9.0) * 1024.0 * 1024.0
        };
        let task = TaskShared {
            id: self.new_id(),
            url: "demo://kilatdm/simulasi".into(),
            mirrors: vec![],
            filename,
            category,
            status: TaskStatus::Queued,
            total_bytes: total as i64,
            received_bytes: 0.0,
            speed_bps: 0.0,
            segments,
            connections: n,
            supports_range: true,
            mime: None,
            error: None,
            diagnosis: None,
            demo: true,
            demo_speed_bps,
            created_at: now_ms(),
            started_at: None,
            completed_at: None,
            scheduled_at: None,
            file_path: None,
            last_sample_bytes: 0.0,
            stall_since: now_ms(),
        };
        let id = task.id.clone();
        let arc = Arc::new(Mutex::new(task));
        self.tasks.write().unwrap().insert(id, arc.clone());
        self.persist();
        self.ensure_queue();
        Ok(self.to_public(&arc))
    }

    fn unique_filename(&self, name: &str) -> String {
        let mut candidate = name.to_string();
        let mut i = 1;
        while self.name_taken(&candidate) {
            candidate = match name.rsplit_once('.') {
                Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({i}).{ext}"),
                _ => format!("{name} ({i})"),
            };
            i += 1;
        }
        candidate
    }

    fn name_taken(&self, name: &str) -> bool {
        for t in self.tasks.read().unwrap().values() {
            if t.lock().unwrap().filename == name {
                return true;
            }
        }
        downloads_dir(&self.data_dir).join(name).exists()
    }

    pub fn action(self: &Arc<Self>, id: &str, action: &str) -> Result<()> {
        let t = self
            .task_arc(id)
            .ok_or_else(|| anyhow!("Unduhan tidak ditemukan"))?;
        match action {
            "pause" => self.pause_task(&t),
            "resume" => self.resume_task(&t),
            "cancel" => self.cancel_task(&t),
            "retry" => self.retry_task(&t),
            _ => bail!("Aksi tidak dikenal"),
        }
        Ok(())
    }

    pub fn remove(self: &Arc<Self>, id: &str) -> Result<()> {
        let t = self
            .task_arc(id)
            .ok_or_else(|| anyhow!("Unduhan tidak ditemukan"))?;
        self.remove_task(&t);
        Ok(())
    }

    pub fn update_settings(&self, p: &SettingsPatch) -> Settings {
        {
            let mut g = self.settings.write().unwrap();
            if let Some(v) = p.max_connections_per_file {
                g.max_connections_per_file = v.clamp(1, MAX_CONNECTIONS);
            }
            if let Some(v) = p.max_concurrent_downloads {
                g.max_concurrent_downloads = v.clamp(1, 10);
            }
            if let Some(v) = p.speed_limit_kbps {
                g.speed_limit_kbps = v.clamp(0.0, 10_000_000.0);
            }
            if let Some(rules) = &p.site_rules {
                g.site_rules = rules
                    .iter()
                    .filter(|r| !r.host.trim().is_empty())
                    .map(|r| crate::types::SiteRule {
                        host: r
                            .host
                            .trim()
                            .trim_start_matches('.')
                            .trim_end_matches('.')
                            .to_lowercase(),
                        user_agent: r.user_agent.clone(),
                        referer: r.referer.clone(),
                        headers: r.headers.clone(),
                        max_connections: r.max_connections.map(|c| c.clamp(1, MAX_CONNECTIONS)),
                    })
                    .collect();
            }
        }
        self.persist();
        self.get_settings()
    }

    pub fn get_settings(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }

    /// Cari aturan per-situs untuk host (kocokan akhir domain).
    pub fn rule_for_host(&self, host: &str) -> Option<crate::types::SiteRule> {
        let s = self.settings.read().unwrap();
        s.site_rules
            .iter()
            .find(|r| host == r.host || host.ends_with(&format!(".{}", r.host)))
            .cloned()
    }

    /// Header dasar + penimpaan aturan per-situs (UA/Referer/header ekstra).
    pub fn headers_for(&self, url: &str) -> reqwest::header::HeaderMap {
        let mut h = reqwest::header::HeaderMap::new();
        for (k, v) in BASE_HEADERS {
            if let (Ok(k), Ok(v)) = (
                reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                reqwest::header::HeaderValue::from_str(v),
            ) {
                h.insert(k, v);
            }
        }
        let rule = reqwest::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(|s| s.to_string()))
            .and_then(|host| self.rule_for_host(&host));
        if let Some(r) = rule {
            if let Some(ua) = r.user_agent {
                if let Ok(v) = reqwest::header::HeaderValue::from_str(&ua) {
                    h.insert(reqwest::header::USER_AGENT, v);
                }
            }
            if let Some(rf) = r.referer {
                if let Ok(v) = reqwest::header::HeaderValue::from_str(&rf) {
                    h.insert(reqwest::header::REFERER, v);
                }
            }
            for (k, v) in &r.headers {
                if let (Ok(k), Ok(v)) = (
                    reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                    reqwest::header::HeaderValue::from_str(v),
                ) {
                    h.insert(k, v);
                }
            }
        }
        h
    }

    // ---------- transisi status ----------

    pub fn ensure_queue(self: &Arc<Self>) {
        let max_conc = self.settings.read().unwrap().max_concurrent_downloads;
        let snap: Vec<Arc<Mutex<TaskShared>>> =
            self.tasks.read().unwrap().values().cloned().collect();
        let now = now_ms();
        let mut active = 0usize;
        let mut queued: Vec<(f64, Arc<Mutex<TaskShared>>)> = Vec::new();
        for t in &snap {
            let g = t.lock().unwrap();
            match g.status {
                TaskStatus::Downloading | TaskStatus::Connecting => active += 1,
                TaskStatus::Queued => {
                    // penjadwal: task baru mulai setelah scheduledAt tercapai
                    if g.scheduled_at.map_or(true, |s| s <= now) {
                        queued.push((g.created_at, t.clone()));
                    }
                }
                _ => {}
            }
        }
        queued.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let slots = max_conc.saturating_sub(active);
        for (_, t) in queued.into_iter().take(slots) {
            let eng = self.clone();
            tokio::spawn(async move {
                eng.begin(t).await;
            });
        }
    }

    async fn begin(self: &Arc<Self>, t: Arc<Mutex<TaskShared>>) {
        let (id, is_demo, fresh, path, total, supports_range, url) = {
            let mut g = t.lock().unwrap();
            if g.status != TaskStatus::Queued {
                return;
            }
            g.status = TaskStatus::Connecting;
            g.error = None;
            g.diagnosis = None;
            (
                g.id.clone(),
                g.demo,
                g.segments.is_empty(),
                g.file_path.clone(),
                g.total_bytes,
                g.supports_range,
                g.url.clone(),
            )
        };
        let token = Arc::new(CancellationToken::new());
        self.tokens.lock().unwrap().insert(id.clone(), token.clone());
        {
            // tutup jendela race: pause/cancel di antara claim dan insert token
            let g = t.lock().unwrap();
            if g.status != TaskStatus::Connecting {
                self.tokens.lock().unwrap().remove(&id);
                return;
            }
        }
        if is_demo {
            let mut g = t.lock().unwrap();
            if g.status != TaskStatus::Connecting {
                return;
            }
            g.status = TaskStatus::Downloading;
            g.started_at = Some(g.started_at.unwrap_or_else(now_ms));
            drop(g);
            self.persist();
            return;
        }
        let Some(path) = path else {
            self.fail_task(&t, "Path berkas belum ditentukan");
            return;
        };
        if fresh {
            // jumlah koneksi: aturan per-situs bisa menimpa setelan global
            let rule = reqwest::Url::parse(&url)
                .ok()
                .and_then(|u| u.host_str().map(|s| s.to_string()))
                .and_then(|host| self.rule_for_host(&host));
            let base = self.settings.read().unwrap().max_connections_per_file;
            let n = if supports_range && total > 0 {
                let per_rule = rule
                    .and_then(|r| r.max_connections)
                    .unwrap_or(base)
                    .min(MAX_CONNECTIONS);
                let by_size = (((total as u64) / MIN_SEGMENT_BYTES).max(1)) as usize;
                by_size.min(per_rule).clamp(1, MAX_CONNECTIONS)
            } else {
                1
            };
            {
                let mut g = t.lock().unwrap();
                g.segments = split_segments(total, n);
                g.connections = n;
            }
            // pre-alokasi agar disk penuh terdeteksi lebih awal
            match tokio::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&path)
                .await
            {
                Ok(fh) => {
                    if total > 0 {
                        let _ = fh.set_len(total as u64).await;
                    }
                }
                Err(e) => {
                    self.fail_task(
                        &t,
                        &format!("Gagal menyiapkan berkas: {e} — periksa izin/ruang disk"),
                    );
                    return;
                }
            }
        }
        if token.is_cancelled() {
            // bersihkan entri token agar map tokens tidak tumbuh tanpa batas
            self.tokens.lock().unwrap().remove(&id);
            return;
        }
        {
            let mut g = t.lock().unwrap();
            if g.status != TaskStatus::Connecting {
                self.tokens.lock().unwrap().remove(&id);
                return;
            }
            g.status = TaskStatus::Downloading;
            g.started_at = Some(g.started_at.unwrap_or_else(now_ms));
            g.stall_since = now_ms();
            g.last_sample_bytes = g.received_bytes;
        }
        self.persist();

        match pool::download_with_pool(self, &t, token.clone()).await {
            Ok(()) => {
                if !token.is_cancelled() {
                    self.complete_task(&t);
                }
            }
            Err(e) => {
                // Gagalkan hanya bila ini masih eksekusi yang terdaftar:
                // pause→resume / cancel→retry memulai eksekusi baru dengan
                // token lain; galat eksekusi lama (masih dalam jendela join
                // beberapa ratus ms) tidak boleh menggagalkannya.
                let current = {
                    let map = self.tokens.lock().unwrap();
                    map.get(&id)
                        .map(|tk| Arc::ptr_eq(tk, &token))
                        .unwrap_or(false)
                };
                let st = t.lock().unwrap().status;
                if current && matches!(st, TaskStatus::Downloading | TaskStatus::Connecting) {
                    self.fail_task(&t, &e.to_string());
                }
            }
        }
    }

    pub fn pause_task(self: &Arc<Self>, t: &Arc<Mutex<TaskShared>>) {
        let id = {
            let mut g = t.lock().unwrap();
            if !matches!(
                g.status,
                TaskStatus::Downloading | TaskStatus::Connecting | TaskStatus::Queued
            ) {
                return;
            }
            g.status = TaskStatus::Paused;
            g.speed_bps = 0.0;
            g.id.clone()
        };
        if let Some(tk) = self.tokens.lock().unwrap().remove(&id) {
            tk.cancel();
        }
        self.persist();
    }

    pub fn resume_task(self: &Arc<Self>, t: &Arc<Mutex<TaskShared>>) {
        let mut g = t.lock().unwrap();
        if !matches!(g.status, TaskStatus::Paused | TaskStatus::Queued) {
            return;
        }
        if !g.demo
            && !g.segments.is_empty()
            && g.file_path
                .as_deref()
                .map(|p| !Path::new(p).exists())
                .unwrap_or(false)
        {
            // file parsial hilang (dihapus manual); mulai dari nol
            g.received_bytes = 0.0;
            g.segments.clear();
            g.last_sample_bytes = 0.0;
        }
        g.status = TaskStatus::Queued;
        g.error = None;
        g.diagnosis = None;
        g.last_sample_bytes = g.received_bytes;
        drop(g);
        self.persist();
        self.ensure_queue();
    }

    pub fn retry_task(self: &Arc<Self>, t: &Arc<Mutex<TaskShared>>) {
        let mut g = t.lock().unwrap();
        if !matches!(g.status, TaskStatus::Failed | TaskStatus::Canceled) {
            return;
        }
        g.error = None;
        g.diagnosis = None;
        if !g.demo
            && g.file_path
                .as_deref()
                .map(|p| !Path::new(p).exists())
                .unwrap_or(false)
        {
            // file parsial hilang; mulai dari nol
            g.received_bytes = 0.0;
            g.segments.clear();
            g.last_sample_bytes = 0.0;
        }
        g.status = TaskStatus::Queued;
        drop(g);
        self.persist();
        self.ensure_queue();
    }

    pub fn cancel_task(self: &Arc<Self>, t: &Arc<Mutex<TaskShared>>) {
        let (id, path, is_demo) = {
            let mut g = t.lock().unwrap();
            if g.status == TaskStatus::Completed {
                return;
            }
            g.status = TaskStatus::Canceled;
            g.speed_bps = 0.0;
            if !g.demo {
                // reset progres: retry setelah cancel selalu mulai dari nol
                g.segments.clear();
                g.received_bytes = 0.0;
                g.last_sample_bytes = 0.0;
            }
            (g.id.clone(), g.file_path.clone(), g.demo)
        };
        if let Some(tk) = self.tokens.lock().unwrap().remove(&id) {
            tk.cancel();
        }
        if !is_demo {
            if let Some(p) = path {
                let _ = std::fs::remove_file(p);
            }
        }
        self.persist();
    }

    pub fn remove_task(self: &Arc<Self>, t: &Arc<Mutex<TaskShared>>) {
        self.cancel_task(t);
        let id = t.lock().unwrap().id.clone();
        self.tasks.write().unwrap().remove(&id);
        self.tokens.lock().unwrap().remove(&id);
        self.persist();
    }

    pub fn fail_task(self: &Arc<Self>, t: &Arc<Mutex<TaskShared>>, message: &str) {
        let id = {
            let mut g = t.lock().unwrap();
            // jangan menimpa status yang sudah berubah (pause/cancel/selesai)
            if matches!(
                g.status,
                TaskStatus::Paused | TaskStatus::Canceled | TaskStatus::Completed
            ) {
                return;
            }
            g.status = TaskStatus::Failed;
            g.error = Some(message.to_string());
            g.diagnosis = Some(diagnose(message));
            g.speed_bps = 0.0;
            g.id.clone()
        };
        // Hapus sekaligus BATALKAN token: fail_task bisa dipanggil saat worker
        // masih hidup (watchdog stall 2 menit). Dulu token hanya dihapus dari
        // map tanpa cancel() — worker lanjut berjalan sebagai "zombie" di
        // latar belakang (menghabiskan percobaan & bandwidth) meski task
        // sudah bertanda Gagal.
        if let Some(tk) = self.tokens.lock().unwrap().remove(&id) {
            tk.cancel();
        }
        self.persist();
        self.ensure_queue();
    }

    pub fn complete_task(self: &Arc<Self>, t: &Arc<Mutex<TaskShared>>) {
        let id = {
            let mut g = t.lock().unwrap();
            if !matches!(
                g.status,
                TaskStatus::Downloading | TaskStatus::Connecting
            ) {
                return;
            }
            g.status = TaskStatus::Completed;
            if g.total_bytes > 0 {
                g.received_bytes = g.total_bytes as f64;
                for s in g.segments.iter_mut() {
                    let len = seg_len(s.start, s.end);
                    if len.is_finite() {
                        s.received = len;
                    }
                }
            }
            g.completed_at = Some(now_ms());
            g.speed_bps = 0.0;
            g.id.clone()
        };
        self.tokens.lock().unwrap().remove(&id);
        self.persist();
        self.ensure_queue();
    }

    // ---------- serialisasi & statistik ----------

    pub fn to_public(&self, t: &Arc<Mutex<TaskShared>>) -> PublicTask {
        let g = t.lock().unwrap();
        PublicTask {
            id: g.id.clone(),
            url: g.url.clone(),
            mirrors: g.mirrors.clone(),
            filename: g.filename.clone(),
            category: g.category.clone(),
            status: g.status,
            total_bytes: g.total_bytes,
            received_bytes: g.received_bytes,
            speed_bps: g.speed_bps,
            segments: g.segments.clone(),
            connections: g.connections,
            supports_range: g.supports_range,
            mime: g.mime.clone(),
            error: g.error.clone(),
            diagnosis: g.diagnosis.clone(),
            demo: g.demo,
            created_at: g.created_at,
            started_at: g.started_at,
            completed_at: g.completed_at,
            scheduled_at: g.scheduled_at,
            file_exists: !g.demo
                && g.file_path
                    .as_deref()
                    .map(|p| Path::new(p).exists())
                    .unwrap_or(false),
        }
    }

    pub fn list_tasks(&self) -> Vec<PublicTask> {
        let snap: Vec<Arc<Mutex<TaskShared>>> =
            self.tasks.read().unwrap().values().cloned().collect();
        snap.iter().map(|t| self.to_public(t)).collect()
    }

    pub fn get_task(&self, id: &str) -> Option<PublicTask> {
        self.task_arc(id).map(|t| self.to_public(&t))
    }

    pub fn global_speed(&self) -> f64 {
        let mut g = 0.0;
        for t in self.tasks.read().unwrap().values() {
            let l = t.lock().unwrap();
            if l.status == TaskStatus::Downloading {
                g += l.speed_bps;
            }
        }
        g
    }

    pub fn totals(&self) -> Totals {
        // awal hari ZONA WAKTU LOKAL (meniru setHours(0,0,0,0) engine TS v1)
        let start_of_day = {
            use chrono::TimeZone;
            chrono::Local::now()
                .date_naive()
                .and_hms_opt(0, 0, 0)
                .and_then(|dt| chrono::Local.from_local_datetime(&dt).single())
                .map(|dt| dt.timestamp_millis() as f64)
                .unwrap_or_else(|| (now_ms() / 86_400_000.0).floor() * 86_400_000.0)
        };
        let mut v = Totals {
            active: 0,
            queued: 0,
            completed: 0,
            completed_today: 0,
            bytes_completed: 0.0,
            bytes_downloaded: 0.0,
            failed: 0,
        };
        for t in self.tasks.read().unwrap().values() {
            let g = t.lock().unwrap();
            match g.status {
                TaskStatus::Downloading | TaskStatus::Connecting => v.active += 1,
                TaskStatus::Queued => v.queued += 1,
                TaskStatus::Completed => {
                    v.completed += 1;
                    v.bytes_completed += g.received_bytes;
                    if g.completed_at.unwrap_or(0.0) >= start_of_day {
                        v.completed_today += 1;
                    }
                }
                TaskStatus::Failed => v.failed += 1,
                _ => {}
            }
            v.bytes_downloaded += g.received_bytes;
        }
        v
    }

    pub fn payload(&self) -> crate::types::TasksPayload {
        crate::types::TasksPayload {
            tasks: self.list_tasks(),
            settings: self.get_settings(),
            history: self.history.lock().unwrap().clone(),
            global_speed_bps: self.global_speed(),
            totals: self.totals(),
            server_time: now_ms(),
        }
    }

    /// Ekspor setelan + daftar tugas (port fitur MDM: backup daftar).
    pub fn export_backup(&self) -> serde_json::Value {
        serde_json::json!({
            "exportedAt": now_ms(),
            "settings": self.get_settings(),
            "tasks": self.list_tasks(),
        })
    }
}

// ---------- utilitas nama berkas ----------

/// Dekode persen ringan (padanan decodeURIComponent; tidak pernah gagal).
pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn sanitize_filename(name: &str) -> String {
    let mut n = name.trim().to_string();
    if n.contains('%') {
        n = percent_decode(&n);
    }
    let mut out = String::with_capacity(n.len());
    let mut prev_space = false;
    for c in n.chars() {
        if matches!(
            c,
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\r' | '\n' | '\t'
        ) {
            out.push('_');
            prev_space = false;
        } else if c == ' ' {
            if !prev_space {
                out.push(' ');
            }
            prev_space = true;
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    let mut s = out.trim().to_string();
    // Windows: nama berkas tak boleh berakhir titik, dan stem yang cocok
    // nama perangkat (CON, NUL, COM1…) menyebabkan gagal buat berkas.
    s = s.trim_end_matches('.').to_string();
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    ) {
        s = format!("_{s}");
    }
    if s.is_empty() {
        s = "unduhan".to_string();
    }
    // Batasi 150 karakter, tapi pertahankan ekstensi (maks 10 karakter):
    // pemotongan buta pada nama panjang bisa membuang ".zip"/".pdf" di
    // ujung sehingga berkas kehilangan asosiasi tipe.
    if s.chars().count() > 150 {
        let ext: Option<String> = match s.rsplit_once('.') {
            // syarat stem tidak kosong: ".pdf" murni tetap dianggap tanpa ekstensi
            Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() && ext.chars().count() <= 10 => {
                Some(ext.to_string())
            }
            _ => None,
        };
        match ext {
            Some(ext) => {
                let budget = 150 - ext.chars().count() - 1;
                let stem_len = s.len() - ext.len() - 1;
                let stem: String = s[..stem_len].chars().take(budget).collect();
                s = format!("{stem}.{ext}");
            }
            None => {
                s = s.chars().take(150).collect();
            }
        }
    }
    s
}

/// Tanggal YYYY-MM-DD dari epoch (algoritma civil, tanpa crate tanggal).
fn today() -> String {
    let days = (now_ms() / 86_400_000.0) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn filename_from_url(url: &str) -> String {
    let Ok(u) = reqwest::Url::parse(url) else {
        return "unduhan".to_string();
    };
    let base = u
        .path()
        .rsplit('/')
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .to_string();
    let name = if base.is_empty() {
        String::new()
    } else {
        sanitize_filename(&base)
    };
    let stem = name
        .rsplit_once('.')
        .map(|(s, _)| s.to_string())
        .unwrap_or_else(|| name.clone());
    // nama generik tanpa makna (mis. __down, download) -> pakai hostname
    let generic = stem.is_empty()
        || matches!(
            stem.to_lowercase().as_str(),
            "download" | "file" | "index" | "__down" | "get" | "dl" | "attachment"
        );
    if generic {
        let host = u
            .host_str()
            .unwrap_or("unduhan")
            .trim_start_matches("www.")
            .trim_end_matches(|c| c == '.' || c == '_' || c == '-')
            .to_string();
        let ext = name
            .rsplit_once('.')
            .map(|(_, e)| format!(".{e}"))
            .unwrap_or_else(|| ".bin".to_string());
        sanitize_filename(&format!("{host}-{}{ext}", today()))
    } else {
        name
    }
}

fn split_segments(total: i64, n: usize) -> Vec<Segment> {
    if total <= 0 || n <= 1 {
        return vec![Segment {
            start: 0,
            end: total - 1,
            received: 0.0,
        }];
    }
    let total = total as u64;
    let per = total / n as u64;
    let mut segs = Vec::with_capacity(n);
    let mut pos: u64 = 0;
    for i in 0..n {
        let len = if i == n - 1 { total - pos } else { per };
        segs.push(Segment {
            start: pos,
            end: (pos + len - 1) as i64,
            received: 0.0,
        });
        pos += len;
    }
    segs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_segments_totals() {
        let total = 10 * 1024 * 1024;
        for n in [1usize, 2, 3, 8, 32] {
            let segs = split_segments(total as i64, n);
            assert_eq!(segs.len(), n);
            let sum: u64 = segs
                .iter()
                .map(|s| (s.end - s.start as i64 + 1) as u64)
                .sum();
            assert_eq!(sum, total as u64, "n={n}");
            for w in segs.windows(2) {
                assert_eq!(w[1].start, w[0].end as u64 + 1, "n={n}");
            }
        }
        assert_eq!(split_segments(0, 8)[0].end, -1);
    }

    #[test]
    fn sanitize_filename_rules() {
        assert_eq!(
            sanitize_filename("a/b\\c:d*e?f\"g<h>i|j"),
            "a_b_c_d_e_f_g_h_i_j"
        );
        assert_eq!(sanitize_filename("  dua   spasi  "), "dua spasi");
        assert_eq!(sanitize_filename(""), "unduhan");
        assert_eq!(sanitize_filename("%41%42.bin"), "AB.bin");
        // nama perangkat terlarang Windows → diberi prefiks agar bisa dibuat
        assert_eq!(sanitize_filename("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_filename("nul"), "_nul");
        assert_eq!(sanitize_filename("com1"), "_com1");
        // titik di akhir tidak sah di Windows → dibuang
        assert_eq!(sanitize_filename("nama."), "nama");
        // nama panjang: ekstensi tetap utuh, total tetap <= 150
        let long = sanitize_filename(&format!("{}{}", "a".repeat(200), ".bin"));
        assert_eq!(long.chars().count(), 150);
        assert!(long.ends_with(".bin"), "ekstensi hilang saat pemotongan: {long}");
        let long_noext = sanitize_filename(&"b".repeat(200));
        assert_eq!(long_noext.chars().count(), 150);
        let long_multibyte = sanitize_filename(&format!("{}{}", "é".repeat(200), ".pdf"));
        assert!(long_multibyte.chars().count() <= 150 && long_multibyte.ends_with(".pdf"));
    }

    #[test]
    fn filename_from_url_rules() {
        let n = filename_from_url("https://cdn.contoh.id/files/laporan-2026.pdf");
        assert_eq!(n, "laporan-2026.pdf");
        let g = filename_from_url("https://example.com/download");
        assert!(
            g.starts_with("example.com-") && g.ends_with(".bin"),
            "{g}"
        );
    }

    #[test]
    fn categories_and_extension() {
        assert_eq!(categorize_file("video.mkv", None), "video");
        assert_eq!(categorize_file("tanpaext", Some("application/pdf")), "dokumen");
        assert_eq!(ensure_extension("film".into(), Some("video/mp4")), "film.mp4");
        assert_eq!(ensure_extension("sudah.zip".into(), None), "sudah.zip");
    }

    #[test]
    fn diagnose_maps() {
        assert!(diagnose("Koneksi gagal (ENOTFOUND)").contains("DNS"));
        assert!(diagnose("Server menolak permintaan (HTTP 403)").contains("403"));
        assert!(diagnose("Server sibuk (HTTP 429)").contains("429"));
    }

    /// Watchdog stall memanggil fail_task saat worker masih hidup — token
    /// harus ikut dibatalkan agar worker berhenti. Dulu token hanya dihapus
    /// dari map: worker lanjut mengunduh sebagai "zombie" di latar belakang.
    #[tokio::test]
    async fn fail_task_menghentikan_worker() {
        // server bisu: menerima TCP tapi tak pernah merespons —
        // worker tersangkut menunggu jawaban (tidak mengunduh apa pun)
        let lis = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = lis.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((sock, _)) = lis.accept().await {
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                    drop(sock);
                });
            }
        });
        let dir = std::env::temp_dir().join(format!(
            "kilatdm-failtask-{}-{}",
            std::process::id(),
            now_ms() as u64
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let eng = Engine::new(dir.clone(), true);
        let id = "kfail-test-1".to_string();
        let arc = Arc::new(Mutex::new(TaskShared {
            id: id.clone(),
            url: format!("http://{addr}/berkas.zip"),
            mirrors: vec![],
            filename: "berkas.zip".into(),
            category: "arsip".into(),
            status: TaskStatus::Queued,
            total_bytes: 1024,
            received_bytes: 0.0,
            speed_bps: 0.0,
            segments: vec![],
            connections: 1,
            supports_range: false,
            mime: None,
            error: None,
            diagnosis: None,
            demo: false,
            demo_speed_bps: 0.0,
            created_at: now_ms(),
            started_at: None,
            completed_at: None,
            scheduled_at: None,
            file_path: Some(dir.join("berkas.zip").to_string_lossy().into_owned()),
            last_sample_bytes: 0.0,
            stall_since: now_ms(),
        }));
        eng.tasks.write().unwrap().insert(id.clone(), arc.clone());
        eng.ensure_queue();
        // tunggu begin() mencapai Downloading (worker tersangkut di server bisu)
        let mut token: Option<Arc<CancellationToken>> = None;
        for _ in 0..100 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            if let Some(tk) = eng.tokens.lock().unwrap().get(&id).cloned() {
                if arc.lock().unwrap().status == TaskStatus::Downloading {
                    token = Some(tk);
                    break;
                }
            }
        }
        let token = token.expect("task tidak mencapai status Downloading");
        assert!(!token.is_cancelled());
        eng.fail_task(&arc, "uji watchdog stall");
        assert_eq!(arc.lock().unwrap().status, TaskStatus::Failed);
        assert!(
            token.is_cancelled(),
            "fail_task harus membatalkan token worker"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn filename_host_ipv6_tanpa_karakter_terlarang() {
        // Host literal IPv6 mengandung ':' — cabang fallback hostname dulu
        // mengembalikan hasil tanpa sanitize_filename sehingga pra-alokasi
        // berkas selalu gagal di Windows. Kini hasilnya dibersihkan.
        let n = filename_from_url("https://[2001:db8::1]/download");
        assert!(!n.contains(':'), "nama berkas mengandung ':' — {n}");
        assert!(n.contains("2001"), "host hilang dari nama — {n}");
        assert!(n.ends_with(".bin"), "ekstensi default hilang — {n}");
        // URL biasa tetap utuh
        assert_eq!(
            filename_from_url("https://cdn.example.com/files/video.mp4"),
            "video.mp4"
        );
    }
}
