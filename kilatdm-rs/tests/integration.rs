//! Uji integrasi engine v2 — loopback penuh (tanpa jaringan luar):
//! integritas byte multi-segmen, pause/resume demo, pengaturan + aturan
//! per-situs, dan penolakan SSRF.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;

use kilatdm::engine::{downloads_dir, now_ms, Engine};
use kilatdm::types::{PublicTask, SettingsPatch, TaskStatus};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!(
        "kilatdm-test-{tag}-{}-{}",
        std::process::id(),
        now_ms() as u64
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Server uji loopback: pola byte berulang + dukungan Range penuh.
async fn spawn_test_server(n: usize) -> (std::net::SocketAddr, Arc<Vec<u8>>) {
    let body: Vec<u8> = (0..n).map(|i| (i % 251) as u8).collect();
    let body = Arc::new(body);
    let app = Router::new()
        .route("/file", get(file_handler))
        .with_state(body.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (addr, body)
}

async fn file_handler(State(b): State<Arc<Vec<u8>>>, hdr: HeaderMap) -> Response {
    serve_range(&b, &hdr)
}

fn serve_range(b: &[u8], headers: &HeaderMap) -> Response {
    let total = b.len();
    let range = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| {
            let s = s.strip_prefix("bytes=")?;
            let (a, bb) = s.split_once('-')?;
            let start: usize = a.parse().ok()?;
            let end: Option<usize> = if bb.is_empty() { None } else { bb.parse().ok() };
            Some((start, end))
        });
    match range {
        Some((start, end)) if start < total => {
            let end = end.unwrap_or(total - 1).min(total - 1);
            let slice = &b[start..=end];
            (
                StatusCode::PARTIAL_CONTENT,
                [
                    (
                        header::CONTENT_RANGE,
                        HeaderValue::from_str(&format!("bytes {start}-{end}/{total}")).unwrap(),
                    ),
                    (header::ACCEPT_RANGES, HeaderValue::from_static("bytes")),
                    (header::CONTENT_LENGTH, HeaderValue::from(slice.len())),
                ],
                slice.to_vec(),
            )
                .into_response()
        }
        _ => (
            StatusCode::OK,
            [
                (header::ACCEPT_RANGES, HeaderValue::from_static("bytes")),
                (header::CONTENT_LENGTH, HeaderValue::from(total)),
            ],
            b.to_vec(),
        )
            .into_response(),
    }
}

async fn wait_status(
    eng: &Arc<Engine>,
    id: &str,
    statuses: &[TaskStatus],
    secs: u64,
) -> PublicTask {
    tokio::time::timeout(Duration::from_secs(secs), async {
        loop {
            if let Some(t) = eng.list_tasks().into_iter().find(|t| &t.id == id) {
                eprintln!(
                    "[wait] status={:?} rec={} conn={} err={:?} diag={:?}",
                    t.status, t.received_bytes, t.connections, t.error, t.diagnosis
                );
                if statuses.contains(&t.status) {
                    return t;
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("waktu tunggu status habis")
}

#[tokio::test]
async fn full_download_integrity() {
    let (addr, expected) = spawn_test_server(1024 * 1024).await;
    let eng = Engine::new(temp_dir("full"), true);
    let url = format!("http://{addr}/file");
    let t = eng.add_real(&url, None, vec![], None).await.unwrap();
    assert!(t.supports_range, "harus mendukung Range");
    let t = wait_status(&eng, &t.id, &[TaskStatus::Completed], 30).await;
    assert_eq!(t.total_bytes, expected.len() as i64);
    assert_eq!(t.received_bytes, expected.len() as f64);
    let got = std::fs::read(downloads_dir(&eng.data_dir).join(&t.filename)).unwrap();
    assert_eq!(got.len(), expected.len());
    assert!(
        got.as_slice() == expected.as_slice(),
        "byte hasil unduhan berbeda!"
    );
}

#[tokio::test]
async fn pause_resume_demo() {
    let eng = Engine::new(temp_dir("pause"), true);
    let t = eng.add_demo(96.0, None).unwrap();
    wait_status(&eng, &t.id, &[TaskStatus::Downloading], 10).await;
    eng.action(&t.id, "pause").unwrap();
    let p = wait_status(&eng, &t.id, &[TaskStatus::Paused], 5).await;
    let rec = p.received_bytes;
    tokio::time::sleep(Duration::from_millis(700)).await;
    let q = eng.get_task(&t.id).unwrap();
    assert_eq!(q.received_bytes, rec, "demo harus berhenti saat pause");
    eng.action(&t.id, "resume").unwrap();
    wait_status(&eng, &t.id, &[TaskStatus::Completed], 90).await;
}

#[tokio::test]
async fn settings_and_site_rules() {
    let eng = Engine::new(temp_dir("settings"), false);
    let s = eng.get_settings();
    assert_eq!(s.max_connections_per_file, 8);
    let patch: SettingsPatch = serde_json::from_value(serde_json::json!({
        "maxConnectionsPerFile": 16,
        "speedLimitKBps": 512,
        "siteRules": [
            { "host": "Contoh.ID", "referer": "https://contoh.id/", "maxConnections": 4 }
        ]
    }))
    .unwrap();
    let s = eng.update_settings(&patch);
    assert_eq!(s.max_connections_per_file, 16);
    assert_eq!(s.speed_limit_kbps, 512.0);
    assert_eq!(s.site_rules.len(), 1);
    assert_eq!(s.site_rules[0].host, "contoh.id"); // dinormalkan ke lowercase
    let rule = eng.rule_for_host("api.contoh.id").unwrap();
    assert_eq!(rule.max_connections, Some(4));
    assert!(eng.rule_for_host("contoh-lain.id").is_none());
}

#[tokio::test]
async fn ssrf_blocks_loopback() {
    let eng = Engine::new(temp_dir("ssrf"), false);
    let err = eng
        .add_real("http://127.0.0.1:9/x", None, vec![], None)
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("SSRF"), "{err}");
    let err2 = eng
        .add_real("http://localhost:9/x", None, vec![], None)
        .await
        .unwrap_err()
        .to_string();
    assert!(err2.contains("internal") || err2.contains("privat"), "{err2}");
}
