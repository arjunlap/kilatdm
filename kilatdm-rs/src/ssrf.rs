//! Penahan SSRF dua lapis — port dari pengaman engine TS:
//! lapis 1: pola host/IP yang jelas internal;
//! lapis 2: resolusi DNS — semua alamat hasil resolusi harus publik.
//! Dipanggil sebelum request pertama dan di setiap hop redirect.

use anyhow::{bail, Result};
use std::net::IpAddr;

/// Apakah alamat IP termasuk jangkauan internal/privat/metadata.
pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            o[0] == 127                                       // loopback
                || o[0] == 0                                  // unspecified / this-network
                || o[0] == 10                                 // RFC1918
                || (o[0] == 172 && (16..=31).contains(&o[1])) // RFC1918
                || (o[0] == 192 && o[1] == 168)               // RFC1918
                || (o[0] == 169 && o[1] == 254)               // link-local + metadata AWS/GCP
                || (o[0] == 100 && (64..=127).contains(&o[1])) // CGNAT
                || (224..=239).contains(&o[0])                // multicast
                || o[0] >= 240                                // reserved
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() || v6.is_unspecified() {
                return true;
            }
            let s = v6.segments();
            if (s[0] & 0xfe00) == 0xfc00 {
                return true; // ULA fc00::/7
            }
            if (s[0] & 0xffc0) == 0xfe80 {
                return true; // link-local fe80::/10
            }
            if s[0..5] == [0, 0, 0, 0, 0] && s[5] == 0xffff {
                // IPv4-mapped ::ffff:a.b.c.d — periksa bagian IPv4-nya
                let v4 = std::net::Ipv4Addr::new(
                    (s[6] >> 8) as u8,
                    (s[6] & 0xff) as u8,
                    (s[7] >> 8) as u8,
                    (s[7] & 0xff) as u8,
                );
                return is_forbidden_ip(IpAddr::V4(v4));
            }
            false
        }
    }
}

/// Pola nama host yang mencurigakan tanpa perlu resolusi DNS.
fn forbidden_host(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_lowercase();
    h == "localhost"
        || h == "localhost.localdomain"
        || h == "metadata"
        || h == "metadata.google.internal"
        || h.ends_with(".localhost")
        || h.ends_with(".local")
        || h.ends_with(".internal")
        || h.ends_with(".lan")
        || h.ends_with(".home")
}

/// Lapis 1: cek sintaksis URL, pola host, dan literal IP.
pub fn assert_public_url_sync(url: &str) -> Result<()> {
    let parsed = reqwest::Url::parse(url)?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        bail!("Skema harus http:// atau https://");
    }
    let host = parsed.host_str().unwrap_or("");
    if host.is_empty() {
        bail!("URL tanpa host");
    }
    if forbidden_host(host) {
        bail!("URL menunjuk host internal/privat ({host}) — ditolak (SSRF)");
    }
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<IpAddr>() {
        if is_forbidden_ip(ip) {
            bail!("URL menunjuk alamat privat/internal ({ip}) — ditolak (SSRF)");
        }
    }
    Ok(())
}

/// Lapis 1 + 2: termasuk resolusi DNS (semua hasil harus publik).
/// `allow_private` hanya untuk pengujian di loopback — jangan pernah di produksi.
pub async fn assert_public_url(url: &str, allow_private: bool) -> Result<()> {
    if allow_private {
        return Ok(());
    }
    assert_public_url_sync(url)?;
    let parsed = reqwest::Url::parse(url)?;
    let host = parsed.host_str().unwrap_or("").to_string();
    let port = parsed.port_or_known_default().unwrap_or(80);
    // Resolver macet bisa menggantung deteksi puluhan detik per tautan —
    // batasi 8 detik; DNS lebih lambat diperlakukan seperti gagal.
    let addrs = tokio::time::timeout(
        std::time::Duration::from_secs(8),
        tokio::net::lookup_host((host.as_str(), port)),
    )
    .await
    .map_err(|_| anyhow::anyhow!("timeout resolusi DNS {host} (>8 detik) — server DNS mungkin bermasalah"))?;
    for a in addrs {
        if is_forbidden_ip(a.ip()) {
            bail!(
                "DNS {host} menunjuk alamat privat/internal ({}) — ditolak (SSRF)",
                a.ip()
            );
        }
    }
    Ok(())
}
