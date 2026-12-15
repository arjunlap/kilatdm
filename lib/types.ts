export type TaskStatus =
  | 'queued'
  | 'connecting'
  | 'downloading'
  | 'paused'
  | 'completed'
  | 'failed'
  | 'canceled';

export interface Segment {
  /** Offset awal byte segmen ini di dalam file */
  start: number;
  /** Offset akhir (inklusif); -1 berarti sampai selesai (ukuran tak diketahui) */
  end: number;
  /** Jumlah byte yang sudah diterima segmen ini */
  received: number;
}

/** Aturan khusus per situs (UA/Referer/header/maks koneksi) */
export interface SiteRule {
  /** Host yang cocok (kocokan akhir, mis. "github.com" juga mencocokkan "api.github.com") */
  host: string;
  userAgent?: string;
  referer?: string;
  headers?: Record<string, string>;
  maxConnections?: number;
}

export interface Settings {
  /** Jumlah koneksi paralel per file (1-32), seperti IDM */
  maxConnectionsPerFile: number;
  /** Maksimal unduhan berjalan bersamaan */
  maxConcurrentDownloads: number;
  /** Batas kecepatan global dalam KB/s; 0 = tanpa batas */
  speedLimitKBps: number;
  /** Aturan per-situs (UA/Referer/header/maks koneksi) */
  siteRules: SiteRule[];
}

/** Bentuk task yang aman dikirim ke klien (tanpa field runtime) */
export interface PublicTask {
  id: string;
  url: string;
  /** URL mirror alternatif (dirotasi otomatis saat segmen gagal) */
  mirrors?: string[];
  filename: string;
  category: string;
  status: TaskStatus;
  totalBytes: number;
  receivedBytes: number;
  speedBps: number;
  segments: Segment[];
  connections: number;
  supportsRange: boolean;
  mime?: string;
  error?: string;
  /** Diagnosa kegagalan berbahasa Indonesia (saran konkret) */
  diagnosis?: string;
  demo: boolean;
  createdAt: number;
  startedAt?: number;
  completedAt?: number;
  /** Jadwal mulai otomatis (epoch ms); task menunggu di antrian hingga waktunya */
  scheduledAt?: number;
  fileExists: boolean;
}

export interface Totals {
  active: number;
  queued: number;
  completed: number;
  completedToday: number;
  bytesCompleted: number;
  bytesDownloaded: number;
  failed: number;
}

export interface TasksPayload {
  tasks: PublicTask[];
  settings: Settings;
  history: number[];
  globalSpeedBps: number;
  totals: Totals;
  serverTime: number;
}
