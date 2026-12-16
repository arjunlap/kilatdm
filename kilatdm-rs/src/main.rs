//! CLI KilatDM v2 — server API, tambah unduhan, daftar tugas.
//! UI React yang ada di repo KilatDM (jalur Tauri) tinggal diarahkan ke
//! server ini; kontrak JSON /api/* dirancang kompatibel dengan versi TS.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{bail, Result};

use kilatdm::engine::Engine;
use kilatdm::types::TaskStatus;

fn parse_args(args: Vec<String>) -> (HashMap<String, String>, Vec<String>) {
    let mut flags = HashMap::new();
    let mut positional = Vec::new();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        if let Some(key) = a.strip_prefix("--") {
            if key == "allow-private" {
                flags.insert("allow-private".to_string(), "1".to_string());
            } else if let Some(v) = it.next() {
                flags.insert(key.to_string(), v);
            }
        } else {
            positional.push(a);
        }
    }
    (flags, positional)
}

fn data_dir(flags: &HashMap<String, String>) -> PathBuf {
    flags
        .get("data")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("storage"))
}

/// Host bind server API — default 127.0.0.1 (lokal saja, aman); `--host
/// 0.0.0.0` untuk membuka ke jaringan (sadari risikonya: siapa pun di LAN
/// dapat menambah unduhan / membaca berkas hasil unduhan).
fn host(flags: &HashMap<String, String>) -> String {
    flags
        .get("host")
        .cloned()
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

fn print_help() {
    println!("KilatDM v2 (engine Rust murni) {}", env!("CARGO_PKG_VERSION"));
    println!("Pakai:");
    println!("  kilatdm serve [--port 3001] [--host 127.0.0.1] [--data storage] [--allow-private]");
    println!("  kilatdm add <url> [mirror2 ...] [--name berkas] [--data storage]");
    println!("  kilatdm list [--data storage]");
    println!("  kilatdm version");
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        print_help();
        return Ok(());
    }
    let cmd = args[0].clone();
    let (flags, positional) = parse_args(args.into_iter().skip(1).collect());
    match cmd.as_str() {
        "serve" => {
            let port: u16 = flags
                .get("port")
                .and_then(|v| v.parse().ok())
                .unwrap_or(3001);
            let eng = Engine::new(data_dir(&flags), flags.contains_key("allow-private"));
            let h = host(&flags);
            println!(
                "KilatDM v2 engine (Rust murni) — API: http://{h}:{port}/api/tasks",
            );
            kilatdm::server::run_on(eng, &h, port).await
        }
        "add" => {
            let Some(url) = positional.first().cloned() else {
                bail!("Pakai: kilatdm add <url> [mirror2 ...] [--name berkas]");
            };
            let eng = Engine::new(data_dir(&flags), flags.contains_key("allow-private"));
            let name = flags.get("name").cloned();
            let mirrors: Vec<String> = positional.iter().skip(1).cloned().collect();
            let t = eng.add_real(&url, name.as_deref(), mirrors, None).await?;
            println!("ditambahkan: {} ({})", t.filename, t.id);
            let id = t.id.clone();
            loop {
                tokio::time::sleep(Duration::from_millis(400)).await;
                let Some(t) = eng.list_tasks().into_iter().find(|x| x.id == id) else {
                    break;
                };
                let pct = if t.total_bytes > 0 {
                    format!("{:.1}%", t.received_bytes * 100.0 / t.total_bytes as f64)
                } else {
                    format!("{} B", t.received_bytes as u64)
                };
                eprint!(
                    "\r  {:?}  {:>8}  {:>7.1} MiB/s   ",
                    t.status,
                    pct,
                    t.speed_bps / 1048576.0
                );
                match t.status {
                    TaskStatus::Completed => {
                        eprintln!("\nselesai: {}", t.filename);
                        break;
                    }
                    TaskStatus::Failed => {
                        eprintln!(
                            "\ngagal: {} — diagnosa: {}",
                            t.error.unwrap_or_default(),
                            t.diagnosis.unwrap_or_default()
                        );
                        std::process::exit(1);
                    }
                    TaskStatus::Canceled => {
                        eprintln!("\ndibatalkan");
                        std::process::exit(1);
                    }
                    _ => {}
                }
            }
            Ok(())
        }
        "list" => {
            let eng = Engine::new(data_dir(&flags), false);
            for t in eng.list_tasks() {
                let pct = if t.total_bytes > 0 {
                    format!("{:.1}%", t.received_bytes * 100.0 / t.total_bytes as f64)
                } else {
                    "-".to_string()
                };
                // Pemenggalan id di batas karakter, bukan byte — id dari
                // tasks.json bisa non-ASCII; slicing byte dulu panic.
                let short_id: String = t.id.chars().take(8).collect();
                println!(
                    "{:<8}  {:12?}  {:>8}  {}",
                    short_id,
                    t.status,
                    pct,
                    t.filename
                );
            }
            Ok(())
        }
        "version" | "--version" | "-V" => {
            println!("kilatdm {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => {
            print_help();
            bail!("Perintah tidak dikenal: {}", cmd);
        }
    }
}
