//! Server API axum — kontrak identik dengan API Next.js KilatDM (v1):
//! /api/tasks (GET/POST), /api/tasks/{id} (PATCH/DELETE),
//! /api/settings (GET/PUT), /api/demo (POST), /api/backup (GET/POST),
//! /api/grab (POST) — deteksi video/audio dari sebuah URL,
//! plus /api/files/{id} (GET) — unduh hasil (dukungan Range).
//! Bila UI statis disematkan (run_with_ui), UI Next.js export disajikan dari
//! origin yang sama dengan API — fetch relatif `/api/...` bekerja tanpa CORS.
//! CORS tetap longgar agar UI React versi lama bisa menunjuk server ini di dev.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path as AxPath, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use include_dir::Dir;
use serde::Deserialize;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;
use tower_http::cors::CorsLayer;

use crate::engine::{downloads_dir, Engine};
use crate::grabber::{self, GrabResult};
use crate::types::{Settings, SettingsPatch, TaskStatus, TasksPayload};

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

pub async fn run(eng: Arc<Engine>, port: u16) -> anyhow::Result<()> {
    run_with_ui(eng, port, None).await
}

/// Jalankan server; bila `ui` diisi, UI statis (export Next.js yang disematkan
/// via include_dir di shell Tauri) disajikan dari origin yang sama dengan API —
/// sehingga fetch relatif `/api/...` dari UI bekerja tanpa CORS sama sekali.
pub async fn run_with_ui(
    eng: Arc<Engine>,
    port: u16,
    ui: Option<&'static Dir<'static>>,
) -> anyhow::Result<()> {
    let mut app = Router::new()
        .route("/api/tasks", get(tasks_get).post(tasks_post))
        .route("/api/tasks/{id}", patch(task_patch).delete(task_delete))
        .route("/api/settings", get(settings_get).put(settings_put))
        .route("/api/demo", post(demo_post))
        .route("/api/backup", get(backup_get).post(backup_post))
        .route("/api/grab", post(grab_post))
        .route("/api/files/{id}", get(file_get))
        .layer(CorsLayer::permissive())
        .with_state(eng);
    match ui {
        Some(dir) => {
            app = app
                .route("/", get(move || async move { serve_ui_path(dir, "index.html") }))
                .fallback(get(move |req: Request| async move {
                    serve_ui_path(dir, req.uri().path())
                }));
        }
        None => {
            app = app.route("/", get(index_get));
        }
    }
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn index_get() -> axum::response::Html<&'static str> {
    axum::response::Html(
        "<!doctype html><meta charset='utf-8'><title>KilatDM v2</title><h1>KilatDM v2 — engine Rust murni</h1><p>API: <code>/api/tasks</code>, <code>/api/settings</code>, <code>/api/demo</code>, <code>/api/backup</code></p>",
    )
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

/* ------------------------------------------------------------------ */
/* /api/grab — deteksi media (padanan app/api/grab versi TS)           */
/* ------------------------------------------------------------------ */

#[derive(Deserialize)]
struct GrabBody {
    url: Option<String>,
}

async fn grab_post(Json(body): Json<GrabBody>) -> Result<Json<GrabResult>, ApiError> {
    let url = match body.url {
        Some(u) if !u.trim().is_empty() => u,
        _ => return Err(err_pair(StatusCode::BAD_REQUEST, "URL wajib diisi".into())),
    };
    if url.len() > 2048 {
        return Err(err_pair(
            StatusCode::BAD_REQUEST,
            "URL terlalu panjang (maks 2048 karakter)".into(),
        ));
    }
    match grabber::grab_media(&url).await {
        Ok(r) => Ok(Json(r)),
        Err(e) => {
            let msg = e.to_string();
            // kegagalan sumber upstream (bukan salah input pengguna) → 502, bukan 400
            let upstream = regex::Regex::new(
                r"(?i)merespons|timeout|timed out|aborted|fetch failed|koneksi gagal|tidak bisa mengakses|terlalu banyak redirect|dns error|connection refused",
            )
            .expect("regex upstream valid")
            .is_match(&msg);
            Err(err_pair(
                if upstream {
                    StatusCode::BAD_GATEWAY
                } else {
                    StatusCode::BAD_REQUEST
                },
                msg,
            ))
        }
    }
}

/* ------------------------------------------------------------------ */
/* /api/files/{id} — unduh hasil (padanan app/api/files/[id] versi TS) */
/* ------------------------------------------------------------------ */

enum RangeSpec {
    /// tidak ada header Range → 200 penuh
    Full,
    /// rentang diminta → 206
    Partial(u64, u64),
    /// rentang di luar ukuran file → 416
    Unsatisfiable,
    /// bentuk tak didukung (multi-range, unit lain) → 200 penuh
    Ignored,
}

fn parse_range(h: Option<&str>, size: u64) -> RangeSpec {
    let Some(h) = h else { return RangeSpec::Full };
    let h = h.trim();
    if !h.to_lowercase().starts_with("bytes=") {
        return RangeSpec::Ignored;
    }
    let part = &h[6..];
    if part.contains(',') {
        return RangeSpec::Ignored; // multi-range: sajikan file penuh
    }
    let Some(m) = regex::Regex::new(r"^(\d*)-(\d*)$")
        .expect("regex range valid")
        .captures(part)
    else {
        return RangeSpec::Ignored;
    };
    let (s_raw, e_raw) = (&m[1], &m[2]);
    if s_raw.is_empty() && e_raw.is_empty() {
        return RangeSpec::Ignored;
    }
    if size == 0 {
        return RangeSpec::Unsatisfiable;
    }
    if s_raw.is_empty() {
        // suffix: N byte terakhir (bytes=-500)
        let n: u64 = e_raw.parse().unwrap_or(0);
        if n == 0 {
            return RangeSpec::Unsatisfiable;
        }
        return RangeSpec::Partial(size.saturating_sub(n), size - 1);
    }
    let start: u64 = s_raw.parse().unwrap_or(u64::MAX);
    let end = if e_raw.is_empty() {
        size - 1
    } else {
        e_raw.parse::<u64>().unwrap_or(u64::MAX).min(size - 1)
    };
    if start >= size || start > end {
        return RangeSpec::Unsatisfiable;
    }
    RangeSpec::Partial(start, end)
}

async fn file_get(
    State(eng): State<Arc<Engine>>,
    AxPath(id): AxPath<String>,
    headers: HeaderMap,
) -> Response {
    let Some(task) = eng.list_tasks().into_iter().find(|t| t.id == id) else {
        return (StatusCode::NOT_FOUND, "Unduhan tidak ditemukan").into_response();
    };
    if task.demo {
        return (StatusCode::BAD_REQUEST, "Unduhan demo tidak memiliki file asli").into_response();
    }
    if task.status != TaskStatus::Completed || !task.file_exists {
        return (StatusCode::CONFLICT, "File belum selesai diunduh").into_response();
    }
    // penahanan path: filename sudah disanitasi engine, tapi cek ulang
    let base = downloads_dir(&eng.data_dir);
    let (Ok(base_canon), Ok(file_canon)) =
        (base.clone().canonicalize(), base.join(&task.filename).canonicalize())
    else {
        return (StatusCode::NOT_FOUND, "File tidak ditemukan di penyimpanan").into_response();
    };
    if !file_canon.starts_with(&base_canon) {
        return (StatusCode::BAD_REQUEST, "Path file tidak sah").into_response();
    }
    let Ok(meta) = tokio::fs::metadata(&file_canon).await else {
        return (StatusCode::NOT_FOUND, "File tidak ditemukan di penyimpanan").into_response();
    };
    let size = meta.len();

    let disposition = format!(
        "attachment; filename*=UTF-8''{}",
        grabber::encode_uri_component(&task.filename)
    );
    let hv = |s: &str| HeaderValue::from_str(s).unwrap_or(HeaderValue::from_static(""));
    let mut hm = HeaderMap::new();
    hm.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    hm.insert(header::CONTENT_DISPOSITION, hv(&disposition));
    hm.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    hm.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));

    match parse_range(headers.get(header::RANGE).and_then(|v| v.to_str().ok()), size) {
        RangeSpec::Unsatisfiable => {
            let mut m = HeaderMap::new();
            m.insert(header::CONTENT_RANGE, hv(&format!("bytes */{size}")));
            (
                StatusCode::RANGE_NOT_SATISFIABLE,
                m,
                "Rentang Range tidak memenuhi ukuran file",
            )
                .into_response()
        }
        RangeSpec::Partial(start, end) => {
            let Ok(mut file) = tokio::fs::File::open(&file_canon).await else {
                return (StatusCode::NOT_FOUND, "File tidak ditemukan di penyimpanan")
                    .into_response();
            };
            if file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
                return (StatusCode::INTERNAL_SERVER_ERROR, "Gagal membaca file").into_response();
            }
            let len = end - start + 1;
            let stream = ReaderStream::with_capacity(file.take(len), 64 * 1024);
            hm.insert(header::CONTENT_RANGE, hv(&format!("bytes {start}-{end}/{size}")));
            hm.insert(header::CONTENT_LENGTH, hv(&len.to_string()));
            (StatusCode::PARTIAL_CONTENT, hm, Body::from_stream(stream)).into_response()
        }
        _ => {
            let Ok(file) = tokio::fs::File::open(&file_canon).await else {
                return (StatusCode::NOT_FOUND, "File tidak ditemukan di penyimpanan")
                    .into_response();
            };
            let stream = ReaderStream::with_capacity(file, 64 * 1024);
            hm.insert(header::CONTENT_LENGTH, hv(&size.to_string()));
            (StatusCode::OK, hm, Body::from_stream(stream)).into_response()
        }
    }
}

/* ------------------------------------------------------------------ */
/* Penyaji UI statis (export Next.js, disematkan via include_dir)      */
/* ------------------------------------------------------------------ */

fn serve_ui_path(dir: &'static Dir<'static>, raw_path: &str) -> Response {
    let path = raw_path.trim_start_matches('/');
    let decoded = crate::engine::percent_decode(path);
    if decoded.split('/').any(|seg| seg == "..") || decoded.contains('\0') {
        return (StatusCode::BAD_REQUEST, "path tidak sah").into_response();
    }
    let looked = dir
        .get_file(&decoded)
        .map(|f| (f.contents(), decoded.clone()))
        .or_else(|| {
            // path tanpa ekstensi (rute SPA) → fallback index.html
            if !decoded.contains('.') {
                dir.get_file("index.html")
                    .map(|f| (f.contents(), "index.html".to_string()))
            } else {
                None
            }
        });
    match looked {
        Some((bytes, name)) => {
            let cache = if name.starts_with("_next/") || name.starts_with("assets/") {
                "public, max-age=31536000, immutable"
            } else {
                "no-store"
            };
            let mime = ui_mime(&name);
            let mut m = HeaderMap::new();
            m.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_str(mime).unwrap_or(HeaderValue::from_static("text/html")),
            );
            m.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
            (StatusCode::OK, m, bytes).into_response()
        }
        None => (StatusCode::NOT_FOUND, "tidak ditemukan").into_response(),
    }
}

fn ui_mime(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "txt" => "text/plain; charset=utf-8",
        "webmanifest" => "application/manifest+json",
        _ => "application/octet-stream",
    }
}
