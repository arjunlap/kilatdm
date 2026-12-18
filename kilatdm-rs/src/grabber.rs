//! Grabber media — port `lib/grabber.ts` v1 dengan kontrak JSON identik:
//! `POST /api/grab {url}` → `{source, title?, pageUrl, items[], notes[]}`.
//! Sumber didukung:
//!  1. URL file media langsung (tanpa memproses halaman)
//!  2. YouTube — via **yt-dlp eksternal** (pengganti @distube/ytdl-core;
//!     versi desktop akan membundel binernya)
//!  3. X/Twitter — syndication CDN (token ala react-tweet) + manifest .vmap,
//!     cadangan API fxtwitter — tanpa kredensial
//!  4. TikTok — API mobile aweme (rotasi host) + cadangan tikwm
//!  5. Halaman HTML umum — og:video, twitter:player:stream, tag
//!     video/audio/source, JSON-LD contentUrl, pemindaian tautan media
//! Semua pengambilan halaman melewati penahan SSRF dua lapis (`ssrf.rs`).

use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use std::sync::LazyLock;
use std::time::Duration;

use crate::ssrf;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0 Safari/537.36";
const TT_API_UA: &str = "TikTok 30.9.4 rv:300904 (Mobile; Android 9; ASUS_Z01QD)";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrabOption {
    /// URL media siap unduh
    pub url: String,
    /// Nama file saran (sudah bersih, tanpa ekstensi ganda)
    pub filename: String,
    /// Label tampilan, mis. "720p (MP4) · video+audio"
    pub label: String,
    pub ext: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<f64>,
    /// "video+audio" | "video" | "audio" | "file"
    pub kind: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrabResult {
    /// youtube | twitter | tiktok | html | direct
    pub source: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub page_url: String,
    pub items: Vec<GrabOption>,
    pub notes: Vec<String>,
}

const MEDIA_EXTS: &[&str] = &[
    "mp4", "m4v", "webm", "mkv", "mov", "avi", "flv", "ts", "m4a", "mp3",
    "ogg", "opus", "flac", "wav", "aac", "wma",
];

/// Ekstensi halaman web — URL berakhiran ini tetap diperlakukan sebagai
/// halaman untuk di-scrape, bukan berkas unduhan langsung.
const PAGE_EXTS: &[&str] = &[
    "html", "htm", "shtml", "php", "asp", "aspx", "jsp", "do", "action",
    "cgi", "pl", "py", "rb",
];

fn is_media_ext(e: &str) -> bool {
    MEDIA_EXTS.contains(&e.to_lowercase().as_str())
}

/// Ekstensi dari komponen terakhir jalur URL — SEMUA ekstensi berkas dihitung
/// (zip, rar, 7z, exe, apk, dmg, pdf, …), kecuali ekstensi halaman web.
/// Dulu hanya MEDIA_EXTS yang diterima: tautan langsung zip/rar/exe lolos ke
/// jalur "halaman HTML" dan berakhir ditolak — "Berkas terlalu besar untuk
/// diproses sebagai halaman" (laporan pemilik: MediaFire dkk., v2.0.4).
fn ext_from_url(url: &str) -> String {
    let Ok(u) = reqwest::Url::parse(url) else {
        return String::new();
    };
    let path = u.path();
    let name = path.rsplit('/').next().unwrap_or("");
    let Some(dot) = name.rfind('.') else {
        return String::new();
    };
    let ext = name[dot + 1..].to_lowercase();
    let terlihat_berkas = !ext.is_empty()
        && ext.len() <= 8
        && ext.chars().all(|c| c.is_ascii_alphanumeric())
        && !PAGE_EXTS.contains(&ext.as_str());
    if terlihat_berkas {
        ext
    } else {
        String::new()
    }
}

fn ext_from_mime(mime: &str) -> String {
    static RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)(?:video|audio)/(?:x-)?([a-z0-9]+)").unwrap());
    let Some(m) = RE.captures(mime) else {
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

static RE_LINK1: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?i)\b(?:https?://|www\.)\S+").unwrap());
static RE_LINK2: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?i)\b[a-z0-9-]+\.(?:t\.co|co|com|net|org|id|gg|ly|be|to)/\S*").unwrap());
static RE_BADCHARS: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r#"[/\\:*?"<>|\r\n\t]+"#).unwrap());
static RE_TRAIL: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?i)[.!,\-:;]+\s*$").unwrap());

/// Bersihkan judul/deskripsi menjadi nama berkas yang rapi (port cleanName).
pub fn clean_name(raw: &str) -> String {
    let mut s = RE_LINK1.replace_all(raw, " ").into_owned();
    s = RE_LINK2.replace_all(&s, " ").into_owned();
    s = RE_BADCHARS.replace_all(&s, " ").into_owned();
    let mut s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s = s.trim().to_string();
    let s = RE_TRAIL.replace(&s, "").into_owned();
    s.chars().take(120).collect()
}

fn decode_entities(s: &str) -> String {
    // &amp; didekode terakhir agar &amp;lt; tidak dobel-didekode
    let mut t = s
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    static RE_HEX: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)&#x2F;").unwrap());
    t = RE_HEX.replace_all(&t, "/").into_owned();
    t.replace("&amp;", "&")
}

/// decodeURIComponent yang aman: %-encoding rusak tidak melempar error.
fn safe_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (
                (b[i + 1] as char).to_digit(16),
                (b[i + 2] as char).to_digit(16),
            ) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn resolve_url(u: &str, base: &str) -> String {
    let Ok(b) = reqwest::Url::parse(base) else {
        return u.to_string();
    };
    match b.join(u) {
        Ok(j) => j.to_string(),
        Err(_) => u.to_string(),
    }
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").chars().take(70).collect()
}

fn format_size(n: f64) -> String {
    if n >= 1024.0 * 1024.0 * 1024.0 {
        format!("{} GB", trim_num(n / 1024.0 / 1024.0 / 1024.0, 2))
    } else if n >= 1024.0 * 1024.0 {
        format!("{} MB", trim_num(n / 1024.0 / 1024.0, 1))
    } else {
        format!("{} KB", (n / 1024.0).round())
    }
}

/// toFixed lalu buang nol akhir (meniru replace(/\.?0+$/,'') versi TS).
fn trim_num(v: f64, digits: usize) -> String {
    let s = format!("{v:.digits$}");
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s.is_empty() || s == "-" {
        "0".to_string()
    } else {
        s
    }
}

fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent(UA)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        // redirect manual di tingkat policy: setiap hop diperiksa lapis 1
        // SSRF (host/IP literal internal) — tanpa ini, URL publik yang
        // me-redirect ke localhost/LAN akan di-fetch sebelum dicek.
        .redirect(reqwest::redirect::Policy::custom(|att| {
            if att.previous().len() >= 5 {
                return att.error("terlalu banyak redirect");
            }
            match crate::ssrf::assert_public_url_sync(att.url().as_str()) {
                Ok(()) => att.follow(),
                Err(_) => att.error("redirect menuju host internal — ditolak (SSRF)"),
            }
        }))
        .build()?)
}

async fn allowed(u: &str, allow_private: bool) -> bool {
    ssrf::assert_public_url(u, allow_private).await.is_ok()
}

async fn head_probe(
    cli: &reqwest::Client,
    url: &str,
) -> Option<(Option<f64>, Option<String>)> {
    let res = cli
        .head(url)
        .header(reqwest::header::REFERER, url)
        .timeout(Duration::from_secs(6))
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let len = res
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<f64>().ok());
    let mime = res
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    Some((len, mime))
}

/* ------------------------------------------------------------------ */
/* Klasifikasi URL                                                     */
/* ------------------------------------------------------------------ */

pub fn is_youtube_url(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else {
        return false;
    };
    let Some(mut h) = u.host_str().map(|s| s.to_lowercase()) else {
        return false;
    };
    h = h.trim_start_matches("www.").to_string();
    h == "youtube.com"
        || h == "youtu.be"
        || h == "youtube-nocookie.com"
        || h.ends_with(".youtube.com")
        || h.ends_with(".youtube-nocookie.com")
}

pub fn is_twitter_url(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else {
        return false;
    };
    let Some(mut h) = u.host_str().map(|s| s.to_lowercase()) else {
        return false;
    };
    h = h.trim_start_matches("www.").to_string();
    (h == "x.com" || h == "twitter.com" || h.ends_with(".x.com") || h.ends_with(".twitter.com"))
        && tweet_id(url).is_some()
}

pub fn is_tiktok_url(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else {
        return false;
    };
    let Some(mut h) = u.host_str().map(|s| s.to_lowercase()) else {
        return false;
    };
    h = h.trim_start_matches("www.").to_string();
    h == "tiktok.com"
        || h == "vm.tiktok.com"
        || h == "vt.tiktok.com"
        || h == "m.tiktok.com"
        || h.ends_with(".tiktok.com")
}

fn tweet_id(url: &str) -> Option<String> {
    static RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"/status(?:es)?/(\d+)").unwrap());
    let u = reqwest::Url::parse(url).ok()?;
    RE.captures(u.path())
        .and_then(|m| m.get(1))
        .map(|m| m.as_str().to_string())
}

/* ------------------------------------------------------------------ */
/* X / Twitter (syndication CDN, tanpa kredensial)                     */
/* ------------------------------------------------------------------ */

/// Token syndication — algoritma yang sama dengan react-tweet:
/// ((Number(id) / 1e15) * Math.PI).toString(36).replace(/(0+|\.)/g, '')
pub fn tweet_token(id: &str) -> String {
    let n: f64 = id.parse().unwrap_or(0.0);
    let v = n / 1e15 * std::f64::consts::PI;
    let s = f64_to_base36(v);
    s.replace('0', "").replace('.', "")
}

/// Meniru Number#toString(36): digit fraksi dihasilkan sampai nilai
/// terpendek yang round-trip (paling hingga 15 digit), seperti JS.
fn f64_to_base36(n: f64) -> String {
    const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if !n.is_finite() {
        return "NaN".into();
    }
    let neg = n < 0.0;
    let n = n.abs();
    let int = n.floor();
    let frac = n - int;
    let int_str = {
        let mut rev = Vec::new();
        let mut i = int as u128;
        if i == 0 {
            rev.push(b'0');
        }
        while i > 0 {
            rev.push(D[(i % 36) as usize]);
            i /= 36;
        }
        rev.reverse();
        String::from_utf8_lossy(&rev).into_owned()
    };
    let mut frac_digits = String::new();
    if frac > 0.0 {
        let mut f = frac;
        for _ in 0..15 {
            f *= 36.0;
            let d = f.floor() as usize;
            frac_digits.push(D[d.min(35)] as char);
            f -= d as f64;
            if f <= 0.0 {
                break;
            }
            // semantik JS: berhenti pada representasi terpendek yang round-trip
            let candidate = format!("{int_str}.{frac_digits}");
            if let Ok(back) = candidate.parse::<f64>() {
                if back.to_bits() == n.to_bits() {
                    break;
                }
            }
        }
    }
    let s = if frac_digits.is_empty() {
        int_str
    } else {
        format!("{int_str}.{frac_digits}")
    };
    if neg {
        format!("-{s}")
    } else {
        s
    }
}

/// Ambil varian MP4 dari manifest .vmap Twitter (URL di dalam tag ter-encode).
pub fn parse_vmap(xml: &str) -> Vec<(String, String, Option<f64>)> {
    static RE_TAG: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)<tw:videoVariant\b([^>]*?)/?>").unwrap());
    static RE_URL: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"(?i)url="([^"]+)""#).unwrap());
    static RE_CT: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"(?i)content_type="([^"]+)""#).unwrap());
    static RE_BR: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"(?i)bit_rate="(\d+)""#).unwrap());
    static RE_CD: LazyLock<regex::Regex> =
        LazyLock::new(|| {
            regex::Regex::new(r#"(?i)CDATA\[\s*(https://video\.twimg\.com/[^\]]+\.mp4[^\]]*)\s*\]\]"#)
                .unwrap()
        });

    let mut out = Vec::new();
    for m in RE_TAG.captures_iter(xml) {
        let a = m.get(1).map(|x| x.as_str()).unwrap_or("");
        let Some(um) = RE_URL.captures(a) else { continue };
        let url = safe_decode(&um[1]);
        let ct = RE_CT
            .captures(a)
            .and_then(|c| c.get(1))
            .map(|c| c.as_str().to_string())
            .unwrap_or_default();
        let br = RE_BR
            .captures(a)
            .and_then(|c| c.get(1))
            .and_then(|c| c.as_str().parse::<f64>().ok());
        out.push((url, ct, br));
    }
    if out.is_empty() {
        for m in RE_CD.captures_iter(xml) {
            out.push((m[1].trim().to_string(), "video/mp4".into(), None));
        }
    }
    out
}

async fn fetch_via_fxtwitter(cli: &reqwest::Client, id: &str) -> Vec<GrabOption> {
    let Ok(res) = cli
        .get(format!("https://api.fxtwitter.com/status/{id}"))
        .header(reqwest::header::ACCEPT, "application/json")
        .timeout(Duration::from_secs(15))
        .send()
        .await
    else {
        return Vec::new();
    };
    if !res.status().is_success() {
        return Vec::new();
    }
    let Ok(j) = res.text().await else { return Vec::new() };
    let Ok(j) = serde_json::from_str::<serde_json::Value>(&j) else {
        return Vec::new();
    };
    let t = &j["tweet"];
    if t.is_null() {
        return Vec::new();
    }
    let text = clean_name(&first_line(t["text"].as_str().unwrap_or("")));
    let text = if text.is_empty() {
        format!("tweet-{id}")
    } else {
        text
    };
    let mut out = Vec::new();
    if let Some(vids) = t["media"]["videos"].as_array() {
        for v in vids {
            let Some(url) = v["url"].as_str() else { continue };
            if !url.to_lowercase().contains(".mp4") {
                continue;
            }
            let size = v["size"].as_f64();
            out.push(GrabOption {
                url: url.to_string(),
                filename: format!("{text}.mp4"),
                label: format!(
                    "MP4 · video+audio{}",
                    size.map(|s| format!(" · {}", format_size(s))).unwrap_or_default()
                ),
                ext: "mp4".into(),
                mime: Some("video/mp4".into()),
                size_bytes: size,
                kind: "video+audio",
            });
        }
    }
    if let Some(imgs) = t["media"]["photos"].as_array() {
        let n = imgs.len();
        for (i, p) in imgs.iter().enumerate() {
            let Some(url) = p["url"].as_str() else { continue };
            out.push(GrabOption {
                url: url.to_string(),
                filename: if n > 1 {
                    format!("{text}-{}.jpg", i + 1)
                } else {
                    format!("{text}.jpg")
                },
                label: if n > 1 {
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

async fn grab_twitter(cli: &reqwest::Client, page_url: &str) -> Result<GrabResult> {
    let Some(id) = tweet_id(page_url) else {
        bail!("Tidak menemukan ID status di URL X/Twitter.");
    };

    let token = tweet_token(&id);
    let api = format!(
        "https://cdn.syndication.twimg.com/tweet-result?id={id}&lang=id&token={token}"
    );
    let mut je: Option<serde_json::Value> = None;
    let mut synd_err = String::new();
    match cli
        .get(&api)
        .timeout(Duration::from_secs(15))
        .send()
        .await
    {
        Ok(res) => {
            let st = res.status();
            if st == reqwest::StatusCode::NOT_FOUND {
                bail!("Tweet tidak ditemukan, dihapus, atau akunnya privat.");
            }
            if !st.is_success() {
                synd_err = format!("Layanan syndication X merespons {st}");
            } else if let Ok(body) = res.text().await {
                if let Ok(v) = serde_json::from_str(&body) {
                    je = Some(v);
                }
            }
        }
        Err(e) => synd_err = format!("koneksi gagal: {e}"),
    }

    if je.is_none() {
        let fx = fetch_via_fxtwitter(cli, &id).await;
        if fx.is_empty() {
            bail!("Gagal membaca tweet: {}", if synd_err.is_empty() { "tidak ada media" } else { &synd_err });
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

    let author = je["user"]["name"].as_str().unwrap_or("").trim().to_string();
    let text = clean_name(&first_line(je["text"].as_str().unwrap_or("")));
    let text = if text.is_empty() {
        format!("tweet-{id}")
    } else {
        text
    };
    let mut notes = Vec::new();
    let mut items: Vec<GrabOption> = Vec::new();

    // Sumber A: video.variants (bila X mengembalikannya)
    let mut sources: Vec<(String, Option<f64>, usize)> = Vec::new(); // url, bitrate, height
    let mut saw_hls = false;
    if let Some(variants) = je["video"]["variants"].as_array() {
        for v in variants {
            let vtype = v["type"].as_str().unwrap_or("");
            if vtype.to_lowercase().contains("mpegurl") {
                saw_hls = true;
            }
            let Some(src) = v["src"].as_str() else { continue };
            if !vtype.to_lowercase().contains("mp4") {
                continue;
            }
            let h = variant_height(src);
            sources.push((src.to_string(), v["bitrate"].as_f64(), h));
        }
    }

    // Sumber B: manifest .vmap dari kartu tweet (jalur utama syndication)
    if sources.is_empty() {
        let bv = &je["card"]["binding_values"];
        // Syndication mengirim binding_values sebagai ARRAY {key, value}
        // (yt-dlp juga menormalkan bentuk array → map). Pengindeksan ala
        // object selalu Null sehingga jalur .vmap dulu mati diam-diam dan
        // tweet video kartu selalu jatuh ke sumber C.
        let bv_val = |name: &str| -> Option<&str> {
            let entry: Option<&serde_json::Value> = if bv.is_array() {
                bv.as_array().and_then(|arr| {
                    arr.iter()
                        .find(|e| e.get("key").and_then(|k| k.as_str()) == Some(name))
                        .and_then(|e| e.get("value"))
                })
            } else {
                bv.get(name)
            };
            entry
                .and_then(|v| v.get("string_value"))
                .and_then(|s| s.as_str())
        };
        let vmap_url = bv_val("player_stream_url")
            .or(bv_val("cover_player_stream_url"))
            .unwrap_or("");
        if vmap_url.to_lowercase().ends_with(".vmap") {
            if let Ok(res) = cli
                .get(vmap_url)
                .timeout(Duration::from_secs(15))
                .send()
                .await
            {
                if res.status().is_success() {
                    if let Ok(xml) = res.text().await {
                        if xml.to_lowercase().contains("mpegurl") {
                            saw_hls = true;
                        }
                        for (url, ct, br) in parse_vmap(&xml) {
                            let lower = ct.to_lowercase();
                            if !lower.contains("mp4")
                                && !url.to_lowercase().ends_with(".mp4")
                                && !url.to_lowercase().contains(".mp4?")
                            {
                                continue;
                            }
                            let h = variant_height(&url);
                            sources.push((url, br, h));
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

    sources.sort_by(|a, b| b.2.cmp(&a.2));
    for (url, br, h) in &sources {
        let kbps = br.map(|b| format!(" · {} kbps", (b / 1000.0).round() as i64)).unwrap_or_default();
        let hlbl = if *h > 0 { format!("{}p", h) } else { "video".to_string() };
        items.push(GrabOption {
            url: url.clone(),
            filename: format!("{text}.mp4"),
            label: format!("MP4 · {hlbl}{kbps}"),
            ext: "mp4".into(),
            mime: Some("video/mp4".into()),
            size_bytes: None,
            kind: "video+audio",
        });
    }

    // Foto (bila tweet hanya gambar, atau menyertakan gambar)
    if let Some(photos) = je["photos"].as_array() {
        let n = photos.len();
        for (i, p) in photos.iter().enumerate() {
            let Some(url) = p["url"].as_str() else { continue };
            items.push(GrabOption {
                url: url.to_string(),
                filename: if n > 1 {
                    format!("{text}-{}.jpg", i + 1)
                } else {
                    format!("{text}.jpg")
                },
                label: if n > 1 {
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
        items.extend(fetch_via_fxtwitter(cli, &id).await);
    }
    if items.is_empty() {
        bail!("Tweet ini tidak memiliki video atau foto yang bisa diunduh.");
    }

    Ok(GrabResult {
        source: "twitter",
        title: Some(if author.is_empty() {
            text.clone()
        } else {
            format!("{author} — {text}")
        }),
        page_url: page_url.to_string(),
        items: items.into_iter().take(12).collect(),
        notes,
    })
}

fn variant_height(url: &str) -> usize {
    static RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"/vid/(\d+)x(\d+)/").unwrap());
    static RE2: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"/(\d+)x(\d+)/").unwrap());
    let m = RE.captures(url).or_else(|| RE2.captures(url));
    m.and_then(|m| m.get(2))
        .and_then(|h| h.as_str().parse().ok())
        .unwrap_or(0)
}

/* ------------------------------------------------------------------ */
/* TikTok (API mobile tanpa tanda tangan + cadangan tikwm)             */
/* ------------------------------------------------------------------ */

const TT_API_HOSTS: &[&str] = &[
    "api16-normal-c-useast1a.tiktokv.com",
    "api22-normal-c-useast2a.tiktokv.com",
    "api19-normal-c-useast1a.tiktokv.com",
];

async fn fetch_tiktok_aweme(cli: &reqwest::Client, id: &str) -> Result<serde_json::Value> {
    let mut last_err = String::new();
    for host in TT_API_HOSTS {
        let api = format!(
            "https://{host}/aweme/v1/feed/?aweme_id={id}\
             &iid=7318518857994389254&device_id=7318517321748022790\
             &channel=googleplay&app_name=musical_ly&version_code=300904\
             &device_platform=android&device_type=ASUS_Z01QD&os_version=9"
        );
        let res = cli
            .get(&api)
            .header(reqwest::header::USER_AGENT, TT_API_UA)
            .timeout(Duration::from_secs(20))
            .send()
            .await;
        let res = match res {
            Ok(r) => r,
            Err(e) => {
                last_err = format!("{host} → koneksi gagal");
                let _ = e;
                continue;
            }
        };
        if !res.status().is_success() {
            last_err = format!("{host} → {}", res.status());
            continue;
        }
        let body = match res.text().await {
            Ok(b) => b,
            Err(_) => {
                last_err = format!("{host} → body terputus");
                continue;
            }
        };
        let Ok(j) = serde_json::from_str::<serde_json::Value>(&body) else {
            last_err = format!("{host} → respons bukan JSON");
            continue;
        };
        let aw = if !j["aweme_list"][0].is_null() {
            j["aweme_list"][0].clone()
        } else if !j["aweme_detail"].is_null() {
            j["aweme_detail"].clone()
        } else {
            last_err = format!("{host} → respons kosong");
            continue;
        };
        if !aw["video"].is_null() || !aw["image_post_info"].is_null() {
            return Ok(aw);
        }
        last_err = format!("{host} → respons kosong");
    }
    bail!("{}", if last_err.is_empty() { "Semua host API TikTok gagal." } else { &last_err })
}

async fn grab_tiktok(cli: &reqwest::Client, page_url: &str, allow_private: bool) -> Result<GrabResult> {
    // Selesaikan tautan pendek vm./vt./m.tiktok.com / tiktok.com/t/...
    let mut url = page_url.to_string();
    static RE_SHORT: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?:v[mt]|m)\.tiktok\.com|/t/[A-Za-z0-9]").unwrap()
    });
    if RE_SHORT.is_match(&url) {
        if let Ok(r) = cli.get(&url).timeout(Duration::from_secs(15)).send().await {
            let final_url = r.url().to_string();
            if final_url != url && allowed(&final_url, allow_private).await {
                url = final_url;
            }
        }
    }

    static RE_ID: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"/(?:video|photo)/(\d+)").unwrap());
    static RE_ITEM: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"[?&]item_id=(\d+)").unwrap());
    let id = RE_ID
        .captures(&url)
        .and_then(|m| m.get(1))
        .map(|m| m.as_str().to_string())
        .or_else(|| {
            RE_ITEM
                .captures(&url)
                .and_then(|m| m.get(1))
                .map(|m| m.as_str().to_string())
        });
    let Some(id) = id else {
        bail!("Tidak menemukan ID video TikTok di URL tersebut.");
    };

    let mut aw_err = String::new();
    let aw = match fetch_tiktok_aweme(cli, &id).await {
        Ok(v) => Some(v),
        Err(e) => {
            aw_err = e.to_string();
            None
        }
    };

    let mut desc = String::new();
    let mut author = String::new();
    let mut items: Vec<GrabOption> = Vec::new();

    if let Some(aw) = &aw {
        desc = clean_name(aw["desc"].as_str().unwrap_or(""));
        if desc.is_empty() {
            desc = format!("tiktok-{id}");
        }
        // play_addr adalah tautan MP4 stabil; download_addr sering 403/503.
        if let Some(pa) = aw["video"]["play_addr"]["url_list"][0].as_str() {
            let size = aw["video"]["play_addr"]["data_size"].as_f64();
            items.push(GrabOption {
                url: pa.to_string(),
                filename: format!("{desc}.mp4"),
                label: format!(
                    "MP4 · video+audio{}",
                    size.map(|s| format!(" · {}", format_size(s))).unwrap_or_default()
                ),
                ext: "mp4".into(),
                mime: Some("video/mp4".into()),
                size_bytes: size,
                kind: "video+audio",
            });
        }
        if let Some(imgs) = aw["image_post_info"]["images"].as_array() {
            for (i, im) in imgs.iter().enumerate() {
                let Some(u) = im["display_image"]["url_list"][0].as_str() else {
                    continue;
                };
                items.push(GrabOption {
                    url: u.to_string(),
                    filename: format!("{desc}-{}.jpg", i + 1),
                    label: format!("JPG · foto {}", i + 1),
                    ext: "jpg".into(),
                    mime: Some("image/jpeg".into()),
                    size_bytes: None,
                    kind: "file",
                });
            }
        }
        if let Some(mu) = aw["music"]["play_url"]["url_list"][0].as_str() {
            items.push(GrabOption {
                url: mu.to_string(),
                filename: format!("{desc} (musik).mp3"),
                label: "Audio · musik latar".into(),
                ext: "mp3".into(),
                mime: Some("audio/mpeg".into()),
                size_bytes: None,
                kind: "audio",
            });
        }
        author = aw["author"]["nickname"]
            .as_str()
            .or(aw["author"]["unique_id"].as_str())
            .unwrap_or("")
            .trim()
            .to_string();
    }
    if aw.is_none() || items.is_empty() {
        let via = fetch_tiktok_via_tikwm(cli, &url).await;
        if via.is_none() {
            let reason = if aw_err.contains("429") {
                "API TikTok membatasi permintaan dari IP ini (429). Coba lagi satu-dua menit lagi."
                    .to_string()
            } else if aw_err.is_empty() {
                "semua sumber gagal".to_string()
            } else {
                aw_err
            };
            bail!(
                "Gagal membaca video TikTok: {reason}. Video mungkin juga sudah dihapus atau privat."
            );
        }
        let (d, a, its) = via.unwrap();
        desc = d;
        author = a;
        items = its;
    }
    if items.is_empty() {
        bail!("Tidak ada media yang bisa diunduh dari TikTok ini.");
    }

    Ok(GrabResult {
        source: "tiktok",
        title: Some(if author.is_empty() {
            desc.clone()
        } else {
            format!("{author} — {desc}")
        }),
        page_url: page_url.to_string(),
        items: items.into_iter().take(12).collect(),
        notes: Vec::new(),
    })
}

async fn fetch_tiktok_via_tikwm(
    cli: &reqwest::Client,
    page_url: &str,
) -> Option<(String, String, Vec<GrabOption>)> {
    let res = cli
        .get(format!(
            "https://www.tikwm.com/api/?url={}&hd=1",
            urlencode(page_url)
        ))
        .header(reqwest::header::ACCEPT, "application/json")
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let j: serde_json::Value = serde_json::from_str(&res.text().await.ok()?).ok()?;
    if j["code"].as_i64() != Some(0) {
        return None;
    }
    let d = &j["data"];
    if d.is_null() {
        return None;
    }
    let desc = clean_name(d["title"].as_str().unwrap_or(""));
    let desc = if desc.is_empty() { "tiktok".into() } else { desc };
    let author = d["author"]["nickname"]
        .as_str()
        .or(d["author"]["unique_id"].as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let mut items = Vec::new();
    let play = d["hdplay"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or(d["play"].as_str().filter(|s| !s.is_empty()));
    if let Some(play) = play {
        let size = d["hd_size"].as_f64().or(d["size"].as_f64());
        items.push(GrabOption {
            url: absolutize_tikwm(play),
            filename: format!("{desc}.mp4"),
            label: format!(
                "MP4 · video+audio{}",
                size.map(|s| format!(" · {}", format_size(s))).unwrap_or_default()
            ),
            ext: "mp4".into(),
            mime: Some("video/mp4".into()),
            size_bytes: size,
            kind: "video+audio",
        });
    }
    if let Some(imgs) = d["images"].as_array() {
        let n = imgs.len();
        for (i, im) in imgs.iter().enumerate() {
            let u = im.as_str().or(im["url"].as_str());
            let Some(u) = u else { continue };
            items.push(GrabOption {
                url: absolutize_tikwm(u),
                filename: if n > 1 {
                    format!("{desc}-{}.jpg", i + 1)
                } else {
                    format!("{desc}.jpg")
                },
                label: if n > 1 {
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
    if let Some(mu) = d["music"].as_str().filter(|s| !s.is_empty()) {
        items.push(GrabOption {
            url: absolutize_tikwm(mu),
            filename: format!("{desc} (musik).mp3"),
            label: "Audio · musik latar".into(),
            ext: "mp3".into(),
            mime: Some("audio/mpeg".into()),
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

pub(crate) fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/* ------------------------------------------------------------------ */
/* Halaman HTML generik                                                */
/* ------------------------------------------------------------------ */

fn scan_html_media(html: &str, page_url: &str) -> (Vec<String>, Option<String>, bool) {
    let mut urls: Vec<String> = Vec::new();
    let push = |raw: &str, urls: &mut Vec<String>| {
        let u = resolve_url(&decode_entities(raw.trim()), page_url);
        if u.starts_with("http://") || u.starts_with("https://") {
            urls.push(u);
        }
    };

    // 1) Meta og:video / twitter:player:stream
    static RE_META: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"(?i)<meta\b[^>]*>"#).unwrap());
    static RE_PROP: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r#"(?i)(?:property|name)=["'](og:video(?:[:_](?:url|secure_url))?|twitter:player:stream)["']"#,
        )
        .unwrap()
    });
    static RE_CONTENT: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"(?i)content=["']([^"']+)["']"#).unwrap());
    for m in RE_META.find_iter(html) {
        let tag = m.as_str();
        if RE_PROP.is_match(tag) {
            if let Some(c) = RE_CONTENT.captures(tag) {
                push(&c[1], &mut urls);
            }
        }
    }

    // 2) Tag video/audio/source
    static RE_TAG: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"(?is)<(?:video|audio|source)\b[^>]*?\bsrc=["']([^"']+)["']"#).unwrap()
    });
    for m in RE_TAG.captures_iter(html) {
        push(&m[1], &mut urls);
    }

    // 3) JSON-LD VideoObject contentUrl
    static RE_LD: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r#"(?i)"contentUrl"\s*:\s*"([^"]+\.(?:mp4|webm|m4v|m4a|mp3|mov|ogg|zip|rar|7z|exe|apk|pdf|dmg)[^"]*)""#,
        )
        .unwrap()
    });
    for m in RE_LD.captures_iter(html) {
        push(&safe_decode(&m[1]), &mut urls);
    }

    // 4) Pemindaian tautan media + berkas langsung — ekstensi arsip/program/
    //    dokumen ikut dikenali agar halaman semacam MediaFire menyerahkan
    //    tautan langsung zip/rar/exe-nya, bukan cuma video/audio.
    static RE_LINK: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r#"(?i)https?://[^"'\\\s<>)]+?\.(?:mp4|m4v|webm|mkv|mov|avi|wmv|flv|ts|m4a|mp3|ogg|opus|flac|wav|aac|wma|zip|rar|7z|tar|gz|tgz|bz2|xz|zst|iso|cab|exe|msi|msix|dmg|apk|deb|rpm|appimage|pkg|jar|pdf|doc|docx|xls|xlsx|ppt|pptx|epub|csv|txt)(?:\?[^"'\\\s<>)]*)?"#,
        )
        .unwrap()
    });
    for m in RE_LINK.find_iter(html) {
        push(m.as_str(), &mut urls);
    }

    let found_stream_manifest =
        html.to_lowercase().contains(".m3u8") || html.to_lowercase().contains(".mpd");

    // Judul halaman
    static RE_OGT: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"(?i)<meta[^>]+property=["']og:title["'][^>]*content=["']([^"']+)["']"#)
            .unwrap()
    });
    static RE_TT: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)<title[^>]*>([^<]+)</title>").unwrap());
    let title = RE_OGT
        .captures(html)
        .map(|m| clean_name(&decode_entities(&m[1])))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            RE_TT
                .captures(html)
                .map(|m| clean_name(&decode_entities(&m[1])))
                .filter(|s| !s.is_empty())
        });

    // Dedupe, pertahankan urutan kemunculan
    let mut seen = std::collections::HashSet::new();
    urls.retain(|u| seen.insert(u.clone()));
    (urls, title, found_stream_manifest)
}

async fn grab_html(cli: &reqwest::Client, page_url: &str, allow_private: bool) -> Result<GrabResult> {
    let res = cli
        .get(page_url)
        .header(reqwest::header::ACCEPT, "text/html,*/*")
        .send()
        .await?;
    let final_url = res.url().to_string();
    if !allowed(&final_url, allow_private).await {
        bail!("Redirect halaman mendarat di host internal — ditolak (SSRF)");
    }
    if !res.status().is_success() {
        bail!("Halaman merespons {}", res.status());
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
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.0);
    // Respons non-HTML → kemungkinan besar berkas unduhan langsung. Dulu
    // apa pun yang bukan HTML dan >3 MB langsung ditolak ("Berkas terlalu
    // besar untuk diproses sebagai halaman") — tautan langsung zip/rar/exe
    // (MediaFire dkk.) gagal total. Kini: bila mengirim Content-Disposition
    // attachment, ber-ekstensi berkas di URL akhir, atau besar & bukan teks,
    // ditawarkan sebagai unduhan langsung (semua ekstensi didukung).
    if !ct.contains("html") {
        let attachment = res
            .headers()
            .get(reqwest::header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.to_lowercase().contains("attachment"))
            .unwrap_or(false);
        if attachment
            || !ext_from_url(&final_url).is_empty()
            || (len > 3_000_000.0 && !ct.starts_with("text/"))
        {
            return direct_file_grab(cli, &final_url).await;
        }
        if len > 3_000_000.0 {
            bail!("Berkas terlalu besar untuk diproses sebagai halaman.");
        }
    }
    // Baca maksimal ±4 MB — server tanpa Content-Length (chunked) tidak
    // boleh memuat berkas gigabyte ke memori.
    const MAX_HTML_BYTES: usize = 4_000_000;
    let full = {
        use futures_util::StreamExt;
        let mut buf: Vec<u8> = Vec::with_capacity(64 * 1024);
        let mut stream = res.bytes_stream();
        while let Some(c) = stream.next().await {
            let c = c?;
            if buf.len() >= MAX_HTML_BYTES {
                break;
            }
            let take = (MAX_HTML_BYTES - buf.len()).min(c.len());
            buf.extend_from_slice(&c[..take]);
        }
        String::from_utf8_lossy(&buf).into_owned()
    };
    let html: String = full.chars().take(3_000_000).collect();
    if !ct.contains("html") && !html.to_lowercase().contains("<html") && !html.to_lowercase().contains("<!doctype") {
        // Bukan HTML dan tidak terlihat seperti halaman: bila URL ber-
        // ekstensi berkas (mis. .json/.csv kecil) tawarkan unduhan langsung;
        // selain itu benar-benar bukan halaman yang bisa dibaca.
        if !ext_from_url(&final_url).is_empty() {
            return direct_file_grab(cli, &final_url).await;
        }
        bail!("URL bukan halaman HTML dan bukan berkas media langsung.");
    }

    // Basis resolusi URL relatif = URL DOKUMEN akhir (setelah redirect),
    // bukan URL mintaan — halaman via shortener/canonical redirect punya
    // host/skema berbeda; dulu og:video & <video src> relatif mendarat di
    // host lama yang mati.
    let (urls, title, found_manifest) = scan_html_media(&html, &final_url);
    let mut notes = Vec::new();
    if urls.is_empty() {
        bail!(
            "Tidak ditemukan tautan video/audio di halaman ini. Situs yang menyematkan video via \
             player terkunci (HLS terenkripsi) belum didukung."
        );
    }
    if found_manifest {
        notes.push(
            "Halaman memuat manifest HLS/DASH (.m3u8/.mpd) — streaming terenkripsi belum bisa diunduh engine."
                .into(),
        );
    }

    let mut items = Vec::new();
    for u in urls.into_iter().take(8) {
        if !allowed(&u, allow_private).await {
            continue; // tautan scan bisa mengarah ke host internal — lewati
        }
        let ext_raw = ext_from_url(&u);
        let probe = head_probe(cli, &u).await;
        let audio_exts = ["mp3", "m4a", "ogg", "opus", "flac", "wav", "aac", "wma"];
        let probe_mime = probe.as_ref().and_then(|(_, m)| m.clone()).unwrap_or_default();
        let kind: &'static str = if probe_mime.starts_with("audio/")
            || audio_exts.contains(&ext_raw.as_str())
        {
            "audio"
        } else if is_media_ext(&ext_raw) || probe_mime.starts_with("video/") {
            "video"
        } else {
            "file"
        };
        let mime_kind = ext_from_mime(&probe_mime);
        let final_ext = if !ext_raw.is_empty() {
            ext_raw
        } else if !mime_kind.is_empty() {
            mime_kind
        } else if kind == "file" {
            "bin".to_string()
        } else {
            "mp4".to_string()
        };
        let name_from_path = reqwest::Url::parse(&u)
            .ok()
            .and_then(|uu| {
                uu.path()
                    .rsplit('/')
                    .next()
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
            })
            .unwrap_or_else(|| "media".into());
        let name_from_url = clean_name(&safe_decode(&name_from_path));
        // Ada ekstensi hanya bila ada TITIK dan teks sesudahnya ≤5 char.
        // rsplit('.').next() pada nama tanpa titik mengembalikan nama itu
        // sendiri ("abc" → "ekstensi") sehingga nama tanpa ekstensi lolos
        // dan tersimpan tanpa ekstensi di disk.
        let has_ext = name_from_url
            .rfind('.')
            .map(|dot| {
                let e = &name_from_url[dot + 1..];
                !e.is_empty() && e.len() <= 5
            })
            .unwrap_or(false);
        let filename = if has_ext {
            name_from_url
        } else {
            format!(
                "{}.{final_ext}",
                if name_from_url.is_empty() {
                    title.clone().unwrap_or_else(|| "media".into())
                } else {
                    name_from_url
                }
            )
        };
        let size = probe.as_ref().and_then(|(s, _)| *s);
        let size_lbl = size
            .map(|s| format!(" · {}", format_size(s)))
            .unwrap_or_else(|| " · siap unduh".to_string());
        let kind_lbl = match kind {
            "audio" => "audio",
            "video" => "video",
            _ => "berkas",
        };
        items.push(GrabOption {
            url: u,
            filename,
            label: format!("{} · {}{size_lbl}", final_ext.to_uppercase(), kind_lbl),
            ext: final_ext,
            mime: probe.and_then(|(_, m)| m).filter(|m: &String| !m.is_empty()),
            size_bytes: size,
            kind,
        });
    }
    Ok(GrabResult {
        source: "html",
        title,
        page_url: page_url.to_string(),
        items,
        notes,
    })
}

/* ------------------------------------------------------------------ */
/* YouTube — via yt-dlp eksternal                                      */
/* ------------------------------------------------------------------ */

/// Cari biner yt-dlp — resolusi berlapis engine (`KILATDM_YTDLP` → bundel
/// aplikasi → PATH) supaya identik dengan cara shell mengaktifkan bundel.
async fn find_ytdlp() -> Option<std::path::PathBuf> {
    if let Some(p) = crate::ytdlp::resolve_yt_dlp() {
        // pastikan biner benar-benar bisa dijalankan (bukan berkas korup)
        if tokio::process::Command::new(&p)
            .arg("--version")
            .output()
            .await
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return Some(p);
        }
    }
    // cadangan: nama standar di PATH (yt-dlp / youtube-dl warisan)
    for bin in ["yt-dlp", "youtube-dl"] {
        if tokio::process::Command::new(bin)
            .arg("--version")
            .output()
            .await
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return Some(std::path::PathBuf::from(bin));
        }
    }
    None
}

async fn grab_youtube(page_url: &str) -> Result<GrabResult> {
    let Some(bin) = find_ytdlp().await else {
        bail!(
            "yt-dlp tidak terpasang di sistem — deteksi YouTube butuh biner yt-dlp. \
             Pasang dengan 'pip install yt-dlp' atau unduh dari github.com/yt-dlp/yt-dlp; \
             versi desktop KilatDM akan membundelnya otomatis."
        );
    };
    // kill_on_drop(true): bila timeout membatalkan future, proses yt-dlp
    // ikut dihentikan — /api/grab tidak menggantung selamanya.
    let out = tokio::time::timeout(
        Duration::from_secs(90),
        tokio::process::Command::new(bin)
            .args(["-J", "--no-warnings", page_url])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| anyhow!("yt-dlp tidak merespons (>90 detik) — coba lagi nanti"))??;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        let lower = err.to_lowercase();
        if lower.contains("private") || lower.contains("unavailable") || lower.contains("remove")
            || lower.contains("disabled")
        {
            bail!("Video tidak tersedia: privat, dihapus, atau unduhan dinonaktifkan pemilik.");
        }
        if lower.contains("sign in") || lower.contains("bot") || lower.contains("confirm") {
            bail!(
                "YouTube menolak permintaan (verifikasi bot) untuk IP ini. \
                 Coba lagi nanti atau perbarui yt-dlp: pip install -U yt-dlp"
            );
        }
        bail!("Gagal membaca video YouTube: {}", err.chars().take(160).collect::<String>());
    }
    let info: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| anyhow!("Respons yt-dlp tidak bisa dibaca: {e}"))?;

    let title = clean_name(info["title"].as_str().unwrap_or(""));
    let title = if title.is_empty() { "video-youtube".to_string() } else { title };

    let mut prog: Vec<&serde_json::Value> = Vec::new();
    let mut vonly: Vec<&serde_json::Value> = Vec::new();
    let mut aonly: Vec<&serde_json::Value> = Vec::new();
    let mut saw_manifest = false;

    if let Some(formats) = info["formats"].as_array() {
        for f in formats {
            let Some(url) = f["url"].as_str() else { continue };
            if url.is_empty() {
                continue; // format SABR tanpa URL langsung
            }
            let proto = f["protocol"].as_str().unwrap_or("");
            if proto.to_lowercase().contains("m3u8")
                || proto.to_lowercase().contains("dash")
                || f["manifest_url"].as_str().is_some()
            {
                saw_manifest = true;
                continue; // manifest HLS/DASH tak didukung engine
            }
            let has_v = {
                let v = f["vcodec"].as_str().unwrap_or("none");
                !v.is_empty() && v != "none"
            };
            let has_a = {
                let a = f["acodec"].as_str().unwrap_or("none");
                !a.is_empty() && a != "none"
            };
            if has_v && has_a {
                prog.push(f);
            } else if has_v {
                vonly.push(f);
            } else if has_a {
                aonly.push(f);
            }
        }
    }

    let height = |f: &&serde_json::Value| f["height"].as_f64().unwrap_or(0.0);
    let bitrate = |f: &&serde_json::Value| {
        f["abr"].as_f64().unwrap_or(0.0).max(f["tbr"].as_f64().unwrap_or(0.0))
    };
    prog.sort_by(|a, b| height(b).total_cmp(&height(a)));
    vonly.sort_by(|a, b| height(b).total_cmp(&height(a)));
    aonly.sort_by(|a, b| bitrate(b).total_cmp(&bitrate(a)));

    let mut items = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for f in prog.iter().chain(aonly.iter()).chain(vonly.iter()) {
        let itag = f["format_id"].as_str().unwrap_or("");
        if !seen.insert(itag.to_string()) {
            continue;
        }
        let container = f["ext"]
            .as_str()
            .map(|s| s.to_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let mm = f["mimeType"]
                    .as_str()
                    .or(f["mime_type"].as_str())
                    .unwrap_or("");
                let e = ext_from_mime(mm);
                if e.is_empty() { "mp4".to_string() } else { e }
            });
        let has_v = {
            let v = f["vcodec"].as_str().unwrap_or("none");
            !v.is_empty() && v != "none"
        };
        let has_a = {
            let a = f["acodec"].as_str().unwrap_or("none");
            !a.is_empty() && a != "none"
        };
        let kind: &'static str = if has_v && has_a {
            "video+audio"
        } else if has_v {
            "video"
        } else {
            "audio"
        };
        let qlabel = f["format_note"].as_str().unwrap_or("");
        let hlabel = f["height"]
            .as_u64()
            .map(|h| format!("{h}p"))
            .unwrap_or_default();
        let aq = f["audio_quality"]
            .as_str()
            .or(f["audioQuality"].as_str())
            .map(|s| s.replace("AUDIO_QUALITY_", "").to_lowercase())
            .unwrap_or_default();
        let label = if kind == "video+audio" {
            let q = if qlabel.is_empty() {
                if hlabel.is_empty() { "video".to_string() } else { hlabel }
            } else {
                qlabel.to_string()
            };
            format!("{q} {} · video+audio (bersuara)", container.to_uppercase())
        } else if kind == "video" {
            let q = if qlabel.is_empty() {
                if hlabel.is_empty() { "video".to_string() } else { hlabel }
            } else {
                qlabel.to_string()
            };
            format!("{q} {} · video saja (tanpa suara)", container.to_uppercase())
        } else {
            let q = if aq.is_empty() { "audio".to_string() } else { format!("{aq} kbps") };
            format!("{q} {}", container.to_uppercase())
        };
        let size = f["filesize"]
            .as_f64()
            .or(f["filesize_approx"].as_f64());
        items.push(GrabOption {
            url: f["url"].as_str().unwrap_or("").to_string(),
            filename: format!("{title}.{container}"),
            label,
            ext: container,
            mime: f["mimeType"]
                .as_str()
                .or(f["mime_type"].as_str())
                .map(|s| s.to_string()),
            size_bytes: size,
            kind,
        });
        if items.len() >= 18 {
            break;
        }
    }

    if items.is_empty() {
        bail!("Tidak ada format unduhan langsung yang bisa dibaca dari video ini.");
    }
    let mut notes = Vec::new();
    if saw_manifest {
        notes.push("Format streaming HLS/DASH dilewati; hanya unduhan langsung yang ditawarkan.".into());
    }
    if !vonly.is_empty() {
        notes.push(
            "Format \"video saja\" tidak memiliki trek suara (batasan format adaptif YouTube) — pilih opsi berlabel \"video+audio\" agar hasilnya bersuara.".into(),
        );
    }
    if prog.is_empty() && !vonly.is_empty() {
        notes.push(
            "YouTube tidak menyediakan satu pun format gabungan video+audio untuk video ini — resolusi tinggi hanya tersedia sebagai \"video saja\" (tanpa suara); opsi audio tetap bersuara.".into(),
        );
    }
    Ok(GrabResult {
        source: "youtube",
        title: Some(title),
        page_url: page_url.to_string(),
        items,
        notes,
    })
}

/* ------------------------------------------------------------------ */
/* Titik masuk                                                         */
/* ------------------------------------------------------------------ */

/// Susun `GrabResult` unduhan langsung untuk URL berkas — SEMUA ekstensi
/// didukung (video/audio/arsip/program/dokumen: zip, rar, exe, apk, pdf, …).
/// Dipakai jalur URL ber-ekstensi di `grab_media` dan fallback respons
/// non-HTML di `grab_html`. Klasifikasi: audio → "audio", media video →
/// "video", sisanya → "file".
async fn direct_file_grab(cli: &reqwest::Client, url: &str) -> Result<GrabResult> {
    let ext = ext_from_url(url);
    let probe = head_probe(cli, url).await;
    let probe_mime = probe
        .as_ref()
        .and_then(|(_, m)| m.clone())
        .unwrap_or_default();
    let audio_exts = ["mp3", "m4a", "ogg", "opus", "flac", "wav", "aac", "wma"];
    let kind: &'static str = if probe_mime.starts_with("audio/")
        || audio_exts.contains(&ext.as_str())
    {
        "audio"
    } else if is_media_ext(&ext) || probe_mime.starts_with("video/") {
        "video"
    } else {
        "file"
    };
    let name = reqwest::Url::parse(url)
        .ok()
        .and_then(|u| {
            u.path()
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "unduhan".to_string());
    let size = probe.as_ref().and_then(|(s, _)| *s);
    let size_lbl = size
        .map(|s| format!(" · {}", format_size(s)))
        .unwrap_or_else(|| " · siap unduh".to_string());
    let kind_lbl = match kind {
        "audio" => "audio",
        "video" => "video",
        _ => "berkas",
    };
    let ext_lbl = if ext.is_empty() {
        "BERKAS".to_string()
    } else {
        ext.to_uppercase()
    };
    Ok(GrabResult {
        source: "direct",
        title: None,
        page_url: url.to_string(),
        items: vec![GrabOption {
            url: url.to_string(),
            filename: safe_decode(&name),
            label: format!("{ext_lbl} · {kind_lbl}{size_lbl}"),
            ext,
            mime: probe.and_then(|(_, m)| m).filter(|m: &String| !m.is_empty()),
            size_bytes: size,
            kind,
        }],
        notes: Vec::new(),
    })
}

pub async fn grab_media(raw_url: &str, allow_private: bool) -> Result<GrabResult> {
    let url = raw_url.trim();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        bail!("URL harus diawali http:// atau https://");
    }
    ssrf::assert_public_url(url, allow_private).await?;
    let cli = client()?;

    // 1) URL berkas langsung — SEMUA ekstensi (video/audio/arsip/program/
    //    dokumen); tanpa perlu memproses halaman.
    if !ext_from_url(url).is_empty() {
        return direct_file_grab(&cli, url).await;
    }

    // 2) YouTube memakai yt-dlp eksternal.
    if is_youtube_url(url) {
        return grab_youtube(url).await;
    }

    // 3) X/Twitter memakai syndication CDN.
    if is_twitter_url(url) {
        return grab_twitter(&cli, url).await;
    }

    // 3b) TikTok memakai API mobile.
    if is_tiktok_url(url) {
        return grab_tiktok(&cli, url, allow_private).await;
    }

    // 4) Halaman HTML umum.
    grab_html(&cli, url, allow_private).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn klasifikasi_url() {
        assert!(is_youtube_url("https://www.youtube.com/watch?v=abc"));
        assert!(is_youtube_url("https://youtu.be/abc"));
        assert!(is_youtube_url("https://music.youtube.com/watch?v=a"));
        assert!(!is_youtube_url("https://example.com/watch?v=abc"));
        assert!(is_twitter_url("https://x.com/user/status/1528333540233465856"));
        assert!(is_twitter_url("https://twitter.com/u/statuses/123"));
        assert!(!is_twitter_url("https://x.com/user"));
        assert!(is_tiktok_url("https://www.tiktok.com/@u/video/7123"));
        assert!(is_tiktok_url("https://vm.tiktok.com/ZAbcd/"));
        assert!(!is_tiktok_url("https://example.com/video/1"));
    }

    #[test]
    fn ekstensi_dan_mime() {
        assert_eq!(ext_from_url("https://a.b/clip.mp4?x=1"), "mp4");
        assert_eq!(ext_from_url("https://a.b/page.html"), "");
        assert_eq!(ext_from_url("https://a.b/song.MP3"), "mp3");
        // Semua ekstensi berkas diterima; ekstensi halaman web tetap kosong.
        assert_eq!(ext_from_url("https://a.b/arsip.zip"), "zip");
        assert_eq!(ext_from_url("https://a.b/arsip.rar?dl=1"), "rar");
        assert_eq!(ext_from_url("https://a.b/setup.EXE"), "exe");
        assert_eq!(ext_from_url("https://a.b/app.AppImage"), "appimage");
        assert_eq!(ext_from_url("https://a.b/paket.apk"), "apk");
        assert_eq!(ext_from_url("https://a.b/index.php"), "");
        assert_eq!(ext_from_url("https://a.b/tanpa-ekstensi"), "");
        assert_eq!(ext_from_mime("video/x-matroska"), "mkv");
        // audio/mp4 → "mp4" (paritas dengan v1; pemetaan .m4a ada di ensureExtension)
        assert_eq!(ext_from_mime("audio/mp4"), "mp4");
        assert_eq!(ext_from_mime("video/mp4"), "mp4");
        assert_eq!(ext_from_mime("image/png"), "");
    }

    #[test]
    fn nama_bersih() {
        assert_eq!(clean_name("Judul https://t.co/abc Bagus"), "Judul Bagus");
        assert_eq!(clean_name("A/B: C*D?"), "A B C D");
        assert!(clean_name(&(0..300).map(|_| 'a').collect::<String>()).chars().count() <= 120);
    }

    #[test]
    fn token_tweet_bentuk_valid() {
        let t = tweet_token("1528333540233465856");
        assert!(!t.is_empty());
        assert!(!t.contains('.'));
        assert!(!t.contains('0'));
        assert!(t.chars().all(|c| c.is_ascii_digit() || ('a'..='z').contains(&c)));
        // deterministik
        assert_eq!(t, tweet_token("1528333540233465856"));
    }

    #[test]
    fn vmap_varian() {
        let xml = r#"<vmap><tw:videoVariant content_type="video/mp4" url="https%3A%2F%2Fvideo.twimg.com%2Fvid%2F1280x720%2Fa.mp4" bit_rate="2176000"/><tw:videoVariant content_type="video/mp4" url="https%3A%2F%2Fvideo.twimg.com%2Fvid%2F480x270%2Fb.mp4" bit_rate="320000"/></vmap>"#;
        let v = parse_vmap(xml);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].0, "https://video.twimg.com/vid/1280x720/a.mp4");
        assert_eq!(v[0].1, "video/mp4");
        assert_eq!(v[0].2, Some(2176000.0));
        // cadangan CDATA
        let c = parse_vmap("x<![CDATA[ https://video.twimg.com/vid/720p/e.mp4?tag=12 ]]>y");
        assert_eq!(c.len(), 1);
        assert!(c[0].0.starts_with("https://video.twimg.com"));
    }

    #[test]
    fn pindai_html() {
        let html = r#"<html><head><meta property="og:title" content="Kucing <Lucu> &amp; Cepat">
        <meta property="og:video" content="/embed/klip.mp4">
        <title>Kucing Lucu</title></head>
        <body><video src="/media/lainnya.webm"></video>
        <script>var s="https://cdn.contoh.com/v/arsip.m4a?token=1";</script>
        <a href="https://x.com/hls.m3u8">hls</a>
        <a href="https://files.contoh.com/data/backup.rar">unduh arsip</a></body></html>"#;
        let (urls, title, manifest) = scan_html_media(html, "https://halaman.contoh/post/1");
        assert_eq!(urls[0], "https://halaman.contoh/embed/klip.mp4");
        assert!(urls.contains(&"https://halaman.contoh/media/lainnya.webm".to_string()));
        assert!(urls.contains(&"https://cdn.contoh.com/v/arsip.m4a?token=1".to_string()));
        assert!(urls.contains(&"https://files.contoh.com/data/backup.rar".to_string()));
        assert!(title.as_deref() == Some("Kucing Lucu & Cepat") || title.as_deref() == Some("Kucing Lucu"));
        assert!(manifest);
        // dedupe
        let dup = r#"<video src="https://a.b/f.mp4"></video><video src="https://a.b/f.mp4"></video>"#;
        let (u2, _, _) = scan_html_media(dup, "https://a.b/");
        assert_eq!(u2.len(), 1);
    }
}
