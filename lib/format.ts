export function formatBytes(n: number, digits = 1): string {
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

export function formatSpeed(bps: number): string {
  if (!Number.isFinite(bps) || bps <= 0) return '0 B/s';
  return `${formatBytes(bps, 1)}/s`;
}

export function formatEta(remainingBytes: number, bps: number): string {
  if (!Number.isFinite(remainingBytes) || remainingBytes <= 0) return '-';
  if (!Number.isFinite(bps) || bps <= 0) return '-';
  const sec = Math.ceil(remainingBytes / bps);
  if (sec < 60) return `${sec} dtk`;
  if (sec < 3600) return `${Math.floor(sec / 60)} mnt ${sec % 60} dtk`;
  if (sec < 86400) return `${Math.floor(sec / 3600)} jam ${Math.floor((sec % 3600) / 60)} mnt`;
  return `${Math.floor(sec / 86400)} hr`;
}

export function formatDuration(ms: number): string {
  if (ms <= 0) return '-';
  const sec = Math.floor(ms / 1000);
  if (sec < 60) return `${sec} dtk`;
  if (sec < 3600) return `${Math.floor(sec / 60)} mnt ${sec % 60} dtk`;
  return `${Math.floor(sec / 3600)} jam ${Math.floor((sec % 3600) / 60)} mnt`;
}

export function formatClock(ts: number): string {
  if (!ts) return '-';
  return new Date(ts).toLocaleTimeString('id-ID', {
    hour: '2-digit',
    minute: '2-digit',
  });
}

export function formatDateTime(ts: number): string {
  if (!ts) return '-';
  return new Date(ts).toLocaleString('id-ID', {
    day: '2-digit',
    month: 'short',
    hour: '2-digit',
    minute: '2-digit',
  });
}

export function isProbablyUrl(s: string): boolean {
  const t = s.trim();
  if (!/^https?:\/\//i.test(t)) return false;
  try {
    const u = new URL(t);
    return !!u.hostname && u.hostname.includes('.');
  } catch {
    return false;
  }
}

export function statusLabel(s: string): string {
  switch (s) {
    case 'queued':
      return 'Antrian';
    case 'connecting':
      return 'Menghubungkan';
    case 'downloading':
      return 'Mengunduh';
    case 'paused':
      return 'Dijeda';
    case 'completed':
      return 'Selesai';
    case 'failed':
      return 'Gagal';
    case 'canceled':
      return 'Dibatalkan';
    default:
      return s;
  }
}
