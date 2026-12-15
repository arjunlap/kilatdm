'use client';

import { useEffect, useMemo, useState } from 'react';
import { categorizeFile, categoryColor, categoryLabel } from '@/lib/categories';
import { formatBytes, isProbablyUrl } from '@/lib/format';
import type { GrabOption, GrabResult } from '@/lib/grabber';
import { CATEGORY_ICONS, IconFilm, IconLink, IconSpinner, IconX } from './icons';

interface Props {
  connections: number;
  onClose: () => void;
  onAdded: (msg: string, isError?: boolean) => void;
}

const EXAMPLES = [
  {
    label: 'Cloudflare · 10 MB',
    url: 'https://speed.cloudflare.com/__down?bytes=10485760',
  },
  {
    label: 'OVH · 10 MB',
    url: 'https://proof.ovh.net/files/10Mb.dat',
  },
  {
    label: 'OVH · 100 MB',
    url: 'https://proof.ovh.net/files/100Mb.dat',
  },
  {
    label: 'GitHub README',
    url: 'https://raw.githubusercontent.com/git/git/master/README.md',
  },
];

const DEMOS = [
  { label: 'Video demo · 256 MB', sizeMB: 256, name: 'trailer-kilat-4k.mp4' },
  { label: 'Arsip demo · 512 MB', sizeMB: 512, name: 'backup-proyek-2026.zip' },
  { label: 'Musik demo · 24 MB', sizeMB: 24, name: 'album-favorit.flac' },
];

export default function AddDialog({ connections, onClose, onAdded }: Props) {
  const [url, setUrl] = useState('');
  const [busy, setBusy] = useState(false);
  const [grabbing, setGrabbing] = useState(false);
  const [grabbed, setGrabbed] = useState<GrabResult | null>(null);
  const [error, setError] = useState('');
  const [showAdv, setShowAdv] = useState(false);
  const [mirrors, setMirrors] = useState('');
  const [schedule, setSchedule] = useState('');

  // Escape menutup dialog (keyboard-friendly)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  const preview = useMemo(() => {
    const raw = url.trim();
    let filename = '';
    try {
      const u = new URL(raw);
      filename = decodeURIComponent(u.pathname.split('/').filter(Boolean).pop() ?? '');
    } catch {
      /* abaikan */
    }
    if (!filename || filename.startsWith('videoplayback')) return null;
    const category = categorizeFile(filename);
    const color = categoryColor(category);
    const Icon = CATEGORY_ICONS[category] ?? CATEGORY_ICONS.lainnya;
    return { filename, category, color, Icon };
  }, [url]);

  function clearGrab() {
    setGrabbed(null);
  }

  async function submit(targetUrl: string, filename?: string) {
    if (busy || grabbing) return; // cegah submit ganda (Enter/klik beruntun)
    setError('');
    if (!isProbablyUrl(targetUrl)) {
      setError('URL tidak valid. Harus diawali http:// atau https://');
      return;
    }
    setBusy(true);
    try {
      const mirrorList = mirrors
        .split(/[\s,]+/)
        .map((m) => m.trim())
        .filter((m) => /^https?:\/\//i.test(m));
      const scheduledAt = schedule ? Date.parse(schedule) : NaN;
      const res = await fetch('/api/tasks', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          url: targetUrl,
          filename,
          ...(mirrorList.length ? { mirrors: mirrorList } : {}),
          ...(Number.isFinite(scheduledAt) ? { scheduledAt } : {}),
        }),
      });
      const data = await res.json();
      if (!res.ok) {
        setError(data.error ?? 'Gagal menambahkan unduhan');
        return;
      }
      onAdded(`Ditambahkan: ${data.task.filename}`);
      onClose();
    } catch {
      setError('Tidak dapat menghubungi server');
    } finally {
      setBusy(false);
    }
  }

  async function detect(targetUrl: string) {
    if (busy || grabbing) return;
    setError('');
    clearGrab();
    if (!isProbablyUrl(targetUrl)) {
      setError('URL tidak valid. Harus diawali http:// atau https://');
      return;
    }
    setGrabbing(true);
    try {
      const res = await fetch('/api/grab', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ url: targetUrl }),
      });
      const data = (await res.json()) as GrabResult & { error?: string };
      if (!res.ok) {
        setError(data.error ?? 'Gagal mendeteksi media');
        return;
      }
      if (!data.items?.length) {
        setError('Tidak ada video/audio yang terdeteksi di URL ini.');
        return;
      }
      setGrabbed(data);
    } catch {
      setError('Tidak dapat menghubungi server untuk deteksi media');
    } finally {
      setGrabbing(false);
    }
  }

  async function submitDemo(sizeMB: number, name: string) {
    if (busy || grabbing) return;
    setBusy(true);
    setError('');
    try {
      const res = await fetch('/api/demo', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ sizeMB, name }),
      });
      if (!res.ok) {
        const data = await res.json().catch(() => ({}));
        setError(data.error ?? 'Gagal membuat demo');
        return;
      }
      onAdded('Unduhan demo dibuat');
      onClose();
    } catch {
      setError('Tidak dapat menghubungi server');
    } finally {
      setBusy(false);
    }
  }

  function onPaste(e: React.ClipboardEvent<HTMLInputElement>) {
    const text = (e.clipboardData?.getData('text') ?? '').trim();
    if (isProbablyUrl(text)) {
      // Auto-detect: tempel URL video → langsung tampilkan pilihan unduhan.
      setUrl(text);
      e.preventDefault();
      void detect(text);
    }
  }

  return (
    <div
      className="overlay"
      onClick={() => {
        // jangan tutup saat request berjalan: hasil/error bisa hilang begitu saja
        if (!busy && !grabbing) onClose();
      }}
    >
      <div
        className="dialog"
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-labelledby="dlg-add-title"
      >
        <div className="dialog-head">
          <div className="dialog-title" id="dlg-add-title">Unduhan Baru</div>
          <button className="dialog-close" onClick={onClose} aria-label="Tutup">
            <IconX size={16} />
          </button>
        </div>

        <div className="field">
          <label htmlFor="url">Alamat URL file atau halaman video</label>
          <div style={{ display: 'flex', gap: 8 }}>
            <div className="search" style={{ flex: 1 }}>
              <IconLink size={15} />
              <input
                id="url"
                placeholder="Tempel URL — video YouTube dsb. terdeteksi otomatis"
                value={url}
                autoFocus
                onChange={(e) => {
                  setUrl(e.target.value);
                  clearGrab();
                }}
                onPaste={onPaste}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && !busy && !grabbing) void submit(url);
                }}
              />
            </div>
            <button
              className="btn-secondary"
              disabled={grabbing || busy}
              title="Deteksi video/audio dari URL"
              onClick={() => void detect(url)}
            >
              {grabbing ? <IconSpinner size={15} /> : <IconFilm size={15} />}
              Deteksi
            </button>
            <button
              className="btn-primary"
              disabled={busy || grabbing}
              onClick={() => void submit(url)}
            >
              {busy ? <IconSpinner size={15} /> : 'Tambah'}
            </button>
          </div>
          {error && <span className="hint warn">{error}</span>}
          {grabbing && (
            <span className="hint" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              <IconSpinner size={13} /> Mendeteksi video/audio dari URL…
            </span>
          )}
          {preview && !error && !grabbed && (
            <span className="hint" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              <span style={{ color: preview.color }}>
                <preview.Icon size={13} />
              </span>
              Terdeteksi: {preview.filename} — kategori{' '}
              <b style={{ color: preview.color }}>{categoryLabel(preview.category)}</b>
              {' · hingga '}
              <b>{connections} koneksi paralel</b>
            </span>
          )}
        </div>

        {grabbed && (
          <div className="field">
            <label>
              Hasil deteksi{grabbed.title ? ` — ${grabbed.title}` : ''}{' '}
              <span className="hint" style={{ textTransform: 'none' }}>
                ({grabbed.source === 'youtube'
                ? 'YouTube'
                : grabbed.source === 'twitter'
                  ? 'X/Twitter'
                  : grabbed.source === 'tiktok'
                    ? 'TikTok'
                    : grabbed.source === 'direct'
                      ? 'file langsung'
                      : 'halaman web'})
              </span>
            </label>
            <div className="grab-list">
              {grabbed.items.map((item: GrabOption, i: number) => (
                <div className="grab-item" key={`${item.url}-${i}`}>
                  <div className="grab-info">
                    <div className="grab-label">{item.label}</div>
                    <div className="grab-name">{item.filename}</div>
                  </div>
                  <button
                    className="btn-primary"
                    disabled={busy}
                    onClick={() => void submit(item.url, item.filename)}
                  >
                    Unduh
                  </button>
                </div>
              ))}
            </div>
            {grabbed.notes.map((n, i) => (
              <span className="hint warn" key={i}>
                {n}
              </span>
            ))}
          </div>
        )}

        <div className="field">
          <button type="button" className="chip-btn" onClick={() => setShowAdv((v) => !v)}>
            {showAdv ? '▾ Opsi lanjutan' : '▸ Opsi lanjutan'}
          </button>
          {showAdv && (
            <>
              <label htmlFor="mirrors" style={{ marginTop: 10, display: 'block' }}>
                Mirror alternatif (opsional — dipisah spasi/koma)
              </label>
              <input
                id="mirrors"
                className="text-input"
                placeholder="https://mirror1.example/file.zip https://mirror2.example/file.zip"
                value={mirrors}
                onChange={(e) => setMirrors(e.target.value)}
              />
              <label htmlFor="schedule" style={{ marginTop: 10, display: 'block' }}>
                Jadwal mulai otomatis (opsional)
              </label>
              <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
                <input
                  id="schedule"
                  className="text-input"
                  type="datetime-local"
                  value={schedule}
                  onChange={(e) => setSchedule(e.target.value)}
                  style={{ width: 220 }}
                />
                {schedule && (
                  <button type="button" className="chip-btn" onClick={() => setSchedule('')}>
                    Hapus jadwal
                  </button>
                )}
              </div>
              <span className="hint">
                Mirror dirotasi otomatis saat segmen gagal; unduhan terjadwal menunggu
                di antrian hingga waktunya tiba.
              </span>
            </>
          )}
        </div>

        <div className="field">
          <label>Contoh siap unduh</label>
          <div className="chips-row">
            {EXAMPLES.map((ex) => (
              <button
                key={ex.url}
                className="chip-btn"
                onClick={() => void submit(ex.url)}
                disabled={busy || grabbing}
              >
                {ex.label}
              </button>
            ))}
          </div>
          <span className="hint">
            URL publik dengan dukungan Range dapat dipecah hingga {connections} segmen
            agar lebih cepat. Tempel URL YouTube di atas untuk deteksi otomatis.
          </span>
        </div>

        <div className="dialog-divider">Uji tampilan tanpa internet</div>

        <div className="field">
          <label>Unduhan simulasi (demo)</label>
          <div className="chips-row">
            {DEMOS.map((d) => (
              <button
                key={d.name}
                className="chip-btn"
                onClick={() => void submitDemo(d.sizeMB, d.name)}
                disabled={busy || grabbing}
              >
                {d.label}
              </button>
            ))}
          </div>
          <span className="hint">
            Demo memperlihatkan animasi multi-segmen tanpa benar-benar mengunduh
            (ukuran hingga {formatBytes(512 * 1024 * 1024)}).
          </span>
        </div>
      </div>
    </div>
  );
}
