//! Resolusi lokasi biner yt-dlp — berlapis dan dapat diuji headless
//! (tanpa mengunduh biner di CI).
//!
//! Urutan resolusi (issue #2 — beta.3):
//! 1. Variabel lingkungan `KILATDM_YTDLP` — jalur eksplisit; dipakai
//!    power-user, test (fixture), dan opsional oleh shell bundel.
//! 2. Bundel di resource aplikasi — kandidat relatif terhadap direktori
//!    executable, mencakup layout Tauri: `Contents/Resources` (macOS .app),
//!    `resources/` (NSIS/deb/rpm/AppImage), `lib/kilatdm` (deb/rpm/AppImage).
//! 3. `yt-dlp` (dan `youtube-dl` sebagai warisan) di `PATH`.
//! Bila tidak ada yang valid, pemanggil menampilkan pesan cara memasang.

use std::path::{Path, PathBuf};

/// Variabel lingkungan untuk jalur yt-dlp eksplisit.
pub const YTDLP_ENV: &str = "KILATDM_YTDLP";

/// Nama berkas biner yt-dlp sesuai platform.
pub fn ytdlp_binary_name() -> &'static str {
    if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    }
}

/// Berkas ada dan siap dieksekusi (unix: bit +x terpasang).
fn is_executable_file(p: &Path) -> bool {
    if !p.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        match p.metadata() {
            Ok(md) => md.permissions().mode() & 0o111 != 0,
            Err(_) => false,
        }
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Self-heal bundel unix: bit eksekusi bisa hilang saat ekstraksi/unduhan.
/// Mencoba memasang `0o755`; mengabaikan kegagalan (mis. filesystem read-only).
#[cfg(unix)]
fn ensure_executable(p: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(md) = p.metadata() {
        if md.permissions().mode() & 0o111 == 0 {
            let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755));
        }
    }
}

/// Susun daftar kandidat yt-dlp sesuai urutan resolusi. Fungsi murni —
/// parameter disuntik agar dapat diuji tanpa menyentuh lingkungan global.
///
/// * `custom`  — isi `KILATDM_YTDLP` (boleh kosong).
/// * `path_env` — isi `PATH` (dipisah `:` di unix, `;` di Windows).
/// * `exe_dir` — direktori executable saat ini (opsional).
pub fn ytdlp_candidates(
    custom: Option<&str>,
    path_env: &str,
    exe_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let name = ytdlp_binary_name();
    let mut out: Vec<PathBuf> = Vec::new();
    let mut push = |p: PathBuf, out: &mut Vec<PathBuf>| {
        if !out.contains(&p) {
            out.push(p);
        }
    };

    // 1) jalur eksplisit (env bundel / test / power-user)
    if let Some(c) = custom {
        let c = c.trim();
        if !c.is_empty() {
            push(PathBuf::from(c), &mut out);
        }
    }

    // 2) bundel di resource aplikasi (relatif terhadap exe)
    if let Some(dir) = exe_dir {
        push(dir.join(name), &mut out);
        push(dir.join("resources").join(name), &mut out); // NSIS/deb/rpm
        push(dir.join("../Resources").join(name), &mut out); // macOS .app
        push(dir.join("../Resources/resources").join(name), &mut out); // macOS + subfolder
        push(dir.join("../lib/kilatdm").join(name), &mut out); // deb/rpm/AppImage
        push(dir.join("../lib/kilatdm/resources").join(name), &mut out);
    }

    // 3) di PATH (yt-dlp; youtube-dl sebagai warisan di unix)
    let sep = if cfg!(windows) { ';' } else { ':' };
    for dir in path_env.split(sep) {
        let d = dir.trim();
        if d.is_empty() {
            continue;
        }
        push(Path::new(d).join(name), &mut out);
        if !cfg!(windows) {
            push(Path::new(d).join("youtube-dl"), &mut out);
        }
    }

    out
}

/// Pilih kandidat pertama yang berkasnya ada dan siap eksekusi.
/// Bundel unix yang kehilangan bit +x dicoba dipulihkan (self-heal).
pub fn resolve_yt_dlp_from(cands: &[PathBuf]) -> Option<PathBuf> {
    for c in cands {
        if !c.is_file() {
            continue;
        }
        #[cfg(unix)]
        ensure_executable(c);
        if is_executable_file(c) {
            return Some(c.clone());
        }
    }
    None
}

/// Resolusi penuh dari lingkungan proses saat ini.
pub fn resolve_yt_dlp() -> Option<PathBuf> {
    let custom = std::env::var(YTDLP_ENV).ok();
    let path_env = std::env::var("PATH").unwrap_or_default();
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()));
    let cands = ytdlp_candidates(custom.as_deref(), &path_env, exe_dir.as_deref());
    resolve_yt_dlp_from(&cands)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nama_biner_platform() {
        if cfg!(windows) {
            assert_eq!(ytdlp_binary_name(), "yt-dlp.exe");
        } else {
            assert_eq!(ytdlp_binary_name(), "yt-dlp");
        }
    }

    #[test]
    fn kandidat_custom_di_awal_dan_lengkap() {
        let name = ytdlp_binary_name();
        // PATH contoh memakai pemisah sesuai platform (':' di unix, ';'
        // di Windows) — sebelumnya selalu ':' sehingga pemindaian PATH di
        // Windows menghasilkan satu direktori dan assertion PATH gagal.
        let sep = if cfg!(windows) { ';' } else { ':' };
        let c = ytdlp_candidates(
            Some("/opt/yt-dlp-custom"),
            &format!("/usr/bin{sep}/bin"),
            Some(Path::new("/app")),
        );
        assert_eq!(c[0], PathBuf::from("/opt/yt-dlp-custom"));
        // bundel: kandidat relatif exe
        assert!(c.iter().any(|p| *p == PathBuf::from("/app").join(name)));
        assert!(
            c.iter()
                .any(|p| *p == PathBuf::from("/app/resources").join(name))
        );
        assert!(c.iter().any(|p| *p == PathBuf::from("/app/../Resources").join(name)));
        assert!(
            c.iter()
                .any(|p| *p == PathBuf::from("/app/../lib/kilatdm/resources").join(name))
        );
        // PATH scan
        assert!(c.iter().any(|p| *p == PathBuf::from("/usr/bin").join(name)));
        if !cfg!(windows) {
            assert!(c.iter().any(|p| *p == PathBuf::from("/bin/youtube-dl")));
        }
    }

    #[test]
    fn kandidat_tanpa_duplikat() {
        let sep = if cfg!(windows) { ';' } else { ':' };
        let path_env = format!("/x{sep}/x");
        let c = ytdlp_candidates(None, &path_env, None);
        let name = ytdlp_binary_name();
        assert_eq!(
            c.iter()
                .filter(|p| **p == PathBuf::from("/x").join(name))
                .count(),
            1
        );
    }

    #[test]
    fn custom_kosong_diabaikan() {
        let c = ytdlp_candidates(Some("   "), "", None);
        assert!(c.is_empty(), "tanpa exe_dir & PATH kosong → kosong");
    }

    #[test]
    fn resolve_ambil_kandidat_pertama_yang_ada() {
        let tmp = std::env::temp_dir().join(format!(
            "kilatdm-ytdlp-ada-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        let f = tmp.join(ytdlp_binary_name());
        std::fs::write(&f, b"fixture").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let c = vec![PathBuf::from("/tentu/tidak/ada"), f.clone()];
        let r = resolve_yt_dlp_from(&c);
        assert_eq!(r, Some(f), "kandidat pertama yang valid dipilih");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn resolve_self_heal_bit_eksekusi() {
        let tmp = std::env::temp_dir().join(format!(
            "kilatdm-ytdlp-heal-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        let f = tmp.join(ytdlp_binary_name());
        std::fs::write(&f, b"fixture").unwrap(); // tanpa bit +x
        let c = vec![f.clone()];
        let r = resolve_yt_dlp_from(&c);
        assert_eq!(r, Some(f), "bundel non-executabel dipulihkan");
        use std::os::unix::fs::PermissionsExt;
        let md = std::fs::metadata(&r.unwrap()).unwrap();
        assert!(md.permissions().mode() & 0o111 != 0, "bit +x terpasang");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn resolve_tanpa_kandidat_valid() {
        let c = vec![PathBuf::from("/tentu/tidak/ada/yt-dlp")];
        assert!(resolve_yt_dlp_from(&c).is_none());
    }
}
