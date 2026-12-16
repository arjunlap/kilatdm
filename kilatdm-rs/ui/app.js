/* KilatDM v2 — UI dashboard vanilla JS (port components/*.tsx + lib/*.ts v1).
 * Kontrak API identik: /api/tasks, /api/settings, /api/demo.
 * Semua interpolasi string lolos esc() untuk mencegah XSS via nama berkas/URL. */
'use strict';

/* ============ util (port lib/format.ts) ============ */

function formatBytes(n, digits = 1) {
  if (!Number.isFinite(n) || n < 0) return '-';
  if (n < 1024) return `${Math.round(n)} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v >= 100 ? 0 : digits)} ${units[i]}`;
}

function formatSpeed(bps) {
  if (!Number.isFinite(bps) || bps <= 0) return '0 B/s';
  return `${formatBytes(bps, 1)}/s`;
}

function formatEta(remainingBytes, bps) {
  if (!Number.isFinite(remainingBytes) || remainingBytes <= 0) return '-';
  if (!Number.isFinite(bps) || bps <= 0) return '-';
  const sec = Math.ceil(remainingBytes / bps);
  if (sec < 60) return `${sec} dtk`;
  if (sec < 3600) return `${Math.floor(sec / 60)} mnt ${sec % 60} dtk`;
  if (sec < 86400)
    return `${Math.floor(sec / 3600)} jam ${Math.floor((sec % 3600) / 60)} mnt`;
  return `${Math.floor(sec / 86400)} hr`;
}

function formatDuration(ms) {
  if (ms <= 0) return '-';
  const sec = Math.floor(ms / 1000);
  if (sec < 60) return `${sec} dtk`;
  if (sec < 3600) return `${Math.floor(sec / 60)} mnt ${sec % 60} dtk`;
  return `${Math.floor(sec / 3600)} jam ${Math.floor((sec % 3600) / 60)} mnt`;
}

function formatDateTime(ts) {
  if (!ts) return '-';
  return new Date(ts).toLocaleString('id-ID', {
    day: '2-digit',
    month: 'short',
    hour: '2-digit',
    minute: '2-digit',
  });
}

function isProbablyUrl(s) {
  const t = s.trim();
  if (!/^https?:\/\//i.test(t)) return false;
  try {
    const u = new URL(t);
    return !!u.hostname && u.hostname.includes('.');
  } catch {
    return false;
  }
}

function statusLabel(s) {
  switch (s) {
    case 'queued': return 'Antrian';
    case 'connecting': return 'Menghubungkan';
    case 'downloading': return 'Mengunduh';
    case 'paused': return 'Dijeda';
    case 'completed': return 'Selesai';
    case 'failed': return 'Gagal';
    case 'canceled': return 'Dibatalkan';
    default: return s;
  }
}

function esc(s) {
  return String(s ?? '').replace(/[&<>"']/g, (c) => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
  }[c]));
}

/* ============ kategori (port lib/categories.ts) ============ */

const CATEGORIES = [
  { key: 'video', label: 'Video', color: '#f472b6' },
  { key: 'musik', label: 'Musik', color: '#a78bfa' },
  { key: 'gambar', label: 'Gambar', color: '#34d399' },
  { key: 'dokumen', label: 'Dokumen', color: '#60a5fa' },
  { key: 'arsip', label: 'Arsip', color: '#fbbf24' },
  { key: 'program', label: 'Program', color: '#22d3ee' },
  { key: 'lainnya', label: 'Lainnya', color: '#94a3b8' },
];

const CATEGORY_ICONS = {
  video: 'film', musik: 'music', gambar: 'image', dokumen: 'doc',
  arsip: 'archive', program: 'program', lainnya: 'cube',
};

const EXT_MAP = {};
function put(cat, exts) { for (const e of exts) EXT_MAP[e] = cat; }
put('video', ['mp4', 'mkv', 'avi', 'mov', 'wmv', 'flv', 'webm', 'm4v', 'mpg', 'mpeg', 'ts', '3gp', 'vob']);
put('musik', ['mp3', 'wav', 'flac', 'aac', 'm4a', 'ogg', 'opus', 'wma', 'mid', 'amr']);
put('gambar', ['jpg', 'jpeg', 'png', 'gif', 'webp', 'bmp', 'svg', 'heic', 'avif', 'tif', 'tiff', 'ico']);
put('dokumen', ['pdf', 'doc', 'docx', 'xls', 'xlsx', 'ppt', 'pptx', 'txt', 'md', 'epub', 'csv', 'rtf', 'odt']);
put('arsip', ['zip', 'rar', '7z', 'tar', 'gz', 'bz2', 'xz', 'zst', 'iso', 'cab', 'tgz']);
put('program', ['exe', 'msi', 'dmg', 'apk', 'deb', 'rpm', 'appimage', 'bat', 'pkg', 'msix']);

function categorizeFile(filename) {
  const ext = filename.includes('.')
    ? filename.split('.').pop().toLowerCase()
    : '';
  return (ext && EXT_MAP[ext]) || 'lainnya';
}

function categoryColor(key) {
  return (CATEGORIES.find((c) => c.key === key) || CATEGORIES[6]).color;
}

function categoryLabel(key) {
  return (CATEGORIES.find((c) => c.key === key) || CATEGORIES[6]).label;
}

/* ============ ikon (port components/icons.tsx) ============ */

const ICON_PATHS = {
  bolt: '<path d="M13 2L4.5 13.5H11L10 22l8.5-11.5H12L13 2z" fill="currentColor" stroke="none"/>',
  plus: '<path d="M12 5v14"/><path d="M5 12h14"/>',
  search: '<circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/>',
  gauge: '<path d="M12 15l4.5-5.5"/><path d="M20.5 15.5a9 9 0 1 0-17 0"/>',
  layers: '<path d="m12 3 9 5-9 5-9-5 9-5z"/><path d="m3 13 9 5 9-5"/>',
  check: '<path d="M20 6 9 17l-5-5"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 3"/>',
  database:
    '<ellipse cx="12" cy="5.5" rx="8" ry="3"/><path d="M4 5.5v6c0 1.66 3.58 3 8 3s8-1.34 8-3v-6"/><path d="M4 11.5v6c0 1.66 3.58 3 8 3s8-1.34 8-3v-6"/>',
  settings:
    '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>',
  sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M4.9 4.9l1.4 1.4m11.4 11.4 1.4 1.4M2 12h2m16 0h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>',
  moon: '<path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/>',
  pause:
    '<rect x="6" y="4" width="4" height="16" rx="1.2" fill="currentColor" stroke="none"/><rect x="14" y="4" width="4" height="16" rx="1.2" fill="currentColor" stroke="none"/>',
  play: '<path d="M7 4.5v15l12-7.5-12-7.5z" fill="currentColor" stroke="none"/>',
  x: '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>',
  retry: '<path d="M21 12a9 9 0 1 1-2.64-6.36"/><path d="M21 3v6h-6"/>',
  trash:
    '<path d="M3 6h18"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/><path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6"/>',
  alert: '<path d="M12 3 2.5 20h19L12 3z"/><path d="M12 10v4.5"/><path d="M12 17.4v.1"/>',
  link: '<path d="M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7"/><path d="M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7"/>',
  spinner: '<path d="M12 3a9 9 0 1 0 9 9"/>',
  film:
    '<rect x="3" y="4" width="18" height="16" rx="2.5"/><path d="M7 4v16M17 4v16M3 9h4M3 15h4M17 9h4M17 15h4"/>',
  music:
    '<circle cx="7" cy="18" r="3"/><circle cx="18" cy="15.5" r="3"/><path d="M10 18V6l11-2v11.5"/>',
  image:
    '<rect x="3" y="4" width="18" height="16" rx="2.5"/><circle cx="9" cy="10" r="1.8"/><path d="m4 18 5-5 4 4 3-3 4 4"/>',
  doc: '<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8l-5-5z"/><path d="M14 3v5h5"/><path d="M9 13h6M9 17h6"/>',
  archive:
    '<rect x="3" y="4" width="18" height="5" rx="1.5"/><path d="M5 9v10a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V9"/><path d="M10 13h4"/>',
  program:
    '<rect x="3" y="4" width="18" height="16" rx="2.5"/><path d="m9 10-2 2 2 2M15 10l2 2-2 2M13 9l-2 6"/>',
  cube:
    '<path d="m12 2.5 8.5 4.8v9.4L12 21.5l-8.5-4.8V7.3L12 2.5z"/><path d="M12 11.9 3.6 7.3M12 11.9l8.4-4.6M12 11.9v9.4"/>',
};

function icon(name, size = 18, cls = '') {
  if (name === 'spinner') cls = cls ? `${cls} icon-spin` : 'icon-spin';
  return (
    `<svg${cls ? ` class="${cls}"` : ''} width="${size}" height="${size}" ` +
    `viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" ` +
    `stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">` +
    (ICON_PATHS[name] || ICON_PATHS.cube) +
    `</svg>`
  );
}

/* ============ state ============ */

let payload = null;
let filter = { kind: 'all' }; // {kind:'all'} | {kind:'status',status} | {kind:'category',key}
let query = '';
let theme = 'dark';
let expanded = new Set(); // id task yang sedang dibentangkan
let dialogBusy = false;
let grabbing = false; // deteksi media sedang berjalan

const STATUS_FILTERS = [
  { status: 'downloading', label: 'Aktif' },
  { status: 'queued', label: 'Antrian' },
  { status: 'paused', label: 'Dijeda' },
  { status: 'completed', label: 'Selesai' },
  { status: 'failed', label: 'Gagal' },
];

const STATUS_ORDER = {
  downloading: 0, connecting: 0, queued: 1, paused: 2, failed: 3, canceled: 4, completed: 5,
};

const STATUS_ICON = {
  completed: 'check', failed: 'x', downloading: 'gauge',
  paused: 'clock', queued: 'clock',
};

const EXAMPLES = [
  { label: 'Cloudflare · 10 MB', url: 'https://speed.cloudflare.com/__down?bytes=10485760' },
  { label: 'OVH · 10 MB', url: 'https://proof.ovh.net/files/10Mb.dat' },
  { label: 'OVH · 100 MB', url: 'https://proof.ovh.net/files/100Mb.dat' },
  { label: 'GitHub README', url: 'https://raw.githubusercontent.com/git/git/master/README.md' },
];

const DEMOS = [
  { label: 'Video demo · 256 MB', sizeMB: 256, name: 'trailer-kilat-4k.mp4' },
  { label: 'Arsip demo · 512 MB', sizeMB: 512, name: 'backup-proyek-2026.zip' },
  { label: 'Musik demo · 24 MB', sizeMB: 24, name: 'album-favorit.flac' },
];

const LIMIT_PRESETS = [
  { label: 'Tanpa batas', value: 0 },
  { label: '1 MB/s', value: 1024 },
  { label: '4 MB/s', value: 4096 },
  { label: '16 MB/s', value: 16384 },
];

const $ = (id) => document.getElementById(id);

/* ============ jembatan shell desktop (Tauri) ============ */

// Di dalam shell desktop, window.__TAURI__ tersedia (withGlobalTauri) dan
// capability `main` memberi akses IPC untuk origin UI engine. Di browser
// biasa jembatan ini tidak aktif — unduhan ala browser tetap berlaku.
const shellInvoke = globalThis.__TAURI__?.core?.invoke ?? null;

function openExternal(url) {
  if (!shellInvoke) {
    window.open(url, '_blank', 'noopener,noreferrer');
    return;
  }
  shellInvoke('open_external', { url }).catch((e) =>
    toast(`Gagal membuka browser: ${e}`, 'error')
  );
}

async function saveViaShell(link, id, filename) {
  if (link.dataset.busy) return; // simpanan sedang berjalan
  link.dataset.busy = '1';
  const label = link.textContent;
  link.textContent = 'Menyimpan…';
  try {
    const r = await shellInvoke('save_file_as', { id, filename });
    if (r?.saved) toast(`Tersimpan ke ${r.path}`, 'success');
    // r.cancelled → pengguna membatalkan dialog; tidak ada pesan.
  } catch (e) {
    toast(`Gagal menyimpan: ${e}`, 'error');
  } finally {
    link.textContent = label;
    delete link.dataset.busy;
  }
}

/* ============ toast ============ */

function toast(msg, kind = 'info') {
  const el = document.createElement('div');
  el.className = `toast ${kind}`;
  el.textContent = msg;
  $('toasts').appendChild(el);
  setTimeout(() => el.remove(), 3200);
}

/* ============ polling & aksi ============ */

async function poll() {
  try {
    const res = await fetch('/api/tasks', { cache: 'no-store' });
    if (res.ok) payload = await res.json();
  } catch {
    /* server belum siap; coba lagi */
  }
  // render dilindungi dan rescheduling dijamin: satu pengecualian render
  // dulu menghentikan loop pembaruan selamanya tanpa jejak di UI.
  try {
    renderAll();
  } catch (e) {
    console.error('render gagal:', e);
  } finally {
    setTimeout(poll, 700);
  }
}

async function doAction(id, action) {
  try {
    const res = await fetch(`/api/tasks/${encodeURIComponent(id)}`, {
      method: action === 'remove' ? 'DELETE' : 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ action }),
    });
    if (!res.ok) {
      const data = await res.json().catch(() => ({}));
      toast(data.error ?? 'Aksi gagal', 'error');
    } else if (action === 'remove') {
      toast('Dihapus dari daftar', 'success');
    }
  } catch {
    toast('Tidak dapat menghubungi server', 'error');
  }
}

/* ============ render: sidebar ============ */

function renderNav() {
  const tasks = payload?.tasks ?? [];
  const counts = {};
  for (const t of tasks) {
    counts[t.status] = (counts[t.status] ?? 0) + 1;
    counts[`cat:${t.category}`] = (counts[`cat:${t.category}`] ?? 0) + 1;
  }
  const parts = [];
  const navItem = (iconName, label, count, isActive, iconColor, attrs) =>
    `<button class="nav-item ${isActive ? 'active' : ''}" ${attrs}>` +
    `<span style="${iconColor ? `color:${iconColor};display:grid;place-items:center;` : ''}display:inline-grid;place-items:center">` +
    icon(iconName, 16) +
    `</span>${esc(label)}` +
    `<span class="nav-count">${count}</span></button>`;

  parts.push(
    navItem('layers', 'Semua Unduhan', tasks.length, filter.kind === 'all', null,
      `data-filter='all'`)
  );
  for (const s of STATUS_FILTERS) {
    parts.push(
      navItem(STATUS_ICON[s.status] ?? 'database', s.label, counts[s.status] ?? 0,
        filter.kind === 'status' && filter.status === s.status, null,
        `data-filter='status' data-key='${s.status}'`)
    );
  }
  parts.push('<div class="nav-label">Kategori</div>');
  for (const cat of CATEGORIES) {
    parts.push(
      navItem(CATEGORY_ICONS[cat.key] ?? 'cube', cat.label,
        counts[`cat:${cat.key}`] ?? 0,
        filter.kind === 'category' && filter.key === cat.key, cat.color,
        `data-filter='category' data-key='${cat.key}'`)
    );
  }
  $('nav').innerHTML = parts.join('');
  $('nav').querySelectorAll('[data-filter]').forEach((btn) => {
    btn.onclick = () => {
      const kind = btn.dataset.filter;
      filter = kind === 'all'
        ? { kind: 'all' }
        : { kind, key: btn.dataset.key };
      $('sidebar').classList.remove('open');
      $('scrim').classList.remove('show');
      renderNav();
      renderList();
    };
  });
}

/* ============ render: dashboard (statistik + grafik) ============ */

function niceScale(v) {
  const units = [1024, 1024 ** 2, 1024 ** 3];
  const names = ['KB', 'MB', 'GB'];
  let scale = 1;
  let name = 'B';
  for (let i = units.length - 1; i >= 0; i--) {
    if (v >= units[i]) {
      scale = units[i];
      name = names[i];
      break;
    }
  }
  const rel = v / scale;
  const steps = name === 'B'
    ? [64, 128, 256, 512]
    : [1, 2, 2.5, 5, 10, 20, 25, 50, 100];
  const step = steps.find((s) => rel <= s) ?? Math.ceil(rel / 50) * 50;
  return step * scale;
}

function speedChart(history, height = 170) {
  const W = 620, H = height, pad = 4;
  const samples = history.slice(-120);
  const max = Math.max(...samples, 1024 * 64);
  const niceMax = niceScale(max);
  const n = samples.length;
  const x = (i) => pad + (i / Math.max(1, n - 1)) * (W - pad * 2);
  const y = (v) => H - pad - (v / niceMax) * (H - pad * 2);
  const pts = samples.map((v, i) => `${x(i).toFixed(1)},${y(v).toFixed(1)}`);
  const line = pts.length > 1 ? `M${pts.join(' L')}` : '';
  const area = pts.length > 1
    ? `${line} L${x(n - 1).toFixed(1)},${H - pad} L${x(0).toFixed(1)},${H - pad} Z`
    : '';
  const grid = [niceMax, niceMax / 2, 0].map((v) => {
    const gy = y(v);
    return `<line x1="${pad}" x2="${W - pad}" y1="${gy}" y2="${gy}" ` +
      `stroke="currentColor" stroke-opacity="${v === 0 ? 0.25 : 0.1}"` +
      `${v === 0 ? '' : ' stroke-dasharray="3 5"'}/>`;
  }).join('');
  const peak = formatSpeed(Math.max(...samples, 0));
  return `<div style="position:relative">
    <svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="none"
         style="width:100%;height:${H}px;display:block">
      <defs>
        <linearGradient id="speedFill" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stop-color="#818cf8" stop-opacity="0.45"/>
          <stop offset="60%" stop-color="#22d3ee" stop-opacity="0.12"/>
          <stop offset="100%" stop-color="#22d3ee" stop-opacity="0"/>
        </linearGradient>
        <linearGradient id="speedLine" x1="0" y1="0" x2="1" y2="0">
          <stop offset="0%" stop-color="#22d3ee"/>
          <stop offset="55%" stop-color="#818cf8"/>
          <stop offset="100%" stop-color="#c084fc"/>
        </linearGradient>
      </defs>
      ${grid}
      ${area ? `<path d="${area}" fill="url(#speedFill)"/>` : ''}
      ${line ? `<path d="${line}" fill="none" stroke="url(#speedLine)" stroke-width="2.4" stroke-linejoin="round" stroke-linecap="round" vector-effect="non-scaling-stroke"/>` : ''}
      ${line ? `<circle cx="${x(n - 1).toFixed(1)}" cy="${y(samples[n - 1]).toFixed(1)}" r="3.4" fill="#22d3ee" style="filter:drop-shadow(0 0 6px rgba(34,211,238,.9))"/>` : ''}
    </svg>
    <div style="position:absolute;top:2px;left:6px;font-size:10.5px;opacity:.55">${formatSpeed(niceMax)}</div>
    <div style="position:absolute;bottom:2px;left:6px;font-size:10.5px;opacity:.55">0</div>
    <div style="position:absolute;top:2px;right:6px;font-size:10.5px;opacity:.55">puncak: ${peak}</div>
  </div>`;
}

function renderDashboard() {
  const tasks = payload?.tasks ?? [];
  const totals = payload?.totals;
  const settings = payload?.settings;
  const globalSpeed = payload?.globalSpeedBps ?? 0;
  const history = payload?.history ?? [];
  const activeTasks = tasks.filter(
    (t) => t.status === 'downloading' || t.status === 'connecting'
  );
  const show = filter.kind === 'all' && !query;
  const dash = $('dashboard');
  if (!show) {
    dash.innerHTML = '';
    return;
  }
  dash.innerHTML = `
    <div class="stats">
      <div class="stat-card">
        <div class="stat-top"><span class="stat-icon" style="background:rgba(34,211,238,.12);color:#22d3ee">${icon('bolt', 15)}</span>Kecepatan total</div>
        <div class="stat-value">${formatSpeed(globalSpeed)}</div>
        <div class="stat-sub">${settings && settings.speedLimitKBps > 0
          ? `dibatasi ${formatSpeed(settings.speedLimitKBps * 1024)}`
          : 'tanpa batas kecepatan'}</div>
      </div>
      <div class="stat-card">
        <div class="stat-top"><span class="stat-icon" style="background:rgba(129,140,248,.14);color:#818cf8">${icon('gauge', 15)}</span>Sedang aktif</div>
        <div class="stat-value">${totals?.active ?? 0}</div>
        <div class="stat-sub">antrian: ${totals?.queued ?? 0} · gagal: ${totals?.failed ?? 0}</div>
      </div>
      <div class="stat-card">
        <div class="stat-top"><span class="stat-icon" style="background:rgba(52,211,153,.14);color:#34d399">${icon('check', 15)}</span>Selesai hari ini</div>
        <div class="stat-value">${totals?.completedToday ?? 0}</div>
        <div class="stat-sub">total selesai: ${totals?.completed ?? 0} file</div>
      </div>
      <div class="stat-card">
        <div class="stat-top"><span class="stat-icon" style="background:rgba(251,191,36,.14);color:#fbbf24">${icon('database', 15)}</span>Total data diterima</div>
        <div class="stat-value">${formatBytes(totals?.bytesDownloaded ?? 0, 0)}</div>
        <div class="stat-sub">${formatBytes(totals?.bytesCompleted ?? 0, 0)} tersimpan selesai</div>
      </div>
    </div>
    <div class="chart-card">
      <div class="chart-head">
        <span class="chart-title">Grafik kecepatan</span>
        <span class="chart-note">${activeTasks.length > 0
          ? `${activeTasks.length} unduhan berjalan`
          : 'tidak ada unduhan berjalan'} · 2 menit terakhir</span>
      </div>
      ${speedChart(history)}
    </div>`;
}

/* ============ render: daftar task ============ */

function renderList() {
  const tasks = payload?.tasks ?? [];
  const settings = payload?.settings;
  let list = tasks;
  if (filter.kind === 'status') {
    if (filter.key === 'downloading') {
      list = list.filter(
        (t) => t.status === 'downloading' || t.status === 'connecting'
      );
    } else {
      list = list.filter((t) => t.status === filter.key);
    }
  } else if (filter.kind === 'category') {
    list = list.filter((t) => t.category === filter.key);
  }
  const q = query.trim().toLowerCase();
  if (q) {
    list = list.filter(
      (t) => t.filename.toLowerCase().includes(q) || t.url.toLowerCase().includes(q)
    );
  }
  // Urutan grup mengikuti STATUS_ORDER: aktif -> antrian -> jeda -> gagal ->
  // batal -> selesai (paling bawah). Di dalam grup: unduhan berjalan urut
  // tertua dulu (FIFO antrean; kunci +createdAt menaik), grup "selesai"
  // terbaru dulu (kunci -completedAt menurun).
  const sortKey = (t) =>
    t.status === 'completed'
      ? (STATUS_ORDER[t.status] ?? 9) * 1e13 - (t.completedAt ?? 0)
      : (STATUS_ORDER[t.status] ?? 9) * 1e13 + t.createdAt;
  list = [...list].sort((a, b) => sortKey(a) - sortKey(b));

  $('section-count').textContent =
    `${list.length} item` +
    (settings
      ? ` · ${settings.maxConnectionsPerFile} koneksi/file · ${settings.maxConcurrentDownloads} serentak`
      : '');

  const titleEl = $('section-title');
  const filterTitle =
    filter.kind === 'all'
      ? 'Semua unduhan'
      : filter.kind === 'status'
        ? (STATUS_FILTERS.find((s) => s.status === filter.key)?.label ??
          statusLabel(filter.key))
        : categoryLabel(filter.key);
  titleEl.textContent = q ? `Hasil pencarian "${query}"` : filterTitle;

  const wrap = $('task-list');
  if (list.length === 0) {
    wrap.innerHTML = `
      <div class="empty">
        <div class="empty-icon">${icon('plus', 26)}</div>
        <div class="empty-title">${q ? 'Tidak ada hasil' : tasks.length === 0 ? 'Belum ada unduhan' : 'Tidak ada di kategori ini'}</div>
        <div class="empty-sub">${tasks.length === 0
          ? 'Tempel URL file untuk mulai mengunduh dengan akselerasi multi-koneksi, atau coba unduhan demo untuk melihat tampilannya.'
          : 'Coba pilih filter lain atau hapus kata kunci pencarian.'}</div>
        ${tasks.length === 0 && !q
          ? `<div class="empty-actions"><button class="btn-primary" id="empty-add">${icon('plus', 15)}Unduhan pertama</button></div>`
          : ''}
      </div>`;
    const b = $('empty-add');
    if (b) b.onclick = openAdd;
    return;
  }
  wrap.innerHTML = list.map(taskCard).join('');
  wrap.querySelectorAll('[data-task]').forEach((el) => {
    const t = list.find((x) => x.id === el.dataset.task);
    if (!t) return;
    el.addEventListener('click', () => {
      expanded.has(t.id) ? expanded.delete(t.id) : expanded.add(t.id);
      el.classList.toggle('expanded');
      el.querySelector('.task-detail-slot').innerHTML =
        expanded.has(t.id) ? detailHtml(t, segCellsHtml(t)) : '';
    });
    el.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        el.dispatchEvent(new Event('click'));
      }
    });
    el.querySelectorAll('[data-action]').forEach((btn) => {
      btn.addEventListener('click', (e) => {
        e.stopPropagation();
        const action = btn.dataset.action;
        if (action === 'remove') {
          if (
            window.confirm(
              `Hapus "${t.filename}" dari daftar?` +
                (t.fileExists ? ' File hasil unduhan tidak ikut terhapus.' : '')
            )
          ) {
            void doAction(t.id, 'remove');
          }
        } else {
          void doAction(t.id, action);
        }
      });
    });
  });
}

function segFill(s, totalKnown) {
  if (!totalKnown) return 0;
  const len = s.end - s.start + 1;
  return Math.min(100, (s.received / len) * 100);
}

// Grid segmen untuk panel detail — dipakai dua jalur render (taskCard
// dan toggle klik) supaya panel hasil klik langsung memuat grid segmen.
function segCellsHtml(t) {
  if (t.segments.length <= 1) return '';
  const totalKnown = t.totalBytes > 0;
  return `<div class="detail-row"><span class="detail-k">Segmen</span>
      <span class="detail-v">${t.segments.length} bagian paralel</span></div>
     <div class="seg-grid">${t.segments
       .map((s, i) => {
         const f = segFill(s, totalKnown);
         return `<div class="seg-cell"><div class="seg-cell-top"><span>#${i + 1}</span><span>${f.toFixed(0)}%</span></div>
           <div class="seg-cell-bar"><div class="seg-cell-fill" style="width:${f.toFixed(1)}%"></div></div></div>`;
       })
       .join('')}</div>`;
}

function taskCard(t) {
  const color = categoryColor(t.category);
  const iconName = CATEGORY_ICONS[t.category] ?? 'cube';
  const totalKnown = t.totalBytes > 0;
  const pct = totalKnown
    ? Math.min(100, (t.receivedBytes / t.totalBytes) * 100)
    : 0;
  const remaining = totalKnown ? t.totalBytes - t.receivedBytes : 0;
  const active =
    t.status === 'downloading' || t.status === 'connecting' || t.status === 'queued';
  const done = t.status === 'completed';
  const isExpanded = expanded.has(t.id);

  const meta = [];
  meta.push(
    `${formatBytes(t.receivedBytes)}${totalKnown ? ` / ${formatBytes(t.totalBytes)}` : ''}`
  );
  if (totalKnown) meta.push(`${pct.toFixed(1)}%`);
  meta.push(`${t.connections} koneksi${t.supportsRange ? '' : ' (satu arah)'}`);
  if (t.status === 'downloading' && t.speedBps > 0) meta.push(`__SPEED__${formatSpeed(t.speedBps)}`);
  if (t.status === 'downloading' && totalKnown && remaining > 0)
    meta.push(`Sisa ${formatEta(remaining, t.speedBps)}`);
  if (t.status === 'queued' && t.scheduledAt && t.scheduledAt > Date.now())
    meta.push(`Terjadwal ${formatDateTime(t.scheduledAt)}`);
  if (t.status === 'failed' && t.error) meta.push(`__ERR__${t.error}`);
  const metaHtml = meta
    .map((m, i) => {
      let cls = '';
      let txt = m;
      if (m.startsWith('__SPEED__')) { cls = 'live-speed'; txt = m.slice(9); }
      else if (m.startsWith('__ERR__')) { cls = 'err'; txt = m.slice(7); }
      return (i ? '<span class="dot">•</span>' : '') +
        `<span class="${cls}">${esc(txt)}</span>`;
    })
    .join('');

  const bar = t.segments.length > 1
    ? t.segments
        .map(
          (s) =>
            `<div class="seg"><div class="seg-fill" style="width:${segFill(s, totalKnown).toFixed(1)}%"></div></div>`
        )
        .join('')
    : `<div class="seg"><div class="seg-fill" style="width:${done ? 100 : pct.toFixed(1)}%"></div></div>`;

  const segCells = segCellsHtml(t);

  const btn = (action, iconName, cls, title) =>
    `<button class="act-btn ${cls}" data-action="${action}" title="${title}" aria-label="${title}">${icon(iconName, 15)}</button>`;

  const actions = [];
  if (t.status === 'downloading' || t.status === 'connecting')
    actions.push(btn('pause', 'pause', '', 'Jeda'));
  if (t.status === 'paused' || t.status === 'queued')
    actions.push(btn('resume', 'play', 'success', 'Lanjutkan'));
  if (t.status === 'failed' || t.status === 'canceled')
    actions.push(btn('retry', 'retry', 'success', 'Coba lagi'));
  if (active || t.status === 'paused')
    actions.push(btn('cancel', 'x', 'danger hide-mobile', 'Batalkan'));
  if (!active)
    actions.push(
      `<button class="act-btn danger" data-action="remove" title="Hapus dari daftar" aria-label="Hapus dari daftar">${icon(t.status === 'failed' ? 'alert' : 'trash', 15)}</button>`
    );

  return `<div class="task ${isExpanded ? 'expanded' : ''}" data-task="${esc(t.id)}"
      role="button" tabindex="0" aria-expanded="${isExpanded}">
    <div class="task-icon ${t.status === 'connecting' ? 'spin' : ''}"
         style="color:${color};background:${color}1f">${icon(iconName, 20)}</div>
    <div class="task-body">
      <div class="task-top">
        <span class="task-name" title="${esc(t.filename)}">${esc(t.filename)}</span>
        ${t.demo ? '<span class="chip-demo">DEMO</span>' : ''}
        <span class="chip chip-${esc(t.status)}">${statusLabel(t.status)}</span>
      </div>
      <div class="task-meta">${metaHtml}</div>
      ${t.status === 'failed' && t.diagnosis
        ? `<div class="hint warn" style="margin-top:2px">${esc(t.diagnosis)}</div>`
        : ''}
      <div class="task-bar ${!totalKnown && active ? 'indet' : ''} ${done ? 'done' : ''}">${bar}</div>
      <div class="task-detail-slot">${isExpanded ? detailHtml(t, segCells) : ''}</div>
    </div>
    <div class="task-actions">${actions.join('')}</div>
  </div>`;
}

function detailHtml(t, segCells = '') {
  const rows = [];
  // URL jadi tautan yang dapat diklik — di shell desktop dibuka di browser
  // sistem (lihat delegasi klik pada init), di browser biasa tab baru.
  rows.push([
    'URL',
    `<a class="ext-link" href="${esc(t.url)}" target="_blank" rel="noopener noreferrer" title="Buka di browser">${esc(t.url)}</a>`,
  ]);
  if (t.mirrors?.length) rows.push(['Mirror', esc(t.mirrors.join('  ·  '))]);
  if (t.scheduledAt) rows.push(['Jadwal', formatDateTime(t.scheduledAt)]);
  rows.push(['Dibuat', formatDateTime(t.createdAt)]);
  if (t.startedAt)
    rows.push([
      'Durasi',
      formatDuration((t.completedAt ?? Date.now()) - t.startedAt),
    ]);
  if (t.mime) rows.push(['Tipe', esc(t.mime)]);
  if (t.fileExists && !t.demo)
    rows.push([
      'File',
      `tersimpan di storage/downloads/${esc(t.filename)} · ` +
        `<a class="btn-save" href="/api/files/${esc(t.id)}" download="${esc(t.filename)}">Simpan file…</a>`,
    ]);
  return (
    `<div class="task-detail" data-detail>` +
    rows
      .map(
        ([k, v]) =>
          `<div class="detail-row"><span class="detail-k">${k}</span><span class="detail-v">${v}</span></div>`
      )
      .join('') +
    segCells +
    `</div>`
  );
}

function renderTopbar() {
  // Pill kecepatan di topbar: dulu tidak pernah disentuh (selalu "0 B/s",
  // batas kecepatan tak pernah tampil) meski datanya tersedia tiap poll.
  const speedEl = $('speed-val');
  if (!speedEl) return;
  speedEl.textContent = formatSpeed(payload?.globalSpeedBps ?? 0);
  const s = payload?.settings;
  $('speed-limit').textContent =
    s && s.speedLimitKBps > 0 ? ` · dibatasi ${formatSpeed(s.speedLimitKBps * 1024)}` : '';
}

function renderAll() {
  renderNav();
  renderDashboard();
  renderList();
  renderTopbar();
}

/* ============ dialog: dasar ============ */

function openDialog(innerHtml) {
  const root = $('dialog-root');
  root.innerHTML =
    `<div class="overlay"><div class="dialog" role="dialog" aria-modal="true">${innerHtml}</div></div>`;
  const overlay = root.querySelector('.overlay');
  overlay.addEventListener('click', (e) => {
    if (e.target === overlay && !dialogBusy) closeDialog();
  });
  const closer = root.querySelector('.dialog-close');
  if (closer) closer.addEventListener('click', closeDialog);
  document.addEventListener('keydown', escListener);
  return root;
}

function escListener(e) {
  if (e.key === 'Escape' && !dialogBusy) closeDialog();
}

function closeDialog() {
  $('dialog-root').innerHTML = '';
  document.removeEventListener('keydown', escListener);
}

/* ============ dialog: unduhan baru ============ */

function openAdd() {
  const settings = payload?.settings;
  const connections = settings?.maxConnectionsPerFile ?? 8;
  openDialog(`
    <div class="dialog-head">
      <div class="dialog-title">Unduhan Baru</div>
      <button class="dialog-close" aria-label="Tutup">${icon('x', 16)}</button>
    </div>
    <div class="field">
      <label for="add-url">Alamat URL file atau halaman video</label>
      <div class="row-flex">
        <div class="search" style="flex:1">
          ${icon('link', 15)}
          <input id="add-url" placeholder="Tempel URL — video YouTube dsb. terdeteksi otomatis"
                 autocomplete="off" />
        </div>
        <button class="btn-secondary" id="add-detect"
                title="Deteksi video/audio dari URL">${icon('film', 15)}Deteksi</button>
        <button class="btn-primary" id="add-submit">Tambah</button>
      </div>
      <span class="hint warn" id="add-error" style="display:none"></span>
      <span class="hint" id="add-grabbing"
            style="display:none;align-items:center;gap:6px">${icon('spinner', 13)} Mendeteksi video/audio dari URL…</span>
      <span class="hint" id="add-preview" style="display:none"></span>
    </div>
    <div id="add-grabbed" style="display:none"></div>
    <div class="field">
      <button type="button" class="chip-btn" id="add-adv-toggle">▸ Opsi lanjutan</button>
      <div id="add-adv" style="display:none">
        <label for="add-mirrors" style="margin-top:10px;display:block">Mirror alternatif (opsional — dipisah spasi/koma)</label>
        <input id="add-mirrors" class="text-input"
               placeholder="https://mirror1.example/file.zip https://mirror2.example/file.zip" />
        <label for="add-schedule" style="margin-top:10px;display:block">Jadwal mulai otomatis (opsional)</label>
        <div class="row-flex">
          <input id="add-schedule" class="text-input" type="datetime-local" style="width:220px" />
          <button type="button" class="chip-btn" id="add-schedule-clear" style="display:none">Hapus jadwal</button>
        </div>
        <span class="hint">Mirror dirotasi otomatis saat segmen gagal; unduhan terjadwal
        menunggu di antrian hingga waktunya tiba.</span>
      </div>
    </div>
    <div class="field">
      <label>Contoh siap unduh</label>
      <div class="chips-row">
        ${EXAMPLES.map(
          (ex) =>
            `<button class="chip-btn" data-url="${esc(ex.url)}">${esc(ex.label)}</button>`
        ).join('')}
      </div>
      <span class="hint">URL publik dengan dukungan Range dapat dipecah hingga
      ${connections} segmen agar lebih cepat.</span>
    </div>
    <div class="dialog-divider">Uji tampilan tanpa internet</div>
    <div class="field">
      <label>Unduhan simulasi (demo)</label>
      <div class="chips-row">
        ${DEMOS.map(
          (d) =>
            `<button class="chip-btn" data-demo="${d.sizeMB}" data-name="${esc(d.name)}">${esc(d.label)}</button>`
        ).join('')}
      </div>
      <span class="hint">Demo memperlihatkan animasi multi-segmen tanpa benar-benar
      mengunduh (ukuran hingga ${formatBytes(512 * 1024 * 1024)}).</span>
    </div>`);

  const urlInput = $('add-url');
  const errEl = $('add-error');
  const prevEl = $('add-preview');
  const setErr = (m) => {
    errEl.textContent = m || '';
    errEl.style.display = m ? 'block' : 'none';
  };
  const updatePreview = () => {
    let filename = '';
    try {
      const u = new URL(urlInput.value.trim());
      filename = decodeURIComponent(
        u.pathname.split('/').filter(Boolean).pop() ?? ''
      );
    } catch {
      /* abaikan */
    }
    if (!filename || filename.startsWith('videoplayback')) {
      prevEl.style.display = 'none';
      return;
    }
    const cat = categorizeFile(filename);
    prevEl.innerHTML =
      `<span style="color:${categoryColor(cat)}">${icon(CATEGORY_ICONS[cat] ?? 'cube', 13)}</span>` +
      ` Terdeteksi: ${esc(filename)} — kategori <b style="color:${categoryColor(cat)}">${categoryLabel(cat)}</b>` +
      ` · hingga <b>${connections} koneksi paralel</b>`;
    prevEl.style.display = 'flex';
    prevEl.style.alignItems = 'center';
    prevEl.style.gap = '6px';
  };
  urlInput.addEventListener('input', () => {
    setErr('');
    clearGrab();
    updatePreview();
  });
  urlInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') void submitAdd();
  });
  // Auto-detect: tempel URL video → langsung tampilkan pilihan unduhan.
  urlInput.addEventListener('paste', (e) => {
    const text = (e.clipboardData?.getData('text') ?? '').trim();
    if (isProbablyUrl(text)) {
      e.preventDefault();
      urlInput.value = text;
      setErr('');
      updatePreview();
      void detectAdd();
    }
  });
  $('add-detect').addEventListener('click', () => void detectAdd());

  const advToggle = $('add-adv-toggle');
  advToggle.addEventListener('click', () => {
    const adv = $('add-adv');
    const show = adv.style.display === 'none';
    adv.style.display = show ? 'block' : 'none';
    advToggle.textContent = show ? '▾ Opsi lanjutan' : '▸ Opsi lanjutan';
  });

  const sched = $('add-schedule');
  sched.addEventListener('input', () => {
    $('add-schedule-clear').style.display = sched.value ? 'inline-flex' : 'none';
  });
  $('add-schedule-clear').addEventListener('click', () => {
    sched.value = '';
    $('add-schedule-clear').style.display = 'none';
  });

  $('add-submit').addEventListener('click', () => void submitAdd());
  document.querySelectorAll('[data-url]').forEach((b) =>
    b.addEventListener('click', () => void submitAdd(b.dataset.url))
  );
  document.querySelectorAll('[data-demo]').forEach((b) =>
    b.addEventListener('click', () =>
      void submitDemo(Number(b.dataset.demo), b.dataset.name)
    )
  );
  urlInput.focus();
}

/* ============ deteksi media (port flow Deteksi AddDialog v1) ============ */

function clearGrab() {
  const el = $('add-grabbed');
  if (el) {
    el.innerHTML = '';
    el.style.display = 'none';
  }
}

function sourceLabel(src) {
  switch (src) {
    case 'youtube': return 'YouTube';
    case 'twitter': return 'X/Twitter';
    case 'tiktok': return 'TikTok';
    case 'direct': return 'file langsung';
    default: return 'halaman web';
  }
}

async function detectAdd() {
  if (dialogBusy || grabbing) return;
  const url = $('add-url').value.trim();
  const errEl = $('add-error');
  const grabEl = $('add-grabbing');
  const setErr = (m) => {
    errEl.textContent = m || '';
    errEl.style.display = m ? 'block' : 'none';
  };
  setErr('');
  clearGrab();
  if (!isProbablyUrl(url)) {
    setErr('URL tidak valid. Harus diawali http:// atau https://');
    return;
  }
  grabbing = true;
  grabEl.style.display = 'flex';
  $('add-detect').disabled = true;
  $('add-submit').disabled = true;
  try {
    const res = await fetch('/api/grab', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url }),
    });
    const data = await res.json();
    if (!res.ok) {
      setErr(data.error ?? 'Gagal mendeteksi media');
      return;
    }
    if (!data.items?.length) {
      setErr('Tidak ada video/audio yang terdeteksi di URL ini.');
      return;
    }
    renderGrabbed(data);
  } catch {
    setErr('Tidak dapat menghubungi server untuk deteksi media');
  } finally {
    grabbing = false;
    grabEl.style.display = 'none';
    $('add-detect').disabled = false;
    $('add-submit').disabled = false;
  }
}

function renderGrabbed(g) {
  const el = $('add-grabbed');
  el.innerHTML = `
    <label>Hasil deteksi${g.title ? ` — ${esc(g.title)}` : ''}
      <span class="hint">(${sourceLabel(g.source)})</span></label>
    <div class="grab-list">
      ${g.items
        .map(
          (item, i) => `
        <div class="grab-item">
          <div class="grab-info">
            <div class="grab-label">${esc(item.label)}</div>
            <div class="grab-name" title="${esc(item.filename)}">${esc(item.filename)}</div>
          </div>
          <button class="btn-primary" data-grab-url="${esc(item.url)}"
                  data-grab-name="${esc(item.filename)}">Unduh</button>
        </div>`
        )
        .join('')}
    </div>
    ${(g.notes ?? [])
      .map((n) => `<span class="hint" style="display:block;margin-top:6px">${esc(n)}</span>`)
      .join('')}`;
  el.style.display = 'block';
  el.querySelectorAll('[data-grab-url]').forEach((b) =>
    b.addEventListener('click', () =>
      void submitAdd(b.dataset.grabUrl, b.dataset.grabName)
    )
  );
}

async function submitAdd(forcedUrl, forcedName) {
  if (dialogBusy) return; // cegah submit ganda (Enter/klik beruntun)
  const urlInput = $('add-url');
  const url = (forcedUrl ?? urlInput.value).trim();
  const errEl = $('add-error');
  const setErr = (m) => {
    errEl.textContent = m;
    errEl.style.display = m ? 'block' : 'none';
  };
  setErr('');
  if (!isProbablyUrl(url)) {
    setErr('URL tidak valid. Harus diawali http:// atau https://');
    return;
  }
  dialogBusy = true;
  try {
    const mirrors = ($('add-mirrors').value || '')
      .split(/[\s,]+/)
      .map((m) => m.trim())
      .filter((m) => /^https?:\/\//i.test(m));
    const schedVal = $('add-schedule').value;
    const scheduledAt = schedVal ? Date.parse(schedVal) : NaN;
    const res = await fetch('/api/tasks', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        url,
        ...(forcedName ? { filename: forcedName } : {}),
        ...(mirrors.length ? { mirrors } : {}),
        ...(Number.isFinite(scheduledAt) ? { scheduledAt } : {}),
      }),
    });
    const data = await res.json();
    if (!res.ok) {
      setErr(data.error ?? 'Gagal menambahkan unduhan');
      return;
    }
    toast(`Ditambahkan: ${data.task.filename}`, 'success');
    closeDialog();
  } catch {
    setErr('Tidak dapat menghubungi server');
  } finally {
    dialogBusy = false;
  }
}

async function submitDemo(sizeMB, name) {
  if (dialogBusy) return;
  const errEl = $('add-error');
  dialogBusy = true;
  try {
    const res = await fetch('/api/demo', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ sizeMB, name }),
    });
    if (!res.ok) {
      const data = await res.json().catch(() => ({}));
      errEl.textContent = data.error ?? 'Gagal membuat demo';
      errEl.style.display = 'block';
      return;
    }
    toast('Unduhan demo dibuat', 'success');
    closeDialog();
  } catch {
    errEl.textContent = 'Tidak dapat menghubungi server';
    errEl.style.display = 'block';
  } finally {
    dialogBusy = false;
  }
}

/* ============ dialog: pengaturan ============ */

function openSettings() {
  const s = payload?.settings;
  if (!s) return;
  let conn = s.maxConnectionsPerFile;
  let conc = s.maxConcurrentDownloads;
  let limit = s.speedLimitKBps;
  let rules = (s.siteRules ?? []).map((r) => ({ ...r }));
  dialogBusy = false;

  openDialog(`
    <div class="dialog-head">
      <div class="dialog-title">Pengaturan</div>
      <button class="dialog-close" aria-label="Tutup">${icon('x', 16)}</button>
    </div>
    <div class="field">
      <label>Koneksi paralel per file</label>
      <div class="slider-row">
        <input type="range" id="set-conn" min="1" max="32" step="1" value="${conn}" />
        <span class="slider-value" id="set-conn-v">${conn}x</span>
      </div>
      <span class="hint">Semakin banyak segmen, semakin cepat di server yang
      mendukung Range — persis keunggulan IDM.</span>
    </div>
    <div class="field">
      <label>Unduhan serentak</label>
      <div class="slider-row">
        <input type="range" id="set-conc" min="1" max="10" step="1" value="${conc}" />
        <span class="slider-value" id="set-conc-v">${conc} file</span>
      </div>
      <span class="hint">Unduhan lain otomatis masuk antrian hingga ada slot kosong.</span>
    </div>
    <div class="field">
      <label>Batas kecepatan global</label>
      <div class="chips-row" style="margin-bottom:8px" id="set-presets">
        ${LIMIT_PRESETS.map(
          (p) =>
            `<button class="chip-btn ${limit === p.value ? 'active' : ''}" data-limit="${p.value}">${p.label}</button>`
        ).join('')}
      </div>
      <div class="row-flex">
        <input id="set-limit" class="text-input" type="number" min="0" step="128"
               value="${limit}" style="width:160px" />
        <span class="hint">KB/s — isi 0 untuk tanpa batas</span>
      </div>
    </div>
    <div class="field">
      <label>Aturan per-situs</label>
      <div id="set-rules"></div>
      <div class="chips-row" style="margin-top:6px">
        <button class="chip-btn" id="set-rule-add">+ Tambah aturan</button>
      </div>
      <span class="hint">Untuk situs yang menolak unduhan manager: kocokan akhir host
      (github.com mencakup api.github.com); maks koneksi menimpa slider global.</span>
    </div>
    <span class="hint warn" id="set-error" style="display:none"></span>
    <div class="dialog-foot">
      <button class="btn-ghost" id="set-cancel">Batal</button>
      <button class="btn-primary" id="set-save">Simpan</button>
    </div>`);

  $('set-conn').addEventListener('input', (e) => {
    conn = Number(e.target.value);
    $('set-conn-v').textContent = `${conn}x`;
  });
  $('set-conc').addEventListener('input', (e) => {
    conc = Number(e.target.value);
    $('set-conc-v').textContent = `${conc} file`;
  });
  const drawPresets = () => {
    document.querySelectorAll('[data-limit]').forEach((b) =>
      b.classList.toggle('active', Number(b.dataset.limit) === limit)
    );
  };
  document.querySelectorAll('[data-limit]').forEach((b) =>
    b.addEventListener('click', () => {
      limit = Number(b.dataset.limit);
      $('set-limit').value = limit;
      drawPresets();
    })
  );
  $('set-limit').addEventListener('input', (e) => {
    limit = Math.max(0, Number(e.target.value) || 0);
    drawPresets();
  });

  const rulesWrap = $('set-rules');
  const drawRules = () => {
    if (rules.length === 0) {
      rulesWrap.innerHTML =
        '<span class="hint">Belum ada aturan — semua situs memakai pengaturan global.</span>';
      return;
    }
    rulesWrap.innerHTML = rules
      .map(
        (r, i) => `
      <div class="row-flex" style="margin-bottom:6px;flex-wrap:wrap">
        <input class="text-input" data-r="${i}" data-f="host" placeholder="host (mis. github.com)"
               value="${esc(r.host ?? '')}" style="flex:2;min-width:140px" />
        <input class="text-input" data-r="${i}" data-f="userAgent" placeholder="User-Agent khusus"
               value="${esc(r.userAgent ?? '')}" style="flex:3;min-width:160px" />
        <input class="text-input" data-r="${i}" data-f="referer" placeholder="Referer"
               value="${esc(r.referer ?? '')}" style="flex:2;min-width:130px" />
        <input class="text-input" data-r="${i}" data-f="maxConnections" type="number" min="1" max="32"
               placeholder="maks koneksi" value="${r.maxConnections ?? ''}" style="width:110px" />
        <button class="act-btn danger" data-del="${i}" title="Hapus aturan"
                aria-label="Hapus aturan ${esc(r.host || i + 1)}">${icon('x', 14)}</button>
      </div>`
      )
      .join('');
    rulesWrap.querySelectorAll('[data-r]').forEach((inp) =>
      inp.addEventListener('input', () => {
        const i = Number(inp.dataset.r);
        const f = inp.dataset.f;
        if (f === 'maxConnections') {
          rules[i].maxConnections = inp.value ? Number(inp.value) : undefined;
        } else {
          rules[i][f] = inp.value || undefined;
        }
      })
    );
    rulesWrap.querySelectorAll('[data-del]').forEach((b) =>
      b.addEventListener('click', () => {
        rules = rules.filter((_, k) => k !== Number(b.dataset.del));
        drawRules();
      })
    );
  };
  drawRules();
  $('set-rule-add').addEventListener('click', () => {
    rules.push({ host: '' });
    drawRules();
  });

  $('set-cancel').addEventListener('click', closeDialog);
  $('set-save').addEventListener('click', async () => {
    if (dialogBusy) return;
    dialogBusy = true;
    const errEl = $('set-error');
    try {
      const res = await fetch('/api/settings', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          maxConnectionsPerFile: conn,
          maxConcurrentDownloads: conc,
          speedLimitKBps: limit,
          siteRules: rules.filter((r) => (r.host ?? '').trim()),
        }),
      });
      if (res.ok) {
        toast('Pengaturan tersimpan', 'success');
        closeDialog();
      } else {
        const data = await res.json().catch(() => ({}));
        errEl.textContent = data.error ?? 'Gagal menyimpan pengaturan';
        errEl.style.display = 'block';
      }
    } catch {
      errEl.textContent = 'Tidak dapat menghubungi server';
      errEl.style.display = 'block';
    } finally {
      dialogBusy = false;
    }
  });
}

/* ============ tema & wiring ============ */

function applyTheme(t) {
  theme = t;
  document.documentElement.dataset.theme = t;
  localStorage.setItem('kilat-theme', t);
  $('btn-theme').innerHTML = icon(t === 'dark' ? 'sun' : 'moon', 15);
  $('btn-theme').title = t === 'dark' ? 'Mode terang' : 'Mode gelap';
}

function init() {
  // ikon statis di kerangka
  document.querySelectorAll('[data-icon]').forEach((el) => {
    el.innerHTML = icon(el.dataset.icon, Number(el.dataset.size ?? 19));
  });
  $('btn-settings').innerHTML = icon('settings', 15);
  $('btn-menu').innerHTML = icon('layers', 16);

  const saved =
    (typeof localStorage !== 'undefined' && localStorage.getItem('kilat-theme')) ||
    'dark';
  applyTheme(saved);
  $('btn-theme').addEventListener('click', () =>
    applyTheme(theme === 'dark' ? 'light' : 'dark')
  );
  $('btn-settings').addEventListener('click', openSettings);
  $('btn-add').addEventListener('click', openAdd);
  $('btn-menu').addEventListener('click', () => {
    const open = $('sidebar').classList.toggle('open');
    $('scrim').classList.toggle('show', open);
  });
  $('scrim').addEventListener('click', () => {
    $('sidebar').classList.remove('open');
    $('scrim').classList.remove('show');
  });
  $('q').addEventListener('input', (e) => {
    query = e.target.value;
    renderDashboard();
    renderList();
  });

  // Delegasi klik di level dokumen: panel detail dirender ulang terus-menerus,
  // jadi pendengar dipasang sekali dan tetap berlaku untuk render berikutnya.
  document.addEventListener('click', (e) => {
    const save = e.target.closest?.('a.btn-save');
    if (save && shellInvoke) {
      // Shell desktop → dialog simpan native; alih-alih unduhan ala browser.
      e.preventDefault();
      const m = (save.getAttribute('href') || '').match(/\/api\/files\/([^/?#]+)/);
      if (m)
        void saveViaShell(
          save,
          decodeURIComponent(m[1]),
          save.getAttribute('download') || 'unduhan'
        );
      return;
    }
    const ext = e.target.closest?.('a.ext-link');
    if (ext && shellInvoke) {
      // Tautan eksternal → browser sistem, jangan webview baru.
      e.preventDefault();
      openExternal(ext.href);
    }
  });
  // Klik tengah pada tautan eksternal juga ke browser sistem.
  document.addEventListener('auxclick', (e) => {
    if (e.button !== 1) return;
    const ext = e.target.closest?.('a.ext-link');
    if (ext && shellInvoke) {
      e.preventDefault();
      openExternal(ext.href);
    }
  });
  // window.open dari kode UI dialihkan ke browser sistem saat di shell.
  if (shellInvoke) {
    const passthrough = window.open.bind(window);
    window.open = (url, target, features) => {
      const u = String(url ?? '');
      if (
        (target === undefined || target === '_blank') &&
        (u.startsWith('http://') || u.startsWith('https://'))
      ) {
        openExternal(u);
        return null;
      }
      return passthrough(url, target, features);
    };
  }

  void poll();
  setInterval(renderList, 1000); // refresh durasi/ETA tiap detik
}

document.addEventListener('DOMContentLoaded', init);
