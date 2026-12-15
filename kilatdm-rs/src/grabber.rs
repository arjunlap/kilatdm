//! Video grabber — port dari `lib/grabber.ts` (engine TS v1) ke Rust.
//! Sumber didukung:
//!   1. X/Twitter (x.com/twitter.com/status/...) via syndication CDN + manifest
//!      .vmap video.twimg.com, dengan cadangan API fxtwitter — tanpa kredensial
//!   2. TikTok (tiktok.com/@user/video/..., vm/vt.tiktok.com) via API mobile
//!      aweme/v1/feed tanpa tanda tangan, cadangan tikwm.com
//!   3. Halaman HTML umum: og:video, twitter:player:stream, tag <video>/<audio>/<source>,
//!      JSON-LD VideoObject contentUrl, dan pemindaian tautan .mp4/.webm/.m4a/.mp3 dst.
//!   4. URL file media langsung (tidak perlu mengunduh halaman).
//! YouTube (pipeline player + decipher) belum diport — lihat grab_media().
//! Semua pengambilan melewati penahan SSRF dua lapis (crate::ssrf).

use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use regex::Regex;
use reqwest::{Client, Url};
use serde::Serialize;

use crate::engine::percent_decode;
use crate::ssrf::{assert_public_url, assert_public_url_sync};

const UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0 Safari/537.36";
const TT_API_UA: &str = "TikTok 30.9.4 rv:300904 (Mobile; Android 9; ASUS_Z01QD)";

/// Satu opsi unduhan yang ditawarkan grabber (kontrak JSON identik versi TS).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrabOption {
    pub url: String,
    /// Nama file saran (sudah bersih, tanpa ekstensi ganda)
    pub filename: String,
    /// Label tampilan, mis. "720p (MP4) · video+audio"
    pub label: String,
    pub ext: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// "video+audio" | "video" | "audio" | "file"
    pub kind: &'static str,
}

/// Hasil deteksi media untuk satu URL halaman (kontrak JSON identik versi TS).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrabResult {
    /// "youtube" | "twitter" | "tiktok" | "html" | "direct"
    pub source: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub page_url: String,
    pub items: Vec<GrabOption>,
    pub notes: Vec<String>,
}

const AUDIO_EXTS: [&str; 8] = ["mp3", "m4a", "ogg", "opus", "flac", "wav", "aac", "wma"];

fn is_media_ext(ext: &str) -> bool {
    matches!(
        ext,
        "mp4" | "m4v"
            | "webm"
            | "mkv"
            | "mov"
            | "avi"
            | "flv"
            | "ts"
            | "m4a"
            | "mp3"
            | "ogg"
            | "opus"
            | "flac"
            | "wav"
            | "aac"
            | "wma"
    )
}

fn rx(pat: &str) -> Regex {
    Regex::new(pat).expect("pola regex grabber valid")
}

/* ------------------------------------------------------------------ */
/* Deteksi situs                                                       */
/* ------------------------------------------------------------------ */

fn host_of(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_lowercase()))
        .unwrap_or_default()
}

/// URL yang dianggap "situs video" untuk pemicu auto-detect di klien.
pub fn is_youtube_url(url: &str) -> bool {
    let h = host_of(url);
    h == "youtube.com"
        || h.ends_with(".youtube.com")
        || h == "youtu.be"
        || h == "youtube-nocookie.com"
        || h.ends_with(".youtube-nocookie.com")
}

/// URL status X/Twitter berisi /status/<id>.
pub fn is_twitter_url(url: &str) -> bool {
    let Ok(u) = Url::parse(url) else {
        return false;
    };
    let h = host_of(url);
    let h = h.strip_prefix("www.").unwrap_or(&h);
    (h == "x.com"
        || h == "twitter.com"
        || h.ends_with(".x.com")
        || h.ends_with(".twitter.com"))
        && rx(r"/status(?:es)?/(\d+)").is_match(u.path())
}

/// URL TikTok: www.tiktok.com/@user/video/..., m.tiktok.com/v/..., vm/vt.tiktok.com/...
pub fn is_tiktok_url(url: &str) -> bool {
    let h = host_of(url);
    let h = h.strip_prefix("www.").unwrap_or(&h);
    h == "tiktok.com"
        || h.ends_with(".tiktok.com")
        || h == "vm.tiktok.com"
        || h == "vt.tiktok.com"
        || h == "m.tiktok.com"
}

/* ------------------------------------------------------------------ */
/* Helper kecil                                                        */
/* ------------------------------------------------------------------ */

fn ext_from_url(url: &str) -> String {
    let Ok(u) = Url::parse(url) else {
        return String::new();
    };
    let p = u.path();
    if let Some(m) = rx(r"(?i)\.([a-z0-9]{1,5})$").captures(p) {
        let e = m[1].to_lowercase();
        if is_media_ext(&e) {
            return e;
        }
    }
    String::new()
}

fn ext_from_mime(mime: Option<&str>) -> String {
    let Some(mime) = mime else {
        return String::new();
    };
    let Some(m) = rx(r"(?:video|audio)/(?:x-)?([a-z0-9]+)").captures(mime) else {
        return String::new();
    };
    let t = m[1].to_lowercase();
    match t.as_str() {
        "matroska" => "mkv".into(),
        "quicktime" => "mov".into(),
        "x-m4a" | "mp4a" => "m4a".into(),
        "mpegurl" => "m3u8".into(),
        "dash" => "mpd".into(),
        _ => t,
    }
}

/// Bersihkan teks (judul tweet/deskripsi) menjadi nama file yang rapi.
fn clean_name(raw: &str) -> String {
    let s = rx(r"\b(?:https?://|www\.)\S+").replace_all(raw, " ");
    let s = rx(r"\b[a-z0-9-]+\.(?:t\.co|co|com|net|org|id|gg|ly|be|to)/\S*").replace_all(&s, " ");
    let s = rx(r#"[/\\:*?"<>|\r\n\t]+"#).replace_all(&s, " ");
    let s = rx(r"\s+").replace_all(&s, " ");
    let s = s.trim();
    let s = rx(r"[.!,\-:;]+\s*$").replace(s, "");
    s.chars().take(120).collect()
}

fn decode_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x2F;", "/")
        .replace("&#x2f;", "/")
}

/// Padanan decodeJsonString versi TS: bungkus raw sebagai string JSON lalu parse;
/// bila gagal kembalikan apa adanya.
fn decode_json_string(raw: &str) -> String {
    let quoted = format!("\"{}\"", raw.replace('"', "\\\"").replace("\\ ", " "));
    serde_json::from_str::<String>(&quoted).unwrap_or_else(|_| raw.to_string())
}

fn resolve_url(u: &str, base: &str) -> String {
    match Url::parse(base) {
        Ok(b) => match b.join(u) {
            Ok(j) => j.to_string(),
            Err(_) => u.to_string(),
        },
        Err(_) => u.to_string(),
    }
}

/// Padanan formatSize versi TS: "1.5 GB", "10.2 MB", "512 KB".
fn format_size(n: u64) -> String {
    let gb = n as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb >= 1.0 {
        let s = format!("{gb:.2}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        return format!("{s} GB");
    }
    let mb = n as f64 / (1024.0 * 1024.0);
    if mb >= 1.0 {
        let s = format!("{mb:.1}");
        let s = s.strip_suffix(".0").unwrap_or(&s);
        return format!("{s} MB");
    }
    format!("{} KB", (n as f64 / 1024.0).round() as u64)
}

/// Segmen terakhir path URL (tanpa decode — penelepon yang memutuskan).
fn last_path_segment(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|u| {
            u.path()
                .split('/')
                .filter(|s| !s.is_empty())
                .next_back()
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "media".into())
}

/// Percent-encode seluruh byte di luar set tak-tercadangkan (untuk filename*).
pub(crate) fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// decodeURIComponent yang aman: %-encoding rusak tidak melempar error.
fn safe_decode(s: &str) -> String {
    percent_decode(s)
}

fn audio_by_ext(ext: &str) -> bool {
    AUDIO_EXTS.contains(&ext)
}

async fn head_probe(client: &Client, url: &str) -> Option<(Option<u64>, Option<String>)> {
    let mut req = client
        .head(url)
        .header("User-Agent", UA)
        .timeout(Duration::from_secs(6));
    if let Ok(v) = reqwest::header::HeaderValue::from_str(url) {
        req = req.header("Referer", v);
    }
    let res = req.send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let size = res
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .filter(|s| rx(r"^\d+$").is_match(s))
        .and_then(|s| s.parse::<u64>().ok());
    let mime = res
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    Some((size, mime))
}

/* ------------------------------------------------------------------ */
/* X / Twitter (via syndication CDN, tanpa kredensial)                 */
/* ------------------------------------------------------------------ */

/// Token syndication — algoritma yang sama dengan react-tweet (tanpa kredensial).
/// ((id / 1e15) * PI).toString(36) lalu buang semua '0' dan '.'.
fn tweet_token(id: &str) -> String {
    let id_f: f64 = id.parse().unwrap_or(0.0);
    let x = (id_f / 1e15) * std::f64::consts::PI;
    let int_part = x.floor();
    let mut frac = x - int_part;
    let mut s = String::new();
    // bagian bulat ke basis 36 (huruf kecil, seperti Number.prototype.toString(36))
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut n = int_part as u64;
    if n == 0 {
        s.push('0');
    }
    let mut buf = Vec::new();
    while n > 0 {
        buf.push(DIGITS[(n % 36) as usize] as char);
        n /= 36;
    }
    for c in buf.iter().rev() {
        s.push(*c);
    }
    // bagian pecahan: maksimum ~17 digit signifikan (presisi f64 seperti JS)
    if frac > 0.0 {
        s.push('.');
        let mut produced = s.chars().count();
        for _ in 0..40 {
            if produced >= 17 || frac <= 0.0 {
                break;
            }
            frac *= 36.0;
            let d = frac.floor() as u32;
            frac -= d as f64;
            s.push(DIGITS[d as usize % 36] as char);
            produced += 1;
        }
    }
    s.chars().filter(|c| *c != '0' && *c != '.').collect()
}

/// Ambil varian MP4 dari manifest .vmap Twitter (URL di dalam tag di-encode).
fn parse_vmap(xml: &str) -> Vec<(String, String, Option<u64>)> {
    let mut out: Vec<(String, String, Option<u64>)> = Vec::new();
    let re_variant = rx(r"<tw:videoVariant\b([^>]*?)/?>");
    let re_url = rx(r#"url="([^"]+)""#);
    let re_ct = rx(r#"content_type="([^"]+)""#);
    let re_br = rx(r#"bit_rate="(\d+)""#);
    for m in re_variant.captures_iter(xml) {
        let a = &m[1];
        let Some(url_m) = re_url.captures(a) else {
            continue;
        };
        let url = percent_decode(&url_m[1]);
        let ct = re_ct
            .captures(a)
            .and_then(|c| c.get(1))
            .map(|c| c.as_str().to_string())
            .unwrap_or_default();
        let bitrate = re_br
            .captures(a)
            .and_then(|c| c.get(1))
            .and_then(|c| c.as_str().parse::<u64>().ok())
            .filter(|v| *v > 0);
        out.push((url, ct, bitrate));
    }
    // Cadangan: MediaFile CDATA (umumnya varian resolusi tertinggi)
    if out.is_empty() {
        let re_cdata = rx(r"CDATA\[\s*(https://video\.twimg\.com/[^\]]+\.mp4[^\]]*)\s*\]\]");
        for m in re_cdata.captures_iter(xml) {
            out.push((m[1].trim().to_string(), "video/mp4".into(), None));
        }
    }
    out
}

/// Cadangan: API fxtwitter publik (tanpa kredensial). Kosong bila gagal.
async fn fetch_via_fx_twitter(client: &Client, id: &str) -> Vec<GrabOption> {
    let api = format!("https://api.fxtwitter.com/status/{id}");
    let res = match client
        .get(&api)
        .header("User-Agent", UA)
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(15))
        .send()
        .await
    {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    if !res.status().is_success() {
        return Vec::new();
    }
    let j: serde_json::Value = match res.json().await {
        Ok(j) => j,
        Err(_) => return Vec::new(),
    };
    let tweet = match j.get("tweet") {
        Some(t) if !t.is_null() => t,
        _ => return Vec::new(),
    };
    let text_raw = tweet
        .get("text")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let first_line = text_raw.lines().next().unwrap_or("");
    let text = clean_name(&first_line.chars().take(70).collect::<String>());
    let text = if text.is_empty() {
        format!("tweet-{id}")
    } else {
        text
    };
    let mut out: Vec<GrabOption> = Vec::new();
    if let Some(vids) = tweet
        .get("media")
        .and_then(|m| m.get("videos"))
        .and_then(serde_json::Value::as_array)
    {
        for v in vids {
            let url = v.get("url").and_then(serde_json::Value::as_str).unwrap_or("");
            if url.is_empty() || !rx(r"\.mp4").is_match(url) {
                continue;
            }
            let size = v.get("size").and_then(serde_json::Value::as_u64);
            let mut label = "MP4 · video+audio".to_string();
            if let Some(sz) = size {
                label.push_str(&format!(" · {}", format_size(sz)));
            }
            out.push(GrabOption {
                url: url.to_string(),
                filename: format!("{text}.mp4"),
                label,
                ext: "mp4".into(),
                mime: Some("video/mp4".into()),
                size_bytes: size,
                kind: "video+audio",
            });
        }
    }
    if let Some(photos) = tweet
        .get("media")
        .and_then(|m| m.get("photos"))
        .and_then(serde_json::Value::as_array)
    {
        for (i, p) in photos.iter().enumerate() {
            let Some(url) = p.get("url").and_then(serde_json::Value::as_str) else {
                continue;
            };
            out.push(GrabOption {
                url: url.to_string(),
                filename: if photos.len() > 1 {
                    format!("{text}-{}.jpg", i + 1)
                } else {
                    format!("{text}.jpg")
                },
                label: if photos.len() > 1 {
                    format!("JPG · foto {}", i + 1)
                } else {
                    "JPG · foto".into()
                },
                ext: "jpg".into(),
                mime: Some("image/jpeg".into()),
                size_bytes: None,
                kind: "file",
            });
        }
    }
    out
}

async fn grab_twitter(client: &Client, page_url: &str) -> Result<GrabResult> {
    let id = rx(r"/status(?:es)?/(\d+)")
        .captures(Url::parse(page_url)?.path())
        .and_then(|m| m.get(1).map(|c| c.as_str().to_string()))
        .ok_or_else(|| anyhow!("Tidak menemukan ID status di URL X/Twitter."))?;

    let token = tweet_token(&id);
    let api = format!(
        "https://cdn.syndication.twimg.com/tweet-result?id={id}&lang=id&token={token}"
    );
    let mut je: Option<serde_json::Value> = None;
    let mut synd_err = String::new();
    let res = client
        .get(&api)
        .header("User-Agent", UA)
        .timeout(Duration::from_secs(15))
        .send()
        .await;
    match res {
        Ok(r) => {
            let status = r.status();
            if status == reqwest::StatusCode::NOT_FOUND {
                bail!("Tweet tidak ditemukan, dihapus, atau akunnya privat.");
            }
            if !status.is_success() {
                synd_err = format!("Layanan syndication X merespons {status}");
            } else {
                match r.json::<serde_json::Value>().await {
                    Ok(j) => je = Some(j),
                    Err(e) => synd_err = truncate(&e.to_string(), 140),
                }
            }
        }
        Err(e) => synd_err = truncate(&e.to_string(), 140),
    }

    if je.is_none() {
        let fx = fetch_via_fx_twitter(client, &id).await;
        if fx.is_empty() {
            let why = if synd_err.is_empty() {
                "tidak ada media."
            } else {
                synd_err.as_str()
            };
            bail!("Gagal membaca tweet: {why}");
        }
        return Ok(GrabResult {
            source: "twitter",
            title: Some(format!("tweet-{id}")),
            page_url: page_url.to_string(),
            items: fx.into_iter().take(12).collect(),
            notes: Vec::new(),
        });
    }
    let je = je.unwrap();

    let author = je
        .get("user")
        .and_then(|u| u.get("name"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let first_line = je
        .get("text")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .lines()
        .next()
        .unwrap_or("");
    let text = clean_name(&first_line.chars().take(70).collect::<String>());
    let text = if text.is_empty() {
        format!("tweet-{id}")
    } else {
        text
    };
    let mut notes: Vec<String> = Vec::new();
    let mut items: Vec<GrabOption> = Vec::new();

    // Varian video MP4 — sumber A: video.variants (bila X mengembalikannya)
    let mut sources: Vec<(String, Option<u64>)> = Vec::new();
    let mut saw_hls = false;
    if let Some(variants) = je
        .get("video")
        .and_then(|v| v.get("variants"))
        .and_then(serde_json::Value::as_array)
    {
        for v in variants {
            let typ = v.get("type").and_then(serde_json::Value::as_str).unwrap_or("");
            if rx(r"mpegURL").is_match(typ) {
                saw_hls = true;
            }
            let src = v.get("src").and_then(serde_json::Value::as_str).unwrap_or("");
            if src.is_empty() || !rx(r"mp4").is_match(typ) {
                continue;
            }
            sources.push((src.to_string(), v.get("bitrate").and_then(serde_json::Value::as_u64)));
        }
    }

    // Sumber B: manifest .vmap dari kartu tweet (jalur utama syndication saat ini)
    if sources.is_empty() {
        let bv = je
            .get("card")
            .and_then(|c| c.get("binding_values"))
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let vmap_url = ["player_stream_url", "cover_player_stream_url"]
            .iter()
            .find_map(|k| {
                bv.get(*k)
                    .and_then(|v| v.get("string_value"))
                    .and_then(serde_json::Value::as_str)
                    .map(|s| s.to_string())
            })
            .unwrap_or_default();
        if !vmap_url.is_empty() && rx(r"\.vmap").is_match(&vmap_url) {
            if let Ok(res) = client
                .get(&vmap_url)
                .header("User-Agent", UA)
                .timeout(Duration::from_secs(15))
                .send()
                .await
            {
                if res.status().is_success() {
                    if let Ok(xml) = res.text().await {
                        if rx(r"mpegURL").is_match(&xml) {
                            saw_hls = true;
                        }
                        for (url, ct, bitrate) in parse_vmap(&xml) {
                            if !rx(r"mp4").is_match(&ct) && !rx(r"\.mp4($|\?)").is_match(&url) {
                                continue;
                            }
                            sources.push((url, bitrate));
                        }
                    }
                }
            }
        }
    }

    if saw_hls {
        notes.push(
            "Versi streaming HLS (.m3u8) dilewati; hanya MP4 langsung yang ditawarkan.".into(),
        );
    }

    let re_dim = rx(r"/vid/(\d+)x(\d+)/");
    let re_dim2 = rx(r"/(\d+)x(\d+)/");
    for (url, bitrate) in &sources {
        let height = re_dim
            .captures(url)
            .or_else(|| re_dim2.captures(url))
            .and_then(|m| m.get(2))
            .and_then(|h| h.as_str().parse::<u32>().ok())
            .unwrap_or(0);
        let mut label = format!("MP4 · {}", if height > 0 { format!("{height}p") } else { "video".to_string() });
        if let Some(br) = bitrate {
            label.push_str(&format!(" · {} kbps", (*br as f64 / 1000.0).round() as u64));
        }
        items.push(GrabOption {
            url: url.clone(),
            filename: format!("{text}.mp4"),
            label,
            ext: "mp4".into(),
            mime: Some("video/mp4".into()),
            size_bytes: None,
            kind: "video+audio",
        });
    }
    items.sort_by_key(|o| {
        std::cmp::Reverse(
            rx(r"(\d+)p")
                .captures(&o.label)
                .and_then(|m| m.get(1))
                .and_then(|m| m.as_str().parse::<u32>().ok())
                .unwrap_or(0),
        )
    });

    // Foto (bila tweet hanya gambar, atau menyertakan gambar)
    if let Some(photos) = je.get("photos").and_then(serde_json::Value::as_array) {
        for (i, p) in photos.iter().enumerate() {
            let Some(url) = p.get("url").and_then(serde_json::Value::as_str) else {
                continue;
            };
            items.push(GrabOption {
                url: url.to_string(),
                filename: if photos.len() > 1 {
                    format!("{text}-{}.jpg", i + 1)
                } else {
                    format!("{text}.jpg")
                },
                label: if photos.len() > 1 {
                    format!("JPG · foto {}", i + 1)
                } else {
                    "JPG · foto".into()
                },
                ext: "jpg".into(),
                mime: Some("image/jpeg".into()),
                size_bytes: None,
                kind: "file",
            });
        }
    }

    // Cadangan C: API fxtwitter (bila syndication tidak memberi media apa pun)
    if items.is_empty() {
        let fx = fetch_via_fx_twitter(client, &id).await;
        items.extend(fx);
    }

    if items.is_empty() {
        bail!("Tweet ini tidak memiliki video atau foto yang bisa diunduh.");
    }

    Ok(GrabResult {
        source: "twitter",
        title: Some(if author.is_empty() {
            text
        } else {
            format!("{author} — {text}")
        }),
        page_url: page_url.to_string(),
        items: items.into_iter().take(12).collect(),
        notes,
    })
}

/* ------------------------------------------------------------------ */
/* TikTok (via API mobile tanpa tanda tangan)                          */
/* ------------------------------------------------------------------ */

const TT_API_HOSTS: [&str; 3] = [
    "api16-normal-c-useast1a.tiktokv.com",
    "api22-normal-c-useast2a.tiktokv.com",
    "api19-normal-c-useast1a.tiktokv.com",
];

/// API mobile aweme: coba beberapa host secara bergantian (masing-masing punya kuota IP).
async fn fetch_tiktok_aweme(client: &Client, id: &str) -> Result<serde_json::Value> {
    let mut last_err = String::new();
    for host in TT_API_HOSTS {
        let api = format!(
            "https://{host}/aweme/v1/feed/?aweme_id={id}\
             &iid=7318518857994389254&device_id=7318517321748022790\
             &channel=googleplay&app_name=musical_ly&version_code=300904\
             &device_platform=android&device_type=ASUS_Z01QD&os_version=9"
        );
        let res = match client
            .get(&api)
            .header("User-Agent", TT_API_UA)
            .timeout(Duration::from_secs(20))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                last_err = format!("{host} → {}", truncate(&e.to_string(), 80));
                continue;
            }
        };
        if !res.status().is_success() {
            last_err = format!("{host} → {}", res.status());
            continue;
        }
        let j: serde_json::Value = match res.json().await {
            Ok(j) => j,
            Err(e) => {
                last_err = format!("{host} → {}", truncate(&e.to_string(), 80));
                continue;
            }
        };
        let aw = j
            .get("aweme_list")
            .and_then(serde_json::Value::as_array)
            .and_then(|a| a.first().cloned())
            .or_else(|| j.get("aweme_detail").cloned());
        match aw {
            Some(a) if a.get("video").is_some() || a.get("image_post_info").is_some() => {
                return Ok(a)
            }
            _ => last_err = format!("{host} → respons kosong"),
        }
    }
    bail!("{}", if last_err.is_empty() { "Semua host API TikTok gagal." } else { last_err.as_str() })
}

/// Cadangan: API tikwm.com publik (tanpa kredensial). None bila gagal.
async fn fetch_tiktok_via_tikwm(
    client: &Client,
    page_url: &str,
) -> Option<(String, String, Vec<GrabOption>)> {
    let api = format!(
        "https://www.tikwm.com/api/?url={}&hd=1",
        encode_uri_component(page_url)
    );
    let res = client
        .get(&api)
        .header("User-Agent", UA)
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let j: serde_json::Value = res.json().await.ok()?;
    if j.get("code").and_then(serde_json::Value::as_i64) != Some(0) {
        return None;
    }
    let d = j.get("data")?;
    let desc_raw = d.get("title").and_then(serde_json::Value::as_str).unwrap_or("");
    let desc = clean_name(desc_raw);
    let desc = if desc.is_empty() { "tiktok".into() } else { desc };
    let author = [
        d.get("author").and_then(|a| a.get("nickname")).and_then(serde_json::Value::as_str),
        d.get("author").and_then(|a| a.get("unique_id")).and_then(serde_json::Value::as_str),
    ]
    .into_iter()
    .flatten()
    .find(|s| !s.trim().is_empty())
    .unwrap_or("")
    .trim()
    .to_string();

    let mut items: Vec<GrabOption> = Vec::new();
    let play = d
        .get("hdplay")
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| d.get("play").and_then(serde_json::Value::as_str).filter(|s| !s.is_empty()));
    if let Some(play) = play {
        let size = d
            .get("hd_size")
            .and_then(serde_json::Value::as_u64)
            .or_else(|| d.get("size").and_then(serde_json::Value::as_u64));
        let mut label = "MP4 · video+audio".to_string();
        if let Some(sz) = size {
            label.push_str(&format!(" · {}", format_size(sz)));
        }
        items.push(GrabOption {
            url: absolutize_tikwm(play),
            filename: format!("{desc}.mp4"),
            label,
            ext: "mp4".into(),
            mime: Some("video/mp4".into()),
            size_bytes: size,
            kind: "video+audio",
        });
    }
    // Postingan foto (bila ada)
    if let Some(imgs) = d.get("images").and_then(serde_json::Value::as_array) {
        for (i, im) in imgs.iter().enumerate() {
            let u = match im {
                serde_json::Value::String(s) => s.clone(),
                v => v.get("url").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
            };
            if u.is_empty() {
                continue;
            }
            items.push(GrabOption {
                url: absolutize_tikwm(&u),
                filename: if imgs.len() > 1 {
                    format!("{desc}-{}.jpg", i + 1)
                } else {
                    format!("{desc}.jpg")
                },
                label: if imgs.len() > 1 {
                    format!("JPG · foto {}", i + 1)
                } else {
                    "JPG · foto".into()
                },
                ext: "jpg".into(),
                mime: Some("image/jpeg".into()),
                size_bytes: None,
                kind: "file",
            });
        }
    }
    // Musik latar
    if let Some(music) = d.get("music").and_then(serde_json::Value::as_str).filter(|s| !s.is_empty()) {
        items.push(GrabOption {
            url: absolutize_tikwm(music),
            filename: format!("{desc} (musik).mp3"),
            label: "Audio · musik latar".into(),
            ext: "mp3".into(),
            mime: None,
            size_bytes: None,
            kind: "audio",
        });
    }
    if items.is_empty() {
        None
    } else {
        Some((desc, author, items))
    }
}

fn absolutize_tikwm(u: &str) -> String {
    if u.starts_with("http") {
        u.to_string()
    } else {
        format!("https://www.tikwm.com{u}")
    }
}

async fn grab_tiktok(client: &Client, page_url: &str) -> Result<GrabResult> {
    // Selesaikan tautan pendek vm./vt./m.tiktok.com / tiktok.com/t/...
    let mut url = page_url.to_string();
    if rx(r"(?:v[mt]|m)\.tiktok\.com|/t/[A-Za-z0-9]").is_match(&url) {
        // kegagalan apa pun di blok ini diabaikan — lanjut dengan URL asli
        if let Ok(r) = client
            .get(&url)
            .header("User-Agent", UA)
            .timeout(Duration::from_secs(15))
            .send()
            .await
        {
            let final_url = r.url().to_string();
            if assert_public_url_sync(&final_url).is_ok() {
                url = final_url; // redirect mendarat di host internal → tolak (pakai asli)
            }
        }
    }

    let id = rx(r"/(?:video|photo)/(\d+)")
        .captures(&url)
        .or_else(|| rx(r"[?&]item_id=(\d+)").captures(&url))
        .and_then(|m| m.get(1).map(|c| c.as_str().to_string()))
        .ok_or_else(|| anyhow!("Tidak menemukan ID video TikTok di URL tersebut."))?;

    // Jalur utama: API mobile (rotasi host); Cadangan: tikwm.
    let aw_res = fetch_tiktok_aweme(client, &id).await;
    let aweme_err = match &aw_res {
        Ok(_) => String::new(),
        Err(e) => e.to_string(),
    };
    let aw = aw_res.ok();

    let mut desc = String::new();
    let mut author = String::new();
    let mut items: Vec<GrabOption> = Vec::new();

    if let Some(a) = &aw {
        desc = clean_name(a.get("desc").and_then(serde_json::Value::as_str).unwrap_or(""));
        desc = if desc.is_empty() {
            format!("tiktok-{id}")
        } else {
            desc
        };
        // play_addr adalah tautan MP4 stabil (200 + Range dengan UA apa pun).
        // download_addr dari API ini sering mengembalikan 403/503 — tidak ditawarkan.
        let pa = a
            .get("video")
            .and_then(|v| v.get("play_addr"))
            .and_then(|p| p.get("url_list"))
            .and_then(serde_json::Value::as_array)
            .and_then(|l| l.first())
            .and_then(serde_json::Value::as_str);
        if let Some(pa) = pa {
            let size = a
                .get("video")
                .and_then(|v| v.get("play_addr"))
                .and_then(|p| p.get("data_size"))
                .and_then(serde_json::Value::as_u64);
            let mut label = "MP4 · video+audio".to_string();
            if let Some(sz) = size {
                label.push_str(&format!(" · {}", format_size(sz)));
            }
            items.push(GrabOption {
                url: pa.to_string(),
                filename: format!("{desc}.mp4"),
                label,
                ext: "mp4".into(),
                mime: Some("video/mp4".into()),
                size_bytes: size,
                kind: "video+audio",
            });
        }
        // Postingan foto
        if let Some(imgs) = a
            .get("image_post_info")
            .and_then(|i| i.get("images"))
            .and_then(serde_json::Value::as_array)
        {
            for (i, im) in imgs.iter().enumerate() {
                let Some(u) = im
                    .get("display_image")
                    .and_then(|d| d.get("url_list"))
                    .and_then(serde_json::Value::as_array)
                    .and_then(|l| l.first())
                    .and_then(serde_json::Value::as_str)
                else {
                    continue;
                };
                items.push(GrabOption {
                    url: u.to_string(),
                    filename: format!("{desc}-{}.jpg", i + 1),
                    label: if imgs.len() > 1 {
                        format!("JPG · foto {}", i + 1)
                    } else {
                        "JPG · foto".into()
                    },
                    ext: "jpg".into(),
                    mime: Some("image/jpeg".into()),
                    size_bytes: None,
                    kind: "file",
                });
            }
        }
        // Musik latar
        let mu = a
            .get("music")
            .and_then(|m| m.get("play_url"))
            .and_then(|p| p.get("url_list"))
            .and_then(serde_json::Value::as_array)
            .and_then(|l| l.first())
            .and_then(serde_json::Value::as_str);
        if let Some(mu) = mu {
            items.push(GrabOption {
                url: mu.to_string(),
                filename: format!("{desc} (musik).mp3"),
                label: "Audio · musik latar".into(),
                ext: "mp3".into(),
                mime: None,
                size_bytes: None,
                kind: "audio",
            });
        }
        author = [
            a.get("author").and_then(|x| x.get("nickname")).and_then(serde_json::Value::as_str),
            a.get("author").and_then(|x| x.get("unique_id")).and_then(serde_json::Value::as_str),
        ]
        .into_iter()
        .flatten()
        .find(|s| !s.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_string();
    }

    if aw.is_none() || items.is_empty() {
        // jalur utama gagal, ATAU sukses tapi tanpa media → coba cadangan tikwm
        let Some((d2, a2, it2)) = fetch_tiktok_via_tikwm(client, &url).await else {
            let why = if rx(r"429").is_match(&aweme_err) {
                "API TikTok membatasi permintaan dari IP ini (429). Coba lagi satu-dua menit lagi."
                    .to_string()
            } else if aweme_err.is_empty() {
                "semua sumber gagal.".to_string()
            } else {
                aweme_err
            };
            bail!(
                "Gagal membaca video TikTok: {why} \
                 Video mungkin juga sudah dihapus atau privat."
            );
        };
        desc = d2;
        author = a2;
        items = it2;
    }

    if items.is_empty() {
        bail!("Tidak ada media yang bisa diunduh dari TikTok ini.");
    }

    Ok(GrabResult {
        source: "tiktok",
        title: Some(if author.is_empty() {
            desc
        } else {
            format!("{author} — {desc}")
        }),
        page_url: page_url.to_string(),
        items: items.into_iter().take(12).collect(),
        notes: Vec::new(),
    })
}

/* ------------------------------------------------------------------ */
/* Halaman HTML generik                                                */
/* ------------------------------------------------------------------ */

async fn fetch_html(client: &Client, page_url: &str) -> Result<String> {
    let res = client
        .get(page_url)
        .header("User-Agent", UA)
        .header("Accept", "text/html,*/*")
        .timeout(Duration::from_secs(15))
        .send()
        .await?;
    // redirect otomatis bisa mendarat di host internal — validasi URL akhir
    assert_public_url_sync(res.url().as_str())?;
    if !res.status().is_success() {
        let status = res.status();
        let reason = status.canonical_reason().unwrap_or("");
        bail!("Halaman merespons {status} {reason}");
    }
    let ct = res
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let len = res
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    if !ct.contains("html") && len > 3_000_000 {
        bail!("Berkas terlalu besar untuk diproses sebagai halaman.");
    }
    let final_url = res.url().to_string();
    let buf = res.bytes().await?;
    let cut = buf.len().min(3_000_000);
    let text = String::from_utf8_lossy(&buf[..cut]).into_owned();
    if !ct.contains("html") && !rx(r"<html|<!doctype").is_match(&text[..text.len().min(1000)]) {
        // Bukan HTML — mungkin langsung berkas biner; biarkan pemanggil memutuskan.
        if !is_media_ext(&ext_from_url(&final_url)) {
            bail!("URL bukan halaman HTML dan bukan berkas media langsung.");
        }
    }
    Ok(text)
}

struct Scanned {
    urls: Vec<String>,
    title: Option<String>,
    found_stream_manifest: bool,
}

fn scan_html_media(html: &str, page_url: &str) -> Scanned {
    let mut urls: Vec<String> = Vec::new();
    let mut push = |raw: &str| {
        let u = resolve_url(&decode_entities(raw.trim()), page_url);
        if rx(r"^https?://").is_match(&u) {
            urls.push(u);
        }
    };

    // 1) Meta OpenGraph / Twitter player stream (urutan atribut bebas)
    let re_meta = rx(r"<meta\b[^>]*>");
    let re_is_media = rx(
        r#"(?:property|name)=["'](?:og:video(?:[:_](?:url|secure_url))?|twitter:player:stream)["']"#,
    );
    let re_content = rx(r#"content=["']([^"']+)["']"#);
    for m in re_meta.find_iter(html) {
        let tag = m.as_str();
        if !re_is_media.is_match(tag) {
            continue;
        }
        if let Some(c) = re_content.captures(tag) {
            push(&c[1]);
        }
    }

    // 2) Tag video/audio/source
    for m in rx(r#"<(?:video|audio|source)[^>]+src=["']([^"']+)["']"#)
        .captures_iter(html)
    {
        push(&m[1]);
    }

    // 3) JSON-LD VideoObject contentUrl
    for m in rx(
        r#""contentUrl"\s*:\s*"([^"]+\.(?:mp4|webm|m4v|m4a|mp3|mov|ogg)[^"]*)""#,
    )
    .captures_iter(html)
    {
        push(&decode_json_string(&m[1]));
    }

    // 4) Pemindaian tautan media langsung di skrip/atribut
    for m in rx(
        r#"https?://[^"'\\\s<>)]+?\.(?:mp4|m4v|webm|mkv|mov|m4a|mp3|ogg|opus|flac|wav|ts)(?:\?[^"'\\\s<>)]*)?"#,
    )
    .find_iter(html)
    {
        push(m.as_str());
    }

    // Manifest HLS/DASH: deteksi untuk catatan (engine belum mendukung)
    let found_stream_manifest = rx(r"\.m3u8|\.mpd").is_match(html);

    // Judul halaman
    let title = rx(
        r#"<meta[^>]+property=["']og:title["'][^>]*content=["']([^"']+)["']"#,
    )
    .captures(html)
    .map(|m| clean_name(&decode_entities(&m[1])))
    .or_else(|| {
        rx(r"<title[^>]*>([^<]+)</title>")
            .captures(html)
            .map(|m| clean_name(&decode_entities(&m[1])))
    })
    .filter(|t| !t.is_empty());

    // Dedupe, pertahankan urutan kemunculan
    let mut seen: Vec<String> = Vec::new();
    let mut unique: Vec<String> = Vec::new();
    for u in urls {
        if seen.contains(&u) {
            continue;
        }
        seen.push(u.clone());
        unique.push(u);
    }
    Scanned {
        urls: unique,
        title,
        found_stream_manifest,
    }
}

async fn grab_html(client: &Client, page_url: &str) -> Result<GrabResult> {
    let html = fetch_html(client, page_url).await?;
    let scanned = scan_html_media(&html, page_url);
    let mut notes: Vec<String> = Vec::new();
    if scanned.urls.is_empty() {
        bail!(
            "Tidak ditemukan tautan video/audio di halaman ini. Situs yang menyematkan video via \
             player terkunci (HLS terenkripsi) belum didukung."
        );
    }
    if scanned.found_stream_manifest {
        notes.push(
            "Halaman memuat manifest HLS/DASH (.m3u8/.mpd) — streaming terenkripsi belum bisa diunduh engine."
                .into(),
        );
    }

    let mut items: Vec<GrabOption> = Vec::new();
    for u in scanned.urls.iter().take(8) {
        // tautan hasil scan halaman bisa mengarah ke host internal — lewati,
        // jangan sampai headProbe menyondang layanan LAN/metadata cloud
        if assert_public_url(u, false).await.is_err() {
            continue;
        }
        let ext = ext_from_url(u);
        let probe = head_probe(client, u).await;
        let mime = probe.as_ref().and_then(|(_, m)| m.clone());
        let kind: &'static str = if mime.as_deref().is_some_and(|m| rx(r"audio/").is_match(m))
            || audio_by_ext(&ext)
        {
            "audio"
        } else {
            "video"
        };
        let mime_ext = ext_from_mime(mime.as_deref());
        let final_ext = if !ext.is_empty() {
            ext
        } else if !mime_ext.is_empty() {
            mime_ext
        } else {
            "mp4".to_string()
        };
        let name_from_url = clean_name(&safe_decode(&last_path_segment(u)));
        let filename = if rx(r"\.[a-z0-9]{1,5}$").is_match(&name_from_url) {
            name_from_url
        } else {
            let base = if name_from_url.is_empty() {
                scanned.title.clone().unwrap_or_else(|| "media".into())
            } else {
                name_from_url
            };
            format!("{base}.{final_ext}")
        };
        let mut label = format!(
            "{} · {}",
            final_ext.to_uppercase(),
            if kind == "audio" { "audio" } else { "video" }
        );
        if let Some((Some(sz), _)) = probe.as_ref().map(|(s, _)| (s.as_ref(), &())) {
            label.push_str(&format!(" · {}", format_size(*sz)));
        }
        items.push(GrabOption {
            url: u.clone(),
            filename,
            label,
            ext: final_ext,
            mime,
            size_bytes: probe.as_ref().and_then(|(s, _)| *s),
            kind,
        });
    }
    Ok(GrabResult {
        source: "html",
        title: scanned.title,
        page_url: page_url.to_string(),
        items,
        notes,
    })
}

/* ------------------------------------------------------------------ */
/* Titik masuk                                                         */
/* ------------------------------------------------------------------ */

/// Deteksi media dari sebuah URL — padanan grabMedia() versi TS.
pub async fn grab_media(raw_url: &str) -> Result<GrabResult> {
    let url = raw_url.trim();
    if !rx(r"^https?://").is_match(url) {
        bail!("URL harus diawali http:// atau https://");
    }
    assert_public_url(url, false).await?;

    let client = Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .build()?;

    // 1) URL file media langsung — tanpa perlu memproses halaman.
    let direct_ext = ext_from_url(url);
    if !direct_ext.is_empty() {
        let probe = head_probe(&client, url).await;
        let mime = probe.as_ref().and_then(|(_, m)| m.clone());
        let kind: &'static str = if mime.as_deref().is_some_and(|m| rx(r"audio/").is_match(m))
            || audio_by_ext(&direct_ext)
        {
            "audio"
        } else {
            "video"
        };
        let mut label = format!(
            "{} · {}",
            direct_ext.to_uppercase(),
            if kind == "audio" { "audio" } else { "video" }
        );
        label.push_str(&match probe.as_ref().and_then(|(s, _)| *s) {
            Some(sz) => format!(" · {}", format_size(sz)),
            None => " · siap unduh".to_string(),
        });
        return Ok(GrabResult {
            source: "direct",
            title: None,
            page_url: url.to_string(),
            items: vec![GrabOption {
                url: url.to_string(),
                filename: safe_decode(&last_path_segment(url)),
                label,
                ext: direct_ext,
                mime,
                size_bytes: probe.as_ref().and_then(|(s, _)| *s),
                kind,
            }],
            notes: Vec::new(),
        });
    }

    // 2) YouTube memakai parser khusus (ytdl-core di versi TS).
    if is_youtube_url(url) {
        bail!(
            "Pipeline YouTube (parser player + decipher) belum diport ke engine v2. \
             Sementara: gunakan KilatDM desktop v1.1 untuk YouTube, atau tempel tautan file langsung. \
             Roadmap: v2.2."
        );
    }

    // 3) X/Twitter memakai syndication CDN.
    if is_twitter_url(url) {
        return grab_twitter(&client, url).await;
    }

    // 3b) TikTok memakai API mobile.
    if is_tiktok_url(url) {
        return grab_tiktok(&client, url).await;
    }

    // 4) Halaman HTML umum.
    grab_html(&client, url).await
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/* ------------------------------------------------------------------ */
/* Uji                                                                 */
/* ------------------------------------------------------------------ */

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tweet_token_mengikuti_react_tweet() {
        // Algoritma: ((id/1e15)*PI) dalam basis 36, buang '0' dan '.'.
        // Versi JS (toString(36)) memakai representasi terpendek yang round-trip;
        // ekspansi kita sedikit lebih panjang namun bernilai sama — API syndication
        // menerima keduanya (diverifikasi langsung ke CDN, HTTP 200, Des 2025).
        assert_eq!(tweet_token("2004538826954334264"), "4uxgdoui3f9rv4");
        assert_eq!(tweet_token("1770542896986696006"), "4aibomkviae9dh9i");
        assert_eq!(tweet_token("1585990779705155585"), "3uejbxfv6em8vj29");
        // tidak mengandung '0' maupun '.'
        for id in ["1", "999", "2004538826954334264"] {
            let t = tweet_token(id);
            assert!(!t.contains('0') && !t.contains('.'));
        }
    }

    #[test]
    fn test_ext_from_url() {
    assert_eq!(ext_from_url("https://x/y/video.mp4?st=1&e=2"), "mp4");
    assert_eq!(ext_from_url("https://x/y/SONG.MP3"), "mp3");
    assert_eq!(ext_from_url("https://x/y/CLIP.WebM"), "webm");
    assert_eq!(ext_from_url("https://x/y/page.php?file=mp4"), "");
        assert_eq!(ext_from_url("https://x/y/archive.zip"), "");
        assert_eq!(ext_from_url("https://x/y/"), "");
    }

    #[test]
    fn test_ext_from_mime() {
        assert_eq!(ext_from_mime(Some("video/mp4")), "mp4");
        assert_eq!(ext_from_mime(Some("video/x-matroska")), "mkv");
        assert_eq!(ext_from_mime(Some("video/quicktime")), "mov");
        assert_eq!(ext_from_mime(Some("audio/x-m4a")), "m4a");
        assert_eq!(ext_from_mime(Some("application/x-mpegURL")), "");
        assert_eq!(ext_from_mime(Some("text/html")), "");
        assert_eq!(ext_from_mime(None), "");
    }

    #[test]
    fn test_clean_name() {
        assert_eq!(clean_name("Video Keren https://t.co/abc 1080p"), "Video Keren 1080p");
        assert_eq!(clean_name("s.id/xyz judul"), "judul");
        assert_eq!(clean_name("a/b\\c:d?e"), "a b c d e");
        assert_eq!(clean_name("Judul!..."), "Judul");
        // batas 120 karakter
        let long = "ab".repeat(200);
        assert_eq!(clean_name(&long).chars().count(), 120);
    }

    #[test]
    fn test_format_size() {
        assert_eq!(format_size(512 * 1024), "512 KB");
        assert_eq!(format_size(10 * 1024 * 1024), "10 MB");
        assert_eq!(format_size(10 * 1024 * 1024 + 500_000), "10.5 MB");
        assert_eq!(format_size(2 * 1024 * 1024 * 1024), "2 GB");
        assert_eq!(format_size(1_500_000_000), "1.4 GB");
        assert_eq!(format_size(999_999), "977 KB");
    }

    #[test]
    fn test_scan_html_media() {
        let html = r#"
        <html><head>
        <meta property="og:title" content="Halaman Video <Keren>">
        <meta name="twitter:player:stream" content="https://cdn.example/stream.mp4">
        <meta property="og:video:secure_url" content="/relatif/file.webm">
        </head><body>
        <video src="https://cdn.example/utama.mp4" controls></video>
        <audio><source src="lagu.mp3"></audio>
        <script>var u = "https://cdn.example/klip.m4v?token=x";</script>
        <script type="application/ld+json">{"contentUrl":"https://cdn.example/ld.mov"}</script>
        <a href="https://other.example/embed.m3u8">hls</a>
        </body></html>"#;
        let s = scan_html_media(html, "https://example.com/halaman");
        assert!(s.found_stream_manifest);
        assert_eq!(s.title.as_deref(), Some("Halaman Video Keren"));
        // og:video twitter:player:stream, og:video:secure_url (relatif), video src,
        // source src, tautan di skrip, JSON-LD — urutan kemunculan, tanpa duplikat
        assert_eq!(s.urls[0], "https://cdn.example/stream.mp4");
        assert_eq!(s.urls[1], "https://example.com/relatif/file.webm");
        assert_eq!(s.urls[2], "https://cdn.example/utama.mp4");
        assert!(s.urls.iter().any(|u| u.ends_with("lagu.mp3")));
        assert!(s.urls.iter().any(|u| u.ends_with("klip.m4v?token=x")));
        assert!(s.urls.iter().any(|u| u.ends_with("ld.mov")));
        let uniq: std::collections::BTreeSet<&str> =
            s.urls.iter().map(|u| u.as_str()).collect();
        assert_eq!(uniq.len(), s.urls.len(), "tidak boleh ada duplikat");
    }

    #[test]
    fn test_parse_vmap() {
        let xml = r#"<VAST><Ad><tw:videoVariant url="https%3A%2F%2Fvideo.twimg.com%2F1.mp4" content_type="video/mp4" bit_rate="632000"/><tw:videoVariant url="https://video.twimg.com/2.mp4" content_type="video/mp4"/></Ad></VAST>"#;
        let v = parse_vmap(xml);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].0, "https://video.twimg.com/1.mp4");
        assert_eq!(v[0].2, Some(632000));
        // fallback CDATA
        let xml2 = r#"<MediaFile><![CDATA[https://video.twimg.com/hi.mp4?tag=12]]></MediaFile>"#;
        let v2 = parse_vmap(xml2);
        assert_eq!(v2.len(), 1);
        assert_eq!(v2[0].1, "video/mp4");
    }

    #[test]
    fn test_decode_json_string() {
        assert_eq!(
            decode_json_string(r"a\u0020b"),
            "a b"
        );
        assert_eq!(decode_json_string("polos"), "polos");
    }

    #[test]
    fn test_deteksi_situs() {
        assert!(is_youtube_url("https://www.youtube.com/watch?v=x"));
        assert!(is_youtube_url("https://youtu.be/x"));
        assert!(is_youtube_url("https://music.youtube.com/watch?v=x"));
        assert!(!is_youtube_url("https://notyoutube.com/watch?v=x"));
        assert!(is_twitter_url("https://x.com/user/status/1234567890"));
        assert!(is_twitter_url("https://twitter.com/u/statuses/12"));
        assert!(!is_twitter_url("https://x.com/user"));
        assert!(is_tiktok_url("https://www.tiktok.com/@u/video/123"));
        assert!(is_tiktok_url("https://vm.tiktok.com/ZMabc/"));
        assert!(!is_tiktok_url("https://tiktok-viewer.example/123"));
    }

    #[tokio::test]
    async fn test_grab_media_menolak_url_internal() {
        let e = grab_media("http://127.0.0.1/x.mp4").await.unwrap_err();
        assert!(e.to_string().contains("internal") || e.to_string().contains("http"));
        let e = grab_media("http://169.254.169.254/latest/meta-data/")
            .await
            .unwrap_err();
        assert!(e.to_string().contains("internal"));
        let e = grab_media("ftp://contoh.example/file.mp4").await.unwrap_err();
        assert!(e.to_string().contains("http://"));
    }

    #[tokio::test]
    async fn test_grab_media_youtube_ditolak_dengan_pesan_jelas() {
        let e = grab_media("https://www.youtube.com/watch?v=abc").await.unwrap_err();
        assert!(e.to_string().contains("Pipeline YouTube"));
    }

    /// Uji live (butuh jaringan, dilewati CI): jalankan dengan
    /// `cargo test --lib grabber -- --ignored`.
    #[tokio::test]
    #[ignore = "butuh jaringan"]
    async fn live_twitter_syndication() {
        // tweet NASA berisi 4 varian video (jalur video.variants) — terverifikasi hidup
        let r = grab_media("https://x.com/NASA/status/929685693613215745")
            .await
            .expect("grab twitter (video.variants) harus berhasil");
        assert_eq!(r.source, "twitter");
        assert!(!r.items.is_empty(), "harus ada opsi unduhan");
        println!("variants items: {:#?}", r.items.iter().map(|i| &i.label).collect::<Vec<_>>());
        // tweet kartu broadcast (mis. SpaceX Flight 15) memang tak punya MP4 —
        // perilaku sama seperti versi TS: tidak ada opsi, bukan error jaringan.
    }
}


