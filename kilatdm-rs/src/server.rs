//! Server API axum — kontrak identik dengan API Next.js KilatDM (v1):
//! /api/tasks (GET/POST), /api/tasks/{id} (PATCH/DELETE),
//! /api/settings (GET/PUT), /api/demo (POST),
//! plus /api/backup (GET/POST) — ekspor/impor setelan & daftar (fitur MDM),
//! dan /api/grab (POST) — deteksi video/audio (YouTube via yt-dlp eksternal,
//! X/Twitter, TikTok, halaman HTML, URL langsung).
//! UI dashboard tersemat dilayani dari / ; bind default 127.0.0.1 dan CORS
//! dibatasi origin lokal agar API tidak dapat dipanggil dari luar mesin.

use std::sync::{Arc, LazyLock};

use axum::body::Body;
use axum::extract::{Path as AxPath, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::Response;
use axum::routing::{get, patch, post};
use axum::{Json, Router, response::IntoResponse};
use serde::Deserialize;
use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _, SeekFrom};
use tokio_util::io::ReaderStream;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::cors::{AllowHeaders, AllowOrigin, CorsLayer};

use crate::engine::Engine;
use crate::grabber::{self, GrabResult, urlencode};
use crate::types::{Settings, SettingsPatch, TasksPayload};

type ApiError = (StatusCode, Json<serde_json::Value>);

fn err_pair(status: StatusCode, msg: String) -> ApiError {
    (status, Json(json!({ "error": msg })))
}

fn err_from(e: &anyhow::Error) -> ApiError {
    let m = e.to_string();
    let code = if m.contains("tidak ditemukan") {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::BAD_REQUEST
    };
    err_pair(code, m)
}

/// Respon JSON untuk `CatchPanicLayer` — tanpa ini, panic di handler
/// memutus koneksi tanpa balasan sehingga UI hanya menampilkan "Tidak dapat
/// menghubungi server" dan penyebabnya tidak terlihat. Dengan layer ini
/// panic menjadi HTTP 500 JSON yang jelas dan tercatat di stderr.
fn panic_json_response(err: Box<dyn std::any::Any + Send + 'static>) -> axum::response::Response {
    let msg = if let Some(s) = err.downcast_ref::<&'static str>() {
        (*s).to_string()
    } else if let Some(s) = err.downcast_ref::<String>() {
        s.clone()
    } else {
        "kesalahan internal tak terduga".to_string()
    };
    eprintln!("[kilatdm] handler panic: {msg}");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": format!("Kesalahan internal engine (panic): {msg}") })),
    )
        .into_response()
}

/// CORS hanya untuk origin lokal (UI dev React v1 di port lain tetap
/// jalan) — situs publik di browser pengguna tidak boleh memanggil API
/// engine lokal (mencegah CSRF: menambah unduhan/membaca daftar berkas).
/// Klien non-browser (curl, webview same-origin) tidak terpengaruh.
fn cors_layer() -> CorsLayer {
    static ALLOWED: LazyLock<AllowOrigin> = LazyLock::new(|| {
        AllowOrigin::predicate(|origin, _| {
            let o = origin.to_str().unwrap_or("").to_ascii_lowercase();
            o.starts_with("http://localhost:")
                || o.starts_with("https://localhost:")
                || o.starts_with("http://127.0.0.1:")
                || o.starts_with("https://127.0.0.1:")
                || o.starts_with("http://[::1]:")
                || o == "http://localhost"
                || o == "http://127.0.0.1"
        })
    });
    CorsLayer::new()
        .allow_origin(ALLOWED.clone())
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ])
        .allow_headers(AllowHeaders::mirror_request())
}

/// Router API + UI tersemat — dipisah agar uji integrasi bisa memakai
/// listener sendiri (port 0) tanpa mengetahui implementasi serving.
pub fn app(eng: Arc<Engine>) -> Router {
    Router::new()
        .route("/api/tasks", get(tasks_get).post(tasks_post))
        .route("/api/tasks/{id}", patch(task_patch).delete(task_delete))
        .route("/api/settings", get(settings_get).put(settings_put))
        .route("/api/demo", post(demo_post))
        .route("/api/backup", get(backup_get).post(backup_post))
        .route("/api/grab", post(grab_post))
        .route("/api/files/{id}", get(files_get))
        .route("/", get(index_get))
        .route("/styles.css", get(css_get))
        .route("/app.js", get(js_get))
        .layer(cors_layer())
        // Paling luar (dieksekusi pertama): panic di CORS/handler apa pun di
        // bawahnya menjadi HTTP 500 JSON, bukan koneksi putus tanpa balasan.
        .layer(CatchPanicLayer::custom(panic_json_response))
        .with_state(eng)
}

/// Jalankan server API. Default bind `127.0.0.1` — API mesin unduhan
/// (menambah tugas, membaca berkas hasil unduhan) tidak boleh terbuka ke
/// jaringan/LAN. `host` dikosongkan untuk default.
pub async fn run(eng: Arc<Engine>, port: u16) -> anyhow::Result<()> {
    run_on(eng, "127.0.0.1", port).await
}

pub async fn run_on(eng: Arc<Engine>, host: &str, port: u16) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind((host, port)).await?;
    axum::serve(listener, app(eng)).await?;
    Ok(())
}

/// UI dashboard tersemat (kilatdm-rs/ui/) — satu sumber untuk server & Tauri.
const UI_INDEX: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/ui/index.html"));
const UI_CSS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/ui/styles.css"));
const UI_JS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/ui/app.js"));

fn static_response(body: &'static str, content_type: &'static str) -> axum::response::Response {
    (
        [
            (axum::http::header::CONTENT_TYPE, content_type),
            (axum::http::header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

async fn index_get() -> axum::response::Response {
    static_response(UI_INDEX, "text/html; charset=utf-8")
}

async fn css_get() -> axum::response::Response {
    static_response(UI_CSS, "text/css; charset=utf-8")
}

async fn js_get() -> axum::response::Response {
    static_response(UI_JS, "text/javascript; charset=utf-8")
}

#[derive(Deserialize)]
struct GrabBody {
    url: String,
}

/// POST /api/grab — deteksi video/audio dari URL halaman (kontrak v1).
/// Kegagalan sumber upstream → 502; salah input pengguna → 400.
async fn grab_post(
    State(eng): State<Arc<Engine>>,
    Json(body): Json<GrabBody>,
) -> Result<Json<GrabResult>, ApiError> {
    if body.url.trim().is_empty() {
        return Err(err_pair(StatusCode::BAD_REQUEST, "URL wajib diisi".into()));
    }
    if body.url.len() > 2048 {
        return Err(err_pair(
            StatusCode::BAD_REQUEST,
            "URL terlalu panjang (maks 2048 karakter)".into(),
        ));
    }
    // Batas waktu total deteksi (yt-dlp sendiri 90 dtk + probe per tautan).
    // Sumber sangat lambat tidak boleh menggantung tombol Deteksi selamanya.
    match tokio::time::timeout(
        std::time::Duration::from_secs(180),
        grabber::grab_media(&body.url, eng.allow_private),
    )
    .await
    {
        Ok(Ok(r)) => Ok(Json(r)),
        Ok(Err(e)) => {
            let m = e.to_string();
            let lower = m.to_lowercase();
            let upstream = [
                "merespons",
                "timeout",
                "timed out",
                "aborted",
                "fetch failed",
                "koneksi gagal",
                "tidak bisa mengakses",
                "terlalu banyak redirect",
                "connection refused",
                "failed to lookup",
                "dns error",
                "error sending request",
            ]
            .iter()
            .any(|k| lower.contains(k));
            Err(err_pair(
                if upstream {
                    StatusCode::BAD_GATEWAY
                } else {
                    StatusCode::BAD_REQUEST
                },
                m,
            ))
        }
        Err(_) => Err(err_pair(
            StatusCode::GATEWAY_TIMEOUT,
            "Deteksi media melebihi 180 detik — sumber terlalu lambat. Coba lagi atau gunakan URL langsung.".into(),
        )),
    }
}

/* ------- penyajian berkas hasil unduhan (port /api/files v1) ------- */

enum RangeParse {
    None,
    Ignored,
    Range(u64, u64),
    Unsatisfiable,
}

/// Parsing header Range (satu rentang saja) — port parseRange v1:
/// multi-range/unit lain → sajikan file penuh; di luar ukuran → 416.
fn parse_range(header: Option<&str>, size: u64) -> RangeParse {
    static RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"^(\d*)-(\d*)$").unwrap());
    let Some(h) = header else {
        return RangeParse::None;
    };
    let h = h.trim();
    if !h.to_lowercase().starts_with("bytes=") {
        return RangeParse::Ignored;
    }
    let part = &h[6..];
    if part.contains(',') {
        return RangeParse::Ignored;
    }
    let Some(m) = RE.captures(part) else {
        return RangeParse::Ignored;
    };
    let s = m.get(1).map(|x| x.as_str()).unwrap_or("");
    let e = m.get(2).map(|x| x.as_str()).unwrap_or("");
    if s.is_empty() && e.is_empty() {
        return RangeParse::Ignored;
    }
    if size == 0 {
        return RangeParse::Unsatisfiable;
    }
    if s.is_empty() {
        // suffix: N byte terakhir (bytes=-500)
        let n: u64 = e.parse().unwrap_or(0);
        if n == 0 {
            return RangeParse::Unsatisfiable;
        }
        return RangeParse::Range(size.saturating_sub(n), size - 1);
    }
    // Start > u64::MAX (angka >20 digit) tidak boleh diam-diam jadi 0 —
    // dulu menghasilkan 206 berisi seluruh berkas, salah semantik dan bisa
    // merusak klien yang melanjutkan unduhan berdasarkan offset mintaannya.
    let Ok(start) = s.parse::<u64>() else {
        return RangeParse::Unsatisfiable;
    };
    let end: u64 = match e.parse::<u64>().ok() {
        Some(v) => v.min(size - 1),
        None => size - 1,
    };
    if start >= size || start > end {
        return RangeParse::Unsatisfiable;
    }
    RangeParse::Range(start, end)
}

fn file_response(
    status: StatusCode,
    filename: &str,
    extra: Vec<(&'static str, String)>,
    body: Body,
) -> Response {
    let mut rb = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename*=UTF-8''{}", urlencode(filename)),
        )
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "no-store");
    for (k, v) in extra {
        rb = rb.header(k, v);
    }
    rb.body(body).unwrap()
}

/// GET /api/files/{id} — simpan berkas hasil unduhan dengan dukungan
/// Range (206/416) agar browser bisa melanjutkan/memutar media; kontrak
/// status sama dengan v1: 404/400/409/416/206/200.
async fn files_get(
    State(eng): State<Arc<Engine>>,
    AxPath(id): AxPath<String>,
    headers: HeaderMap,
) -> Response {
    let (path, filename) = match eng.file_entry(&id) {
        Ok(v) => v,
        Err((code, msg)) => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
            return err_pair(status, msg).into_response();
        }
    };
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let mut file = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(_) => {
            return err_pair(
                StatusCode::NOT_FOUND,
                "File tidak ditemukan di penyimpanan".into(),
            )
            .into_response()
        }
    };
    match parse_range(headers.get(header::RANGE).and_then(|v| v.to_str().ok()), size) {
        RangeParse::Unsatisfiable => Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{size}"))
            .body(Body::from("Rentang Range tidak memenuhi ukuran file"))
            .unwrap(),
        RangeParse::Range(s, e) => {
            if file.seek(SeekFrom::Start(s)).await.is_err() {
                return err_pair(StatusCode::NOT_FOUND, "File tidak dapat dibaca".into())
                    .into_response();
            }
            let len = e - s + 1;
            let body = Body::from_stream(ReaderStream::with_capacity(file.take(len), 65_536));
            file_response(
                StatusCode::PARTIAL_CONTENT,
                &filename,
                vec![
                    ("content-range", format!("bytes {s}-{e}/{size}")),
                    ("content-length", len.to_string()),
                ],
                body,
            )
        }
        _ => {
            let body = Body::from_stream(ReaderStream::with_capacity(file, 65_536));
            file_response(
                StatusCode::OK,
                &filename,
                vec![("content-length", size.to_string())],
                body,
            )
        }
    }
}

async fn tasks_get(State(eng): State<Arc<Engine>>) -> Json<TasksPayload> {
    Json(eng.payload())
}

#[derive(Deserialize)]
struct AddBody {
    url: String,
    #[serde(default)]
    filename: Option<String>,
    #[serde(default)]
    mirrors: Vec<String>,
    #[serde(default, rename = "scheduledAt")]
    scheduled_at: Option<f64>,
}

async fn tasks_post(
    State(eng): State<Arc<Engine>>,
    Json(body): Json<AddBody>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if body.url.trim().is_empty() {
        return Err(err_pair(StatusCode::BAD_REQUEST, "URL wajib diisi".into()));
    }
    match eng
        .add_real(
            &body.url,
            body.filename.as_deref(),
            body.mirrors,
            body.scheduled_at,
        )
        .await
    {
        Ok(t) => Ok(Json(json!({ "task": t }))),
        Err(e) => {
            let lower = e.to_string().to_lowercase();
            // kegagalan sumber upstream (server tujuan tak terjangkau/menolak)
            // -> 502, selaras dengan /api/grab; salah input pengguna tetap 400
            let upstream = [
                "tidak bisa mengakses",
                "koneksi gagal",
                "terlalu banyak redirect",
                "server menolak",
                "merespons",
            ]
            .iter()
            .any(|k| lower.contains(k));
            Err(err_pair(
                if upstream {
                    StatusCode::BAD_GATEWAY
                } else {
                    StatusCode::BAD_REQUEST
                },
                e.to_string(),
            ))
        }
    }
}

#[derive(Deserialize)]
struct ActionBody {
    action: String,
}

async fn task_patch(
    State(eng): State<Arc<Engine>>,
    AxPath(id): AxPath<String>,
    Json(body): Json<ActionBody>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if body.action.is_empty() {
        return Err(err_pair(
            StatusCode::BAD_REQUEST,
            "Aksi tidak boleh kosong".into(),
        ));
    }
    let res = if body.action == "remove" {
        eng.remove(&id)
    } else {
        eng.action(&id, &body.action)
    };
    match res {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(e) => Err(err_from(&e)),
    }
}

async fn task_delete(
    State(eng): State<Arc<Engine>>,
    AxPath(id): AxPath<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    match eng.remove(&id) {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(e) => Err(err_from(&e)),
    }
}

async fn settings_get(State(eng): State<Arc<Engine>>) -> Json<Settings> {
    Json(eng.get_settings())
}

async fn settings_put(
    State(eng): State<Arc<Engine>>,
    Json(p): Json<SettingsPatch>,
) -> Json<Settings> {
    Json(eng.update_settings(&p))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DemoBody {
    #[serde(rename = "sizeMB")]
    size_mb: Option<f64>,
    name: Option<String>,
}

async fn demo_post(
    State(eng): State<Arc<Engine>>,
    Json(body): Json<DemoBody>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(mb) = body.size_mb else {
        return Err(err_pair(
            StatusCode::BAD_REQUEST,
            "Ukuran demo wajib diisi".into(),
        ));
    };
    if !(1.0..=4096.0).contains(&mb) {
        return Err(err_pair(
            StatusCode::BAD_REQUEST,
            "Ukuran demo harus antara 1-4096 MB".into(),
        ));
    }
    match eng.add_demo(mb, body.name.as_deref()) {
        Ok(t) => Ok(Json(json!({ "task": t }))),
        Err(e) => Err(err_from(&e)),
    }
}

async fn backup_get(State(eng): State<Arc<Engine>>) -> Json<serde_json::Value> {
    Json(eng.export_backup())
}

async fn backup_post(
    State(eng): State<Arc<Engine>>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // terima {settings: {...}} atau objek setelan langsung
    let patch: SettingsPatch = if body.get("settings").is_some() {
        serde_json::from_value(body["settings"].clone()).unwrap_or_default()
    } else {
        serde_json::from_value(body).unwrap_or_default()
    };
    let s = eng.update_settings(&patch);
    Ok(Json(json!({ "ok": true, "settings": s })))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Start melebihi u64::MAX dulu dianggap 0 → server menjawab 206 dengan
    /// seluruh berkas (salah semantik, bisa merusak klien resume).
    #[test]
    fn parse_range_start_overflow_tetap_416() {
        assert!(matches!(
            parse_range(Some("bytes=18446744073709551616-"), 8000),
            RangeParse::Unsatisfiable
        ));
        // kasus normal tetap benar
        assert!(matches!(
            parse_range(Some("bytes=100-"), 8000),
            RangeParse::Range(100, 7999)
        ));
        assert!(matches!(
            parse_range(Some("bytes=100-199"), 8000),
            RangeParse::Range(100, 199)
        ));
        // suffix tetap benar
        assert!(matches!(
            parse_range(Some("bytes=-500"), 8000),
            RangeParse::Range(7500, 7999)
        ));
        // di luar ukuran → 416
        assert!(matches!(
            parse_range(Some("bytes=999999-"), 8000),
            RangeParse::Unsatisfiable
        ));
        // tanpa header / unit lain → abaikan (berkas penuh 200)
        assert!(matches!(parse_range(None, 8000), RangeParse::None));
        assert!(matches!(
            parse_range(Some("items=0-5"), 8000),
            RangeParse::Ignored
        ));
    }
}
