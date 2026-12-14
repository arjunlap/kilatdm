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

export interface Settings {
  /** Jumlah koneksi paralel per file (1-32), seperti IDM */
  maxConnectionsPerFile: number;
  /** Maksimal unduhan berjalan bersamaan */
  maxConcurrentDownloads: number;
  /** Batas kecepatan global dalam KB/s; 0 = tanpa batas */
  speedLimitKBps: number;
}

/** Bentuk task yang aman dikirim ke klien (tanpa field runtime) */
export interface PublicTask {
  id: string;
  url: string;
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
  demo: boolean;
  createdAt: number;
  startedAt?: number;
  completedAt?: number;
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
