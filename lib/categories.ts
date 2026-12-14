export interface CategoryDef {
  key: string;
  label: string;
  color: string;
}

export const CATEGORIES: CategoryDef[] = [
  { key: 'video', label: 'Video', color: '#f472b6' },
  { key: 'musik', label: 'Musik', color: '#a78bfa' },
  { key: 'gambar', label: 'Gambar', color: '#34d399' },
  { key: 'dokumen', label: 'Dokumen', color: '#60a5fa' },
  { key: 'arsip', label: 'Arsip', color: '#fbbf24' },
  { key: 'program', label: 'Program', color: '#22d3ee' },
  { key: 'lainnya', label: 'Lainnya', color: '#94a3b8' },
];

const EXT_MAP: Record<string, string> = {};
function put(cat: string, exts: string[]) {
  for (const e of exts) EXT_MAP[e] = cat;
}
put('video', ['mp4', 'mkv', 'avi', 'mov', 'wmv', 'flv', 'webm', 'm4v', 'mpg', 'mpeg', 'ts', '3gp', 'vob']);
put('musik', ['mp3', 'wav', 'flac', 'aac', 'm4a', 'ogg', 'opus', 'wma', 'mid', 'amr']);
put('gambar', ['jpg', 'jpeg', 'png', 'gif', 'webp', 'bmp', 'svg', 'heic', 'avif', 'tif', 'tiff', 'ico']);
put('dokumen', ['pdf', 'doc', 'docx', 'xls', 'xlsx', 'ppt', 'pptx', 'txt', 'md', 'epub', 'csv', 'rtf', 'odt']);
put('arsip', ['zip', 'rar', '7z', 'tar', 'gz', 'bz2', 'xz', 'zst', 'iso', 'cab', 'tgz']);
put('program', ['exe', 'msi', 'dmg', 'apk', 'deb', 'rpm', 'appimage', 'bat', 'pkg', 'msix']);

const MIME_PREFIX_MAP: Array<[string, string]> = [
  ['video/', 'video'],
  ['audio/', 'musik'],
  ['image/', 'gambar'],
  ['application/pdf', 'dokumen'],
  ['application/zip', 'arsip'],
  ['application/x-7z', 'arsip'],
  ['application/x-rar', 'arsip'],
  ['application/gzip', 'arsip'],
  ['application/x-tar', 'arsip'],
  ['application/x-msdownload', 'program'],
  ['application/x-executable', 'program'],
  ['application/vnd.android.package-archive', 'program'],
  ['application/x-apple-diskimage', 'program'],
];

export function categoryLabel(key: string): string {
  return CATEGORIES.find((c) => c.key === key)?.label ?? 'Lainnya';
}

export function categoryColor(key: string): string {
  return CATEGORIES.find((c) => c.key === key)?.color ?? '#94a3b8';
}

/** Deteksi kategori dari ekstensi nama file, dengan fallback ke MIME. */
export function categorizeFile(filename: string, mime?: string): string {
  const ext = filename.includes('.')
    ? filename.split('.').pop()!.toLowerCase()
    : '';
  if (ext && EXT_MAP[ext]) return EXT_MAP[ext];
  if (mime) {
    const m = mime.toLowerCase().split(';')[0].trim();
    for (const [prefix, cat] of MIME_PREFIX_MAP) {
      if (m.startsWith(prefix)) return cat;
    }
  }
  return 'lainnya';
}

const MIME_EXT_MAP: Record<string, string> = {
  'video/mp4': '.mp4',
  'video/webm': '.webm',
  'video/x-matroska': '.mkv',
  'audio/mpeg': '.mp3',
  'audio/mp4': '.m4a',
  'audio/ogg': '.ogg',
  'audio/wav': '.wav',
  'image/jpeg': '.jpg',
  'image/png': '.png',
  'image/gif': '.gif',
  'image/webp': '.webp',
  'image/svg+xml': '.svg',
  'application/pdf': '.pdf',
  'application/zip': '.zip',
  'application/x-7z-compressed': '.7z',
  'application/gzip': '.gz',
  'application/x-tar': '.tar',
  'text/plain': '.txt',
  'text/html': '.html',
  'text/markdown': '.md',
  'application/json': '.json',
};

/** Lengkapi ekstensi dari MIME bila nama file belum memilikinya. */
export function ensureExtension(filename: string, mime?: string): string {
  if (filename.includes('.')) return filename;
  if (mime) {
    const m = mime.toLowerCase().split(';')[0].trim();
    if (MIME_EXT_MAP[m]) return filename + MIME_EXT_MAP[m];
  }
  return filename + '.bin';
}
