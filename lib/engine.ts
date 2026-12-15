import fs from 'fs';
import fsp from 'fs/promises';
import path from 'path';
import crypto from 'crypto';
import { Agent, request as undiciRequest } from 'undici';
import { categorizeFile, ensureExtension } from './categories';
import { assertPublicUrl, assertPublicUrlSync } from './grabber';
import type { PublicTask, Segment, Settings, SiteRule, TaskStatus, Totals } from './types';

// Direktori data: KILAT_DATA_DIR (aplikasi desktop) atau cwd (mode web)
const STORAGE_DIR = path.join(process.env.KILAT_DATA_DIR || process.cwd(), 'storage');
const DOWNLOADS_DIR = path.join(STORAGE_DIR, 'downloads');
const TASKS_FILE = path.join(STORAGE_DIR, 'tasks.json');

const UA =
  'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36 KilatDM/1.0';

const MIN_SEGMENT_BYTES = 512 * 1024; // di bawah ini tidak dipecah
const MAX_CONNECTIONS = 32;
const STALL_TIMEOUT_MS = 120_000;

const HEADERS: Record<string, string> = {
  'User-Agent': UA,
  Accept: '*/*',
  'Accept-Language': 'id,en;q=0.8',
};

/** Kumpulan soket keep-alive: koneksi TCP/TLS dipakai ulang antar segmen & retry. */
const httpAgent = new Agent({
  connections: 64,
  pipelining: 1,
  keepAliveTimeout: 10_000,
  keepAliveMaxTimeout: 60_000,
  connect: { timeout: 15_000 },
  headersTimeout: 25_000,
  bodyTimeout: 20_000, // putuskan aliran yang diam >20 dtk agar segmen di-retry
});

interface RuntimeTask {
  id: string;
  url: string;
  mirrors?: string[];
  filename: string;
  category: string;
  status: TaskStatus;
  totalBytes: number; // -1 = tidak diketahui
  receivedBytes: number;
  speedBps: number;
  segments: Segment[];
  connections: number;
  supportsRange: boolean;
  mime?: string;
  error?: string;
  demo: boolean;
  demoSpeedBps: number;
  createdAt: number;
  startedAt?: number;
  completedAt?: number;
  scheduledAt?: number;
  diagnosis?: string;
  filePath?: string;
  // runtime saja (tidak dipersist)
  gen: number;
  rr: number;
  controllers: AbortController[];
  handle: fsp.FileHandle | null;
  lastSampleBytes: number;
  stallSince: number;
}

interface PersistShape {
  settings: Settings;
  tasks: Array<Partial<RuntimeTask>>;
}

type AttemptOutcome =
  | { ok: 'done' }
  | { ok: 'incomplete'; err?: Error }
  | { ok: 'limited'; err: Error }
  | { ok: 'transient'; err: Error };

function describeFetchError(e: unknown): string {
  const err = e as Error & { cause?: { code?: string; message?: string } };
  const cause = err.cause;
  if (cause?.code) return `Koneksi gagal (${cause.code})`;
  if (cause?.message) return `Koneksi gagal (${cause.message})`;
  return err.message || 'Koneksi gagal';
}

/** Diagnosa kegagalan berbahasa Indonesia: pola pesan → saran konkret. */
export function diagnose(message: string): string {
  const m = message.toLowerCase();
  if (m.includes('getaddrinfo') || m.includes('enotfound') || m.includes('dns')) {
    return 'DNS gagal — periksa koneksi internet atau pengaturan DNS; bila situs diblokir ISP, coba VPN atau mirror.';
  }
  if (m.includes('waktu tunggu habis') || m.includes('etimedout') || m.includes('timeout')) {
    return 'Koneksi timeout — jaringan lambat/tidak stabil atau server sibuk; kurangi jumlah koneksi atau coba lagi nanti.';
  }
  if (m.includes('econnrefused')) {
    return 'Server menolak koneksi — port tertutup atau firewall; periksa juga antivirus lokal.';
  }
  if (m.includes('econnreset') || m.includes('terputus') || m.includes('aliran')) {
    return 'Koneksi direset di tengah jalan — jaringan tidak stabil; kurangi koneksi, gunakan kabel, atau mirror alternatif.';
  }
  if (m.includes('cert') || m.includes('tls') || m.includes('ssl')) {
    return 'Sertifikat TLS bermasalah — periksa tanggal/jam sistem, proxy, atau antivirus yang menyisipkan sertifikat.';
  }
  if (m.includes('http 403')) {
    return 'Server menolak (403) — biasanya butuh User-Agent/Referer khusus; atur di Aturan Situs atau gunakan mirror.';
  }
  if (m.includes('http 429')) {
    return 'Dibatasi server (429) — terlalu banyak permintaan; kurangi koneksi per file dan coba lagi.';
  }
  if (m.includes('http 5') || m.includes('server sibuk')) {
    return 'Server sibuk/gagal (5xx) — coba lagi nanti atau gunakan mirror.';
  }
  if (m.includes('gagal menulis') || m.includes('permission') || m.includes('akses ditolak')) {
    return 'Gagal menulis berkas — periksa izin folder unduhan dan sisa ruang disk.';
  }
  if (m.includes('ssrf')) {
    return 'URL menuju jaringan internal — engine menolak demi keamanan; gunakan URL publik.';
  }
  return 'Lihat pesan kesalahan di atas; coba ulangi, gunakan mirror, atau periksa jaringan.';
}

function clamp(v: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, v));
}

function sanitizeFilename(name: string): string {
  let n = name.trim();
  try {
    n = decodeURIComponent(n);
  } catch {
    /* biarkan apa adanya */
  }
  n = n.replace(/[/\\:*?"<>|\r\n\t]/g, '_').replace(/\s+/g, ' ').trim();
  if (!n) n = 'unduhan';
  return n.slice(0, 150);
}

function filenameFromUrl(url: string): string {
  try {
    const u = new URL(url);
    const base = u.pathname.split('/').filter(Boolean).pop() ?? '';
    let name = base ? sanitizeFilename(base) : '';
    const stem = name.replace(/\.[a-z0-9]{1,5}$/i, '');
    // nama generik tanpa makna (mis. __down, download) -> pakai hostname
    const generic =
      !stem || /^(download|file|index|__down|get|dl|attachment)$/i.test(stem);
    if (generic) {
      const host = u.hostname.replace(/^www\./, '').replace(/[._-]+$/g, '');
      const ext = name.includes('.') ? name.slice(name.lastIndexOf('.')) : '';
      name = `${host}-${new Date().toISOString().slice(0, 10)}${ext || '.bin'}`;
    }
    return name;
  } catch {
    return 'unduhan';
  }
}

interface ProbeResult {
  size: number;
  acceptRanges: boolean;
  mime?: string;
  filename?: string;
}

interface HttpResponse {
  statusCode: number;
  headers: Record<string, string | string[] | undefined>;
  body: Awaited<ReturnType<typeof undiciRequest>>['body'];
}

/** Wrapper undici dengan redirect manual (maks 5 hop) + cek SSRF per hop. */
async function httpRequest(
  url: string,
  opts: {
    method?: string;
    headers?: Record<string, string>;
    signal?: AbortSignal;
  } = {}
): Promise<HttpResponse> {
  let current = url;
  for (let hop = 0; hop < 6; hop++) {
    // URL publik bisa me-redirect ke host internal — tolak tiap hop
    assertPublicUrlSync(current);
    const res = await undiciRequest(current, {
      method: opts.method ?? 'GET',
      headers: opts.headers,
      dispatcher: httpAgent,
      signal: opts.signal,
    });
    if (
      [301, 302, 303, 307, 308].includes(res.statusCode) &&
      hop < 5
    ) {
      const loc = headerGet(res.headers, 'location');
      res.body.dump().catch(() => {});
      if (!loc) break;
      current = new URL(loc, current).toString();
      continue;
    }
    return {
      statusCode: res.statusCode,
      headers: res.headers,
      body: res.body,
    };
  }
  throw new Error('Terlalu banyak redirect');
}

async function probeUrl(
  url: string,
  headers: Record<string, string>
): Promise<ProbeResult> {
  // 1) coba HEAD
  try {
    const res = await httpRequest(url, {
      method: 'HEAD',
      headers,
      signal: AbortSignal.timeout(15_000),
    });
    if (res.statusCode >= 200 && res.statusCode < 300) {
      const probe = headersToProbe(res.headers);
      res.body.dump().catch(() => {});
      return probe;
    }
    res.body.dump().catch(() => {});
  } catch {
    /* lanjut ke fallback */
  }

  // 2) fallback: GET dengan Range 0-0
  try {
    const res = await httpRequest(url, {
      headers: { ...headers, Range: 'bytes=0-0' },
      signal: AbortSignal.timeout(20_000),
    });
    const probe = headersToProbe(res.headers);
    if (res.statusCode === 206) {
      probe.acceptRanges = true;
      res.body.dump().catch(() => {}); // body hanya ±1 byte
    } else {
      // server mengabaikan Range dan mengirim file utuh — jangan hisap bandwidth
      try {
        res.body.destroy();
      } catch {
        /* abaikan */
      }
    }
    return probe;
  } catch (e) {
    throw new Error(
      `Tidak bisa mengakses URL: ${describeFetchError(e)}`
    );
  }
}

function headerGet(h: Record<string, string | string[] | undefined>, key: string): string {
  const v = h[key];
  if (Array.isArray(v)) return v[0] ?? '';
  return v ?? '';
}

function headersToProbe(h: Record<string, string | string[] | undefined>): ProbeResult {
  const len = parseInt(headerGet(h, 'content-length') ?? '', 10);
  const cr = headerGet(h, 'content-range'); // contoh: bytes 0-0/12345
  let size = Number.isFinite(len) ? len : -1;
  if (cr) {
    const total = parseInt(cr.split('/')[1] ?? '', 10);
    if (Number.isFinite(total)) size = total;
  }
  const ar = (headerGet(h, 'accept-ranges') ?? '').toLowerCase();
  const cd = headerGet(h, 'content-disposition') ?? '';
  let filename: string | undefined;
  const star = /filename\*\s*=\s*UTF-8''([^;]+)/i.exec(cd);
  if (star) {
    try {
      filename = sanitizeFilename(decodeURIComponent(star[1]));
    } catch {
      /* abaikan */
    }
  }
  if (!filename) {
    const plain = /filename\s*=\s*"?([^";]+)"?/i.exec(cd);
    if (plain) filename = sanitizeFilename(plain[1]);
  }
  return {
    size,
    acceptRanges: ar.includes('bytes'),
    mime: headerGet(h, 'content-type') || undefined,
    filename,
  };
}

export class DownloadEngine {
  tasks = new Map<string, RuntimeTask>();
  history: number[] = [];
  settings: Settings = {
    maxConnectionsPerFile: 8,
    maxConcurrentDownloads: 3,
    speedLimitKBps: 0,
    siteRules: [],
  };
  private allowance = Infinity;
  private saveTimer: NodeJS.Timeout | null = null;

  constructor() {
    fs.mkdirSync(DOWNLOADS_DIR, { recursive: true });
    this.loadPersisted();
    setInterval(() => this.sampleTick(), 1000).unref();
    setInterval(() => this.demoTick(), 250).unref();
  }

  // ---------- persistensi ----------

  private loadPersisted() {
    try {
      if (!fs.existsSync(TASKS_FILE)) return;
      const raw = JSON.parse(fs.readFileSync(TASKS_FILE, 'utf-8')) as PersistShape;
      if (raw.settings) {
        this.settings = {
          maxConnectionsPerFile: clamp(raw.settings.maxConnectionsPerFile ?? 8, 1, MAX_CONNECTIONS),
          maxConcurrentDownloads: clamp(raw.settings.maxConcurrentDownloads ?? 3, 1, 10),
          speedLimitKBps: clamp(raw.settings.speedLimitKBps ?? 0, 0, 10_000_000),
          siteRules: Array.isArray(raw.settings.siteRules) ? raw.settings.siteRules : [],
        };
      }
      const now = Date.now();
      for (const t of raw.tasks ?? []) {
        if (!t.id || !t.url) continue;
        let status = (t.status ?? 'paused') as TaskStatus;
        if (status === 'downloading' || status === 'connecting' || status === 'queued') {
          status = 'paused'; // server baru nyala, lanjutkan manual
        }
        const rt: RuntimeTask = {
          ...(t as RuntimeTask),
          status,
          speedBps: 0,
          gen: 0,
          rr: 0,
          controllers: [],
          handle: null,
          lastSampleBytes: t.receivedBytes ?? 0,
          stallSince: now,
          demoSpeedBps: t.demoSpeedBps ?? 0,
        };
        if (rt.demo) rt.demoSpeedBps = rt.demoSpeedBps || (4 + Math.random() * 8) * 1024 * 1024;
        this.tasks.set(rt.id, rt);
      }
    } catch (e) {
      console.error('[engine] gagal memuat tasks.json:', e);
    }
  }

  private persist(immediate = false) {
    const doSave = () => {
      this.saveTimer = null;
      try {
        const payload: PersistShape = {
          settings: this.settings,
          tasks: [...this.tasks.values()].map((t) => ({
            id: t.id,
            url: t.url,
            mirrors: t.mirrors,
            filename: t.filename,
            category: t.category,
            status: t.status,
            totalBytes: t.totalBytes,
            receivedBytes: t.receivedBytes,
            segments: t.segments,
            connections: t.connections,
            supportsRange: t.supportsRange,
            mime: t.mime,
            error: t.error,
            demo: t.demo,
            demoSpeedBps: t.demoSpeedBps,
            createdAt: t.createdAt,
            startedAt: t.startedAt,
            completedAt: t.completedAt,
            scheduledAt: t.scheduledAt,
            diagnosis: t.diagnosis,
            filePath: t.filePath,
          })),
        };
        const tmp = TASKS_FILE + '.tmp';
        fs.writeFileSync(tmp, JSON.stringify(payload));
        fs.renameSync(tmp, TASKS_FILE); // atomik: crash di tengah save tidak merusak histori lama
      } catch (e) {
        console.error('[engine] gagal menyimpan tasks.json:', e);
      }
    };
    if (immediate) {
      if (this.saveTimer) clearTimeout(this.saveTimer);
      doSave();
      return;
    }
    if (this.saveTimer) return;
    this.saveTimer = setTimeout(doSave, 800);
  }

  // ---------- sampling kecepatan / watchdog ----------

  private sampleTick() {
    // isi ulang kuota pembatas kecepatan
    this.allowance = this.settings.speedLimitKBps
      ? this.settings.speedLimitKBps * 1024
      : Infinity;

    let global = 0;
    const now = Date.now();
    for (const t of this.tasks.values()) {
      if (t.status !== 'downloading') {
        if (t.status !== 'paused' && t.status !== 'queued' && t.status !== 'connecting') t.speedBps = 0;
        continue;
      }
      if (t.demo) {
        global += t.speedBps;
        continue;
      }
      const delta = Math.max(0, t.receivedBytes - t.lastSampleBytes);
      t.lastSampleBytes = t.receivedBytes;
      t.speedBps = t.speedBps > 0 ? t.speedBps * 0.4 + delta * 0.6 : delta;
      global += t.speedBps;
      if (delta > 0) t.stallSince = now;
      else if (now - t.stallSince > STALL_TIMEOUT_MS) {
        void this.failTask(t, 'Koneksi macet (tidak ada data >2 mnt)');
      }
    }
    this.history.push(global);
    if (this.history.length > 180) this.history.shift();
    this.ensureQueue();
  }

  private demoTick() {
    const now = Date.now();
    const demoAktif = [...this.tasks.values()].filter(
      (x) => x.demo && x.status === 'downloading'
    ).length;
    for (const t of this.tasks.values()) {
      if (!t.demo || t.status !== 'downloading') continue;
      if (!t.demoSpeedBps) t.demoSpeedBps = (4 + Math.random() * 8) * 1024 * 1024;
      let inc =
        (t.demoSpeedBps / 4) * (0.75 + Math.random() * 0.5);
      if (this.settings.speedLimitKBps > 0) {
        // kuota limiter dibagi rata antar semua task demo aktif (bukan per task)
        inc = Math.min(
          inc,
          (this.settings.speedLimitKBps * 1024) / 4 / Math.max(1, demoAktif)
        );
      }
      const remaining = t.totalBytes - t.receivedBytes;
      inc = Math.min(inc, Math.max(0, remaining));
      // distribusikan ke segmen secara tidak merata agar terlihat hidup
      const open = t.segments.filter((s) => {
        const len = s.end < 0 ? Infinity : s.end - s.start + 1;
        return s.received < len;
      });
      if (open.length === 0 && remaining <= 0) {
        this.completeTask(t);
        continue;
      }
      let left = inc;
      const weights = open.map(() => 0.5 + Math.random());
      const wSum = weights.reduce((a, b) => a + b, 0) || 1;
      open.forEach((s, i) => {
        const len = s.end < 0 ? Infinity : s.end - s.start + 1;
        const cap = Math.max(0, len - s.received);
        let piece = (inc * weights[i]) / wSum;
        piece = Math.min(piece, cap, left);
        if (!Number.isFinite(piece) || piece < 0) piece = 0;
        s.received += piece;
        left -= piece;
        t.receivedBytes += piece;
      });
      t.stallSince = now;
      t.speedBps = t.speedBps > 0 ? t.speedBps * 0.5 + inc * 4 * 0.5 : inc * 4;
      // snap: hindari sisa floating-point yang tak pernah mencapai total
      if (
        t.totalBytes > 0 &&
        (t.totalBytes - t.receivedBytes < 1024 || t.receivedBytes >= t.totalBytes)
      ) {
        t.receivedBytes = t.totalBytes;
        for (const s of t.segments) {
          const len = s.end < 0 ? Infinity : s.end - s.start + 1;
          if (Number.isFinite(len)) s.received = len;
        }
        this.completeTask(t);
      }
    }
  }

  // ---------- API publik engine ----------

  async addReal(
    url: string,
    opts?: { filename?: string; mirrors?: string[]; scheduledAt?: number }
  ): Promise<PublicTask> {
    const clean = url.trim();
    if (!/^https?:\/\//i.test(clean)) {
      throw new Error('URL harus diawali http:// atau https://');
    }
    if (clean.length > 2048) {
      throw new Error('URL terlalu panjang (maks 2048 karakter)');
    }
    // Mirror opsional: divalidasi, duplikat dibuang (maks 4 mirror)
    const urls = [clean];
    for (const m of (opts?.mirrors ?? []).slice(0, 4)) {
      const mm = (m ?? '').trim();
      if (/^https?:\/\//i.test(mm) && mm.length <= 2048 && !urls.includes(mm)) {
        urls.push(mm);
      }
    }
    // SSRF: localhost/LAN/metadata cloud tidak boleh dijangkau engine
    for (const u of urls) {
      await assertPublicUrl(u);
    }
    // probe: coba URL utama, lalu mirror (yang pertama bisa dijangkau)
    let probe: ProbeResult | undefined;
    let lastErr: unknown;
    for (const u of urls) {
      try {
        probe = await probeUrl(u, this.headersFor(u));
        break;
      } catch (e) {
        lastErr = e;
      }
    }
    if (!probe) {
      throw new Error((lastErr as Error)?.message ?? 'Tidak bisa mengakses URL');
    }

    // Nama file dari hasil grabber (video YouTube dll.) atau dari probe server.
    const rawName =
      opts?.filename
        ? sanitizeFilename(opts.filename)
        : probe.filename || filenameFromUrl(clean);
    const filename = ensureExtension(rawName, probe.mime);
    const category = categorizeFile(filename, probe.mime);
    const unique = this.uniqueFilename(filename);

    const task: RuntimeTask = {
      id: crypto.randomUUID(),
      url: urls[0],
      mirrors: urls.length > 1 ? urls.slice(1) : undefined,
      filename: unique,
      category,
      status: 'queued',
      totalBytes: probe.size,
      receivedBytes: 0,
      speedBps: 0,
      segments: [],
      connections: 1,
      supportsRange: probe.acceptRanges && probe.size > 0,
      mime: probe.mime,
      demo: false,
      demoSpeedBps: 0,
      createdAt: Date.now(),
      scheduledAt: opts?.scheduledAt,
      gen: 0,
      rr: 0,
      controllers: [],
      handle: null,
      lastSampleBytes: 0,
      stallSince: Date.now(),
      filePath: path.join(DOWNLOADS_DIR, unique),
    };
    this.tasks.set(task.id, task);
    this.persist();
    this.ensureQueue();
    return this.toPublic(task);
  }

  addDemo(sizeMB: number, name?: string): PublicTask {
    const total = Math.max(1, Math.round(sizeMB)) * 1024 * 1024;
    const base = sanitizeFilename(name || `contoh-${Math.round(sizeMB)}mb.dat`);
    const filename = ensureExtension(base, 'application/octet-stream');
    const n = clamp(
      Math.min(this.settings.maxConnectionsPerFile, Math.max(1, Math.floor(total / (1024 * 1024)))),
      1,
      MAX_CONNECTIONS
    );
    const segments = this.splitSegments(total, n);
    const task: RuntimeTask = {
      id: crypto.randomUUID(),
      url: 'demo://kilatdm/simulasi',
      filename,
      category: categorizeFile(filename),
      status: 'queued',
      totalBytes: total,
      receivedBytes: 0,
      speedBps: 0,
      segments,
      connections: n,
      supportsRange: true,
      demo: true,
      demoSpeedBps: (3 + Math.random() * 9) * 1024 * 1024,
      createdAt: Date.now(),
      gen: 0,
      rr: 0,
      controllers: [],
      handle: null,
      lastSampleBytes: 0,
      stallSince: Date.now(),
    };
    this.tasks.set(task.id, task);
    this.persist();
    this.ensureQueue();
    return this.toPublic(task);
  }

  private uniqueFilename(name: string): string {
    let candidate = name;
    let i = 1;
    while (this.nameTaken(candidate)) {
      const dot = name.lastIndexOf('.');
      candidate =
        dot > 0 ? `${name.slice(0, dot)} (${i})${name.slice(dot)}` : `${name} (${i})`;
      i++;
    }
    return candidate;
  }

  private nameTaken(name: string): boolean {
    for (const t of this.tasks.values()) {
      if (t.filename === name) return true;
    }
    return fs.existsSync(path.join(DOWNLOADS_DIR, name));
  }

  action(id: string, action: string): PublicTask {
    const t = this.tasks.get(id);
    if (!t) throw new Error('Unduhan tidak ditemukan');
    switch (action) {
      case 'pause':
        this.pauseTask(t);
        break;
      case 'resume':
        this.resumeTask(t);
        break;
      case 'cancel':
        if (t.status === 'completed') break; // cancel pada task selesai tak boleh menghapus filenya
        this.cancelTask(t);
        break;
      case 'retry':
        this.retryTask(t);
        break;
      case 'remove':
        this.removeTask(t);
        return { removed: true } as unknown as PublicTask;
      default:
        throw new Error('Aksi tidak dikenal');
    }
    this.persist();
    return this.toPublic(t);
  }

  updateSettings(s: Partial<Settings>): Settings {
    if (typeof s.maxConnectionsPerFile === 'number')
      this.settings.maxConnectionsPerFile = clamp(Math.round(s.maxConnectionsPerFile), 1, MAX_CONNECTIONS);
    if (typeof s.maxConcurrentDownloads === 'number')
      this.settings.maxConcurrentDownloads = clamp(Math.round(s.maxConcurrentDownloads), 1, 10);
    if (typeof s.speedLimitKBps === 'number')
      this.settings.speedLimitKBps = clamp(Math.round(s.speedLimitKBps), 0, 10_000_000);
    if (Array.isArray(s.siteRules)) {
      // normalisasi: buang host kosong, kocokan akhir host, batasi jumlah koneksi
      this.settings.siteRules = s.siteRules
        .filter((r) => r && typeof r.host === 'string' && r.host.trim())
        .map((r) => ({
          host: r.host
            .trim()
            .replace(/^\.+/, '')
            .replace(/\.+$/, '')
            .toLowerCase(),
          ...(r.userAgent ? { userAgent: String(r.userAgent) } : {}),
          ...(r.referer ? { referer: String(r.referer) } : {}),
          ...(r.headers && Object.keys(r.headers).length ? { headers: r.headers } : {}),
          ...(typeof r.maxConnections === 'number' && r.maxConnections > 0
            ? { maxConnections: clamp(Math.round(r.maxConnections), 1, MAX_CONNECTIONS) }
            : {}),
        }));
    }
    this.persist(true);
    return { ...this.settings };
  }

  getSettings(): Settings {
    return { ...this.settings };
  }

  /** Cari aturan per-situs untuk host (kocokan akhir domain). */
  ruleForHost(host: string): SiteRule | undefined {
    return this.settings.siteRules.find(
      (r) => host === r.host || host.endsWith(`.${r.host}`)
    );
  }

  /** Header dasar + penimpaan aturan per-situs (UA/Referer/header ekstra). */
  headersFor(url: string): Record<string, string> {
    const h = { ...HEADERS };
    try {
      const host = new URL(url).hostname.toLowerCase();
      const rule = this.ruleForHost(host);
      if (rule) {
        if (rule.userAgent) h['User-Agent'] = rule.userAgent;
        if (rule.referer) h['Referer'] = rule.referer;
        if (rule.headers) Object.assign(h, rule.headers);
      }
    } catch {
      /* URL tak valid — pakai header dasar */
    }
    return h;
  }

  // ---------- transisi status ----------

  private ensureQueue() {
    const active = [...this.tasks.values()].filter(
      (t) => t.status === 'downloading' || t.status === 'connecting'
    ).length;
    if (active >= this.settings.maxConcurrentDownloads) return;
    const now = Date.now();
    const queued = [...this.tasks.values()]
      .filter(
        (t) =>
          t.status === 'queued' &&
          (!t.scheduledAt || t.scheduledAt <= now) // penjadwal: mulai setelah waktunya
      )
      .sort((a, b) => a.createdAt - b.createdAt);
    const slots = this.settings.maxConcurrentDownloads - active;
    for (const t of queued.slice(0, slots)) {
      void this.begin(t).catch((e) =>
        console.error('[engine] begin error:', e)
      );
    }
  }

  private splitSegments(total: number, n: number): Segment[] {
    if (total <= 0 || n <= 1) return [{ start: 0, end: total - 1, received: 0 }];
    const per = Math.floor(total / n);
    const segs: Segment[] = [];
    let pos = 0;
    for (let i = 0; i < n; i++) {
      const len = i === n - 1 ? total - pos : per;
      segs.push({ start: pos, end: pos + len - 1, received: 0 });
      pos += len;
    }
    return segs;
  }

  private async begin(t: RuntimeTask): Promise<void> {
    if (t.demo) {
      t.status = 'downloading';
      t.startedAt = t.startedAt || Date.now();
      this.persist();
      return;
    }
    t.status = 'connecting';
    t.error = undefined;
    t.diagnosis = undefined;
    const gen = ++t.gen;
    t.controllers = [];
    try {
      const fresh = t.segments.length === 0;
      if (fresh) {
        // aturan per-situs bisa menimpa jumlah koneksi global
        const ruleMax = this.ruleForHost(new URL(t.url).hostname.toLowerCase())
          ?.maxConnections;
        const n = t.supportsRange
          ? clamp(
              Math.min(
                ruleMax ?? this.settings.maxConnectionsPerFile,
                Math.max(1, Math.floor(t.totalBytes / MIN_SEGMENT_BYTES))
              ),
              1,
              MAX_CONNECTIONS
            )
          : 1;
        t.segments = this.splitSegments(t.totalBytes, n);
        t.connections = n;
      }
      if (!t.handle) {
        const h = await fsp.open(t.filePath!, fresh ? 'w' : 'r+');
        if (fresh && t.totalBytes > 0) {
          await h.truncate(t.totalBytes); // pre-alokasi agar disk penuh terdeteksi
        }
        if (gen !== t.gen) {
          // dipause/cancel saat menyiapkan — tutup handle, jangan bocorkan fd
          try {
            await h.close();
          } catch {
            /* abaikan */
          }
          return;
        }
        t.handle = h;
      }
      if (gen !== t.gen) return; // dipause/cancel saat menyiapkan
      t.status = 'downloading';
      t.startedAt = t.startedAt || Date.now();
      t.stallSince = Date.now();
      t.lastSampleBytes = t.receivedBytes;
      this.persist();

      await this.downloadWithPool(t, gen);
      if (gen !== t.gen) return; // task sudah dipause/dibatalkan
      this.completeTask(t);
    } catch (e) {
      if (gen !== t.gen) return;
      await this.failTask(t, (e as Error).message);
    }
  }

  /**
   * Mengunduh semua segmen dengan kumpulan koneksi dinamis:
   * jumlah koneksi yang benar-benar aktif menyesuaikan batas server
   * (mengecil saat HTTP 429/5xx, tumbuh kembali saat stabil).
   */
  private async downloadWithPool(t: RuntimeTask, gen: number): Promise<void> {
    const handle = t.handle;
    if (!handle) throw new Error('File handle tertutup');
    const max = Math.max(1, t.connections);
    const pool = {
      active: max,
      max,
      inflight: 0,
      lastLimitAt: 0,
      lastGrowAt: 0,
    };

    const worker = async (seg: Segment, idx: number): Promise<void> => {
      const segLen = seg.end < 0 ? Infinity : seg.end - seg.start + 1;
      const complete = () =>
        seg.end >= 0 ? seg.received >= segLen : false;
      if (complete()) return;

      // stagger: jangan buka semua koneksi serentak
      if (idx > 0) {
        await new Promise((r) => setTimeout(r, Math.min(idx * 120, 900)));
        if (gen !== t.gen) return;
      }

      let attempts = 0;
      let lastErr: Error | null = null;
      let progressBefore = seg.received;

      for (;;) {
        if (gen !== t.gen) return;
        if (complete()) return;
        attempts++;
        if (attempts > 14) {
          throw lastErr ?? new Error('Segmen gagal berulang kali');
        }

        // tunggu slot pada kumpulan koneksi
        for (;;) {
          if (gen !== t.gen) return;
          if (pool.inflight < pool.active) break;
          await new Promise((r) => setTimeout(r, 140));
        }
        pool.inflight++;
        let outcome: AttemptOutcome;
        try {
          outcome = await this.attemptStream(t, seg, gen, handle);
        } finally {
          pool.inflight--;
        }
        if (gen !== t.gen) return;
        if (outcome.ok === 'done') return;

        if (outcome.ok === 'limited') {
          pool.active = Math.max(1, pool.active - 1);
          pool.lastLimitAt = Date.now();
          lastErr = outcome.err;
        } else {
          lastErr = outcome.err ?? new Error('Koneksi terputus');
        }

        // ada kemajuan -> reset penghitung percobaan
        if (seg.received > progressBefore) {
          attempts = 0;
          progressBefore = seg.received;
        }
        // tumbuhkan kembali jumlah koneksi bila server sudah stabil
        if (
          pool.active < pool.max &&
          Date.now() - pool.lastLimitAt > 10_000 &&
          Date.now() - pool.lastGrowAt > 6_000
        ) {
          pool.active++;
          pool.lastGrowAt = Date.now();
        }

        const waitMs = outcome.ok === 'limited' ? 1500 : 600 * Math.min(attempts, 4);
        await new Promise((r) => setTimeout(r, waitMs));
      }
    };

    await Promise.all(t.segments.map((seg, i) => worker(seg, i)));
  }

  /** Satu percobaan koneksi untuk satu segmen (fetch + tulis ke disk). */
  private async attemptStream(
    t: RuntimeTask,
    seg: Segment,
    gen: number,
    handle: fsp.FileHandle
  ): Promise<AttemptOutcome> {
    let pos = seg.start + seg.received;
    if (seg.end >= 0 && pos > seg.end) return { ok: 'done' };

    const ac = new AbortController();
    t.controllers.push(ac);
    try {
      // rotasi URL round-robin: utama + mirror, ganti tiap percobaan
      const urls = [t.url, ...(t.mirrors ?? [])];
      const url = urls[t.rr++ % urls.length];
      const headers = this.headersFor(url);
      if (t.supportsRange && seg.end >= 0) {
        headers.Range = `bytes=${pos}-${seg.end}`;
      } else if (t.supportsRange && pos > 0) {
        headers.Range = `bytes=${pos}-`;
      }

      let res: HttpResponse;
      try {
        res = await httpRequest(url, {
          headers,
          signal: ac.signal,
        });
      } catch (e) {
        if (gen !== t.gen) return { ok: 'done' };
        return { ok: 'transient', err: new Error(describeFetchError(e)) };
      }

      const status = res.statusCode;
      if (status < 200 || status >= 300) {
        if (status === 416) {
          const cr = headerGet(res.headers, 'content-range'); // "bytes */<ukuran>"
          const real = parseInt(cr.split('/')[1] ?? '', 10);
          res.body.dump().catch(() => {});
          if (Number.isFinite(real) && t.totalBytes > 0 && real !== t.totalBytes) {
            // file di server berubah sejak probe → ekor sparse nol = korup
            throw new Error(
              `Ukuran file berubah di server (${t.totalBytes} → ${real} byte). Hapus lalu unduh ulang.`
            );
          }
          return { ok: 'done' };
        }
        res.body.dump().catch(() => {});
        if (status === 429 || status === 408 || status >= 500) {
          return {
            ok: 'limited',
            err: new Error(`Server sibuk (HTTP ${status})`),
          };
        }
        throw new Error(`Server menolak permintaan (HTTP ${status})`);
      }

      const segLen = seg.end < 0 ? Infinity : seg.end - seg.start + 1;
      const hardEnd = seg.end < 0 ? Number.POSITIVE_INFINITY : seg.end;
      // Validasi Range: body non-206 = file utuh dari byte 0.
      // Hanya segmen pertama yang masih kosong boleh menyerapnya — segmen
      // lain menulis di offset salah = korupsi diam-diam.
      const ranged = seg.start > 0 || pos > seg.start;
      if (status !== 206 && ranged) {
        try {
          res.body.destroy();
        } catch {
          /* abaikan */
        }
        return {
          ok: 'transient',
          err: new Error('Server mengabaikan Range (HTTP 200)'),
        };
      }
      try {
        for await (const chunk of res.body) {
          if (gen !== t.gen) {
            ac.abort();
            res.body.destroy();
            return { ok: 'done' };
          }
          if (Number.isFinite(this.allowance)) {
            while (this.allowance <= 0) {
              if (gen !== t.gen) {
                ac.abort();
                res.body.destroy();
                return { ok: 'done' };
              }
              // menunggu kuota limiter ≠ koneksi macet: segarkan stallSince
              // agar watchdog tidak mengeksekusi task yang sehat
              t.stallSince = Date.now();
              await new Promise((r) => setTimeout(r, 100));
            }
          }
          const buf = chunk as Buffer;
          if (!buf || buf.length === 0) continue;
          if (gen !== t.gen) {
            ac.abort();
            res.body.destroy();
            return { ok: 'done' };
          }
          const room = hardEnd - pos + 1; // jangan pernah menulis lewat batas segmen
          if (room <= 0) break;
          const n = Math.min(buf.length, room);
          await handle.write(buf, 0, n, pos);
          pos += n;
          seg.received += n;
          t.receivedBytes += n;
          if (Number.isFinite(this.allowance)) this.allowance -= n;
          t.stallSince = Date.now();
        }
      } catch (e) {
        if (gen !== t.gen) return { ok: 'done' };
        try {
          res.body.destroy();
        } catch {
          /* abaikan */
        }
        return { ok: 'transient', err: new Error(describeFetchError(e)) };
      }

      if (seg.end >= 0 && seg.received < segLen - 0.5) {
        return {
          ok: 'incomplete',
          err: new Error('Koneksi terputus di tengah segmen'),
        };
      }
      return { ok: 'done' };
    } finally {
      const idx = t.controllers.indexOf(ac);
      if (idx >= 0) t.controllers.splice(idx, 1);
      try {
        ac.abort();
      } catch {
        /* abaikan */
      }
    }
  }

  private pauseTask(t: RuntimeTask) {
    if (!['downloading', 'connecting', 'queued'].includes(t.status)) return;
    ++t.gen;
    for (const ac of t.controllers) {
      try {
        ac.abort();
      } catch {
        /* abaikan */
      }
    }
    t.controllers = [];
    t.status = 'paused';
    t.speedBps = 0;
    // lepaskan referensi handle secara SINKRON agar resume langsung membuka
    // handle baru; close lama berjalan di belakang (mencegah race pause→resume
    // yang memakai handle yang sedang ditutup → EBADF palsu)
    const h = t.handle;
    t.handle = null;
    if (h) {
      void h.close().catch(() => {
        /* abaikan */
      });
    }
  }

  private resumeTask(t: RuntimeTask) {
    if (!['paused', 'queued'].includes(t.status)) return;
    if (!t.demo && (t.segments?.length ?? 0) > 0 && !fs.existsSync(t.filePath ?? '')) {
      // file parsial hilang (dihapus manual); mulai dari nol, bukan ENOENT
      t.receivedBytes = 0;
      t.segments = [];
      t.lastSampleBytes = 0;
    }
    t.status = 'queued';
    t.error = undefined;
    t.diagnosis = undefined;
    t.lastSampleBytes = t.receivedBytes;
    this.ensureQueue();
  }

  private retryTask(t: RuntimeTask) {
    if (!['failed', 'canceled'].includes(t.status)) return;
    t.error = undefined;
    t.diagnosis = undefined;
    if (!t.demo && !fs.existsSync(t.filePath ?? '')) {
      // file parsial hilang; mulai dari nol
      t.receivedBytes = 0;
      t.segments = [];
      t.lastSampleBytes = 0;
    }
    t.status = 'queued';
    this.ensureQueue();
  }

  private cancelTask(t: RuntimeTask) {
    ++t.gen;
    for (const ac of t.controllers) {
      try {
        ac.abort();
      } catch {
        /* abaikan */
      }
    }
    t.controllers = [];
    t.status = 'canceled';
    t.speedBps = 0;
    // reset progres sinkron: retry setelah cancel selalu mulai dari nol,
    // sehingga retry cepat tidak mewarisi segmen lama ke file yang dihapus
    if (!t.demo) {
      t.segments = [];
      t.receivedBytes = 0;
      t.lastSampleBytes = 0;
    }
    const h = t.handle;
    t.handle = null;
    if (h) {
      void h.close().catch(() => {
        /* abaikan */
      });
    }
    if (!t.demo && t.filePath) {
      try {
        fs.unlinkSync(t.filePath); // sinkron: menutup celah retry-selagi-unlink
      } catch {
        /* file belum dibuat, atau (Windows) masih terkunci handle —
           retry akan membuka 'w' dan memotong ulang */
      }
    }
  }

  removeTask(t: RuntimeTask) {
    this.cancelTask(t);
    this.tasks.delete(t.id);
    this.persist();
  }

  private async failTask(t: RuntimeTask, message: string) {
    // jangan menimpa status yang sudah berubah (pause/cancel/selesai)
    if (['paused', 'canceled', 'completed'].includes(t.status)) return;
    const gen = ++t.gen;
    void gen;
    for (const ac of t.controllers) {
      try {
        ac.abort();
      } catch {
        /* abaikan */
      }
    }
    t.controllers = [];
    t.status = 'failed';
    t.error = message;
    t.diagnosis = diagnose(message);
    t.speedBps = 0;
    const h = t.handle;
    t.handle = null;
    try {
      if (h) await h.close();
    } catch {
      /* abaikan */
    }
    this.persist();
    this.ensureQueue();
  }

  private completeTask(t: RuntimeTask) {
    t.status = 'completed';
    t.receivedBytes = t.totalBytes > 0 ? t.totalBytes : t.receivedBytes;
    if (t.totalBytes > 0) {
      for (const s of t.segments) {
        const len = s.end < 0 ? Infinity : s.end - s.start + 1;
        if (Number.isFinite(len)) s.received = len;
      }
    }
    t.completedAt = Date.now();
    t.speedBps = 0;
    const h = t.handle;
    t.handle = null;
    if (h) {
      void h.close().catch(() => {
        /* abaikan */
      });
    }
    this.persist();
    this.ensureQueue();
  }

  // ---------- serialisasi & statistik ----------

  toPublic(t: RuntimeTask): PublicTask {
    return {
      id: t.id,
      url: t.url,
      ...(t.mirrors?.length ? { mirrors: t.mirrors } : {}),
      filename: t.filename,
      category: t.category,
      status: t.status,
      totalBytes: t.totalBytes,
      receivedBytes: t.receivedBytes,
      speedBps: t.speedBps,
      segments: t.segments,
      connections: t.connections,
      supportsRange: t.supportsRange,
      mime: t.mime,
      error: t.error,
      diagnosis: t.diagnosis,
      demo: t.demo,
      createdAt: t.createdAt,
      startedAt: t.startedAt,
      completedAt: t.completedAt,
      scheduledAt: t.scheduledAt,
      fileExists: t.demo ? false : !!t.filePath && fs.existsSync(t.filePath),
    };
  }

  listTasks(): PublicTask[] {
    return [...this.tasks.values()].map((t) => this.toPublic(t));
  }

  globalSpeed(): number {
    let g = 0;
    for (const t of this.tasks.values()) {
      if (t.status === 'downloading') g += t.speedBps;
    }
    return g;
  }

  totals(): Totals {
    const startOfDay = new Date();
    startOfDay.setHours(0, 0, 0, 0);
    let active = 0;
    let queued = 0;
    let completed = 0;
    let completedToday = 0;
    let bytesCompleted = 0;
    let bytesDownloaded = 0;
    let failed = 0;
    for (const t of this.tasks.values()) {
      if (t.status === 'downloading' || t.status === 'connecting') active++;
      else if (t.status === 'queued') queued++;
      else if (t.status === 'completed') {
        completed++;
        bytesCompleted += t.receivedBytes;
        if ((t.completedAt ?? 0) >= startOfDay.getTime()) completedToday++;
      } else if (t.status === 'failed') failed++;
      bytesDownloaded += t.receivedBytes;
    }
    return {
      active,
      queued,
      completed,
      completedToday,
      bytesCompleted,
      bytesDownloaded,
      failed,
    };
  }

  /** Ekspor setelan + daftar tugas untuk cadangan (selaras /api/backup v2). */
  exportBackup() {
    return {
      exportedAt: Date.now(),
      settings: this.getSettings(),
      tasks: this.listTasks(),
    };
  }
}

// Singleton tahan HMR: satu engine untuk seluruh proses server
const g = globalThis as unknown as { __kilatEngine?: DownloadEngine };
if (!g.__kilatEngine) {
  g.__kilatEngine = new DownloadEngine();
}
export const engine = g.__kilatEngine;
