//! Server API axum — kontrak identik dengan API Next.js KilatDM (v1):
//! /api/tasks (GET/POST), /api/tasks/{id} (PATCH/DELETE),
//! /api/settings (GET/PUT), /api/demo (POST),
//! plus /api/backup (GET/POST) — ekspor/impor setelan & daftar (fitur MDM),
//! dan /api/grab (POST) — deteksi video/audio (YouTube via yt-dlp eksternal,
//! X/Twitter, TikTok, halaman HTML, URL langsung).
//! UI dashboard tersemat dilayani dari / (v2.1); CORS longgar agar UI React
//! versi lama tetap bisa menunjuk server ini di dev.

use std::sync::Arc;

use axum::extract::{Path as AxPath, State};
use axum::http::StatusCode;
use axum::routing::{get, patch, post};
use axum::{Json, Router, response::IntoResponse};
use serde::Deserialize;
use serde_json::json;
use tower_http::cors::CorsLayer;

use crate::engine::Engine;
use crate::grabber::{self, GrabResult};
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
        .route("/", get(index_get))
        .route("/styles.css", get(css_get))
        .route("/app.js", get(js_get))
        .layer(CorsLayer::permissive())
        .with_state(eng)
}

pub async fn run(eng: Arc<Engine>, port: u16) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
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
    match grabber::grab_media(&body.url, eng.allow_private).await {
        Ok(r) => Ok(Json(r)),
        Err(e) => {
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
