'use client';

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { PublicTask, Settings, TasksPayload } from '@/lib/types';
import { CATEGORIES } from '@/lib/categories';
import { formatBytes, formatSpeed, statusLabel } from '@/lib/format';
import SpeedChart from '@/components/SpeedChart';
import TaskItem from '@/components/TaskItem';
import AddDialog from '@/components/AddDialog';
import SettingsDialog from '@/components/SettingsDialog';
import {
  CATEGORY_ICONS,
  IconBolt,
  IconCheck,
  IconClock,
  IconDatabase,
  IconGauge,
  IconLayers,
  IconMoon,
  IconPlus,
  IconSearch,
  IconSettings,
  IconSun,
  IconX,
} from '@/components/icons';

type Filter =
  | { kind: 'all' }
  | { kind: 'status'; status: string }
  | { kind: 'category'; key: string };

const STATUS_FILTERS: Array<{ status: string; label: string }> = [
  { status: 'downloading', label: 'Aktif' },
  { status: 'queued', label: 'Antrian' },
  { status: 'paused', label: 'Dijeda' },
  { status: 'completed', label: 'Selesai' },
  { status: 'failed', label: 'Gagal' },
];

const STATUS_ORDER: Record<string, number> = {
  downloading: 0,
  connecting: 0,
  queued: 1,
  paused: 2,
  failed: 3,
  canceled: 4,
  completed: 5,
};

interface Toast {
  id: number;
  msg: string;
  kind: 'info' | 'error' | 'success';
}

export default function Home() {
  const [payload, setPayload] = useState<TasksPayload | null>(null);
  const [filter, setFilter] = useState<Filter>({ kind: 'all' });
  const [query, setQuery] = useState('');
  const [showAdd, setShowAdd] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [sidebarOpen, setSidebarOpen] = useState(false);
  const [theme, setTheme] = useState<'dark' | 'light'>('dark');
  const [tick, setTick] = useState(0);
  const toastId = useRef(0);

  // polling data setiap 700ms
  useEffect(() => {
    let alive = true;
    let timer: ReturnType<typeof setTimeout>;
    const pull = async () => {
      try {
        const res = await fetch('/api/tasks', { cache: 'no-store' });
        const data = await res.json();
        if (res.ok && alive) setPayload(data);
      } catch {
        /* server belum siap; coba lagi */
      }
      if (alive) timer = setTimeout(pull, 700);
    };
    void pull();
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, []);

  // pengdetik durasi ETA/durasi berjalan
  useEffect(() => {
    const i = setInterval(() => setTick((t) => t + 1), 1000);
    return () => clearInterval(i);
  }, []);

  // tema
  useEffect(() => {
    const saved = (localStorage.getItem('kilat-theme') as 'dark' | 'light') || 'dark';
    setTheme(saved);
  }, []);

  const toggleTheme = () => {
    const next = theme === 'dark' ? 'light' : 'dark';
    setTheme(next);
    localStorage.setItem('kilat-theme', next);
    document.documentElement.dataset.theme = next;
  };

  const toast = useCallback((msg: string, kind: Toast['kind'] = 'info') => {
    const id = ++toastId.current;
    setToasts((t) => [...t, { id, msg, kind }]);
    setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), 3200);
  }, []);

  const doAction = useCallback(
    async (id: string, action: string) => {
      try {
        const res = await fetch(`/api/tasks/${id}`, {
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
    },
    [toast]
  );

  const tasks = payload?.tasks ?? [];
  const settings: Settings | null = payload?.settings ?? null;

  const counts = useMemo(() => {
    const c: Record<string, number> = {};
    for (const t of tasks) {
      c[t.status] = (c[t.status] ?? 0) + 1;
      c[`cat:${t.category}`] = (c[`cat:${t.category}`] ?? 0) + 1;
    }
    return c;
  }, [tasks]);

  const filtered = useMemo(() => {
    let list = tasks;
    if (filter.kind === 'status') {
      if (filter.status === 'downloading') {
        list = list.filter(
          (t) => t.status === 'downloading' || t.status === 'connecting'
        );
      } else {
        list = list.filter((t) => t.status === filter.status);
      }
    } else if (filter.kind === 'category') {
      list = list.filter((t) => t.category === filter.key);
    }
    const q = query.trim().toLowerCase();
    if (q) {
      list = list.filter(
        (t) =>
          t.filename.toLowerCase().includes(q) ||
          t.url.toLowerCase().includes(q)
      );
    }
    const sortKey = (t: PublicTask) => {
      if (t.status === 'completed') return -(t.completedAt ?? 0);
      return -(STATUS_ORDER[t.status] ?? 9) * 1e13 - t.createdAt;
    };
    return [...list].sort((a, b) => sortKey(a) - sortKey(b));
    // tick ikut agar durasi berjalan ter-refresh
  }, [tasks, filter, query, tick]);

  const totals = payload?.totals;
  const globalSpeed = payload?.globalSpeedBps ?? 0;
  const history = payload?.history ?? [];

  const filterTitle =
    filter.kind === 'all'
      ? 'Semua unduhan'
      : filter.kind === 'status'
        ? STATUS_FILTERS.find((s) => s.status === filter.status)?.label ??
          statusLabel(filter.status)
        : CATEGORIES.find((c) => c.key === filter.key)?.label ?? 'Kategori';

  const activeTasks = tasks.filter(
    (t) => t.status === 'downloading' || t.status === 'connecting'
  );
  const showDashboard = filter.kind === 'all' && !query;

  return (
    <div className="app">
      <aside className={`sidebar ${sidebarOpen ? 'open' : ''}`}>
        <div className="logo">
          <div className="logo-mark">
            <IconBolt size={19} />
          </div>
          <div>
            <div className="logo-name">
              Kilat<span>DM</span>
            </div>
            <div className="logo-sub">DOWNLOAD ACCELERATOR</div>
          </div>
        </div>

        <button
          className={`nav-item ${filter.kind === 'all' ? 'active' : ''}`}
          onClick={() => {
            setFilter({ kind: 'all' });
            setSidebarOpen(false);
          }}
        >
          <IconLayers size={16} />
          Semua Unduhan
          <span className="nav-count">{tasks.length}</span>
        </button>

        {STATUS_FILTERS.map((s) => (
          <button
            key={s.status}
            className={`nav-item ${
              filter.kind === 'status' && filter.status === s.status ? 'active' : ''
            }`}
            onClick={() => {
              setFilter({ kind: 'status', status: s.status });
              setSidebarOpen(false);
            }}
          >
            {s.status === 'completed' ? (
              <IconCheck size={16} />
            ) : s.status === 'failed' ? (
              <IconX size={16} />
            ) : s.status === 'downloading' ? (
              <IconGauge size={16} />
            ) : s.status === 'paused' || s.status === 'queued' ? (
              <IconClock size={16} />
            ) : (
              <IconDatabase size={16} />
            )}
            {s.label}
            <span className="nav-count">{counts[s.status] ?? 0}</span>
          </button>
        ))}

        <div className="nav-label">Kategori</div>
        {CATEGORIES.map((cat) => {
          const Icon = CATEGORY_ICONS[cat.key] ?? CATEGORY_ICONS.lainnya;
          const n = counts[`cat:${cat.key}`] ?? 0;
          return (
            <button
              key={cat.key}
              className={`nav-item ${
                filter.kind === 'category' && filter.key === cat.key ? 'active' : ''
              }`}
              onClick={() => {
                setFilter({ kind: 'category', key: cat.key });
                setSidebarOpen(false);
              }}
            >
              <span style={{ color: cat.color, display: 'grid', placeItems: 'center' }}>
                <Icon size={15} />
              </span>
              {cat.label}
              <span className="nav-count">{n}</span>
            </button>
          );
        })}

        <div className="sidebar-foot">
          <button
            className="foot-btn"
            onClick={toggleTheme}
            title={theme === 'dark' ? 'Mode terang' : 'Mode gelap'}
          >
            {theme === 'dark' ? <IconSun size={15} /> : <IconMoon size={15} />}
          </button>
          <button
            className="foot-btn"
            onClick={() => setShowSettings(true)}
            title="Pengaturan"
          >
            <IconSettings size={15} />
          </button>
          <span className="foot-version">v1.0</span>
        </div>
      </aside>

      <main className="main">
        <header className="topbar">
          <button
            className="foot-btn menu-toggle"
            onClick={() => setSidebarOpen((v) => !v)}
            aria-label={sidebarOpen ? 'Tutup menu' : 'Buka menu'}
            aria-expanded={sidebarOpen}
          >
            <IconLayers size={16} />
          </button>
          <div className="search">
            <IconSearch size={15} />
            <input
              placeholder="Cari nama file atau URL…"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </div>

          <div className={`speed-pill ${globalSpeed > 0 ? 'live' : ''}`}>
            <span className="bolt">
              <IconBolt size={14} />
            </span>
            {formatSpeed(globalSpeed)}
            {settings && settings.speedLimitKBps > 0 && (
              <span style={{ fontWeight: 400, color: 'var(--text-3)' }}>
                / batas {formatSpeed(settings.speedLimitKBps * 1024)}
              </span>
            )}
          </div>

          <button className="btn-primary" onClick={() => setShowAdd(true)}>
            <IconPlus size={16} />
            Unduhan Baru
          </button>
        </header>

        <div className="content">
          {showDashboard && (
            <>
              <div className="stats">
                <div className="stat-card">
                  <div className="stat-top">
                    <span
                      className="stat-icon"
                      style={{ background: 'rgba(34,211,238,.12)', color: '#22d3ee' }}
                    >
                      <IconBolt size={15} />
                    </span>
                    Kecepatan total
                  </div>
                  <div className="stat-value">{formatSpeed(globalSpeed)}</div>
                  <div className="stat-sub">
                    {settings && settings.speedLimitKBps > 0
                      ? `dibatasi ${formatSpeed(settings.speedLimitKBps * 1024)}`
                      : 'tanpa batas kecepatan'}
                  </div>
                </div>

                <div className="stat-card">
                  <div className="stat-top">
                    <span
                      className="stat-icon"
                      style={{ background: 'rgba(129,140,248,.14)', color: '#818cf8' }}
                    >
                      <IconGauge size={15} />
                    </span>
                    Sedang aktif
                  </div>
                  <div className="stat-value">{totals?.active ?? 0}</div>
                  <div className="stat-sub">
                    antrian: {totals?.queued ?? 0} · gagal: {totals?.failed ?? 0}
                  </div>
                </div>

                <div className="stat-card">
                  <div className="stat-top">
                    <span
                      className="stat-icon"
                      style={{ background: 'rgba(52,211,153,.14)', color: '#34d399' }}
                    >
                      <IconCheck size={15} />
                    </span>
                    Selesai hari ini
                  </div>
                  <div className="stat-value">{totals?.completedToday ?? 0}</div>
                  <div className="stat-sub">
                    total selesai: {totals?.completed ?? 0} file
                  </div>
                </div>

                <div className="stat-card">
                  <div className="stat-top">
                    <span
                      className="stat-icon"
                      style={{ background: 'rgba(251,191,36,.14)', color: '#fbbf24' }}
                    >
                      <IconDatabase size={15} />
                    </span>
                    Total data diterima
                  </div>
                  <div className="stat-value">
                    {formatBytes(totals?.bytesDownloaded ?? 0, 0)}
                  </div>
                  <div className="stat-sub">
                    {formatBytes(totals?.bytesCompleted ?? 0, 0)} tersimpan selesai
                  </div>
                </div>
              </div>

              <div className="chart-card">
                <div className="chart-head">
                  <span className="chart-title">Grafik kecepatan</span>
                  <span className="chart-note">
                    {activeTasks.length > 0
                      ? `${activeTasks.length} unduhan berjalan`
                      : 'tidak ada unduhan berjalan'}{' '}
                    · 2 menit terakhir
                  </span>
                </div>
                <SpeedChart history={history} />
              </div>
            </>
          )}

          <div className="section-head">
            <span className="section-title">
              {query ? `Hasil pencarian "${query}"` : filterTitle}
            </span>
            <span className="section-count">
              {filtered.length} item
              {settings && ` · ${settings.maxConnectionsPerFile} koneksi/file · ${settings.maxConcurrentDownloads} serentak`}
            </span>
          </div>

          {filtered.length === 0 ? (
            <div className="empty">
              <div className="empty-icon">
                <IconPlus size={26} />
              </div>
              <div className="empty-title">
                {query
                  ? 'Tidak ada hasil'
                  : tasks.length === 0
                    ? 'Belum ada unduhan'
                    : 'Tidak ada di kategori ini'}
              </div>
              <div className="empty-sub">
                {tasks.length === 0
                  ? 'Tempel URL file untuk mulai mengunduh dengan akselerasi multi-koneksi, atau coba unduhan demo untuk melihat tampilannya.'
                  : 'Coba pilih filter lain atau hapus kata kunci pencarian.'}
              </div>
              {tasks.length === 0 && !query && (
                <div className="empty-actions">
                  <button className="btn-primary" onClick={() => setShowAdd(true)}>
                    <IconPlus size={15} />
                    Unduhan pertama
                  </button>
                </div>
              )}
            </div>
          ) : (
            <div className="task-list">
              {filtered.map((t) => (
                <TaskItem key={t.id} task={t} onAction={doAction} />
              ))}
            </div>
          )}
        </div>
      </main>

      {showAdd && settings && (
        <AddDialog
          connections={settings.maxConnectionsPerFile}
          onClose={() => setShowAdd(false)}
          onAdded={(msg, isError) => toast(msg, isError ? 'error' : 'success')}
        />
      )}

      {showSettings && settings && (
        <SettingsDialog
          settings={settings}
          onClose={() => setShowSettings(false)}
          onSaved={(msg) => toast(msg, 'success')}
        />
      )}

      <div className="toasts">
        {toasts.map((t) => (
          <div key={t.id} className={`toast ${t.kind}`}>
            {t.msg}
          </div>
        ))}
      </div>
    </div>
  );
}
