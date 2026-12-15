//! Port `lib/categories.ts` — kategori berkas berdasarkan ekstensi/MIME.

pub struct CategoryDef {
    pub key: &'static str,
    pub label: &'static str,
    pub color: &'static str,
}

pub const CATEGORIES: [CategoryDef; 7] = [
    CategoryDef { key: "video", label: "Video", color: "#f472b6" },
    CategoryDef { key: "musik", label: "Musik", color: "#a78bfa" },
    CategoryDef { key: "gambar", label: "Gambar", color: "#34d399" },
    CategoryDef { key: "dokumen", label: "Dokumen", color: "#60a5fa" },
    CategoryDef { key: "arsip", label: "Arsip", color: "#fbbf24" },
    CategoryDef { key: "program", label: "Program", color: "#22d3ee" },
    CategoryDef { key: "lainnya", label: "Lainnya", color: "#94a3b8" },
];

const MIME_PREFIX_MAP: [(&str, &str); 13] = [
    ("video/", "video"),
    ("audio/", "musik"),
    ("image/", "gambar"),
    ("application/pdf", "dokumen"),
    ("application/zip", "arsip"),
    ("application/x-7z", "arsip"),
    ("application/x-rar", "arsip"),
    ("application/gzip", "arsip"),
    ("application/x-tar", "arsip"),
    ("application/x-msdownload", "program"),
    ("application/x-executable", "program"),
    ("application/vnd.android.package-archive", "program"),
    ("application/x-apple-diskimage", "program"),
];

const MIME_EXT_MAP: [(&str, &str); 20] = [
    ("video/mp4", ".mp4"),
    ("video/webm", ".webm"),
    ("video/x-matroska", ".mkv"),
    ("audio/mpeg", ".mp3"),
    ("audio/mp4", ".m4a"),
    ("audio/ogg", ".ogg"),
    ("audio/wav", ".wav"),
    ("image/jpeg", ".jpg"),
    ("image/png", ".png"),
    ("image/gif", ".gif"),
    ("image/webp", ".webp"),
    ("image/svg+xml", ".svg"),
    ("application/pdf", ".pdf"),
    ("application/zip", ".zip"),
    ("application/x-7z-compressed", ".7z"),
    ("application/gzip", ".gz"),
    ("application/x-tar", ".tar"),
    ("text/plain", ".txt"),
    ("text/html", ".html"),
    ("application/json", ".json"),
];

fn ext_category(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg"
        | "ts" | "3gp" | "vob" => "video",
        "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "opus" | "wma" | "mid" | "amr" => "musik",
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg" | "heic" | "avif" | "tif"
        | "tiff" | "ico" => "gambar",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "epub"
        | "csv" | "rtf" | "odt" => "dokumen",
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "iso" | "cab" | "tgz" => "arsip",
        "exe" | "msi" | "dmg" | "apk" | "deb" | "rpm" | "appimage" | "bat" | "pkg" | "msix" => "program",
        _ => return None,
    })
}

pub fn category_label(key: &str) -> &'static str {
    CATEGORIES
        .iter()
        .find(|c| c.key == key)
        .map(|c| c.label)
        .unwrap_or("Lainnya")
}

pub fn category_color(key: &str) -> &'static str {
    CATEGORIES
        .iter()
        .find(|c| c.key == key)
        .map(|c| c.color)
        .unwrap_or("#94a3b8")
}

/// Deteksi kategori dari ekstensi nama file, dengan fallback ke MIME.
pub fn categorize_file(filename: &str, mime: Option<&str>) -> String {
    if let Some((_, ext)) = filename.rsplit_once('.') {
        if let Some(cat) = ext_category(&ext.to_lowercase()) {
            return cat.to_string();
        }
    }
    if let Some(mime) = mime {
        let m = mime.to_lowercase().split(';').next().unwrap_or("").trim().to_string();
        for (prefix, cat) in MIME_PREFIX_MAP {
            if m.starts_with(prefix) {
                return cat.to_string();
            }
        }
    }
    "lainnya".to_string()
}

/// Lengkapi ekstensi dari MIME bila nama file belum memilikinya.
pub fn ensure_extension(filename: String, mime: Option<&str>) -> String {
    if filename.contains('.') {
        return filename;
    }
    if let Some(mime) = mime {
        let m = mime.to_lowercase().split(';').next().unwrap_or("").trim().to_string();
        for (k, ext) in MIME_EXT_MAP {
            if m == k {
                return format!("{}{}", filename, ext);
            }
        }
    }
    format!("{}.bin", filename)
}
