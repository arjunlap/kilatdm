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

/// GET / harus mengembalikan UI dashboard tersemat, aset statis lengkap,
/// dan siklus API utama (payload tasks + demo -> pause -> hapus) harus hidup.
#[tokio::test]
async fn server_serves_embedded_ui() {
    let eng = Engine::new(temp_dir("ui"), false);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, kilatdm::server::app(eng)).await.unwrap();
    });
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    // halaman utama + aset
    let idx = client.get(&base).send().await.unwrap();
    assert_eq!(idx.status(), StatusCode::OK);
    assert!(
        idx.headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .starts_with("text/html"),
        "content-type / harus text/html"
    );
    let body = idx.text().await.unwrap();
    assert!(body.contains("KilatDM"), "UI harus tersemat di binary");
    assert!(body.contains("/app.js") && body.contains("/styles.css"));
    for (path, marker) in [("/styles.css", "--bg"), ("/app.js", "/api/tasks")] {
        let res = client.get(format!("{base}{path}")).send().await.unwrap();
        assert_eq!(res.status(), StatusCode::OK, "{path}");
        assert!(res.text().await.unwrap().contains(marker), "{path}");
    }

    // payload tasks
    let payload: serde_json::Value = serde_json::from_str(
        &client
            .get(format!("{base}/api/tasks"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(payload["tasks"].is_array(), "tasks harus array");
    assert!(payload["globalSpeedBps"].is_number());
    assert!(payload["totals"].is_object());

    // siklus: tambah demo -> pause -> hapus
    let demo = client
        .post(format!("{base}/api/demo"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(serde_json::json!({ "sizeMB": 512, "name": "ui-test.bin" }).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(demo.status(), StatusCode::OK);
    let demo_body: serde_json::Value =
        serde_json::from_str(&demo.text().await.unwrap()).unwrap();
    let id = demo_body["task"]["id"].as_str().unwrap().to_string();

    let patch = client
        .patch(format!("{base}/api/tasks/{id}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(serde_json::json!({ "action": "pause" }).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(patch.status(), StatusCode::OK);

    let del = client
        .delete(format!("{base}/api/tasks/{id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(del.status(), StatusCode::OK);
}

/// Server media uji grabber: halaman HTML dengan og:video + berkas MP4 kecil.
async fn spawn_grab_server(n: usize) -> std::net::SocketAddr {
    let body: Arc<Vec<u8>> = Arc::new((0..n).map(|i| (i % 253) as u8).collect());
    async fn serve_media(State(b): State<Arc<Vec<u8>>>, hdr: HeaderMap) -> Response {
        serve_range(&b, &hdr)
    }
    let page = format!(
        "<!doctype html><html><head><meta charset='utf-8'>\
         <meta property='og:title' content='Kilat Klip'>\
         <meta property='og:video' content='/klip.mp4'>\
         <title>Kilat Klip</title></head>\
         <body><video src='/klip.mp4' controls></video></body></html>"
    );
    let page2 = page.clone();
    let app = Router::new()
        .route(
            "/page.html",
            get(move || {
                let p = page2.clone();
                async move {
                    (
                        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                        p,
                    )
                }
            }),
        )
        .route("/klip.mp4", get(serve_media))
        .with_state(body);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap(); });
    addr
}

/// POST /api/grab: berkas langsung → source "direct" + ukuran HEAD;
/// halaman HTML → og:video dikenali, judul terbaca; opsi hasil deteksi
/// lalu bisa langsung diunduh via /api/tasks sampai selesai.
#[tokio::test]
async fn grab_direct_and_html() {
    let eng = Engine::new(temp_dir("grab"), true); // allow_private → loopback
    let addr = spawn_grab_server(64_000).await;
    let base = format!("http://{addr}");

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = listener.local_addr().unwrap();
    let eng2 = Arc::clone(&eng);
    tokio::spawn(async move {
        axum::serve(listener, kilatdm::server::app(eng2)).await.unwrap();
    });
    let api_base = format!("http://{api}");
    let client = reqwest::Client::new();

    // 1) berkas media langsung
    let grab1: serde_json::Value = serde_json::from_str(
        &client
            .post(format!("{api_base}/api/grab"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(format!(r#"{{"url":"{base}/klip.mp4"}}"#))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(grab1["source"], "direct", "{grab1}");
    assert_eq!(grab1["items"][0]["ext"], "mp4");
    assert_eq!(grab1["items"][0]["sizeBytes"], 64000.0);
    assert_eq!(grab1["items"][0]["kind"], "video");

    // 2) halaman HTML → og:video + judul + dedupe
    let grab2: serde_json::Value = serde_json::from_str(
        &client
            .post(format!("{api_base}/api/grab"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(format!(r#"{{"url":"{base}/page.html"}}"#))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(grab2["source"], "html", "{grab2}");
    assert_eq!(grab2["title"], "Kilat Klip");
    assert_eq!(grab2["items"].as_array().unwrap().len(), 1);
    assert_eq!(grab2["items"][0]["url"], format!("{base}/klip.mp4"));
    assert_eq!(grab2["items"][0]["filename"], "klip.mp4");

    // 3) unduh opsi hasil deteksi sampai selesai
    let url = grab2["items"][0]["url"].as_str().unwrap().to_string();
    let add = client
        .post(format!("{api_base}/api/tasks"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(serde_json::json!({ "url": url, "filename": "klip-uji.mp4" }).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(add.status(), StatusCode::OK);
    let id = serde_json::from_str::<serde_json::Value>(&add.text().await.unwrap()).unwrap()
        ["task"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let t = wait_status(&eng, &id, &[TaskStatus::Completed], 30).await;
    assert_eq!(t.received_bytes, 64_000.0);
}

/// GET /api/files/{id} — kontrak v1: 200 penuh, 206 rentang (termasuk
/// suffix bytes=-N), 416 di luar ukuran, 400 untuk demo, 404 tak dikenal.
#[tokio::test]
async fn files_endpoint_serving() {
    let eng = Engine::new(temp_dir("files"), true); // allow_private → loopback
    let addr = spawn_grab_server(8_000).await;
    let base = format!("http://{addr}");

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = listener.local_addr().unwrap();
    let eng2 = Arc::clone(&eng);
    tokio::spawn(async move {
        axum::serve(listener, kilatdm::server::app(eng2)).await.unwrap();
    });
    let api_base = format!("http://{api}");
    let client = reqwest::Client::new();

    // unduh berkas nyata sampai selesai
    let add = client
        .post(format!("{api_base}/api/tasks"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(format!(r#"{{"url":"{base}/klip.mp4"}}"#))
        .send()
        .await
        .unwrap();
    assert_eq!(add.status(), StatusCode::OK);
    let id = serde_json::from_str::<serde_json::Value>(&add.text().await.unwrap()).unwrap()
        ["task"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    wait_status(&eng, &id, &[TaskStatus::Completed], 30).await;

    let expect: Vec<u8> = (0..8_000).map(|i| (i % 253) as u8).collect();

    // 1) 200 penuh — isi identik
    let full = client
        .get(format!("{api_base}/api/files/{id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(full.status(), StatusCode::OK);
    assert_eq!(full.headers()["content-length"].to_str().unwrap(), "8000");
    assert_eq!(full.bytes().await.unwrap().to_vec(), expect, "isi berkas");

    // 2) 206 rentang tengah
    let part = client
        .get(format!("{api_base}/api/files/{id}"))
        .header(header::RANGE, "bytes=100-199")
        .send()
        .await
        .unwrap();
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        part.headers()["content-range"].to_str().unwrap(),
        "bytes 100-199/8000"
    );
    let b = part.bytes().await.unwrap();
    assert_eq!(b.len(), 100);
    assert_eq!(b.to_vec(), expect[100..200].to_vec());

    // 3) 206 suffix (bytes=-50 → 50 byte terakhir)
    let sfx = client
        .get(format!("{api_base}/api/files/{id}"))
        .header(header::RANGE, "bytes=-50")
        .send()
        .await
        .unwrap();
    assert_eq!(sfx.status(), StatusCode::PARTIAL_CONTENT);
    let b = sfx.bytes().await.unwrap();
    assert_eq!(b.len(), 50);
    assert_eq!(b.to_vec(), expect[7950..8000].to_vec());

    // 4) 416 di luar ukuran berkas
    let bad = client
        .get(format!("{api_base}/api/files/{id}"))
        .header(header::RANGE, "bytes=999999-")
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::RANGE_NOT_SATISFIABLE);

    // 5) demo → 400 (tidak memiliki berkas asli)
    let demo = eng.add_demo(1.0, None).unwrap();
    let dr = client
        .get(format!("{api_base}/api/files/{}", demo.id))
        .send()
        .await
        .unwrap();
    assert_eq!(dr.status(), StatusCode::BAD_REQUEST);

    // 6) id tak dikenal → 404
    let nf = client
        .get(format!("{api_base}/api/files/tidak-ada"))
        .send()
        .await
        .unwrap();
    assert_eq!(nf.status(), StatusCode::NOT_FOUND);
}

/// Simpan berkas hasil unduhan ke jalur lokal via `files::save_endpoint_to_path`
/// — jalur yang dipakai dialog simpan native shell desktop. Streaming penuh
/// harus byte-identik; ID tak sah / tak dikenal / demo ditolak dengan pesan.
#[tokio::test]
async fn files_save_to_path_streams() {
    let eng = Engine::new(temp_dir("files-save"), true); // allow_private → loopback
    let addr = spawn_grab_server(8_000).await;
    let base = format!("http://{addr}");

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = listener.local_addr().unwrap();
    let eng2 = Arc::clone(&eng);
    tokio::spawn(async move {
        axum::serve(listener, kilatdm::server::app(eng2))
            .await
            .unwrap();
    });
    let api_base = format!("http://{api}");
    let client = reqwest::Client::new();

    // unduh berkas nyata sampai selesai
    let add = client
        .post(format!("{api_base}/api/tasks"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(format!(r#"{{"url":"{base}/klip.mp4"}}"#))
        .send()
        .await
        .unwrap();
    assert_eq!(add.status(), StatusCode::OK);
    let id = serde_json::from_str::<serde_json::Value>(&add.text().await.unwrap()).unwrap()["task"]
        ["id"]
        .as_str()
        .unwrap()
        .to_string();
    wait_status(&eng, &id, &[TaskStatus::Completed], 30).await;

    let expect: Vec<u8> = (0..8_000).map(|i| (i % 253) as u8).collect();

    // 1) streaming penuh → byte identik
    let dest = temp_dir("files-save-out").join("klip.mp4");
    let n = kilatdm::files::save_endpoint_to_path(&api_base, &id, &dest)
        .await
        .unwrap();
    assert_eq!(n, 8_000);
    assert_eq!(
        std::fs::read(&dest).unwrap(),
        expect,
        "isi berkas tersimpan identik"
    );

    // 2) ID tidak sah ditolak sebelum menyusun URL
    let err = kilatdm::files::save_endpoint_to_path(&api_base, "../jail", &dest)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("tidak sah"), "{err}");

    // 3) ID tak dikenal → pesan diagnosa dari server (404)
    let err = kilatdm::files::save_endpoint_to_path(&api_base, "tidak-ada", &dest)
        .await
        .unwrap_err();
    assert!(!err.to_string().is_empty(), "pesan 404 kosong");

    // 4) demo → 400 dengan pesan server
    let demo = eng.add_demo(1.0, None).unwrap();
    let err = kilatdm::files::save_endpoint_to_path(&api_base, &demo.id, &dest)
        .await
        .unwrap_err();
    assert!(!err.to_string().is_empty(), "pesan demo kosong");
}

/// CORS dibatasi origin lokal: situs publik di browser pengguna tidak boleh
/// memanggil API engine (mencegah situs mana pun menambah unduhan / membaca
/// daftar berkas hasil unduhan). Origin localhost/127.0.0.1 tetap diizinkan.
#[tokio::test]
async fn cors_hanya_origin_lokal() {
    let eng = Engine::new(temp_dir("cors"), true);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let eng2 = Arc::clone(&eng);
    tokio::spawn(async move {
        axum::serve(listener, kilatdm::server::app(eng2))
            .await
            .unwrap();
    });
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    // origin asing → tanpa header allow-origin (permintaan cross-origin gagal di browser)
    let res = client
        .get(format!("{base}/api/tasks"))
        .header(header::ORIGIN, "https://situs-jahat.example")
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    assert!(
        res.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none(),
        "origin asing tidak boleh diizinkan"
    );

    // origin lokal → diizinkan
    let res = client
        .get(format!("{base}/api/tasks"))
        .header(header::ORIGIN, "http://localhost:3000")
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|v| v.to_str().ok()),
        Some("http://localhost:3000")
    );
}
