//! Tipe API — port `lib/types.ts` dengan kontrak JSON camelCase yang sama
//! (UI React yang ada bisa memakai server ini tanpa mengubah tipe),
//! plus field baru fitur MDM: `mirrors`, `scheduledAt`, `diagnosis`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Queued,
    Connecting,
    Downloading,
    Paused,
    Completed,
    Failed,
    Canceled,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Segment {
    /// Offset awal byte segmen ini di dalam file
    pub start: u64,
    /// Offset akhir (inklusif); -1 berarti sampai selesai (ukuran tak diketahui)
    pub end: i64,
    /// Jumlah byte yang sudah diterima segmen ini
    pub received: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteRule {
    /// Host yang cocok (kocokan akhir, mis. "github.com" juga mencocokkan "api.github.com")
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referer: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_connections: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Jumlah koneksi paralel per file (1-32), seperti IDM
    pub max_connections_per_file: usize,
    /// Maksimal unduhan berjalan bersamaan
    pub max_concurrent_downloads: usize,
    /// Batas kecepatan global dalam KB/s; 0 = tanpa batas
    /// (nama JSON mengikuti kontrak versi TS: speedLimitKBps)
    #[serde(rename = "speedLimitKBps")]
    pub speed_limit_kbps: f64,
    /// Aturan per-situs (UA/Referer/header/maks koneksi) — port fitur MDM
    pub site_rules: Vec<SiteRule>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_connections_per_file: 8,
            max_concurrent_downloads: 3,
            speed_limit_kbps: 0.0,
            site_rules: Vec::new(),
        }
    }
}

/// Bentuk task yang aman dikirim ke klien (tanpa field runtime)
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicTask {
    pub id: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Diagnosa kegagalan berbahasa Indonesia (port fitur MDM)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnosis: Option<String>,
    pub demo: bool,
    pub created_at: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<f64>,
    /// Jadwal mulai otomatis (epoch ms) — port fitur MDM
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_at: Option<f64>,
    pub file_exists: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub active: usize,
    pub queued: usize,
    pub completed: usize,
    pub completed_today: usize,
    pub bytes_completed: f64,
    pub bytes_downloaded: f64,
    pub failed: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TasksPayload {
    pub tasks: Vec<PublicTask>,
    pub settings: Settings,
    pub history: Vec<f64>,
    pub global_speed_bps: f64,
    pub totals: Totals,
    pub server_time: f64,
}

/// Perubahan sebagian pengaturan — padanan `Partial<Settings>` di versi TS.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SettingsPatch {
    pub max_connections_per_file: Option<usize>,
    pub max_concurrent_downloads: Option<usize>,
    #[serde(rename = "speedLimitKBps")]
    pub speed_limit_kbps: Option<f64>,
    pub site_rules: Option<Vec<SiteRule>>,
}
